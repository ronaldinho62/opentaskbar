// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or)]
use crate::dock::dynamic_island::{
    AnalyticsAtmosphereKind, AudioMood, BluetoothMood, BrightnessMood, CountdownMood, DayArcPhase,
    SkyTime, SurfaceAtmosphere, TimerMood,
};
use crate::ui::flyout::FlyoutButton;
use crate::widgets::telemetry::TrafficWindow;
use crate::widgets::*;

impl WidgetRuntime {
    pub(crate) fn stock_market_spec(display: &StockMarketDisplay, is_dark: bool) -> FlyoutSpec {
        let pal = design::palette(is_dark);
        let mut blocks = vec![
            FlyoutBlock::HeroHeader {
                glyph: 0xe9d9,
                glyph_color: pal.widget_accent,
                title: loc::t("WidgetStockMarket"),
                subtitle: Some(format!(
                    "{} · {} · {}",
                    display.symbol,
                    display.exchange,
                    display
                        .freshness
                        .clone()
                        .unwrap_or_else(|| loc::t(display.status_key))
                )),
                right_value: display.price.clone(),
            },
            FlyoutBlock::ButtonBar(vec![
                FlyoutButton::new(
                    10,
                    "1D".to_owned(),
                    display.period == opentaskbar_core::settings::StockMarketPeriod::Day,
                ),
                FlyoutButton::new(
                    11,
                    "7D".to_owned(),
                    display.period == opentaskbar_core::settings::StockMarketPeriod::Week,
                ),
                FlyoutButton::new(
                    12,
                    "1M".to_owned(),
                    display.period == opentaskbar_core::settings::StockMarketPeriod::Month,
                ),
                FlyoutButton::new(
                    13,
                    "1Y".to_owned(),
                    display.period == opentaskbar_core::settings::StockMarketPeriod::Year,
                ),
            ]),
        ];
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
        if candles.is_empty() {
            blocks.push(FlyoutBlock::Note(loc::t(display.status_key)));
        } else {
            blocks.push(FlyoutBlock::CandlestickChart {
                label: loc::t("CryptoHistory"),
                candles,
            });
        }
        if let Some(price) = &display.price {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("StockMarketSmartMid"),
                value: display
                    .smart_mid_source_time
                    .as_ref()
                    .map_or_else(|| price.clone(), |time| format!("{price} · {time}")),
            });
        }
        if let Some(price) = &display.last_trade {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("StockMarketLastTrade"),
                value: display
                    .last_trade_source_time
                    .as_ref()
                    .map_or_else(|| price.clone(), |time| format!("{price} · {time}")),
            });
        }
        if let Some(price) = &display.previous_close {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("StockMarketPreviousClose"),
                value: price.clone(),
            });
        }
        if let Some(change) = &display.change {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("CurrencyChange"),
                value: change.clone(),
            });
        }
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("WidgetDetailStatus"),
            value: loc::t(display.status_key),
        });
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(1, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C),
        ]));
        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 440.0,
            blocks,
        }
    }

    pub(crate) fn crypto_spec(display: &CryptoDisplay, is_dark: bool) -> FlyoutSpec {
        let pal = design::palette(is_dark);
        let trend_color = if display.change_positive {
            pal.success
        } else {
            pal.danger
        };
        let mut blocks = vec![
            FlyoutBlock::HeroHeader {
                glyph: 0xe945,
                glyph_color: pal.widget_accent,
                title: loc::t("WidgetCrypto"),
                subtitle: Some(display.pair.clone()),
                right_value: display.price.clone(),
            },
            FlyoutBlock::StatRow {
                label: loc::t("CryptoSource"),
                value: "Kraken Spot".to_owned(),
            },
        ];
        if let Some(change) = &display.change {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("CryptoChange"),
                value: format!("{change} · {}", display.period_label),
            });
        }
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("CryptoAsOf"),
            value: display
                .as_of
                .clone()
                .unwrap_or_else(|| loc::t(display.status_key)),
        });
        if display.history.iter().any(Option::is_some) {
            blocks.push(FlyoutBlock::HistoryChart {
                label: loc::t("CryptoHistory"),
                points: display.history.clone(),
                accent: trend_color,
            });
        } else {
            blocks.push(FlyoutBlock::Note(loc::t(display.status_key)));
        }
        for asset in display
            .watchlist
            .iter()
            .filter(|asset| asset.symbol != display.symbol)
        {
            blocks.push(FlyoutBlock::StatRow {
                label: asset.pair.clone(),
                value: asset
                    .price
                    .clone()
                    .unwrap_or_else(|| loc::t(asset.status_key)),
            });
        }
        if let Some(retrieved_at) = &display.retrieved_at {
            blocks.push(FlyoutBlock::Note(retrieved_at.clone()));
        }
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(1, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C),
        ]));
        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 440.0,
            blocks,
        }
    }

    pub(crate) fn currency_spec(display: &CurrencyDisplay, is_dark: bool) -> FlyoutSpec {
        let pal = design::palette(is_dark);
        let mut blocks = vec![
            FlyoutBlock::HeroHeader {
                glyph: 0xe8c7,
                glyph_color: pal.widget_accent,
                title: loc::t("WidgetCurrency"),
                subtitle: Some(display.pair.clone()),
                right_value: display.rate.clone(),
            },
            FlyoutBlock::StatRow {
                label: loc::t("CurrencyProvider"),
                value: "ECB".to_owned(),
            },
        ];
        if let Some(change) = &display.change {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("CurrencyChange"),
                value: change.clone(),
            });
        }
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("CurrencyAsOf"),
            value: display
                .published_on
                .clone()
                .unwrap_or_else(|| loc::t(display.status_key)),
        });
        if display.status_key != "CurrencyAvailable" {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("WidgetDetailStatus"),
                value: loc::t(display.status_key),
            });
        }
        if display.history.iter().any(Option::is_some) {
            blocks.push(FlyoutBlock::HistoryChart {
                label: loc::t("CurrencyHistory"),
                points: display.history.clone(),
                accent: pal.widget_accent,
            });
        } else {
            blocks.push(FlyoutBlock::Note(loc::t(display.status_key)));
        }
        let quote_code = display.pair.rsplit('/').next().unwrap_or("");
        if let Some(rate) = &display.eur_to_quote {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t_fmt("CurrencyPairRate", &["EUR", quote_code]),
                value: rate.clone(),
            });
        }
        if let Some(rate) = &display.gbp_to_quote {
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t_fmt("CurrencyPairRate", &["GBP", quote_code]),
                value: rate.clone(),
            });
        }
        if let Some(retrieved_at) = &display.retrieved_at {
            blocks.push(FlyoutBlock::Note(retrieved_at.clone()));
        }
        blocks.push(FlyoutBlock::Note(loc::t("CurrencyReferenceOnly")));
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(1, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C),
        ]));
        FlyoutSpec {
            atmosphere: None,
            title: String::new(),
            subtitle: None,
            width_dips: 440.0,
            blocks,
        }
    }

    pub(crate) fn weather_spec(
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
        // Chip, flyout and tooltip all use the same effective unit / formatting.
        let (temp, feels, today_range) = weather_display(snap, settings);
        let unit = weather_unit(settings);
        let wind = snap.formatted_wind(unit);
        let atmosphere = (!snap.temp_c.is_empty()).then(|| {
            SurfaceAtmosphere::Weather(
                snap.kind,
                SkyTime::from_minutes(telemetry::local_minutes_of_day()),
            )
        });
        let dark_icon = is_dark
            || (atmosphere.is_some()
                && settings.widget_background
                    == opentaskbar_core::settings::SurfaceBackground::TrueBlack);
        let mut blocks = vec![
            FlyoutBlock::HeroHeader {
                glyph: if atmosphere.is_some_and(SurfaceAtmosphere::is_clear_night) {
                    0xe708
                } else {
                    weather_icon_glyph(snap.kind)
                },
                glyph_color: weather_icon_color(snap.kind, dark_icon),
                title: if city.is_empty() {
                    loc::t("WidgetWeather")
                } else {
                    city.clone()
                },
                subtitle: Some(if snap.condition.is_empty() {
                    loc::t("WidgetWeather")
                } else {
                    snap.condition.clone()
                }),
                right_value: Some(if snap.temp_c.is_empty() {
                    "—".to_owned()
                } else {
                    temp
                }),
            },
            // Balanced 2×2 metric grid (Feels Like, Humidity, Wind, Today Hi/Lo).
            FlyoutBlock::MetricTiles(vec![
                (
                    loc::t("FeelsLikeLabel"),
                    if snap.feels_like.is_empty() {
                        "—".to_owned()
                    } else {
                        feels
                    },
                ),
                (loc::t("WeatherHumidity"), dash_or(&snap.humidity)),
                (loc::t("WeatherWind"), dash_or(&wind)),
                (loc::t("WeatherToday"), dash_or(&today_range)),
            ]),
            FlyoutBlock::StatRow {
                label: loc::t("WeatherSource"),
                value: "Open-Meteo".to_owned(),
            },
        ];
        if !snap.forecast_days.is_empty() {
            blocks.push(FlyoutBlock::Separator);
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t("WeatherForecast3Days"),
                value: String::new(),
            });
            for (i, (day, condition, high_low)) in snap.forecast_days.iter().take(3).enumerate() {
                let value = if let Some((Some(hi), Some(lo))) = snap.forecast_hi_lo_c.get(i) {
                    format!(
                        "{} / {}",
                        telemetry::format_temperature(*hi, unit),
                        telemetry::format_temperature(*lo, unit)
                    )
                } else {
                    high_low.clone()
                };
                let kind = snap
                    .forecast_kinds
                    .get(i)
                    .copied()
                    .unwrap_or(WeatherKind::Cloudy);
                blocks.push(FlyoutBlock::GlyphStatRow {
                    glyph: weather_icon_glyph(kind),
                    glyph_color: weather_icon_color(kind, dark_icon),
                    icon: None,
                    label: day.clone(),
                    detail: Some(condition.clone()),
                    value,
                });
            }
        }
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(1, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C),
        ]));
        FlyoutSpec {
            atmosphere,
            title: String::new(),
            subtitle: None,
            width_dips: 312.0,
            blocks,
        }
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

    pub(crate) fn prayer_flyout(&self, settings: &DockSettings) -> FlyoutSpec {
        let mut blocks = Vec::new();
        let mut buttons = Vec::new();
        if let Some(cache) = self.prayer_cache(settings)
            && let Some(moment) = self.prayer_moment(settings)
        {
            let day = &cache.days[moment.next_day_index];
            let format = |period| {
                let (utc, offset) = day.event(period);
                telemetry::format_prayer_time(utc, offset, settings.clock_24_hour)
            };
            blocks.push(FlyoutBlock::Hero {
                value: format(moment.next),
                // After Isha the list shows tomorrow's times, so the caption says so.
                caption: Some(if moment.next_day_index == 0 {
                    format!("{} · {}", loc::t("PrayerNext"), moment.next.localized())
                } else {
                    format!(
                        "{} · {} · {}",
                        loc::t("PrayerNext"),
                        moment.next.localized(),
                        loc::t("WeatherTomorrow")
                    )
                }),
                // The hero pill is narrow: "3h 21m" fits where "3h 21m left" was cut off.
                right_meta: Some(telemetry::prayer_remaining_short_text(
                    settings,
                    moment.remaining_min,
                )),
                centered: false,
                large: true,
            });
            if crate::widgets::setting_bool(settings, telemetry::PRAYER_IFTAR_SETTING, false)
                && let Some(card) = fasting_card(&cache.days, settings.clock_24_hour)
            {
                blocks.push(card);
            }
            // Divider lines set the next prayer, the day's times and the method apart.
            blocks.push(FlyoutBlock::Separator);
            for period in telemetry::PrayerPeriod::ALL {
                blocks.push(FlyoutBlock::StatRow {
                    label: period.localized(),
                    value: format(period),
                });
            }
            self.push_religious_days(&mut blocks, settings, &cache);
            if let Some(key) = telemetry::prayer_method_key(cache.m) {
                blocks.push(FlyoutBlock::Separator);
                blocks.push(FlyoutBlock::StatRow {
                    label: loc::t("PrayerMethodLabel"),
                    value: loc::t(key),
                });
            }
            blocks.push(FlyoutBlock::Separator);
        }
        if settings.prayer_location().is_some() {
            let status = if self.prayer_fetching() {
                Some("PrayerStatusFetching")
            } else if self.prayer_error_status_key().is_some() && !blocks.is_empty() {
                Some("PrayerStatusCached")
            } else if blocks.is_empty() {
                Some("PrayerUnavailable")
            } else if self
                .prayer
                .lock()
                .ok()
                .and_then(|g| g.cooldown_until)
                .is_some_and(|at| at > std::time::Instant::now())
                && PRAYER_REFRESH_PRESSED.load(std::sync::atomic::Ordering::Relaxed)
            {
                Some("PrayerStatusCooldown")
            } else {
                None
            };
            if let Some(key) = status {
                blocks.push(FlyoutBlock::Note(loc::t(key)));
            }
            buttons.push(FlyoutButton::new(1, loc::t("AiUsageRefresh"), true).with_glyph(0xE72C));
            buttons.push(FlyoutButton::new(2, loc::t("Settings"), false).with_glyph(0xE713));
        } else {
            buttons.push(FlyoutButton::new(2, loc::t("PrayerChooseCity"), true).with_glyph(0xE707));
        }
        blocks.push(FlyoutBlock::ButtonBar(buttons));
        FlyoutSpec {
            atmosphere: match crate::widgets::active_special_day() {
                Some(motif) if self.prayer_cache(settings).is_some() => {
                    Some(SurfaceAtmosphere::SpecialDay(motif))
                }
                _ => self.prayer_period(settings).map(SurfaceAtmosphere::Prayer),
            },
            title: widget_name("prayer"),
            subtitle: Some(settings.prayer_city.clone()),
            width_dips: 320.0,
            blocks,
        }
    }

    /// YT Studio flyout: subscribers, the 28-day Studio summary with trends, the most
    /// viewed videos of the last 48 hours and the user's Kick channel.
    pub(crate) fn yt_studio_flyout(&self, settings: &DockSettings) -> FlyoutSpec {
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
    pub(crate) fn yt_studio_link(&self, id: u32) -> Option<String> {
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

    pub(crate) fn social_youtube_flyout(&self, settings: &DockSettings) -> FlyoutSpec {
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
                "SocialStatusConfigure"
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

    pub(crate) fn social_follower_flyout(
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
        let configured = !handle.is_empty();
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
                "SocialSetupHint"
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
                crate::ui::flyout::FlyoutButton::new(1, loc::t("AiUsageRefresh"), true),
                crate::ui::flyout::FlyoutButton::new(2, loc::t("Settings"), false),
            ]
        } else {
            vec![crate::ui::flyout::FlyoutButton::new(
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

    /// Trading-desk Markets flyout: reactive `SurfaceAtmosphere::Market(trend)`, HeroHeader,
    /// 5-ticker live switcher, trend-accented sparkline Chart, 5-row watchlist, and Refresh.
    #[must_use]
    pub fn markets_spec(
        snap: &telemetry::MarketsCache,
        active: telemetry::MarketSymbol,
        is_dark: bool,
    ) -> FlyoutSpec {
        use telemetry::{MarketSymbol, MarketTrend, MarketsStatus};

        let trend_color = |trend: MarketTrend| -> Rgb {
            match trend {
                MarketTrend::Bullish => {
                    if is_dark {
                        (0x34, 0xd3, 0x99)
                    } else {
                        (0x05, 0x96, 0x69)
                    }
                }
                MarketTrend::Bearish => {
                    if is_dark {
                        (0xfb, 0x71, 0x85)
                    } else {
                        (0xe1, 0x1d, 0x48)
                    }
                }
                MarketTrend::Flat => {
                    if is_dark {
                        (0xea, 0xb3, 0x08)
                    } else {
                        (0xb4, 0x53, 0x09)
                    }
                }
            }
        };
        let trend_glyph = |trend: MarketTrend| -> u16 {
            match trend {
                MarketTrend::Bullish => 0xE74A,
                MarketTrend::Bearish => 0xE74B,
                MarketTrend::Flat => 0xE9D2,
            }
        };

        let active_quote = snap.quote(active);
        let active_trend = active_quote.map_or(MarketTrend::Flat, telemetry::MarketQuote::trend);
        let active_color = trend_color(active_trend);

        let hero_subtitle = match active_quote {
            Some(q) => format!("{} · 24h", q.signed_delta()),
            None => match snap.status {
                MarketsStatus::RateLimited => loc::t("MarketsRateLimited"),
                MarketsStatus::Error => loc::t("MarketsUnavailable"),
                _ => loc::t("MarketsLoading"),
            },
        };
        let hero_price =
            active_quote.map_or_else(|| "—".to_owned(), telemetry::MarketQuote::full_price);

        let switcher: Vec<FlyoutButton> = MarketSymbol::ALL
            .into_iter()
            .enumerate()
            .map(|(i, sym)| FlyoutButton::new(10 + i as u32, sym.display_ticker(), sym == active))
            .collect();

        let chart_points = active_quote
            .map(telemetry::MarketQuote::normalized_sparkline)
            .filter(|pts| pts.len() >= 2)
            .unwrap_or_else(|| vec![0.55, 0.55]);

        let mut blocks = vec![
            FlyoutBlock::HeroHeader {
                glyph: trend_glyph(active_trend),
                glyph_color: active_color,
                title: active.display_name(),
                subtitle: Some(hero_subtitle),
                right_value: Some(hero_price),
            },
            FlyoutBlock::ButtonBar(switcher),
            FlyoutBlock::Chart {
                label: loc::t_fmt("MarketsChartTitle", &[active.display_ticker()]),
                series: vec![(active.display_ticker().to_owned(), chart_points)],
                accent: active_color,
            },
            FlyoutBlock::Separator,
            FlyoutBlock::StatRow {
                label: loc::t("MarketsWatchlist"),
                value: String::new(),
            },
        ];

        for sym in MarketSymbol::ALL {
            if let Some(q) = snap.quote(sym) {
                let t = q.trend();
                blocks.push(FlyoutBlock::GlyphStatRow {
                    glyph: trend_glyph(t),
                    glyph_color: trend_color(t),
                    icon: None,
                    label: sym.display_ticker().to_owned(),
                    detail: Some(q.signed_delta()),
                    value: q.full_price(),
                });
            } else {
                blocks.push(FlyoutBlock::GlyphStatRow {
                    glyph: 0xE9D2,
                    glyph_color: trend_color(MarketTrend::Flat),
                    icon: None,
                    label: sym.display_ticker().to_owned(),
                    detail: Some("—".to_owned()),
                    value: "—".to_owned(),
                });
            }
        }

        if snap.loading {
            blocks.push(FlyoutBlock::Note(loc::t("MarketsLoading")));
        } else if snap.status == MarketsStatus::RateLimited {
            blocks.push(FlyoutBlock::Note(loc::t("MarketsRateLimited")));
        } else if snap.status == MarketsStatus::Error && !snap.has_any_quote() {
            blocks.push(FlyoutBlock::Note(loc::t("MarketsUnavailable")));
        }

        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(1, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C),
        ]));

        FlyoutSpec {
            atmosphere: Some(SurfaceAtmosphere::Market(active_trend)),
            title: widget_name("markets"),
            subtitle: Some(loc::t("MarketsSourcesSubtitle")),
            width_dips: 376.0,
            blocks,
        }
    }

    /// Studio-hardware Mic Mute & Privacy Guard flyout: atmospheric studio hero header,
    /// prominent 1-click mute/unmute button, twin Microphone & Camera tiles, live active
    /// app access list with `MIC` / `CAM` / `MIC + CAM` tags, and Windows Privacy links.
    pub(crate) fn privacy_flyout(&self, is_dark: bool) -> FlyoutSpec {
        let snap = &self.privacy;
        let mood_pal = SurfaceAtmosphere::Privacy(snap.mood).palette(is_dark);
        let subtitle = snap
            .mic_device_name
            .clone()
            .unwrap_or_else(|| loc::t("NoMicDevice"));

        let (hero_value, hero_caption) = match snap.mood {
            telemetry::PrivacyMood::Muted => (
                loc::t("PrivacyGuardHeroMuted"),
                loc::t("PrivacyGuardCaptionMuted"),
            ),
            telemetry::PrivacyMood::LiveActive => (
                loc::t("PrivacyGuardHeroOnAir"),
                loc::t_fmt(
                    "PrivacyGuardAppsCount",
                    &[&snap.active_count().max(1).to_string()],
                ),
            ),
            telemetry::PrivacyMood::ReadyStandby if !snap.mic_present => (
                loc::t("PrivacyGuardNoMic"),
                loc::t("PrivacyGuardCaptionNoMic"),
            ),
            telemetry::PrivacyMood::ReadyStandby => (
                loc::t("PrivacyGuardHeroStandby"),
                loc::t("PrivacyGuardCaptionStandby"),
            ),
        };

        let mut blocks = vec![FlyoutBlock::Hero {
            value: hero_value,
            caption: Some(hero_caption),
            centered: false,
            large: false,
            right_meta: snap.mic_present.then(|| format_percent(snap.mic_volume)),
        }];

        // Primary 1-click hardware microphone toggle button.
        if snap.mic_present {
            blocks.push(FlyoutBlock::ButtonBar(vec![FlyoutButton::new(
                1,
                loc::t(if snap.mic_muted {
                    "PrivacyGuardUnmuteMic"
                } else {
                    "PrivacyGuardMuteMic"
                }),
                true,
            )]));
        }

        // Twin metric tiles: Microphone & Camera.
        let mic_tile = if !snap.mic_present {
            loc::t("PrivacyGuardNoMic")
        } else if snap.mic_muted {
            loc::t("PrivacyGuardStatusMuted")
        } else if snap.mic_active_count > 0 {
            loc::t_fmt(
                "PrivacyGuardActiveCount",
                &[&snap.mic_active_count.to_string()],
            )
        } else {
            loc::t("PrivacyGuardStatusIdle")
        };
        let cam_tile = if snap.cam_active_count > 0 {
            loc::t_fmt(
                "PrivacyGuardActiveCount",
                &[&snap.cam_active_count.to_string()],
            )
        } else {
            loc::t("PrivacyGuardStatusOff")
        };
        blocks.push(FlyoutBlock::MetricTiles(vec![
            (loc::t("PrivacyGuardMicrophone"), mic_tile),
            (loc::t("PrivacyGuardCamera"), cam_tile),
        ]));

        // Live active apps access list.
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::StatRow {
            label: loc::t("PrivacyGuardActiveApps"),
            value: snap.active_count().to_string(),
        });
        if snap.active_apps.is_empty() {
            blocks.push(FlyoutBlock::Note(loc::t("PrivacyGuardNoActiveApps")));
        } else {
            for app in snap.active_apps.iter().take(6) {
                let badge = match (app.uses_mic, app.uses_cam) {
                    (true, true) => loc::t("PrivacyGuardBadgeMicCam"),
                    (false, true) => loc::t("PrivacyGuardBadgeCam"),
                    _ => loc::t("PrivacyGuardBadgeMic"),
                };
                let glyph = if app.uses_cam && !app.uses_mic {
                    0xE714
                } else {
                    0xE720
                };
                blocks.push(FlyoutBlock::GlyphStatRow {
                    glyph,
                    glyph_color: mood_pal.accent,
                    icon: None,
                    label: app.name.clone(),
                    detail: None,
                    value: badge,
                });
            }
        }

        // Action footer: Windows Privacy Settings shortcuts.
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(2, loc::t("PrivacyGuardMicSettings"), false).with_glyph(0xE720),
            FlyoutButton::new(3, loc::t("PrivacyGuardCamSettings"), false).with_glyph(0xE722),
        ]));

        FlyoutSpec {
            atmosphere: Some(SurfaceAtmosphere::Privacy(snap.mood)),
            title: widget_name("privacy"),
            subtitle: Some(subtitle),
            width_dips: 332.0,
            blocks,
        }
    }

    pub(crate) fn twitch_flyout(&self, settings: &DockSettings) -> FlyoutSpec {
        self.twitch_flyout_with_logins(settings).0
    }

    /// Builds the Twitch flyout alongside the exact snapshot of clickable channel logins
    /// (live rows followed by offline rows) mapped to unified action row IDs `100..`,
    /// avoiding TOCTOU mismatches if a poll completes while the flyout is open.
    pub(crate) fn twitch_flyout_with_logins(
        &self,
        settings: &DockSettings,
    ) -> (FlyoutSpec, Vec<String>) {
        let channels = twitch_channels(settings);
        let configured = !channels.is_empty();
        let cache = self
            .twitch
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let live_count = cache.live_count();
        let live_color = (0xf4u8, 0x3f, 0x5e);
        let status = if !configured {
            loc::t("TwitchUnconfigured")
        } else if live_count > 0 {
            loc::t_fmt("TwitchLiveNow", &[&live_count.to_string()])
        } else {
            loc::t("TwitchAllOffline")
        };
        let hero_right_value = if !configured {
            "—".to_owned()
        } else if let Some(channel) = twitch_single_channel(&channels, &cache) {
            if channel.is_live {
                telemetry::format_twitch_count(channel.viewers)
            } else if let Some(followers) = channel.followers {
                telemetry::format_twitch_count(followers)
            } else {
                "0".to_owned()
            }
        } else {
            live_count.to_string()
        };
        let mut row_logins: Vec<String> = Vec::new();
        let mut blocks = vec![FlyoutBlock::HeroHeader {
            glyph: 0xE93E,
            glyph_color: live_color,
            title: loc::t("WidgetTwitch"),
            subtitle: Some(status),
            right_value: Some(hero_right_value),
        }];
        if !configured {
            blocks.push(FlyoutBlock::Note(loc::t("TwitchUnconfigured")));
        } else if cache.channels.is_empty() {
            blocks.push(FlyoutBlock::Note(if cache.error {
                loc::t("SystemDataUnavailable")
            } else {
                loc::t("AiUsageStatusLoading")
            }));
        } else {
            for channel in cache.live_channels() {
                let id = 100 + row_logins.len() as u32;
                row_logins.push(channel.login.clone());
                let mut parts: Vec<String> = Vec::with_capacity(3);
                if !channel.game_name.is_empty() {
                    parts.push(channel.game_name.clone());
                }
                if let Some(followers) = channel.followers {
                    parts.push(format_twitch_followers(followers));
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
                    badge: Some(telemetry::format_twitch_count(channel.viewers)),
                });
            }
            let offline: Vec<&telemetry::TwitchChannelStatus> = cache.offline_channels().collect();
            if !offline.is_empty() {
                blocks.push(FlyoutBlock::Separator);
                blocks.push(FlyoutBlock::StatRow {
                    label: loc::t("TwitchOfflineSection"),
                    value: offline.len().to_string(),
                });
                for channel in offline {
                    let id = 100 + row_logins.len() as u32;
                    row_logins.push(channel.login.clone());
                    blocks.push(FlyoutBlock::GlyphActionRow {
                        id,
                        glyph: 0xE7C8,
                        glyph_color: (0x8b, 0x8b, 0x93),
                        title: channel.display_name.clone(),
                        subtitle: None,
                        badge: channel.followers.map(telemetry::format_twitch_count),
                    });
                }
            }
        }
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(1, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C),
            FlyoutButton::new(2, loc::t("Settings"), false).with_glyph(0xE713),
        ]));
        (
            FlyoutSpec {
                atmosphere: Some(SurfaceAtmosphere::LiveStream { live_count }),
                title: loc::t("WidgetTwitch"),
                subtitle: None,
                width_dips: 320.0,
                blocks,
            },
            row_logins,
        )
    }

    pub(crate) fn kick_flyout(&self, settings: &DockSettings, is_dark: bool) -> FlyoutSpec {
        self.kick_flyout_with_logins(settings, is_dark).0
    }

    /// Builds the Kick flyout alongside the exact snapshot of channel slugs mapped to
    /// action row IDs `100..` (both live and offline rows), avoiding TOCTOU mismatches if
    /// a background refresh completes while the flyout is open.
    pub(crate) fn kick_flyout_with_logins(
        &self,
        settings: &DockSettings,
        is_dark: bool,
    ) -> (FlyoutSpec, Vec<String>) {
        let channels = kick_channels(settings);
        let configured = !channels.is_empty();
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
        let status = if !configured {
            loc::t("KickUnconfigured")
        } else if live_count > 0 {
            loc::t_fmt("KickLiveNow", &[&live_count.to_string()])
        } else {
            loc::t("KickAllOffline")
        };
        let hero_right = if !configured {
            "—".to_owned()
        } else if channels.len() == 1 {
            if let Some(primary) = cache.primary_channel() {
                if primary.is_live {
                    telemetry::format_kick_count(primary.viewers)
                } else if let Some(followers) = primary.followers {
                    telemetry::format_kick_count(followers)
                } else {
                    "0".to_owned()
                }
            } else {
                live_count.to_string()
            }
        } else {
            live_count.to_string()
        };

        let mut row_slugs: Vec<String> = Vec::new();
        let mut blocks = vec![FlyoutBlock::HeroHeader {
            glyph: 0xE93E,
            glyph_color: if live_count > 0 {
                live_color
            } else {
                offline_color
            },
            title: loc::t("WidgetKick"),
            subtitle: Some(status),
            right_value: Some(hero_right),
        }];

        if !configured {
            blocks.push(FlyoutBlock::Note(loc::t("KickUnconfigured")));
        } else if cache.channels.is_empty() {
            blocks.push(FlyoutBlock::Note(if cache.error {
                loc::t("SystemDataUnavailable")
            } else {
                loc::t("AiUsageStatusLoading")
            }));
        } else {
            for channel in cache.live_channels() {
                let row_id = 100 + row_slugs.len() as u32;
                row_slugs.push(channel.slug.clone());
                let mut parts: Vec<String> = Vec::with_capacity(3);
                if !channel.category_name.is_empty() {
                    parts.push(channel.category_name.clone());
                }
                if let Some(followers) = channel.followers {
                    parts.push(loc::t_fmt(
                        "KickFollowers",
                        &[&telemetry::format_kick_count(followers)],
                    ));
                }
                if !channel.title.is_empty() {
                    parts.push(channel.title.clone());
                }
                let subtitle = parts.join(" · ");
                blocks.push(FlyoutBlock::GlyphActionRow {
                    id: row_id,
                    glyph: 0xEA3A,
                    glyph_color: live_color,
                    title: channel.display_name.clone(),
                    subtitle: (!subtitle.is_empty()).then_some(subtitle),
                    badge: Some(telemetry::format_kick_count(channel.viewers)),
                });
            }

            let offline: Vec<&telemetry::KickChannelStatus> = cache.offline_channels().collect();
            if !offline.is_empty() {
                blocks.push(FlyoutBlock::Separator);
                blocks.push(FlyoutBlock::StatRow {
                    label: loc::t("KickOfflineSection"),
                    value: offline.len().to_string(),
                });
                for channel in offline {
                    let row_id = 100 + row_slugs.len() as u32;
                    row_slugs.push(channel.slug.clone());
                    blocks.push(FlyoutBlock::GlyphActionRow {
                        id: row_id,
                        glyph: 0xE7C8,
                        glyph_color: offline_color,
                        title: channel.display_name.clone(),
                        subtitle: None,
                        badge: channel.followers.map(telemetry::format_kick_count),
                    });
                }
            }
        }

        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(1, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C),
            FlyoutButton::new(2, loc::t("Settings"), false).with_glyph(0xE713),
        ]));
        (
            FlyoutSpec {
                atmosphere: Some(SurfaceAtmosphere::KickLive { live_count }),
                title: loc::t("WidgetKick"),
                subtitle: None,
                width_dips: 320.0,
                blocks,
            },
            row_slugs,
        )
    }

    /// Maps a clicked calendar grid cell (`day_id_base + cell`, `0..42`) to a date.
    /// The leading blanks come from the culture's first day of week, matching the
    /// flyout grid; a hard-coded Monday offset silently shifted every click in
    /// Sunday-first (en-US) and Saturday-first (Arabic) cultures.
    pub(crate) fn calendar_cell_date(
        year: i32,
        month: u32,
        cell: i32,
        first_day_of_week: u32,
    ) -> (i32, u32, u32) {
        let first_wd = telemetry::weekday_of(year, month, 1);
        let leading = telemetry::calendar_leading_blanks(first_day_of_week, first_wd) as i32;
        let prev_m = if month == 1 { 12 } else { month - 1 };
        let prev_y = if month == 1 { year - 1 } else { year };
        let prev_days = telemetry::days_in_month(prev_y, prev_m) as i32;
        let cur_days = telemetry::days_in_month(year, month) as i32;
        let next_m = if month == 12 { 1 } else { month + 1 };
        let next_y = if month == 12 { year + 1 } else { year };
        let d_idx = cell - leading + 1;
        if d_idx < 1 {
            (prev_y, prev_m, (prev_days + d_idx) as u32)
        } else if d_idx > cur_days {
            (next_y, next_m, (d_idx - cur_days) as u32)
        } else {
            (year, month, d_idx as u32)
        }
    }

    pub(crate) fn compact_tz_badge(tz_name: &str, tz_label: &str) -> String {
        let offset = tz_label.trim();
        if !offset.is_empty() {
            return offset.to_owned();
        }
        let name = tz_name.trim();
        if !name.is_empty() && name.chars().count() <= 10 {
            name.to_owned()
        } else {
            "UTC".to_owned()
        }
    }
    /// Per-app volume rows (mute ids `100 + 2i`, slider ids `101 + 2i`), shared by the
    /// Sound widget flyout and the Quick Settings volume picker.
    pub(crate) fn app_mixer_blocks() -> Vec<FlyoutBlock> {
        Self::app_mixer_blocks_limited(6)
    }

    /// [`Self::app_mixer_blocks`] with at most `limit` rows; the rest is a "+N" note.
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
                    .and_then(crate::platform::icon_cache::process_flyout_icon);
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

    pub(crate) fn friendly_app_session_name(app_name: &str) -> String {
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
    pub(crate) fn calendar_spec(
        &mut self,
        shown: (i32, u32),
        selected: Option<(i32, u32, u32)>,
        view: flyout::CalendarView,
        panel: &reminders::ReminderPanel,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let book = self.reminders.book();
        let panel_blocks = (view == flyout::CalendarView::Days)
            .then(|| selected.map(|day| panel.blocks(day, book, settings.clock_24_hour, is_dark)))
            .flatten();
        Self::build_calendar_spec(
            shown.0,
            shown.1,
            selected,
            view,
            book,
            panel_blocks,
            settings.clock_religious_days,
            crate::widgets::civic_days::active_civic_day(
                settings.clock_national_days,
                settings.clock_world_days,
            ),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build_calendar_spec(
        shown_y: i32,
        shown_m: u32,
        selected: Option<(i32, u32, u32)>,
        view: flyout::CalendarView,
        book: &reminders::ReminderBook,
        panel: Option<Vec<FlyoutBlock>>,
        religious_days: bool,
        civic_day: Option<crate::widgets::civic_days::CivicDay>,
    ) -> FlyoutSpec {
        let info = telemetry::local_clock_info();
        let today = (info.year, info.month, info.day);
        let first_day = telemetry::first_day_of_week();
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
        let mut blocks = vec![
            FlyoutBlock::Hero {
                value: info.time_hm,
                caption: Some(info.full_date.clone()),
                centered: false,
                large: false,
                right_meta: Some(Self::compact_tz_badge(&info.tz_name, &info.tz_label)),
            },
            FlyoutBlock::Separator,
        ];
        // A kandil night gets its own band under the time.
        let kandil = if religious_days {
            crate::widgets::active_kandil()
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
        if let Some(day) = civic_day {
            blocks.push(FlyoutBlock::HighlightRow {
                glyph: day.glyph(),
                color: day.color(),
                label: day.localized(),
                value: day.greeting(),
                image: None,
            });
        }
        blocks.extend([FlyoutBlock::CalendarGrid {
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
        }]);
        if let Some(panel) = panel {
            blocks.push(FlyoutBlock::Separator);
            blocks.extend(panel);
        }
        FlyoutSpec {
            atmosphere: Some(if kandil.is_some() {
                SurfaceAtmosphere::SpecialDay(crate::dock::dynamic_island::SpecialDayMotif::Kandil)
            } else {
                SurfaceAtmosphere::Clock(SkyTime::from_minutes(info.hour * 60 + info.minute))
            }),
            title: String::new(),
            subtitle: None,
            width_dips: 316.0,
            blocks,
        }
    }

    pub(crate) fn build_audio_mixer_spec(&self) -> FlyoutSpec {
        self.build_audio_mixer_spec_with_picker(None)
    }

    pub(crate) fn build_audio_mixer_spec_with_picker(&self, picker: Option<bool>) -> FlyoutSpec {
        let (out_vol, out_muted) = get_audio_state();
        let out_name =
            telemetry::default_audio_device_name(false).unwrap_or_else(|| loc::t("Speakers"));
        let mic = telemetry::get_mic_state();
        let (in_vol, in_muted) = mic.unwrap_or((0, true));
        let in_name =
            telemetry::default_audio_device_name(true).unwrap_or_else(|| loc::t("NoMicDevice"));

        let mut blocks = vec![
            FlyoutBlock::AudioSliderSection {
                label: loc::t("AudioOutput"),
                device_name: out_name.clone(),
                value_text: if out_muted {
                    format_percent(0)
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
            FlyoutBlock::AudioSliderSection {
                label: loc::t("AudioInput"),
                device_name: in_name.clone(),
                value_text: if mic.is_none() {
                    "-".to_owned()
                } else if in_muted {
                    format_percent(0)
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
            },
        ];
        if let Some(input) = picker {
            let (devices, base, glyph, active, heading_key) = if input {
                (
                    audio_input_devices(),
                    300,
                    "\u{E720}",
                    &in_name,
                    "AudioInputDevices",
                )
            } else {
                (
                    audio_output_devices(),
                    200,
                    "\u{E7F5}",
                    &out_name,
                    "AudioOutputDevices",
                )
            };
            // Place the picker below both main Output/Input sliders so opening it
            // never shifts the primary volume controls out from under the cursor.
            blocks.push(FlyoutBlock::Separator);
            blocks.push(FlyoutBlock::StatRow {
                label: loc::t(heading_key),
                value: String::new(),
            });
            blocks.extend(devices.iter().take(100).enumerate().map(|(i, (_, name))| {
                FlyoutBlock::BadgeRow {
                    id: base + i as u32,
                    code: glyph.to_owned(),
                    title: name.clone(),
                    active: name.eq_ignore_ascii_case(active),
                }
            }));
        }
        blocks.extend(Self::app_mixer_blocks());
        FlyoutSpec {
            atmosphere: Some(SurfaceAtmosphere::Audio(AudioMood::from_output(
                out_vol, out_muted,
            ))),
            title: loc::t("WidgetAudio"),
            subtitle: None,
            width_dips: 314.0,
            blocks,
        }
    }

    pub(crate) fn build_stopwatch_spec(&self) -> FlyoutSpec {
        let mut blocks = vec![
            FlyoutBlock::Hero {
                value: format_mm_ss_cs(self.stopwatch_secs, self.stopwatch_cs),
                caption: Some(loc::t("StopwatchQuickAction")),
                centered: true,
                large: true,
                right_meta: None,
            },
            FlyoutBlock::ButtonBar(vec![
                FlyoutButton::new(3, loc::t("StopwatchLap"), false).with_glyph(0xE916),
            ]),
        ];
        if self.stopwatch_laps.is_empty() {
            blocks.push(FlyoutBlock::Note(loc::t("StopwatchNoLaps")));
        } else {
            for (i, &(lap_secs, lap_cs)) in self.stopwatch_laps.iter().rev().take(6).enumerate() {
                let num = self.stopwatch_laps.len() - i;
                blocks.push(FlyoutBlock::StatRow {
                    label: format!("{num:02}"),
                    value: format_mm_ss_cs(lap_secs, lap_cs),
                });
            }
        }
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(
                1,
                if self.stopwatch_running {
                    loc::t("TimedWidgetPause")
                } else {
                    loc::t("TimedWidgetStart")
                },
                true,
            )
            .with_glyph(if self.stopwatch_running {
                0xE769
            } else {
                0xE768
            }),
            FlyoutButton::new(2, loc::t("Reset"), false).with_glyph(0xE777),
        ]));
        FlyoutSpec {
            atmosphere: Some(SurfaceAtmosphere::Stopwatch(TimerMood::from_stopwatch(
                self.stopwatch_running,
                self.stopwatch_secs > 0 || self.stopwatch_cs > 0,
            ))),
            title: loc::t("WidgetStopwatch"),
            subtitle: None,
            width_dips: 300.0,
            blocks,
        }
    }

    pub(crate) fn build_countdown_spec(&self) -> FlyoutSpec {
        let ratio = if self.countdown_total_secs > 0 {
            (self.countdown_remaining_secs as f32 / self.countdown_total_secs as f32)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mins = self.countdown_total_secs / 60;
        FlyoutSpec {
            atmosphere: Some(SurfaceAtmosphere::Countdown(CountdownMood::from_remaining(
                self.countdown_running,
                self.countdown_remaining_secs,
                self.countdown_total_secs,
            ))),
            title: loc::t("WidgetCountdown"),
            subtitle: None,
            width_dips: 300.0,
            blocks: vec![
                FlyoutBlock::Hero {
                    value: format_mm_secs(self.countdown_remaining_secs),
                    caption: None,
                    centered: true,
                    large: true,
                    right_meta: None,
                },
                FlyoutBlock::ProgressBar {
                    label: String::new(),
                    value_text: String::new(),
                    ratio,
                    tone: BarTone::Accent,
                },
                FlyoutBlock::ButtonBar(vec![
                    FlyoutButton::new(5, loc::t_fmt("CountdownMinutesShort", &["5"]), mins == 5),
                    FlyoutButton::new(10, loc::t_fmt("CountdownMinutesShort", &["10"]), mins == 10),
                ]),
                FlyoutBlock::ButtonBar(vec![
                    FlyoutButton::new(15, loc::t_fmt("CountdownMinutesShort", &["15"]), mins == 15),
                    FlyoutButton::new(30, loc::t_fmt("CountdownMinutesShort", &["30"]), mins == 30),
                ]),
                // `TimedWidgetPanel` custom duration (C2 TextInput, validated 1-1440 minutes).
                FlyoutBlock::TextInput {
                    id: 50,
                    label: loc::t("CountdownCustomMinutes"),
                    value: format!("{mins}"),
                    numeric: true,
                    password: false,
                    min: 1.0,
                    max: 1440.0,
                },
                FlyoutBlock::Separator,
                FlyoutBlock::ButtonBar(vec![
                    FlyoutButton::new(
                        1,
                        if self.countdown_running {
                            loc::t("TimedWidgetPause")
                        } else {
                            loc::t("TimedWidgetStart")
                        },
                        true,
                    )
                    .with_glyph(if self.countdown_running {
                        0xE769
                    } else {
                        0xE768
                    }),
                    FlyoutButton::new(2, loc::t("Reset"), false).with_glyph(0xE777),
                ]),
            ],
        }
    }

    /// Unified `SystemStatsWidget` flyout: localized metrics, hysteresis-gated GPU meters,
    /// `Chart`/`Sparkline` series and cached top processes (sampled off the UI thread).
    pub(crate) fn build_stats_spec(&self, settings: &DockSettings, is_dark: bool) -> FlyoutSpec {
        let pal = design::palette(is_dark);
        let (cpu_model, gpu_model) = self
            .system_info
            .lock()
            .ok()
            .and_then(|guard| {
                guard.as_ref().map(|info| {
                    (
                        (!info.cpu.is_empty()).then(|| info.cpu.clone()),
                        info.primary_gpu_name().map(str::to_owned),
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

    /// Compact Day Progress flyout: current date, elapsed/remaining breakdown, and
    /// Day / Week / Month / Year progress bars.
    pub(crate) fn build_day_progress_spec() -> FlyoutSpec {
        let info = telemetry::local_clock_info();
        let detail = telemetry::day_progress_detail();
        let fmt_hm = |h: u32, m: u32| {
            loc::t_fmt(
                "StatsUptimeHoursFormat",
                &[&h.to_string(), &format!("{m:02}")],
            )
        };
        let elapsed_label = loc::t("WidgetDetailElapsed");
        let remaining_label = loc::t("WidgetDetailRemaining");
        let month_name = telemetry::month_name(info.month);
        let year_label = info.year.to_string();
        FlyoutSpec {
            atmosphere: Some(SurfaceAtmosphere::DayProgress(DayArcPhase::from_hour(
                info.hour,
            ))),
            title: loc::t("WidgetDayProgress"),
            subtitle: Some(info.full_date.clone()),
            width_dips: 292.0,
            blocks: vec![
                FlyoutBlock::Hero {
                    value: day_progress_percent_text(detail.day_ratio),
                    caption: Some(info.full_date),
                    centered: false,
                    large: false,
                    right_meta: Some(loc::t_fmt(
                        "DayProgressRemaining",
                        &[&detail.remaining_hours.to_string()],
                    )),
                },
                FlyoutBlock::MetricTiles(vec![
                    (
                        elapsed_label,
                        fmt_hm(detail.elapsed_hours, detail.elapsed_mins),
                    ),
                    (
                        remaining_label,
                        fmt_hm(detail.remaining_hours, detail.remaining_mins),
                    ),
                    (
                        month_name.clone(),
                        format!("{}/{}", detail.day_of_month, detail.days_in_month),
                    ),
                    (
                        year_label,
                        format!("{}/{}", detail.day_of_year, detail.days_in_year),
                    ),
                ]),
                FlyoutBlock::Separator,
                FlyoutBlock::ProgressBar {
                    label: loc::t("DayProgressDay"),
                    value_text: day_progress_percent_text(detail.day_ratio),
                    ratio: detail.day_ratio,
                    tone: BarTone::Accent,
                },
                FlyoutBlock::ProgressBar {
                    label: loc::t("DayProgressWeek"),
                    value_text: format!(
                        "{} · {}/7",
                        day_progress_percent_text(detail.week_ratio),
                        detail.week_day_index
                    ),
                    ratio: detail.week_ratio,
                    tone: BarTone::Accent,
                },
                FlyoutBlock::ProgressBar {
                    label: month_name,
                    value_text: format!(
                        "{} · {}/{}",
                        day_progress_percent_text(detail.month_ratio),
                        detail.day_of_month,
                        detail.days_in_month
                    ),
                    ratio: detail.month_ratio,
                    tone: BarTone::Accent,
                },
                FlyoutBlock::ProgressBar {
                    label: loc::t("DayProgressYear"),
                    value_text: format!(
                        "{} · {}/{}",
                        day_progress_percent_text(detail.year_ratio),
                        detail.day_of_year,
                        detail.days_in_year
                    ),
                    ratio: detail.year_ratio,
                    tone: BarTone::Accent,
                },
            ],
        }
    }

    /// Compact Bluetooth Battery flyout: per-device battery bar + icon-kind cycle button
    /// (Auto / Mouse / Headset) persisted in `WirelessBatteryKindOverrides`, plus device
    /// management controls and Windows Bluetooth Settings footer.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build_bluetooth_battery_spec(
        &self,
        cfg: &DockSettings,
        devices: &[BluetoothBatteryDevice],
        selected: Option<&str>,
        rename_value: String,
        feedback: Option<&str>,
        is_dark: bool,
    ) -> FlyoutSpec {
        let pal = design::palette(is_dark);
        let low = setting_i64(cfg, "WirelessBatteryLowThreshold", 20) as u32;
        let interval = wireless_poll_secs(cfg);
        let listen_only = setting_bool(cfg, "WirelessBatteryListenOnly", false);
        let loading = self.bt_battery.lock().is_ok_and(|g| g.loading);
        let kind_overrides = telemetry::parse_bluetooth_kind_overrides(
            setting_value(cfg, "WirelessBatteryKindOverrides").as_ref(),
        );
        let alias_for = |d: &BluetoothBatteryDevice| -> String {
            setting_value(cfg, "WirelessDeviceAliases")
                .and_then(|v| {
                    let map = v.as_object()?.clone();
                    map.iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(&d.id))
                        .or_else(|| map.iter().find(|(key, _)| key.as_str() == d.name))
                        .and_then(|(_, alias)| alias.as_str().map(str::to_owned))
                })
                .unwrap_or_else(|| d.name.clone())
        };

        let mut blocks: Vec<FlyoutBlock> = Vec::new();
        for (i, d) in devices.iter().enumerate() {
            let shown = alias_for(d);
            let stale = !d.is_live()
                || d.sampled_at
                    .is_none_or(|t| t.elapsed().as_secs() > interval * 2);
            let charging = d.charging && !stale;
            let pct_str = format_percent(d.percent);
            let manual_kind = telemetry::lookup_bluetooth_kind_override(d, &kind_overrides);
            let effective_kind = manual_kind.unwrap_or(d.kind);
            let kind_badge = telemetry::bluetooth_kind_override_label(manual_kind);

            let mut detail = if stale {
                loc::t_fmt("WirelessBatteryStale", &[&pct_str])
            } else if charging {
                format!("{} · {}", d.source_label, loc::t("WirelessBatteryCharging"))
            } else {
                d.source_label.clone()
            };
            if let Some(spare) = d.secondary_level {
                let spare_text = loc::t_fmt("WirelessBatterySpareDock", &[&spare.to_string()]);
                detail = format!("{detail} · {spare_text}");
            }

            let is_selected = selected.map_or(i == 0, |id| id == d.id);
            let glyph_color = if is_selected {
                pal.accent
            } else {
                pal.text_secondary
            };

            blocks.push(FlyoutBlock::ProgressBar {
                label: format!("{shown}{}", if charging { " ⚡" } else { "" }),
                value_text: if stale {
                    loc::t_fmt("WirelessBatteryStale", &[&pct_str])
                } else {
                    format!("{pct_str}{}", if charging { " ⚡" } else { "" })
                },
                ratio: (d.percent.min(100) as f32) / 100.0,
                tone: BarTone::Level,
            });
            blocks.push(FlyoutBlock::GlyphActionRow {
                id: 200 + i as u32,
                glyph: effective_kind.fluent_glyph_u16(),
                glyph_color,
                title: shown,
                subtitle: Some(detail),
                badge: Some(kind_badge),
            });
        }
        if blocks.is_empty() {
            blocks.push(FlyoutBlock::Note(loc::t("WirelessBatteryNoDevices")));
        }
        if let Some(note) = feedback {
            blocks.push(FlyoutBlock::Note(note.to_owned()));
        } else if loading {
            blocks.push(FlyoutBlock::Note(loc::t("WirelessBatteryRefresh")));
        }
        blocks.push(FlyoutBlock::Separator);
        // C2 TextInput — device rename (1-64 chars).
        blocks.push(FlyoutBlock::TextInput {
            id: 50,
            label: loc::t("WirelessBatteryRename"),
            value: rename_value,
            numeric: false,
            password: false,
            min: 0.0,
            max: 0.0,
        });
        blocks.push(FlyoutBlock::ToggleGrid(vec![(
            7,
            loc::t("WirelessBatteryListenOnlyLabel"),
            loc::t(if listen_only {
                "WirelessBatteryListenOnlyOn"
            } else {
                "WirelessBatteryListenOnlyOff"
            }),
            listen_only,
        )]));
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(1, loc::t("WirelessBatteryRefresh"), false).with_glyph(0xE72C),
            FlyoutButton::new(2, loc::t("WirelessBatteryHideDevice"), false),
            FlyoutButton::new(3, loc::t("WirelessBatteryRestoreIgnored"), false),
        ]));
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(
                4,
                format!("{} ({interval}s)", loc::t("WirelessBatteryIntervalButton")),
                false,
            ),
            FlyoutButton::new(
                5,
                format!(
                    "{} ({})",
                    loc::t("WirelessBatteryThresholdButton"),
                    format_percent(low)
                ),
                false,
            ),
        ]));
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(6, loc::t("WirelessBatteryCopyDiagnostics"), false),
            FlyoutButton::new(8, loc::t("QuickBluetoothSettings"), true).with_glyph(0xE702),
        ]));
        let bt_percents: Vec<u32> = devices
            .iter()
            .filter(|d| d.is_live())
            .map(|d| d.percent)
            .collect();
        FlyoutSpec {
            atmosphere: Some(SurfaceAtmosphere::Bluetooth(BluetoothMood::from_percents(
                &bt_percents,
            ))),
            title: loc::t("BluetoothBattery"),
            subtitle: Some(loc::t_fmt(
                "WirelessBatterySubtitle",
                &[&interval.to_string(), &low.to_string()],
            )),
            width_dips: 312.0,
            blocks,
        }
    }

    /// Developer analytics detail flyout (Plausible, DataFast, Dub): period totals,
    /// % trend vs previous period, daily chart & breakdown, and live refresh/dashboard actions.
    pub(crate) fn build_analytics_spec(
        &self,
        id: &str,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let Some(meta) = telemetry::analytics_provider_meta(id) else {
            return Self::analytics_unavailable_spec(id);
        };
        let snap = self
            .analytics
            .lock()
            .ok()
            .map(|cache| cache.snapshot(meta.id))
            .unwrap_or_default();
        let configured = telemetry::analytics_is_configured(meta.id, settings);
        let Some(kind) = AnalyticsAtmosphereKind::for_snapshot(meta.id, &snap) else {
            return Self::analytics_unavailable_spec(id);
        };
        let period = loc::t(meta.period_key);
        let metric = loc::t(meta.primary_metric_key);
        let accent = kind.accent(is_dark);
        // The brand header is always attached: an unconfigured or still-empty cache paints
        // the calm idle wash, and cached traffic alone lights the live wash.
        let atmosphere = Some(SurfaceAtmosphere::Analytics(kind));
        let status = loc::t(if kind.is_active() {
            "MediaLive"
        } else {
            "Idle"
        });
        let workspace = if meta.requires_site_id {
            let site = telemetry::plausible_site_id(settings);
            if site.is_empty() {
                widget_name(meta.id)
            } else {
                site
            }
        } else {
            widget_name(meta.id)
        };

        let mut blocks = vec![FlyoutBlock::HeroHeader {
            glyph: kind.glyph(),
            glyph_color: accent,
            title: workspace,
            subtitle: Some(format!("{status} · {period}")),
            right_value: None,
        }];
        if let Some(total) = snap.primary_count {
            let trend_text = snap.trend_pct.and_then(telemetry::format_trend_pct);
            blocks.push(FlyoutBlock::Hero {
                value: telemetry::format_exact_count(total),
                caption: Some(format!("{metric} · {period}")),
                centered: false,
                large: true,
                right_meta: trend_text.clone(),
            });

            // Structured 2-column tiles: the period's primary metric, the trend against
            // the previous period, plus the daily average and peak day when present.
            let mut tiles = vec![
                (metric.clone(), telemetry::format_exact_count(total)),
                (
                    loc::t("AnalyticsTrend"),
                    trend_text.unwrap_or_else(|| "—".to_owned()),
                ),
            ];
            if meta.id == "dev_plausible" {
                // Plausible reports pageviews beside visitors, each with its own trend.
                let pageviews = match snap.secondary_count {
                    Some(pageviews) => {
                        let base = telemetry::format_exact_count(pageviews);
                        match snap
                            .secondary_trend_pct
                            .and_then(telemetry::format_trend_pct)
                        {
                            Some(trend) => format!("{base} ({trend})"),
                            None => base,
                        }
                    }
                    None => "—".to_owned(),
                };
                tiles.insert(1, (loc::t("AnalyticsPageviews"), pageviews));
            }
            if !snap.daily.is_empty() {
                let sum: u64 = snap.daily.iter().map(|p| p.count).sum();
                let average = sum / snap.daily.len() as u64;
                tiles.push((
                    loc::t("AnalyticsDailyAverage"),
                    telemetry::format_exact_count(average),
                ));
                if tiles.len() < 4
                    && let Some(peak) = snap.daily.iter().max_by_key(|point| point.count)
                {
                    tiles.push((
                        loc::t("AnalyticsPeakDay"),
                        format!(
                            "{} · {}",
                            peak.date,
                            telemetry::format_exact_count(peak.count)
                        ),
                    ));
                }
            }
            blocks.push(FlyoutBlock::MetricTiles(tiles));

            if !snap.daily.is_empty() {
                blocks.push(FlyoutBlock::Separator);
                let max_val = snap.daily.iter().map(|p| p.count).max().unwrap_or(1).max(1) as f32;
                let samples: Vec<f32> = snap
                    .daily
                    .iter()
                    .map(|p| (p.count as f32 / max_val).clamp(0.0, 1.0))
                    .collect();
                blocks.push(FlyoutBlock::Chart {
                    label: loc::t("AnalyticsDailyBreakdown"),
                    series: vec![(metric, samples)],
                    accent,
                });
                for point in snap.daily.iter().rev().take(7) {
                    blocks.push(FlyoutBlock::StatRow {
                        label: point.date.clone(),
                        value: telemetry::format_exact_count(point.count),
                    });
                }
            }
        }

        if !configured {
            let msg = if !telemetry::analytics_has_api_key(meta.id) {
                loc::t("AnalyticsConfigureHint")
            } else {
                loc::t("AnalyticsSiteMissing")
            };
            blocks.push(FlyoutBlock::Note(msg));
        } else if snap.loading && snap.primary_count.is_none() {
            blocks.push(FlyoutBlock::Note(loc::t("AiUsageStatusLoading")));
        } else if let Some(err) = snap.error {
            blocks.push(FlyoutBlock::Note(loc::t(err.status_key())));
        }

        blocks.push(FlyoutBlock::Separator);
        if configured {
            blocks.push(FlyoutBlock::ButtonBar(vec![
                FlyoutButton::new(1, loc::t("AiUsageRefresh"), true).with_glyph(0xE72C),
                FlyoutButton::new(2, loc::t("AiUsageOpenDashboard"), false).with_glyph(0xE8A7),
            ]));
        } else {
            blocks.push(FlyoutBlock::ButtonBar(vec![
                FlyoutButton::new(3, loc::t("Settings"), true).with_glyph(0xE713),
                FlyoutButton::new(2, loc::t("AiUsageOpenDashboard"), false).with_glyph(0xE8A7),
            ]));
        }

        FlyoutSpec {
            atmosphere,
            // The branded HeroHeader row carries the identity, like the Weather flyout.
            title: String::new(),
            subtitle: None,
            width_dips: 318.0,
            blocks,
        }
    }

    pub(crate) fn worldclock_flyout_spec(
        times: &[telemetry::WorldCityTime],
        active_id: &str,
        clock_24_hour: bool,
        is_dark: bool,
    ) -> FlyoutSpec {
        let day_col = if is_dark {
            (0xfb, 0xbf, 0x24)
        } else {
            (0xb4, 0x53, 0x09)
        };
        let night_col = if is_dark {
            (0x81, 0x8c, 0xf8)
        } else {
            (0x43, 0x38, 0xca)
        };
        let active = times
            .iter()
            .find(|t| t.city.id.eq_ignore_ascii_case(active_id))
            .or_else(|| times.first());
        let atmosphere = active.map(|a| SurfaceAtmosphere::WorldClock {
            active_is_night: a.is_night,
            hour_bucket: a.hour,
        });
        let mut blocks = Vec::new();
        if let Some(pinned) = active {
            let subtitle = format!(
                "{} · {} · {}",
                pinned.short_date(),
                pinned.relative_day.localized(),
                pinned.utc_offset_label()
            );
            blocks.push(FlyoutBlock::HeroHeader {
                glyph: if pinned.is_night { 0xE708 } else { 0xE706 },
                glyph_color: if pinned.is_night { night_col } else { day_col },
                title: pinned.city.name.to_owned(),
                subtitle: Some(subtitle),
                right_value: Some(pinned.formatted_time(clock_24_hour)),
            });
            blocks.push(FlyoutBlock::Separator);
        }
        for (idx, item) in times.iter().enumerate() {
            let is_active = active.is_some_and(|a| a.city.id == item.city.id);
            let title = if is_active {
                format!("{} · {}", item.city.name, item.city.code)
            } else {
                item.city.name.to_owned()
            };
            let subtitle = format!(
                "{} · {}",
                item.utc_offset_label(),
                item.relative_day.localized()
            );
            blocks.push(FlyoutBlock::GlyphActionRow {
                id: 100 + idx as u32,
                glyph: if item.is_night { 0xE708 } else { 0xE706 },
                glyph_color: if item.is_night { night_col } else { day_col },
                title,
                subtitle: Some(subtitle),
                badge: Some(item.formatted_time(clock_24_hour)),
            });
        }
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(1, loc::t("Settings"), false).with_glyph(0xE713),
        ]));
        FlyoutSpec {
            atmosphere,
            title: String::new(),
            subtitle: None,
            width_dips: 318.0,
            blocks,
        }
    }

    /// Multi-monitor Brightness flyout (`320` DIP): Link-all + Refresh header, per-monitor
    /// `BrightnessSlider` cards (up to 16), and Display Settings footer. Returns both the
    /// rendered spec and the corresponding monitor ID order for race-free slider dispatch.
    pub fn build_brightness_spec(
        &self,
        settings: &DockSettings,
        _is_dark: bool,
    ) -> (FlyoutSpec, Vec<String>) {
        let snap = self.brightness.snapshot();
        let unison = settings.brightness_unison();
        let supported_count = snap.monitors.iter().filter(|m| m.is_supported()).count();
        let mut blocks = Vec::new();
        let mut monitor_ids = Vec::new();

        if supported_count >= 2 {
            blocks.push(FlyoutBlock::ButtonBar(vec![
                FlyoutButton::new(1, loc::t("BrightnessLinkAll"), unison),
                FlyoutButton::new(2, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C),
            ]));
        } else {
            blocks.push(FlyoutBlock::ButtonBar(vec![
                FlyoutButton::new(2, loc::t("AiUsageRefresh"), false).with_glyph(0xE72C),
            ]));
        }

        if !snap.initialized && snap.loading {
            blocks.push(FlyoutBlock::Note(loc::t("BrightnessDetecting")));
        } else if snap.monitors.is_empty() {
            blocks.push(FlyoutBlock::Note(loc::t("BrightnessNoMonitors")));
        } else {
            let show_primary_badge = snap.monitors.len() > 1;
            for (idx, mon) in snap.monitors.iter().take(16).enumerate() {
                monitor_ids.push(mon.id.clone());
                let supported = mon.is_supported();
                blocks.push(FlyoutBlock::BrightnessSlider {
                    slider_id: 100 + idx as u32,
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

        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![FlyoutButton::new(
            3,
            loc::t("DisplayOpenSettings"),
            false,
        )]));

        let brightness_mood = BrightnessMood::from_levels(
            snap.monitors
                .iter()
                .filter(|m| m.is_supported())
                .map(|m| m.level),
            self.night_light_on,
        );
        (
            FlyoutSpec {
                atmosphere: Some(SurfaceAtmosphere::Brightness(brightness_mood)),
                title: loc::t("WidgetBrightness"),
                subtitle: None,
                width_dips: 320.0,
                blocks,
            },
            monitor_ids,
        )
    }

    pub(crate) fn build_worldclock_spec(
        &self,
        settings: &DockSettings,
        is_dark: bool,
    ) -> FlyoutSpec {
        let times = telemetry::live_tracked_city_times(settings);
        let active = self.worldclock_active_city(settings);
        Self::worldclock_flyout_spec(&times, active.id, settings.clock_24_hour, is_dark)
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
    /// WS-1: `open_widget_flyout`'s return value means "persist settings and reload
    /// them live". Only a real `LiveEvent::Click` / `TextCommit` that actually
    /// changed a setting may return `true`; opening a flyout on hover must never
    /// do so (on the dock UI thread that chain blocks the WH_MOUSE_LL hook owner).
    pub(crate) fn flyout_settings_changed(id: &str, live_change: bool) -> bool {
        live_change
            && matches!(
                id,
                "quicksettings"
                    | "bluetoothbattery"
                    | "media"
                    | "awake"
                    | "clipboardhistory"
                    | "brightness"
                    | "netspeed"
            )
    }
}

/// NetSpeed flyout click id of the Windows network settings button.
pub(crate) const NETWORK_SETTINGS_ID: u32 = 5;
/// NetSpeed flyout click id of the per-application enable/update action.
pub(crate) const NET_APPS_ENABLE_ID: u32 = 22;
/// Applications listed in the NetSpeed flyout (top 5 by network usage). The
/// list always takes this many rows so the flyout keeps its height while apps
/// come and go every second.
const NET_APPS_LIMIT: usize = 5;

/// Percentage with one decimal, so light processes do not all read as zero.
fn usage_percent(value: f64) -> String {
    loc::t_fmt("OpacityPercent", &[&format!("{value:.1}")])
}

impl WidgetRuntime {
    /// The NetSpeed flyout: live download/upload sparkline cards with session
    /// totals, top-10 per-application usage list, and Windows network settings.
    pub(crate) fn netspeed_flyout(&self, _settings: &DockSettings, is_dark: bool) -> FlyoutSpec {
        let pal = design::palette(is_dark);
        let net = &self.net;
        let down_series: Vec<f32> = if self.net_down_history.is_empty() {
            vec![net.rx_bps.unwrap_or(0) as f32; 2]
        } else {
            self.net_down_history.iter().map(|&v| v as f32).collect()
        };
        let up_series: Vec<f32> = if self.net_up_history.is_empty() {
            vec![net.tx_bps.unwrap_or(0) as f32; 2]
        } else {
            self.net_up_history.iter().map(|&v| v as f32).collect()
        };
        let mut blocks = vec![FlyoutBlock::SparkCardGrid(vec![
            flyout::SparkCard {
                title: loc::t("NetworkDownload"),
                value: network_speed_text(net.rx_bps),
                subtitle: Some(format!(
                    "{}: {}",
                    loc::t("NetworkSessionReceived"),
                    network_total_text(net.session_rx, net.rx_bps.is_some())
                )),
                badge: None,
                series: down_series,
                accent: pal.widget_blue,
                id: None,
                selected: false,
            },
            flyout::SparkCard {
                title: loc::t("NetworkUpload"),
                value: network_speed_text(net.tx_bps),
                subtitle: Some(format!(
                    "{}: {}",
                    loc::t("NetworkSessionSent"),
                    network_total_text(net.session_tx, net.tx_bps.is_some())
                )),
                badge: None,
                series: up_series,
                accent: pal.widget_accent,
                id: None,
                selected: false,
            },
        ])];
        blocks.push(FlyoutBlock::Separator);
        blocks.append(&mut self.net_apps_blocks(is_dark));
        blocks.push(FlyoutBlock::Separator);
        blocks.push(FlyoutBlock::ButtonBar(vec![
            FlyoutButton::new(NETWORK_SETTINGS_ID, loc::t("NetworkSettings"), false)
                .with_glyph(0xE701),
        ]));
        FlyoutSpec {
            atmosphere: None,
            title: loc::t("NetworkUsageTitle"),
            subtitle: (!net.adapter_name.is_empty())
                .then(|| loc::t_fmt("NetworkAdapterLabel", &[&net.adapter_name])),
            width_dips: 420.0,
            blocks,
        }
    }

    /// Per-application section of the NetSpeed flyout (shown while its widget
    /// setting is on): the busiest apps while the network monitor runs,
    /// otherwise what it is doing or a way to retry the setup.
    pub(crate) fn net_apps_blocks(&self, is_dark: bool) -> Vec<FlyoutBlock> {
        let pal = design::palette(is_dark);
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
                        icon: row
                            .exe_path
                            .as_deref()
                            .and_then(crate::platform::icon_cache::process_flyout_icon),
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
}

/// CPU temperature at which its bar turns amber, then red. Desktop processors
/// run up to about 95 °C by design, so the warning starts well below that.
const CPU_TEMPERATURE_WARNING_C: u32 = 80;
const CPU_TEMPERATURE_CRITICAL_C: u32 = 90;

fn cpu_temperature_tone(celsius: u32) -> BarTone {
    if celsius >= CPU_TEMPERATURE_CRITICAL_C {
        BarTone::Usage
    } else if celsius >= CPU_TEMPERATURE_WARNING_C {
        BarTone::Accent
    } else {
        BarTone::Level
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
    crate::widgets::yt_studio_compact(n)
}

/// Whole-unit amount in the UI language's style: `30.903₺` in Turkish (symbol last,
/// no cents), `30.903 €` in other comma-decimal languages, `$30,903` otherwise.
fn yt_money(value: f64, currency: &str) -> String {
    let amount = yt_grouped(value.abs().round() as u64);
    let sign = if value < 0.0 { "-" } else { "" };
    let symbol = crate::widgets::finance::currency_symbol(currency);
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
    let local = unix + telemetry::local_utc_offset_secs();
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
    let now = telemetry::now_unix_secs();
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

#[cfg(test)]
mod cpu_temperature_tests {
    use super::*;

    #[test]
    fn the_cpu_temperature_bar_warns_at_80_and_alarms_at_90() {
        assert_eq!(cpu_temperature_tone(45), BarTone::Level);
        assert_eq!(cpu_temperature_tone(79), BarTone::Level);
        assert_eq!(cpu_temperature_tone(80), BarTone::Accent);
        assert_eq!(cpu_temperature_tone(89), BarTone::Accent);
        assert_eq!(cpu_temperature_tone(90), BarTone::Usage);
    }
}
