// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(
    clippy::duration_suboptimal_units,
    clippy::redundant_closure_for_method_calls
)]
use crate::widgets::*;
use std::time::Instant;

/// `MessageBeep` type for the "Default Beep" system sound (`MB_OK`).
const VOLUME_FEEDBACK_BEEP: u32 = 0;

/// Sound to play when a volume slider is released, as the Windows volume flyout does:
/// the "Default Beep" at the new level, or nothing while the output is muted. The user's
/// sound scheme decides what (if anything) is heard.
#[must_use]
pub(crate) const fn volume_feedback_beep(muted: bool) -> Option<u32> {
    if muted {
        None
    } else {
        Some(VOLUME_FEEDBACK_BEEP)
    }
}

/// Plays [`volume_feedback_beep`] for the current output state.
fn play_volume_feedback() {
    let (_, muted) = get_audio_state();
    if let Some(kind) = volume_feedback_beep(muted) {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBeep(u_type: u32) -> i32;
        }
        // SAFETY: `MessageBeep` is a stateless, asynchronous Win32 sound call.
        unsafe {
            let _ = MessageBeep(kind);
        }
    }
}

#[cfg(test)]
#[test]
fn releasing_a_volume_slider_beeps_unless_the_output_is_muted() {
    // MB_OK = the "Default Beep" sound the Windows volume flyout plays.
    assert_eq!(volume_feedback_beep(false), Some(0));
    assert_eq!(volume_feedback_beep(true), None);
}

/// Flyout click ID of the first "Quick Theme" pill; pills run `BASE..BASE + 6`, one per
/// `crate::design::shell_style::featured_shell_presets()` entry (3 compact 2-wide rows).
const QUICK_THEME_TILE_BASE: u32 = 300;
/// Slider id of the Quick Settings master volume (also the opt-in wheel target).
const QUICK_SETTINGS_VOLUME_SLIDER_ID: u32 = 10;
/// Click id of the Quick Settings output-device header, which toggles the device picker.
const QUICK_SETTINGS_DEVICE_ID: u32 = 11;
/// Flyout click ID of the first output-device row in the Quick Settings picker.
const QUICK_OUTPUT_DEVICE_BASE: u32 = 500;
/// Most output devices the Quick Settings picker lists.
const QUICK_OUTPUT_DEVICE_ROWS: usize = 32;
/// Flyout click ID of the first keyboard-layout row in Quick Settings (one per installed layout;
/// `GetKeyboardLayoutList` is read into a 16-entry buffer, so ids stay below `BASE + 16`).
const QUICK_KEYBOARD_ROW_BASE: u32 = 400;
/// Flyout click ID of the first row in the Keyboard Layout widget flyout.
const KEYBOARD_ROW_BASE: u32 = 100;
/// How long a flyout row pick is shown as active before the live layout is read again; covers
/// the moment the target app needs to handle the posted `WM_INPUTLANGCHANGEREQUEST`.
const KEYBOARD_PICK_HOLD: std::time::Duration = std::time::Duration::from_secs(2);

impl WidgetRuntime {
    /// One selectable row per installed keyboard layout, the active one highlighted.
    fn keyboard_layout_rows(
        &self,
        layouts: &[(isize, String, String)],
        id_base: u32,
    ) -> Vec<FlyoutBlock> {
        let picked = self
            .keyboard_pick
            .filter(|(_, at)| at.elapsed() < KEYBOARD_PICK_HOLD)
            .map(|(hkl, _)| hkl);
        let active_hkl = picked.unwrap_or_else(|| active_keyboard_hkl(self.keyboard_target_hwnd));
        let active_code = active_keyboard_code();
        layouts
            .iter()
            .enumerate()
            .map(|(i, (hkl, code, display))| FlyoutBlock::BadgeRow {
                id: id_base + i as u32,
                code: code.clone(),
                title: display.clone(),
                active: if active_hkl != 0 {
                    *hkl == active_hkl
                } else {
                    code == &active_code
                },
            })
            .collect()
    }

    /// Switches the remembered foreground app (or the system default) to `layouts[index]`.
    fn activate_keyboard_layout_choice(
        &mut self,
        layouts: &[(isize, String, String)],
        index: usize,
    ) {
        let Some((hkl, code, _)) = layouts.get(index) else {
            return;
        };
        if let Some(target) = self.keyboard_target_hwnd {
            telemetry::activate_keyboard_layout_for(target, *hkl);
        } else {
            telemetry::activate_keyboard_layout(*hkl);
        }
        self.keyboard_override = Some((code.clone(), Instant::now()));
        self.keyboard_pick = Some((*hkl, Instant::now()));
    }

    pub fn open_widget_flyout(
        &mut self,
        id: &str,
        owner_hwnd: usize,
        is_dark: bool,
        anchor_x: i32,
        anchor_y: i32,
        settings: &mut DockSettings,
    ) -> bool {
        self.open_widget_flyout_on_edge(
            id,
            owner_hwnd,
            is_dark,
            anchor_x,
            anchor_y,
            flyout::FlyoutEdge::Bottom,
            settings,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_widget_flyout_on_edge(
        &mut self,
        id: &str,
        owner_hwnd: usize,
        is_dark: bool,
        anchor_x: i32,
        anchor_y: i32,
        edge: flyout::FlyoutEdge,
        settings: &mut DockSettings,
    ) -> bool {
        self.open_widget_flyout_with_chip_refresh(
            id,
            owner_hwnd,
            is_dark,
            anchor_x,
            anchor_y,
            edge,
            settings,
            &mut |_| {},
        )
    }

    /// Like [`Self::open_widget_flyout_on_edge`]; live flyouts whose values the
    /// dock chip also shows pass each fresh chip spec to `refresh_chip`, because
    /// the dock cannot repaint while its flyout runs.
    #[allow(clippy::too_many_arguments)]
    pub fn open_widget_flyout_with_chip_refresh(
        &mut self,
        id: &str,
        owner_hwnd: usize,
        is_dark: bool,
        anchor_x: i32,
        anchor_y: i32,
        edge: flyout::FlyoutEdge,
        settings: &mut DockSettings,
        refresh_chip: &mut dyn FnMut(&WidgetChipSpec),
    ) -> bool {
        // Media is flyout-free unless its opt-in player flyout is enabled.
        let has_flyout =
            widget_has_flyout(id) || (id == "media" && media_player_flyout_enabled(settings));
        if !has_flyout {
            return false;
        }
        let border = BorderStyle::from_widget_settings(is_dark, settings);
        let mut options = flyout::FlyoutOptions::default().with_edge(edge);
        if id == "quicksettings" && quick_settings_wheel_volume_enabled(settings) {
            options = options.with_wheel_slider(
                QUICK_SETTINGS_VOLUME_SLIDER_ID,
                QUICK_SETTINGS_WHEEL_STEP as f32 / 100.0,
            );
        }
        let show_primary = |spec: FlyoutSpec| {
            flyout::show_primary_with_options(
                owner_hwnd, is_dark, anchor_x, anchor_y, spec, border, options,
            )
        };
        macro_rules! show_live {
            ($wid:expr, $init:expr, $handler:expr) => {
                flyout::show_flyout_live_with_options(
                    $wid, owner_hwnd, is_dark, anchor_x, anchor_y, $init, border, options, $handler,
                )
            };
        }
        let toggle_app_mute = |idx: usize| {
            if let Some(session) = media_ext::list_app_sessions().get(idx) {
                let _ = media_ext::set_app_mute(&session.session_id, !session.muted);
            }
        };
        let set_app_vol = |idx: usize, ratio: f32| {
            if let Some(session) = media_ext::list_app_sessions().get(idx) {
                let _ =
                    media_ext::set_app_volume(&session.session_id, (ratio * 100.0).round() as u32);
            }
        };

        if let Some(widget) = telemetry::DeveloperWidget::from_id(id) {
            let spec = || crate::widgets::developer::flyout(widget, settings);
            show_live!(id, spec(), |_| LiveOutcome::Update(spec()));
            return false;
        }

        if custom_widgets::is_custom(id) {
            let init = custom_widgets::flyout(id).unwrap_or_else(|| FlyoutSpec {
                atmosphere: None,
                title: widget_name(id),
                subtitle: None,
                width_dips: 280.0,
                blocks: vec![FlyoutBlock::Note(loc::t("AiUsageStatusLoading"))],
            });
            show_live!(id, init.clone(), |ev| match ev {
                LiveEvent::Click(action_id) => {
                    custom_widgets::click_widget(id, action_id, settings);
                    LiveOutcome::Close
                }
                _ =>
                    LiveOutcome::Update(custom_widgets::flyout(id).unwrap_or_else(|| init.clone()),),
            });
            return false;
        }

        // Full `AiUsageWidget.BuildFlyout` — spend / breakdown / reset / plan chip /
        // severity dot / refresh. Full detail is read from the shared AI fetch cache.
        if let Some(ai) = telemetry::ai_provider_meta(id) {
            let snap = self
                .ai_usage
                .lock()
                .ok()
                .and_then(|g| g.providers.get(ai.id).cloned())
                .unwrap_or_default();
            // Kick off a full fetch when there is no cached payload yet; the returned flyout uses
            // the cache as soon as the background fetch lands (no `AiFullDetail::default()`).
            if self.ai_full_detail(ai.id).is_none() {
                self.refresh_ai_full(ai.id);
            }
            let detail = self.ai_flyout_detail(ai.id, &snap);
            let spec = ai_flyout::build_ai_flyout(ai.id, &snap, &detail, settings, is_dark);
            match show_primary(spec) {
                Some(1) => pins::launch(ai.dashboard_url.to_owned()),
                Some(2) => {
                    self.renew_claude_session_on_click(ai.id);
                    telemetry::refresh_ai_provider(&self.ai_usage, ai.id, true);
                }
                Some(3) => self.refresh_ai_full(ai.id),
                _ => {}
            }
        }

        match id {
            // System stats flyout: uptime, memory, GPU, charts and top processes (union).
            "stats" => {
                // Opening the flyout refreshes the top-process rows immediately and arms the
                // live handle so `stats_flyout_open` keeps the fast 5 s sweep while it is up
                // (the idle dock otherwise backs the background sweep off to 60 s).
                let live_handle = flyout::LiveUpdateHandle::new();
                if let Ok(mut slot) = self.stats_live_update.lock() {
                    *slot = Some(live_handle.clone());
                }
                flyout::set_next_live_update_handle(Some(live_handle));
                self.invalidate_top_processes();
                let init = self.build_stats_spec(settings, is_dark);
                show_live!("stats", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        pins::launch("taskmgr.exe".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(2) => {
                        pins::launch("perfmon.exe".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(STATS_SYSTEM_INFO_ID) => {
                        self.system_info_open = !self.system_info_open;
                        if self.system_info_open && self.system_info.is_none() {
                            self.system_info = Some(system_info::SystemInfo::read());
                        }
                        LiveOutcome::Update(self.build_stats_spec(settings, is_dark))
                    }
                    LiveEvent::Click(3) => {
                        self.sample_stats(settings, Instant::now());
                        self.invalidate_top_processes();
                        LiveOutcome::Update(self.build_stats_spec(settings, is_dark))
                    }
                    // WM_TIMER-driven LiveEvent::Update (WS-7) refreshes live values.
                    _ => {
                        let spec = self.live_spec("stats", settings, is_dark);
                        refresh_chip(&self.chip_spec("stats", settings, is_dark));
                        LiveOutcome::Update(spec)
                    }
                });
            }
            "prayer" => {
                let handle = flyout::LiveUpdateHandle::new();
                if let Ok(mut slot) = self.prayer_live_update.lock() {
                    *slot = Some(handle.clone());
                }
                flyout::set_next_live_update_handle(Some(handle));
                let init = self.prayer_flyout(settings);
                show_live!("prayer", init, |ev| match ev {
                    LiveEvent::Click(2) => {
                        crate::dock::spawn_settings_for_widget("prayer");
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(1) => {
                        self.request_prayer_manual_refresh(settings);
                        LiveOutcome::Update(self.prayer_flyout(settings))
                    }
                    _ => LiveOutcome::Update(self.prayer_flyout(settings)),
                });
                if let Ok(mut slot) = self.prayer_live_update.lock() {
                    *slot = None;
                }
            }
            sticky_notes::WIDGET_ID => {
                let mut panel = sticky_notes::NotesPanel::default();
                let init = panel.spec(self.sticky_notes.book(), is_dark);
                show_live!(sticky_notes::WIDGET_ID, init, |ev| {
                    match ev {
                        LiveEvent::Click(id) => panel.click(id, &mut self.sticky_notes),
                        LiveEvent::TextCommit { text, .. } => {
                            panel.commit(&text, &mut self.sticky_notes);
                        }
                        LiveEvent::Reorder { group, from, to } => {
                            panel.reorder(group, from, to, &mut self.sticky_notes);
                        }
                        _ => {}
                    }
                    LiveOutcome::Update(panel.spec(self.sticky_notes.book(), is_dark))
                });
            }
            // Exact `ClockWidget.BuildCalendar` (live interactive month/year nav & day selection)
            "clock" => {
                let info = telemetry::local_clock_info();
                let (mut shown_y, mut shown_m) = (info.year, info.month);
                let mut selected: Option<(i32, u32, u32)> = None;
                let mut panel = reminders::ReminderPanel::default();
                let init =
                    self.calendar_spec(shown_y, shown_m, selected, &panel, settings, is_dark);
                show_live!("clock", init, |ev| {
                    match ev {
                        LiveEvent::Click(11) => {
                            pins::launch("ms-settings:dateandtime".to_owned());
                            return LiveOutcome::Close;
                        }
                        LiveEvent::Click(btn @ (1..=5 | 10 | 100..=141)) => match btn {
                            1 => shown_y = (shown_y - 1).max(1970),
                            2 if shown_m == 1 => {
                                shown_m = 12;
                                shown_y = (shown_y - 1).max(1970);
                            }
                            2 => shown_m -= 1,
                            3 | 10 => {
                                let now = telemetry::local_clock_info();
                                shown_y = now.year;
                                shown_m = now.month;
                                selected = Some((now.year, now.month, now.day));
                                panel.reset();
                            }
                            4 if shown_m == 12 => {
                                shown_m = 1;
                                shown_y = (shown_y + 1).min(2100);
                            }
                            4 => shown_m += 1,
                            5 => shown_y = (shown_y + 1).min(2100),
                            cell_id => {
                                let picked = Self::calendar_cell_date(
                                    shown_y,
                                    shown_m,
                                    (cell_id - 100) as i32,
                                    telemetry::first_day_of_week(),
                                );
                                selected = Some(picked);
                                shown_y = picked.0;
                                shown_m = picked.1;
                                panel.reset();
                            }
                        },
                        LiveEvent::Click(id) if reminders::owns(id) => {
                            if let Some(day) = selected {
                                let (now, _) = reminders::LocalMoment::now();
                                panel.click(id, day, &mut self.reminders, now);
                            }
                        }
                        LiveEvent::TextCommit { id, text } => panel.commit(id, &text),
                        // Live tick: the header clock moves and a reminder may come due.
                        // The dock's own seconds timer waits while this flyout runs, so
                        // the dock clock is repainted from here.
                        _ => {
                            self.tick_timers(settings);
                            self.show_due_reminders(settings);
                            refresh_chip(&self.chip_spec("clock", settings, is_dark));
                        }
                    }
                    LiveOutcome::Update(
                        self.calendar_spec(shown_y, shown_m, selected, &panel, settings, is_dark),
                    )
                });
            }
            // Exact `AudioWidget.PopulateFlyout` (live interactive Output + Input mixer!)
            "audio" => {
                let mut picker = None;
                let init = self.build_audio_mixer_spec();
                show_live!("audio", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        toggle_audio_mute();
                        (self.audio_vol, self.audio_muted) = get_audio_state();
                        LiveOutcome::Update(self.build_audio_mixer_spec_with_picker(picker))
                    }
                    LiveEvent::Slider { id: 2, ratio } => {
                        set_audio_volume((ratio * 100.0).round() as u32);
                        (self.audio_vol, self.audio_muted) = get_audio_state();
                        LiveOutcome::Update(self.build_audio_mixer_spec_with_picker(picker))
                    }
                    LiveEvent::SliderEnd { id: 2 } => {
                        play_volume_feedback();
                        LiveOutcome::Update(self.build_audio_mixer_spec_with_picker(picker))
                    }
                    LiveEvent::Click(3) => {
                        telemetry::toggle_mic_mute();
                        LiveOutcome::Update(self.build_audio_mixer_spec_with_picker(picker))
                    }
                    LiveEvent::Slider { id: 4, ratio } => {
                        telemetry::set_mic_volume((ratio * 100.0).round() as u32);
                        LiveOutcome::Update(self.build_audio_mixer_spec_with_picker(picker))
                    }
                    LiveEvent::Click(id @ (6 | 7)) => {
                        let input = id == 7;
                        picker = if picker == Some(input) {
                            None
                        } else {
                            Some(input)
                        };
                        LiveOutcome::Update(self.build_audio_mixer_spec_with_picker(picker))
                    }
                    LiveEvent::Click(5) => {
                        pins::launch("ms-settings:sound".to_owned());
                        LiveOutcome::Close
                    }
                    // Per-app mixers from WS-G diagnostics (ids 100..199).
                    LiveEvent::Click(id) if (100..200).contains(&id) && id % 2 == 0 => {
                        toggle_app_mute(((id - 100) / 2) as usize);
                        LiveOutcome::Update(self.build_audio_mixer_spec_with_picker(picker))
                    }
                    LiveEvent::Slider { id, ratio } if (101..200).contains(&id) && id % 2 == 1 => {
                        set_app_vol(((id - 101) / 2) as usize, ratio);
                        LiveOutcome::Update(self.build_audio_mixer_spec_with_picker(picker))
                    }
                    // C4 `platform::core_audio::set_default_device` — output (200..=299) & input (300..=399).
                    LiveEvent::Click(id @ 200..=399) => {
                        let (devices, base) = if id < 300 {
                            (audio_output_devices(), 200)
                        } else {
                            (audio_input_devices(), 300)
                        };
                        if let Some((device_id, _)) = devices.get((id - base) as usize) {
                            crate::platform::core_audio::set_default_device(device_id);
                        }
                        picker = None;
                        LiveOutcome::Update(self.build_audio_mixer_spec_with_picker(picker))
                    }
                    _ => LiveOutcome::Close,
                });
                (self.audio_vol, self.audio_muted) = get_audio_state();
            }
            // Exact `WeatherWidget.BuildFlyoutContent`
            "weather" => {
                let snap = self.weather.lock().map(|g| g.clone()).unwrap_or_default();
                let spec = Self::weather_spec(&snap, settings, is_dark);
                if show_primary(spec) == Some(1) {
                    telemetry::refresh_weather(&self.weather, &settings.weather_city, true);
                    self.weather_retry_at =
                        Some(Instant::now() + std::time::Duration::from_secs(30 * 60));
                }
            }
            // `NetSpeedWidget`: live throughput, per-app list and the speed test.
            "netspeed" => {
                let per_app = setting_bool(settings, NET_SPEED_PER_APP_SETTING, false);
                // The speed-test section starts folded each time the flyout opens.
                let panel = std::cell::Cell::new(speedtest::SpeedTestPanel::default());
                // A test asked for while an automatic choice still ranks the servers
                // starts as soon as they are ranked.
                let waiting = std::cell::Cell::new(false);
                let choice = |cfg: &DockSettings| {
                    speedtest::SpeedTestChoice::from_setting(
                        setting_value(cfg, NET_SPEED_TEST_SERVER_SETTING).as_ref(),
                    )
                };
                let build = |runtime: &Self, cfg: &DockSettings| {
                    runtime.netspeed_flyout(cfg, is_dark, panel.get(), waiting.get())
                };
                let start = |runtime: &mut Self, cfg: &DockSettings| {
                    if let Some(server) = choice(cfg).resolve(&runtime.speedtest_servers) {
                        waiting.set(false);
                        runtime.speedtest.start(server);
                    } else {
                        runtime.speedtest_servers.request();
                        waiting.set(true);
                    }
                };
                // Rank the servers right away so the section names the server
                // and its ping without being opened first.
                self.speedtest_servers.request();
                let init = build(self, settings);
                show_live!("netspeed", init, |ev| match ev {
                    LiveEvent::Click(
                        speedtest::SPEEDTEST_START_ID | speedtest::SPEEDTEST_RUN_AGAIN_ID,
                    ) => {
                        start(self, settings);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(speedtest::SPEEDTEST_CANCEL_ID) => {
                        waiting.set(false);
                        self.speedtest.cancel();
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(speedtest::SPEEDTEST_SECTION_ID) => {
                        let mut next = panel.get();
                        next.open = !next.open;
                        panel.set(next);
                        // Rank the servers early so the section names the one picked.
                        if choice(settings) == speedtest::SpeedTestChoice::Auto {
                            self.speedtest_servers.request();
                        }
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(speedtest::SPEEDTEST_DETAILS_ID) => {
                        let mut next = panel.get();
                        next.details_open = !next.details_open;
                        panel.set(next);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(NETWORK_SETTINGS_ID) => {
                        pins::launch("ms-settings:network".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(id @ (NET_APPS_NOW_ID | NET_APPS_LAST_HOUR_ID)) => {
                        self.net_monitor.set_window(if id == NET_APPS_NOW_ID {
                            telemetry::TrafficWindow::Now
                        } else {
                            telemetry::TrafficWindow::LastHour
                        });
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(NET_APPS_ENABLE_ID) => {
                        self.net_monitor.enable(Instant::now());
                        LiveOutcome::Update(build(self, settings))
                    }
                    _ => {
                        let now = Instant::now();
                        // The widget tick waits while this flyout is open.
                        self.sample_net_speed();
                        self.speedtest.poll();
                        if self.speedtest_servers.poll() && waiting.get() {
                            start(self, settings);
                        }
                        if per_app {
                            self.net_monitor.poll(now);
                        }
                        refresh_chip(&self.chip_spec("netspeed", settings, is_dark));
                        LiveOutcome::Update(build(self, settings))
                    }
                });
                return Self::flyout_settings_changed("netspeed", false);
            }
            // `BluetoothBatteryWidget.PopulateHoverFlyoutPanel` + device management.
            "bluetoothbattery" => {
                // WS-1: only a real live-event click/commit may request a settings save.
                // Hover-generated flyouts must leave this `false`.
                let mut settings_changed = false;
                // Selection, rename and hide bind to the stable physical device id: a list
                // that re-sorts between clicks never retargets the action to another device.
                let mut selected_id: Option<String> = None;
                let mut feedback: Option<String> = None;
                // Snapshot of rendered ActionRow ids (100 + idx) so a background re-sort
                // between render and click still resolves the exact row the user clicked.
                let rendered_row_ids: std::cell::RefCell<Vec<String>> =
                    std::cell::RefCell::new(Vec::new());
                let visible = |cfg: &DockSettings| -> Vec<BluetoothBatteryDevice> {
                    let ignored = setting_string_list(cfg, "IgnoredWirelessDevices");
                    self.bt_battery
                        .lock()
                        .map(|g| {
                            g.devices
                                .iter()
                                .filter(|d| !bt_is_ignored(&ignored, d))
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let selected_device = |cfg: &DockSettings, id: Option<&str>| {
                    let devices = visible(cfg);
                    id.and_then(|id| devices.iter().find(|d| d.id == id).cloned())
                        .or_else(|| devices.first().cloned())
                };
                // Aliases are keyed by device id (legacy name keys are still honoured).
                let alias_for = |cfg: &DockSettings, d: &BluetoothBatteryDevice| -> String {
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
                let prefill_for = |cfg: &DockSettings, id: Option<&str>| -> String {
                    selected_device(cfg, id)
                        .map(|d| alias_for(cfg, &d))
                        .unwrap_or_default()
                };
                let build = |cfg: &DockSettings,
                             selected: Option<&str>,
                             rename_value: String,
                             feedback: Option<&str>| {
                    let devices = visible(cfg);
                    *rendered_row_ids.borrow_mut() = devices.iter().map(|d| d.id.clone()).collect();
                    self.build_bluetooth_battery_spec(
                        cfg,
                        &devices,
                        selected,
                        rename_value,
                        feedback,
                        is_dark,
                    )
                };
                let init = build(settings, None, prefill_for(settings, None), None);
                let live_handle = flyout::LiveUpdateHandle::new();
                if let Ok(mut slot) = self.wb_live_update.lock() {
                    *slot = Some(live_handle.clone());
                }
                flyout::set_next_live_update_handle(Some(live_handle.clone()));
                show_live!("bluetoothbattery", init, |ev| match ev {
                    // Per-device kind cycle button (Auto / Mouse / Headset) persisted in
                    // `WirelessBatteryKindOverrides`, also selecting the row for rename/hide.
                    LiveEvent::Click(id @ 200..=299) => {
                        let idx = (id - 200) as usize;
                        let clicked_id = rendered_row_ids.borrow().get(idx).cloned();
                        if let Some(target_id) = clicked_id
                            && let Some(d) =
                                visible(settings).into_iter().find(|d| d.id == target_id)
                        {
                            let overrides = telemetry::parse_bluetooth_kind_overrides(
                                setting_value(settings, "WirelessBatteryKindOverrides").as_ref(),
                            );
                            let current = telemetry::lookup_bluetooth_kind_override(&d, &overrides);
                            let next = telemetry::next_bluetooth_kind_override(current);
                            let mut map: serde_json::Map<String, serde_json::Value> = overrides
                                .into_iter()
                                .map(|(k, v)| {
                                    (
                                        k,
                                        serde_json::json!(
                                            telemetry::bluetooth_kind_override_token(v)
                                        ),
                                    )
                                })
                                .collect();
                            let id_lower = d.id.trim().to_ascii_lowercase();
                            let name_lower = d.name.trim().to_ascii_lowercase();
                            map.remove(&name_lower);
                            if let Some(canon) = telemetry::canonical_bt_id(&d.id) {
                                map.remove(&canon.to_ascii_lowercase());
                            }
                            if let Some(kind) = next {
                                map.insert(
                                    id_lower,
                                    serde_json::json!(telemetry::bluetooth_kind_override_token(
                                        kind
                                    )),
                                );
                            } else {
                                map.remove(&id_lower);
                            }
                            set_setting(
                                settings,
                                "WirelessBatteryKindOverrides",
                                serde_json::Value::Object(map),
                            );
                            settings_changed = true;
                            selected_id = Some(d.id.clone());
                            feedback = None;
                            LiveOutcome::Update(build(
                                settings,
                                selected_id.as_deref(),
                                alias_for(settings, &d),
                                feedback.as_deref(),
                            ))
                        } else {
                            LiveOutcome::Update(build(
                                settings,
                                selected_id.as_deref(),
                                prefill_for(settings, selected_id.as_deref()),
                                feedback.as_deref(),
                            ))
                        }
                    }
                    // Device row selection: resolve via the rendered row snapshot so live
                    // re-sorts never select the wrong device or abruptly close the flyout.
                    LiveEvent::Click(id @ 100..=199) => {
                        let idx = (id - 100) as usize;
                        let clicked_id = rendered_row_ids.borrow().get(idx).cloned();
                        if let Some(target_id) = clicked_id
                            && let Some(d) =
                                visible(settings).into_iter().find(|d| d.id == target_id)
                        {
                            selected_id = Some(d.id.clone());
                            feedback = None;
                            LiveOutcome::Update(build(
                                settings,
                                selected_id.as_deref(),
                                alias_for(settings, &d),
                                feedback.as_deref(),
                            ))
                        } else {
                            LiveOutcome::Update(build(
                                settings,
                                selected_id.as_deref(),
                                prefill_for(settings, selected_id.as_deref()),
                                feedback.as_deref(),
                            ))
                        }
                    }
                    LiveEvent::Click(1) => {
                        // Forced: bypasses the poll-interval reuse; queued if a poll is running.
                        // Listen-only devices are still refreshed passively by the provider.
                        self.refresh_bluetooth_devices_forced(settings);
                        feedback = Some(loc::t("WirelessBatteryRefresh"));
                        LiveOutcome::Update(build(
                            settings,
                            selected_id.as_deref(),
                            prefill_for(settings, selected_id.as_deref()),
                            feedback.as_deref(),
                        ))
                    }
                    LiveEvent::Click(2) => {
                        // Hide the *selected* device by its stable id (not the first row and
                        // not every device that happens to share its name).
                        if let Some(d) = selected_device(settings, selected_id.as_deref()) {
                            let mut list = setting_string_list(settings, "IgnoredWirelessDevices");
                            if !list.iter().any(|n| n.eq_ignore_ascii_case(&d.id)) {
                                list.push(d.id.clone());
                                set_setting(
                                    settings,
                                    "IgnoredWirelessDevices",
                                    serde_json::json!(list),
                                );
                                settings_changed = true;
                            }
                            selected_id = None;
                        }
                        LiveOutcome::Update(build(
                            settings,
                            selected_id.as_deref(),
                            prefill_for(settings, selected_id.as_deref()),
                            feedback.as_deref(),
                        ))
                    }
                    LiveEvent::Click(3) => {
                        set_setting(settings, "IgnoredWirelessDevices", serde_json::json!([]));
                        settings_changed = true;
                        selected_id = None;
                        LiveOutcome::Update(build(
                            settings,
                            None,
                            prefill_for(settings, None),
                            feedback.as_deref(),
                        ))
                    }
                    LiveEvent::Click(4) => {
                        const STEPS: [i64; 5] = [15, 30, 60, 120, 300];
                        let cur = setting_i64(settings, "WirelessBatteryPollSeconds", 60);
                        let next = STEPS
                            .iter()
                            .find(|&&s| s > cur)
                            .copied()
                            .unwrap_or(STEPS[0]);
                        set_setting(
                            settings,
                            "WirelessBatteryPollSeconds",
                            serde_json::json!(next),
                        );
                        settings_changed = true;
                        LiveOutcome::Update(build(
                            settings,
                            selected_id.as_deref(),
                            prefill_for(settings, selected_id.as_deref()),
                            feedback.as_deref(),
                        ))
                    }
                    LiveEvent::Click(5) => {
                        // reference cycles 0 / 10 / 20 / 30 percent (0 disables the low alert).
                        let cur = setting_i64(settings, "WirelessBatteryLowThreshold", 20);
                        set_setting(
                            settings,
                            "WirelessBatteryLowThreshold",
                            serde_json::json!(bt_next_threshold(cur)),
                        );
                        settings_changed = true;
                        LiveOutcome::Update(build(
                            settings,
                            selected_id.as_deref(),
                            prefill_for(settings, selected_id.as_deref()),
                            feedback.as_deref(),
                        ))
                    }
                    LiveEvent::Click(6) => {
                        let diag = self
                            .bt_battery
                            .lock()
                            .map(|g| {
                                g.devices
                                    .iter()
                                    .map(|d| {
                                        format!(
                                            "{}|{}|{}%|{}|{}|{}",
                                            d.name,
                                            d.id,
                                            d.percent,
                                            d.source_label,
                                            if d.charging {
                                                "charging"
                                            } else {
                                                "discharging"
                                            },
                                            if d.is_live() { "live" } else { "cached" }
                                        )
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .unwrap_or_default();
                        copy_to_clipboard(&diag);
                        // Visible feedback instead of a silent clipboard write.
                        feedback = Some(loc::t("WirelessBatteryDiagnosticsCopied"));
                        LiveOutcome::Update(build(
                            settings,
                            selected_id.as_deref(),
                            prefill_for(settings, selected_id.as_deref()),
                            feedback.as_deref(),
                        ))
                    }
                    LiveEvent::Click(7) => {
                        let next = !setting_bool(settings, "WirelessBatteryListenOnly", false);
                        set_setting(
                            settings,
                            "WirelessBatteryListenOnly",
                            serde_json::json!(next),
                        );
                        settings_changed = true;
                        self.refresh_bluetooth_devices_forced(settings);
                        LiveOutcome::Update(build(
                            settings,
                            selected_id.as_deref(),
                            prefill_for(settings, selected_id.as_deref()),
                            feedback.as_deref(),
                        ))
                    }
                    LiveEvent::Click(8) => {
                        pins::launch("ms-settings:bluetooth".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::TextCommit { id: 50, text } => {
                        if (1..=64).contains(&text.len())
                            && let Some(d) = selected_device(settings, selected_id.as_deref())
                        {
                            let mut map = setting_value(settings, "WirelessDeviceAliases")
                                .and_then(|v| v.as_object().cloned())
                                .unwrap_or_default();
                            // Re-key a legacy name alias onto the stable id.
                            map.remove(&d.name);
                            map.insert(d.id.clone(), serde_json::json!(text));
                            set_setting(settings, "WirelessDeviceAliases", serde_json::json!(map));
                            settings_changed = true;
                            selected_id = Some(d.id.clone());
                        }
                        LiveOutcome::Update(build(
                            settings,
                            selected_id.as_deref(),
                            text,
                            feedback.as_deref(),
                        ))
                    }
                    LiveEvent::Update => {
                        let still_loading = self.bt_battery.lock().is_ok_and(|g| g.loading);
                        if !still_loading
                            && feedback.as_deref()
                                == Some(loc::t("WirelessBatteryRefresh").as_str())
                        {
                            feedback = None;
                        }
                        LiveOutcome::Update(build(
                            settings,
                            selected_id.as_deref(),
                            prefill_for(settings, selected_id.as_deref()),
                            feedback.as_deref(),
                        ))
                    }
                    _ => LiveOutcome::Close,
                });
                live_handle.detach();
                if let Ok(mut slot) = self.wb_live_update.lock() {
                    *slot = None;
                }
                // WS-1: no unconditional `true` — a hover-opened flyout must not
                // trigger settings save + live reload on the hook-owning UI thread.
                return Self::flyout_settings_changed("bluetoothbattery", settings_changed);
            }
            // `StorageWidget` expanded drives flyout (DriveType.Fixed && IsReady).
            "storage" => {
                let drives = self.poll_snapshot.fixed_drives();
                let mut blocks: Vec<FlyoutBlock> = drives
                    .iter()
                    .take(6)
                    .map(|d| {
                        let used = (d.total_gb - d.free_gb).max(0.0);
                        FlyoutBlock::ProgressBar {
                            label: format!("{}:", d.letter),
                            value_text: d.format_capacity_pair(),
                            ratio: (used / d.total_gb.max(1.0)) as f32,
                            tone: BarTone::Usage,
                        }
                    })
                    .collect();
                if drives.len() > 6 {
                    blocks.push(FlyoutBlock::Note(format!("+{}", drives.len() - 6)));
                }
                if blocks.is_empty() {
                    blocks.push(FlyoutBlock::Note(loc::t("StorageNoFixedDrives")));
                }
                blocks.push(FlyoutBlock::Separator);
                blocks.push(FlyoutBlock::ButtonBar(vec![(
                    1,
                    loc::t("OpenFileExplorer"),
                    false,
                )]));
                let spec = FlyoutSpec {
                    atmosphere: None,
                    title: loc::t("WidgetStorage"),
                    subtitle: None,
                    width_dips: 286.0,
                    blocks,
                };
                if show_primary(spec) == Some(1) {
                    pins::launch("explorer.exe".to_owned());
                }
            }
            // Exact `KeyboardLayoutWidget.BuildFlyoutContent` (`BadgeRow` with code pill + full name)
            "keyboard" => {
                let layouts = telemetry::installed_keyboard_layouts();
                let spec = FlyoutSpec {
                    atmosphere: None,
                    title: loc::t("WidgetKeyboardLayout"),
                    subtitle: None,
                    width_dips: 268.0,
                    blocks: self.keyboard_layout_rows(&layouts, KEYBOARD_ROW_BASE),
                };
                if let Some(act) = show_primary(spec)
                    && act >= KEYBOARD_ROW_BASE
                {
                    self.activate_keyboard_layout_choice(
                        &layouts,
                        (act - KEYBOARD_ROW_BASE) as usize,
                    );
                }
            }
            "dayprogress" => {
                let spec = Self::build_day_progress_spec();
                let _ = show_primary(spec);
            }
            // `FocusWidget.BuildFocusFlyout` — Break phase + session number + pulse.
            "focus" => {
                self.tick_timers(settings);
                self.focus.with_mut(|s| s.sync_from_settings(settings));
                self.sync_focus_mirrors();
                let build = |runtime: &Self| {
                    focus_break::build_focus_flyout(&runtime.focus.snapshot(), is_dark)
                };
                let init = build(self);
                show_live!("focus", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        self.tick_timers(settings);
                        self.focus.with_mut(|s| s.toggle());
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::Click(2) => {
                        self.tick_timers(settings);
                        self.focus.with_mut(|s| s.reset());
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::Click(4) => {
                        self.tick_timers(settings);
                        let event = self.focus.with_mut(|s| {
                            s.skip_phase();
                            FocusEvent::PhaseEnded(s.phase)
                        });
                        if matches!(event, Some(FocusEvent::PhaseEnded(_))) {
                            play_break_chime();
                        }
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::Click(mins @ (15 | 25 | 50)) => {
                        self.tick_timers(settings);
                        self.focus
                            .with_mut(|s| s.set_focus_minutes(u64::from(mins)));
                        self.sync_focus_mirrors();
                        LiveOutcome::Update(build(self))
                    }
                    LiveEvent::Update => {
                        self.tick_timers(settings);
                        LiveOutcome::Update(build(self))
                    }
                    _ => LiveOutcome::Update(build(self)),
                });
            }
            // Exact `TimedWidgetPanel.xaml` Stopwatch (live Lap / Start / Pause / Reset)
            "stopwatch" => {
                self.tick_timers(settings);
                let init = self.build_stopwatch_spec();
                show_live!("stopwatch", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        self.tick_timers(settings);
                        self.stopwatch_running = !self.stopwatch_running;
                        LiveOutcome::Update(self.build_stopwatch_spec())
                    }
                    LiveEvent::Click(2) => {
                        self.tick_timers(settings);
                        self.stopwatch_running = false;
                        self.stopwatch_secs = 0;
                        self.stopwatch_cs = 0;
                        self.stopwatch_debt_secs = 0.0;
                        self.stopwatch_laps.clear();
                        LiveOutcome::Update(self.build_stopwatch_spec())
                    }
                    LiveEvent::Click(3) => {
                        self.tick_timers(settings);
                        self.stopwatch_laps
                            .push((self.stopwatch_secs, self.stopwatch_cs));
                        LiveOutcome::Update(self.build_stopwatch_spec())
                    }
                    LiveEvent::Update => {
                        self.tick_timers(settings);
                        LiveOutcome::Update(self.live_spec("stopwatch", settings, is_dark))
                    }
                    _ => LiveOutcome::Update(self.live_spec("stopwatch", settings, is_dark)),
                });
            }
            // Exact `TimedWidgetPanel.xaml` Countdown (live 5/10/15/30 presets + Start/Pause/Reset)
            "countdown" => {
                self.tick_timers(settings);
                let init = self.build_countdown_spec();
                show_live!("countdown", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        self.tick_timers(settings);
                        if self.countdown_remaining_secs == 0 {
                            self.countdown_remaining_secs = self.countdown_total_secs;
                        }
                        self.countdown_running = !self.countdown_running;
                        LiveOutcome::Update(self.build_countdown_spec())
                    }
                    LiveEvent::Click(2) => {
                        self.tick_timers(settings);
                        self.countdown_running = false;
                        self.countdown_remaining_secs = self.countdown_total_secs;
                        LiveOutcome::Update(self.build_countdown_spec())
                    }
                    LiveEvent::Click(mins @ (5 | 10 | 15 | 30)) => {
                        self.tick_timers(settings);
                        self.countdown_total_secs = u64::from(mins) * 60;
                        self.countdown_remaining_secs = self.countdown_total_secs;
                        self.countdown_running = false;
                        LiveOutcome::Update(self.build_countdown_spec())
                    }
                    // C2 TextCommit — custom duration with 1-1440 minute validation.
                    LiveEvent::TextCommit { id: 50, text } => {
                        self.tick_timers(settings);
                        if let Ok(mins) = text.trim().parse::<u64>()
                            && (1..=1440).contains(&mins)
                        {
                            self.countdown_total_secs = mins * 60;
                            self.countdown_remaining_secs = self.countdown_total_secs;
                            self.countdown_running = false;
                        }
                        LiveOutcome::Update(self.build_countdown_spec())
                    }
                    LiveEvent::Update => {
                        self.tick_timers(settings);
                        LiveOutcome::Update(self.live_spec("countdown", settings, is_dark))
                    }
                    _ => LiveOutcome::Update(self.live_spec("countdown", settings, is_dark)),
                });
            }
            // `MediaWidget` live flyout: multi-session SMTC switcher + seek anchor + per-app mixer + N6 lyrics.
            "media" => {
                let mut settings_changed = false;
                let rendered_smtc_ids: std::cell::RefCell<Vec<String>> =
                    std::cell::RefCell::new(Vec::new());
                telemetry::refresh_media_session(&self.media_session, true);
                let build = |runtime: &mut Self, cfg: &DockSettings| {
                    let snap = runtime.media_snapshot();
                    let details =
                        media_ext::get_details(&snap, runtime.audio_vol, runtime.audio_muted);
                    let sessions = media_ext::list_app_sessions();
                    let mut spec = media_ext::build_media_flyout(&details, &sessions, cfg);
                    // Multi-session SMTC switcher when 2+ media players are active/paused.
                    let smtc_sessions = snap.active_sessions.clone();
                    *rendered_smtc_ids.borrow_mut() = smtc_sessions
                        .iter()
                        .take(6)
                        .map(|s| s.source_app_id.clone())
                        .collect();
                    if smtc_sessions.len() >= 2 {
                        let pal = design::palette(is_dark);
                        let mut session_blocks = Vec::with_capacity(smtc_sessions.len().min(6) + 2);
                        session_blocks.push(FlyoutBlock::Separator);
                        session_blocks.push(FlyoutBlock::StatRow {
                            label: loc::t("MediaSwitchSource"),
                            value: smtc_sessions.len().to_string(),
                        });
                        for (idx, s) in smtc_sessions.iter().take(6).enumerate() {
                            let is_active =
                                s.source_app_id.eq_ignore_ascii_case(&snap.source_app_id);
                            let track_line = if s.artist.trim().is_empty() {
                                s.title.clone()
                            } else {
                                format!("{} — {}", s.title, s.artist)
                            };
                            let status = if s.playing {
                                loc::t("MediaPlay")
                            } else {
                                loc::t("FocusPause")
                            };
                            session_blocks.push(FlyoutBlock::GlyphActionRow {
                                id: 200 + idx as u32,
                                glyph: if s.playing { 0xE768 } else { 0xE769 },
                                glyph_color: if is_active {
                                    pal.accent
                                } else {
                                    pal.text_secondary
                                },
                                title: s.app_name.clone(),
                                subtitle: Some(track_line),
                                badge: Some(if is_active { loc::t("Active") } else { status }),
                            });
                        }
                        // Insert directly after transport controls (before volume separator)
                        // so active players are immediately visible without scrolling.
                        let insert_at = spec
                            .blocks
                            .iter()
                            .position(|b| matches!(b, FlyoutBlock::Separator))
                            .unwrap_or(spec.blocks.len());
                        spec.blocks.splice(insert_at..insert_at, session_blocks);
                    }
                    if cfg.media_lyrics_enabled() && !snap.title.trim().is_empty() {
                        let pos_ms = if runtime.media_timeline.duration() > 0.0 {
                            (runtime.media_timeline.position_at(runtime.now_secs()) * 1000.0)
                                .round()
                                .max(0.0) as u64
                        } else {
                            snap.position_secs.saturating_mul(1000)
                        };
                        let dur = (snap.duration_secs > 0).then_some(snap.duration_secs);
                        let cache = runtime
                            .lyrics
                            .get_or_insert_with(|| Box::new(lyrics::LyricsCache::new()));
                        if let Some(synced) =
                            cache.poll_for_track(true, &snap.title, &snap.artist, dur)
                        {
                            let window = synced.window_around(pos_ms, 1, 1);
                            if !window.is_empty() {
                                let pal = design::palette(is_dark);
                                spec.blocks.push(FlyoutBlock::Separator);
                                for (line_idx, line, is_current) in window {
                                    spec.blocks.push(FlyoutBlock::GlyphActionRow {
                                        id: 1000 + line_idx as u32,
                                        glyph: if is_current { 0xE768 } else { 0xE8D2 },
                                        glyph_color: if is_current {
                                            pal.accent
                                        } else {
                                            pal.text_secondary
                                        },
                                        title: line.text.clone(),
                                        subtitle: None,
                                        badge: Some(media_ext::format_time(line.time_ms / 1000)),
                                    });
                                }
                            }
                        }
                    }
                    let lyrics_on = cfg.media_lyrics_enabled();
                    let lyrics_label = format!(
                        "{}: {}",
                        loc::t("WidgetLyrics"),
                        loc::t(if lyrics_on { "QuickOn" } else { "QuickOff" })
                    );
                    spec.blocks.push(FlyoutBlock::Separator);
                    spec.blocks.push(FlyoutBlock::ButtonBar(vec![
                        (6, lyrics_label, lyrics_on),
                        (5, loc::t("MediaSwitchSource"), false),
                    ]));
                    spec.blocks.push(FlyoutBlock::ButtonBar(vec![(
                        4,
                        loc::t_fmt("RadioSettings", &[&loc::t("LauncherSound")]),
                        false,
                    )]));
                    spec
                };
                let init = build(self, settings);
                show_live!("media", init, |ev| match ev {
                    LiveEvent::Click(btn @ 1..=3) => {
                        let vk = match btn {
                            1 => VK_MEDIA_PREV_TRACK,
                            2 => VK_MEDIA_PLAY_PAUSE,
                            _ => VK_MEDIA_NEXT_TRACK,
                        };
                        self.dispatch_media_command(vk);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(4) => {
                        pins::launch("ms-settings:sound".to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(5) => {
                        self.cancel_media_drag();
                        media_ext::cycle_media_session();
                        telemetry::schedule_fast_media_refresh(&self.media_session);
                        telemetry::refresh_media_session(&self.media_session, true);
                        refresh_chip(&self.chip_spec("media", settings, is_dark));
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(6) => {
                        let next = !settings.media_lyrics_enabled();
                        settings.set_media_lyrics_enabled(next);
                        self.sync_lazy_subsystems(settings);
                        settings_changed = true;
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(id @ 200..=209) => {
                        let idx = (id - 200) as usize;
                        if let Some(source_id) = rendered_smtc_ids.borrow().get(idx).cloned() {
                            self.cancel_media_drag();
                            // Show the picked player's listed track before SMTC answers.
                            telemetry::preview_media_source(&self.media_session, &source_id);
                            media_ext::select_media_source_id(Some(source_id));
                            telemetry::refresh_media_session(&self.media_session, true);
                            telemetry::schedule_fast_media_refresh(&self.media_session);
                        }
                        // The dock waits while this flyout runs: repaint its chip here.
                        refresh_chip(&self.chip_spec("media", settings, is_dark));
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(60) => {
                        toggle_audio_mute();
                        (self.audio_vol, self.audio_muted) = get_audio_state();
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Click(id) if id >= 1000 => {
                        let snap = self.media_snapshot();
                        let dur_f64 = snap.effective_duration_secs_f64();
                        let dur = (dur_f64 > 0.0).then_some(dur_f64.round() as u64);
                        let line_idx = (id - 1000) as usize;
                        let target_ms = self.lyrics.as_mut().and_then(|cache| {
                            cache
                                .poll_for_track(true, &snap.title, &snap.artist, dur)
                                .and_then(|synced| synced.lines.get(line_idx))
                                .map(|line| line.time_ms)
                        });
                        if let Some(ms) = target_ms
                            && snap.can_seek
                            && snap.timeline_status.is_ready()
                            && dur_f64 > 0.0
                        {
                            let target_secs = ms / 1000;
                            let now = self.now_secs();
                            confirm_seek(&mut self.media_timeline, target_secs as f64, now);
                            self.seek_media_coalesced(target_secs as f64);
                            telemetry::schedule_fast_media_refresh(&self.media_session);
                        }
                        LiveOutcome::Update(build(self, settings))
                    }
                    // C2 LiveEvent::SeekStart/Seek/SeekEnd — the drag owns the displayed position; provider
                    // samples cannot move it, and seeks are coalesced onto a worker thread.
                    LiveEvent::SeekStart { id: 50, ratio } => {
                        self.begin_media_drag(ratio);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Seek { id: 50, ratio } => {
                        if self.media_drag.is_some() && ratio.is_finite() {
                            self.update_media_drag(ratio);
                        } else {
                            let (can_seek, dur) =
                                self.media_session.lock().ok().map_or((false, 0.0), |g| {
                                    (
                                        g.can_seek && g.timeline_status.is_ready(),
                                        g.effective_duration_secs_f64(),
                                    )
                                });
                            if can_seek && dur > 0.0 {
                                let target = media_ext::seek_position_secs(ratio, dur);
                                let now = self.now_secs();
                                confirm_seek(&mut self.media_timeline, target, now);
                                self.seek_media_coalesced(target);
                                telemetry::schedule_fast_media_refresh(&self.media_session);
                            }
                        }
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::SeekEnd { id: 50, ratio } => {
                        self.finish_media_drag(ratio);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Slider { id: 51, ratio } => {
                        set_audio_volume((ratio * 100.0).round() as u32);
                        (self.audio_vol, self.audio_muted) = get_audio_state();
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::SliderEnd { id: 51 } => {
                        play_volume_feedback();
                        LiveOutcome::Update(build(self, settings))
                    }
                    // Per-app mixer rows (ids 120..=131) from `media_ext::list_app_sessions`.
                    LiveEvent::Click(id) if (120..132).contains(&id) && id % 2 == 0 => {
                        toggle_app_mute(((id - 120) / 2) as usize);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Slider { id, ratio } if (121..132).contains(&id) && id % 2 == 1 => {
                        set_app_vol(((id - 121) / 2) as usize, ratio);
                        LiveOutcome::Update(build(self, settings))
                    }
                    LiveEvent::Update => {
                        telemetry::refresh_media_session(&self.media_session, false);
                        if let Ok(guard) = self.media_session.lock() {
                            let now = self.now_secs();
                            let sample =
                                media_ext::timeline_from_snapshot(&guard, self.timeline_epoch);
                            let rate = guard.effective_playback_rate();
                            self.media_timeline.update(sample, rate, now, now);
                        }
                        // Clear a drag whose track/session went away (no seek is sent).
                        self.clear_stale_media_drag();
                        // Source switches, track changes and play/pause also show on the
                        // dock chip, which cannot repaint itself while this flyout runs.
                        refresh_chip(&self.chip_spec("media", settings, is_dark));
                        LiveOutcome::Update(build(self, settings))
                    }
                    _ => LiveOutcome::Close,
                });
                return Self::flyout_settings_changed("media", settings_changed);
            }
            "quicksettings" => {
                let mut settings_changed = false;
                let mut device_picker = false;
                let build_qs_spec =
                    |runtime: &Self, settings: &DockSettings, device_picker: bool| {
                        let change_error = runtime.radio_failed.then(|| {
                            loc::t(if runtime.radio_denied {
                                "QuickPermissionDenied"
                            } else {
                                "QuickChangeFailed"
                            })
                        });
                        let (vol, muted) = get_audio_state();
                        let out_name = telemetry::default_audio_device_name(false)
                            .unwrap_or_else(|| loc::t("Speakers"));
                        let theme_label = match settings.theme {
                            AppTheme::System => loc::t("ThemeSystem"),
                            AppTheme::Dark => loc::t("Dark"),
                            AppTheme::Light => loc::t("Light"),
                        };
                        // One-click theme switcher: the six featured presets as three compact
                        // 2-wide `ButtonBar` rows (34 DIP each) instead of three tall 52 DIP
                        // toggle tiles, so all six favorites stay above the fold without
                        // scrolling. The active preset renders in the primary accent style;
                        // click IDs stay `300..=305` and applying is unchanged.
                        let theme_rows: Vec<FlyoutBlock> =
                            crate::design::shell_style::featured_shell_presets()
                                .enumerate()
                                .map(|(index, preset)| {
                                    let active =
                                        settings.active_shell_preset.as_deref() == Some(preset.id);
                                    (
                                        QUICK_THEME_TILE_BASE + index as u32,
                                        loc::t(preset.label_key),
                                        active,
                                    )
                                })
                                .collect::<Vec<_>>()
                                .chunks(2)
                                .map(|row| FlyoutBlock::ButtonBar(row.to_vec()))
                                .collect();
                        // Control Center tiles in rows of four: the dock's own toggles
                        // and the Windows shortcuts. Only stateful toggles highlight ON.
                        let mut blocks = vec![FlyoutBlock::IconBar {
                            buttons: vec![
                                (5, loc::t("WiFi"), 0xE701, runtime.wifi_on),
                                (6, loc::t("Bluetooth"), 0xE702, runtime.bluetooth_on),
                                (7, loc::t("NightLight"), 0xE708, runtime.night_light_on),
                                (103, loc::t("QuickAirplaneMode"), 0xF71D, false),
                                (105, loc::t("QuickBrightness"), 0xE7F3, false),
                                (107, loc::t("Battery"), 0xE7EF, false),
                                (113, loc::t("QuickProject"), 0xEC15, false),
                                (110, loc::t("Focus"), 0xE7ED, false),
                                (1, loc::t("FocusMode"), 0xE890, settings.focus_mode),
                                (
                                    2,
                                    loc::t("AutoHide"),
                                    0xE70D,
                                    settings.auto_hide != AutoHideMode::Disabled,
                                ),
                                (3, theme_label, 0xE790, settings.theme != AppTheme::System),
                            ],
                        }];
                        // The tiles carry no state line, so radio problems get one here.
                        if runtime.radio_unavailable {
                            blocks.push(FlyoutBlock::Note(loc::t("QuickUnavailable")));
                        } else if let Some(error) = change_error {
                            blocks.push(FlyoutBlock::Note(error));
                        }
                        // The auto-hide tile cycles three modes, so name the active one.
                        if let Some(mode) = match settings.auto_hide {
                            AutoHideMode::Disabled => None,
                            AutoHideMode::Smart => Some("AutoHideSmart"),
                            AutoHideMode::Always => Some("AutoHideAlways"),
                        } {
                            blocks.push(FlyoutBlock::StatRow {
                                label: loc::t("AutoHide"),
                                value: loc::t(mode),
                            });
                        }
                        blocks.extend([
                            FlyoutBlock::Separator,
                            FlyoutBlock::AudioSliderSection {
                                label: loc::t("Volume"),
                                device_name: out_name.clone(),
                                value_text: if muted {
                                    loc::t("AudioMuted")
                                } else {
                                    format_percent(vol)
                                },
                                ratio: vol as f32 / 100.0,
                                muted,
                                mute_id: 4,
                                device_id: Some(QUICK_SETTINGS_DEVICE_ID),
                                slider_id: QUICK_SETTINGS_VOLUME_SLIDER_ID,
                                icon: None,
                                compact: false,
                            },
                        ]);
                        if device_picker {
                            blocks.extend(
                                audio_output_devices()
                                    .iter()
                                    .take(QUICK_OUTPUT_DEVICE_ROWS)
                                    .enumerate()
                                    .map(|(i, (_, name))| FlyoutBlock::BadgeRow {
                                        id: QUICK_OUTPUT_DEVICE_BASE + i as u32,
                                        code: "\u{E7F5}".to_owned(),
                                        title: name.clone(),
                                        active: name.eq_ignore_ascii_case(&out_name),
                                    }),
                            );
                        }
                        blocks.extend([
                            FlyoutBlock::Separator,
                            FlyoutBlock::StatRow {
                                label: loc::t("QuickThemeSwitcher"),
                                value: String::new(),
                            },
                        ]);
                        if quick_settings_keyboard_layout_enabled(settings) {
                            let layouts = telemetry::installed_keyboard_layouts();
                            // A single layout has nothing to switch to.
                            if layouts.len() >= 2 {
                                // Directly below the volume section, above the theme switcher title.
                                let at = blocks.len() - 1;
                                let mut section = vec![FlyoutBlock::StatRow {
                                    label: loc::t("WidgetKeyboardLayout"),
                                    value: String::new(),
                                }];
                                section.extend(
                                    runtime.keyboard_layout_rows(&layouts, QUICK_KEYBOARD_ROW_BASE),
                                );
                                section.push(FlyoutBlock::Separator);
                                blocks.splice(at..at, section);
                            }
                        }
                        blocks.extend(theme_rows);
                        if settings.active_shell_preset.is_some() {
                            blocks.push(FlyoutBlock::Note(loc::t("QuickThemeResetHint")));
                        }
                        blocks.push(FlyoutBlock::Separator);
                        blocks.push(FlyoutBlock::ButtonBar(vec![
                            (8, loc::t("Settings"), true),
                            (9, loc::t("WidgetShowDesktop"), false),
                        ]));
                        let mut spec = FlyoutSpec {
                            atmosphere: None,
                            title: loc::t("WidgetQuickSettings"),
                            subtitle: runtime.radio_loading.then(|| loc::t("QuickLoading")),
                            width_dips: 312.0,
                            blocks,
                        };
                        if settings.quick_power_actions_enabled() {
                            spec.blocks.push(FlyoutBlock::Separator);
                            spec.blocks.push(FlyoutBlock::ButtonBar(vec![
                                (20, loc::t("QuickActionLock"), false),
                                (21, loc::t("QuickActionSleep"), false),
                            ]));
                            spec.blocks.extend(runtime.shutdown_timer.blocks(
                                telemetry::local_seconds_of_day(),
                                Instant::now(),
                                settings.clock_24_hour,
                                is_dark,
                            ));
                        }
                        spec
                    };
                let init = build_qs_spec(self, settings, device_picker);
                show_live!("quicksettings", init, |ev| match ev {
                    LiveEvent::Click(1) => {
                        settings.focus_mode = !settings.focus_mode;
                        settings_changed = true;
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(2) => {
                        settings.auto_hide = match settings.auto_hide {
                            AutoHideMode::Disabled => AutoHideMode::Smart,
                            AutoHideMode::Smart => AutoHideMode::Always,
                            AutoHideMode::Always => AutoHideMode::Disabled,
                        };
                        settings_changed = true;
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(3) => {
                        settings.theme = match settings.theme {
                            AppTheme::System => AppTheme::Dark,
                            AppTheme::Dark => AppTheme::Light,
                            AppTheme::Light => AppTheme::System,
                        };
                        settings_changed = true;
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(QUICK_SETTINGS_DEVICE_ID) => {
                        device_picker = !device_picker;
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(id)
                        if (QUICK_OUTPUT_DEVICE_BASE
                            ..QUICK_OUTPUT_DEVICE_BASE + QUICK_OUTPUT_DEVICE_ROWS as u32)
                            .contains(&id) =>
                    {
                        let devices = audio_output_devices();
                        if let Some((device_id, _)) =
                            devices.get((id - QUICK_OUTPUT_DEVICE_BASE) as usize)
                        {
                            crate::platform::core_audio::set_default_device(device_id);
                        }
                        device_picker = false;
                        (self.audio_vol, self.audio_muted) = get_audio_state();
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(4) => {
                        toggle_audio_mute();
                        (self.audio_vol, self.audio_muted) = get_audio_state();
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Slider {
                        id: QUICK_SETTINGS_VOLUME_SLIDER_ID,
                        ratio,
                    } => {
                        set_audio_volume((ratio * 100.0).round() as u32);
                        (self.audio_vol, self.audio_muted) = get_audio_state();
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::SliderEnd {
                        id: QUICK_SETTINGS_VOLUME_SLIDER_ID,
                    } => {
                        play_volume_feedback();
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Wheel {
                        id: QUICK_SETTINGS_VOLUME_SLIDER_ID,
                        step,
                        delta,
                    } => {
                        // Step from the live output volume, not the spec ratio:
                        // Quick Settings is not ticked, so external volume
                        // changes leave the spec stale while it is open.
                        let (volume, _) = get_audio_state();
                        if let Some(next) =
                            crate::ui::flyout::wheel_next_ratio(volume as f32 / 100.0, step, delta)
                        {
                            set_audio_volume((next * 100.0).round() as u32);
                        }
                        (self.audio_vol, self.audio_muted) = get_audio_state();
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(5) => {
                        // C4 `platform::radio::set` — real WinRT Wi-Fi toggle.
                        self.toggle_radio("wifi");
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(6) => {
                        // C4 `platform::radio::set` — real WinRT Bluetooth toggle.
                        self.toggle_radio("bluetooth");
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(7) => {
                        if telemetry::toggle_night_light() {
                            self.night_light_on =
                                telemetry::read_night_light().unwrap_or(!self.night_light_on);
                            self.last_night_light_check = Some(Instant::now());
                        } else {
                            pins::launch("ms-settings:nightlight".to_owned());
                        }
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(id @ 100..=116) => {
                        pins::launch(shortcut_uri(id).to_owned());
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(id)
                        if (QUICK_KEYBOARD_ROW_BASE..QUICK_KEYBOARD_ROW_BASE + 16)
                            .contains(&id) =>
                    {
                        let layouts = telemetry::installed_keyboard_layouts();
                        self.activate_keyboard_layout_choice(
                            &layouts,
                            (id - QUICK_KEYBOARD_ROW_BASE) as usize,
                        );
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    // "Quick Theme" tiles: apply the preset in one click; clicking the
                    // active one again returns to the default look.
                    LiveEvent::Click(id)
                        if (QUICK_THEME_TILE_BASE..QUICK_THEME_TILE_BASE + 6).contains(&id) =>
                    {
                        let index = (id - QUICK_THEME_TILE_BASE) as usize;
                        if let Some(preset) =
                            crate::design::shell_style::featured_shell_presets().nth(index)
                        {
                            crate::design::shell_style::toggle_shell_preset(settings, preset);
                            settings_changed = true;
                        }
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(8) => {
                        crate::ui::settings::spawn_settings_window();
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(9) => {
                        opentaskbar_shell::taskbar::show_desktop();
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(20) => {
                        let _ = crate::platform::privacy_dots::lock_workstation();
                        LiveOutcome::Close
                    }
                    LiveEvent::Click(21) => {
                        let _ = crate::platform::privacy_dots::sleep_system();
                        LiveOutcome::Close
                    }
                    LiveEvent::TextCommit {
                        id: shutdown_timer::SHUTDOWN_TIME_ID,
                        text,
                    } => {
                        self.shutdown_timer.commit_time(&text);
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    LiveEvent::Click(id) if shutdown_timer::SHUTDOWN_IDS.contains(&id) => {
                        self.shutdown_timer.click(
                            id,
                            telemetry::local_seconds_of_day(),
                            Instant::now(),
                            shutdown_timer::run_shutdown_exe,
                        );
                        LiveOutcome::Update(build_qs_spec(self, settings, device_picker))
                    }
                    _ => LiveOutcome::Close,
                });
                return Self::flyout_settings_changed("quicksettings", settings_changed);
            }
            "stacks" => {
                let mut blocks: Vec<FlyoutBlock> = settings
                    .stack_folders
                    .iter()
                    .enumerate()
                    .map(|(i, path)| {
                        let name = std::path::Path::new(path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(path);
                        action_row(100 + i as u32, name, Some(loc::t("FolderLabel")))
                    })
                    .collect();
                if blocks.is_empty() {
                    blocks.push(FlyoutBlock::Note(loc::t("WidgetStacksHint")));
                }
                let spec = FlyoutSpec {
                    atmosphere: None,
                    title: loc::t("FolderStacks"),
                    subtitle: None,
                    width_dips: 276.0,
                    blocks,
                };
                if let Some(act) = show_primary(spec)
                    && act >= 100
                    && let Some(path) = settings.stack_folders.get((act - 100) as usize)
                {
                    pins::launch(path.clone());
                }
            }
            "groups" => {
                let running_windows = if settings.app_groups.is_empty() {
                    Vec::new()
                } else {
                    opentaskbar_shell::tracker::enumerate_windows()
                };
                let (spec, actions) = build_app_groups_flyout_spec(
                    &settings.app_groups,
                    &running_windows,
                    is_dark,
                    resolve_app_group_member_icon,
                );
                if let Some(act) = show_primary(spec)
                    && act >= GROUPS_FLYOUT_ACTION_BASE
                    && let Some(action) = actions.get((act - GROUPS_FLYOUT_ACTION_BASE) as usize)
                {
                    match action {
                        GroupFlyoutAction::LaunchGroup(group_idx) => {
                            if let Some(group) = settings.app_groups.get(*group_idx) {
                                for member in &group.executable_paths {
                                    pins::launch_app(member.clone(), None, false);
                                }
                            }
                        }
                        GroupFlyoutAction::LaunchMember(path) => {
                            if let Some(win) = running_windows
                                .iter()
                                .find(|w| group_member_matches_running_window(path, w))
                            {
                                opentaskbar_shell::tracker::activate_window(win.hwnd);
                            } else {
                                pins::launch_app(path.clone(), None, false);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        false
    }
}
