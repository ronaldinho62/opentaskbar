use super::*;

#[test]
fn probe_completion_wakes_on_exit_and_honours_deadline() {
    let completion = Arc::new(ProbeCompletion::default());
    assert!(completion.wait_all(Instant::now()), "nothing registered");

    completion.register();
    let done = ProbeDone(Arc::clone(&completion));
    let started = Instant::now();
    let handle = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        drop(done);
    });
    assert!(completion.wait_all(Instant::now() + Duration::from_secs(5)));
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "woken, not timed out"
    );
    handle.join().unwrap();

    completion.register();
    let _held = ProbeDone(Arc::clone(&completion));
    assert!(!completion.wait_all(Instant::now() + Duration::from_millis(20)));
}
#[test]
fn try_claim_source_prevents_duplicates_and_releases_on_drop() {
    let first = try_claim_source(BatterySource::SteelSeriesGg);
    assert!(first.is_some(), "initial claim must succeed");
    assert!(
        try_claim_source(BatterySource::SteelSeriesGg).is_none(),
        "duplicate concurrent claim for the same source must be rejected"
    );
    let other = try_claim_source(BatterySource::LogitechGHub);
    assert!(
        other.is_some(),
        "different sources must be claimable concurrently"
    );
    drop(first);
    let reclaimed = try_claim_source(BatterySource::SteelSeriesGg);
    assert!(
        reclaimed.is_some(),
        "slot must be released when guard is dropped"
    );
    drop(reclaimed);
    drop(other);
}

#[test]
fn live_polling_covers_every_probe_provider() {
    // The loopback providers used to exist only in `run_probe`, so they
    // could never appear in a live snapshot. Guard the complete list.
    for source in [
        BatterySource::XInput,
        BatterySource::LogitechHidPlusPlus,
        BatterySource::RazerHid,
        BatterySource::SteelSeriesHid,
        BatterySource::StandardHid,
        BatterySource::BluetoothGatt,
        BatterySource::AsusRogHid,
        BatterySource::CorsairHid,
        BatterySource::GamepadHid,
        BatterySource::HyperXHid,
        BatterySource::CompxAtkVxe,
        BatterySource::Keyboard24gHid,
        BatterySource::Bluetooth,
        BatterySource::LogitechGHub,
        BatterySource::SteelSeriesGg,
    ] {
        assert!(
            ALL_SOURCES.contains(&source),
            "{source:?} must be polled by read_all()"
        );
    }
}

#[test]
fn disk_cache_path_is_the_shared_reference_file() {
    let aggregator = WirelessBatteryAggregator::new(AggregatorSettings::default());
    assert_eq!(
        aggregator.cache_path.as_deref(),
        Some(
            opentaskbar_core::paths::shared_app_data_dir()
                .join("wireless-battery-cache.json")
                .as_path()
        )
    );
}

#[test]
fn reads_reference_bom_and_pascalcase_cache_fields() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ot-wb-reference-cache-{}-{unique}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("wireless-battery-cache.json");
    let sampled = unix_secs_to_rfc3339(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            - 30,
    );
    let document = format!(
        "\u{feff}{{\"reference-key\":{{\"Id\":\"hid:046D:C52B\",\"Name\":\"Mouse\",\"BatteryLevel\":72,\"IsCharging\":true,\"Source\":2,\"SampledAt\":\"{sampled}\"}}}}"
    );
    std::fs::write(&path, document).expect("reference-format cache fixture must be writable");
    let mut aggregator =
        WirelessBatteryAggregator::new(AggregatorSettings::default()).with_cache_path(path.clone());
    aggregator.ensure_loaded(Instant::now());
    let cached = aggregator
        .cache
        .get("hid:046d:c52b")
        .expect("BOM + PascalCase entry must load");
    assert_eq!(cached.name, "Mouse");
    assert_eq!(cached.level, 72);
    assert!(cached.charging);
    assert_eq!(cached.source, BatterySource::SteelSeriesHid);
    assert!(cached.stale);

    aggregator.save(Instant::now());
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(
        saved.starts_with('\u{feff}'),
        "reference writes a UTF-8 BOM"
    );
    assert!(saved.contains("\"BatteryLevel\":72"));
    assert!(saved.contains("\"SampledAt\":"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reference_timestamp_parser_handles_offsets() {
    assert_eq!(
        reference_timestamp_secs("2026-11-27T12:34:56+00:00"),
        reference_timestamp_secs("2026-11-27T12:34:56Z")
    );
    assert_eq!(
        reference_timestamp_secs("2026-11-27T12:34:56.1234567+03:00"),
        reference_timestamp_secs("2026-11-27T09:34:56Z")
    );
    assert_eq!(reference_timestamp_secs("bad"), None);
}

#[test]
fn xinput_coarse_levels_map_without_fake_percent() {
    assert_eq!(xinput_level_01(0), Some(0.05));
    assert_eq!(xinput_level_01(1), Some(0.20));
    assert_eq!(xinput_level_01(2), Some(0.60));
    assert_eq!(xinput_level_01(3), Some(1.00));
    assert_eq!(xinput_level_01(4), None);
    assert_eq!(coarse_level_text(BatterySource::XInput, 0.20), Some("Low"));
    assert_eq!(coarse_level_text(BatterySource::RazerHid, 0.5), None);
}

#[test]
fn device_id_normalizes_serial_and_falls_back_to_path_hash() {
    assert_eq!(
        build_device_id("hid", 0x046D, 0xC52B, "  SN#12345  ", r"\\?\hid#ignored"),
        "hid:046D:C52B:SN12345"
    );
    let first = build_device_id("hid", 0x046D, 0xC52B, "", r"\\?\hid#one");
    let second = build_device_id("hid", 0x046D, 0xC52B, "", r"\\?\hid#two");
    assert_ne!(first, second);
    assert_eq!(
        first,
        build_device_id("hid", 0x046D, 0xC52B, "", r"\\?\hid#one")
    );
    assert!(first.starts_with("hid:046D:C52B:"));
    assert_eq!(first.len(), "hid:046D:C52B:00000000".len());
}

#[test]
fn wired_device_name_filter() {
    assert!(is_ignored_wired_device(""));
    assert!(is_ignored_wired_device("  Wraith W75 Keyboard  "));
    assert!(is_ignored_wired_device("HyperX Cloud II Wired"));
    assert!(is_ignored_wired_device("Wraith W75 Wireless Headset"));
    assert!(!is_ignored_wired_device("Xbox Wireless Controller"));
    let wired = reading(
        "hid:2E3C:C368:1".into(),
        "Unknown".into(),
        0.5,
        true,
        false,
        BatterySource::StandardHid,
    );
    assert!(is_ignored_wired_reading(&wired));
}

#[test]
fn standard_hid_logical_range_scaling() {
    assert_eq!(normalize_logical_to_percent(50, 0, 100), 50);
    assert_eq!(normalize_logical_to_percent(5, 0, 10), 50);
    assert_eq!(normalize_logical_to_percent(3, 1, 4), 67);
    assert_eq!(normalize_logical_to_percent(101, 0, 100), -1);
    assert_eq!(normalize_logical_to_percent(200, 0, 1000), 20);
    assert_eq!(normalize_logical_to_percent(70, 0, 10), -1);
}

#[test]
fn razer_crc_checksum_validates_reply() {
    let request = razer_build_command(RAZER_CMD_BATTERY, 0x1F, false);
    assert_eq!(request.len(), RAZER_PAYLOAD_LEN);
    assert_eq!(request[88], razer_xor_crc(&request));
    let mut framed = vec![0u8; RAZER_BUFFER_LEN];
    framed[1..].copy_from_slice(&request);
    assert_eq!(razer_xor_crc(&framed), request[88]);
    let mut reply = vec![0u8; RAZER_BUFFER_LEN];
    reply[1] = RAZER_STATUS_SUCCESS;
    reply[7] = RAZER_COMMAND_CLASS_POWER;
    reply[8] = RAZER_CMD_BATTERY;
    reply[10] = 200;
    reply[89] = razer_xor_crc(&reply);
    assert_eq!(razer_parse_reply(&reply, RAZER_CMD_BATTERY), Some(200));
    reply[20] ^= 0x01;
    assert_eq!(razer_parse_reply(&reply, RAZER_CMD_BATTERY), None);
    assert!((razer_level_01(255) - 1.0).abs() < f32::EPSILON);
}

#[test]
fn logitech_unified_and_voltage_parsing() {
    let mut reply = [0u8; 7];
    reply[0] = HIDPP_LONG_REPORT;
    reply[1] = 0xFF;
    reply[2] = 0x03;
    reply[4] = 75;
    reply[5] = 0;
    reply[6] = 0x01;
    assert_eq!(hidpp_parse_unified(&reply, 0xFF, 3), Some((0.75, true)));
    assert_eq!(hidpp_parse_status(&reply, 0xFF, 3), Some((0.75, true)));
    reply[4] = 0;
    reply[5] = 0x02;
    assert_eq!(hidpp_parse_unified(&reply, 0xFF, 3), Some((0.20, true)));
    assert_eq!(estimate_percent_from_voltage_mv(3500), 0);
    assert_eq!(estimate_percent_from_voltage_mv(4180), 100);
    assert!((estimate_percent_from_voltage_mv(3700) - 20).abs() <= 1);
}

#[test]
fn steelseries_step_scaling_and_protocol_parsing() {
    assert!((ss_scale8(4) - 0.5).abs() < f32::EPSILON);
    assert!((ss_scale4(2) - 0.5).abs() < f32::EPSILON);
    assert_eq!(ss_protocol_for_pid(0x12E0), Some(SsProtocol::NovaPro));
    assert_eq!(ss_protocol_for_pid(0x2202), Some(SsProtocol::Nova7));
    assert_eq!(ss_protocol_for_pid(0x1858), Some(SsProtocol::Mouse));
    let mut reply = vec![0u8; 16];
    reply[0] = 0x06;
    reply[1] = 0xB0;
    reply[6] = 8;
    reply[7] = 4;
    reply[15] = 0x08;
    let parsed = ss_parse(SsProtocol::NovaPro, &reply).expect("valid nova pro reply");
    assert!((parsed.level - 1.0).abs() < f32::EPSILON);
    assert!(parsed.connected && !parsed.charging);
    assert_eq!(parsed.spare, Some(0.5));
}
