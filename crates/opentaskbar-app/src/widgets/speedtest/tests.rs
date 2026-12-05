use super::*;

#[test]
fn throughput_formatting() {
    assert_eq!(format_throughput(0), "0 kbit/s");
    assert_eq!(format_throughput(125_000), "1.0 Mbit/s");
    assert_eq!(format_throughput(12_500_000), "100.0 Mbit/s");
}

#[test]
fn ping_formatting() {
    assert_eq!(format_ping(None), "—");
    assert_eq!(format_ping(Some(23)), "23 ms");
}

#[test]
fn result_needs_a_download_to_count() {
    assert!(!SpeedTestResult::default().is_success());
    let result = SpeedTestResult {
        down_bps: 2100,
        ..Default::default()
    };
    assert!(result.is_success());
}

#[test]
fn state_labels_follow_the_active_locale() {
    assert_eq!(SpeedTestState::Idle.label(), loc::t("Idle"));
    assert_eq!(SpeedTestState::Cancelled.label(), loc::t("Cancelled"));
    assert_eq!(
        SpeedTestState::Finished.label(),
        loc::t("SpeedTestComplete")
    );
}

#[test]
fn cancelled_handle_is_reaped_by_poll() {
    let mut controller = SpeedTestController::new();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    let handle = thread::spawn(move || {
        while !flag.load(Ordering::Acquire) {
            std::hint::spin_loop();
        }
        SpeedTestResult::default()
    });
    controller.running = Some(RunningTest {
        cancel,
        phase: Arc::new(AtomicU8::new(0)),
        handle,
    });
    controller.state = SpeedTestState::MeasuringPing;
    controller.cancel();
    assert!(controller.running.is_none());
    assert_eq!(controller.reaper.len(), 1);
    assert_eq!(controller.state, SpeedTestState::Cancelled);
    for _ in 0..100 {
        controller.poll();
        if controller.reaper.is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        controller.reaper.is_empty(),
        "poll must join cancelled workers"
    );
    assert_eq!(controller.state, SpeedTestState::Cancelled);
}

#[test]
fn panicked_worker_marks_the_state_failed() {
    let mut controller = SpeedTestController::new();
    controller.running = Some(RunningTest {
        cancel: Arc::new(AtomicBool::new(false)),
        phase: Arc::new(AtomicU8::new(1)),
        handle: thread::spawn(|| panic!("worker failed")),
    });
    controller.state = SpeedTestState::Downloading;
    for _ in 0..100 {
        if controller.poll() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(controller.state, SpeedTestState::Failed);
}

fn status_action(blocks: &[FlyoutBlock]) -> Option<u32> {
    blocks.iter().find_map(|b| match b {
        FlyoutBlock::ButtonBar(buttons) => buttons.first().map(|button| button.0),
        _ => None,
    })
}

#[test]
fn status_action_follows_the_state() {
    let action = |state| status_action(&speedtest_blocks(state, None, false, true));
    assert_eq!(action(SpeedTestState::Idle), Some(SPEEDTEST_START_ID));
    assert_eq!(action(SpeedTestState::Uploading), Some(SPEEDTEST_CANCEL_ID));
    assert_eq!(action(SpeedTestState::Failed), Some(SPEEDTEST_RUN_AGAIN_ID));
}

#[test]
fn details_stay_folded_until_opened() {
    let result = SpeedTestResult {
        down_bps: 7_000_000,
        up_bps: 1_000_000,
        per_stream_bps: vec![1_000_000, 2_000_000, 4_000_000],
        ..Default::default()
    };
    let bars = |blocks: &[FlyoutBlock]| -> Vec<f32> {
        blocks
            .iter()
            .filter_map(|b| match b {
                FlyoutBlock::ProgressBar { ratio, .. } => Some(*ratio),
                _ => None,
            })
            .collect()
    };
    let folded = speedtest_blocks(SpeedTestState::Finished, Some(&result), false, true);
    assert!(folded.iter().any(
        |b| matches!(b, FlyoutBlock::GlyphActionRow { id, .. } if *id == SPEEDTEST_DETAILS_ID)
    ));
    assert_eq!(bars(&folded), Vec::<f32>::new());
    let open = speedtest_blocks(SpeedTestState::Finished, Some(&result), true, true);
    let ratios = bars(&open);
    assert_eq!(ratios.len(), 3);
    assert!((ratios[0] - 0.25).abs() < 0.01);
    assert!((ratios[2] - 1.00).abs() < 0.01);
}

#[test]
fn no_result_shows_only_the_status_and_action() {
    assert_eq!(
        speedtest_blocks(SpeedTestState::Idle, None, true, false).len(),
        2
    );
}

#[test]
fn librespeed_entries_build_request_paths() {
    let servers = parse_librespeed_servers(
        r#"[
            {"name":"Frankfurt","server":"//fra.example.net/","dlURL":"garbage.php","ulURL":"empty.php"},
            {"name":"Nested","server":"http://speed.example.org:8080/ls/","dlURL":"backend/garbage.php","ulURL":"backend/empty.php"},
            {"name":"","server":"https://broken.example/","dlURL":"garbage.php","ulURL":"empty.php"},
            {"name":"No url"}
        ]"#,
    );
    assert_eq!(servers.len(), 2);
    let fra = &servers[0];
    assert_eq!(fra.host, "fra.example.net");
    assert!(fra.secure);
    assert_eq!(fra.download_request(), "/garbage.php?ckSize=25");
    assert_eq!(fra.upload_path, "/empty.php");
    let nested = &servers[1];
    assert_eq!((nested.port, nested.secure), (8080, false));
    assert_eq!(
        nested.download_request(),
        "/ls/backend/garbage.php?ckSize=25"
    );
    assert_eq!(nested.upload_path, "/ls/backend/empty.php");
}

#[test]
fn server_setting_round_trips_and_defaults_to_cloudflare() {
    assert_eq!(
        SpeedTestServer::from_setting(None),
        SpeedTestServer::cloudflare()
    );
    assert_eq!(
        SpeedTestServer::from_setting(Some(&serde_json::Value::Null)),
        SpeedTestServer::cloudflare()
    );
    assert_eq!(
        SpeedTestServer::cloudflare().setting_value(),
        serde_json::Value::Null
    );
    let servers = parse_librespeed_servers(
        r#"[{"name":"Tokyo","server":"https://tyo.example.jp/","dlURL":"garbage.php","ulURL":"empty.php"}]"#,
    );
    let saved = servers[0].setting_value();
    assert_eq!(SpeedTestServer::from_setting(Some(&saved)), servers[0]);
}

#[test]
fn cloudflare_downloads_stay_below_its_request_limit() {
    let path = SpeedTestServer::cloudflare().download_request();
    let bytes: u64 = path
        .rsplit('=')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(u64::MAX);
    assert!(bytes < 100_000_000, "{path}");
}

#[test]
fn malformed_server_list_is_empty() {
    assert_eq!(parse_librespeed_servers("<html>"), Vec::new());
}

#[test]
fn streams_are_timed_from_their_first_byte_within_the_hard_stop() {
    let start = Instant::now();
    let window = Duration::from_millis(TEST_WINDOW_MS);
    assert_eq!(stream_end(start, None), start + window + SETUP_GRACE);
    let early = start + Duration::from_secs(2);
    assert_eq!(stream_end(start, Some(early)), early + window);
    let late = start + window + Duration::from_secs(1);
    assert_eq!(stream_end(start, Some(late)), start + window + SETUP_GRACE);
}

#[test]
fn a_stream_without_data_has_no_rate() {
    let start = Instant::now();
    assert_eq!(stream_rate(1_000, None, start), 0);
    let rate = stream_rate(2_000_000, Some(start), start + Duration::from_secs(2));
    assert!((999_000..=1_001_000).contains(&rate), "{rate}");
}
