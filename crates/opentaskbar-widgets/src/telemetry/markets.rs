//! Zero-API-key Markets (Crypto, FX & Gold) telemetry provider.
//!
//! Queries public read-only HTTPS endpoints through the shared WinHTTP client:
//! - Binance public 24hr ticker (`api.binance.com`) for `BTCUSDT`, `ETHUSDT`, `PAXGUSDT` (Gold),
//!   and `USDTTRY` (24h FX reference delta + fallback).
//! - ExchangeRate-API open endpoint (`open.er-api.com/v6/latest/USD`) for `USD/TRY` and `EUR/TRY`.
//!
//! No API key or account is used, and zero network requests occur until the `markets` widget
//! is enabled. Polling runs on a conservative 5-minute cadence with `Retry-After` and
//! exponential rate-limit backoff.

use crate::telemetry::*;

/// Conservative automatic polling interval (5 minutes).
pub const MARKETS_POLL_SECS: u64 = 300;
/// Minimum interval between user-triggered manual refreshes (15 seconds).
pub const MARKETS_MANUAL_COOLDOWN_SECS: u64 = 15;
/// Maximum retained intraday price samples per ticker for the flyout sparkline.
pub const MARKETS_HISTORY_CAP: usize = 32;
/// Backoff ceiling after consecutive network/rate-limit failures (15 minutes).
pub const MARKETS_MAX_BACKOFF_SECS: u64 = 900;

const BINANCE_HOST: &str = "api.binance.com";
const BINANCE_TICKER_PATH: &str =
    "/api/v3/ticker/24hr?symbols=%5B%22BTCUSDT%22,%22ETHUSDT%22,%22PAXGUSDT%22,%22USDTTRY%22%5D";
const ER_API_HOST: &str = "open.er-api.com";
const ER_API_USD_PATH: &str = "/v6/latest/USD";

/// Directional market regime driving the reactive Direct2D `SurfaceAtmosphere::Market` wash
/// and candlestick/equilibrium motifs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MarketTrend {
    /// 24h change strictly above `+0.5%`.
    Bullish,
    /// 24h change strictly below `-0.5%`.
    Bearish,
    /// Equilibrium band `-0.5%..=+0.5%` (or unavailable).
    #[default]
    Flat,
}

impl MarketTrend {
    /// Classifies a signed 24h percentage change into `Bullish`, `Bearish`, or `Flat`.
    #[must_use]
    pub fn from_change_pct(change_pct: f64) -> Self {
        if !change_pct.is_finite() {
            return Self::Flat;
        }
        if change_pct > 0.5 {
            Self::Bullish
        } else if change_pct < -0.5 {
            Self::Bearish
        } else {
            Self::Flat
        }
    }
}

/// Supported Markets tickers (`BTC`, `ETH`, `USD/TRY`, `EUR/TRY`, `GOLD`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MarketSymbol {
    #[default]
    Btc = 0,
    Eth = 1,
    UsdTry = 2,
    EurTry = 3,
    Gold = 4,
}

impl MarketSymbol {
    pub const ALL: [Self; 5] = [Self::Btc, Self::Eth, Self::UsdTry, Self::EurTry, Self::Gold];

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Canonical persisted setting code (`"BTC"`, `"ETH"`, `"USDTRY"`, `"EURTRY"`, `"GOLD"`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Btc => "BTC",
            Self::Eth => "ETH",
            Self::UsdTry => "USDTRY",
            Self::EurTry => "EURTRY",
            Self::Gold => "GOLD",
        }
    }

    /// Short display ticker for chips, switchers, and watchlist rows.
    #[must_use]
    pub const fn display_ticker(self) -> &'static str {
        match self {
            Self::Btc => "BTC",
            Self::Eth => "ETH",
            Self::UsdTry => "USD/TRY",
            Self::EurTry => "EUR/TRY",
            Self::Gold => "GOLD",
        }
    }

    /// Descriptive instrument title for the flyout hero header and Settings picker.
    #[must_use]
    pub fn display_name(self) -> String {
        match self {
            Self::Btc => "Bitcoin (BTC)".to_owned(),
            Self::Eth => "Ethereum (ETH)".to_owned(),
            Self::UsdTry => "USD / TRY".to_owned(),
            Self::EurTry => "EUR / TRY".to_owned(),
            Self::Gold => format!("{} (XAU/USD)", loc::t("MarketsAssetGold")),
        }
    }

    /// True for Turkish Lira quoted FX pairs (`USD/TRY`, `EUR/TRY`).
    #[must_use]
    pub const fn is_try_quoted(self) -> bool {
        matches!(self, Self::UsdTry | Self::EurTry)
    }

    /// Parses a persisted or user-supplied symbol string, falling back to `Btc`.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let compact: String = raw
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        match compact.as_str() {
            "ETH" | "ETHUSDT" | "ETHEREUM" => Self::Eth,
            "USDTRY" | "USDTTRY" => Self::UsdTry,
            "EURTRY" => Self::EurTry,
            "GOLD" | "XAU" | "XAUUSD" | "PAXG" | "PAXGUSDT" => Self::Gold,
            _ => Self::Btc,
        }
    }

    /// Cycles to the next ticker in `BTC -> ETH -> USD/TRY -> EUR/TRY -> GOLD -> BTC` order.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Btc => Self::Eth,
            Self::Eth => Self::UsdTry,
            Self::UsdTry => Self::EurTry,
            Self::EurTry => Self::Gold,
            Self::Gold => Self::Btc,
        }
    }
}

/// Live quote and retained intraday price history for one market ticker.
#[derive(Clone, Debug, PartialEq)]
pub struct MarketQuote {
    pub symbol: MarketSymbol,
    pub price: f64,
    pub change_pct: f64,
    pub history: VecDeque<f64>,
}

impl MarketQuote {
    #[must_use]
    pub fn trend(&self) -> MarketTrend {
        MarketTrend::from_change_pct(self.change_pct)
    }

    #[must_use]
    pub fn compact_price(&self) -> String {
        format_market_price_compact(self.symbol, self.price)
    }

    #[must_use]
    pub fn full_price(&self) -> String {
        format_market_price_full(self.symbol, self.price)
    }

    #[must_use]
    pub fn signed_delta(&self) -> String {
        format_market_delta(self.change_pct)
    }

    #[must_use]
    pub fn normalized_sparkline(&self) -> Vec<f32> {
        let prices: Vec<f64> = self.history.iter().copied().collect();
        normalize_market_sparkline(&prices)
    }
}

/// Latest transport/refresh status of the Markets provider.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarketsStatus {
    #[default]
    Idle,
    Loading,
    Ok,
    RateLimited,
    Error,
}

/// Shared in-memory Markets cache owned by `WidgetRuntime`.
#[derive(Clone, Debug, Default)]
pub struct MarketsCache {
    pub quotes: [Option<MarketQuote>; 5],
    pub loading: bool,
    pub last_fetch: Option<Instant>,
    pub last_manual_refresh: Option<Instant>,
    pub next_retry_at: Option<Instant>,
    pub consecutive_failures: u32,
    pub status: MarketsStatus,
    pub generation: u64,
}

impl MarketsCache {
    #[must_use]
    pub fn quote(&self, symbol: MarketSymbol) -> Option<&MarketQuote> {
        self.quotes[symbol.index()].as_ref()
    }

    #[must_use]
    pub fn has_any_quote(&self) -> bool {
        self.quotes.iter().any(Option::is_some)
    }

    /// Drops every cached quote and sparkline history when the widget is turned off and
    /// bumps `generation` so any in-flight worker discards its late response.
    pub fn release(&mut self) {
        self.quotes = [None, None, None, None, None];
        self.loading = false;
        self.last_fetch = None;
        self.last_manual_refresh = None;
        self.next_retry_at = None;
        self.consecutive_failures = 0;
        self.status = MarketsStatus::Idle;
        self.generation = self.generation.wrapping_add(1);
    }

    /// Updates or inserts a quote while appending `price` to its bounded intraday history.
    pub fn record_quote(
        &mut self,
        symbol: MarketSymbol,
        price: f64,
        change_pct: Option<f64>,
        seed_ohl: Option<(f64, f64, f64)>,
    ) {
        if !price.is_finite() || price <= 0.0 {
            return;
        }
        let slot = &mut self.quotes[symbol.index()];
        if let Some(existing) = slot {
            existing.price = price;
            if existing.history.len() >= MARKETS_HISTORY_CAP {
                existing.history.pop_front();
            }
            existing.history.push_back(price);
            existing.change_pct = change_pct.unwrap_or_else(|| {
                existing
                    .history
                    .front()
                    .copied()
                    .filter(|&first| first > 0.0)
                    .map_or(0.0, |first| ((price - first) / first) * 100.0)
            });
        } else {
            let mut history = VecDeque::with_capacity(MARKETS_HISTORY_CAP);
            if let Some((open, low, high)) = seed_ohl
                && open.is_finite()
                && low.is_finite()
                && high.is_finite()
                && open > 0.0
                && low > 0.0
                && high > 0.0
            {
                history.push_back(open);
                if price >= open {
                    history.push_back(low);
                    history.push_back(high);
                } else {
                    history.push_back(high);
                    history.push_back(low);
                }
            }
            history.push_back(price);
            *slot = Some(MarketQuote {
                symbol,
                price,
                change_pct: change_pct.filter(|v| v.is_finite()).unwrap_or(0.0),
                history,
            });
        }
    }
}

/// Parsed Binance `/api/v3/ticker/24hr` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct BinanceTicker {
    pub symbol: String,
    pub last_price: f64,
    pub change_pct: f64,
    pub open_price: Option<f64>,
    pub high_price: Option<f64>,
    pub low_price: Option<f64>,
}

/// Parsed ExchangeRate-API FX pair quotes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxRates {
    pub usd_try: f64,
    pub eur_try: f64,
}

fn json_f64(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .filter(|v| v.is_finite())
}

/// Parses Binance `/api/v3/ticker/24hr` JSON array payload into typed tickers.
#[must_use]
pub fn parse_binance_tickers(body: &str) -> Option<Vec<BinanceTicker>> {
    let root: serde_json::Value = serde_json::from_str(body).ok()?;
    let entries = root.as_array()?;
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(symbol) = entry.get("symbol").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(last_price) = entry.get("lastPrice").and_then(json_f64) else {
            continue;
        };
        if last_price <= 0.0 {
            continue;
        }
        let change_pct = entry
            .get("priceChangePercent")
            .and_then(json_f64)
            .unwrap_or(0.0);
        let open_price = entry
            .get("openPrice")
            .and_then(json_f64)
            .filter(|&v| v > 0.0);
        let high_price = entry
            .get("highPrice")
            .and_then(json_f64)
            .filter(|&v| v > 0.0);
        let low_price = entry
            .get("lowPrice")
            .and_then(json_f64)
            .filter(|&v| v > 0.0);
        out.push(BinanceTicker {
            symbol: symbol.to_ascii_uppercase(),
            last_price,
            change_pct,
            open_price,
            high_price,
            low_price,
        });
    }
    (!out.is_empty()).then_some(out)
}

/// Parses `open.er-api.com/v6/latest/USD` JSON into `USD/TRY` and `EUR/TRY`.
#[must_use]
pub fn parse_er_api_fx(body: &str) -> Option<FxRates> {
    let root: serde_json::Value = serde_json::from_str(body).ok()?;
    if root
        .get("result")
        .and_then(|v| v.as_str())
        .is_some_and(|r| !r.eq_ignore_ascii_case("success"))
    {
        return None;
    }
    let rates = root.get("rates")?;
    let try_rate = rates.get("TRY").and_then(json_f64)?;
    let eur_rate = rates.get("EUR").and_then(json_f64)?;
    if try_rate <= 0.0 || eur_rate <= 0.0 {
        return None;
    }
    let eur_try = try_rate / eur_rate;
    if !eur_try.is_finite() || eur_try <= 0.0 {
        return None;
    }
    Some(FxRates {
        usd_try: try_rate,
        eur_try,
    })
}

/// Formats a compact chip price (`$96.4k`, `$2.68k`, `₺34.85`).
#[must_use]
pub fn format_market_price_compact(symbol: MarketSymbol, price: f64) -> String {
    if !price.is_finite() || price <= 0.0 {
        return "—".to_owned();
    }
    if symbol.is_try_quoted() {
        format!("₺{price:.2}")
    } else if price >= 10_000.0 {
        format!("${:.1}k", price / 1_000.0)
    } else if price >= 1_000.0 {
        format!("${:.2}k", price / 1_000.0)
    } else {
        format!("${price:.2}")
    }
}

fn format_grouped_integer(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Formats a full precision trading-desk price for the flyout hero and watchlist.
#[must_use]
pub fn format_market_price_full(symbol: MarketSymbol, price: f64) -> String {
    if !price.is_finite() || price <= 0.0 {
        return "—".to_owned();
    }
    if symbol.is_try_quoted() {
        format!("₺{price:.2}")
    } else if price >= 10_000.0 {
        format!("${}", format_grouped_integer(price.round() as u64))
    } else {
        let cents = (price * 100.0).round() as u64;
        format!(
            "${}.{:02}",
            format_grouped_integer(cents / 100),
            cents % 100
        )
    }
}

/// Formats a signed 24h percentage change (`+2.4%`, `-1.8%`, `0.0%`).
#[must_use]
pub fn format_market_delta(change_pct: f64) -> String {
    if !change_pct.is_finite() || change_pct.abs() < 0.05 {
        "0.0%".to_owned()
    } else if change_pct > 0.0 {
        format!("+{change_pct:.1}%")
    } else {
        format!("{change_pct:.1}%")
    }
}

/// Normalizes a price series into `[0.18..=0.95]` so `FlyoutBlock::Chart` (which scales
/// relative to the series maximum) renders price movement across the full plot height.
#[must_use]
pub fn normalize_market_sparkline(prices: &[f64]) -> Vec<f32> {
    let valid: Vec<f64> = prices
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .collect();
    if valid.is_empty() {
        return Vec::new();
    }
    if valid.len() == 1 {
        return vec![0.55, 0.55];
    }
    let min = valid.iter().copied().fold(f64::INFINITY, f64::min);
    let max = valid.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = max - min;
    if !span.is_finite() || span <= f64::EPSILON * max.max(1.0) {
        return vec![0.55; valid.len()];
    }
    valid
        .into_iter()
        .map(|v| (0.18 + ((v - min) / span) * 0.77) as f32)
        .collect()
}

/// Computes the backoff delay (in seconds) after a failed or rate-limited fetch.
#[must_use]
pub fn markets_backoff_secs(consecutive_failures: u32, retry_after: Option<u32>) -> u64 {
    if let Some(ra) = retry_after {
        return u64::from(ra).clamp(30, MARKETS_MAX_BACKOFF_SECS);
    }
    let shift = consecutive_failures.saturating_sub(1).min(4);
    (120_u64.saturating_mul(1_u64 << shift)).min(MARKETS_MAX_BACKOFF_SECS)
}

/// Applies parsed Binance + ER-API payloads into `cache`, updating quotes, sparklines, and status.
pub fn apply_markets_payload(
    cache: &mut MarketsCache,
    binance: Option<&[BinanceTicker]>,
    fx: Option<FxRates>,
    rate_limited: bool,
    retry_after: Option<u32>,
    now: Instant,
) {
    let mut updated_any = false;
    let mut binance_usdt_try: Option<&BinanceTicker> = None;

    if let Some(tickers) = binance {
        for ticker in tickers {
            let seed = match (ticker.open_price, ticker.low_price, ticker.high_price) {
                (Some(o), Some(l), Some(h)) => Some((o, l, h)),
                _ => None,
            };
            match ticker.symbol.as_str() {
                "BTCUSDT" => {
                    cache.record_quote(
                        MarketSymbol::Btc,
                        ticker.last_price,
                        Some(ticker.change_pct),
                        seed,
                    );
                    updated_any = true;
                }
                "ETHUSDT" => {
                    cache.record_quote(
                        MarketSymbol::Eth,
                        ticker.last_price,
                        Some(ticker.change_pct),
                        seed,
                    );
                    updated_any = true;
                }
                "PAXGUSDT" => {
                    cache.record_quote(
                        MarketSymbol::Gold,
                        ticker.last_price,
                        Some(ticker.change_pct),
                        seed,
                    );
                    updated_any = true;
                }
                "USDTTRY" => {
                    binance_usdt_try = Some(ticker);
                }
                _ => {}
            }
        }
    }

    if let Some(rates) = fx {
        let usd_delta = binance_usdt_try.map(|t| t.change_pct);
        let usd_seed =
            binance_usdt_try.and_then(|t| match (t.open_price, t.low_price, t.high_price) {
                (Some(o), Some(l), Some(h)) => Some((o, l, h)),
                _ => None,
            });
        cache.record_quote(MarketSymbol::UsdTry, rates.usd_try, usd_delta, usd_seed);
        cache.record_quote(MarketSymbol::EurTry, rates.eur_try, None, None);
        updated_any = true;
    } else if let Some(usdt_try) = binance_usdt_try {
        let seed = match (usdt_try.open_price, usdt_try.low_price, usdt_try.high_price) {
            (Some(o), Some(l), Some(h)) => Some((o, l, h)),
            _ => None,
        };
        cache.record_quote(
            MarketSymbol::UsdTry,
            usdt_try.last_price,
            Some(usdt_try.change_pct),
            seed,
        );
        updated_any = true;
    }

    cache.loading = false;
    if updated_any {
        cache.last_fetch = Some(now);
        cache.consecutive_failures = 0;
        cache.status = if rate_limited {
            MarketsStatus::RateLimited
        } else {
            MarketsStatus::Ok
        };
        cache.next_retry_at = if rate_limited {
            Some(now + Duration::from_secs(markets_backoff_secs(1, retry_after)))
        } else {
            Some(now + Duration::from_secs(MARKETS_POLL_SECS))
        };
    } else {
        cache.consecutive_failures = cache.consecutive_failures.saturating_add(1);
        cache.status = if rate_limited {
            MarketsStatus::RateLimited
        } else {
            MarketsStatus::Error
        };
        let delay = markets_backoff_secs(cache.consecutive_failures, retry_after);
        cache.next_retry_at = Some(now + Duration::from_secs(delay));
    }
}

/// Checks whether a refresh should start right now and claims the single in-flight slot.
pub(crate) fn claim_markets_refresh(
    cache: &mut MarketsCache,
    manual: bool,
    now: Instant,
) -> Option<u64> {
    if cache.loading {
        return None;
    }
    if manual {
        if cache.last_manual_refresh.is_some_and(|at| {
            now.saturating_duration_since(at) < Duration::from_secs(MARKETS_MANUAL_COOLDOWN_SECS)
        }) {
            return None;
        }
        cache.last_manual_refresh = Some(now);
    } else if let Some(next_at) = cache.next_retry_at {
        if now < next_at {
            return None;
        }
    } else if cache.last_fetch.is_some_and(|at| {
        now.saturating_duration_since(at) < Duration::from_secs(MARKETS_POLL_SECS)
    }) {
        return None;
    }
    cache.loading = true;
    if !cache.has_any_quote() {
        cache.status = MarketsStatus::Loading;
    }
    Some(cache.generation)
}

/// Spawns at most one background WinHTTP worker to refresh Binance + ER-API quotes,
/// then invokes `on_complete` so any open live flyout repaints immediately.
pub fn request_markets_refresh_with<F>(
    cache: &Arc<Mutex<MarketsCache>>,
    manual: bool,
    on_complete: F,
) -> bool
where
    F: FnOnce() + Send + 'static,
{
    let generation = {
        let Ok(mut guard) = cache.lock() else {
            return false;
        };
        let Some(claimed_gen) = claim_markets_refresh(&mut guard, manual, Instant::now()) else {
            return false;
        };
        claimed_gen
    };

    let worker_cache = Arc::clone(cache);
    let spawned = std::thread::Builder::new()
        .name("opentaskbar-markets".to_owned())
        .spawn(move || {
            let headers = [("Accept", "application/json")];
            let mut rate_limited = false;
            let mut retry_after: Option<u32> = None;

            let binance =
                match winhttp_json("GET", BINANCE_HOST, BINANCE_TICKER_PATH, &headers, None) {
                    Some((200, body, _)) => parse_binance_tickers(&body),
                    Some((429, _, ra)) => {
                        rate_limited = true;
                        retry_after = retry_after.max(ra);
                        None
                    }
                    Some((status, _, ra)) if is_retryable_status(status) => {
                        retry_after = retry_after.max(ra);
                        None
                    }
                    _ => None,
                };

            let fx = match winhttp_json("GET", ER_API_HOST, ER_API_USD_PATH, &headers, None) {
                Some((200, body, _)) => parse_er_api_fx(&body),
                Some((429, _, ra)) => {
                    rate_limited = true;
                    retry_after = retry_after.max(ra);
                    None
                }
                Some((status, _, ra)) if is_retryable_status(status) => {
                    retry_after = retry_after.max(ra);
                    None
                }
                _ => None,
            };

            if let Ok(mut guard) = worker_cache.lock() {
                if guard.generation != generation {
                    return;
                }
                apply_markets_payload(
                    &mut guard,
                    binance.as_deref(),
                    fx,
                    rate_limited,
                    retry_after,
                    Instant::now(),
                );
            }
            on_complete();
        })
        .is_ok();

    if !spawned
        && let Ok(mut guard) = cache.lock()
        && guard.generation == generation
    {
        guard.loading = false;
        guard.status = MarketsStatus::Error;
    }
    spawned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn market_trend_classifies_thresholds_and_non_finite() {
        assert_eq!(MarketTrend::from_change_pct(2.4), MarketTrend::Bullish);
        assert_eq!(MarketTrend::from_change_pct(0.51), MarketTrend::Bullish);
        assert_eq!(MarketTrend::from_change_pct(0.5), MarketTrend::Flat);
        assert_eq!(MarketTrend::from_change_pct(0.0), MarketTrend::Flat);
        assert_eq!(MarketTrend::from_change_pct(-0.5), MarketTrend::Flat);
        assert_eq!(MarketTrend::from_change_pct(-0.51), MarketTrend::Bearish);
        assert_eq!(MarketTrend::from_change_pct(-4.2), MarketTrend::Bearish);
        assert_eq!(MarketTrend::from_change_pct(f64::NAN), MarketTrend::Flat);
        assert_eq!(
            MarketTrend::from_change_pct(f64::INFINITY),
            MarketTrend::Flat
        );
    }

    #[test]
    fn market_symbol_parse_and_cycle_order() {
        assert_eq!(MarketSymbol::parse("BTC"), MarketSymbol::Btc);
        assert_eq!(MarketSymbol::parse("eth"), MarketSymbol::Eth);
        assert_eq!(MarketSymbol::parse("USD/TRY"), MarketSymbol::UsdTry);
        assert_eq!(MarketSymbol::parse("eurtry"), MarketSymbol::EurTry);
        assert_eq!(MarketSymbol::parse("GOLD"), MarketSymbol::Gold);
        assert_eq!(MarketSymbol::parse("PAXGUSDT"), MarketSymbol::Gold);
        assert_eq!(MarketSymbol::parse("unknown"), MarketSymbol::Btc);

        let mut sym = MarketSymbol::Btc;
        let mut seen = Vec::new();
        for _ in 0..5 {
            seen.push(sym);
            sym = sym.next();
        }
        assert_eq!(seen, MarketSymbol::ALL);
        assert_eq!(sym, MarketSymbol::Btc);
    }

    #[test]
    fn parses_binance_24hr_ticker_array() {
        let payload = r#"[
            {"symbol":"BTCUSDT","lastPrice":"96420.50","priceChangePercent":"2.43","openPrice":"94133.10","highPrice":"97200.00","lowPrice":"93800.00"},
            {"symbol":"ETHUSDT","lastPrice":"2684.50","priceChangePercent":"-1.85","openPrice":"2735.00","highPrice":"2750.00","lowPrice":"2650.00"},
            {"symbol":"PAXGUSDT","lastPrice":"2650.25","priceChangePercent":"0.12"},
            {"symbol":"USDTTRY","lastPrice":"34.86","priceChangePercent":"0.22"},
            {"symbol":"BAD","lastPrice":"-5"}
        ]"#;
        let tickers = parse_binance_tickers(payload).expect("valid Binance array");
        assert_eq!(tickers.len(), 4);
        assert_eq!(tickers[0].symbol, "BTCUSDT");
        assert!((tickers[0].last_price - 96420.50).abs() < 1e-6);
        assert!((tickers[0].change_pct - 2.43).abs() < 1e-6);
        assert_eq!(tickers[1].symbol, "ETHUSDT");
        assert!((tickers[1].change_pct - (-1.85)).abs() < 1e-6);
        assert_eq!(tickers[2].symbol, "PAXGUSDT");
        assert_eq!(tickers[3].symbol, "USDTTRY");

        assert!(parse_binance_tickers("[]").is_none());
        assert!(parse_binance_tickers("not json").is_none());
    }

    #[test]
    fn parses_er_api_usd_rates_and_computes_eur_try() {
        let payload = r#"{
            "result": "success",
            "base_code": "USD",
            "rates": { "USD": 1, "TRY": 34.85, "EUR": 0.945 }
        }"#;
        let fx = parse_er_api_fx(payload).expect("valid ER-API payload");
        assert!((fx.usd_try - 34.85).abs() < 1e-6);
        assert!((fx.eur_try - (34.85 / 0.945)).abs() < 1e-6);

        assert!(parse_er_api_fx(r#"{"result":"error","rates":{"TRY":34.8,"EUR":0.9}}"#).is_none());
        assert!(parse_er_api_fx(r#"{"result":"success","rates":{"TRY":34.8,"EUR":0}}"#).is_none());
    }

    #[test]
    fn formats_compact_and_full_prices_and_signed_deltas() {
        assert_eq!(
            format_market_price_compact(MarketSymbol::Btc, 96_420.5),
            "$96.4k"
        );
        assert_eq!(
            format_market_price_compact(MarketSymbol::Eth, 2_684.5),
            "$2.68k"
        );
        assert_eq!(
            format_market_price_compact(MarketSymbol::Gold, 950.25),
            "$950.25"
        );
        assert_eq!(
            format_market_price_compact(MarketSymbol::UsdTry, 34.85),
            "₺34.85"
        );
        assert_eq!(
            format_market_price_compact(MarketSymbol::EurTry, 36.924),
            "₺36.92"
        );
        assert_eq!(
            format_market_price_full(MarketSymbol::Btc, 96_420.4),
            "$96,420"
        );
        assert_eq!(
            format_market_price_full(MarketSymbol::Eth, 2_684.5),
            "$2,684.50"
        );
        assert_eq!(
            format_market_price_full(MarketSymbol::UsdTry, 34.85),
            "₺34.85"
        );
        assert_eq!(format_market_price_compact(MarketSymbol::Btc, 0.0), "—");

        assert_eq!(format_market_delta(2.43), "+2.4%");
        assert_eq!(format_market_delta(-1.85), "-1.9%");
        assert_eq!(format_market_delta(0.02), "0.0%");
        assert_eq!(format_market_delta(-0.02), "0.0%");
        assert_eq!(format_market_delta(f64::NAN), "0.0%");
    }

    #[test]
    fn sparkline_normalization_and_cache_lifecycle() {
        let norm = normalize_market_sparkline(&[94_000.0, 95_000.0, 96_000.0]);
        assert_eq!(norm.len(), 3);
        assert!((norm[0] - 0.18).abs() < 1e-4);
        assert!((norm[2] - 0.95).abs() < 1e-4);

        let flat = normalize_market_sparkline(&[34.85]);
        assert_eq!(flat, vec![0.55, 0.55]);

        let mut cache = MarketsCache::default();
        let now = Instant::now();
        let binance = parse_binance_tickers(
            r#"[
                {"symbol":"BTCUSDT","lastPrice":"96420","priceChangePercent":"2.4","openPrice":"94000","highPrice":"97000","lowPrice":"93800"},
                {"symbol":"ETHUSDT","lastPrice":"2680","priceChangePercent":"-1.8"},
                {"symbol":"PAXGUSDT","lastPrice":"2650","priceChangePercent":"0.1"},
                {"symbol":"USDTTRY","lastPrice":"34.85","priceChangePercent":"0.2"}
            ]"#,
        )
        .unwrap();
        let fx = FxRates {
            usd_try: 34.85,
            eur_try: 36.92,
        };
        apply_markets_payload(&mut cache, Some(&binance), Some(fx), false, None, now);
        assert_eq!(cache.status, MarketsStatus::Ok);
        assert!(cache.has_any_quote());
        assert_eq!(
            cache.quote(MarketSymbol::Btc).unwrap().trend(),
            MarketTrend::Bullish
        );
        assert_eq!(
            cache.quote(MarketSymbol::Eth).unwrap().trend(),
            MarketTrend::Bearish
        );
        assert_eq!(
            cache.quote(MarketSymbol::Gold).unwrap().trend(),
            MarketTrend::Flat
        );
        assert_eq!(cache.quote(MarketSymbol::Btc).unwrap().history.len(), 4);

        // Rate-limit backoff respects Retry-After and caps exponential growth.
        assert_eq!(markets_backoff_secs(1, Some(180)), 180);
        assert_eq!(markets_backoff_secs(1, Some(5)), 30);
        assert_eq!(markets_backoff_secs(1, None), 120);
        assert_eq!(markets_backoff_secs(2, None), 240);
        assert_eq!(markets_backoff_secs(10, None), MARKETS_MAX_BACKOFF_SECS);

        let prev_gen = cache.generation;
        cache.release();
        assert!(!cache.has_any_quote());
        assert_eq!(cache.generation, prev_gen.wrapping_add(1));
    }
}
