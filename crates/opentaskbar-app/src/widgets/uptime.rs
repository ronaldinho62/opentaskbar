//! Site Uptime Monitor widget: dock chip, live flyout and mood-driven atmosphere.
//!
//! The widget performs zero network traffic until it is enabled and at least one
//! validated URL is configured in `uptime_urls`; the polling engine itself lives
//! in `opentaskbar_widgets::telemetry` (see `telemetry/uptime.rs`).

use opentaskbar_core::i18n as loc;

use crate::dock::dynamic_island::SurfaceAtmosphere;
use crate::ui::flyout::FlyoutButton;
use crate::ui::flyout::{FlyoutBlock, FlyoutSpec};
use crate::widgets::telemetry::{
    UPTIME_DEGRADED_LATENCY_MS, UptimeEndpoint, UptimeMood, UptimeSnapshot,
};

/// Fluent glyphs for the overall mood and per-endpoint status rows.
pub const UPTIME_GLYPH_ALL_UP: u16 = 0xE73E;
pub const UPTIME_GLYPH_DEGRADED: u16 = 0xE7BA;
pub const UPTIME_GLYPH_DOWN: u16 = 0xE783;
pub const UPTIME_GLYPH_IDLE: u16 = 0xE774;

/// Dock chip status line: healthy ratio (`3/3`), the localized `DOWN` badge or `—`.
#[must_use]
pub fn uptime_chip_ratio(snapshot: &UptimeSnapshot) -> String {
    if snapshot.endpoints.is_empty() {
        "—".to_owned()
    } else if snapshot.down_count() > 0 {
        loc::t("UptimeDownBadge")
    } else {
        format!("{}/{}", snapshot.healthy_count(), snapshot.endpoints.len())
    }
}

/// Dock chip latency line: average latency in milliseconds, or `—`.
#[must_use]
pub fn uptime_chip_latency(snapshot: &UptimeSnapshot) -> String {
    snapshot
        .avg_latency_ms()
        .map_or_else(|| "—".to_owned(), |ms| format!("{ms} ms"))
}

/// Status glyph + color for one endpoint row / the overall hero.
#[must_use]
pub fn uptime_endpoint_glyph(endpoint: &UptimeEndpoint, is_dark: bool) -> (u16, (u8, u8, u8)) {
    if endpoint.is_down() {
        (UPTIME_GLYPH_DOWN, UptimeMood::Down.status_color(is_dark))
    } else if endpoint.is_slow() {
        (
            UPTIME_GLYPH_DEGRADED,
            UptimeMood::Degraded.status_color(is_dark),
        )
    } else {
        (UPTIME_GLYPH_ALL_UP, UptimeMood::AllUp.status_color(is_dark))
    }
}

/// HTTP status badge text for an endpoint row (`200`, `503` or the failure dash).
#[must_use]
pub fn uptime_status_badge(endpoint: &UptimeEndpoint) -> String {
    endpoint
        .status
        .map_or_else(|| "—".to_owned(), |status| status.to_string())
}

/// Per-endpoint latency text (`42 ms`, `501 ms` or `—`).
#[must_use]
pub fn uptime_endpoint_latency(endpoint: &UptimeEndpoint) -> String {
    endpoint
        .latency_ms
        .map_or_else(|| "—".to_owned(), |ms| format!("{ms} ms"))
}

/// The overall hero headline for the flyout, by mood.
#[must_use]
pub fn uptime_hero_title(mood: UptimeMood, snapshot: &UptimeSnapshot) -> String {
    match mood {
        UptimeMood::Idle => loc::t("WidgetUptime"),
        UptimeMood::AllUp => loc::t("UptimeAllOperational"),
        UptimeMood::Degraded => loc::t("UptimeDegradedLatency"),
        UptimeMood::Down => loc::t_fmt(
            "UptimeEndpointsDown",
            &[
                &snapshot.down_count().to_string(),
                &snapshot.endpoints.len().to_string(),
            ],
        ),
    }
}

/// Normalized rolling latency history for the flyout sparkline: samples are scaled
/// against the worse of the observed peak and the degraded threshold.
#[must_use]
pub fn uptime_chart_series(samples: &[u32]) -> Vec<f32> {
    let peak = samples
        .iter()
        .copied()
        .max()
        .unwrap_or(0)
        .max(UPTIME_DEGRADED_LATENCY_MS) as f32;
    samples
        .iter()
        .map(|&ms| (ms as f32 / peak).clamp(0.0, 1.0))
        .collect()
}

/// Live Site Uptime flyout: mood atmosphere, hero header, per-endpoint rows and a
/// latency sparkline, plus the `Check now` background probe.
#[allow(clippy::too_many_arguments)]
pub fn build_uptime_flyout(
    snapshot: &UptimeSnapshot,
    history: &[Vec<u32>],
    hosts: &[String],
    is_dark: bool,
) -> FlyoutSpec {
    let mood = snapshot.mood();
    let atmosphere = Some(SurfaceAtmosphere::Uptime(mood));
    let accent = mood.status_color(is_dark);
    let mut blocks = vec![FlyoutBlock::HeroHeader {
        glyph: match mood {
            UptimeMood::AllUp => UPTIME_GLYPH_ALL_UP,
            UptimeMood::Degraded => UPTIME_GLYPH_DEGRADED,
            UptimeMood::Down => UPTIME_GLYPH_DOWN,
            UptimeMood::Idle => UPTIME_GLYPH_IDLE,
        },
        glyph_color: accent,
        title: uptime_hero_title(mood, snapshot),
        subtitle: if snapshot.endpoints.is_empty() {
            None
        } else {
            Some(format!(
                "{} · {}/{}",
                loc::t("UptimeEndpointsLabel"),
                snapshot.healthy_count(),
                snapshot.endpoints.len()
            ))
        },
        right_value: snapshot.avg_latency_ms().map(|ms| format!("{ms} ms")),
    }];
    if snapshot.endpoints.is_empty() {
        blocks.push(FlyoutBlock::Note(loc::t("UptimeIdleHint")));
    } else {
        for endpoint in &snapshot.endpoints {
            let (glyph, glyph_color) = uptime_endpoint_glyph(endpoint, is_dark);
            blocks.push(FlyoutBlock::GlyphStatRow {
                glyph,
                glyph_color,
                icon: None,
                label: endpoint.host.clone(),
                detail: Some(format!("HTTP {}", uptime_status_badge(endpoint))),
                value: uptime_endpoint_latency(endpoint),
            });
        }
        // Rolling latency sparkline colored by the overall mood.
        if !history.is_empty() {
            blocks.push(FlyoutBlock::Chart {
                label: loc::t("UptimeLatencyHistory"),
                series: hosts
                    .iter()
                    .zip(history)
                    .map(|(host, samples)| (host.clone(), uptime_chart_series(samples)))
                    .collect(),
                accent,
            });
        }
    }
    blocks.push(FlyoutBlock::Separator);
    let mut buttons = Vec::new();
    if !snapshot.endpoints.is_empty() {
        buttons.push(FlyoutButton::new(
            1,
            if snapshot.checking {
                loc::t("UptimeChecking")
            } else {
                loc::t("UptimeCheckNow")
            },
            false,
        ));
    }
    buttons.push(FlyoutButton::new(2, loc::t("Settings"), false).with_glyph(0xE713));
    blocks.push(FlyoutBlock::ButtonBar(buttons));
    blocks.push(FlyoutBlock::Note(loc::t("UptimePrivacyNote")));
    FlyoutSpec {
        atmosphere,
        title: String::new(),
        subtitle: None,
        width_dips: 320.0,
        blocks,
    }
}

#[cfg(test)]
mod tests;

impl super::WidgetRuntime {
    /// Uptime flyout built from the latest sweep cache: hero mood, per-endpoint
    /// rows and the rolling latency sparkline.
    pub(crate) fn uptime_flyout(&self, is_dark: bool) -> FlyoutSpec {
        // One scoped lock collects the snapshot, histories and host names; the
        // spec itself is built after the lock has been released.
        let (snapshot, history, hosts) = {
            let guard = self
                .uptime
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let snapshot = guard.snapshot.clone();
            let mut history = Vec::with_capacity(snapshot.endpoints.len());
            let mut hosts = Vec::with_capacity(snapshot.endpoints.len());
            for endpoint in &snapshot.endpoints {
                history.push(guard.history_for(&endpoint.url));
                hosts.push(endpoint.host.clone());
            }
            drop(guard);
            (snapshot, history, hosts)
        };
        build_uptime_flyout(&snapshot, &history, &hosts, is_dark)
    }
}
