use super::*;
use crate::ui::flyout::FlyoutBlock;
use crate::widgets::telemetry::{UptimeEndpoint, UptimeMood, UptimeSnapshot};

fn endpoint(url: &str, host: &str, status: Option<u32>, latency_ms: Option<u32>) -> UptimeEndpoint {
    UptimeEndpoint {
        url: url.to_owned(),
        host: host.to_owned(),
        status,
        latency_ms,
    }
}

fn healthy_snapshot() -> UptimeSnapshot {
    UptimeSnapshot {
        endpoints: vec![
            endpoint("https://a.com", "a.com", Some(200), Some(30)),
            endpoint("https://b.com", "b.com", Some(200), Some(56)),
            endpoint("https://c.com", "c.com", Some(301), Some(40)),
        ],
        checking: false,
    }
}

#[test]
fn chip_lines_show_ratio_and_average_latency() {
    let snapshot = healthy_snapshot();
    assert_eq!(uptime_chip_ratio(&snapshot), "3/3");
    assert_eq!(uptime_chip_latency(&snapshot), "42 ms");

    // Any down endpoint flips the ratio line to the localized DOWN badge; the
    // answered endpoints still carry their average latency.
    let mut down = healthy_snapshot();
    down.endpoints[1].status = Some(503);
    assert_eq!(uptime_chip_ratio(&down), loc::t("UptimeDownBadge"));
    assert_eq!(uptime_chip_latency(&down), "42 ms");

    // Unconfigured widget: idle dashes.
    let idle = UptimeSnapshot::default();
    assert_eq!(uptime_chip_ratio(&idle), "—");
    assert_eq!(uptime_chip_latency(&idle), "—");
}

#[test]
fn endpoint_rows_pick_the_status_glyph_by_health() {
    let healthy = endpoint("https://a.com", "a.com", Some(200), Some(30));
    assert_eq!(
        uptime_endpoint_glyph(&healthy, false).0,
        UPTIME_GLYPH_ALL_UP
    );
    let slow = endpoint("https://b.com", "b.com", Some(200), Some(501));
    assert_eq!(uptime_endpoint_glyph(&slow, false).0, UPTIME_GLYPH_DEGRADED);
    let down = endpoint("https://c.com", "c.com", Some(503), Some(40));
    assert_eq!(uptime_endpoint_glyph(&down, false).0, UPTIME_GLYPH_DOWN);
    assert_eq!(uptime_status_badge(&down), "503");
    assert_eq!(
        uptime_status_badge(&endpoint("https://x.com", "x.com", None, None)),
        "—"
    );
    assert_eq!(uptime_endpoint_latency(&healthy), "30 ms");
    assert_eq!(
        uptime_endpoint_latency(&endpoint("https://x.com", "x.com", Some(200), None)),
        "—"
    );
}

#[test]
fn hero_title_follows_the_overall_mood() {
    let snapshot = healthy_snapshot();
    assert_eq!(
        uptime_hero_title(UptimeMood::AllUp, &snapshot),
        loc::t("UptimeAllOperational")
    );
    let mut down = healthy_snapshot();
    down.endpoints[1].status = Some(503);
    assert_eq!(
        uptime_hero_title(UptimeMood::Down, &down),
        loc::t_fmt("UptimeEndpointsDown", &["1", "3"])
    );
    assert_eq!(
        uptime_hero_title(UptimeMood::Degraded, &snapshot),
        loc::t("UptimeDegradedLatency")
    );
    let idle = UptimeSnapshot::default();
    assert_eq!(
        uptime_hero_title(UptimeMood::Idle, &idle),
        loc::t("WidgetUptime")
    );
}

#[test]
fn chart_series_normalize_against_the_degraded_threshold() {
    // Sub-threshold peaks scale against the 500 ms threshold, not the peak.
    let series = uptime_chart_series(&[100, 250, 500]);
    assert_eq!(series, vec![0.2, 0.5, 1.0]);
    // Peaks above the threshold clamp to 1.0 at the peak sample.
    let series = uptime_chart_series(&[500, 750]);
    assert_eq!(series, vec![500.0 / 750.0, 1.0]);
    assert_eq!(uptime_chart_series(&[]), Vec::<f32>::new());
}

#[test]
fn flyout_wires_the_mood_atmosphere_rows_and_buttons() {
    let snapshot = healthy_snapshot();
    let hosts: Vec<String> = snapshot
        .endpoints
        .iter()
        .map(|endpoint| endpoint.host.clone())
        .collect();
    let history: Vec<Vec<u32>> = snapshot
        .endpoints
        .iter()
        .map(|endpoint| vec![endpoint.latency_ms.unwrap_or(0); 3])
        .collect();
    let spec = build_uptime_flyout(&snapshot, &history, &hosts, true);
    assert_eq!(
        spec.atmosphere,
        Some(SurfaceAtmosphere::Uptime(UptimeMood::AllUp))
    );
    // Hero header with the overall headline and the average latency value.
    let FlyoutBlock::HeroHeader {
        title, right_value, ..
    } = &spec.blocks[0]
    else {
        panic!("first block must be the hero header");
    };
    assert_eq!(title, &loc::t("UptimeAllOperational"));
    assert_eq!(right_value.as_deref(), Some("42 ms"));
    // Per-endpoint GlyphStatRows with hostname, HTTP badge and latency.
    let rows: Vec<_> = spec
        .blocks
        .iter()
        .filter(|block| matches!(block, FlyoutBlock::GlyphStatRow { .. }))
        .collect();
    assert_eq!(rows.len(), 3);
    // Latency sparkline chart colored by the mood.
    assert!(
        spec.blocks
            .iter()
            .any(|block| matches!(block, FlyoutBlock::Chart { .. }))
    );
    // Check now + Settings buttons.
    let FlyoutBlock::ButtonBar(buttons) = spec
        .blocks
        .iter()
        .rev()
        .find(|block| matches!(block, FlyoutBlock::ButtonBar(_)))
        .expect("flyout has a button bar")
    else {
        panic!("button bar");
    };
    assert!(
        buttons
            .iter()
            .any(|(_, label, _)| label == &loc::t("UptimeCheckNow"))
    );
    assert!(
        buttons
            .iter()
            .any(|(_, label, _)| label == &loc::t("Settings"))
    );
}

#[test]
fn idle_flyout_shows_the_configuration_hint() {
    let spec = build_uptime_flyout(&UptimeSnapshot::default(), &[], &[], false);
    assert_eq!(
        spec.atmosphere,
        Some(SurfaceAtmosphere::Uptime(UptimeMood::Idle))
    );
    assert!(spec.blocks.iter().any(
        |block| matches!(block, FlyoutBlock::Note(note) if note == &loc::t("UptimeIdleHint"))
    ));
    // Without endpoints there is no "Check now" button.
    let has_check_now = spec.blocks.iter().any(|block| match block {
        FlyoutBlock::ButtonBar(buttons) => buttons
            .iter()
            .any(|(_, label, _)| label == &loc::t("UptimeCheckNow")),
        _ => false,
    });
    assert!(!has_check_now);
}

#[test]
fn runtime_uptime_flyout_reads_the_shared_cache() {
    let runtime = crate::widgets::WidgetRuntime::default();
    let spec = runtime.uptime_flyout(true);
    assert_eq!(
        spec.atmosphere,
        Some(SurfaceAtmosphere::Uptime(UptimeMood::Idle))
    );
    // A recorded sweep is reflected in the built flyout without network access.
    let snapshot = healthy_snapshot();
    runtime
        .uptime
        .lock()
        .unwrap()
        .record(snapshot.endpoints.clone());
    let spec = runtime.uptime_flyout(true);
    let FlyoutBlock::HeroHeader { right_value, .. } = &spec.blocks[0] else {
        panic!("hero header");
    };
    assert_eq!(right_value.as_deref(), Some("42 ms"));
}
