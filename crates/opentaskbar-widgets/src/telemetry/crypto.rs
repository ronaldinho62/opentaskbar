use crate::telemetry::*;
use opentaskbar_core::settings::{CRYPTO_ASSET_SYMBOLS, CRYPTO_QUOTE_SYMBOLS};
use serde_json::Value;

const KRAKEN_HOST: &str = "api.kraken.com";
const MAX_KRAKEN_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_KRAKEN_CANDLES: usize = 721;
const REQUEST_SPACING: std::time::Duration = std::time::Duration::from_millis(1_100);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CryptoStatus {
    #[default]
    Idle,
    Loading,
    Available,
    Unavailable,
    Failed,
    Stale,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CryptoAssetStatus {
    #[default]
    Unavailable,
    Available,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CryptoAssetSnapshot {
    pub symbol: String,
    pub pair: String,
    pub status: CryptoAssetStatus,
    pub close_price: Option<f64>,
    pub change_percent: Option<f64>,
    pub day_change_percent: Option<f64>,
    pub history: Vec<f64>,
    pub last_closed_at_unix: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CryptoMarketSnapshot {
    pub watchlist: Vec<String>,
    pub quote: String,
    pub period_hours: u32,
    pub retrieved_at_unix_ms: u64,
    pub assets: Vec<CryptoAssetSnapshot>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CryptoFetchOutcome {
    Available(CryptoMarketSnapshot),
}

pub(super) struct CryptoRefreshRequest<'a> {
    pub watchlist: &'a [String],
    pub quote: &'a str,
    pub refresh_minutes: u32,
    pub period_hours: u32,
    pub force: bool,
}

#[derive(Clone, Debug)]
pub struct CryptoCache {
    pub watchlist: Vec<String>,
    pub quote: String,
    pub period_hours: u32,
    pub snapshot: Option<CryptoMarketSnapshot>,
    pub status: CryptoStatus,
    pub loading: bool,
    last_success: Option<Instant>,
    retry_at: Option<Instant>,
    failures: u8,
    generation: u64,
}

impl Default for CryptoCache {
    fn default() -> Self {
        Self {
            watchlist: Vec::new(),
            quote: String::new(),
            period_hours: 0,
            snapshot: None,
            status: CryptoStatus::Idle,
            loading: false,
            last_success: None,
            retry_at: None,
            failures: 0,
            generation: 0,
        }
    }
}

/// Refreshes every selected spot pair on one worker, spacing public API calls by more than one
/// second and publishing only while the same watchlist, quote and period remain active.
pub fn refresh_crypto(
    cache: &std::sync::Arc<std::sync::Mutex<CryptoCache>>,
    watchlist: &[String],
    quote: &str,
    refresh_minutes: u32,
    period_hours: u32,
    force: bool,
    include_day_change: bool,
) {
    refresh_crypto_with(
        cache,
        CryptoRefreshRequest {
            watchlist,
            quote,
            refresh_minutes,
            period_hours,
            force,
        },
        move |list, quote, hours| {
            fetch_kraken_crypto_snapshot(list, quote, hours, include_day_change)
        },
        |name, work| {
            std::thread::Builder::new()
                .name(name)
                .spawn(work)
                .map(|_| ())
        },
    );
}

pub(super) fn refresh_crypto_with<F, S>(
    cache: &std::sync::Arc<std::sync::Mutex<CryptoCache>>,
    request: CryptoRefreshRequest<'_>,
    fetch: F,
    spawn: S,
) where
    F: FnOnce(&[String], &str, u32) -> Result<CryptoFetchOutcome, String> + Send + 'static,
    S: FnOnce(String, Box<dyn FnOnce() + Send + 'static>) -> std::io::Result<()>,
{
    let Some((watchlist, quote, period_hours)) =
        normalize_crypto_settings(request.watchlist, request.quote, request.period_hours)
    else {
        if let Ok(mut guard) = cache.lock() {
            invalidate_crypto_cache(&mut guard);
            guard.status = CryptoStatus::Unavailable;
        }
        return;
    };

    let now = Instant::now();
    let generation = {
        let Ok(mut guard) = cache.lock() else {
            return;
        };
        if guard.watchlist != watchlist
            || guard.quote != quote
            || guard.period_hours != period_hours
        {
            invalidate_crypto_cache(&mut guard);
            guard.watchlist.clone_from(&watchlist);
            guard.quote.clone_from(&quote);
            guard.period_hours = period_hours;
        }
        let interval =
            std::time::Duration::from_secs(u64::from(request.refresh_minutes.clamp(5, 60)) * 60);
        let retry_due = guard.retry_at.is_some_and(|retry_at| now >= retry_at);
        let refresh_due = guard.retry_at.is_none()
            && guard
                .last_success
                .is_none_or(|last_success| now.duration_since(last_success) >= interval);
        if guard.loading || (!request.force && !retry_due && !refresh_due) {
            return;
        }
        guard.loading = true;
        if guard.snapshot.is_none() {
            guard.status = CryptoStatus::Loading;
        }
        guard.generation
    };

    let worker_cache = std::sync::Arc::clone(cache);
    let worker_watchlist = watchlist.clone();
    let worker_quote = quote.clone();
    let work = Box::new(move || {
        let result = fetch(&worker_watchlist, &worker_quote, period_hours);
        complete_crypto_fetch(
            &worker_cache,
            generation,
            &worker_watchlist,
            &worker_quote,
            period_hours,
            result,
            Instant::now(),
        );
    });
    if spawn("opentaskbar-crypto".to_owned(), work).is_err() {
        complete_crypto_fetch(
            cache,
            generation,
            &watchlist,
            &quote,
            period_hours,
            Err("crypto worker could not start".to_owned()),
            now,
        );
    }
}

pub fn clear_crypto_cache(cache: &mut CryptoCache) {
    invalidate_crypto_cache(cache);
}

fn normalize_crypto_settings(
    watchlist: &[String],
    quote: &str,
    period_hours: u32,
) -> Option<(Vec<String>, String, u32)> {
    let mut normalized_watchlist = Vec::with_capacity(watchlist.len());
    for symbol in watchlist {
        let symbol = symbol.trim().to_ascii_uppercase();
        if !CRYPTO_ASSET_SYMBOLS.contains(&symbol.as_str()) {
            return None;
        }
        if !normalized_watchlist.contains(&symbol) {
            normalized_watchlist.push(symbol);
        }
    }
    let quote = quote.trim().to_ascii_uppercase();
    (!normalized_watchlist.is_empty()
        && CRYPTO_QUOTE_SYMBOLS.contains(&quote.as_str())
        && matches!(period_hours, 1 | 24 | 168))
    .then_some((normalized_watchlist, quote, period_hours))
}

fn invalidate_crypto_cache(cache: &mut CryptoCache) {
    cache.generation = cache.generation.wrapping_add(1);
    cache.watchlist.clear();
    cache.quote.clear();
    cache.period_hours = 0;
    cache.snapshot = None;
    cache.status = CryptoStatus::Idle;
    cache.loading = false;
    cache.last_success = None;
    cache.retry_at = None;
    cache.failures = 0;
}

fn complete_crypto_fetch(
    cache: &std::sync::Arc<std::sync::Mutex<CryptoCache>>,
    generation: u64,
    watchlist: &[String],
    quote: &str,
    period_hours: u32,
    result: Result<CryptoFetchOutcome, String>,
    now: Instant,
) {
    let Ok(mut guard) = cache.lock() else {
        return;
    };
    if guard.generation != generation
        || guard.watchlist != watchlist
        || guard.quote != quote
        || guard.period_hours != period_hours
    {
        return;
    }
    guard.loading = false;
    match result {
        Ok(CryptoFetchOutcome::Available(snapshot)) => {
            if !valid_crypto_snapshot(&snapshot, watchlist, quote, period_hours) {
                mark_crypto_failure(&mut guard, now);
                return;
            }
            let available = snapshot
                .assets
                .iter()
                .filter(|asset| asset.status == CryptoAssetStatus::Available);
            let stale_after = period_interval_seconds(period_hours).saturating_mul(2);
            let stale = available.clone().any(|asset| {
                asset.last_closed_at_unix.is_some_and(|closed| {
                    current_unix_seconds().saturating_sub(closed) > stale_after
                })
            });
            guard.status = if available.count() == 0 {
                CryptoStatus::Unavailable
            } else if stale {
                CryptoStatus::Stale
            } else {
                CryptoStatus::Available
            };
            guard.snapshot = Some(snapshot);
            guard.last_success = Some(now);
            guard.retry_at = None;
            guard.failures = 0;
        }
        Err(_) => mark_crypto_failure(&mut guard, now),
    }
}

fn valid_crypto_snapshot(
    snapshot: &CryptoMarketSnapshot,
    watchlist: &[String],
    quote: &str,
    period_hours: u32,
) -> bool {
    snapshot.watchlist == watchlist
        && snapshot.quote == quote
        && snapshot.period_hours == period_hours
        && snapshot.assets.len() == watchlist.len()
        && snapshot
            .assets
            .iter()
            .zip(watchlist)
            .all(|(asset, symbol)| {
                asset.symbol == *symbol
                    && asset.pair == format!("{symbol}/{quote}")
                    && match asset.status {
                        CryptoAssetStatus::Available => {
                            asset
                                .close_price
                                .is_some_and(|price| price.is_finite() && price > 0.0)
                                && !asset.history.is_empty()
                                && asset
                                    .history
                                    .iter()
                                    .all(|price| price.is_finite() && *price > 0.0)
                                && asset.last_closed_at_unix.is_some()
                        }
                        CryptoAssetStatus::Unavailable => {
                            asset.close_price.is_none()
                                && asset.change_percent.is_none()
                                && asset.day_change_percent.is_none()
                                && asset.history.is_empty()
                                && asset.last_closed_at_unix.is_none()
                        }
                    }
            })
}

fn mark_crypto_failure(cache: &mut CryptoCache, now: Instant) {
    cache.failures = cache.failures.saturating_add(1);
    let backoff_minutes = 2u64.saturating_pow(u32::from(cache.failures - 1)).min(15);
    cache.retry_at = Some(now + std::time::Duration::from_secs(backoff_minutes * 60));
    let has_usable_snapshot = cache.snapshot.as_ref().is_some_and(|snapshot| {
        snapshot
            .assets
            .iter()
            .any(|asset| asset.status == CryptoAssetStatus::Available)
    });
    cache.status = if has_usable_snapshot {
        CryptoStatus::Stale
    } else {
        CryptoStatus::Failed
    };
}

fn fetch_kraken_crypto_snapshot(
    watchlist: &[String],
    quote: &str,
    period_hours: u32,
    include_day_change: bool,
) -> Result<CryptoFetchOutcome, String> {
    let (interval_minutes, point_count) = crypto_period_config(period_hours)
        .ok_or_else(|| "crypto period is unsupported".to_owned())?;
    let mut assets = Vec::with_capacity(watchlist.len());
    for (index, symbol) in watchlist.iter().enumerate() {
        if index > 0 {
            std::thread::sleep(REQUEST_SPACING);
        }
        let mut asset = fetch_kraken_asset(symbol, quote, interval_minutes, point_count)?;
        // The one-minute response covers at most twelve hours. Keep the configured
        // minute history and read the rolling day from five-minute closes.
        if include_day_change && period_hours == 1 && asset.status == CryptoAssetStatus::Available {
            std::thread::sleep(REQUEST_SPACING);
            asset.day_change_percent = fetch_kraken_asset(symbol, quote, 5, 288)
                .ok()
                .and_then(|day| day.day_change_percent);
        }
        assets.push(asset);
    }
    Ok(CryptoFetchOutcome::Available(CryptoMarketSnapshot {
        watchlist: watchlist.to_vec(),
        quote: quote.to_owned(),
        period_hours,
        retrieved_at_unix_ms: current_unix_millis(),
        assets,
    }))
}

fn fetch_kraken_asset(
    symbol: &str,
    quote: &str,
    interval_minutes: u32,
    point_count: usize,
) -> Result<CryptoAssetSnapshot, String> {
    let path = format!(
        "/0/public/OHLC?pair={symbol}%2F{quote}&interval={interval_minutes}&assetVersion=1"
    );
    let (status, body) = winhttp_get(KRAKEN_HOST, &path, &[("Accept", "application/json")])
        .ok_or_else(|| "Kraken request failed".to_owned())?;
    if status != 200 {
        return Err(format!("Kraken returned HTTP {status}"));
    }
    parse_kraken_ohlc(&body, symbol, quote, interval_minutes, point_count)
}

pub(super) fn parse_kraken_ohlc(
    body: &str,
    symbol: &str,
    quote: &str,
    interval_minutes: u32,
    point_count: usize,
) -> Result<CryptoAssetSnapshot, String> {
    let pair = format!("{symbol}/{quote}");
    let unavailable = || CryptoAssetSnapshot {
        symbol: symbol.to_owned(),
        pair: pair.clone(),
        status: CryptoAssetStatus::Unavailable,
        close_price: None,
        change_percent: None,
        day_change_percent: None,
        history: Vec::new(),
        last_closed_at_unix: None,
    };
    if body.len() > MAX_KRAKEN_RESPONSE_BYTES {
        return Err("Kraken response exceeds the supported size".to_owned());
    }
    let root: Value =
        serde_json::from_str(body).map_err(|_| "Kraken response is malformed".to_owned())?;
    let errors = root
        .get("error")
        .and_then(Value::as_array)
        .ok_or_else(|| "Kraken response schema is unsupported".to_owned())?;
    if !errors.is_empty() {
        if errors.iter().all(|error| {
            error
                .as_str()
                .is_some_and(|message| message.contains("Unknown asset pair"))
        }) {
            return Ok(unavailable());
        }
        return Err("Kraken returned an API error".to_owned());
    }
    let result = root
        .get("result")
        .and_then(Value::as_object)
        .ok_or_else(|| "Kraken response schema is unsupported".to_owned())?;
    if result.get("last").and_then(Value::as_u64).is_none() {
        return Err("Kraken response is missing its cursor".to_owned());
    }
    let Some(rows) = result.get(&pair).and_then(Value::as_array) else {
        return Ok(unavailable());
    };
    if rows.len() > MAX_KRAKEN_CANDLES {
        return Err("Kraken response has too many candles".to_owned());
    }
    // Kraken documents the final row as the current, uncommitted interval.
    let Some(closed_rows) = rows.get(..rows.len().saturating_sub(1)) else {
        return Ok(unavailable());
    };
    if closed_rows.is_empty() {
        return Ok(unavailable());
    }
    let mut candles = Vec::with_capacity(closed_rows.len());
    for row in closed_rows {
        let fields = row
            .as_array()
            .filter(|fields| fields.len() == 8)
            .ok_or_else(|| "Kraken candle row is malformed".to_owned())?;
        let opened_at = fields[0]
            .as_u64()
            .ok_or_else(|| "Kraken candle timestamp is invalid".to_owned())?;
        let close = fields[4]
            .as_str()
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
            .ok_or_else(|| "Kraken candle close is invalid".to_owned())?;
        if candles
            .last()
            .is_some_and(|(previous, _): &(u64, f64)| opened_at <= *previous)
        {
            return Err("Kraken candles are not ordered".to_owned());
        }
        candles.push((opened_at, close));
    }
    let Some((last_opened_at, close_price)) = candles.last().copied() else {
        return Ok(unavailable());
    };
    let history_start = candles.len().saturating_sub(point_count);
    let history = candles[history_start..]
        .iter()
        .map(|(_, price)| *price)
        .collect::<Vec<_>>();
    let change_percent = (candles.len() > point_count)
        .then(|| {
            let previous = candles[candles.len() - point_count - 1].1;
            (close_price / previous - 1.0) * 100.0
        })
        .filter(|change| change.is_finite());
    let day_change_percent = last_opened_at.checked_sub(86_400).and_then(|start| {
        let index = candles
            .binary_search_by_key(&start, |candle| candle.0)
            .ok()?;
        let change = (close_price / candles[index].1 - 1.0) * 100.0;
        change.is_finite().then_some(change)
    });
    Ok(CryptoAssetSnapshot {
        symbol: symbol.to_owned(),
        pair,
        status: CryptoAssetStatus::Available,
        close_price: Some(close_price),
        change_percent,
        day_change_percent,
        history,
        last_closed_at_unix: Some(last_opened_at.saturating_add(u64::from(interval_minutes) * 60)),
    })
}

fn crypto_period_config(period_hours: u32) -> Option<(u32, usize)> {
    match period_hours {
        1 => Some((1, 60)),
        24 => Some((60, 24)),
        168 => Some((240, 42)),
        _ => None,
    }
}

fn period_interval_seconds(period_hours: u32) -> u64 {
    crypto_period_config(period_hours).map_or(0, |(interval, _)| u64::from(interval) * 60)
}

fn current_unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

fn current_unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            duration.as_millis().min(u128::from(u64::MAX)) as u64
        })
}
