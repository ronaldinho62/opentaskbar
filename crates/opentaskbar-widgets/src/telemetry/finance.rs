//! Read-only Finance / Revenue telemetry providers for OpenTaskbar.
//!
//! Covers 7 official payment/commerce APIs (`Stripe`, `Polar`, `Lemon Squeezy`, `Paddle`,
//! `Gumroad`, `Dodo Payments`, `Shopify`) plus the `Total Revenue` aggregator (`fin_total_revenue`).
//! All credentials are read exclusively from OpenTaskbar's Windows DPAPI secret store and are
//! never logged or serialized to `settings.json`. Widgets are strictly opt-in: zero network
//! traffic occurs until a widget is enabled and configured.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use opentaskbar_core::settings::{
    DEFAULT_FINANCE_MONTHLY_GOAL_USD, DockSettings, is_valid_shopify_store_domain,
    normalize_shopify_store_domain,
};
use serde_json::Value;

use crate::telemetry::{has_dpapi_secret, read_dpapi_secret, winhttp_json};

/// Cache lifetime for successful Finance API fetches (10 minutes).
pub const FINANCE_CACHE_TTL: Duration = Duration::from_mins(10);
/// Default backoff after transient network / 5xx errors (2 minutes).
pub const FINANCE_ERROR_RETRY_TTL: Duration = Duration::from_mins(2);
/// Default backoff after HTTP 429 when `Retry-After` is absent (5 minutes).
pub const FINANCE_RATE_LIMIT_DEFAULT_SECS: u64 = 300;
/// Lower/upper bounds on `Retry-After` backoff duration.
pub const FINANCE_RATE_LIMIT_MIN_SECS: u64 = 60;
pub const FINANCE_RATE_LIMIT_MAX_SECS: u64 = 3_600;
/// Lookback window in days for net revenue totals.
pub const FINANCE_WINDOW_DAYS: i64 = 30;
/// Daily sparkline / breakdown window in days.
pub const FINANCE_DAILY_SERIES_DAYS: usize = 14;

/// All 8 built-in Finance widgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FinanceWidget {
    TotalRevenue,
    Stripe,
    Polar,
    LemonSqueezy,
    Paddle,
    Gumroad,
    Dodo,
    Shopify,
}

impl FinanceWidget {
    /// Every Finance widget in catalog display order.
    pub const ALL: [Self; 8] = [
        Self::TotalRevenue,
        Self::Stripe,
        Self::Polar,
        Self::LemonSqueezy,
        Self::Paddle,
        Self::Gumroad,
        Self::Dodo,
        Self::Shopify,
    ];

    /// The 7 external revenue providers aggregated by `TotalRevenue`.
    pub const PROVIDERS: [Self; 7] = [
        Self::Stripe,
        Self::Polar,
        Self::LemonSqueezy,
        Self::Paddle,
        Self::Gumroad,
        Self::Dodo,
        Self::Shopify,
    ];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::TotalRevenue => "fin_total_revenue",
            Self::Stripe => "fin_stripe",
            Self::Polar => "fin_polar",
            Self::LemonSqueezy => "fin_lemon_squeezy",
            Self::Paddle => "fin_paddle",
            Self::Gumroad => "fin_gumroad",
            Self::Dodo => "fin_dodo",
            Self::Shopify => "fin_shopify",
        }
    }

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        let lower = id.trim().to_ascii_lowercase();
        match lower.as_str() {
            "fin_total_revenue" | "fintotalrevenue" | "total_revenue" => Some(Self::TotalRevenue),
            "fin_stripe" | "finstripe" | "stripe" => Some(Self::Stripe),
            "fin_polar" | "finpolar" | "polar" => Some(Self::Polar),
            "fin_lemon_squeezy" | "finlemonsqueezy" | "lemonsqueezy" | "lemon_squeezy" => {
                Some(Self::LemonSqueezy)
            }
            "fin_paddle" | "finpaddle" | "paddle" => Some(Self::Paddle),
            "fin_gumroad" | "fingumroad" | "gumroad" => Some(Self::Gumroad),
            "fin_dodo" | "findodo" | "dodo" | "dodopayments" | "dodo_payments" => Some(Self::Dodo),
            "fin_shopify" | "finshopify" | "shopify" => Some(Self::Shopify),
            _ => None,
        }
    }

    /// Windows DPAPI secret store key for this provider, or `None` for the `TotalRevenue` aggregator.
    #[must_use]
    pub const fn secret_key(self) -> Option<&'static str> {
        match self {
            Self::TotalRevenue => None,
            Self::Stripe => Some("fin_stripe_api_key"),
            Self::Polar => Some("fin_polar_api_key"),
            Self::LemonSqueezy => Some("fin_lemon_squeezy_api_key"),
            Self::Paddle => Some("fin_paddle_api_key"),
            Self::Gumroad => Some("fin_gumroad_api_key"),
            Self::Dodo => Some("fin_dodo_api_key"),
            Self::Shopify => Some("fin_shopify_token"),
        }
    }

    /// English display fallback / search name.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::TotalRevenue => "Total Revenue",
            Self::Stripe => "Stripe",
            Self::Polar => "Polar",
            Self::LemonSqueezy => "Lemon Squeezy",
            Self::Paddle => "Paddle",
            Self::Gumroad => "Gumroad",
            Self::Dodo => "Dodo Payments",
            Self::Shopify => "Shopify",
        }
    }

    /// Short label for narrow chips and breakdown rows.
    #[must_use]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::TotalRevenue => "Revenue",
            Self::Stripe => "Stripe",
            Self::Polar => "Polar",
            Self::LemonSqueezy => "Lemon Sq.",
            Self::Paddle => "Paddle",
            Self::Gumroad => "Gumroad",
            Self::Dodo => "Dodo",
            Self::Shopify => "Shopify",
        }
    }

    /// Locale key for this widget's display title.
    #[must_use]
    pub const fn name_key(self) -> &'static str {
        match self {
            Self::TotalRevenue => "WidgetFinTotalRevenue",
            Self::Stripe => "WidgetFinStripe",
            Self::Polar => "WidgetFinPolar",
            Self::LemonSqueezy => "WidgetFinLemonSqueezy",
            Self::Paddle => "WidgetFinPaddle",
            Self::Gumroad => "WidgetFinGumroad",
            Self::Dodo => "WidgetFinDodo",
            Self::Shopify => "WidgetFinShopify",
        }
    }

    /// Official provider dashboard URL (for the flyout & island "Open Dashboard" action).
    #[must_use]
    pub fn dashboard_url(self, settings: &DockSettings) -> Option<String> {
        match self {
            Self::TotalRevenue => None,
            Self::Stripe => Some("https://dashboard.stripe.com/".to_owned()),
            Self::Polar => Some("https://polar.sh/dashboard".to_owned()),
            Self::LemonSqueezy => Some("https://app.lemonsqueezy.com/orders".to_owned()),
            Self::Paddle => Some("https://vendors.paddle.com/".to_owned()),
            Self::Gumroad => Some("https://app.gumroad.com/dashboard".to_owned()),
            Self::Dodo => Some("https://app.dodopayments.com/".to_owned()),
            Self::Shopify => {
                let domain = normalize_shopify_store_domain(&settings.shopify_store_domain);
                if is_valid_shopify_store_domain(&domain) {
                    Some(format!("https://{domain}/admin/orders"))
                } else {
                    Some("https://admin.shopify.com/".to_owned())
                }
            }
        }
    }

    /// Whether this widget has valid local credentials/configuration to make a request.
    #[must_use]
    pub fn is_configured(self, settings: &DockSettings) -> bool {
        match self {
            Self::TotalRevenue => Self::PROVIDERS.iter().any(|p| p.is_configured(settings)),
            Self::Shopify => {
                let domain = normalize_shopify_store_domain(&settings.shopify_store_domain);
                is_valid_shopify_store_domain(&domain)
                    && self.secret_key().is_some_and(has_dpapi_secret)
            }
            _ => self.secret_key().is_some_and(has_dpapi_secret),
        }
    }
}

/// Validates a non-empty Finance API key/token before saving to DPAPI.
#[must_use]
pub fn valid_finance_secret(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 512
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b.is_ascii_whitespace())
}

/// Parses and validates a monthly revenue goal string entered by the user.
#[must_use]
pub fn parse_finance_goal_usd(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !matches!(c, '$' | ',' | '_' | ' '))
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    let val = cleaned.parse::<f64>().ok()?;
    if val.is_finite()
        && (opentaskbar_core::settings::FINANCE_MONTHLY_GOAL_MIN_USD
            ..=opentaskbar_core::settings::FINANCE_MONTHLY_GOAL_MAX_USD)
            .contains(&val)
    {
        Some((val * 100.0).round() / 100.0)
    } else {
        None
    }
}

/// Normalized failure reason for a Finance provider poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinanceError {
    /// HTTP 401 or 403.
    Unauthorized,
    /// HTTP 429 rate limit.
    RateLimited,
    /// Network timeout, connection failure, or HTTP 5xx.
    Network,
    /// Unexpected status or unreadable JSON payload.
    InvalidResponse,
    /// Shopify store domain missing or not ending in `.myshopify.com`.
    InvalidDomain,
}

/// Parsed 30-day revenue metrics + 14-day daily series for a single Finance provider.
#[derive(Clone, Debug, PartialEq)]
pub struct FinanceProviderMetrics {
    /// Net revenue over the trailing 30 days (in `currency` major units, e.g. USD dollars).
    pub net_30d: f64,
    /// Net revenue over the trailing 14 days (sum of `daily_14d`).
    pub net_14d: f64,
    /// Daily net revenue buckets from 13 days ago (`[0]`) through today (`[13]`).
    pub daily_14d: [f64; FINANCE_DAILY_SERIES_DAYS],
    /// Count of included revenue orders/transactions in the 30-day window.
    pub tx_count_30d: u32,
    /// ISO 4217 currency code (uppercase, e.g. `"USD"`).
    pub currency: String,
}

impl Default for FinanceProviderMetrics {
    fn default() -> Self {
        Self {
            net_30d: 0.0,
            net_14d: 0.0,
            daily_14d: [0.0; FINANCE_DAILY_SERIES_DAYS],
            tx_count_30d: 0,
            currency: "USD".to_owned(),
        }
    }
}

/// Snapshot of one Finance provider's cached state.
#[derive(Clone, Debug, Default)]
pub struct FinanceProviderSnapshot {
    pub metrics: Option<FinanceProviderMetrics>,
    pub error: Option<FinanceError>,
    pub loading: bool,
    pub stale: bool,
    pub fetched_unix_secs: Option<i64>,
    pub retry_after_secs: Option<u64>,
}

/// Aggregated view computed by `fin_total_revenue`.
#[derive(Clone, Debug, PartialEq)]
pub struct TotalRevenueSummary {
    /// Sum of 30-day net revenue across all connected providers.
    pub total_net_30d: f64,
    /// Sum of 14-day net revenue across all connected providers.
    pub total_net_14d: f64,
    /// Combined 14-day daily series across all connected providers.
    pub daily_14d: [f64; FINANCE_DAILY_SERIES_DAYS],
    /// Configured monthly goal in USD.
    pub goal_usd: f64,
    /// Percentage of the monthly goal achieved by 30-day net revenue (`0.0..`).
    pub goal_pct: f64,
    /// Clamped `0.0..=1.0` ratio for chip and flyout progress bars.
    pub goal_ratio: f32,
    /// Projected current-month revenue based on the trailing 14-day daily run-rate.
    pub projected_month_usd: f64,
    /// Projected month-pace percentage relative to `goal_usd` (`0.0..`).
    pub month_pace_pct: f64,
    /// Number of providers currently configured.
    pub configured_count: usize,
    /// Number of providers with fetched data contributing to the total.
    pub connected_count: usize,
    /// Per-provider 30-day net revenue breakdown, sorted descending by revenue.
    pub breakdown: Vec<(FinanceWidget, f64, u32, bool)>,
    /// True if any configured provider is currently loading.
    pub any_loading: bool,
    /// True if any contributing provider is showing stale cached data.
    pub any_stale: bool,
    /// True if every configured provider's last request was rate limited.
    pub all_rate_limited: bool,
}

/// Classifies a non-2xx HTTP status into a `FinanceError` and backoff duration.
#[must_use]
pub fn classify_http_error(status: u32, retry_after: Option<u32>) -> (FinanceError, Duration) {
    match status {
        401 | 403 => (FinanceError::Unauthorized, FINANCE_CACHE_TTL),
        429 => {
            let secs = retry_after
                .map_or(FINANCE_RATE_LIMIT_DEFAULT_SECS, u64::from)
                .clamp(FINANCE_RATE_LIMIT_MIN_SECS, FINANCE_RATE_LIMIT_MAX_SECS);
            (FinanceError::RateLimited, Duration::from_secs(secs))
        }
        500..=599 => (FinanceError::Network, FINANCE_ERROR_RETRY_TTL),
        _ => (FinanceError::InvalidResponse, FINANCE_ERROR_RETRY_TTL),
    }
}

/// Computes `TotalRevenueSummary` from per-provider snapshots, monthly goal, and current Unix time.
#[must_use]
pub fn aggregate_total_revenue(
    providers: &[(FinanceWidget, bool, FinanceProviderSnapshot)],
    goal_usd: f64,
    now_unix_secs: i64,
) -> TotalRevenueSummary {
    let goal = if goal_usd.is_finite() && goal_usd >= 1.0 {
        goal_usd
    } else {
        DEFAULT_FINANCE_MONTHLY_GOAL_USD
    };

    let mut total_net_30d = 0.0_f64;
    let mut daily_14d = [0.0_f64; FINANCE_DAILY_SERIES_DAYS];
    let mut configured_count = 0usize;
    let mut connected_count = 0usize;
    let mut any_loading = false;
    let mut any_stale = false;
    let mut rate_limited_count = 0usize;
    let mut breakdown: Vec<(FinanceWidget, f64, u32, bool)> = Vec::new();

    for (widget, configured, snap) in providers {
        if *widget == FinanceWidget::TotalRevenue || !*configured {
            continue;
        }
        configured_count += 1;
        rate_limited_count += usize::from(snap.error == Some(FinanceError::RateLimited));
        if snap.loading {
            any_loading = true;
        }
        if snap.stale {
            any_stale = true;
        }
        if let Some(m) = &snap.metrics {
            connected_count += 1;
            // Without an FX conversion layer, never silently sum non-USD currencies into a USD total.
            if !m.currency.is_empty() && !m.currency.eq_ignore_ascii_case("USD") {
                continue;
            }
            total_net_30d += m.net_30d;
            for (acc, v) in daily_14d.iter_mut().zip(m.daily_14d.iter()) {
                *acc += *v;
            }
            breakdown.push((*widget, m.net_30d, m.tx_count_30d, snap.stale));
        }
    }

    breakdown.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id().cmp(b.0.id())));

    let total_net_14d: f64 = daily_14d.iter().sum();
    let (year, month, _day) = gregorian_from_days(now_unix_secs.div_euclid(86_400));
    let month_days = f64::from(gregorian_days_in_month(year, month));
    let projected_month_usd = (total_net_14d / FINANCE_DAILY_SERIES_DAYS as f64) * month_days;

    let goal_pct = ((total_net_30d / goal) * 100.0).max(0.0);
    let goal_ratio = (total_net_30d / goal).clamp(0.0, 1.0) as f32;
    let month_pace_pct = ((projected_month_usd / goal) * 100.0).max(0.0);

    TotalRevenueSummary {
        total_net_30d,
        total_net_14d,
        daily_14d,
        goal_usd: goal,
        goal_pct,
        goal_ratio,
        projected_month_usd,
        month_pace_pct,
        configured_count,
        connected_count,
        breakdown,
        any_loading,
        any_stale,
        all_rate_limited: configured_count > 0 && rate_limited_count == configured_count,
    }
}

// ---- Calendar & ISO-8601 helpers (Howard Hinnant's Gregorian algorithm) ----

/// Converts a Gregorian `(year, month 1..=12, day 1..=31)` to days since 1970-01-01.
#[must_use]
fn days_from_civil(year: i32, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || day == 0 || day > gregorian_days_in_month(year, month) {
        return None;
    }
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Converts days since 1970-01-01 back to Gregorian `(year, month 1..=12, day 1..=31)`.
#[must_use]
fn gregorian_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    (year as i32, m as u32, d as u32)
}

/// Number of days in Gregorian `(year, month 1..=12)`.
#[must_use]
const fn gregorian_days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Formats a Unix timestamp as `YYYY-MM-DD` (UTC).
#[must_use]
pub fn format_unix_date_utc(unix_secs: i64) -> String {
    let (y, m, d) = gregorian_from_days(unix_secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Formats a Unix timestamp as `YYYY-MM-DDTHH:MM:SSZ` (UTC).
#[must_use]
pub fn format_unix_iso8601_utc(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let rem = unix_secs.rem_euclid(86_400);
    let (y, m, d) = gregorian_from_days(days);
    let h = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{sec:02}Z")
}

/// Parses an ISO-8601 date or timestamp (`YYYY-MM-DD`, `...Z`, `...+HH:MM`, `...-HH:MM`) into UTC Unix seconds.
#[must_use]
pub fn parse_iso8601_unix_secs(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i32 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    let days = days_from_civil(year, month, day)?;
    if s.len() == 10 {
        return Some(days * 86_400);
    }
    if !matches!(bytes[10], b'T' | b't' | b' ') || s.len() < 19 {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let hour: i64 = s[11..13].parse().ok()?;
    let minute: i64 = s[14..16].parse().ok()?;
    let second: i64 = s[17..19].parse().ok()?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) || !(0..=60).contains(&second) {
        return None;
    }
    let mut rest = &s[19..];
    // Skip optional fractional seconds `.123456`.
    if let Some(after_dot) = rest.strip_prefix('.') {
        let digits = after_dot.bytes().take_while(u8::is_ascii_digit).count();
        rest = &after_dot[digits..];
    }
    let tz_offset_secs: i64 = if rest.is_empty() || rest.eq_ignore_ascii_case("z") {
        0
    } else if rest.starts_with('+') || rest.starts_with('-') {
        let sign = if rest.starts_with('-') { -1i64 } else { 1i64 };
        let tz = &rest[1..];
        let (th, tm) = if tz.len() >= 5 && tz.as_bytes()[2] == b':' {
            (tz[0..2].parse::<i64>().ok()?, tz[3..5].parse::<i64>().ok()?)
        } else if tz.len() >= 4 {
            (tz[0..2].parse::<i64>().ok()?, tz[2..4].parse::<i64>().ok()?)
        } else if tz.len() >= 2 {
            (tz[0..2].parse::<i64>().ok()?, 0)
        } else {
            return None;
        };
        if !(0..=23).contains(&th) || !(0..=59).contains(&tm) {
            return None;
        }
        sign * (th * 3_600 + tm * 60)
    } else {
        return None;
    };
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second.min(59) - tz_offset_secs)
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Divisor from minor currency units (cents) to major units.
fn minor_unit_divisor(currency: &str) -> f64 {
    match currency.trim().to_ascii_uppercase().as_str() {
        "BIF" | "CLP" | "DJF" | "GNF" | "JPY" | "KMF" | "KRW" | "MGA" | "PYG" | "RWF" | "UGX"
        | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 1.0,
        "BHD" | "JOD" | "KWD" | "OMR" | "TND" => 1_000.0,
        _ => 100.0,
    }
}

fn json_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|v| v.round() as i64))
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
}

fn json_f64(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|v| v as f64))
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .filter(|v| v.is_finite())
}

struct RevenueAccumulator {
    now_unix_secs: i64,
    today_day: i64,
    cutoff_30d: i64,
    net_30d: f64,
    daily_14d: [f64; FINANCE_DAILY_SERIES_DAYS],
    tx_count_30d: u32,
    currency: Option<String>,
}

impl RevenueAccumulator {
    fn new(now_unix_secs: i64) -> Self {
        Self {
            now_unix_secs,
            today_day: now_unix_secs.div_euclid(86_400),
            cutoff_30d: now_unix_secs - FINANCE_WINDOW_DAYS * 86_400,
            net_30d: 0.0,
            daily_14d: [0.0; FINANCE_DAILY_SERIES_DAYS],
            tx_count_30d: 0,
            currency: None,
        }
    }

    fn record(&mut self, ts_unix_secs: i64, amount_major: f64, currency: Option<&str>) {
        if !amount_major.is_finite() {
            return;
        }
        // Ignore entries outside the 30-day lookback window (allow 24h clock skew ahead).
        if ts_unix_secs < self.cutoff_30d || ts_unix_secs > self.now_unix_secs + 86_400 {
            return;
        }
        if self.currency.is_none()
            && let Some(cur) = currency.map(str::trim).filter(|c| !c.is_empty())
        {
            self.currency = Some(cur.to_ascii_uppercase());
        }
        self.net_30d += amount_major;
        self.tx_count_30d = self.tx_count_30d.saturating_add(1);
        let event_day = ts_unix_secs.div_euclid(86_400);
        let days_ago = self.today_day - event_day;
        if (0..FINANCE_DAILY_SERIES_DAYS as i64).contains(&days_ago) {
            let idx = FINANCE_DAILY_SERIES_DAYS - 1 - days_ago as usize;
            self.daily_14d[idx] += amount_major;
        }
    }

    fn finish(self) -> FinanceProviderMetrics {
        let net_14d: f64 = self.daily_14d.iter().sum();
        FinanceProviderMetrics {
            net_30d: (self.net_30d * 100.0).round() / 100.0,
            net_14d: (net_14d * 100.0).round() / 100.0,
            daily_14d: self.daily_14d.map(|v| (v * 100.0).round() / 100.0),
            tx_count_30d: self.tx_count_30d,
            currency: self.currency.unwrap_or_else(|| "USD".to_owned()),
        }
    }
}

// ---- Pure JSON fixture parsers for all 7 external Finance providers ----

/// Parses Stripe `GET /v1/balance_transactions` response.
pub fn parse_stripe_balance_transactions(
    body: &str,
    now_unix_secs: i64,
) -> Result<FinanceProviderMetrics, FinanceError> {
    let root: Value = serde_json::from_str(body).map_err(|_| FinanceError::InvalidResponse)?;
    let list = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or(FinanceError::InvalidResponse)?;
    let mut acc = RevenueAccumulator::new(now_unix_secs);
    for item in list {
        let tx_type = item
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            tx_type.as_str(),
            "payout"
                | "payout_cancel"
                | "payout_failure"
                | "payout_minimum_balance_hold"
                | "payout_minimum_balance_release"
                | "transfer"
                | "topup"
                | "reserve_transaction"
        ) {
            continue;
        }
        let Some(created) = item.get("created").and_then(json_i64) else {
            continue;
        };
        let currency = item
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("usd");
        let divisor = minor_unit_divisor(currency);
        let net_minor = item.get("net").and_then(json_i64).or_else(|| {
            let amount = item.get("amount").and_then(json_i64)?;
            let fee = item.get("fee").and_then(json_i64).unwrap_or(0);
            Some(amount - fee)
        });
        if let Some(net_minor) = net_minor {
            acc.record(created, net_minor as f64 / divisor, Some(currency));
        }
    }
    Ok(acc.finish())
}

/// Parses Polar `GET /v1/orders/` response.
pub fn parse_polar_orders(
    body: &str,
    now_unix_secs: i64,
) -> Result<FinanceProviderMetrics, FinanceError> {
    let root: Value = serde_json::from_str(body).map_err(|_| FinanceError::InvalidResponse)?;
    let list = root
        .get("items")
        .and_then(Value::as_array)
        .ok_or(FinanceError::InvalidResponse)?;
    let mut acc = RevenueAccumulator::new(now_unix_secs);
    for item in list {
        if item.get("paid").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let status = item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("paid")
            .to_ascii_lowercase();
        if matches!(
            status.as_str(),
            "pending" | "canceled" | "cancelled" | "void" | "failed"
        ) {
            continue;
        }
        let Some(ts) = item
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(parse_iso8601_unix_secs)
        else {
            continue;
        };
        let currency = item
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("usd");
        let divisor = minor_unit_divisor(currency);
        let base_minor = item
            .get("net_amount")
            .and_then(json_i64)
            .or_else(|| item.get("subtotal_amount").and_then(json_i64))
            .or_else(|| item.get("amount").and_then(json_i64))
            .or_else(|| {
                let total = item.get("total_amount").and_then(json_i64)?;
                let tax = item.get("tax_amount").and_then(json_i64).unwrap_or(0);
                Some(total - tax)
            });
        let Some(base_minor) = base_minor else {
            continue;
        };
        let refunded_minor = item
            .get("refunded_amount")
            .and_then(json_i64)
            .unwrap_or(0)
            .max(0);
        let net_minor = if status == "refunded" && refunded_minor == 0 {
            0
        } else {
            (base_minor - refunded_minor).max(0)
        };
        acc.record(ts, net_minor as f64 / divisor, Some(currency));
    }
    Ok(acc.finish())
}

/// Parses Lemon Squeezy `GET /v1/orders` JSON:API response.
pub fn parse_lemon_squeezy_orders(
    body: &str,
    now_unix_secs: i64,
) -> Result<FinanceProviderMetrics, FinanceError> {
    let root: Value = serde_json::from_str(body).map_err(|_| FinanceError::InvalidResponse)?;
    let list = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or(FinanceError::InvalidResponse)?;
    let mut acc = RevenueAccumulator::new(now_unix_secs);
    for item in list {
        let Some(attrs) = item.get("attributes").and_then(Value::as_object) else {
            continue;
        };
        let status = attrs
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("paid")
            .to_ascii_lowercase();
        if matches!(
            status.as_str(),
            "pending" | "failed" | "fraudulent" | "draft" | "void"
        ) {
            continue;
        }
        let Some(ts) = attrs
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(parse_iso8601_unix_secs)
        else {
            continue;
        };
        let refunded_flag = attrs
            .get("refunded")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let (net_minor, currency) =
            if attrs.contains_key("total_usd") || attrs.contains_key("subtotal_usd") {
                let pre_refund = attrs
                    .get("total_usd")
                    .and_then(json_i64)
                    .map(|total| {
                        let tax = attrs.get("tax_usd").and_then(json_i64).unwrap_or(0);
                        total - tax
                    })
                    .or_else(|| attrs.get("subtotal_usd").and_then(json_i64))
                    .unwrap_or(0);
                let refunded_amt = attrs
                    .get("refunded_amount_usd")
                    .and_then(json_i64)
                    .unwrap_or(0)
                    .max(0);
                let net = if (refunded_flag || status == "refunded") && refunded_amt == 0 {
                    0
                } else {
                    (pre_refund - refunded_amt).max(0)
                };
                (net, "USD")
            } else {
                let cur = attrs
                    .get("currency")
                    .and_then(Value::as_str)
                    .unwrap_or("USD");
                let pre_refund = attrs
                    .get("total")
                    .and_then(json_i64)
                    .map(|total| {
                        let tax = attrs.get("tax").and_then(json_i64).unwrap_or(0);
                        total - tax
                    })
                    .or_else(|| attrs.get("subtotal").and_then(json_i64))
                    .unwrap_or(0);
                let refunded_amt = attrs
                    .get("refunded_amount")
                    .and_then(json_i64)
                    .unwrap_or(0)
                    .max(0);
                let net = if (refunded_flag || status == "refunded") && refunded_amt == 0 {
                    0
                } else {
                    (pre_refund - refunded_amt).max(0)
                };
                (net, cur)
            };
        let divisor = minor_unit_divisor(currency);
        acc.record(ts, net_minor as f64 / divisor, Some(currency));
    }
    Ok(acc.finish())
}

/// Parses Paddle Billing `GET /transactions` response.
pub fn parse_paddle_transactions(
    body: &str,
    now_unix_secs: i64,
) -> Result<FinanceProviderMetrics, FinanceError> {
    let root: Value = serde_json::from_str(body).map_err(|_| FinanceError::InvalidResponse)?;
    let list = root
        .get("data")
        .and_then(Value::as_array)
        .ok_or(FinanceError::InvalidResponse)?;
    let mut acc = RevenueAccumulator::new(now_unix_secs);
    for item in list {
        let status = item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("completed")
            .to_ascii_lowercase();
        if !matches!(status.as_str(), "completed" | "billed" | "paid") {
            continue;
        }
        let Some(ts) = item
            .get("billed_at")
            .and_then(Value::as_str)
            .or_else(|| item.get("created_at").and_then(Value::as_str))
            .and_then(parse_iso8601_unix_secs)
        else {
            continue;
        };
        let details = item.get("details");
        let totals = details
            .and_then(|d| d.get("adjusted_totals"))
            .filter(|v| v.is_object())
            .or_else(|| details.and_then(|d| d.get("totals")));
        let Some(totals) = totals else {
            continue;
        };
        let currency = totals
            .get("currency_code")
            .and_then(Value::as_str)
            .or_else(|| item.get("currency_code").and_then(Value::as_str))
            .unwrap_or("USD");
        let divisor = minor_unit_divisor(currency);
        let net_minor = totals
            .get("earnings")
            .and_then(json_i64)
            .or_else(|| {
                let subtotal = totals.get("subtotal").and_then(json_i64)?;
                let fee = totals.get("fee").and_then(json_i64).unwrap_or(0);
                Some(subtotal - fee)
            })
            .or_else(|| {
                let total = totals.get("total").and_then(json_i64)?;
                let tax = totals.get("tax").and_then(json_i64).unwrap_or(0);
                let fee = totals.get("fee").and_then(json_i64).unwrap_or(0);
                Some(total - tax - fee)
            });
        if let Some(net_minor) = net_minor {
            acc.record(ts, net_minor as f64 / divisor, Some(currency));
        }
    }
    Ok(acc.finish())
}

/// Parses Gumroad `GET /v2/sales` response.
pub fn parse_gumroad_sales(
    body: &str,
    now_unix_secs: i64,
) -> Result<FinanceProviderMetrics, FinanceError> {
    let root: Value = serde_json::from_str(body).map_err(|_| FinanceError::InvalidResponse)?;
    if root.get("success").and_then(Value::as_bool) == Some(false) {
        return Err(FinanceError::InvalidResponse);
    }
    let list = root
        .get("sales")
        .and_then(Value::as_array)
        .ok_or(FinanceError::InvalidResponse)?;
    let mut acc = RevenueAccumulator::new(now_unix_secs);
    for item in list {
        if item.get("refunded").and_then(Value::as_bool) == Some(true)
            || item.get("chargedback").and_then(Value::as_bool) == Some(true)
            || item.get("disputed").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let Some(ts) = item
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(parse_iso8601_unix_secs)
        else {
            continue;
        };
        let Some(price_cents) = item.get("price").and_then(json_i64) else {
            continue;
        };
        let fee_cents = item.get("gumroad_fee").and_then(json_i64).unwrap_or(0);
        let net_cents = (price_cents - fee_cents).max(0);
        acc.record(ts, net_cents as f64 / 100.0, Some("USD"));
    }
    Ok(acc.finish())
}

/// Parses Dodo Payments `GET /payments` response.
pub fn parse_dodo_payments(
    body: &str,
    now_unix_secs: i64,
) -> Result<FinanceProviderMetrics, FinanceError> {
    let root: Value = serde_json::from_str(body).map_err(|_| FinanceError::InvalidResponse)?;
    let list = root
        .get("items")
        .or_else(|| root.get("data"))
        .and_then(Value::as_array)
        .ok_or(FinanceError::InvalidResponse)?;
    let mut acc = RevenueAccumulator::new(now_unix_secs);
    for item in list {
        let status = item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("succeeded")
            .to_ascii_lowercase();
        if !matches!(status.as_str(), "succeeded" | "completed" | "paid") {
            continue;
        }
        let Some(ts) = item
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(parse_iso8601_unix_secs)
        else {
            continue;
        };
        let currency = item
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("USD");
        let divisor = minor_unit_divisor(currency);
        let net_minor = item
            .get("net_amount")
            .and_then(json_i64)
            .or_else(|| item.get("settlement_amount").and_then(json_i64))
            .or_else(|| {
                let total = item
                    .get("total_amount")
                    .or_else(|| item.get("amount"))
                    .and_then(json_i64)?;
                let tax = item.get("tax").and_then(json_i64).unwrap_or(0);
                let fee = item.get("fee").and_then(json_i64).unwrap_or(0);
                Some((total - tax - fee).max(0))
            });
        if let Some(net_minor) = net_minor {
            acc.record(ts, net_minor as f64 / divisor, Some(currency));
        }
    }
    Ok(acc.finish())
}

/// Parses Shopify Admin REST `GET /admin/api/2025-01/orders.json` response.
pub fn parse_shopify_orders(
    body: &str,
    now_unix_secs: i64,
) -> Result<FinanceProviderMetrics, FinanceError> {
    let root: Value = serde_json::from_str(body).map_err(|_| FinanceError::InvalidResponse)?;
    let list = root
        .get("orders")
        .and_then(Value::as_array)
        .ok_or(FinanceError::InvalidResponse)?;
    let mut acc = RevenueAccumulator::new(now_unix_secs);
    for item in list {
        if item
            .get("cancelled_at")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
        {
            continue;
        }
        let status = item
            .get("financial_status")
            .and_then(Value::as_str)
            .unwrap_or("paid")
            .to_ascii_lowercase();
        if matches!(
            status.as_str(),
            "voided" | "refunded" | "pending" | "expired"
        ) {
            continue;
        }
        let Some(ts) = item
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(parse_iso8601_unix_secs)
        else {
            continue;
        };
        let currency = item
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or("USD");
        let net_major = item
            .get("current_subtotal_price")
            .and_then(json_f64)
            .or_else(|| {
                let total = item.get("current_total_price").and_then(json_f64)?;
                let tax = item
                    .get("current_total_tax")
                    .and_then(json_f64)
                    .unwrap_or(0.0);
                Some((total - tax).max(0.0))
            })
            .or_else(|| item.get("subtotal_price").and_then(json_f64))
            .or_else(|| {
                let total = item.get("total_price").and_then(json_f64)?;
                let tax = item.get("total_tax").and_then(json_f64).unwrap_or(0.0);
                Some((total - tax).max(0.0))
            });
        if let Some(net_major) = net_major {
            acc.record(ts, net_major.max(0.0), Some(currency));
        }
    }
    Ok(acc.finish())
}

// ---- Request builder & live fetcher ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceEndpointRequest {
    pub host: String,
    pub path: String,
    pub auth_header_name: &'static str,
    pub auth_header_value: String,
    pub extra_accept: Option<&'static str>,
}

/// Builds the official HTTPS request for a Finance provider. Returns `Err(FinanceError::InvalidDomain)`
/// when Shopify's store domain does not strictly pass `.myshopify.com` validation.
pub fn build_provider_request(
    provider: FinanceWidget,
    secret: &str,
    shopify_domain: &str,
    now_unix_secs: i64,
) -> Result<FinanceEndpointRequest, FinanceError> {
    let since_30d = now_unix_secs - FINANCE_WINDOW_DAYS * 86_400;
    let bearer = format!("Bearer {}", secret.trim());
    match provider {
        FinanceWidget::TotalRevenue => Err(FinanceError::InvalidResponse),
        FinanceWidget::Stripe => Ok(FinanceEndpointRequest {
            host: "api.stripe.com".to_owned(),
            path: format!("/v1/balance_transactions?limit=100&created[gte]={since_30d}"),
            auth_header_name: "Authorization",
            auth_header_value: bearer,
            extra_accept: None,
        }),
        FinanceWidget::Polar => Ok(FinanceEndpointRequest {
            host: "api.polar.sh".to_owned(),
            path: "/v1/orders/?limit=100".to_owned(),
            auth_header_name: "Authorization",
            auth_header_value: bearer,
            extra_accept: None,
        }),
        FinanceWidget::LemonSqueezy => Ok(FinanceEndpointRequest {
            host: "api.lemonsqueezy.com".to_owned(),
            path: "/v1/orders?page[size]=100".to_owned(),
            auth_header_name: "Authorization",
            auth_header_value: bearer,
            extra_accept: Some("application/vnd.api+json"),
        }),
        FinanceWidget::Paddle => Ok(FinanceEndpointRequest {
            host: "api.paddle.com".to_owned(),
            path: "/transactions?per_page=100&status=completed,billed".to_owned(),
            auth_header_name: "Authorization",
            auth_header_value: bearer,
            extra_accept: None,
        }),
        FinanceWidget::Gumroad => Ok(FinanceEndpointRequest {
            host: "api.gumroad.com".to_owned(),
            path: format!("/v2/sales?after={}", format_unix_date_utc(since_30d)),
            auth_header_name: "Authorization",
            auth_header_value: bearer,
            extra_accept: None,
        }),
        FinanceWidget::Dodo => Ok(FinanceEndpointRequest {
            host: "live.dodopayments.com".to_owned(),
            path: "/payments?page_size=100".to_owned(),
            auth_header_name: "Authorization",
            auth_header_value: bearer,
            extra_accept: None,
        }),
        FinanceWidget::Shopify => {
            let domain = normalize_shopify_store_domain(shopify_domain);
            if !is_valid_shopify_store_domain(&domain) {
                return Err(FinanceError::InvalidDomain);
            }
            let min_iso = format_unix_iso8601_utc(since_30d);
            Ok(FinanceEndpointRequest {
                host: domain,
                path: format!(
                    "/admin/api/2025-01/orders.json?status=any&limit=250&created_at_min={min_iso}"
                ),
                auth_header_name: "X-Shopify-Access-Token",
                auth_header_value: secret.trim().to_owned(),
                extra_accept: None,
            })
        }
    }
}

/// Dispatches raw response body parsing for `provider`.
pub fn parse_provider_body(
    provider: FinanceWidget,
    body: &str,
    now_unix_secs: i64,
) -> Result<FinanceProviderMetrics, FinanceError> {
    match provider {
        FinanceWidget::TotalRevenue => Err(FinanceError::InvalidResponse),
        FinanceWidget::Stripe => parse_stripe_balance_transactions(body, now_unix_secs),
        FinanceWidget::Polar => parse_polar_orders(body, now_unix_secs),
        FinanceWidget::LemonSqueezy => parse_lemon_squeezy_orders(body, now_unix_secs),
        FinanceWidget::Paddle => parse_paddle_transactions(body, now_unix_secs),
        FinanceWidget::Gumroad => parse_gumroad_sales(body, now_unix_secs),
        FinanceWidget::Dodo => parse_dodo_payments(body, now_unix_secs),
        FinanceWidget::Shopify => parse_shopify_orders(body, now_unix_secs),
    }
}

fn fetch_provider_live(
    provider: FinanceWidget,
    secret: &str,
    shopify_domain: &str,
) -> Result<FinanceProviderMetrics, (FinanceError, Duration)> {
    let now = current_unix_secs();
    let req = build_provider_request(provider, secret, shopify_domain, now)
        .map_err(|err| (err, FINANCE_ERROR_RETRY_TTL))?;
    let mut headers: Vec<(&str, &str)> =
        vec![(req.auth_header_name, req.auth_header_value.as_str())];
    if let Some(accept) = req.extra_accept {
        headers.push(("Accept", accept));
    } else {
        headers.push(("Accept", "application/json"));
    }
    let Some((status, body, retry_after)) =
        winhttp_json("GET", &req.host, &req.path, &headers, None)
    else {
        return Err((FinanceError::Network, FINANCE_ERROR_RETRY_TTL));
    };
    if !(200..300).contains(&status) {
        return Err(classify_http_error(status, retry_after));
    }
    parse_provider_body(provider, &body, now).map_err(|err| (err, FINANCE_ERROR_RETRY_TTL))
}

// ---- In-memory cache & background poll coordinator ----

#[derive(Default)]
struct ProviderCacheEntry {
    snapshot: FinanceProviderSnapshot,
    next_poll_at: Option<Instant>,
    rate_limit_until: Option<Instant>,
    in_flight: bool,
    config_fingerprint: String,
    /// Bumped on every invalidation/fingerprint change. A worker captures the
    /// generation at spawn and only writes its result if it still matches, so
    /// a rotated secret's slow fetch can never land under the new credential.
    generation: u64,
}

static FINANCE_CACHE: LazyLock<Mutex<HashMap<FinanceWidget, ProviderCacheEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

type FinanceListener = dyn Fn() + Send + Sync;
static FINANCE_LISTENERS: Mutex<Vec<(FinanceWidget, Weak<FinanceListener>)>> =
    Mutex::new(Vec::new());

/// Registers a flyout update callback while the caller holds its strong reference.
pub fn subscribe_finance_updates(widget: FinanceWidget, listener: &Arc<FinanceListener>) {
    if let Ok(mut listeners) = FINANCE_LISTENERS.lock() {
        listeners.retain(|(_, listener)| listener.strong_count() > 0);
        listeners.push((widget, Arc::downgrade(listener)));
    }
}

fn notify_finance_update(provider: FinanceWidget) {
    let listeners = FINANCE_LISTENERS.lock().map_or_else(
        |_| Vec::new(),
        |mut listeners| {
            listeners.retain(|(_, listener)| listener.strong_count() > 0);
            listeners
                .iter()
                .filter(|(widget, _)| *widget == provider || *widget == FinanceWidget::TotalRevenue)
                .filter_map(|(_, listener)| listener.upgrade())
                .collect()
        },
    );
    for listener in listeners {
        listener();
    }
}

fn provider_fingerprint(provider: FinanceWidget, settings: &DockSettings) -> String {
    match provider {
        FinanceWidget::Shopify => normalize_shopify_store_domain(&settings.shopify_store_domain),
        _ => String::new(),
    }
}

/// Clears cached data for one provider (or all providers when `TotalRevenue` is passed).
/// Call after saving/clearing a DPAPI secret or changing `shopify_store_domain`.
///
/// The entry is kept (not removed) with a bumped generation: an in-flight
/// worker still finds/touches `in_flight`, and its completion is dropped by the
/// generation check instead of resurrecting the entry with stale results and a
/// fresh 10-minute lock. `in_flight` itself is left alone — the running worker
/// owns clearing it, so invalidation can never spawn a second concurrent fetch.
pub fn invalidate_finance_cache(widget: FinanceWidget) {
    let mut map = FINANCE_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let reset = |entry: &mut ProviderCacheEntry| {
        entry.generation = entry.generation.wrapping_add(1);
        entry.snapshot = FinanceProviderSnapshot::default();
        entry.next_poll_at = None;
        entry.rate_limit_until = None;
    };
    if widget == FinanceWidget::TotalRevenue {
        for entry in map.values_mut() {
            reset(entry);
        }
    } else if let Some(entry) = map.get_mut(&widget) {
        reset(entry);
    }
    drop(map);
}

/// Reads the current cached snapshot for one provider without triggering network I/O.
#[must_use]
pub fn finance_provider_snapshot(provider: FinanceWidget) -> FinanceProviderSnapshot {
    FINANCE_CACHE
        .lock()
        .ok()
        .and_then(|map| map.get(&provider).map(|entry| entry.snapshot.clone()))
        .unwrap_or_default()
}

/// Computes the live `TotalRevenueSummary` from the in-memory cache without triggering network I/O.
#[must_use]
pub fn finance_total_revenue_summary(settings: &DockSettings) -> TotalRevenueSummary {
    let providers: Vec<(FinanceWidget, bool, FinanceProviderSnapshot)> = FinanceWidget::PROVIDERS
        .into_iter()
        .map(|p| (p, p.is_configured(settings), finance_provider_snapshot(p)))
        .collect();
    aggregate_total_revenue(
        &providers,
        settings.finance_monthly_goal_usd,
        current_unix_secs(),
    )
}

/// Returns which Finance providers should be polled given the currently enabled widgets.
/// Opt-in invariant: disabled widgets (and unconfigured providers) are never returned.
#[must_use]
pub fn active_finance_providers(settings: &DockSettings) -> Vec<FinanceWidget> {
    let total_enabled = settings.is_widget_enabled(FinanceWidget::TotalRevenue.id());
    FinanceWidget::PROVIDERS
        .into_iter()
        .filter(|&provider| {
            (total_enabled || settings.is_widget_enabled(provider.id()))
                && provider.is_configured(settings)
        })
        .collect()
}

/// Polls due Finance providers on background threads. Respects opt-in gating, the 10-minute
/// cache TTL, and HTTP 429 `Retry-After` backoff windows.
pub fn poll_finance_widgets(settings: &DockSettings, force: bool) {
    for provider in active_finance_providers(settings) {
        poll_single_finance_provider(provider, settings, force);
    }
}

/// Polls a single Finance provider (or all configured providers when `TotalRevenue` is passed).
pub fn poll_finance_widget(widget: FinanceWidget, settings: &DockSettings, force: bool) {
    if widget == FinanceWidget::TotalRevenue {
        for provider in FinanceWidget::PROVIDERS {
            if provider.is_configured(settings) {
                poll_single_finance_provider(provider, settings, force);
            }
        }
    } else if widget.is_configured(settings) {
        poll_single_finance_provider(widget, settings, force);
    }
}

fn poll_single_finance_provider(provider: FinanceWidget, settings: &DockSettings, force: bool) {
    let Some(secret_key) = provider.secret_key() else {
        return;
    };
    let fingerprint = provider_fingerprint(provider, settings);
    let now = Instant::now();
    let generation = {
        let mut map = FINANCE_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = map.entry(provider).or_default();
        if entry.config_fingerprint != fingerprint {
            // Preserve in_flight: resetting it here let a second worker spawn
            // while the first was still running; both completions then raced.
            let in_flight = entry.in_flight;
            let generation = entry.generation.wrapping_add(1);
            *entry = ProviderCacheEntry {
                config_fingerprint: fingerprint.clone(),
                generation,
                in_flight,
                ..Default::default()
            };
        }
        if entry.in_flight {
            return;
        }
        // Strictly respect active 429 Retry-After backoff even on forced clicks.
        if entry.rate_limit_until.is_some_and(|until| now < until) {
            return;
        }
        if !force && entry.next_poll_at.is_some_and(|due| now < due) {
            return;
        }
        entry.in_flight = true;
        entry.snapshot.loading = true;
        let generation = entry.generation;
        drop(map);
        generation
    };

    notify_finance_update(provider);
    let shopify_domain = settings.shopify_store_domain.clone();
    let spawned = std::thread::Builder::new()
        .name(format!("otb-{}", provider.id()))
        .spawn(move || {
            let result = match read_dpapi_secret(secret_key) {
                Some(secret) if valid_finance_secret(&secret) => {
                    fetch_provider_live(provider, &secret, &shopify_domain)
                }
                _ => Err((FinanceError::Unauthorized, FINANCE_CACHE_TTL)),
            };
            let finished = Instant::now();
            {
                let mut map = FINANCE_CACHE
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let Some(entry) = map.get_mut(&provider) else {
                    notify_finance_update(provider);
                    return;
                };
                entry.in_flight = false;
                entry.snapshot.loading = false;
                // Stale generation (secret rotated / invalidated mid-flight):
                // drop the result instead of writing another credential's
                // data under the new one — and don't arm the 10-min TTL.
                if entry.generation != generation {
                    notify_finance_update(provider);
                    return;
                }
                match result {
                    Ok(metrics) => {
                        entry.snapshot.metrics = Some(metrics);
                        entry.snapshot.error = None;
                        entry.snapshot.stale = false;
                        entry.snapshot.fetched_unix_secs = Some(current_unix_secs());
                        entry.snapshot.retry_after_secs = None;
                        entry.rate_limit_until = None;
                        entry.next_poll_at = Some(finished + FINANCE_CACHE_TTL);
                    }
                    Err((err, backoff)) => {
                        entry.snapshot.error = Some(err);
                        entry.snapshot.stale = entry.snapshot.metrics.is_some();
                        entry.snapshot.retry_after_secs =
                            (err == FinanceError::RateLimited).then_some(backoff.as_secs());
                        entry.next_poll_at = Some(finished + backoff);
                        entry.rate_limit_until =
                            (err == FinanceError::RateLimited).then_some(finished + backoff);
                    }
                }
                drop(map);
            }
            notify_finance_update(provider);
        })
        .is_ok();

    if !spawned {
        let mut map = FINANCE_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = map.get_mut(&provider) {
            entry.in_flight = false;
            entry.snapshot.loading = false;
        }
        drop(map);
    }
    if !spawned {
        notify_finance_update(provider);
    }
}

#[cfg(test)]
mod tests;
