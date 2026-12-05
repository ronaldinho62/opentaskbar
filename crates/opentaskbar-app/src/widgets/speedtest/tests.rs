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
fn result_aggregates_streams() {
    let result = SpeedTestResult {
        per_stream_bps: vec![100, 200, 300, 400, 500, 600],
        ..Default::default()
    };
    assert_eq!(result.aggregate_bps(), 2100);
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
    controller.running = Some(RunningTest { cancel, handle });
    controller.state = SpeedTestState::MeasuringPing;
    controller.cancel();
    assert!(controller.running.is_none());
    assert_eq!(controller.reaper.len(), 1);
    assert_eq!(controller.state, SpeedTestState::Cancelled);
    for _ in 0..100 {
        controller.poll(Instant::now(), None);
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
        handle: thread::spawn(|| panic!("worker failed")),
    });
    controller.state = SpeedTestState::Downloading;
    for _ in 0..100 {
        if controller.poll(Instant::now(), None) {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(controller.state, SpeedTestState::Failed);
}

#[test]
fn flyout_buttons_match_state_and_scale_bars_by_max() {
    let idle = build_speedtest_flyout(SpeedTestState::Idle, None);
    assert!(
        idle.blocks
            .iter()
            .any(|b| matches!(b, FlyoutBlock::ButtonBar(v) if v.len() == 1 && v[0].0 == 1))
    );
    let running = build_speedtest_flyout(SpeedTestState::Downloading, None);
    assert!(
        running
            .blocks
            .iter()
            .any(|b| matches!(b, FlyoutBlock::ButtonBar(v) if v.len() == 1 && v[0].0 == 2))
    );
    let res = SpeedTestResult {
        per_stream_bps: vec![1_000_000, 2_000_000, 4_000_000],
        ..Default::default()
    };
    let done = build_speedtest_flyout(SpeedTestState::Finished, Some(&res));
    let ratios: Vec<f32> = done
        .blocks
        .iter()
        .filter_map(|b| match b {
            FlyoutBlock::ProgressBar { ratio, .. } => Some(*ratio),
            _ => None,
        })
        .collect();
    assert_eq!(ratios.len(), 3);
    assert!((ratios[0] - 0.25).abs() < 0.01);
    assert!((ratios[1] - 0.50).abs() < 0.01);
    assert!((ratios[2] - 1.00).abs() < 0.01);
}
