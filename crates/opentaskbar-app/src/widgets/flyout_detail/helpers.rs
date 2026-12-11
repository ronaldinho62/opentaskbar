// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::duration_suboptimal_units)]
use crate::widgets::*;

impl WidgetRuntime {
    /// Rebuilds a flyout spec from the *current* widget state. Called by the live flyout WM_TIMER
    /// update path (WS-7 `LiveEvent::Update`) so Clock / Stats / Focus / Countdown / Stopwatch /
    /// NetSpeed show live data instead of a frozen snapshot.
    pub fn live_spec(&mut self, id: &str, settings: &DockSettings, is_dark: bool) -> FlyoutSpec {
        if id.eq_ignore_ascii_case("calendar") {
            return crate::widgets::calendar::flyout(settings, is_dark);
        }
        if let Some(widget) = telemetry::DeveloperWidget::from_id(id) {
            return crate::widgets::developer::flyout(widget, settings);
        }
        if let Some(widget) = telemetry::FinanceWidget::from_id(id) {
            return crate::widgets::finance::flyout(widget, settings, is_dark);
        }
        if let Some(spec) = custom_widgets::flyout(id) {
            return spec;
        }
        if let Some(analytics) = telemetry::analytics_provider_meta(id) {
            return self.build_analytics_spec(analytics.id, settings, is_dark);
        }
        match id {
            "worldclock" => self.build_worldclock_spec(settings, is_dark),
            "prayer" => self.prayer_flyout(settings),
            "twitch" => self.twitch_flyout(settings),
            "social_youtube" => self.social_youtube_flyout(settings),
            "yt_studio" => self.yt_studio_flyout(settings),
            "obs" => crate::widgets::obs_widget::obs_flyout(),
            "releases" => crate::widgets::releases_widget::releases_flyout(settings, &[]).0,
            "markets" => {
                let snap = self.markets_snapshot();
                Self::markets_spec(&snap, self.active_market_symbol(settings), is_dark)
            }
            "privacy" => {
                self.refresh_privacy_now();
                self.privacy_flyout(is_dark)
            }
            "kick" => self.kick_flyout(settings, is_dark),
            "clock" => {
                self.tick_timers(settings);
                let info = telemetry::local_clock_info();
                Self::build_calendar_spec(
                    info.year,
                    info.month,
                    Some((info.year, info.month, info.day)),
                    flyout::CalendarView::Days,
                    self.reminders.book(),
                    None,
                    settings.clock_religious_days,
                    crate::widgets::civic_days::active_civic_day(
                        settings.clock_national_days,
                        settings.clock_world_days,
                    ),
                )
            }
            "stats" => {
                self.sample_stats(settings, Instant::now());
                // Keep the cached top-process list: live ticks used to reset it every second.
                self.build_stats_spec(settings, is_dark)
            }
            "focus" => {
                self.tick_timers(settings);
                focus_break::build_focus_flyout(&self.focus.snapshot(), is_dark)
            }
            "awake" => {
                self.tick_timers(settings);
                awake::build_awake_flyout(&self.awake.snapshot(settings, Instant::now()), is_dark)
            }
            "stopwatch" => {
                self.tick_timers(settings);
                self.build_stopwatch_spec()
            }
            "countdown" => {
                self.tick_timers(settings);
                self.build_countdown_spec()
            }
            "netspeed" => self.netspeed_flyout(settings, is_dark),
            "filedrop" => self.local_widget_store.lock().map_or_else(
                |_| FlyoutSpec {
                    atmosphere: None,
                    title: loc::t("WidgetFileDrop"),
                    subtitle: None,
                    width_dips: 320.0,
                    blocks: vec![FlyoutBlock::Note(loc::t("LocalWidgetDataError"))],
                },
                |store| {
                    local_widgets::file_drop_spec(
                        &store,
                        &local_widgets::FileDropView::default(),
                        is_dark,
                    )
                },
            ),
            "clipboardhistory" => self.local_widget_store.lock().map_or_else(
                |_| FlyoutSpec {
                    atmosphere: None,
                    title: loc::t("WidgetClipboard"),
                    subtitle: None,
                    width_dips: 440.0,
                    blocks: vec![FlyoutBlock::Note(loc::t("LocalWidgetDataError"))],
                },
                |store| {
                    local_widgets::clipboard_history_spec(
                        &store,
                        &local_widgets::ClipboardHistoryView::default(),
                        settings.clipboard_history_enabled(),
                        is_dark,
                    )
                },
            ),
            "uptime" => self.uptime_flyout(is_dark),
            "colorpicker" => {
                let colors = self
                    .colorpicker
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                colorpicker::build_colorpicker_flyout(&colors, is_dark)
            }
            _ => FlyoutSpec {
                atmosphere: None,
                title: String::new(),
                subtitle: None,
                width_dips: 280.0,
                blocks: vec![FlyoutBlock::Note(String::new())],
            },
        }
    }

    /// Applies 5-sample enter / 2-sample exit hysteresis to the GPU temperature badge so a single
    /// driver spike cannot flip the colour band.
    pub(crate) fn update_gpu_thermal(&mut self, temp_c: Option<u32>) -> u8 {
        let target = temp_c.map_or(0, thermal_band);
        if target == self.gpu_thermal_state {
            self.gpu_thermal_enter = 0;
            self.gpu_thermal_exit = 0;
            return self.gpu_thermal_state;
        }
        if target > self.gpu_thermal_state {
            self.gpu_thermal_exit = 0;
            self.gpu_thermal_enter = self.gpu_thermal_enter.saturating_add(1);
            if self.gpu_thermal_enter >= 5 {
                self.gpu_thermal_state = target;
                self.gpu_thermal_enter = 0;
            }
        } else {
            self.gpu_thermal_enter = 0;
            self.gpu_thermal_exit = self.gpu_thermal_exit.saturating_add(1);
            if self.gpu_thermal_exit >= 2 {
                self.gpu_thermal_state = target;
                self.gpu_thermal_exit = 0;
            }
        }
        self.gpu_thermal_state
    }

    /// Last successfully fetched full AI detail. The flyout never substitutes an empty default
    /// when a cached payload exists.
    pub fn ai_full_detail(&self, id: &str) -> Option<telemetry::AiFullDetail> {
        self.ai_full.lock().ok()?.get(id).and_then(|(at, detail)| {
            (at.elapsed() < Duration::from_secs(600)).then(|| detail.clone())
        })
    }

    /// Whether the automatic poll may fetch full detail again after an earlier failure.
    pub(crate) fn ai_full_retry_due(&self, id: &str) -> bool {
        self.ai_full_retry_at
            .lock()
            .is_ok_and(|retry_at| retry_at.get(id).is_none_or(|at| Instant::now() >= *at))
    }

    /// A click on the Claude widget renews an expired Claude Code sign-in in the background
    /// (one hidden, minimal Claude Code request) and then refetches the usage.
    pub(crate) fn renew_claude_session_on_click(&self, id: &str) {
        if telemetry::canonical_ai_provider_id(id) != Some("aiusage_claude")
            || telemetry::claude_session_renewing()
            || telemetry::claude_session_expired().is_none()
        {
            return;
        }
        let cache = Arc::clone(&self.ai_usage);
        let spawned = std::thread::Builder::new()
            .name("otb-claude-renew".to_owned())
            .spawn(move || {
                if telemetry::renew_claude_session() {
                    telemetry::refresh_ai_provider(&cache, "aiusage_claude", true);
                }
            });
        if spawned.is_err() {
            opentaskbar_core::log::warn("Claude sign-in renewal thread could not start");
        }
    }

    /// Fetches `ai_fetch_full` off the UI thread and writes the result into the shared cache.
    /// Concurrent refreshes for the same provider are coalesced.
    pub fn refresh_ai_full(&self, id: &'static str) {
        let claimed = match self.ai_full_in_flight.lock() {
            Ok(mut guard) => guard.insert(id.to_owned()),
            Err(_) => false,
        };
        if !claimed {
            return;
        }
        let cache = Arc::clone(&self.ai_full);
        let retry_at = Arc::clone(&self.ai_full_retry_at);
        let in_flight = Arc::clone(&self.ai_full_in_flight);
        let worker_in_flight = Arc::clone(&in_flight);
        // A Claude account scrolled away from mid-fetch must not get the new account's slot.
        let claude_account = (id == "aiusage_claude").then(telemetry::shown_claude_account_dir);
        let spawned = std::thread::Builder::new()
            .name(format!("otb-ai-full-{id}"))
            .spawn(move || {
                let detail = telemetry::ai_fetch_full(id);
                let moved_on = claude_account
                    .is_some_and(|account| account != telemetry::shown_claude_account_dir());
                if let Ok(mut guard) = retry_at.lock() {
                    if detail.error.is_none() && detail.retry_after_secs.is_none() {
                        guard.remove(id);
                    } else {
                        let delay = telemetry::ai_full_retry_delay(detail.retry_after_secs);
                        guard.insert(id.to_owned(), Instant::now() + delay);
                    }
                }
                if detail.error.is_none()
                    && !moved_on
                    && let Ok(mut guard) = cache.lock()
                {
                    guard.insert(id.to_owned(), (Instant::now(), detail));
                }
                if let Ok(mut guard) = worker_in_flight.lock() {
                    guard.remove(id);
                }
            })
            .is_ok();
        if !spawned && let Ok(mut guard) = in_flight.lock() {
            guard.remove(id);
        }
    }

    /// Builds flyout detail from the cache, falling back to a severity-only snapshot while the
    /// first full fetch is still in flight.
    pub(crate) fn ai_flyout_detail(
        &self,
        id: &str,
        snap: &telemetry::AiUsageSnapshot,
    ) -> ai_flyout::AiFullDetail {
        if let Some(full) = self.ai_full_detail(id) {
            return ai_flyout::from_telemetry(&full);
        }
        let peak = snap.windows.iter().map(|w| w.used).fold(0.0f32, f32::max);
        // Route through the same adapter as a fetched payload so severity and formatting
        // have a single source of truth.
        ai_flyout::from_telemetry(&telemetry::AiFullDetail {
            provider_id: id.to_owned(),
            used: peak,
            ..Default::default()
        })
    }
}
