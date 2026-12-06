use super::*;
use std::sync::atomic::AtomicUsize;

static TEST_ID: AtomicUsize = AtomicUsize::new(0);
static GATE_SERIAL: Mutex<()> = Mutex::new(());

#[test]
fn watchdog_copy_uses_the_shared_appdata_folder() {
    let path = opentaskbar_core::paths::watchdog_path();
    assert_eq!(path.file_name().unwrap(), "OpenTaskbarWatchdog.exe");
    assert_eq!(
        path.parent(),
        Some(opentaskbar_core::paths::shared_app_data_dir().as_path())
    );
}

fn test_event(tag: &str, manual_reset: bool) -> EventHandle {
    let id = TEST_ID.fetch_add(1, Ordering::Relaxed);
    let name = format!(
        r"Local\OpenTaskbar.WatchdogTest.{tag}.{}.{id}",
        std::process::id()
    );
    create_event(&name, manual_reset).expect("named test event must be created")
}

fn is_signalled(event: &EventHandle) -> bool {
    // SAFETY: owned event handle; zero timeout never blocks.
    unsafe { WaitForSingleObject(event.raw, 0) == WAIT_OBJECT_0 }
}

fn wait_signalled(event: &EventHandle, timeout: Duration) -> bool {
    // SAFETY: owned event handle; bounded wait.
    unsafe {
        WaitForSingleObject(
            event.raw,
            timeout.as_millis().min(u128::from(u32::MAX)) as u32,
        ) == WAIT_OBJECT_0
    }
}

fn reset_event(event: &EventHandle) -> bool {
    // SAFETY: manual-reset event owned for the lifetime of this value.
    unsafe { ResetEvent(event.raw) != 0 }
}

#[test]
fn parses_only_well_formed_watchdog_arguments() {
    let arg = watchdog_arg(4242, "0f3a9c1122334455");
    assert_eq!(arg, "--watchdog=4242:0f3a9c1122334455");
    assert_eq!(
        parse_watchdog_arg(&arg),
        Some((4242, "0f3a9c1122334455".to_owned()))
    );
    // reference Guid.NewGuid().ToString("N") must be accepted too.
    let guid = "0f3a9c1122334455aabbccddeeff0011";
    assert!(is_reference_guid_token(guid));
    assert_eq!(
        parse_watchdog_arg(&watchdog_arg(99, guid)),
        Some((99, guid.to_owned()))
    );
    assert!(!is_reference_guid_token(&guid[..31]));
    assert!(!is_reference_guid_token(&format!("{guid}0")));
    // Accepts upper/lower-case hex, but nothing else.
    assert!(parse_watchdog_arg("--watchdog=1:ABCDEF0123456789").is_some());
    assert!(parse_watchdog_arg("--watchdog=4294967295:ABCDEF0123456789").is_some());
    // The C parser accepts the same two lengths and character class.
    for bad in [
        "",
        "--watchdog=",
        "watchdog=1:abc",
        "--watchdog=0:abcdef0123456789",
        "--watchdog=pid:abcdef0123456789",
        "--watchdog=1:",
        "--watchdog=1:ABCDEF",
        "--watchdog=1:abcdef012345678901234567890123456789",
        "--watchdog=1:zzzzzzzzzzzzzzzz",
        "--watchdog=1:2:3",
        "--watchdog=4294967296:abcdef",
        "--watchdog=-1:abcdef",
        "--other=1:abcdef",
    ] {
        assert_eq!(parse_watchdog_arg(bad), None, "must reject {bad:?}");
    }
}

#[test]
fn clean_exit_is_manual_reset_but_heartbeat_is_auto_reset() {
    let manual = test_event("manual", true);
    assert!(!is_signalled(&manual));
    assert!(manual.signal());
    assert!(is_signalled(&manual));
    assert!(is_signalled(&manual), "manual event stays signalled");
    assert!(reset_event(&manual));
    assert!(!is_signalled(&manual));

    let auto = test_event("auto", false);
    assert!(!is_signalled(&auto));
    assert!(auto.signal());
    assert!(wait_signalled(&auto, Duration::from_millis(20)));
    // Auto-reset is consumed by the wait: a second wait times out. The C
    // watchdog relies on this to detect missed heartbeats.
    assert!(!wait_signalled(&auto, Duration::from_millis(20)));
    assert!(auto.signal());
    assert!(is_signalled(&auto));
    assert!(!is_signalled(&auto), "consumed by the liveness check");
}

#[cfg(not(feature = "store"))]
#[test]
fn watchdog_binary_refresh_is_byte_exact_and_app_dir_wins() {
    assert!(needs_watchdog_refresh(None, WATCHDOG_BYTES));
    assert!(!needs_watchdog_refresh(
        Some(WATCHDOG_BYTES),
        WATCHDOG_BYTES
    ));
    let mut same_length = WATCHDOG_BYTES.to_vec();
    if let Some(byte) = same_length.first_mut() {
        *byte ^= 0xFF;
    }
    assert!(needs_watchdog_refresh(Some(&same_length), WATCHDOG_BYTES));

    let unique = format!(
        "ot-watchdog-select-{}",
        TEST_ID.fetch_add(1, Ordering::Relaxed)
    );
    let app_exe = std::env::temp_dir().join(format!("{unique}-app.exe"));
    let stale_exe = std::env::temp_dir().join(format!("{unique}-stale.exe"));
    let missing = std::env::temp_dir().join(format!("{unique}-missing.exe"));
    let data_exe = std::env::temp_dir().join(format!("{unique}-data.exe"));
    fs::write(&app_exe, WATCHDOG_BYTES).expect("temp app-dir exe must be writable");
    fs::write(&stale_exe, b"stale").expect("temp stale exe must be writable");
    assert_eq!(
        select_watchdog_path(Some(app_exe.clone()), data_exe.clone()),
        app_exe
    );
    // A missing or non-identical app-dir binary falls back to the
    // materialized copy instead of silently running wrong code.
    assert_eq!(
        select_watchdog_path(Some(missing), data_exe.clone()),
        data_exe
    );
    assert_eq!(
        select_watchdog_path(Some(stale_exe.clone()), data_exe.clone()),
        data_exe
    );
    let _ = fs::remove_file(&app_exe);
    let _ = fs::remove_file(&stale_exe);
}

#[cfg(feature = "store")]
#[test]
fn store_watchdog_uses_packaged_side_by_side_binary_only() {
    let unique = format!(
        "ot-watchdog-store-{}",
        TEST_ID.fetch_add(1, Ordering::Relaxed)
    );
    let packaged = std::env::temp_dir().join(format!("{unique}-packaged.exe"));
    let missing = std::env::temp_dir().join(format!("{unique}-missing.exe"));
    std::fs::write(&packaged, b"MZ").expect("temp packaged exe must be writable");

    assert_eq!(
        select_packaged_watchdog_path(Some(packaged.clone())),
        Some(packaged.clone())
    );
    assert_eq!(select_packaged_watchdog_path(Some(missing)), None);
    assert_eq!(select_packaged_watchdog_path(None), None);

    let _ = std::fs::remove_file(&packaged);
}

#[test]
fn heartbeat_thread_pulses_until_stopped() {
    let heartbeat = test_event("heartbeat", false);
    let stop = Arc::new(AtomicBool::new(false));
    let thread = spawn_heartbeat(
        heartbeat.clone(),
        Arc::clone(&stop),
        Duration::from_millis(20),
    )
    .expect("heartbeat thread must spawn");

    assert!(
        wait_signalled(&heartbeat, Duration::from_secs(5)),
        "heartbeat must signal the named event"
    );
    // Auto-reset: the C watchdog's timeout loop sees a fresh pulse each time.
    assert!(!is_signalled(&heartbeat), "pulse was consumed by the wait");
    stop.store(true, Ordering::Relaxed);
    thread.join().expect("heartbeat thread must stop cleanly");

    thread::sleep(Duration::from_millis(80));
    assert!(!is_signalled(&heartbeat), "no pulse after stop");
}

#[test]
fn clean_exit_stops_heartbeat_before_signalling() {
    let heartbeat = test_event("clean-hb", false);
    let clean_exit = test_event("clean-exit", true);
    let stop = Arc::new(AtomicBool::new(false));
    let thread = spawn_heartbeat(
        heartbeat.clone(),
        Arc::clone(&stop),
        Duration::from_millis(20),
    );
    let mut state = WatchdogState {
        clean_exit: clean_exit.clone(),
        heartbeat,
        stop: Arc::clone(&stop),
        pulse_thread: thread,
    };

    assert!(!is_signalled(&clean_exit));
    assert!(stop_heartbeat_and_signal(&mut state));
    assert!(stop.load(Ordering::Relaxed), "heartbeat stop flag set");
    assert!(state.pulse_thread.is_none(), "thread joined and taken");
    assert!(is_signalled(&clean_exit), "clean-exit event signalled");
}

#[test]
fn clean_exit_signal_waits_for_verified_restore() {
    let _serial = GATE_SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let clean_exit = test_event("gate-clean", true);
    let heartbeat = test_event("gate-heartbeat", false);
    *WATCHDOG
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(WatchdogState {
        clean_exit: clean_exit.clone(),
        heartbeat,
        stop: Arc::new(AtomicBool::new(false)),
        pulse_thread: None,
    });

    // The legacy call in main.rs runs before restoration: it must not
    // consume the watchdog or signal a clean exit.
    set_restore_verified(false);
    assert!(!clean_exit_permitted(false));
    notify_clean_exit();
    assert!(is_armed(), "watchdog must remain armed before verification");
    assert!(!is_signalled(&clean_exit));

    // end_replacement verifies first; only then may the signal be sent.
    set_restore_verified(true);
    assert!(clean_exit_permitted(true));
    notify_clean_exit();
    assert!(is_signalled(&clean_exit));
    assert!(
        !is_armed(),
        "verified clean exit consumes the watchdog slot"
    );

    // A later failed restore must not leave a stale authorization behind.
    set_restore_verified(false);
    assert!(!is_restore_verified());
}

#[test]
fn native_watchdog_restores_a_hidden_taskbar_without_a_journal() {
    let source = include_str!("../../../../tools/watchdog/watchdog.c");
    let restore = source
        .split("static void RestoreNativeTaskbars")
        .nth(1)
        .expect("RestoreNativeTaskbars must exist");
    let fallback = restore
        .split("if (!journalLoaded)")
        .nth(1)
        .expect("a missing journal must have an explicit fallback");
    let visible_check = fallback
        .find("IsWindowVisible(hPrimary)")
        .expect("the fallback must check whether the taskbar is hidden");
    let default_state = fallback
        .find("state = 0;")
        .expect("a hidden taskbar is restored with the default state");
    assert!(visible_check < default_state);
    // The restore loop (ABM_SETSTATE + SW_SHOW) runs after the fallback.
    let show = restore.find("ShowWindow(hPrimary, SW_SHOW)").unwrap();
    assert!(restore.find("if (!journalLoaded)").unwrap() < show);
}
