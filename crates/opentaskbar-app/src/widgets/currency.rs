use opentaskbar_core::i18n as loc;
use opentaskbar_core::settings::DockSettings;
use std::sync::{Arc, Mutex};

use super::telemetry::{CurrencyCache, CurrencyQuoteSnapshot, CurrencyStatus};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CurrencyDisplay {
    pub pair: String,
    pub rate: Option<String>,
    pub change: Option<String>,
    pub change_positive: bool,
    pub stale: bool,
    pub status_key: &'static str,
    pub published_on: Option<String>,
    pub retrieved_at: Option<String>,
    pub history: Vec<Option<f32>>,
    pub eur_to_quote: Option<String>,
    pub gbp_to_quote: Option<String>,
}

pub(crate) fn currency_display(cache: &CurrencyCache, settings: &DockSettings) -> CurrencyDisplay {
    build_currency_display(cache, settings, false)
}

pub(crate) fn currency_flyout_display(
    cache: &CurrencyCache,
    settings: &DockSettings,
) -> CurrencyDisplay {
    build_currency_display(cache, settings, true)
}

pub(crate) fn currency_display_from_shared(
    cache: &Arc<Mutex<CurrencyCache>>,
    settings: &DockSettings,
) -> CurrencyDisplay {
    let guard = match cache.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    currency_display(&guard, settings)
}

pub(crate) fn currency_flyout_display_from_shared(
    cache: &Arc<Mutex<CurrencyCache>>,
    settings: &DockSettings,
) -> CurrencyDisplay {
    let guard = match cache.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    currency_flyout_display(&guard, settings)
}

fn build_currency_display(
    cache: &CurrencyCache,
    settings: &DockSettings,
    include_history: bool,
) -> CurrencyDisplay {
    let snapshot = cache.snapshot.as_ref();
    let (base, quote) = snapshot.map_or((&cache.base, &cache.quote), |value| {
        (&value.base, &value.quote)
    });
    let pair = if valid_pair(base, quote) {
        format!("{base}/{quote}")
    } else {
        loc::t("CurrencyPairInvalid")
    };
    let status_key = status_key(cache.status);
    let mut display = CurrencyDisplay {
        pair,
        status_key,
        stale: cache.status == CurrencyStatus::Stale,
        ..CurrencyDisplay::default()
    };
    if let Some(snapshot) = snapshot {
        apply_snapshot(&mut display, snapshot, settings, include_history);
    }
    display
}

fn apply_snapshot(
    display: &mut CurrencyDisplay,
    snapshot: &CurrencyQuoteSnapshot,
    settings: &DockSettings,
    include_history: bool,
) {
    display.rate = Some(format_rate(snapshot.rate));
    if settings.currency_show_change() {
        display.change = snapshot.change_percent.map(format_percent);
        display.change_positive = snapshot.change_percent.is_some_and(|value| value >= 0.0);
    }
    display.published_on = format_published_date(&snapshot.published_on, settings);
    display.retrieved_at = Some(format_retrieved_time(snapshot.retrieved_at_unix_ms));
    if include_history {
        display.history = snapshot
            .history
            .iter()
            .map(|point| {
                point
                    .value
                    .map(|value| value as f32)
                    .filter(|value| value.is_finite() && *value > 0.0)
            })
            .collect();
    }
    display.eur_to_quote = snapshot.eur_to_quote.map(format_rate);
    display.gbp_to_quote = snapshot.gbp_to_quote.map(format_rate);
}

fn status_key(status: CurrencyStatus) -> &'static str {
    match status {
        CurrencyStatus::Idle | CurrencyStatus::Loading => "CurrencyLoading",
        CurrencyStatus::Available => "CurrencyAvailable",
        CurrencyStatus::Unavailable => "CurrencyUnavailable",
        CurrencyStatus::Failed => "CurrencyFailed",
        CurrencyStatus::Stale => "CurrencyStale",
    }
}

fn valid_pair(base: &str, quote: &str) -> bool {
    !base.is_empty() && !quote.is_empty() && base != quote
}

fn format_published_date(value: &str, settings: &DockSettings) -> Option<String> {
    let mut parts = value.split('-');
    let year = parts.next()?.parse::<i32>().ok()?;
    let month = parts.next()?.parse::<u32>().ok()?;
    let day = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(super::telemetry::format_date_parts(
        year,
        month,
        day,
        settings.date_format,
    ))
}

fn format_retrieved_time(unix_ms: u64) -> String {
    let millis_in_day = unix_ms % 86_400_000;
    let total_minutes = millis_in_day / 60_000;
    loc::t_fmt(
        "CurrencyFetchedAt",
        &[&format!(
            "{:02}:{:02} UTC",
            total_minutes / 60,
            total_minutes % 60
        )],
    )
}

fn format_rate(value: f64) -> String {
    format_decimal(value, 4, 2)
}

fn format_percent(value: f64) -> String {
    let sign = if value >= 0.0 { "+" } else { "−" };
    format!("{sign}{}%", format_decimal(value.abs(), 2, 2))
}

pub(super) fn format_decimal(value: f64, max_decimals: usize, min_decimals: usize) -> String {
    if !value.is_finite() {
        return "—".to_owned();
    }
    let raw = format!("{value:.max_decimals$}");
    let (integer, decimals) = raw.split_once('.').unwrap_or((&raw, ""));
    let decimals = decimals.trim_end_matches('0');
    let decimals = if decimals.len() < min_decimals {
        let mut padded = decimals.to_owned();
        padded.extend(std::iter::repeat_n('0', min_decimals - decimals.len()));
        padded
    } else {
        decimals.to_owned()
    };
    if decimals.is_empty() {
        integer.to_owned()
    } else {
        format!("{integer}{}{}", decimal_separator(), decimals)
    }
}

fn decimal_separator() -> char {
    let language = loc::language().to_ascii_lowercase();
    if ["de", "es", "fr", "it", "nl", "pl", "pt", "ru", "tr", "uk"]
        .iter()
        .any(|prefix| language.starts_with(prefix))
    {
        ','
    } else {
        '.'
    }
}
