#![allow(clippy::map_unwrap_or)]
use crate::*;
use opentaskbar_ui::atmosphere::{DayArcPhase, SkyTime, SurfaceAtmosphere};
use opentaskbar_ui::flyout::{
    FlyoutButton, GalleryBadge, GalleryInk, GalleryItem, GalleryQuote, GallerySelect,
    GallerySurface, GalleryText,
};
use opentaskbar_widgets::telemetry::TrafficWindow;

/// Shared refresh button for flyout detail specs (row id 1).
fn refresh_button() -> FlyoutButton {
    FlyoutButton::new(1, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C)
}

/// One gallery element followed by `gap` DIPs of spacing.
pub(crate) fn gallery(item: GalleryItem, gap: f32) -> FlyoutBlock {
    FlyoutBlock::Gallery { item, gap }
}

pub(crate) fn gallery_spec(surface: GallerySurface, width_dips: f32) -> FlyoutSpec {
    FlyoutSpec {
        atmosphere: None,
        title: String::new(),
        subtitle: None,
        width_dips,
        blocks: vec![gallery(GalleryItem::Surface(surface), 0.0)],
    }
}

pub(crate) const ANALYTICS_SELECT_ID: u32 = 30;
const ANALYTICS_OPTION_ID_BASE: u32 = 31;
const ANALYTICS_BAR_ID_BASE: u32 = 200;

/// Selector state of an open analytics flyout.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AnalyticsFlyoutView {
    pub(crate) period: telemetry::AnalyticsPeriod,
    pub(crate) menu_open: bool,
}

impl AnalyticsFlyoutView {
    /// Applies a selector or bar click; returns `false` for unrelated ids.
    pub(crate) fn click(&mut self, id: u32) -> bool {
        if id == ANALYTICS_SELECT_ID {
            self.menu_open = !self.menu_open;
            return true;
        }
        if let Some(period) = id
            .checked_sub(ANALYTICS_OPTION_ID_BASE)
            .and_then(|index| telemetry::AnalyticsPeriod::ALL.get(index as usize))
        {
            self.period = *period;
            self.menu_open = false;
            return true;
        }
        id >= ANALYTICS_BAR_ID_BASE
    }
}

fn analytics_date_label(raw: &str) -> String {
    let date = raw.split(['T', ' ']).next().unwrap_or(raw);
    let parts: Vec<u32> = date.split('-').filter_map(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [.., month, day] if (1..=12).contains(month) && (1..=31).contains(day) => {
            telemetry::format_month_day(loc::language(), *month, *day, true)
        }
        _ => raw.to_owned(),
    }
}

/// Symbolic accent tones every flyout builder shares, resolved from the active
/// palette so theme packs, editor overrides and the Windows accent reach them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GalleryTones {
    pub blue: Rgb,
    pub mint: Rgb,
    pub amber: Rgb,
    pub red: Rgb,
}

pub(crate) fn gallery_tones(is_dark: bool) -> GalleryTones {
    let pal = opentaskbar_design::active_palette(is_dark);
    GalleryTones {
        blue: pal.widget_blue,
        mint: pal.success,
        amber: pal.warning,
        red: pal.danger_fg,
    }
}

fn trend_ink(tones: GalleryTones, has_change: bool, positive: bool) -> GalleryInk {
    match (has_change, positive) {
        (false, _) => GalleryInk::Sub,
        (true, true) => GalleryInk::Tint(tones.mint),
        (true, false) => GalleryInk::Tint(tones.red),
    }
}

fn quote_line(
    tones: GalleryTones,
    value: Option<&String>,
    change: Option<&String>,
    positive: bool,
) -> GalleryItem {
    GalleryItem::Spread {
        left: GalleryText::new(
            value.cloned().unwrap_or_else(|| "—".to_owned()),
            29.68,
            true,
            GalleryInk::Text,
        ),
        right: change.as_ref().map(|text| {
            GalleryText::new(
                text.to_owned(),
                14.0,
                true,
                trend_ink(tones, true, positive),
            )
        }),
        height: 35.0,
    }
}

fn chart_color(tones: GalleryTones, has_change: bool, positive: bool) -> (u8, u8, u8) {
    if has_change && !positive {
        tones.red
    } else {
        tones.mint
    }
}

fn samples(points: &[Option<f32>]) -> Vec<f32> {
    points.iter().filter_map(|point| *point).collect()
}

/// One normalized live/offline channel row for the streaming flyouts.
struct StreamFlyoutChannel {
    login: String,
    display_name: String,
    category: String,
    is_live: bool,
    followers: Option<u64>,
    title: String,
    viewers: u64,
}

/// Shared Twitch/Kick flyout builder. Live rows are followed by offline rows,
/// mapped to unified action row IDs `100..` alongside the exact login snapshot,
/// avoiding TOCTOU mismatches if a poll completes while the flyout is open.
#[allow(clippy::too_many_arguments)]
fn stream_flyout_with_logins<FC, FL>(
    cache_empty: bool,
    cache_error: bool,
    live: Vec<StreamFlyoutChannel>,
    offline: Vec<StreamFlyoutChannel>,
    primary: Option<StreamFlyoutChannel>,
    live_count: u16,
    title_key: &str,
    live_now_key: &str,
    all_offline_key: &str,
    offline_section_key: &str,
    hero_color: (u8, u8, u8),
    live_color: (u8, u8, u8),
    offline_color: (u8, u8, u8),
    format_count: FC,
    followers_label: FL,
) -> (FlyoutSpec, Vec<String>)
where
    FC: Fn(u64) -> String,
    FL: Fn(u64) -> String,
{
    let status = if live_count > 0 {
        loc::t_fmt(live_now_key, &[&live_count.to_string()])
    } else {
        loc::t(all_offline_key)
    };
    let hero_right_value = if let Some(primary) = &primary {
        if primary.is_live {
            format_count(primary.viewers)
        } else if let Some(followers) = primary.followers {
            format_count(followers)
        } else {
            "0".to_owned()
        }
    } else {
        live_count.to_string()
    };
    let mut row_logins: Vec<String> = Vec::new();
    let mut blocks = vec![FlyoutBlock::HeroHeader {
        glyph: 0xE93E,
        glyph_color: hero_color,
        title: loc::t(title_key),
        subtitle: Some(status),
        right_value: Some(hero_right_value),
    }];
    if cache_empty {
        blocks.push(FlyoutBlock::Note(if cache_error {
            loc::t("SystemDataUnavailable")
        } else {
            loc::t("AiUsageStatusLoading")
        }));
    } else {
        for channel in &live {
            let id = 100 + row_logins.len() as u32;
            row_logins.push(channel.login.clone());
            let mut parts: Vec<String> = Vec::with_capacity(3);
            if !channel.category.is_empty() {
                parts.push(channel.category.clone());
            }
            if let Some(followers) = channel.followers {
                parts.push(followers_label(followers));
            }
            if !channel.title.is_empty() {
                parts.push(channel.title.clone());
            }
            let subtitle = parts.join(" · ");
            blocks.push(FlyoutBlock::GlyphActionRow {
                id,
                glyph: 0xEA3A,
                glyph_color: live_color,
                title: channel.display_name.clone(),
                subtitle: (!subtitle.is_empty()).then_some(subtitle),
                badge: Some(format_count(channel.viewers)),
            });
        }
        if !offline.is_empty() {
            blocks.push(FlyoutBlock::Separator);
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t(offline_section_key),
                value: offline.len().to_string(),
            });
            for channel in &offline {
                let id = 100 + row_logins.len() as u32;
                row_logins.push(channel.login.clone());
                blocks.push(FlyoutBlock::GlyphActionRow {
                    id,
                    glyph: 0xE7C8,
                    glyph_color: offline_color,
                    title: channel.display_name.clone(),
                    subtitle: None,
                    badge: channel.followers.map(&format_count),
                });
            }
        }
    }
    blocks.push(FlyoutBlock::Separator);
    blocks.push(FlyoutBlock::ButtonBar(vec![
        refresh_button(),
        FlyoutButton::new(2, loc::t("Settings"), false).with_glyph(0xE713),
    ]));
    (
        FlyoutSpec {
            atmosphere: None,
            title: loc::t(title_key),
            subtitle: None,
            width_dips: 320.0,
            blocks,
        },
        row_logins,
    )
}

impl WidgetRuntime {
    pub fn stock_market_spec(display: &StockMarketDisplay, is_dark: bool) -> FlyoutSpec {
        Self::stock_market_spec_with_mode(display, is_dark, false)
    }

    pub fn stock_market_spec_with_mode(
        display: &StockMarketDisplay,
        is_dark: bool,
        show_candles: bool,
    ) -> FlyoutSpec {
        use opentaskbar_core::settings::StockMarketPeriod;
        let tones = gallery_tones(is_dark);
        let mut spec = gallery_spec(GallerySurface::Neutral, 380.0);
        let has_change = display.change.is_some();
        spec.blocks.push(gallery(
            GalleryItem::Market {
                badge: Some(GalleryBadge::Glyph {
                    glyph: 0xe9d2,
                    tone: chart_color(tones, has_change, display.change_positive),
                }),
                title: display.symbol.clone(),
                title_size: 14.0,
                subtitle: display.exchange.clone(),
                right: GalleryText::new(
                    display.price.clone().unwrap_or_else(|| "—".to_owned()),
                    21.0,
                    true,
                    GalleryInk::Text,
                ),
            },
            16.0,
        ));
        let periods = [
            ("StockPeriodShortDay", StockMarketPeriod::Day),
            ("StockPeriodShortWeek", StockMarketPeriod::Week),
            ("StockPeriodShortMonth", StockMarketPeriod::Month),
            ("StockPeriodShortYear", StockMarketPeriod::Year),
        ];
        spec.blocks.push(FlyoutBlock::SegmentedTabs {
            items: periods
                .iter()
                .enumerate()
                .map(|(index, (key, period))| {
                    (10 + index as u32, loc::t(key), display.period == *period)
                })
                .collect(),
            disabled: false,
        });
        let period_heading = loc::t(match display.period {
            StockMarketPeriod::Day => "StockPeriodToday",
            StockMarketPeriod::Week => "StockPeriodPastWeek",
            StockMarketPeriod::Month => "StockPeriodPastMonth",
            StockMarketPeriod::Year => "StockPeriodPastYear",
        });
        spec.blocks.push(gallery(
            GalleryItem::Spread {
                left: GalleryText::new(period_heading, 14.0, false, GalleryInk::Text),
                right: display.change.as_ref().map(|change| {
                    GalleryText::new(
                        change.clone(),
                        14.0,
                        true,
                        trend_ink(tones, true, display.change_positive),
                    )
                }),
                height: 20.3,
            },
            14.0,
        ));
        let candles = display
            .candles
            .iter()
            .filter_map(|candle| {
                let values = (
                    candle.open as f32,
                    candle.high as f32,
                    candle.low as f32,
                    candle.close as f32,
                );
                [values.0, values.1, values.2, values.3]
                    .into_iter()
                    .all(f32::is_finite)
                    .then_some(values)
            })
            .collect::<Vec<_>>();
        let state_follows = display.price.is_none() || display.stale;
        let chart_gap = if state_follows { 16.0 } else { 0.0 };
        if show_candles && !candles.is_empty() {
            spec.blocks.push(FlyoutBlock::CandlestickChart {
                label: display.symbol.clone(),
                candles,
            });
        } else {
            spec.blocks.push(gallery(
                GalleryItem::Area {
                    values: candles.iter().map(|(_, _, _, close)| *close).collect(),
                    color: chart_color(tones, has_change, display.change_positive),
                },
                chart_gap,
            ));
        }
        if display.price.is_none() {
            let kind = match display.status_key {
                "StockMarketNotConfigured" => flyout::FlyoutStateKind::Unconfigured,
                "CryptoLoading" => flyout::FlyoutStateKind::Loading,
                "StockMarketNoData" => flyout::FlyoutStateKind::Empty,
                _ => flyout::FlyoutStateKind::Error,
            };
            let (action_id, action_label) = match kind {
                flyout::FlyoutStateKind::Unconfigured => (Some(2), Some(loc::t("Settings"))),
                flyout::FlyoutStateKind::Error => (Some(1), Some(loc::t("FlyoutRetry"))),
                _ => (None, None),
            };
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind,
                title: loc::t(display.status_key),
                detail: None,
                action_id,
                action_label,
            });
        } else if display.stale {
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind: flyout::FlyoutStateKind::Stale,
                title: loc::t("FlyoutDelayedData"),
                detail: display
                    .freshness
                    .clone()
                    .or_else(|| Some(loc::t(display.status_key))),
                action_id: Some(1),
                action_label: Some(loc::t("FlyoutRetry")),
            });
        }
        spec
    }

    pub fn crypto_spec(display: &CryptoDisplay, is_dark: bool) -> FlyoutSpec {
        Self::crypto_spec_with_period(display, is_dark, 24)
    }

    pub fn crypto_spec_with_period(
        display: &CryptoDisplay,
        is_dark: bool,
        _period_hours: u32,
    ) -> FlyoutSpec {
        let tones = gallery_tones(is_dark);
        let mut spec = gallery_spec(GallerySurface::Neutral, 344.0);
        let badge = match display.symbol.as_str() {
            "BTC" => GalleryBadge::Coin {
                symbol: "\u{20bf}".to_owned(),
                fill: (0xe7, 0x98, 0x36),
                ink: (0x23, 0x1b, 0x10),
            },
            symbol => {
                let rgb = crypto_monogram_color_rgb(symbol);
                GalleryBadge::Coin {
                    symbol: if symbol == "ETH" {
                        "\u{39e}".to_owned()
                    } else {
                        symbol.chars().take(1).collect()
                    },
                    fill: (
                        ((rgb >> 16) & 0xFF) as u8,
                        ((rgb >> 8) & 0xFF) as u8,
                        (rgb & 0xFF) as u8,
                    ),
                    ink: (0x23, 0x1b, 0x10),
                }
            }
        };
        let asset_name = crypto_asset_name(&display.symbol);
        spec.blocks.push(gallery(
            GalleryItem::Market {
                badge: Some(badge),
                title: asset_name.clone(),
                title_size: 15.68,
                subtitle: display.pair.clone(),
                right: GalleryText::new(display.period_label.clone(), 12.6, false, GalleryInk::Sub),
            },
            16.0,
        ));
        spec.blocks.push(gallery(
            quote_line(
                tones,
                display.price.as_ref(),
                display.change.as_ref(),
                display.change_positive,
            ),
            16.0,
        ));
        let state_follows = display.price.is_none() || display.stale;
        let quotes: Vec<GalleryQuote> = display
            .watchlist
            .iter()
            .map(|asset| {
                let change = asset.change.clone().unwrap_or_default();
                GalleryQuote {
                    name: crypto_asset_name(&asset.symbol),
                    symbol: asset.symbol.clone(),
                    price: asset.price.clone().unwrap_or_else(|| "—".to_owned()),
                    change_ink: trend_ink(
                        tones,
                        !change.is_empty(),
                        !change.starts_with(['-', '\u{2212}']) && !change.contains('\u{2212}'),
                    ),
                    change,
                }
            })
            .collect();
        spec.blocks.push(gallery(
            GalleryItem::Area {
                values: samples(&display.history),
                color: chart_color(tones, display.change.is_some(), display.change_positive),
            },
            if quotes.is_empty() && !state_follows {
                0.0
            } else {
                16.0
            },
        ));
        if !quotes.is_empty() {
            spec.blocks.push(gallery(
                GalleryItem::Quotes(quotes),
                if state_follows { 16.0 } else { 0.0 },
            ));
        }
        if display.price.is_none() {
            let kind = if display.status_key == "CryptoLoading" {
                flyout::FlyoutStateKind::Loading
            } else {
                flyout::FlyoutStateKind::Error
            };
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind,
                title: loc::t(display.status_key),
                detail: None,
                action_id: (kind == flyout::FlyoutStateKind::Error)
                    .then_some(CRYPTO_ACTION_REFRESH),
                action_label: (kind == flyout::FlyoutStateKind::Error)
                    .then(|| loc::t("FlyoutRetry")),
            });
        } else if display.stale {
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind: flyout::FlyoutStateKind::Stale,
                title: loc::t("FlyoutDelayedData"),
                detail: display
                    .as_of
                    .clone()
                    .or_else(|| Some(loc::t(display.status_key))),
                action_id: Some(CRYPTO_ACTION_REFRESH),
                action_label: Some(loc::t("FlyoutRetry")),
            });
        }
        spec
    }

    pub fn currency_spec(display: &CurrencyDisplay, is_dark: bool) -> FlyoutSpec {
        Self::currency_spec_with_converter(display, is_dark, "1")
    }

    pub fn currency_spec_with_converter(
        display: &CurrencyDisplay,
        is_dark: bool,
        amount_text: &str,
    ) -> FlyoutSpec {
        let tones = gallery_tones(is_dark);
        let mut spec = gallery_spec(GallerySurface::Neutral, 356.0);
        spec.blocks.push(gallery(
            GalleryItem::Spread {
                left: GalleryText::new(display.pair.clone(), 21.0, true, GalleryInk::Text),
                right: display
                    .published_on
                    .clone()
                    .map(|date| GalleryText::new(date, 12.6, false, GalleryInk::Sub)),
                height: 30.4,
            },
            16.0,
        ));
        spec.blocks.push(gallery(
            quote_line(
                tones,
                display.rate.as_ref(),
                display.change.as_ref(),
                display.change_positive,
            ),
            16.0,
        ));
        spec.blocks.push(gallery(
            GalleryItem::Area {
                values: samples(&display.history),
                color: chart_color(tones, display.change.is_some(), display.change_positive),
            },
            16.0,
        ));
        if display.low_30d.is_some() || display.high_30d.is_some() {
            spec.blocks.push(gallery(
                GalleryItem::Range {
                    low_label: loc::t("FinanceLow"),
                    low: display.low_30d.clone().unwrap_or_else(|| "—".to_owned()),
                    high_label: loc::t("FinanceHigh"),
                    high: display.high_30d.clone().unwrap_or_else(|| "—".to_owned()),
                },
                16.0,
            ));
        }
        let state_follows = display.rate.is_none() || display.stale;
        spec.blocks.push(gallery(
            GalleryItem::Converter {
                id: CURRENCY_INPUT_AMOUNT,
                value: amount_text.to_owned(),
                unit: display.base.clone(),
                output: format_converted_currency(amount_text, display.rate_value, &display.quote),
            },
            if state_follows { 16.0 } else { 0.0 },
        ));
        if display.rate.is_none() {
            let kind = if display.status_key == "CurrencyLoading" {
                flyout::FlyoutStateKind::Loading
            } else {
                flyout::FlyoutStateKind::Error
            };
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind,
                title: loc::t(display.status_key),
                detail: None,
                action_id: (kind == flyout::FlyoutStateKind::Error)
                    .then_some(CURRENCY_ACTION_REFRESH),
                action_label: (kind == flyout::FlyoutStateKind::Error)
                    .then(|| loc::t("FlyoutRetry")),
            });
        } else if display.stale {
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind: flyout::FlyoutStateKind::Stale,
                title: loc::t("FlyoutDelayedData"),
                detail: display
                    .published_on
                    .clone()
                    .or_else(|| Some(loc::t(display.status_key))),
                action_id: Some(CURRENCY_ACTION_REFRESH),
                action_label: Some(loc::t("FlyoutRetry")),
            });
        }
        spec
    }

    pub fn weather_spec(
        snap: &telemetry::WeatherCache,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let dash_or = |s: &str| {
            if s.is_empty() {
                "—".to_owned()
            } else {
                s.to_owned()
            }
        };
        let city = if snap.city.is_empty() {
            settings.weather_city.clone()
        } else {
            snap.city.clone()
        };
        let unit = weather_unit(settings);
        let temp = snap.temp_c_val.map_or_else(
            || snap.temp_c.clone(),
            |c| telemetry::format_temperature_compact(c, unit),
        );
        let feels = snap.feels_like_c_val.map_or_else(
            || snap.feels_like.clone(),
            |c| telemetry::format_temperature_compact(c, unit),
        );
        let today_range = match (snap.today_hi_c, snap.today_lo_c) {
            (Some(hi), Some(lo)) => format!(
                "{} / {}",
                telemetry::format_temperature_compact(hi, unit),
                telemetry::format_temperature_compact(lo, unit)
            ),
            _ => snap.today_range.clone(),
        };
        let wind = snap.formatted_wind(unit);
        let atmosphere = (!snap.temp_c.is_empty()).then(|| {
            SurfaceAtmosphere::Weather(
                snap.kind,
                SkyTime::from_minutes(telemetry::local_minutes_of_day()),
            )
        });
        let mut spec = gallery_spec(GallerySurface::Weather, 328.0);
        let tones = gallery_tones(is_dark);
        spec.atmosphere = atmosphere;
        let (location, caption) = if city.is_empty() {
            (loc::t("WidgetWeather"), None)
        } else {
            (city, Some(loc::t("WidgetWeather")))
        };
        spec.blocks.push(gallery(
            GalleryItem::Head {
                glyph: 0xe81d,
                tone: tones.blue,
                title: location,
                right: caption,
                select: None,
            },
            16.0,
        ));
        spec.blocks.push(gallery(
            GalleryItem::WeatherNow {
                glyph: if atmosphere.is_some_and(SurfaceAtmosphere::is_clear_night) {
                    0xe708
                } else {
                    weather_icon_glyph(snap.kind)
                },
                temp: if snap.temp_c.is_empty() {
                    "—".to_owned()
                } else {
                    temp
                },
                condition: if snap.condition.is_empty() {
                    loc::t("WidgetWeather")
                } else {
                    snap.condition.clone()
                },
                feels: if snap.feels_like.is_empty() {
                    String::new()
                } else {
                    format!("{} {feels}", loc::t("FeelsLikeLabel"))
                },
            },
            16.0,
        ));
        let days: Vec<(u16, String, String)> = snap
            .forecast_days
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, (day, _condition, high_low))| {
                let kind = snap
                    .forecast_kinds
                    .get(i)
                    .copied()
                    .unwrap_or(WeatherKind::Cloudy);
                let range = if let Some((Some(hi), Some(lo))) =
                    snap.forecast_hi_lo_c.get(i).copied()
                    && hi.is_finite()
                    && lo.is_finite()
                {
                    format!(
                        "{} / {}",
                        telemetry::format_temperature_compact(hi, unit),
                        telemetry::format_temperature_compact(lo, unit)
                    )
                } else {
                    high_low.clone()
                };
                (weather_icon_glyph(kind), day.clone(), range)
            })
            .collect();
        let state_follows = if snap.temp_c.is_empty() {
            snap.loading || snap.fetch_failed
        } else {
            snap.fetch_failed
        };
        let tail = if state_follows { 16.0 } else { 0.0 };
        spec.blocks.push(gallery(
            GalleryItem::WeatherStats(vec![
                (loc::t("WeatherToday"), dash_or(&today_range)),
                (loc::t("WeatherHumidity"), dash_or(&snap.humidity)),
                (loc::t("WeatherWind"), dash_or(&wind)),
            ]),
            if days.is_empty() { tail } else { 8.0 },
        ));
        if !days.is_empty() {
            // The day list sits 8 DIP into the surrounding spacing on both sides.
            spec.blocks.push(gallery(
                GalleryItem::WeatherDays(days),
                if state_follows { 8.0 } else { -8.0 },
            ));
        }
        if snap.temp_c.is_empty() {
            if snap.loading {
                spec.blocks.push(FlyoutBlock::StateBanner {
                    kind: flyout::FlyoutStateKind::Loading,
                    title: loc::t("AiUsageStatusLoading"),
                    detail: None,
                    action_id: None,
                    action_label: None,
                });
            } else if snap.fetch_failed {
                spec.blocks.push(FlyoutBlock::StateBanner {
                    kind: flyout::FlyoutStateKind::Error,
                    title: loc::t("WeatherUnavailable"),
                    detail: None,
                    action_id: Some(1),
                    action_label: Some(loc::t("FlyoutRetry")),
                });
            }
        } else if snap.fetch_failed {
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind: flyout::FlyoutStateKind::Stale,
                title: loc::t("FlyoutDelayedData"),
                detail: None,
                action_id: Some(1),
                action_label: Some(loc::t("FlyoutRetry")),
            });
        }
        spec
    }

    /// Religious days of the coming week, and the bayram prayer time a couple of days
    /// ahead, as one section under the day's prayer times.
    fn push_religious_days(
        &self,
        blocks: &mut Vec<FlyoutBlock>,
        settings: &DockSettings,
        cache: &telemetry::PrayerCache,
    ) {
        let Some(now_sec) = telemetry::now_unix_sec() else {
            return;
        };
        let Some(today) =
            telemetry::prayer_city_today(Some(&cache.tz), now_sec, cache.isha_offset())
        else {
            return;
        };
        let Some((y, m, d)) = telemetry::parse_civil_date(&today) else {
            return;
        };
        let today_day = opentaskbar_core::days_from_civil(y, m as i64, d as i64);
        let live_update = std::sync::Arc::clone(&self.prayer_live_update);
        let Some(calendar) = telemetry::religious_calendar(&today, cache.m, move || {
            if let Ok(slot) = live_update.lock()
                && let Some(handle) = slot.as_ref()
            {
                handle.notify();
            }
        }) else {
            return;
        };
        let events = telemetry::upcoming_religious_days(
            &calendar,
            today_day,
            telemetry::RELIGIOUS_HORIZON_DAYS,
        );
        if events.is_empty() {
            return;
        }
        blocks.push(FlyoutBlock::Separator);
        for event in &events {
            let (glyph, color) = religious_day_style(event.kind);
            blocks.push(FlyoutBlock::HighlightRow {
                glyph,
                color,
                label: event.kind.localized(),
                value: telemetry::religious_day_when_text(event),
                image: None,
            });
        }
        // Bayram prayer: from the first known sunrise, shown from two days before until
        // an hour after it begins.
        let sunrise = cache.days.iter().find_map(|day| {
            let (y, m, d) = telemetry::parse_civil_date(&day.d)?;
            let (utc, offset) = day.event(telemetry::PrayerPeriod::Sunrise);
            Some((
                opentaskbar_core::days_from_civil(y, m as i64, d as i64),
                utc,
                offset,
            ))
        });
        if let Some((sun_day, sun_utc, offset)) = sunrise
            && let Some(event) = events.iter().find(|e| {
                e.kind.is_bayram_prayer_day()
                    && e.days_from_today <= telemetry::BAYRAM_PRAYER_LEAD_DAYS
            })
        {
            let at = telemetry::bayram_prayer_utc_min(sun_day, sun_utc, event.day);
            if now_sec.div_euclid(60) <= at + 60 {
                blocks.push(FlyoutBlock::HighlightRow {
                    glyph: 0xE823,
                    color: (0x34, 0xd3, 0x99),
                    label: loc::t("PrayerReligiousBayramPrayer"),
                    value: loc::t_fmt(
                        "PrayerReligiousBayramPrayerTime",
                        &[
                            &telemetry::format_prayer_time(at, offset, settings.clock_24_hour),
                            &telemetry::religious_day_when_text(event),
                        ],
                    ),
                    image: None,
                });
            }
        }
    }

    pub(crate) fn prayer_flyout_for(
        &self,
        id: &str,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let amber = gallery_tones(is_dark).amber;
        let mut blocks = vec![FlyoutBlock::HeaderBar {
            glyph: 0xE708,
            glyph_color: amber,
            title: widget_name("prayer"),
            right_text: None,
            right_text_color: None,
            action_id: None,
            action_glyph: None,
        }];
        let mut has_times = false;
        let city = self
            .prayer_chip_location(id, settings)
            .map(|(_, city)| city)
            .unwrap_or_default();
        if let Some(cache) = self.prayer_cache_for(id, settings)
            && let Some(moment) = self.prayer_moment_for(id, settings)
        {
            has_times = true;
            let day = &cache.days[moment.next_day_index];
            let format = |period| {
                let (utc, offset) = day.event(period);
                telemetry::format_prayer_time(utc, offset, settings.clock_24_hour)
            };
            let date_label = parse_iso_month_day(&day.d).unwrap_or_else(|| day.d.clone());
            blocks.push(FlyoutBlock::PrayerHero {
                next_name: moment.next.localized(),
                next_time: format(moment.next),
                remaining: telemetry::prayer_remaining_text(settings, moment.remaining_min),
                city: city.clone(),
                date_label,
                accent: amber,
            });
            let next_idx = telemetry::PrayerPeriod::ALL
                .iter()
                .position(|&p| p == moment.next)
                .unwrap_or(0);
            let items = telemetry::PrayerPeriod::ALL
                .iter()
                .enumerate()
                .map(|(i, &period)| {
                    (
                        period.localized(),
                        format(period),
                        period == moment.next,
                        i < next_idx,
                    )
                })
                .collect();
            blocks.push(FlyoutBlock::PrayerGrid {
                items,
                accent: amber,
            });
            if crate::setting_bool(settings, telemetry::PRAYER_IFTAR_SETTING, false)
                && let Some(card) = fasting_card(&cache.days, settings.clock_24_hour)
            {
                blocks.push(card);
            }
            self.push_religious_days(&mut blocks, settings, &cache);
        }
        if self.prayer_chip_location(id, settings).is_some() {
            let status = if self.prayer_fetching_for(id, settings) && !has_times {
                Some("PrayerStatusFetching")
            } else if self.prayer_error_status_key_for(id, settings).is_some() && has_times {
                Some("PrayerStatusCached")
            } else if !has_times {
                Some("PrayerUnavailable")
            } else if self.prayer_in_cooldown_for(id, settings) && !has_times {
                Some("PrayerStatusCooldown")
            } else {
                None
            };
            if let Some(key) = status {
                blocks.push(FlyoutBlock::Note(loc::t(key)));
            }
            if !has_times {
                blocks.push(FlyoutBlock::ButtonBar(vec![
                    FlyoutButton::new(1, loc::t("AiUsageRefresh"), true).with_accent(amber),
                    FlyoutButton::new(2, loc::t("Settings"), false),
                ]));
            }
        } else {
            blocks.push(FlyoutBlock::ButtonBar(vec![
                FlyoutButton::new(2, loc::t("PrayerChooseCity"), true).with_accent(amber),
            ]));
        }
        FlyoutSpec {
            atmosphere: match crate::active_special_day() {
                Some(motif) if has_times => Some(SurfaceAtmosphere::SpecialDay(motif)),
                _ => self
                    .prayer_period_for_widget(id, settings)
                    .map(SurfaceAtmosphere::Prayer),
            },
            title: String::new(),
            subtitle: None,
            width_dips: 360.0,
            blocks,
        }
    }

    /// YT Studio flyout: subscribers, the 28-day Studio summary with trends, the most
    /// viewed videos of the last 48 hours and the user's Kick channel.
    pub fn yt_studio_flyout(&self, settings: &DockSettings) -> FlyoutSpec {
        let cache = telemetry::yt_studio_cache()
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let mut blocks = Vec::new();
        let kick_page = cache.data.as_ref().is_some_and(|d| d.kick.is_some())
            && YT_STUDIO_PAGE.load(std::sync::atomic::Ordering::Relaxed) == 1;
        let title = if let Some(data) = &cache.data {
            // With a Kick channel the flyout is two pages, switched by these tabs.
            if data.kick.is_some() {
                blocks.push(FlyoutBlock::ButtonBar(vec![
                    FlyoutButton::new(
                        YT_STUDIO_TAB_YOUTUBE_ID,
                        "\u{E000}YouTube".to_owned(),
                        !kick_page,
                    ),
                    FlyoutButton::new(YT_STUDIO_TAB_KICK_ID, "\u{E000}Kick".to_owned(), kick_page),
                ]));
            }
            if kick_page {
                push_kick_page(&mut blocks, data);
            } else {
                push_yt_studio(&mut blocks, data);
            }
            // The channel name leads the page itself.
            String::new()
        } else {
            let key = if cache.loading {
                "AiUsageStatusLoading"
            } else {
                cache.error.map_or(
                    "SocialStatusConfigure",
                    telemetry::YtStudioError::status_key,
                )
            };
            blocks.push(FlyoutBlock::Note(loc::t(key)));
            loc::t("WidgetYtStudio")
        };
        if cache.data.is_some()
            && let Some(err) = cache.error
        {
            blocks.push(FlyoutBlock::Note(loc::t(err.status_key())));
        }
        let _ = settings;
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(
            if telemetry::yt_studio_signed_in() {
                vec![
                    FlyoutButton::new(1, loc::t("AiUsageRefresh"), true).with_glyph(0xE72C),
                    if kick_page {
                        FlyoutButton::new(YT_STUDIO_KICK_ID, loc::t("YtStudioOpenOnKick"), false)
                            .with_glyph(0xE8A7)
                    } else {
                        FlyoutButton::new(YT_STUDIO_OPEN_ID, loc::t("YtStudioOpen"), false)
                            .with_glyph(0xE714)
                    },
                    FlyoutButton::new(2, loc::t("Settings"), false).with_glyph(0xE713),
                ]
            } else {
                vec![FlyoutButton::new(2, loc::t("Settings"), true).with_glyph(0xE713)]
            },
        ));
        FlyoutSpec {
            // A soft wash in the page's brand colour: YouTube red or Kick green.
            atmosphere: Some(SurfaceAtmosphere::MediaCover {
                rgb: if kick_page {
                    (0x3A, 0xA8, 0x12)
                } else {
                    (0xC8, 0x1E, 0x2A)
                },
            }),
            title,
            subtitle: None,
            width_dips: 340.0,
            blocks,
        }
    }

    /// The page behind a YT Studio flyout row or button.
    pub fn yt_studio_link(&self, id: u32) -> Option<String> {
        let data = telemetry::yt_studio_cache().lock().ok()?.data.clone()?;
        match id {
            YT_STUDIO_OPEN_ID => Some(format!(
                "https://studio.youtube.com/channel/{}",
                data.channel_id
            )),
            YT_STUDIO_KICK_ID => data
                .kick
                .map(|kick| format!("https://kick.com/{}", kick.slug)),
            _ if id >= YT_STUDIO_KICK_VOD_ID => {
                let kick = data.kick?;
                let index = (id
                    - if id >= YT_STUDIO_KICK_VOD_OPEN_ID {
                        YT_STUDIO_KICK_VOD_OPEN_ID
                    } else {
                        YT_STUDIO_KICK_VOD_ID
                    }) as usize;
                let vod = data.kick_profile?.vods.get(index)?.clone();
                Some(if vod.video_uuid.is_empty() {
                    format!("https://kick.com/{}", kick.slug)
                } else {
                    format!("https://kick.com/{}/videos/{}", kick.slug, vod.video_uuid)
                })
            }
            _ => None,
        }
    }

    pub fn social_youtube_flyout(&self, settings: &DockSettings) -> FlyoutSpec {
        let configured = telemetry::social_is_configured(
            telemetry::SOCIAL_YOUTUBE_ID,
            &settings.youtube_channel_id,
        );
        let snap = self
            .social
            .lock()
            .ok()
            .map(|g| g.youtube.clone())
            .unwrap_or_default();
        let mut blocks = Vec::new();
        let (title, subtitle) = if let Some(stats) = snap.data {
            let subs_compact = if stats.hidden_subscriber_count {
                "—".to_owned()
            } else {
                telemetry::format_social_compact_count(stats.subscriber_count)
            };
            let subs_full = if stats.hidden_subscriber_count {
                "—".to_owned()
            } else {
                telemetry::format_grouped_count(stats.subscriber_count)
            };
            blocks.push(FlyoutBlock::Hero {
                value: subs_compact,
                caption: Some(loc::t("SocialSubscribers")),
                right_meta: Some(loc::t("WidgetSocialYouTube")),
                centered: false,
                large: true,
            });
            blocks.push(FlyoutBlock::MetricTiles(vec![
                (loc::t("SocialSubscribers"), subs_full),
                (
                    loc::t("SocialTotalViews"),
                    telemetry::format_social_compact_count(stats.view_count),
                ),
                (
                    loc::t("SocialVideos"),
                    telemetry::format_grouped_count(stats.video_count),
                ),
            ]));
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("SocialTotalViews"),
                value: telemetry::format_grouped_count(stats.view_count),
            });
            if let Some(err) = snap.error {
                blocks.push(FlyoutBlock::Note(loc::t(err.status_key())));
            }
            (
                stats.title,
                (!settings.youtube_channel_id.trim().is_empty())
                    .then(|| settings.youtube_channel_id.trim().to_owned()),
            )
        } else {
            let status_key = if !configured {
                if telemetry::normalize_social_handle(&settings.youtube_channel_id).is_some() {
                    "SocialStatusApiKeyRequired"
                } else {
                    "SocialStatusConfigure"
                }
            } else if snap.loading {
                "AiUsageStatusLoading"
            } else {
                snap.error.map_or(
                    "SocialStatusUnavailable",
                    telemetry::SocialError::status_key,
                )
            };
            blocks.push(FlyoutBlock::Note(loc::t(status_key)));
            (
                loc::t("WidgetSocialYouTube"),
                (!settings.youtube_channel_id.trim().is_empty())
                    .then(|| settings.youtube_channel_id.trim().to_owned()),
            )
        };
        let buttons = if configured {
            vec![
                FlyoutButton::new(1, loc::t("AiUsageRefresh"), true).with_glyph(0xE72C),
                FlyoutButton::new(2, loc::t("Settings"), false).with_glyph(0xE713),
            ]
        } else {
            vec![FlyoutButton::new(2, loc::t("Settings"), true).with_glyph(0xE713)]
        };
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(buttons));
        FlyoutSpec {
            atmosphere: None,
            title,
            subtitle,
            width_dips: 312.0,
            blocks,
        }
    }

    pub fn social_follower_flyout(
        &self,
        platform: telemetry::SocialFollowerPlatform,
        settings: &DockSettings,
    ) -> FlyoutSpec {
        let raw_handle = match platform {
            telemetry::SocialFollowerPlatform::Twitch => settings.social_twitch_handle.as_str(),
            telemetry::SocialFollowerPlatform::Kick => settings.social_kick_handle.as_str(),
            telemetry::SocialFollowerPlatform::Instagram => {
                settings.social_instagram_handle.as_str()
            }
            telemetry::SocialFollowerPlatform::X => settings.social_x_handle.as_str(),
            telemetry::SocialFollowerPlatform::YouTube => settings.youtube_channel_id.as_str(),
        };
        let handle = telemetry::format_social_handle(raw_handle);
        let configured = telemetry::social_is_configured(platform.widget_id(), raw_handle);
        let snap = self
            .social
            .lock()
            .ok()
            .map(|g| match platform {
                telemetry::SocialFollowerPlatform::Twitch => g.twitch.clone(),
                telemetry::SocialFollowerPlatform::Kick => g.kick.clone(),
                telemetry::SocialFollowerPlatform::Instagram => g.instagram.clone(),
                telemetry::SocialFollowerPlatform::X => g.x.clone(),
                telemetry::SocialFollowerPlatform::YouTube => {
                    telemetry::SocialWidgetSnapshot::default()
                }
            })
            .unwrap_or_default();
        let lang = loc::language();
        let mut blocks = Vec::new();
        if let Some(stats) = snap.data {
            let primary_compact =
                telemetry::format_social_compact_count_for_locale(stats.followers, lang);
            let primary_full = telemetry::format_grouped_count_for_locale(stats.followers, lang);
            blocks.push(FlyoutBlock::Hero {
                value: primary_compact,
                caption: Some(loc::t(platform.primary_label_key())),
                right_meta: Some(loc::t(platform.title_key())),
                centered: false,
                large: true,
            });
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t(platform.primary_label_key()),
                value: primary_full,
            });
            if platform.has_following() {
                let following_text = stats.following.map_or_else(
                    || "—".to_owned(),
                    |c| telemetry::format_grouped_count_for_locale(c, lang),
                );
                blocks.push(FlyoutBlock::StatRow {
                    label: loc::t("SocialFollowingShort"),
                    value: following_text,
                });
            }
        } else {
            let status_key = if !configured {
                if handle.is_empty() {
                    "SocialSetupHint"
                } else {
                    "SocialStatusApiKeyRequired"
                }
            } else if snap.loading {
                "AiUsageStatusLoading"
            } else {
                snap.error.map_or(
                    "SocialStatusUnavailable",
                    telemetry::SocialError::status_key,
                )
            };
            blocks.push(FlyoutBlock::Note(loc::t(status_key)));
        }
        let buttons = if configured {
            vec![
                opentaskbar_ui::flyout::FlyoutButton::new(1, loc::t("AiUsageRefresh"), true),
                opentaskbar_ui::flyout::FlyoutButton::new(2, loc::t("Settings"), false),
            ]
        } else {
            vec![opentaskbar_ui::flyout::FlyoutButton::new(
                2,
                loc::t("Settings"),
                true,
            )]
        };
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(buttons));
        FlyoutSpec {
            atmosphere: None,
            title: platform.platform_name().to_owned(),
            subtitle: configured.then_some(handle),
            width_dips: 312.0,
            blocks,
        }
    }

    /// Builds the Twitch flyout alongside the exact snapshot of clickable channel logins
    /// (live rows followed by offline rows) mapped to unified action row IDs `100..`,
    /// avoiding TOCTOU mismatches if a poll completes while the flyout is open.
    pub fn twitch_flyout_with_logins(&self, settings: &DockSettings) -> (FlyoutSpec, Vec<String>) {
        let channels = twitch_channels(settings);
        let cache = self
            .twitch
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let live_count = cache.live_count();
        let live_color = (0xf4u8, 0x3f, 0x5e);
        let to_row = |channel: &telemetry::TwitchChannelStatus| StreamFlyoutChannel {
            login: channel.login.clone(),
            display_name: channel.display_name.clone(),
            category: channel.game_name.clone(),
            followers: channel.followers,
            title: channel.title.clone(),
            viewers: channel.viewers,
            is_live: channel.is_live,
        };
        let primary = twitch_single_channel(&channels, &cache).map(&to_row);
        stream_flyout_with_logins(
            cache.channels.is_empty(),
            cache.error,
            cache.live_channels().map(&to_row).collect(),
            cache.offline_channels().map(to_row).collect(),
            primary,
            live_count,
            "WidgetTwitch",
            "TwitchLiveNow",
            "TwitchAllOffline",
            "TwitchOfflineSection",
            live_color,
            live_color,
            (0x8b, 0x8b, 0x93),
            telemetry::format_twitch_count,
            format_twitch_followers,
        )
    }

    /// Builds the Kick flyout alongside the exact snapshot of channel slugs mapped to
    /// action row IDs `100..` (both live and offline rows), avoiding TOCTOU mismatches if
    /// a background refresh completes while the flyout is open.
    pub fn kick_flyout_with_logins(
        &self,
        settings: &DockSettings,
        is_dark: bool,
    ) -> (FlyoutSpec, Vec<String>) {
        let channels = kick_channels(settings);
        let cache = self
            .kick
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let live_count = cache.live_count();
        let live_color = if is_dark {
            (0x53u8, 0xfc, 0x18)
        } else {
            (0x15u8, 0x80, 0x3d)
        };
        let offline_color = (0x8bu8, 0x8b, 0x93);
        let to_row = |channel: &telemetry::KickChannelStatus| StreamFlyoutChannel {
            login: channel.slug.clone(),
            display_name: channel.display_name.clone(),
            category: channel.category_name.clone(),
            followers: channel.followers,
            title: channel.title.clone(),
            viewers: channel.viewers,
            is_live: channel.is_live,
        };
        let primary = if channels.len() == 1 {
            cache.primary_channel().map(&to_row)
        } else {
            None
        };
        stream_flyout_with_logins(
            cache.channels.is_empty(),
            cache.error,
            cache.live_channels().map(&to_row).collect(),
            cache.offline_channels().map(to_row).collect(),
            primary,
            live_count,
            "WidgetKick",
            "KickLiveNow",
            "KickAllOffline",
            "KickOfflineSection",
            if live_count > 0 {
                live_color
            } else {
                offline_color
            },
            live_color,
            offline_color,
            telemetry::format_kick_count,
            |followers| loc::t_fmt("KickFollowers", &[&telemetry::format_kick_count(followers)]),
        )
    }

    /// Maps a clicked calendar grid cell (`day_id_base + cell`, `0..42`) to a date.
    /// The leading blanks come from the culture's first day of week, matching the
    /// flyout grid; a hard-coded Monday offset silently shifted every click in
    /// Sunday-first (en-US) and Saturday-first (Arabic) cultures.
    pub fn calendar_cell_date(
        year: i32,
        month: u32,
        cell: i32,
        first_day_of_week: u32,
    ) -> (i32, u32, u32) {
        telemetry::CalendarGridInfo::new(year, month, first_day_of_week)
            .cell_date(year, month, cell)
            .0
    }

    pub fn friendly_app_session_name(app_name: &str) -> String {
        let trimmed = app_name.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("SystemSounds")
            || trimmed.eq_ignore_ascii_case("System Sounds")
        {
            loc::t("SystemSounds")
        } else {
            trimmed.to_owned()
        }
    }

    /// The clock flyout with the reminder panel of the selected day.
    pub fn calendar_spec(
        &mut self,
        shown: (i32, u32),
        selected: Option<(i32, u32, u32)>,
        view: flyout::CalendarView,
        panel: &mut reminders::ReminderPanel,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let book = self.reminders.book();
        let panel_blocks = (view == flyout::CalendarView::Days)
            .then(|| selected.map(|day| panel.blocks(day, book, settings, is_dark)))
            .flatten();
        Self::build_calendar_spec(
            shown.0,
            shown.1,
            selected,
            view,
            book,
            panel_blocks,
            settings,
        )
    }

    /// Per-app volume rows (mute ids `100 + 2i`, slider ids `101 + 2i`), shared by the
    /// Sound widget flyout and the Quick Settings volume picker.
    /// At most `limit` rows; the rest is a "+N" note.
    pub(crate) fn app_mixer_blocks_limited(limit: usize) -> Vec<FlyoutBlock> {
        // Per-app rows are deduplicated in `diagnostics` and rendered as compact cards with real
        // process icons under a single section header.
        let mut blocks = Vec::new();
        let sessions = media_ext::list_app_sessions();
        if !sessions.is_empty() {
            blocks.push(FlyoutBlock::Separator);
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("AudioApps"),
                value: String::new(),
            });
            for (index, session) in sessions.iter().take(limit).enumerate() {
                let icon = session
                    .exe_path
                    .as_deref()
                    .and_then(crate::runtime::process_flyout_icon);
                blocks.push(FlyoutBlock::AudioSliderSection {
                    label: String::new(),
                    device_name: Self::friendly_app_session_name(&session.app_name),
                    value_text: if session.muted {
                        loc::t("AudioMuted")
                    } else {
                        format_percent(session.volume)
                    },
                    ratio: session.volume as f32 / 100.0,
                    muted: session.muted,
                    mute_id: 100 + index as u32 * 2,
                    slider_id: 101 + index as u32 * 2,
                    icon,
                    compact: true,
                });
            }
            if sessions.len() > limit {
                blocks.push(FlyoutBlock::Note(format!("+{}", sessions.len() - limit)));
            }
        }
        blocks
    }

    pub fn build_calendar_spec(
        shown_y: i32,
        shown_m: u32,
        selected: Option<(i32, u32, u32)>,
        view: flyout::CalendarView,
        book: &reminders::ReminderBook,
        panel: Option<Vec<FlyoutBlock>>,
        settings: &DockSettings,
    ) -> FlyoutSpec {
        let info = telemetry::local_clock_info();
        Self::build_calendar_spec_with_now(
            shown_y,
            shown_m,
            selected,
            view,
            book,
            panel,
            settings,
            (info.year, info.month, info.day),
            info.hour,
            info.minute,
            info.time_hm,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_calendar_spec_with_now(
        shown_y: i32,
        shown_m: u32,
        selected: Option<(i32, u32, u32)>,
        view: flyout::CalendarView,
        book: &reminders::ReminderBook,
        panel: Option<Vec<FlyoutBlock>>,
        settings: &DockSettings,
        today: (i32, u32, u32),
        hour: u32,
        minute: u32,
        time_hm: String,
    ) -> FlyoutSpec {
        let first_day = telemetry::first_day_of_week();
        let ics_cells = 0;
        let (marked_cells, note_cells) = (0..42).fold((0u64, 0u64), |(rem, note), cell| {
            let date = Self::calendar_cell_date(shown_y, shown_m, cell, first_day);
            let next_rem = if book.has_reminder_on(date) {
                rem | (1 << cell)
            } else {
                rem
            };
            let next_note = if book.has_note_on(date) {
                note | (1 << cell)
            } else {
                note
            };
            (next_rem, next_note)
        });
        let wd_name = telemetry::weekday_name(telemetry::weekday_of(today.0, today.1, today.2));
        let date_text = format!(
            "{} {wd_name}",
            telemetry::format_month_day(loc::language(), today.1, today.2, false)
        );
        let mut blocks = vec![FlyoutBlock::ClockHero {
            time_text: time_hm,
            date_text,
            today_id: 6,
            today_label: loc::t("Today"),
        }];
        // A kandil night gets its own band under the time.
        let kandil = if settings.clock_religious_days {
            crate::active_kandil()
        } else {
            None
        };
        if let Some(kind) = kandil {
            blocks.push(FlyoutBlock::HighlightRow {
                glyph: KANDIL_GLYPH,
                color: KANDIL_GOLD,
                label: kind.localized(),
                value: loc::t("PrayerKandilGreeting"),
                image: None,
            });
        }
        // A national or world day gets the same kind of band.
        if let Some(day) = crate::civic_days::active_civic_day(
            settings.clock_national_days,
            settings.clock_world_days,
        ) {
            blocks.push(FlyoutBlock::HighlightRow {
                glyph: day.glyph(),
                color: day.color(),
                label: day.localized(),
                value: day.greeting(),
                image: None,
            });
        }
        blocks.push(FlyoutBlock::CalendarGrid {
            year: shown_y,
            month: shown_m,
            today,
            selected,
            view,
            prev_year_id: 1,
            prev_month_id: 2,
            title_id: 3,
            next_month_id: 4,
            next_year_id: 5,
            day_id_base: 100,
            marked_cells,
            note_cells,
            ics_cells,
        });
        if let Some(panel) = panel {
            blocks.push(FlyoutBlock::Separator);
            blocks.extend(panel);
        }
        FlyoutSpec {
            atmosphere: Some(if kandil.is_some() {
                SurfaceAtmosphere::SpecialDay(opentaskbar_ui::atmosphere::SpecialDayMotif::Kandil)
            } else {
                SurfaceAtmosphere::Clock(SkyTime::from_minutes(hour * 60 + minute))
            }),
            title: String::new(),
            subtitle: None,
            width_dips: 360.0,
            blocks,
        }
    }

    pub fn build_audio_mixer_spec(&self, is_dark: bool) -> FlyoutSpec {
        self.build_audio_mixer_spec_with_picker(is_dark, None)
    }

    pub fn build_audio_mixer_spec_with_picker(
        &self,
        is_dark: bool,
        picker: Option<bool>,
    ) -> FlyoutSpec {
        let tones = gallery_tones(is_dark);
        let (out_vol, out_muted) = get_audio_state();
        let out_name =
            telemetry::default_audio_device_name(false).unwrap_or_else(|| loc::t("Speakers"));
        let mic = telemetry::get_mic_state();
        let (in_vol, in_muted) = mic.unwrap_or((0, true));
        let in_name =
            telemetry::default_audio_device_name(true).unwrap_or_else(|| loc::t("NoMicDevice"));

        let mut blocks = vec![
            FlyoutBlock::PanelHeader {
                glyph: 0xE767,
                glyph_color: tones.blue,
                title: loc::t("AudioMixerTitle"),
                subtitle: None,
                action_id: None,
                action_glyph: None,
                action_active: false,
            },
            FlyoutBlock::AudioSliderSection {
                label: loc::t("AudioOutput"),
                device_name: out_name.clone(),
                value_text: if out_muted {
                    loc::t("AudioMuted")
                } else {
                    format_percent(out_vol)
                },
                ratio: out_vol as f32 / 100.0,
                muted: out_muted,
                mute_id: 1,
                slider_id: 2,
                icon: None,
                compact: false,
            },
        ];
        if picker == Some(false) {
            let devices = audio_output_devices();
            blocks.extend(devices.iter().take(100).enumerate().map(|(i, (_, name))| {
                FlyoutBlock::BadgeRow {
                    id: 200 + i as u32,
                    code: "\u{E7F5}".to_owned(),
                    title: name.clone(),
                    active: name.eq_ignore_ascii_case(&out_name),
                }
            }));
        }
        blocks.push(FlyoutBlock::AudioSliderSection {
            label: loc::t("AudioInput"),
            device_name: in_name.clone(),
            value_text: if mic.is_none() {
                "—".to_owned()
            } else if in_muted {
                loc::t("AudioMuted")
            } else {
                format_percent(in_vol)
            },
            ratio: if mic.is_some() {
                in_vol as f32 / 100.0
            } else {
                0.0
            },
            muted: in_muted || mic.is_none(),
            mute_id: 3,
            slider_id: 4,
            icon: None,
            compact: false,
        });
        if picker == Some(true) {
            let devices = audio_input_devices();
            blocks.extend(devices.iter().take(100).enumerate().map(|(i, (_, name))| {
                FlyoutBlock::BadgeRow {
                    id: 300 + i as u32,
                    code: "\u{E720}".to_owned(),
                    title: name.clone(),
                    active: name.eq_ignore_ascii_case(&in_name),
                }
            }));
        }
        // Per-app rows are deduplicated in `diagnostics` and rendered as compact single-line
        // mixer rows with real process icons under the Applications heading.
        let sessions = media_ext::list_app_sessions();
        if !sessions.is_empty() {
            blocks.push(FlyoutBlock::Separator);
            blocks.push(FlyoutBlock::Spacer(6.0));
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("AudioApps"),
                value: String::new(),
            });
            blocks.push(FlyoutBlock::Spacer(14.0));
            for (index, session) in sessions.iter().take(6).enumerate() {
                let icon = session.exe_path.as_deref().and_then(|exe| {
                    opentaskbar_platform::icon_cache::cached_process_icon(exe).map(|raw| {
                        opentaskbar_ui::flyout::FlyoutIcon {
                            width: raw.width,
                            height: raw.height,
                            bgra: raw.pixels.to_vec(),
                        }
                    })
                });
                blocks.push(FlyoutBlock::AudioSliderSection {
                    label: String::new(),
                    device_name: Self::friendly_app_session_name(&session.app_name),
                    value_text: if session.muted {
                        loc::t("AudioMuted")
                    } else {
                        format_percent(session.volume)
                    },
                    ratio: session.volume as f32 / 100.0,
                    muted: session.muted,
                    mute_id: 100 + index as u32 * 2,
                    slider_id: 101 + index as u32 * 2,
                    icon,
                    compact: true,
                });
            }
            if sessions.len() > 6 {
                blocks.push(FlyoutBlock::Note(format!("+{}", sessions.len() - 6)));
            }
        }
        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 380.0,
            blocks,
        }
    }

    pub fn build_stopwatch_spec(&self, is_dark: bool) -> FlyoutSpec {
        let elapsed_total_cs =
            self.stopwatch_secs.saturating_mul(100) + u64::from(self.stopwatch_cs);
        let has_elapsed = elapsed_total_cs > 0;
        let blue = gallery_tones(is_dark).blue;
        let decimal = locale_decimal_sep();
        let whole = format_mm_secs(self.stopwatch_secs);
        let fraction = format!("{decimal}{:02}", self.stopwatch_cs);
        let toggle_label = if self.stopwatch_running {
            loc::t("TimedWidgetPause")
        } else if has_elapsed {
            loc::t("TimedWidgetResume")
        } else {
            loc::t("TimedWidgetStart")
        };

        let mut blocks = vec![
            FlyoutBlock::HeaderBar {
                glyph: 0xE916,
                glyph_color: blue,
                title: loc::t("WidgetStopwatch"),
                right_text: None,
                right_text_color: None,
                action_id: None,
                action_glyph: None,
            },
            FlyoutBlock::StopwatchHero {
                whole,
                fraction,
                elapsed_cs: elapsed_total_cs,
                accent: blue,
            },
            FlyoutBlock::ButtonBar(vec![
                FlyoutButton::new(1, toggle_label, true).with_accent(blue),
                FlyoutButton::new(3, loc::t("StopwatchLap"), false)
                    .with_disabled(!self.stopwatch_running),
                FlyoutButton::new(2, loc::t("Reset"), false)
                    .with_disabled(!self.stopwatch_running && !has_elapsed),
            ]),
        ];

        if !self.stopwatch_laps.is_empty() {
            let mut prev_total_cs = 0u64;
            let mut split_cs: Vec<(u64, u64)> = Vec::with_capacity(self.stopwatch_laps.len());
            for &(lap_s, lap_cs) in &self.stopwatch_laps {
                let total_cs = lap_s.saturating_mul(100) + u64::from(lap_cs);
                let delta = total_cs.saturating_sub(prev_total_cs);
                prev_total_cs = total_cs;
                split_cs.push((delta, total_cs));
            }
            let fmt_cs = |cs: u64| format!("{}{decimal}{:02}", format_mm_secs(cs / 100), cs % 100);
            let best_idx = if split_cs.len() > 1 {
                split_cs
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, (delta, _))| *delta)
                    .map(|(i, _)| i)
            } else {
                None
            };
            let rows: Vec<(String, String, String, bool)> = split_cs
                .iter()
                .enumerate()
                .rev()
                .map(|(i, &(delta, total))| {
                    (
                        (i + 1).to_string(),
                        fmt_cs(delta),
                        fmt_cs(total),
                        best_idx == Some(i),
                    )
                })
                .collect();
            let summary = best_idx.map(|winner| {
                let best_delta = split_cs[winner].0;
                let last_total = split_cs.last().map_or(0, |&(_, t)| t);
                let avg_cs = (last_total + (split_cs.len() as u64 / 2)) / split_cs.len() as u64;
                loc::t_fmt(
                    "StopwatchLapSummary",
                    &[
                        &(winner + 1).to_string(),
                        &fmt_cs(best_delta),
                        &fmt_cs(avg_cs),
                    ],
                )
            });
            blocks.push(FlyoutBlock::LapTable {
                headers: [
                    loc::t("StopwatchLap"),
                    loc::t("StopwatchLapTime"),
                    loc::t("StopwatchTotalTime"),
                ],
                rows,
                summary,
            });
        }

        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 360.0,
            blocks,
        }
    }

    pub fn build_countdown_spec(&self, is_dark: bool) -> FlyoutSpec {
        let ratio = if self.countdown_total_secs > 0 {
            (self.countdown_remaining_secs as f32 / self.countdown_total_secs as f32)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let blue = gallery_tones(is_dark).blue;
        let mins = (self.countdown_total_secs / 60).max(1);
        let finished = self.countdown_remaining_secs == 0 && !self.countdown_running;
        let paused = !self.countdown_running
            && self.countdown_remaining_secs > 0
            && self.countdown_remaining_secs < self.countdown_total_secs;
        let start_label = if self.countdown_running {
            loc::t("TimedWidgetPause")
        } else if paused {
            loc::t("TimedWidgetResume")
        } else {
            loc::t("TimedWidgetStart")
        };
        let status = if self.countdown_duration_invalid {
            Some(loc::t("TimerDurationInvalid"))
        } else if finished {
            Some(loc::t("CountdownFinished"))
        } else {
            None
        };
        let input_val = self
            .countdown_duration_draft
            .clone()
            .unwrap_or_else(|| mins.to_string());

        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 360.0,
            blocks: vec![
                FlyoutBlock::HeaderBar {
                    glyph: 0xE823,
                    glyph_color: blue,
                    title: loc::t("WidgetCountdown"),
                    right_text: None,
                    right_text_color: None,
                    action_id: None,
                    action_glyph: None,
                },
                FlyoutBlock::RadialCountdown {
                    ratio,
                    time_text: format_mm_secs(self.countdown_remaining_secs),
                    status,
                    accent: blue,
                },
                FlyoutBlock::InlineNumberInput {
                    id: 50,
                    label: loc::t("TimerDurationMinutes"),
                    value: input_val,
                    min: 1.0,
                    max: 1440.0,
                    disabled: self.countdown_running,
                },
                FlyoutBlock::ButtonBar(vec![
                    FlyoutButton::new(1, start_label, true)
                        .with_accent(blue)
                        .with_disabled(finished || self.countdown_duration_invalid),
                    FlyoutButton::new(2, loc::t("Reset"), false),
                ]),
            ],
        }
    }

    /// Unified `SystemStatsWidget` flyout: localized metrics, hysteresis-gated GPU meters,
    /// `Chart`/`Sparkline` series and cached top processes (sampled off the UI thread).
    pub(crate) fn build_stats_spec(&self, settings: &DockSettings, is_dark: bool) -> FlyoutSpec {
        let pal = opentaskbar_design::palette(is_dark);
        let (cpu_model, gpu_model) = self
            .system_info
            .lock()
            .ok()
            .and_then(|guard| {
                guard.as_ref().map(|info| {
                    (
                        (!info.cpu.is_empty()).then(|| info.cpu.clone()),
                        info.gpus.first().map(|gpu| gpu.name.clone()),
                    )
                })
            })
            .unwrap_or((None, None));
        let (_, used_gib, total_gib) = telemetry::sample_ram_info();
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as u64)
            .unwrap_or(1);
        let cores_label = loc::t_fmt("StatsLogicalCores", &[&cores.to_string()]);
        let cpu_col = threshold_color(&pal, self.cpu_pct, pal.widget_blue);
        let ram_col = threshold_color(&pal, self.ram_pct, pal.widget_accent);
        let gpu_col = threshold_color(&pal, self.gpu_pct, pal.success);
        let temp_unit = weather_unit(settings);
        let gpu_visible = gpu_metrics_visible(self.gpu_samples, self.gpu_misses);

        let mut cpu_history = self.stats.cpu_history.as_vec();
        if cpu_history.is_empty() {
            cpu_history = vec![self.cpu_pct as f32 / 100.0; 2];
        }
        let mut ram_history = self.stats.ram_history.as_vec();
        if ram_history.is_empty() {
            ram_history = vec![self.ram_pct as f32 / 100.0; 2];
        }
        let gpu_history = if gpu_visible {
            let history = self.stats.gpu_history.as_vec();
            if history.is_empty() {
                vec![self.gpu_pct as f32 / 100.0; 45]
            } else {
                history
            }
        } else {
            Vec::new()
        };
        let gpu_temp_badge = self
            .gpu_temp_c
            .map(|temp| telemetry::format_temperature(f64::from(temp), temp_unit));
        let uptime_meta = if gpu_visible && !self.gpu_engine_name.is_empty() {
            format!("{cores_label} · {}", self.gpu_engine_name)
        } else {
            cores_label.clone()
        };

        let selected = self.stats_list.siblings();
        let mut blocks = vec![FlyoutBlock::SparkCardGrid(vec![
            flyout::SparkCard {
                title: loc::t("StatsCpuShort"),
                value: format_percent(self.cpu_pct),
                subtitle: Some(cpu_model.unwrap_or(cores_label)),
                badge: None,
                series: cpu_history,
                accent: cpu_col,
                id: Some(StatsList::CPU[0].card_id()),
                selected: selected == StatsList::CPU,
            },
            flyout::SparkCard {
                title: loc::t("StatsGpuShort"),
                value: if gpu_visible {
                    format_percent(self.gpu_pct)
                } else {
                    "--".to_owned()
                },
                subtitle: gpu_model.or_else(|| {
                    (gpu_visible && !self.gpu_engine_name.is_empty())
                        .then(|| self.gpu_engine_name.clone())
                }),
                badge: gpu_temp_badge,
                series: gpu_history,
                accent: gpu_col,
                id: Some(StatsList::GPU[0].card_id()),
                selected: selected == StatsList::GPU,
            },
            flyout::SparkCard {
                title: loc::t("StatsRamShort"),
                value: format_percent(self.ram_pct),
                subtitle: Some(format!("{used_gib:.1} / {total_gib:.1} GB")),
                badge: None,
                series: ram_history,
                accent: ram_col,
                id: Some(StatsList::RAM[0].card_id()),
                selected: selected == StatsList::RAM,
            },
            flyout::SparkCard {
                title: loc::t("StatsUptime"),
                value: self.stats_uptime.clone(),
                subtitle: Some(uptime_meta),
                badge: None,
                series: Vec::new(),
                accent: pal.accent,
                id: None,
                selected: false,
            },
        ])];
        blocks.push(FlyoutBlock::Separator);
        blocks.append(&mut self.stats_list_blocks(f64::from(total_gib), &pal));
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            // The window refreshes itself while open, so no Refresh button.
            FlyoutButton::new(1, loc::t("TaskManager"), false).with_glyph(0xE9D9),
            FlyoutButton::new(2, loc::t("ResourceMonitor"), false).with_glyph(0xE9D2),
        ]));
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("WidgetSystemStats"),
            subtitle: None,
            width_dips: 420.0,
            blocks,
        }
    }

    /// Heading with the unit tabs, then the selected process list.
    fn stats_list_blocks(&self, total_gib: f64, pal: &design::Palette) -> Vec<FlyoutBlock> {
        let list = self.stats_list;
        let lists = self
            .stats_lists
            .lock()
            .map(|lists| lists.clone())
            .unwrap_or_default();
        let hardware = loc::t(match list {
            StatsList::CpuPercent | StatsList::CpuWatts => "StatsCpuShort",
            StatsList::GpuPercent | StatsList::GpuMemory | StatsList::GpuWatts => "StatsGpuShort",
            StatsList::RamBytes | StatsList::RamPercent => "StatsRamShort",
        });
        // Power needs a hardware meter; without one there is nothing to switch to.
        let offered = |tab: StatsList| {
            tab == list
                || !matches!(tab, StatsList::CpuWatts | StatsList::GpuWatts)
                || lists.contains_key(&tab)
        };
        let tabs = list
            .siblings()
            .iter()
            .filter(|tab| offered(**tab))
            .map(|tab| {
                let unit = match tab {
                    StatsList::CpuPercent | StatsList::GpuPercent | StatsList::RamPercent => "%",
                    StatsList::CpuWatts | StatsList::GpuWatts => "W",
                    StatsList::GpuMemory => "VRAM",
                    StatsList::RamBytes => "GB",
                };
                (tab.tab_id(), unit.to_owned(), *tab == list)
            })
            .collect();
        let mut blocks = vec![FlyoutBlock::HeadingTabs {
            label: format!("{} ({hardware})", loc::t("StatsTopProcesses")),
            tabs,
        }];
        // The memory share is the same ranking in another unit.
        let source = match list {
            StatsList::RamPercent => StatsList::RamBytes,
            other => other,
        };
        let rows = lists.get(&source);
        if rows.is_none_or(Vec::is_empty) {
            // Wait for the background sampler; never do disk/process I/O on the UI thread.
            let sampling = rows.is_none()
                && (self.stats_top_in_flight.load(Ordering::Relaxed)
                    || self
                        .last_stats_top
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(10)));
            blocks.push(FlyoutBlock::Note(loc::t(if sampling {
                "StatsSamplingProcesses"
            } else {
                "StatsTopProcessesEmpty"
            })));
        }
        for (name, icon, value) in rows.into_iter().flatten() {
            blocks.push(FlyoutBlock::GlyphStatRow {
                glyph: 0xECAA,
                glyph_color: pal.accent,
                icon: icon.clone(),
                label: name.clone(),
                detail: None,
                value: match list {
                    StatsList::RamBytes | StatsList::GpuMemory => {
                        telemetry::format_bytes(*value as u64)
                    }
                    StatsList::CpuPercent | StatsList::GpuPercent => usage_percent(*value),
                    StatsList::RamPercent => {
                        usage_percent(value / (total_gib * 1_073_741_824.0).max(1.0) * 100.0)
                    }
                    // Split from a hardware total, so marked as an estimate.
                    StatsList::CpuWatts | StatsList::GpuWatts => format!("~{value:.1} W"),
                },
            });
        }
        blocks
    }

    /// Period progress flyout for `dayprogress`, `weekprogress`, `monthprogress`,
    /// or `yearprogress`, matching the four distinct designs in the gallery.
    pub fn build_period_progress_spec(canonical_id: &str, is_dark: bool) -> FlyoutSpec {
        let info = telemetry::local_clock_info();
        Self::build_period_progress_spec_at(
            canonical_id,
            info.year,
            info.month,
            info.day,
            info.hour,
            info.minute,
            is_dark,
        )
    }

    /// Deterministic builder for period progress flyouts at a given local date/time.
    pub fn build_period_progress_spec_at(
        canonical_id: &str,
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        is_dark: bool,
    ) -> FlyoutSpec {
        let lang = loc::language();
        let tones = gallery_tones(is_dark);
        let elapsed_mins = hour * 60 + minute;
        let day_ratio = (elapsed_mins as f32 / 1440.0).clamp(0.0, 1.0);
        let fmt_days = |n: u32| loc::t_fmt("PeriodDaysValue", &[&n.to_string()]);
        let fmt_pct = |r: f32| format_percent((r.clamp(0.0, 1.0) * 100.0).floor() as u32);
        // Monday-based weekday index (0 = Mon .. 6 = Sun), matching the gallery HTML.
        let mon_idx = (telemetry::weekday_of(year, month, day) + 6) % 7;
        let monday_order: [u32; 7] = [1, 2, 3, 4, 5, 6, 0];
        let weekdays: Vec<String> = monday_order
            .iter()
            .map(|&dow| flyout::weekday_short_label(dow))
            .collect();

        match canonical_id {
            "weekprogress" => {
                let mint = tones.mint;
                let today_num =
                    opentaskbar_core::days_from_civil(year.into(), month.into(), day.into());
                let monday_num = today_num - i64::from(mon_idx);
                let days: Vec<(String, u32, f32, bool)> = (0..7u32)
                    .map(|i| {
                        let (_, _, d) = civil_from_days(monday_num + i64::from(i));
                        let fill = match i.cmp(&mon_idx) {
                            std::cmp::Ordering::Less => 1.0,
                            std::cmp::Ordering::Equal => day_ratio,
                            std::cmp::Ordering::Greater => 0.0,
                        };
                        (weekdays[i as usize].clone(), d, fill, i == mon_idx)
                    })
                    .collect();
                let (_, m0, d0) = civil_from_days(monday_num);
                let (_, m6, d6) = civil_from_days(monday_num + 6);
                let range_label = format_week_range(lang, m0, d0, m6, d6);
                let week_ratio = ((mon_idx as f32) + day_ratio) / 7.0;
                let remaining = 6 - mon_idx;
                FlyoutSpec {
                    atmosphere: Some(SurfaceAtmosphere::WeekProgress),
                    title: String::new(),
                    subtitle: None,
                    width_dips: 360.0,
                    blocks: vec![
                        FlyoutBlock::HeaderBar {
                            glyph: 0xE8C0,
                            glyph_color: mint,
                            title: loc::t("WidgetWeekProgress"),
                            right_text: None,
                            right_text_color: None,
                            action_id: None,
                            action_glyph: None,
                        },
                        FlyoutBlock::PeriodVisual(flyout::PeriodVisual::WeekBars {
                            range_label,
                            percent_text: fmt_pct(week_ratio),
                            days,
                            accent: mint,
                        }),
                        FlyoutBlock::PeriodFooter {
                            left_label: loc::t("PeriodDayOfWeek"),
                            left_value: format!("{} / 7", mon_idx + 1),
                            right_label: loc::t("PeriodAfterToday"),
                            right_value: fmt_days(remaining),
                        },
                    ],
                }
            }
            "monthprogress" => {
                let amber = tones.amber;
                let last = telemetry::days_in_month(year, month);
                let leading_blanks = ((telemetry::weekday_of(year, month, 1) + 6) % 7) as u8;
                let mut weekdays_left = 0u32;
                for n in (day + 1)..=last {
                    let wd = (telemetry::weekday_of(year, month, n) + 6) % 7;
                    if wd < 5 {
                        weekdays_left += 1;
                    }
                }
                let weekends_left = last.saturating_sub(day).saturating_sub(weekdays_left);
                let month_ratio =
                    ((day.saturating_sub(1) as f32) + day_ratio) / (last.max(1) as f32);
                FlyoutSpec {
                    atmosphere: Some(SurfaceAtmosphere::MonthProgress),
                    title: String::new(),
                    subtitle: None,
                    width_dips: 360.0,
                    blocks: vec![
                        FlyoutBlock::HeaderBar {
                            glyph: 0xE787,
                            glyph_color: amber,
                            title: loc::t("WidgetMonthProgress"),
                            right_text: None,
                            right_text_color: None,
                            action_id: None,
                            action_glyph: None,
                        },
                        FlyoutBlock::PeriodVisual(flyout::PeriodVisual::MonthGrid {
                            month_label: telemetry::format_month_year(lang, year, month),
                            percent_text: fmt_pct(month_ratio),
                            weekdays,
                            leading_blanks,
                            days_in_month: last as u8,
                            today_day: day as u8,
                            accent: amber,
                        }),
                        FlyoutBlock::PeriodFooter {
                            left_label: loc::t("PeriodWeekdaysLeft"),
                            left_value: fmt_days(weekdays_left),
                            right_label: loc::t("PeriodWeekendsLeft"),
                            right_value: fmt_days(weekends_left),
                        },
                    ],
                }
            }
            "yearprogress" => {
                let violet = tones.blue;
                let jan1 = opentaskbar_core::days_from_civil(year.into(), 1, 1);
                let next_jan1 = opentaskbar_core::days_from_civil((year + 1).into(), 1, 1);
                let today_num =
                    opentaskbar_core::days_from_civil(year.into(), month.into(), day.into());
                let total = (next_jan1 - jan1).max(365) as u16;
                let ordinal = ((today_num - jan1) + 1).clamp(1, i64::from(total)) as u16;
                let year_ratio =
                    ((f32::from(ordinal.saturating_sub(1))) + day_ratio) / f32::from(total);
                let remaining = u32::from(total.saturating_sub(ordinal));
                FlyoutSpec {
                    atmosphere: Some(SurfaceAtmosphere::YearProgress),
                    title: String::new(),
                    subtitle: None,
                    width_dips: 360.0,
                    blocks: vec![
                        FlyoutBlock::HeaderBar {
                            glyph: 0xE81C,
                            glyph_color: violet,
                            title: loc::t("WidgetYearProgress"),
                            right_text: None,
                            right_text_color: None,
                            action_id: None,
                            action_glyph: None,
                        },
                        FlyoutBlock::PeriodVisual(flyout::PeriodVisual::YearDots {
                            year_label: year.to_string(),
                            percent_text: fmt_pct(year_ratio),
                            day_of_year: ordinal,
                            days_in_year: total,
                            accent: violet,
                        }),
                        FlyoutBlock::PeriodFooter {
                            left_label: loc::t("PeriodDayOfYear"),
                            left_value: format!("{ordinal} / {total}"),
                            right_label: loc::t("PeriodAfterToday"),
                            right_value: fmt_days(remaining),
                        },
                    ],
                }
            }
            _ => {
                let amber = tones.amber;
                let is_night = !(6..20).contains(&hour);
                let rem_mins = 1440u32.saturating_sub(elapsed_mins);
                let fmt_hm = |m: u32| format_period_hm(lang, m / 60, m % 60);
                let wd_name = telemetry::weekday_name(telemetry::weekday_of(year, month, day));
                let date_label = loc::t_fmt(
                    "PeriodDateWithWeekday",
                    &[
                        &wd_name,
                        &telemetry::format_month_day(lang, month, day, false),
                    ],
                );
                let phase = if is_night {
                    DayArcPhase::Night
                } else {
                    DayArcPhase::from_hour(hour)
                };
                FlyoutSpec {
                    atmosphere: Some(SurfaceAtmosphere::DayProgress(phase)),
                    title: String::new(),
                    subtitle: None,
                    width_dips: 360.0,
                    blocks: vec![
                        FlyoutBlock::HeaderBar {
                            glyph: 0xE706,
                            glyph_color: amber,
                            title: loc::t("WidgetDayProgress"),
                            right_text: None,
                            right_text_color: None,
                            action_id: None,
                            action_glyph: None,
                        },
                        FlyoutBlock::PeriodVisual(flyout::PeriodVisual::DayArc {
                            date_label,
                            percent_text: fmt_pct(day_ratio),
                            ratio: day_ratio,
                            time_text: format!("{hour:02}:{minute:02}"),
                            is_night,
                        }),
                        FlyoutBlock::PeriodFooter {
                            left_label: loc::t("WidgetDetailElapsed"),
                            left_value: fmt_hm(elapsed_mins),
                            right_label: loc::t("WidgetDetailRemaining"),
                            right_value: fmt_hm(rem_mins),
                        },
                    ],
                }
            }
        }
    }

    /// Developer analytics detail flyout (Plausible, DataFast, Dub): period totals,
    /// % trend vs previous period, daily chart & breakdown, and live refresh/dashboard actions.
    pub fn build_analytics_spec(
        &self,
        id: &str,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        self.build_analytics_spec_for(id, settings, AnalyticsFlyoutView::default(), is_dark)
    }

    pub(crate) fn build_analytics_spec_for(
        &self,
        id: &str,
        settings: &DockSettings,
        view: AnalyticsFlyoutView,
        is_dark: bool,
    ) -> FlyoutSpec {
        let tones = gallery_tones(is_dark);
        let Some(meta) = telemetry::analytics_provider_meta(id) else {
            return Self::analytics_unavailable_spec(id);
        };
        let configured = telemetry::analytics_is_configured(meta.id, settings);
        let snap = self
            .analytics
            .lock()
            .ok()
            .map(|cache| {
                let base = cache.snapshot(meta.id);
                match cache.periods.get(&(meta.id, view.period)) {
                    Some(detail) if detail.primary_count.is_some() => detail.clone(),
                    Some(detail) if view.period != telemetry::AnalyticsPeriod::default() => {
                        detail.clone()
                    }
                    _ => base,
                }
            })
            .unwrap_or_default();
        let mut spec = gallery_spec(GallerySurface::Neutral, 360.0);
        let select = GallerySelect {
            id: ANALYTICS_SELECT_ID,
            value: loc::t(view.period.label_key()),
            width: 100.0,
            options: telemetry::AnalyticsPeriod::ALL
                .iter()
                .enumerate()
                .map(|(index, period)| {
                    (
                        ANALYTICS_OPTION_ID_BASE + index as u32,
                        loc::t(period.label_key()),
                        *period == view.period,
                    )
                })
                .collect(),
            open: view.menu_open,
        };
        spec.blocks.push(gallery(
            GalleryItem::Head {
                glyph: 0xe9d2,
                tone: tones.mint,
                title: loc::t(meta.primary_metric_key),
                right: None,
                select: Some(select),
            },
            16.0,
        ));
        if let Some(total) = snap.primary_count {
            let trend = snap.trend_pct.filter(|pct| pct.is_finite()).map(|pct| {
                let sign = if pct < 0.0 { "\u{2212}" } else { "+" };
                let number = crate::stock_market::format_number(pct.abs(), 1, false);
                let text = format!("{sign}{}", loc::t_fmt("Percent", &[&number]));
                GalleryText::new(text, 14.0, true, trend_ink(tones, true, pct >= 0.0))
            });
            let has_bars = !snap.daily.is_empty();
            let has_sources = !snap.sources.is_empty();
            let tail = if snap.error.is_some() { 16.0 } else { 0.0 };
            spec.blocks.push(gallery(
                GalleryItem::Spread {
                    left: GalleryText::new(
                        crate::stock_market::format_number(total as f64, 0, true),
                        35.0,
                        true,
                        GalleryInk::Text,
                    ),
                    right: trend,
                    height: 41.3,
                },
                if has_bars || has_sources { 16.0 } else { tail },
            ));
            if has_bars {
                let labels: Vec<String> = snap
                    .daily
                    .iter()
                    .map(|point| {
                        format!(
                            "{} · {}",
                            analytics_date_label(&point.date),
                            crate::stock_market::format_number(point.count as f64, 0, true)
                        )
                    })
                    .collect();
                let axis = (
                    snap.daily
                        .first()
                        .map(|p| analytics_date_label(&p.date))
                        .unwrap_or_default(),
                    snap.daily
                        .last()
                        .map(|p| analytics_date_label(&p.date))
                        .unwrap_or_default(),
                );
                spec.blocks.push(gallery(
                    GalleryItem::Bars {
                        values: snap.daily.iter().map(|p| p.count as f32).collect(),
                        labels,
                        axis,
                        id_base: ANALYTICS_BAR_ID_BASE,
                    },
                    if has_sources { 16.0 } else { tail },
                ));
            }
            if has_sources {
                let sum: u64 = snap.sources.iter().map(|(_, count)| *count).sum();
                let rows = snap
                    .sources
                    .iter()
                    .map(|(name, count)| {
                        let share = if sum > 0 {
                            *count as f32 / sum as f32
                        } else {
                            0.0
                        };
                        (
                            name.clone(),
                            loc::t_fmt("Percent", &[&format!("{:.0}", share * 100.0)]),
                            share,
                        )
                    })
                    .collect();
                spec.blocks.push(gallery(
                    GalleryItem::Shares {
                        title: loc::t("AnalyticsTrafficSources"),
                        rows,
                    },
                    tail,
                ));
            }
        }

        if !configured && snap.primary_count.is_none() {
            let msg = if !telemetry::analytics_has_api_key(meta.id) {
                loc::t("AnalyticsConfigureHint")
            } else {
                loc::t("AnalyticsSiteMissing")
            };
            spec.blocks.push(gallery(GalleryItem::Message(msg), 16.0));
            spec.blocks.push(gallery(
                GalleryItem::Button {
                    id: 3,
                    label: loc::t("Settings"),
                    pressed: false,
                },
                9.0,
            ));
            spec.blocks.push(gallery(
                GalleryItem::Button {
                    id: 2,
                    label: loc::t("AiUsageOpenDashboard"),
                    pressed: false,
                },
                0.0,
            ));
        } else if snap.loading && snap.primary_count.is_none() {
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind: flyout::FlyoutStateKind::Loading,
                title: loc::t("AiUsageStatusLoading"),
                detail: None,
                action_id: None,
                action_label: None,
            });
        } else if let Some(err) = snap.error {
            let kind = if snap.primary_count.is_some() {
                flyout::FlyoutStateKind::Stale
            } else {
                flyout::FlyoutStateKind::Error
            };
            spec.blocks.push(FlyoutBlock::StateBanner {
                kind,
                title: loc::t(err.status_key()),
                detail: None,
                action_id: Some(1),
                action_label: Some(loc::t("FlyoutRetry")),
            });
        }
        spec
    }

    /// Multi-monitor Brightness flyout (`320` DIP): a hero readout, one slider card per
    /// monitor and the link, refresh and display-settings tools below the list.
    ///
    /// `slots` binds slider `100 + n` to a monitor id for the whole session, so a rescan
    /// that reorders or drops displays can never retarget a drag in progress.
    pub fn build_brightness_spec(
        &self,
        settings: &DockSettings,
        is_dark: bool,
        slots: &mut Vec<String>,
    ) -> FlyoutSpec {
        let snap = self.brightness.snapshot();
        let supported_count = snap.monitors.iter().filter(|m| m.is_supported()).count();
        let mut blocks = vec![FlyoutBlock::HeroHeader {
            glyph: 0xE706,
            glyph_color: design::palette(is_dark).widget_accent,
            title: loc::t("WidgetBrightness"),
            subtitle: match snap.monitors.as_slice() {
                [] => None,
                [only] => Some(only.name.clone()),
                many => Some(loc::t_fmt(
                    "BrightnessDisplayCount",
                    &[&many.len().to_string()],
                )),
            },
            right_value: Some(
                Self::brightness_primary_percent(&snap)
                    .map_or_else(|| "—".to_owned(), |level| format_percent(u32::from(level))),
            ),
        }];

        if !snap.initialized && snap.loading {
            blocks.push(FlyoutBlock::Note(loc::t("BrightnessDetecting")));
        } else if snap.monitors.is_empty() {
            blocks.push(FlyoutBlock::Note(loc::t("BrightnessNoMonitors")));
        } else {
            let show_primary_badge = snap.monitors.len() > 1;
            for mon in &snap.monitors {
                let slot = slots.iter().position(|id| *id == mon.id).or_else(|| {
                    (slots.len() < BRIGHTNESS_SLIDERS.count()).then(|| {
                        slots.push(mon.id.clone());
                        slots.len() - 1
                    })
                });
                let Some(slot) = slot else { continue };
                let supported = mon.is_supported();
                blocks.push(FlyoutBlock::BrightnessSlider {
                    slider_id: BRIGHTNESS_SLIDERS.start() + slot as u32,
                    name: mon.name.clone(),
                    badge: (mon.is_primary && show_primary_badge)
                        .then(|| loc::t("BrightnessPrimaryBadge")),
                    value_text: if supported {
                        format_percent(u32::from(mon.level))
                    } else {
                        "—".to_owned()
                    },
                    ratio: if supported {
                        f32::from(mon.level) / 100.0
                    } else {
                        0.0
                    },
                    is_internal: mon.is_internal,
                    supported,
                    unavailable_hint: (!supported).then(|| loc::t("BrightnessDdcUnavailable")),
                });
            }
        }

        let mut tools = Vec::new();
        if supported_count >= 2 {
            tools.push(FlyoutButton::new(
                1,
                loc::t("BrightnessLinkAll"),
                settings.brightness_unison(),
            ));
        }
        tools.push(FlyoutButton::new(2, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C));
        blocks.push(FlyoutBlock::ButtonBar(tools));
        blocks.push(FlyoutBlock::ButtonBar(vec![FlyoutButton::new(
            3,
            loc::t("DisplayOpenSettings"),
            false,
        )]));

        FlyoutSpec {
            atmosphere: None,
            // The hero carries the title; a header strip would repeat it.
            title: String::new(),
            subtitle: None,
            width_dips: 320.0,
            blocks,
        }
    }

    /// Placeholder flyout for an analytics widget id that does not resolve to a provider.
    fn analytics_unavailable_spec(id: &str) -> FlyoutSpec {
        FlyoutSpec {
            atmosphere: None,
            title: widget_name(id),
            subtitle: None,
            width_dips: 312.0,
            blocks: vec![FlyoutBlock::Note(loc::t("AnalyticsStatusUnavailable"))],
        }
    }
    /// `open_widget_flyout`'s return value means "persist settings and reload
    /// them live". Only a real `LiveEvent::Click` / `TextCommit` that actually
    /// changed a setting may return `true`; opening a flyout on hover must never
    /// do so (on the dock UI thread that chain blocks the WH_MOUSE_LL hook owner).
    pub fn flyout_settings_changed(id: &str, live_change: bool) -> bool {
        live_change
            && matches!(
                id,
                "stockmarket" | "crypto" | "awake" | "clipboardhistory" | "brightness"
            )
    }
}

/// NetSpeed flyout click id of the per-application enable/update action.
pub const NET_APPS_ENABLE_ID: u32 = 22;
/// Applications listed in the NetSpeed flyout (top 5 by network usage). The
/// list always takes this many rows so the flyout keeps its height while apps
/// come and go every second.
const NET_APPS_LIMIT: usize = 5;

/// Percentage with one decimal, so light processes do not all read as zero.
fn usage_percent(value: f64) -> String {
    loc::t_fmt("OpacityPercent", &[&format!("{value:.1}")])
}

impl WidgetRuntime {
    /// Per-application section of the NetSpeed flyout (shown while its widget
    /// setting is on): the busiest apps while the network monitor runs,
    /// otherwise what it is doing or a way to retry the setup.
    pub fn net_apps_blocks(&self, is_dark: bool) -> Vec<FlyoutBlock> {
        let pal = opentaskbar_design::palette(is_dark);
        let monitor = &self.net_monitor;
        let status = monitor.status();
        let rows = monitor.rows(NET_APPS_LIMIT);
        let (status_label, status_color) = match status {
            NetMonitorStatus::Running => (
                loc::t_fmt("NetworkAppsActive", &[&rows.len().to_string()]),
                pal.success,
            ),
            NetMonitorStatus::Idle
            | NetMonitorStatus::Checking
            | NetMonitorStatus::Starting
            | NetMonitorStatus::Configuring(_) => {
                (loc::t("NetworkAppsStarting"), pal.text_secondary)
            }
            NetMonitorStatus::NotInstalled => (loc::t("WidgetDetailOff"), pal.text_secondary),
            NetMonitorStatus::NeedsUpdate => (loc::t("NetworkAppsNeedsUpdate"), pal.warning),
            NetMonitorStatus::Failed => (loc::t("NetworkAppsFailed"), pal.danger),
        };
        let mut blocks = vec![FlyoutBlock::StatusHeader {
            title: loc::t("NetworkAppsTitle"),
            status_label,
            status_color,
            action_id: None,
            action_label: None,
        }];
        match status {
            NetMonitorStatus::Running => {
                let blank_rows = NET_APPS_LIMIT.saturating_sub(rows.len().max(1));
                if rows.is_empty() {
                    blocks.push(FlyoutBlock::GlyphStatRow {
                        glyph: 0xE7FC,
                        glyph_color: pal.text_secondary,
                        icon: None,
                        label: loc::t("NetworkAppsIdleNow"),
                        detail: None,
                        value: String::new(),
                    });
                }
                for row in rows {
                    let received = telemetry::format_speed(row.received.round() as u64);
                    let sent = telemetry::format_speed(row.sent.round() as u64);
                    blocks.push(FlyoutBlock::GlyphStatRow {
                        glyph: 0xE7FC,
                        glyph_color: pal.accent,
                        icon: row.exe_path.as_deref().and_then(|exe| {
                            opentaskbar_platform::icon_cache::extract_process_icon_cached(exe).map(
                                |raw| opentaskbar_ui::flyout::FlyoutIcon {
                                    width: raw.width,
                                    height: raw.height,
                                    bgra: raw.pixels.to_vec(),
                                },
                            )
                        }),
                        label: row.name,
                        detail: None,
                        value: loc::t_fmt("NetworkAppTraffic", &[&received, &sent]),
                    });
                }
                if blank_rows > 0 {
                    blocks.push(FlyoutBlock::BlankRows(blank_rows));
                }
            }
            NetMonitorStatus::NotInstalled | NetMonitorStatus::Failed => {
                blocks.push(FlyoutBlock::GlyphActionRow {
                    id: NET_APPS_ENABLE_ID,
                    glyph: 0xE774,
                    glyph_color: pal.accent,
                    title: loc::t("NetworkAppsEnable"),
                    subtitle: Some(loc::t("NetworkAppsAdminOnce")),
                    badge: None,
                });
            }
            NetMonitorStatus::NeedsUpdate => {
                blocks.push(FlyoutBlock::GlyphActionRow {
                    id: NET_APPS_ENABLE_ID,
                    glyph: 0xE777,
                    glyph_color: pal.warning,
                    title: loc::t("NetworkAppsUpdate"),
                    subtitle: Some(loc::t("NetworkAppsAdminOnce")),
                    badge: None,
                });
            }
            _ => {}
        }
        blocks
    }

    /// Expanded fixed-drives flyout for the Storage widget (`DriveType.Fixed && IsReady`),
    /// matching the gallery drive capacity list and inline Disk Cleanup toggle.
    pub fn build_storage_spec(drives: &[telemetry::DriveSpace]) -> FlyoutSpec {
        build_storage_gallery_spec(&StorageFlyoutState::new(drives.to_vec()), true)
    }
}

fn parse_iso_month_day(iso: &str) -> Option<String> {
    let mut parts = iso.trim().split('-');
    let _year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(telemetry::format_month_day(
        loc::language(),
        month,
        day,
        false,
    ))
}

fn locale_decimal_sep() -> char {
    let lang = loc::language();
    let prefix = lang.split(['-', '_']).next().unwrap_or("");
    if matches!(
        prefix,
        "tr" | "de" | "es" | "fr" | "it" | "nl" | "pl" | "pt" | "ru" | "uk"
    ) {
        ','
    } else {
        '.'
    }
}

/// Howard Hinnant's inverse of `days_from_civil` (days since 1970-01-01 -> `(year, month, day)`).
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year as i32, m as u32, d as u32)
}

fn format_week_range(lang: &str, m0: u32, d0: u32, m6: u32, d6: u32) -> String {
    if m0 == m6 && lang.starts_with("tr") {
        let short_m: String = telemetry::month_name(m0).chars().take(3).collect();
        format!("{d0} – {d6} {short_m}")
    } else {
        let start = telemetry::format_month_day(lang, m0, d0, true);
        let end = telemetry::format_month_day(lang, m6, d6, true);
        format!("{start} – {end}")
    }
}

fn format_period_hm(lang: &str, hours: u32, mins: u32) -> String {
    if lang.starts_with("tr") {
        format!("{hours} sa {mins} dk")
    } else {
        loc::t_fmt(
            "StatsUptimeHoursFormat",
            &[&hours.to_string(), &format!("{mins:02}")],
        )
    }
}

/// Whether Refresh was pressed in the open Prayer flyout: only then does it say the
/// times were just updated, instead of on every opening during the cooldown.
pub(crate) static PRAYER_REFRESH_PRESSED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// The iftar / sahur countdown card of the Prayer flyout, or `None` when the cached
/// times do not reach the next imsak.
fn fasting_card(days: &[telemetry::PrayerDay], use_24_hour: bool) -> Option<FlyoutBlock> {
    use telemetry::FastPhase;
    let now = telemetry::now_unix_sec()?;
    let state = telemetry::fasting_state(days, now)?;
    let time = telemetry::format_prayer_time(state.target.0, state.target.1, use_24_hour);
    let left = |minutes: u32| {
        let (hours, minutes) = (minutes / 60, minutes % 60);
        if hours > 0 {
            loc::t_fmt(
                "PrayerRemainingHoursShort",
                &[&hours.to_string(), &minutes.to_string()],
            )
        } else {
            loc::t_fmt("PrayerRemainingMinutesShort", &[&minutes.to_string()])
        }
    };
    let (color, title, detail, value) = match state.phase {
        // Daytime: a warm card counting down to the evening meal.
        FastPhase::Fasting => (
            (0xfb, 0x9a, 0x3c),
            loc::t("PrayerUntilIftar"),
            time,
            left(state.remaining_min),
        ),
        FastPhase::Iftar => (
            KANDIL_GOLD,
            loc::t("PrayerIftarBlessed"),
            loc::t("PrayerIftarTimeIn"),
            time,
        ),
        // Night: a violet card counting down to the end of sahur.
        FastPhase::Night => (
            (0xa7, 0x8b, 0xfa),
            loc::t("PrayerUntilSahur"),
            time,
            left(state.remaining_min),
        ),
    };
    Some(FlyoutBlock::FastingCard {
        color,
        title,
        detail,
        value,
        progress: state.progress,
    })
}

/// Crescent glyph and gold tone of a kandil.
const KANDIL_GLYPH: u16 = 0xE708;
const KANDIL_GOLD: Rgb = (0xf6, 0xc8, 0x5f);

/// Glyph and tone of a religious day row: a gold crescent for the kandils, a green
/// star for bayrams and their eves, a calm blue calendar for the other days.
fn religious_day_style(kind: telemetry::ReligiousDayKind) -> (u16, Rgb) {
    use telemetry::ReligiousDayKind as K;
    if kind.is_kandil() {
        (KANDIL_GLYPH, KANDIL_GOLD)
    } else if matches!(
        kind,
        K::RamadanBayram(_) | K::SacrificeBayram(_) | K::RamadanEve | K::SacrificeEve
    ) {
        (0xE735, (0x34, 0xd3, 0x99))
    } else {
        (0xE787, (0x93, 0xc5, 0xfd))
    }
}

/// Flyout action ids of the YT Studio widget.
pub(crate) const YT_STUDIO_OPEN_ID: u32 = 3;
pub(crate) const YT_STUDIO_KICK_ID: u32 = 4;
/// Content type rows (`+ index`); a click expands one in place.
pub(crate) const YT_STUDIO_TYPE_ID: u32 = 10;
pub(crate) const YT_STUDIO_TYPE_END_ID: u32 = 20;
/// Page tabs shown when a Kick channel is set.
pub(crate) const YT_STUDIO_TAB_YOUTUBE_ID: u32 = 5;
pub(crate) const YT_STUDIO_TAB_KICK_ID: u32 = 6;
/// Kick broadcast rows (`+ index`) and their "Open on Kick" rows.
pub(crate) const YT_STUDIO_KICK_VOD_ID: u32 = 100;
pub(crate) const YT_STUDIO_KICK_VOD_OPEN_ID: u32 = 200;
/// Broadcasts the Kick page lists.
const YT_STUDIO_KICK_ROWS: usize = 6;
/// Kick green, for the Kick page's glyphs.
const KICK_GREEN: Rgb = (0x53, 0xFC, 0x18);
/// Page the flyout shows: `0` YouTube, `1` Kick. Kept between openings.
pub(crate) static YT_STUDIO_PAGE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Index of the expanded Kick broadcast row, `usize::MAX` when none is.
pub(crate) static YT_STUDIO_KICK_EXPANDED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(usize::MAX);
/// Index of the expanded content type row, `usize::MAX` when none is.
pub(crate) static YT_STUDIO_EXPANDED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(usize::MAX);

/// Compact count in the UI language (`2,3 Mn` in Turkish, `2.3M` in English).
fn yt_compact(n: u64) -> String {
    crate::yt_studio_compact(n)
}

/// Whole-unit amount in the UI language's style: `30.903₺` in Turkish (symbol last,
/// no cents), `30.903 €` in other comma-decimal languages, `$30,903` otherwise.
fn yt_currency_symbol(currency: &str) -> &'static str {
    match currency.trim().to_ascii_uppercase().as_str() {
        "EUR" => "€",
        "GBP" => "£",
        "JPY" | "CNY" => "¥",
        "TRY" => "₺",
        "INR" => "₹",
        "KRW" => "₩",
        "BRL" => "R$",
        _ => "$",
    }
}

fn yt_money(value: f64, currency: &str) -> String {
    let amount = yt_grouped(value.abs().round() as u64);
    let sign = if value < 0.0 { "-" } else { "" };
    let symbol = yt_currency_symbol(currency);
    let language = loc::language();
    if language.starts_with("tr") {
        format!("{sign}{amount}{symbol}")
    } else if yt_decimal_comma() && !language.starts_with("pt") {
        format!("{sign}{amount} {symbol}")
    } else {
        format!("{sign}{symbol}{amount}")
    }
}

/// Whether the UI language writes decimals with a comma (and groups thousands with a dot).
fn yt_decimal_comma() -> bool {
    loc::t("FinanceDecimal").contains(',')
}

/// Thousands-grouped count in the UI language: `120.835` in Turkish, `120,835` in English.
fn yt_grouped(n: u64) -> String {
    let grouped = telemetry::format_grouped_count(n);
    if yt_decimal_comma() {
        grouped.replace(',', ".")
    } else {
        grouped
    }
}

/// A 28-day summary row: the statistic's own glyph, green when it rose and red when
/// it fell against the previous 28 days, with the change as a small arrow and percent.
fn yt_trend_row(
    glyph: u16,
    label: String,
    value: String,
    current: f64,
    previous: Option<f64>,
) -> FlyoutBlock {
    let (color, detail) = yt_trend(current, previous);
    FlyoutBlock::GlyphStatRow {
        glyph,
        glyph_color: color,
        icon: None,
        label,
        detail,
        value,
    }
}

/// Colour and `▲ %12` / `▼ %5` text of a change against the previous window.
fn yt_trend(current: f64, previous: Option<f64>) -> (Rgb, Option<String>) {
    match previous {
        Some(prev) if prev > 0.0 => {
            let pct = ((current - prev) / prev * 100.0).round() as i64;
            let (arrow, color) = match pct.signum() {
                1 => ("▲", (0x22, 0xC5, 0x5E)),
                -1 => ("▼", (0xEF, 0x44, 0x44)),
                _ => ("", (0x9C, 0xA3, 0xAF)),
            };
            let percent = loc::t_fmt("Percent", &[&pct.unsigned_abs().to_string()]);
            (color, Some(format!("{arrow} {percent}").trim().to_owned()))
        }
        _ => ((0x9C, 0xA3, 0xAF), None),
    }
}

/// `m:ss` (or `h:mm:ss`) of a view duration.
fn yt_duration(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Glyph and name of a content type. "Shorts" is YouTube's product name in every language.
fn yt_type_label(kind: telemetry::YtStudioContentType) -> (u16, String) {
    use telemetry::YtStudioContentType as T;
    match kind {
        T::Video => (0xE714, loc::t("YtStudioTypeVideos")),
        T::Shorts => (0xE8EA, "Shorts".to_owned()),
        T::Live => (0xE93E, loc::t("YtStudioTypeLive")),
    }
}

/// Metrics of an expanded content type row.
fn push_yt_type_detail(
    blocks: &mut Vec<FlyoutBlock>,
    stats: &telemetry::YtStudioTypeStats,
    total: u64,
) {
    let share = if total == 0 {
        0
    } else {
        (stats.views as f64 * 100.0 / total as f64).round() as u64
    };
    let rows = [
        (0xE7B3, loc::t("YtStudioViews"), yt_grouped(stats.views)),
        (
            0xE9D2,
            loc::t("YtStudioViewShare"),
            loc::t_fmt("Percent", &[&share.to_string()]),
        ),
        (
            0xE916,
            loc::t("YtStudioWatchHours"),
            format!("{:.1}", stats.watch_minutes / 60.0),
        ),
        (
            0xE823,
            loc::t("YtStudioAvgView"),
            yt_duration(stats.avg_view_secs),
        ),
        (0xE8E1, loc::t("YtStudioLikes"), yt_grouped(stats.likes)),
        (0xE72D, loc::t("YtStudioShares"), yt_grouped(stats.shares)),
    ];
    for (glyph, label, value) in rows {
        blocks.push(FlyoutBlock::GlyphStatRow {
            glyph,
            glyph_color: (0xF0, 0x3E, 0x3E),
            icon: None,
            label,
            detail: None,
            value,
        });
    }
}

fn push_yt_studio(blocks: &mut Vec<FlyoutBlock>, data: &telemetry::YtStudioData) {
    // U+E001 marks a profile hero: the channel picture beside the channel name.
    blocks.push(FlyoutBlock::Hero {
        value: data.title.clone(),
        caption: None,
        right_meta: Some(format!(
            "\u{E001}youtube\u{1F}{}\u{1F}{}",
            yt_compact(data.subscribers),
            loc::t("YtStudioSubscribersUnit")
        )),
        centered: false,
        large: true,
    });
    let gained = data.current.as_ref().map_or_else(
        || "—".to_owned(),
        |s| {
            let sign = if s.subscribers_net >= 0 { "+" } else { "−" };
            format!("{sign}{}", yt_grouped(s.subscribers_net.unsigned_abs()))
        },
    );
    blocks.push(FlyoutBlock::MetricTiles(vec![
        (
            loc::t("SocialSubscribers"),
            yt_grouped(data.subscribers_exact.unwrap_or(data.subscribers)),
        ),
        (loc::t("YtStudioSubscribers28"), gained),
        (loc::t("SocialTotalViews"), yt_compact(data.total_views)),
        (loc::t("SocialVideos"), yt_grouped(data.videos)),
    ]));
    if let Some(now) = &data.current {
        let prev = data.previous.as_ref();
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::Note(loc::t("YtStudioSummary28")));
        blocks.push(yt_trend_row(
            0xE7B3,
            loc::t("YtStudioViews"),
            yt_compact(now.views),
            now.views as f64,
            prev.map(|p| p.views as f64),
        ));
        blocks.push(yt_trend_row(
            0xE916,
            loc::t("YtStudioWatchHours"),
            yt_compact(now.watch_hours.round() as u64),
            now.watch_hours,
            prev.map(|p| p.watch_hours),
        ));
        if let Some(revenue) = now.revenue {
            blocks.push(yt_trend_row(
                0xE8C7,
                loc::t("YtStudioRevenue"),
                yt_money(revenue, &data.currency),
                revenue,
                prev.and_then(|p| p.revenue),
            ));
        }
    }
    if !data.content_types.is_empty() {
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::Note(loc::t("YtStudioContentTypes")));
        let total: u64 = data.content_types.iter().map(|t| t.views).sum();
        let expanded = YT_STUDIO_EXPANDED.load(std::sync::atomic::Ordering::Relaxed);
        for (idx, stats) in data.content_types.iter().enumerate() {
            let (glyph, title) = yt_type_label(stats.kind);
            let (color, trend) =
                yt_trend(stats.views as f64, stats.previous_views.map(|v| v as f64));
            blocks.push(FlyoutBlock::GlyphActionRow {
                id: YT_STUDIO_TYPE_ID + idx as u32,
                glyph,
                glyph_color: if trend.is_some() {
                    color
                } else {
                    (0xF0, 0x3E, 0x3E)
                },
                title,
                subtitle: trend,
                badge: Some(yt_compact(stats.views)),
            });
            if expanded == idx {
                push_yt_type_detail(blocks, stats, total);
            }
        }
    }
}

/// `YYYY-MM-DD`-style local date (in the clock's format) and `HH:MM` of a UTC instant.
fn kick_local_date_time(unix: i64) -> String {
    let local = unix + i64::from(telemetry::local_utc_offset_minutes()) * 60;
    let (y, m, d) = opentaskbar_core::civil_from_days(local.div_euclid(86_400));
    let rem = local.rem_euclid(86_400);
    format!(
        "{} {:02}:{:02}",
        telemetry::format_date_parts(
            y as i32,
            m as u32,
            d as u32,
            opentaskbar_core::settings::ClockDateFormat::System,
        ),
        rem / 3600,
        rem / 60 % 60
    )
}

/// Broadcast totals over the last 28 days: `(count, hours, average viewers, recording views)`.
fn kick_window_totals(vods: &[telemetry::KickVod], now_unix: i64) -> (usize, f64, u64, u64) {
    let recent: Vec<&telemetry::KickVod> = vods
        .iter()
        .filter(|vod| now_unix - vod.started_unix <= 28 * 86_400)
        .collect();
    let count = recent.len();
    let hours = recent.iter().map(|v| v.duration_secs as f64).sum::<f64>() / 3600.0;
    let average = if count == 0 {
        0
    } else {
        recent.iter().map(|v| v.viewers).sum::<u64>() / count as u64
    };
    (count, hours, average, recent.iter().map(|v| v.views).sum())
}

/// The Kick page: profile hero, 28-day totals, the running broadcast and recent ones.
fn push_kick_page(blocks: &mut Vec<FlyoutBlock>, data: &telemetry::YtStudioData) {
    let Some(kick) = &data.kick else {
        return;
    };
    let profile = data.kick_profile.clone().unwrap_or_default();
    let now = telemetry::now_unix_sec().unwrap_or_default();
    let status = if kick.is_live {
        loc::t_fmt("YtStudioKickLive", &[&yt_compact(kick.viewers)])
    } else {
        loc::t("YtStudioKickOffline")
    };
    blocks.push(FlyoutBlock::Hero {
        value: kick.display_name.clone(),
        caption: Some(status),
        right_meta: Some(format!(
            "\u{E001}kick\u{1F}{}\u{1F}{}",
            kick.followers.map_or_else(|| "—".to_owned(), yt_compact),
            loc::t("YtStudioKickFollowersUnit")
        )),
        centered: false,
        large: true,
    });
    let (count, hours, average, views) = kick_window_totals(&profile.vods, now);
    blocks.push(FlyoutBlock::MetricTiles(vec![
        (
            loc::t("YtStudioKickFollowersTile"),
            kick.followers.map_or_else(|| "—".to_owned(), yt_grouped),
        ),
        (loc::t("YtStudioKickStreams28"), count.to_string()),
        (loc::t("YtStudioKickHours28"), format!("{hours:.1}")),
        (loc::t("YtStudioKickAvgViewers"), yt_compact(average)),
    ]));
    blocks.push(FlyoutBlock::GlyphStatRow {
        glyph: 0xE7B3,
        glyph_color: KICK_GREEN,
        icon: None,
        label: loc::t("YtStudioKickVodViews28"),
        detail: None,
        value: yt_grouped(views),
    });
    if kick.is_live {
        blocks.push(FlyoutBlock::Separator);
        let mut parts = Vec::new();
        if !kick.category_name.is_empty() {
            parts.push(kick.category_name.clone());
        }
        if let Some(started) = profile.live_started_unix {
            parts.push(loc::t_fmt(
                "YtStudioKickLiveFor",
                &[&yt_duration((now - started).max(0) as u64)],
            ));
        }
        blocks.push(FlyoutBlock::GlyphActionRow {
            id: YT_STUDIO_KICK_ID,
            glyph: 0xE714,
            glyph_color: KICK_GREEN,
            title: if kick.title.is_empty() {
                kick.display_name.clone()
            } else {
                kick.title.clone()
            },
            subtitle: (!parts.is_empty()).then(|| parts.join(" · ")),
            badge: Some(yt_compact(kick.viewers)),
        });
    }
    blocks.push(FlyoutBlock::Separator);
    blocks.push(FlyoutBlock::Note(loc::t("YtStudioKickRecent")));
    if profile.vods.is_empty() {
        blocks.push(FlyoutBlock::Note(loc::t("YtStudioKickNoStreams")));
        return;
    }
    let expanded = YT_STUDIO_KICK_EXPANDED.load(std::sync::atomic::Ordering::Relaxed);
    for (idx, vod) in profile.vods.iter().take(YT_STUDIO_KICK_ROWS).enumerate() {
        blocks.push(FlyoutBlock::GlyphActionRow {
            id: YT_STUDIO_KICK_VOD_ID + idx as u32,
            glyph: 0xE714,
            glyph_color: KICK_GREEN,
            title: if vod.title.is_empty() {
                vod.category.clone()
            } else {
                vod.title.clone()
            },
            subtitle: Some(format!(
                "{} · {}",
                kick_local_date_time(vod.started_unix),
                yt_duration(vod.duration_secs)
            )),
            badge: Some(yt_compact(vod.views)),
        });
        if expanded == idx {
            push_kick_vod_detail(blocks, idx, vod);
        }
    }
}

/// Details of an expanded Kick broadcast row.
fn push_kick_vod_detail(blocks: &mut Vec<FlyoutBlock>, idx: usize, vod: &telemetry::KickVod) {
    let mut rows = vec![
        (
            0xE787,
            loc::t("YtStudioKickStarted"),
            kick_local_date_time(vod.started_unix),
        ),
        (
            0xE916,
            loc::t("YtStudioKickDuration"),
            yt_duration(vod.duration_secs),
        ),
        (
            0xE716,
            loc::t("YtStudioKickViewers"),
            yt_grouped(vod.viewers),
        ),
        (0xE7B3, loc::t("YtStudioViews"), yt_grouped(vod.views)),
    ];
    if !vod.category.is_empty() {
        rows.push((0xE8EC, loc::t("YtStudioKickCategory"), vod.category.clone()));
    }
    for (glyph, label, value) in rows {
        blocks.push(FlyoutBlock::GlyphStatRow {
            glyph,
            glyph_color: KICK_GREEN,
            icon: None,
            label,
            detail: None,
            value,
        });
    }
    blocks.push(FlyoutBlock::GlyphActionRow {
        id: YT_STUDIO_KICK_VOD_OPEN_ID + idx as u32,
        glyph: 0xE8A7,
        glyph_color: KICK_GREEN,
        title: loc::t("YtStudioOpenOnKick"),
        subtitle: None,
        badge: None,
    });
}
