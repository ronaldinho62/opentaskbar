use super::*;

fn endpoint(url: &str, status: Option<u32>, latency_ms: Option<u32>) -> UptimeEndpoint {
    UptimeEndpoint {
        url: url.to_owned(),
        host: uptime_host(url).unwrap_or_default(),
        status,
        latency_ms,
    }
}

#[test]
fn url_validation_accepts_http_and_https_with_optional_ports() {
    assert!(valid_uptime_url("https://example.com"));
    assert!(valid_uptime_url("http://example.com"));
    assert!(valid_uptime_url("https://example.com/status"));
    assert!(valid_uptime_url("https://example.com:8443/health?probe=1"));
    assert!(valid_uptime_url("https://api.example.com/v1"));

    assert!(!valid_uptime_url("ftp://example.com"));
    assert!(!valid_uptime_url("example.com"));
    assert!(!valid_uptime_url("https://"));
    assert!(!valid_uptime_url("https://localhost"));
    assert!(!valid_uptime_url("https://user:pass@example.com"));
    assert!(!valid_uptime_url("https://example.com/not a path"));
    assert!(!valid_uptime_url(""));
}

#[test]
fn split_url_resolves_scheme_default_ports_and_path() {
    let (secure, host, port, path) =
        split_uptime_url("https://Example.com").expect("valid https url");
    assert!(secure);
    assert_eq!(host, "example.com");
    assert_eq!(port, 443);
    assert_eq!(path, "/");

    let (secure, host, port, path) =
        split_uptime_url("http://api.example.com:8080/v1/status").expect("valid http url");
    assert!(!secure);
    assert_eq!(host, "api.example.com");
    assert_eq!(port, 8080);
    assert_eq!(path, "/v1/status");
}

#[test]
fn sanitize_trims_dedupes_and_caps_the_endpoint_list() {
    let urls: Vec<String> = vec![
        " https://a.com ".to_owned(),
        "HTTPS://A.COM/".to_owned(),
        "not-a-url".to_owned(),
        "https://b.com".to_owned(),
        "https://c.com".to_owned(),
        "https://d.com".to_owned(),
        "https://e.com".to_owned(),
        "https://f.com".to_owned(),
        "https://g.com".to_owned(),
        "https://h.com".to_owned(),
        "https://i.com".to_owned(),
    ];
    let kept = sanitize_uptime_urls(&urls);
    assert_eq!(kept.len(), UPTIME_MAX_ENDPOINTS);
    // The case-insensitive duplicate collapses into the first spelling.
    assert_eq!(kept[0], "https://a.com");
    assert!(
        !kept
            .iter()
            .any(|url| url.eq_ignore_ascii_case("https://i.com"))
    );
    assert_eq!(sanitize_uptime_urls(&[]), Vec::<String>::new());
    assert_eq!(
        sanitize_uptime_urls(&[String::new(), "x".to_owned()]),
        Vec::<String>::new()
    );
}

#[test]
fn mood_classification_covers_idle_degraded_down_and_all_up() {
    // No endpoints configured: idle standby.
    assert_eq!(classify_uptime_mood(&[]), UptimeMood::Idle);

    // Everything answered quickly: all up.
    let healthy = vec![
        endpoint("https://a.com", Some(200), Some(42)),
        endpoint("https://b.com", Some(301), Some(90)),
    ];
    assert_eq!(classify_uptime_mood(&healthy), UptimeMood::AllUp);

    // High latency past the threshold: degraded.
    let slow = vec![
        endpoint("https://a.com", Some(200), Some(42)),
        endpoint(
            "https://b.com",
            Some(200),
            Some(UPTIME_DEGRADED_LATENCY_MS + 1),
        ),
    ];
    assert_eq!(classify_uptime_mood(&slow), UptimeMood::Degraded);
    let exactly_at_threshold = vec![endpoint("https://a.com", Some(200), Some(500))];
    assert_eq!(
        classify_uptime_mood(&exactly_at_threshold),
        UptimeMood::AllUp
    );

    // Unreachable or 5xx endpoints: down, even when others answer fast.
    assert_eq!(
        classify_uptime_mood(&[endpoint("https://a.com", None, None)]),
        UptimeMood::Down
    );
    assert_eq!(
        classify_uptime_mood(&[endpoint("https://a.com", Some(503), Some(30))]),
        UptimeMood::Down
    );
    // A 404 is a reachable-but-broken path: not an outage, but also not healthy.
    assert_eq!(
        classify_uptime_mood(&[endpoint("https://a.com", Some(404), Some(30))]),
        UptimeMood::AllUp
    );
}

#[test]
fn endpoint_down_and_slow_predicates_match_transport_and_server_failures() {
    assert!(endpoint("https://a.com", None, None).is_down());
    assert!(endpoint("https://a.com", Some(500), Some(10)).is_down());
    assert!(endpoint("https://a.com", Some(503), Some(10)).is_down());
    assert!(!endpoint("https://a.com", Some(200), Some(10)).is_down());
    assert!(!endpoint("https://a.com", Some(404), Some(10)).is_down());

    assert!(endpoint("https://a.com", Some(200), Some(501)).is_slow());
    assert!(!endpoint("https://a.com", Some(200), Some(499)).is_slow());
    assert!(!endpoint("https://a.com", None, None).is_slow());
}

#[test]
fn average_latency_only_counts_endpoints_that_answered() {
    let endpoints = vec![
        endpoint("https://a.com", Some(200), Some(30)),
        endpoint("https://b.com", Some(200), Some(50)),
        endpoint("https://c.com", None, None),
    ];
    assert_eq!(uptime_avg_latency(&endpoints), Some(40));
    assert_eq!(uptime_avg_latency(&[]), None);
    assert_eq!(
        uptime_avg_latency(&[endpoint("https://a.com", None, None)]),
        None
    );
}

#[test]
fn snapshot_summarizes_health_ratio_and_down_count() {
    let snapshot = UptimeSnapshot {
        endpoints: vec![
            endpoint("https://a.com", Some(200), Some(30)),
            endpoint("https://b.com", Some(503), Some(50)),
            endpoint("https://c.com", None, None),
        ],
        checking: false,
    };
    assert_eq!(snapshot.mood(), UptimeMood::Down);
    assert_eq!(snapshot.healthy_count(), 1);
    assert_eq!(snapshot.down_count(), 2);
    assert_eq!(snapshot.avg_latency_ms(), Some(40));

    let idle = UptimeSnapshot::default();
    assert_eq!(idle.mood(), UptimeMood::Idle);
    assert_eq!(idle.avg_latency_ms(), None);
}

#[test]
fn cache_keeps_a_rolling_history_per_endpoint() {
    let mut cache = UptimeCache::default();
    let url = "https://a.com";
    for latency in 1..=(UPTIME_HISTORY_LEN as u32 + 3) {
        cache.record(vec![endpoint(url, Some(200), Some(latency * 10))]);
    }
    let history = cache.history_for(url);
    assert_eq!(history.len(), UPTIME_HISTORY_LEN);
    // Oldest samples were dropped: the newest sample is the last one kept.
    assert_eq!(
        *history.last().unwrap(),
        (UPTIME_HISTORY_LEN as u32 + 3) * 10
    );
    assert_eq!(history[0], 40);

    // Removing the endpoint from the sweep drops its history entirely.
    cache.record(vec![endpoint("https://b.com", Some(200), Some(20))]);
    assert_eq!(cache.history_for(url), Vec::<u32>::new());
    assert_eq!(cache.history_for("https://b.com"), vec![20]);
    assert!(!cache.in_flight());
}

#[test]
fn poll_throttle_waits_for_the_interval_or_a_config_change() {
    // Fresh cache: a first sweep is due.
    assert!(uptime_poll_due(false, None, false));
    // While a sweep runs, nothing else starts.
    assert!(!uptime_poll_due(true, None, true));
    // Right after a completed sweep, the cadence gate holds — unless URLs changed.
    assert!(!uptime_poll_due(false, Some(Duration::from_secs(5)), false));
    assert!(uptime_poll_due(false, Some(Duration::from_secs(5)), true));
    assert!(uptime_poll_due(
        false,
        Some(Duration::from_secs(UPTIME_POLL_SECS)),
        false
    ));
}

#[test]
fn poll_uptime_spawns_nothing_without_configured_urls() {
    let cache = Arc::new(Mutex::new(UptimeCache::default()));
    poll_uptime(&cache, &[], true);
    let (in_flight, checking, endpoints) = {
        let guard = cache.lock().unwrap();
        (
            guard.in_flight(),
            guard.snapshot.checking,
            guard.snapshot.endpoints.clone(),
        )
    };
    assert!(!in_flight);
    assert!(!checking);
    assert_eq!(endpoints, Vec::<UptimeEndpoint>::new());
}

#[test]
fn poll_uptime_publishes_the_sweep_once_the_worker_finishes() {
    let cache = Arc::new(Mutex::new(UptimeCache::default()));
    let urls = vec!["https://a.com".to_owned(), "https://b.com".to_owned()];
    let probes = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&probes);
    poll_uptime_with(&cache, &urls, true, move |url| {
        seen.lock().unwrap().push(url.to_owned());
        endpoint(url, Some(200), Some(42))
    });
    let (in_flight, checking) = {
        let guard = cache.lock().unwrap();
        (guard.in_flight(), guard.snapshot.checking)
    };
    assert!(in_flight);
    assert!(checking);
    // The sweep finishes quickly with the injected probe.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        std::thread::sleep(Duration::from_millis(25));
        let still_running = cache.lock().unwrap().in_flight();
        if !still_running {
            break;
        }
        assert!(Instant::now() < deadline, "uptime sweep did not finish");
    }
    let (snapshot, histories) = {
        let guard = cache.lock().unwrap();
        let histories: Vec<_> = urls.iter().map(|url| guard.history_for(url)).collect();
        (guard.snapshot.clone(), histories)
    };
    assert!(!snapshot.checking);
    assert_eq!(snapshot.endpoints.len(), 2);
    assert_eq!(snapshot.mood(), UptimeMood::AllUp);
    assert_eq!(snapshot.avg_latency_ms(), Some(42));
    for history in histories {
        assert_eq!(history, vec![42]);
    }
    assert_eq!(probes.lock().unwrap().len(), 2);

    // A second forced sweep re-runs once the first worker has published; the
    // in-flight flag coalesces anything requested before that.
    poll_uptime_with(&cache, &urls, true, |_| {
        endpoint("https://a.com", None, None)
    });
    assert!(cache.lock().unwrap().in_flight());
}

#[test]
fn forced_poll_coalesces_while_in_flight_and_reset_discards_stale_worker() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    let cache = Arc::new(Mutex::new(UptimeCache::default()));
    let urls = vec!["https://a.com".to_owned()];
    let calls = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();

    let calls_worker = Arc::clone(&calls);
    poll_uptime_with(&cache, &urls, true, move |url| {
        calls_worker.fetch_add(1, Ordering::SeqCst);
        let _ = started_tx.send(());
        let _ = release_rx.recv();
        endpoint(url, Some(200), Some(33))
    });
    started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("worker started");

    // Forced poll while already in flight must coalesce instead of spawning a second worker.
    let calls_dup = Arc::clone(&calls);
    poll_uptime_with(&cache, &urls, true, move |url| {
        calls_dup.fetch_add(1, Ordering::SeqCst);
        endpoint(url, Some(200), Some(11))
    });

    // Resetting the cache while the worker is in flight must discard its result on completion.
    cache.lock().unwrap().reset();
    let _ = release_tx.send(());

    // Give the worker thread a moment to finish and hit the generation guard.
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let (in_flight, endpoints, history) = {
        let guard = cache.lock().unwrap();
        (
            guard.in_flight(),
            guard.snapshot.endpoints.clone(),
            guard.history_for("https://a.com"),
        )
    };
    assert!(!in_flight);
    assert_eq!(endpoints, Vec::<UptimeEndpoint>::new());
    assert_eq!(history, Vec::<u32>::new());
}

#[test]
fn mood_status_colors_stay_distinct_per_theme() {
    for dark in [true, false] {
        let all_up = UptimeMood::AllUp.status_color(dark);
        let degraded = UptimeMood::Degraded.status_color(dark);
        let down = UptimeMood::Down.status_color(dark);
        let idle = UptimeMood::Idle.status_color(dark);
        let distinct = [all_up, degraded, down, idle];
        for (idx, color) in distinct.iter().enumerate() {
            assert!(
                !distinct[..idx].contains(color),
                "mood colors must stay distinct (dark={dark})"
            );
        }
    }
}
