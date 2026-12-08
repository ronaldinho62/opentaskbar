//! Bounded WinRT bridge for the Quick Settings Wi-Fi/Bluetooth picker.
//!
//! Scanning and enumeration run on a caller-owned worker. Every async operation is
//! polled with a deadline so a hung adapter or Bluetooth stack can never block the
//! dock UI thread.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use windows::Devices::WiFi::{
    WiFiAccessStatus, WiFiAdapter, WiFiAvailableNetwork, WiFiConnectionStatus, WiFiReconnectionKind,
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

fn wifi_adapters() -> Result<Vec<WiFiAdapter>, WifiAccess> {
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
    // Enumeration order is not guaranteed: the first entry is often a Wi-Fi
    // Direct virtual adapter whose report stays empty, so callers scan every
    // adapter and merge the results.
    let adapters: Vec<WiFiAdapter> = adapters.into_iter().collect();
    if adapters.is_empty() {
        return Err(WifiAccess::Unavailable);
    }
    Ok(adapters)
}

/// SSID of the profile Windows is currently connected to, if any.
fn connected_ssid() -> Option<String> {
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let details = profile.WlanConnectionProfileDetails().ok()?;
    let ssid = details.GetConnectedSsid().ok()?.to_string();
    (!ssid.trim().is_empty()).then_some(ssid)
}

fn collect_available_networks(adapter: &WiFiAdapter) -> Vec<WiFiAvailableNetwork> {
    let Ok(report) = adapter.NetworkReport() else {
        return Vec::new();
    };
    let Ok(networks) = report.AvailableNetworks() else {
        return Vec::new();
    };
    networks.into_iter().collect()
}

/// Fresh scan results can lag the ScanAsync completion signal on some
/// adapters (the first report after a cold start is often empty), so poll
/// briefly until networks appear.
fn wait_for_available_networks(adapter: &WiFiAdapter) -> Vec<WiFiAvailableNetwork> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let networks = collect_available_networks(adapter);
        if !networks.is_empty() || Instant::now() >= deadline {
            return networks;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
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
    let adapters = match wifi_adapters() {
        Ok(adapters) => adapters,
        Err(access) => {
            return WifiScan {
                access,
                networks: Vec::new(),
            };
        }
    };
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    let connected_ssid = connected_ssid();
    for adapter in &adapters {
        // The first scan after radio power-on often returns only a partial
        // result set (driver cache still warming); repeat while the list is
        // still growing, bounded at three scans per adapter.
        for _cycle in 0..3 {
            let before = rows.len();
            if let Ok(scan) = adapter.ScanAsync() {
                let _ = wait_action(scan, WIFI_TIMEOUT);
            }
            let networks = wait_for_available_networks(adapter);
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
            if rows.len() == before {
                break;
            }
        }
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
    let Ok(adapters) = wifi_adapters() else {
        return false;
    };
    for adapter in &adapters {
        // Cold scans can miss the target SSID; one retry covers the warm-up.
        for _cycle in 0..2 {
            if let Ok(scan) = adapter.ScanAsync() {
                let _ = wait_action(scan, WIFI_TIMEOUT);
            }
            let networks = wait_for_available_networks(adapter);
            for network in networks {
                if network.Ssid().is_ok_and(|value| value == ssid) {
                    let Ok(operation) =
                        adapter.ConnectAsync(&network, WiFiReconnectionKind::Automatic)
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
        }
    }
    false
}

/// Enumerates paired classic and Bluetooth LE devices without connecting to them.
///
/// Uses the classic Bluetooth APIs instead of WinRT DeviceInformation: on
/// current Windows the AQS-filter enumeration can hang indefinitely in the
/// async status query (observed live), which would wedge the scan thread.
/// `fIssueInquiry = 0` enumerates remembered devices from the registry
/// without starting a discovery inquiry.
#[must_use]
pub fn bluetooth_peers() -> Vec<BluetoothPeer> {
    use windows_sys::Win32::Devices::Bluetooth::{
        BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BluetoothFindDeviceClose,
        BluetoothFindFirstDevice, BluetoothFindNextDevice,
    };
    let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: 0,
        fReturnRemembered: 1,
        fReturnUnknown: 0,
        fReturnConnected: 1,
        fIssueInquiry: 0,
        cTimeoutMultiplier: 0,
        hRadio: std::ptr::null_mut(),
    };
    // SAFETY: plain-data struct; zeroed is valid before each Find call fills it.
    let mut info: BLUETOOTH_DEVICE_INFO = unsafe { std::mem::zeroed() };
    info.dwSize = size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
    // SAFETY: `params`/`info` stay live for the synchronous search calls.
    let finder = unsafe { BluetoothFindFirstDevice(&raw const params, &raw mut info) };
    if finder.is_null() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    loop {
        let name = String::from_utf16_lossy(&info.szName)
            .trim_end_matches('\0')
            .trim()
            .to_owned();
        if !name.is_empty() && seen.insert(name.to_lowercase()) {
            rows.push(BluetoothPeer { name });
        }
        info.dwSize = size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
        // SAFETY: `finder` is live until BluetoothFindDeviceClose below.
        if unsafe { BluetoothFindNextDevice(finder, &raw mut info) } == 0 {
            break;
        }
    }
    // SAFETY: `finder` came from BluetoothFindFirstDevice; closed exactly once.
    unsafe { BluetoothFindDeviceClose(finder) };
    rows.sort_by_key(|row| row.name.to_lowercase());
    rows
}
