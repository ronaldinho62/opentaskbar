use crate::wireless_battery::vendors::*;

pub fn hidpp_root_request(device_index: u8, feature: u16, report_len: usize) -> Vec<u8> {
    hidpp_feature_request(
        device_index,
        0x00,
        0x00,
        &[(feature >> 8) as u8, feature as u8, 0],
        report_len,
    )
}

pub fn hidpp_feature_request(
    device_index: u8,
    feature_index: u8,
    function: u8,
    params: &[u8; 3],
    report_len: usize,
) -> Vec<u8> {
    let mut packet = vec![0u8; report_len];
    packet[0] = if report_len == 7 {
        HIDPP_SHORT_REPORT
    } else {
        HIDPP_LONG_REPORT
    };
    packet[1] = device_index;
    packet[2] = feature_index;
    packet[3] = ((function & 0x0F) << 4) | (HIDPP_SOFTWARE_ID & 0x0F);
    packet[4..7].copy_from_slice(params);
    packet
}

pub fn hidpp_is_error(reply: &[u8]) -> bool {
    reply.len() >= 4
        && matches!(reply[0], HIDPP_SHORT_REPORT | HIDPP_LONG_REPORT)
        && matches!(reply[2], 0x8F | 0xFF)
}

pub fn hidpp_parse_feature_index(reply: &[u8], device_index: u8) -> Option<u8> {
    if reply.len() < 5
        || !matches!(reply[0], HIDPP_SHORT_REPORT | HIDPP_LONG_REPORT)
        || reply[1] != device_index
        || reply[2] != 0
        || (reply[3] & 0x0F) != (HIDPP_SOFTWARE_ID & 0x0F)
    {
        return None;
    }
    let index = reply[4];
    if index == 0 { None } else { Some(index) }
}

pub fn hidpp_parse_unified(
    reply: &[u8],
    device_index: u8,
    feature_index: u8,
) -> Option<(f32, bool)> {
    if reply.len() < 7
        || !matches!(reply[0], HIDPP_SHORT_REPORT | HIDPP_LONG_REPORT)
        || reply[1] != device_index
        || reply[2] != feature_index
    {
        return None;
    }
    let soc = i32::from(reply[4]);
    let coarse = reply[5];
    let charging_status = reply[6];
    let percent = if (1..=100).contains(&soc) {
        soc
    } else if coarse != 0 {
        if coarse & 0x08 != 0 {
            90
        } else if coarse & 0x04 != 0 {
            50
        } else if coarse & 0x02 != 0 {
            20
        } else if coarse & 0x01 != 0 {
            5
        } else {
            return None;
        }
    } else if soc == 0 && (1..=4).contains(&charging_status) {
        0
    } else {
        return None;
    };
    Some((percent_01(percent), (1..=4).contains(&charging_status)))
}

pub fn hidpp_parse_status(
    reply: &[u8],
    device_index: u8,
    feature_index: u8,
) -> Option<(f32, bool)> {
    if reply.len() < 7
        || !matches!(reply[0], HIDPP_SHORT_REPORT | HIDPP_LONG_REPORT)
        || reply[1] != device_index
        || reply[2] != feature_index
    {
        return None;
    }
    let level = i32::from(reply[4]);
    let status = reply[6];
    let charging = (1..=4).contains(&status);
    let percent = if (1..=100).contains(&level) {
        level
    } else if level == 0 && charging {
        0
    } else {
        return None;
    };
    Some((percent_01(percent), charging))
}

pub fn estimate_percent_from_voltage_mv(mv: i32) -> i32 {
    if mv >= 4180 {
        return 100;
    }
    if mv <= 3500 {
        return 0;
    }
    if mv < 3700 {
        (((mv - 3500) * 20) / 200).clamp(0, 20)
    } else if mv < 3950 {
        (20 + ((mv - 3700) * 55) / 250).clamp(20, 75)
    } else {
        (75 + ((mv - 3950) * 25) / 230).clamp(75, 100)
    }
}

pub fn hidpp_parse_voltage(
    reply: &[u8],
    device_index: u8,
    feature_index: u8,
) -> Option<(f32, bool, i32)> {
    if reply.len() < 7
        || !matches!(reply[0], HIDPP_SHORT_REPORT | HIDPP_LONG_REPORT)
        || reply[1] != device_index
        || reply[2] != feature_index
    {
        return None;
    }
    let mv = (i32::from(reply[4]) << 8) | i32::from(reply[5]);
    if !(2800..=4500).contains(&mv) {
        return None;
    }
    Some((
        percent_01(estimate_percent_from_voltage_mv(mv)),
        reply[6] & 0x80 != 0,
        mv,
    ))
}

// -- Razer ------------------------------------------------------------------

pub fn hidpp_matches(device: &HidDevice) -> bool {
    device.vid == 0x046D
        && device.usage_page == 0xFF00
        && (matches!(device.input_len, 7 | 20) || matches!(device.output_len, 7 | 20))
}

pub fn hidpp_transact(
    session: &HidSession,
    request: &[u8],
    response: &mut [u8],
    device_index: u8,
    expected_feature: u8,
    _budget: &Budget,
    cancel: &AtomicBool,
) -> Option<usize> {
    let validator = |packet: &[u8]| {
        packet.len() >= 4
            && matches!(packet[0], HIDPP_SHORT_REPORT | HIDPP_LONG_REPORT)
            && packet[1] == device_index
            && ((packet[2] == expected_feature && packet[3] == request[3])
                || (hidpp_is_error(packet) && packet.get(3..5) == request.get(2..4)))
    };
    let len = session.transact(request, response, 180, validator, cancel)?;
    if hidpp_is_error(&response[..len]) {
        None
    } else {
        Some(len)
    }
}

pub fn hidpp_resolve_feature(
    session: &HidSession,
    device_index: u8,
    feature: u16,
    report_len: usize,
    budget: &Budget,
    cancel: &AtomicBool,
) -> Option<u8> {
    let request = hidpp_root_request(device_index, feature, report_len);
    let mut response = vec![0u8; report_len.max(20)];
    let len = hidpp_transact(
        session,
        &request,
        &mut response,
        device_index,
        0x00,
        budget,
        cancel,
    )?;
    hidpp_parse_feature_index(&response[..len], device_index)
}

#[allow(clippy::too_many_arguments)]
pub fn hidpp_query_feature<T>(
    session: &HidSession,
    device_index: u8,
    feature: u16,
    function: u8,
    report_len: usize,
    response_len: usize,
    budget: &Budget,
    cancel: &AtomicBool,
    parse: fn(&[u8], u8, u8) -> Option<T>,
) -> Option<T> {
    let index = hidpp_resolve_feature(session, device_index, feature, report_len, budget, cancel)?;
    let request = hidpp_feature_request(device_index, index, function, &[0, 0, 0], report_len);
    let mut response = vec![0u8; response_len];
    let len = hidpp_transact(
        session,
        &request,
        &mut response,
        device_index,
        index,
        budget,
        cancel,
    )?;
    parse(&response[..len], device_index, index)
}

/// HID++ 2.0 feature `0x0005` (DeviceName): function 0 returns the name length, function 1
/// returns the next chunk starting at the given character index.
pub fn hidpp_query_name(
    session: &HidSession,
    device_index: u8,
    report_len: usize,
    response_len: usize,
    budget: &Budget,
    cancel: &AtomicBool,
) -> Option<String> {
    let index = hidpp_resolve_feature(
        session,
        device_index,
        HIDPP_FEATURE_DEVICE_NAME,
        report_len,
        budget,
        cancel,
    )?;
    let mut response = vec![0u8; response_len.max(report_len)];
    let request = hidpp_feature_request(device_index, index, 0x00, &[0, 0, 0], report_len);
    let len = hidpp_transact(
        session,
        &request,
        &mut response,
        device_index,
        index,
        budget,
        cancel,
    )?;
    if len < 5 {
        return None;
    }
    let count = usize::from(response[4]).min(64);
    let mut bytes = Vec::with_capacity(count);
    while bytes.len() < count {
        if budget.expired(cancel) {
            return None;
        }
        let request = hidpp_feature_request(
            device_index,
            index,
            0x01,
            &[bytes.len() as u8, 0, 0],
            report_len,
        );
        let len = hidpp_transact(
            session,
            &request,
            &mut response,
            device_index,
            index,
            budget,
            cancel,
        )?;
        let chunk = response.get(4..len)?;
        if chunk.is_empty() {
            break;
        }
        let take = (count - bytes.len()).min(chunk.len());
        bytes.extend_from_slice(&chunk[..take]);
    }
    let name = String::from_utf8_lossy(&bytes)
        .trim_matches(char::from(0))
        .trim()
        .to_owned();
    (!name.is_empty()).then_some(name)
}

pub fn probe_logitech(devices: &[HidDevice], cancel: &AtomicBool) -> Vec<WirelessReading> {
    let budget = Budget::new(850);
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for device in devices.iter().filter(|d| hidpp_matches(d)) {
        if budget.expired(cancel) {
            break;
        }
        let report_len = if device.output_len == 20 || device.input_len == 20 {
            20
        } else {
            7
        };
        let Some(session) = HidSession::open(&device.path, false) else {
            continue;
        };
        for device_index in [0xFFu8, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06] {
            if budget.expired(cancel) {
                break;
            }
            let key = (device.id("receiver"), device_index);
            if seen.contains(&key) {
                continue;
            }
            let response_len = device.input_len.max(report_len as u16) as usize;
            let level = hidpp_query_feature(
                &session,
                device_index,
                HIDPP_FEATURE_UNIFIED_BATTERY,
                0x01,
                report_len,
                response_len,
                &budget,
                cancel,
                hidpp_parse_unified,
            )
            .or_else(|| {
                hidpp_query_feature(
                    &session,
                    device_index,
                    HIDPP_FEATURE_BATTERY_STATUS,
                    0x00,
                    report_len,
                    response_len,
                    &budget,
                    cancel,
                    hidpp_parse_status,
                )
            })
            .or_else(|| {
                hidpp_query_feature(
                    &session,
                    device_index,
                    HIDPP_FEATURE_BATTERY_VOLTAGE,
                    0x00,
                    report_len,
                    response_len,
                    &budget,
                    cancel,
                    hidpp_parse_voltage,
                )
                .map(|(percent, is_charging, _)| (percent, is_charging))
            });
            if let Some((percent, is_charging)) = level {
                // Marked seen only after a successful decode; keyed by receiver identity +
                // slot so two paired devices behind one receiver stay distinct.
                seen.insert(key);
                // A receiver's product string ("USB Receiver") is not the paired device:
                // ask the device itself (feature 0x0005 GetDeviceName).
                let paired_name = hidpp_query_name(
                    &session,
                    device_index,
                    report_len,
                    response_len,
                    &budget,
                    cancel,
                );
                let name = paired_name.unwrap_or_else(|| {
                    if device.product.trim().is_empty() {
                        "Logitech Wireless".to_owned()
                    } else {
                        device.product.trim().to_owned()
                    }
                });
                let id = format!("{}:{device_index:02X}", device.id("logitech"));
                let kind = crate::wireless_vendors_ext::classify_wireless_device_kind(
                    device.vid,
                    device.pid,
                    &name,
                    BatterySource::LogitechHidPlusPlus,
                    &id,
                );
                result.push(reading_with_meta(
                    id,
                    name,
                    percent,
                    true,
                    is_charging,
                    BatterySource::LogitechHidPlusPlus,
                    kind,
                    None,
                ));
            }
        }
    }
    result
}

// ---------------------------------------------------------------------------
// Sağlayıcı 4: Razer 90 bayt feature report
// ---------------------------------------------------------------------------
