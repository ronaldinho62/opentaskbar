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

/// The action bar comes last; the provider tabs above it are a bar too.
fn status_action(blocks: &[FlyoutBlock]) -> Option<u32> {
    blocks.iter().rev().find_map(|b| match b {
        FlyoutBlock::ButtonBar(buttons) => buttons.first().map(|button| button.0),
        _ => None,
    })
}

fn ranked(name: &str, host: &str, ping_ms: Option<u32>) -> RankedServer {
    let entry = serde_json::json!({
        "name": name,
        "server": format!("https://{host}/"),
        "dlURL": "garbage.php",
        "ulURL": "empty.php",
    });
    RankedServer {
        server: SpeedTestServer::from_librespeed_entry(&entry).unwrap_or_default(),
        ping_ms,
    }
}

struct Fixture {
    server: SpeedTestServer,
    servers: SpeedTestServerList,
    choices: Vec<RankedServer>,
}

impl Fixture {
    fn new(server: SpeedTestServer, servers: SpeedTestServerList, all: bool) -> Self {
        let choices = servers.choices(&server, all);
        Self {
            server,
            servers,
            choices,
        }
    }

    fn blocks(
        &self,
        state: SpeedTestState,
        result: Option<&SpeedTestResult>,
        panel: SpeedTestPanel,
    ) -> Vec<FlyoutBlock> {
        speedtest_blocks(
            state,
            result,
            &SpeedTestView {
                panel,
                server: &self.server,
                choices: &self.choices,
                servers: &self.servers,
                is_dark: true,
            },
        )
    }
}

fn open_panel() -> SpeedTestPanel {
    SpeedTestPanel {
        open: true,
        ..Default::default()
    }
}

fn action_row_ids(blocks: &[FlyoutBlock]) -> Vec<u32> {
    blocks
        .iter()
        .filter_map(|b| match b {
            FlyoutBlock::GlyphActionRow { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

fn cloudflare_fixture() -> Fixture {
    Fixture::new(
        SpeedTestServer::cloudflare(),
        SpeedTestServerList::default(),
        false,
    )
}

#[test]
fn folded_section_is_one_row_with_the_last_result() {
    let fixture = cloudflare_fixture();
    let result = SpeedTestResult {
        down_bps: 9_000_000,
        up_bps: 2_000_000,
        ..Default::default()
    };
    let blocks = fixture.blocks(
        SpeedTestState::Finished,
        Some(&result),
        SpeedTestPanel::default(),
    );
    assert_eq!(blocks.len(), 1);
    let FlyoutBlock::GlyphActionRow { id, subtitle, .. } = &blocks[0] else {
        panic!("expected the section row");
    };
    assert_eq!(*id, SPEEDTEST_SECTION_ID);
    let subtitle = subtitle.clone().unwrap_or_default();
    assert!(
        subtitle.contains("72.0 Mbit/s") && subtitle.contains("16.0 Mbit/s"),
        "{subtitle}"
    );
}

#[test]
fn status_action_follows_the_state() {
    let fixture = cloudflare_fixture();
    let action = |state| status_action(&fixture.blocks(state, None, open_panel()));
    assert_eq!(action(SpeedTestState::Idle), Some(SPEEDTEST_START_ID));
    assert_eq!(action(SpeedTestState::Uploading), Some(SPEEDTEST_CANCEL_ID));
    assert_eq!(action(SpeedTestState::Failed), Some(SPEEDTEST_RUN_AGAIN_ID));
}

#[test]
fn details_stay_folded_until_opened() {
    let fixture = cloudflare_fixture();
    let result = SpeedTestResult {
        down_bps: 7_000_000,
        up_bps: 1_000_000,
        ..Default::default()
    };
    let tiles = |blocks: &[FlyoutBlock]| {
        blocks
            .iter()
            .filter(|b| matches!(b, FlyoutBlock::MetricTiles(_)))
            .count()
    };
    let folded = fixture.blocks(SpeedTestState::Finished, Some(&result), open_panel());
    assert_eq!(
        action_row_ids(&folded),
        [SPEEDTEST_SECTION_ID, SPEEDTEST_DETAILS_ID]
    );
    assert_eq!(tiles(&folded), 1);
    let open = fixture.blocks(
        SpeedTestState::Finished,
        Some(&result),
        SpeedTestPanel {
            details_open: true,
            ..open_panel()
        },
    );
    assert_eq!(tiles(&open), 2);
}

#[test]
fn librespeed_tab_lists_servers_closest_first_and_says_while_loading() {
    let fixture = cloudflare_fixture();
    let panel = SpeedTestPanel {
        provider: Some(SpeedTestProvider::LibreSpeed),
        ..open_panel()
    };
    let blocks = fixture.blocks(SpeedTestState::Idle, None, panel);
    assert!(blocks.iter().any(|b| matches!(b, FlyoutBlock::Note(_))));

    let list = SpeedTestServerList::Loaded(vec![
        ranked("Near", "near.example", Some(12)),
        ranked("Mid", "mid.example", Some(40)),
        ranked("Gone", "gone.example", None),
    ]);
    let fixture = Fixture::new(SpeedTestServer::cloudflare(), list, false);
    let blocks = fixture.blocks(SpeedTestState::Idle, None, panel);
    let rows: Vec<(String, Option<String>)> = blocks
        .iter()
        .filter_map(|b| match b {
            FlyoutBlock::GlyphActionRow {
                id, title, badge, ..
            } if *id >= SPEEDTEST_SERVER_BASE_ID => Some((title.clone(), badge.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Near".to_owned(), Some("12 ms".to_owned())),
            ("Mid".to_owned(), Some("40 ms".to_owned())),
            ("Gone".to_owned(), Some("—".to_owned())),
        ]
    );
}

#[test]
fn choices_keep_the_saved_server_and_shorten_the_list() {
    let list = SpeedTestServerList::Loaded(
        (0..8)
            .map(|i| ranked(&format!("S{i}"), &format!("s{i}.example"), Some(10 + i)))
            .collect(),
    );
    let saved = ranked("Far", "far.example", None).server;
    let names = |choices: Vec<RankedServer>| {
        choices
            .into_iter()
            .map(|entry| entry.server.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(list.choices(&saved, false)),
        ["S0", "S1", "S2", "S3", "Far"]
    );
    assert_eq!(list.choices(&saved, true).len(), 9);
    assert_eq!(list.best().map(|s| s.name.as_str()), Some("S0"));
    assert_eq!(
        names(list.choices(&SpeedTestServer::cloudflare(), false)).len(),
        SERVER_SHORT_LIST
    );
}

#[test]
fn ranking_puts_unreachable_servers_last() {
    // Port 9 on an unroutable documentation address never answers; a local
    // listener accepts the connect from its backlog.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a local port");
    let port = listener.local_addr().expect("local address").port();
    let unreachable = ranked("Nowhere", "192.0.2.1:9", None).server;
    let reachable = ranked("Here", &format!("127.0.0.1:{port}"), None).server;
    let ranked = rank_by_ping(vec![unreachable.clone(), reachable.clone()]);
    let order: Vec<_> = ranked
        .iter()
        .map(|entry| (&entry.server, entry.ping_ms.is_some()))
        .collect();
    assert_eq!(order, [(&reachable, true), (&unreachable, false)]);
    assert_eq!(rank_by_ping(Vec::new()), []);
}

#[test]
fn settings_choices_list_cloudflare_once() {
    let names: Vec<String> = server_choices(&SpeedTestServer::cloudflare(), &[])
        .into_iter()
        .map(|server| server.name)
        .collect();
    assert_eq!(names, ["Cloudflare"]);
}

#[test]
fn a_finished_fetch_without_servers_fails() {
    let (sender, receiver) = mpsc::channel();
    let mut list = SpeedTestServerList::Loading(receiver);
    assert!(!list.poll());
    sender.send(Vec::new()).unwrap_or_default();
    assert!(list.poll());
    assert!(matches!(list, SpeedTestServerList::Failed));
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

#[test]
fn streams_running_one_after_another_do_not_add_up() {
    let start = Instant::now();
    let at = |secs| start + Duration::from_secs(secs);
    // Two 5 s streams of 10 MB each, back to back: 20 MB over 10 s.
    let rate = combined_rate(&[
        StreamSample {
            bytes: 10_000_000,
            first: Some(at(0)),
            end: at(5),
        },
        StreamSample {
            bytes: 10_000_000,
            first: Some(at(5)),
            end: at(10),
        },
        StreamSample {
            bytes: 0,
            first: None,
            end: at(11),
        },
    ]);
    assert_eq!(rate, 2_000_000);
    assert_eq!(combined_rate(&[]), 0);
}
