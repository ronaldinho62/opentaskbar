//! Bounded WinRT bridge for the Quick Settings Wi-Fi/Bluetooth picker.
//!
//! Scanning and enumeration run on a caller-owned worker. Every async operation is
//! polled with a deadline so a hung adapter or Bluetooth stack can never block the
//! dock UI thread.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::WiFi::{
    WiFiAccessStatus, WiFiAdapter, WiFiConnectionStatus, WiFiReconnectionKind,
};
use windows::Networking::Connectivity::{NetworkAuthenticationType, NetworkInformation};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::RuntimeType;
use windows_future::{AsyncStatus, IAsyncAction, IAsyncOperation};

const WIFI_TIMEOUT: Duration = Duration::from_secs(6);
const BLUETOOTH_TIMEOUT: Duration = Duration::from_secs(4);
const POLL: Duration = Duration::from_millis(8);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal_bars: u8,
    pub secured: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BluetoothPeer {
    pub name: String,
}

/// Result of the WinRT Wi-Fi access request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WifiAccess {
    /// The app may scan for nearby networks.
    Allowed,
    /// Windows location/Wi-Fi access consent is denied, so SSIDs are hidden.
    Denied,
    /// No adapter, or the access request could not complete.
    Unavailable,
}

/// One Wi-Fi scan together with the access decision that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiScan {
    pub access: WifiAccess,
    pub networks: Vec<WifiNetwork>,
}

fn com_ready() -> bool {
    // RPC_E_CHANGED_MODE means another thread already initialized COM differently;
    // the WinRT calls below still work, so treat it as ready.
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    hr.is_ok() || hr.0 == 0x8001_0106u32 as i32
}

fn wait_operation<T: RuntimeType + 'static>(
    operation: IAsyncOperation<T>,
    timeout: Duration,
) -> Option<T> {
    let deadline = Instant::now() + timeout;
    while operation.Status().ok()? == AsyncStatus::Started {
        if Instant::now() >= deadline {
            let _ = operation.Cancel();
            return None;
        }
        std::thread::sleep(POLL);
    }
    operation.GetResults().ok()
}

fn wait_action(operation: IAsyncAction, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while operation.Status().ok() == Some(AsyncStatus::Started) {
        if Instant::now() >= deadline {
            let _ = operation.Cancel();
            return false;
        }
        std::thread::sleep(POLL);
    }
    operation.GetResults().is_ok()
}

fn wifi_adapter() -> Result<WiFiAdapter, WifiAccess> {
    let Some(operation) = WiFiAdapter::RequestAccessAsync().ok() else {
        return Err(WifiAccess::Unavailable);
    };
    let Some(access) = wait_operation(operation, BLUETOOTH_TIMEOUT) else {
        return Err(WifiAccess::Unavailable);
    };
    if access != WiFiAccessStatus::Allowed {
        return Err(WifiAccess::Denied);
    }
    let Some(operation) = WiFiAdapter::FindAllAdaptersAsync().ok() else {
        return Err(WifiAccess::Unavailable);
    };
    let Some(adapters) = wait_operation(operation, BLUETOOTH_TIMEOUT) else {
        return Err(WifiAccess::Unavailable);
    };
    adapters.GetAt(0).map_err(|_| WifiAccess::Unavailable)
}

/// SSID of the profile Windows is currently connected to, if any.
fn connected_ssid() -> Option<String> {
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let details = profile.WlanConnectionProfileDetails().ok()?;
    let ssid = details.GetConnectedSsid().ok()?.to_string();
    (!ssid.trim().is_empty()).then_some(ssid)
}

/// Scans every available Wi-Fi network once. Hidden/empty SSIDs are ignored.
#[must_use]
pub fn scan_wifi() -> WifiScan {
    if !com_ready() {
        return WifiScan {
            access: WifiAccess::Unavailable,
            networks: Vec::new(),
        };
    }
    let adapter = match wifi_adapter() {
        Ok(adapter) => adapter,
        Err(access) => {
            return WifiScan {
                access,
                networks: Vec::new(),
            };
        }
    };
    if let Ok(scan) = adapter.ScanAsync() {
        let _ = wait_action(scan, WIFI_TIMEOUT);
    }
    let Ok(report) = adapter.NetworkReport() else {
        return WifiScan {
            access: WifiAccess::Allowed,
            networks: Vec::new(),
        };
    };
    let Ok(networks) = report.AvailableNetworks() else {
        return WifiScan {
            access: WifiAccess::Allowed,
            networks: Vec::new(),
        };
    };
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    let connected_ssid = connected_ssid();
    for network in networks {
        let Ok(ssid) = network.Ssid() else {
            continue;
        };
        let ssid = ssid.to_string();
        if ssid.trim().is_empty() || !seen.insert(ssid.clone()) {
            continue;
        }
        let signal_bars = network.SignalBars().unwrap_or(0).min(5);
        let secured = network
            .SecuritySettings()
            .and_then(|settings| settings.NetworkAuthenticationType())
            != Ok(NetworkAuthenticationType::Open80211);
        let connected = connected_ssid
            .as_deref()
            .is_some_and(|current| current == ssid);
        rows.push(WifiNetwork {
            ssid,
            signal_bars,
            secured,
            connected,
        });
    }
    rows.sort_by(|a, b| {
        b.signal_bars
            .cmp(&a.signal_bars)
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    WifiScan {
        access: WifiAccess::Allowed,
        networks: rows,
    }
}

/// Scans every available Wi-Fi network once, discarding the access status.
#[must_use]
pub fn wifi_networks() -> Vec<WifiNetwork> {
    scan_wifi().networks
}

/// Attempts to join one visible network. Secured networks have no credential here and
/// normally fail; callers fall back to Windows Wi-Fi settings.
#[must_use]
pub fn connect_wifi(ssid: &str) -> bool {
    if !com_ready() {
        return false;
    }
    let Some(adapter) = wifi_adapter().ok() else {
        return false;
    };
    if let Ok(scan) = adapter.ScanAsync() {
        let _ = wait_action(scan, WIFI_TIMEOUT);
    }
    let Ok(report) = adapter.NetworkReport() else {
        return false;
    };
    let Ok(networks) = report.AvailableNetworks() else {
        return false;
    };
    for network in networks {
        if network.Ssid().is_ok_and(|value| value == ssid) {
            let Ok(operation) = adapter.ConnectAsync(&network, WiFiReconnectionKind::Automatic)
            else {
                return false;
            };
            let Some(result) = wait_operation(operation, WIFI_TIMEOUT) else {
                return false;
            };
            return result
                .ConnectionStatus()
                .is_ok_and(|status| status == WiFiConnectionStatus::Success);
        }
    }
    false
}

/// Enumerates paired classic and Bluetooth LE devices without connecting to them.
#[must_use]
pub fn bluetooth_peers() -> Vec<BluetoothPeer> {
    if !com_ready() {
        return Vec::new();
    }
    let mut selectors = Vec::new();
    if let Ok(selector) = BluetoothDevice::GetDeviceSelectorFromPairingState(true) {
        selectors.push(selector);
    }
    if let Ok(selector) = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true) {
        selectors.push(selector);
    }

    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for selector in selectors {
        let Ok(operation) = DeviceInformation::FindAllAsyncAqsFilter(&selector) else {
            continue;
        };
        let Some(devices) = wait_operation(operation, BLUETOOTH_TIMEOUT) else {
            continue;
        };
        for info in devices {
            let name = info
                .Name()
                .map(|value| value.to_string())
                .unwrap_or_default();
            let name = name.trim().to_owned();
            if name.is_empty() || !seen.insert(name.to_lowercase()) {
                continue;
            }
            rows.push(BluetoothPeer { name });
        }
    }
    rows.sort_by_key(|row| row.name.to_lowercase());
    rows
}
