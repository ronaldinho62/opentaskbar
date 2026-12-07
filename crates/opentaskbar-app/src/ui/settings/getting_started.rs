use super::*;
use gpui::prelude::StatefulInteractiveElement;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GettingStartedSession {
    pub step: u8,
    pub replay: bool,
    pub complete: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GettingStartedPreview {
    apps: TutorialAppsState,
    pinned_app: TutorialPinnedAppState,
    dock: TutorialDockState,
    island: TutorialIslandState,
    settings: TutorialSettingsState,
    theme: TutorialThemeState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TutorialAppsState {
    #[default]
    Idle,
    ExplorerActive,
    BothAppsExplorerActive,
    BothAppsTerminalActive,
}

impl TutorialAppsState {
    fn explorer_open(self) -> bool {
        !matches!(self, Self::Idle)
    }

    fn terminal_active(self) -> bool {
        matches!(self, Self::BothAppsTerminalActive)
    }

    fn status_key(self) -> &'static str {
        match self {
            Self::Idle => "GettingStartedSelectExplorer",
            Self::ExplorerActive => "GettingStartedExplorerRunning",
            Self::BothAppsExplorerActive => "GettingStartedBothAppsRunning",
            Self::BothAppsTerminalActive => "GettingStartedBothAppsTerminalRunning",
        }
    }

    fn action_key(self) -> &'static str {
        match self {
            Self::Idle => "GettingStartedOpenExplorer",
            Self::BothAppsTerminalActive => "GettingStartedSwitchExplorer",
            Self::ExplorerActive | Self::BothAppsExplorerActive => "GettingStartedSwitchTerminal",
        }
    }

    fn explorer_focus_target(self) -> bool {
        matches!(self, Self::Idle | Self::BothAppsTerminalActive)
    }

    fn terminal_focus_target(self) -> bool {
        matches!(self, Self::ExplorerActive | Self::BothAppsExplorerActive)
    }

    fn select_explorer(&mut self) {
        *self = match *self {
            Self::Idle | Self::ExplorerActive => Self::ExplorerActive,
            Self::BothAppsExplorerActive | Self::BothAppsTerminalActive => {
                Self::BothAppsExplorerActive
            }
        };
    }

    fn select_terminal(&mut self) {
        if matches!(self, Self::ExplorerActive | Self::BothAppsExplorerActive) {
            *self = Self::BothAppsTerminalActive;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TutorialPinnedAppState {
    #[default]
    Unpinned,
    Pinned,
    First,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TutorialDockState {
    #[default]
    Visible,
    Hidden,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TutorialIslandState {
    #[default]
    Compact,
    Expanded,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TutorialSettingsState {
    #[default]
    DockMenu,
    OpenPanel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TutorialThemeState {
    #[default]
    FollowWindows,
    Light,
    Dark,
}

impl TutorialThemeState {
    fn is_dark(self, system_is_dark: bool) -> bool {
        match self {
            Self::FollowWindows => system_is_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }

    fn toggle_preview(&mut self, system_is_dark: bool) {
        *self = if self.is_dark(system_is_dark) {
            Self::Light
        } else {
            Self::Dark
        };
    }
}

#[derive(Clone, Copy, Debug)]
struct SampleAppDrag;

#[derive(Clone, Copy, Debug)]
enum TutorialDemoApp {
    Explorer,
    Terminal,
    Search,
}

impl TutorialDemoApp {
    fn element_id(self) -> &'static str {
        match self {
            Self::Explorer => "tutorial-app-explorer",
            Self::Terminal => "tutorial-app-terminal",
            Self::Search => "tutorial-app-search",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Explorer => "\u{E8A5}",
            Self::Terminal => "\u{E756}",
            Self::Search => "\u{E721}",
        }
    }
}

const GETTING_STARTED_STEP_KEYS: [&str; 8] = [
    "GettingStartedStepWelcome",
    "GettingStartedStepApps",
    "GettingStartedStepArrange",
    "GettingStartedStepVisibility",
    "GettingStartedStepWidgets",
    "GettingStartedStepSettings",
    "GettingStartedStepThemes",
    "GettingStartedStepFinish",
];

impl SettingsView {
    pub(crate) fn begin_getting_started(
        &mut self,
        replay: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = if replay {
            0
        } else {
            match self.settings.getting_started_state() {
                opentaskbar_core::settings::GettingStartedState::InProgress { step } => step,
                _ => 0,
            }
        };
        self.getting_started = Some(GettingStartedSession {
            step,
            replay,
            complete: false,
        });
        self.getting_started_preview = preview_for_step(step);
        self.getting_started_skip_confirmation = false;
        self.getting_started_drag_active = false;
        window.resize(self.getting_started_window_size);
        self.focus.focus(window);
        cx.notify();
    }

    pub(crate) fn render_getting_started(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(session) = self.getting_started else {
            return div().into_any_element();
        };
        let is_dark = self
            .getting_started_preview
            .theme
            .is_dark(self.resolve_is_dark());
        let theme = UiTheme::for_settings_background(is_dark, self.settings.settings_background)
            .with_focus_visible(current_focus_modality(window, cx) == InputModality::Keyboard);
        let width = f32::from(window.viewport_size().width);
        let narrow = width < SETTINGS_COMPACT_CONTENT_BREAKPOINT;
        let titlebar = self.render_getting_started_titlebar(&theme, window, cx);

        let content = if session.complete {
            self.render_getting_started_complete(&theme, window, cx)
        } else {
            self.render_getting_started_step(session, &theme, narrow, window, cx)
        };
        let root = div()
            .id("getting-started")
            .track_focus(&self.focus)
            .tab_group()
            .relative()
            .w_full()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgba(theme.canvas_bg))
            .border_1()
            .border_color(rgba(theme.border))
            .child(titlebar)
            .child(content)
            .child(FocusModalityObserver)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_getting_started_key(event, window, cx);
            }))
            .on_action(cx.listener(|this, _: &TabNext, window, cx| {
                if this.getting_started.is_some() {
                    // Keyboard navigation must reveal focus rings in the onboarding window too.
                    let _ = set_window_focus_modality(
                        window_id_u64(window),
                        InputModality::Keyboard,
                        cx,
                    );
                    this.focus_getting_started_control(false, window);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &TabPrevious, window, cx| {
                if this.getting_started.is_some() {
                    let _ = set_window_focus_modality(
                        window_id_u64(window),
                        InputModality::Keyboard,
                        cx,
                    );
                    this.focus_getting_started_control(true, window);
                    cx.stop_propagation();
                }
            }));

        if self.getting_started_skip_confirmation {
            root.child(self.render_getting_started_skip_dialog(&theme, window, cx))
                .into_any_element()
        } else if let Some(error) = self.save_error.clone() {
            root.child(
                div()
                    .absolute()
                    .left(px(24.0))
                    .right(px(24.0))
                    .top(px(44.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(rgba(theme.destructive_soft))
                    .text_color(rgba(theme.destructive))
                    .text_size(px(fonts::scaled_size(12.0)))
                    .child(error),
            )
            .into_any_element()
        } else {
            root.into_any_element()
        }
    }

    fn render_getting_started_titlebar(
        &mut self,
        theme: &UiTheme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let close_hover = theme.destructive_soft;
        div()
            .w_full()
            .h(px(36.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .bg(rgba(theme.sidebar_bg))
            .border_b_1()
            .border_color(rgba(theme.border))
            .child(
                div()
                    .id("getting-started-titlebar-drag")
                    .flex_1()
                    .h_full()
                    .px(px(15.0))
                    .flex()
                    .items_center()
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        crate::platform::win32::start_native_window_drag(window);
                    })
                    .text_size(px(fonts::scaled_size(12.0)))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgba(theme.text_primary))
                    .child(format!("OpenTaskbar   /   {}", loc::t("GettingStarted"))),
            )
            .child(
                apply_focus_ring(
                    div()
                        .id("getting-started-close")
                        .track_focus(&self.tutorial_close_focus)
                        .tab_index(0)
                        .w(px(40.0))
                        .h(px(36.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |style| style.bg(rgba(close_hover)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_getting_started(window, cx);
                        })),
                    theme,
                    FocusPolicy::FocusVisible,
                )
                .child(render::caption_close_icon(theme.text_primary)),
            )
            .into_any_element()
    }

    fn render_getting_started_step(
        &mut self,
        session: GettingStartedSession,
        theme: &UiTheme,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let step_index = usize::from(session.step.min(7));
        let step_number = (step_index + 1).to_string();
        let title = loc::t(GETTING_STARTED_STEP_KEYS[step_index]);
        let status = loc::t_fmt("GettingStartedStepStatus", &[&step_number, "8", &title]);
        let mut progress = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .w_full()
            .max_w(px(660.0));
        for index in 0..8 {
            progress = progress.child(div().flex_1().h(px(5.0)).rounded(px(3.0)).bg(rgba(
                if index <= step_index {
                    theme.accent
                } else {
                    theme.surface_hover
                },
            )));
        }
        let status_hint = self.getting_started_status_hint(step_index);
        let header = div()
            .w_full()
            .h(px(75.0))
            .flex_shrink_0()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(18.0))
            .px(px(if narrow { 14.0 } else { 31.0 }))
            .pt(px(20.0))
            .child(
                div()
                    .w(px(if narrow { 105.0 } else { 290.0 }))
                    .min_w_0()
                    .text_size(px(fonts::scaled_size(12.0)))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgba(theme.text_secondary))
                    .child(status),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(progress)
                    .child(
                        div()
                            .mt(px(7.0))
                            .text_size(px(fonts::scaled_size(11.0)))
                            .text_color(rgba(theme.text_secondary))
                            .child(status_hint),
                    ),
            );
        let step_title_key = match step_index {
            0 => "GettingStartedHeadingWelcome",
            1 => "GettingStartedHeadingApps",
            2 => "GettingStartedHeadingArrange",
            3 => "GettingStartedHeadingVisibility",
            4 => "GettingStartedHeadingWidgets",
            5 => "GettingStartedHeadingSettings",
            6 => "GettingStartedHeadingThemes",
            _ => "GettingStartedHeadingFinish",
        };
        let body = div()
            .id("getting-started-body")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px(px(if narrow { 14.0 } else { 31.0 }))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .when(!narrow, |row| row.flex_row().gap(px(36.0)))
                    .when(narrow, |column| column.gap(px(18.0)))
                    .child(
                        div()
                            .w_full()
                            .when(!narrow, |column| column.w(px(280.0)))
                            .flex_shrink_0()
                            .pt(px(4.0))
                            .child(
                                div()
                                    .text_size(px(fonts::scaled_size(31.0)))
                                    .line_height(px(fonts::scaled_size(36.0)))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgba(theme.text_primary))
                                    .child(loc::t(step_title_key)),
                            )
                            .child(
                                div()
                                    .mt(px(24.0))
                                    .text_size(px(fonts::scaled_size(15.0)))
                                    .line_height(px(fonts::scaled_size(22.0)))
                                    .text_color(rgba(theme.text_secondary))
                                    .child(self.getting_started_description(step_index)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .mt(px(24.0))
                                    .pt(px(16.0))
                                    .border_t_1()
                                    .border_color(rgba(theme.border))
                                    .text_size(px(fonts::scaled_size(14.0)))
                                    .line_height(px(fonts::scaled_size(20.0)))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(rgba(theme.text_primary))
                                    .child(self.getting_started_instruction(step_index)),
                            )
                            .when(step_index > 0 && step_index < 7, |column| {
                                column.child(self.render_getting_started_practice_button(
                                    step_index, theme, window, cx,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(narrow, gpui::Styled::w_full)
                            .child(self.render_getting_started_preview(step_index, theme, cx))
                            .child(
                                div()
                                    .mt(px(10.0))
                                    .text_size(px(fonts::scaled_size(12.0)))
                                    .text_color(rgba(theme.text_secondary))
                                    .child(loc::t("GettingStartedSandbox")),
                            ),
                    ),
            );
        let footer = self.render_getting_started_footer(step_index, theme, narrow, window, cx);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .child(footer)
            .into_any_element()
    }

    fn render_getting_started_practice_button(
        &self,
        step_index: usize,
        theme: &UiTheme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .mt(px(30.0))
            .h(px(38.0))
            .w_full()
            .flex()
            .items_center()
            .child(button_with_focus(
                "getting-started-practice",
                theme,
                self.getting_started_action(step_index),
                ButtonVariant::Secondary,
                true,
                self.tutorial_practice_focus.clone(),
                cx.listener(|this, _, window, cx| {
                    this.practice_getting_started(window, cx);
                }),
            ))
            .into_any_element()
    }

    fn render_getting_started_preview(
        &mut self,
        step_index: usize,
        theme: &UiTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut preview = div()
            .id("getting-started-preview")
            .relative()
            .w_full()
            .h(px(420.0))
            .min_h(px(260.0))
            .rounded(px(12.0))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(theme.border))
            .bg(rgba(theme.surface_muted));
        preview = preview.child(
            div()
                .absolute()
                .left(px(16.0))
                .top(px(16.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(6.0))
                .bg(rgba(theme.sidebar_bg))
                .text_size(px(fonts::scaled_size(11.0)))
                .text_color(rgba(theme.text_primary))
                .child(loc::t(if step_index == 7 {
                    "GettingStartedSetupPreview"
                } else {
                    "GettingStartedPracticeMode"
                })),
        );
        match step_index {
            0 => {
                preview = preview.child(self.render_getting_started_clock_island(theme));
                preview = preview.child(
                    div()
                        .absolute()
                        .left(px(127.0))
                        .right(px(127.0))
                        .top(px(226.0))
                        .h(px(38.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .bg(rgba(theme.surface))
                        .text_size(px(fonts::scaled_size(13.0)))
                        .text_color(rgba(theme.text_primary))
                        .child(loc::t("GettingStartedWelcomePreviewContent")),
                );
            }
            1 => {
                let headline = loc::t(self.getting_started_preview.apps.status_key());
                preview = preview.child(
                    div()
                        .absolute()
                        .left(px(68.0))
                        .right(px(68.0))
                        .top(px(178.0))
                        .h(px(40.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .bg(rgba(theme.surface))
                        .text_size(px(fonts::scaled_size(13.0)))
                        .text_color(rgba(theme.text_primary))
                        .text_center()
                        .child(headline),
                );
            }
            2 => {
                preview = preview.child(
                    div()
                        .absolute()
                        .left(px(180.0))
                        .top(px(43.0))
                        .w(px(288.0))
                        .h(px(148.0))
                        .p(px(13.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .rounded(px(8.0))
                        .bg(rgba(theme.surface))
                        .border_1()
                        .border_color(rgba(theme.border))
                        .child(
                            div()
                                .text_size(px(fonts::scaled_size(12.0)))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgba(theme.text_primary))
                                .child(format!("GitHub · {}", loc::t("GettingStartedSample"))),
                        )
                        .child(
                            div()
                                .mt(px(8.0))
                                .text_size(px(fonts::scaled_size(13.0)))
                                .text_color(rgba(theme.text_primary))
                                .child(loc::t("GettingStartedSampleRunning")),
                        )
                        .child(
                            div()
                                .text_size(px(fonts::scaled_size(12.0)))
                                .text_color(rgba(theme.text_secondary))
                                .child(loc::t("GettingStartedPinDescription")),
                        ),
                );
                preview = preview.child(
                    div()
                        .absolute()
                        .left(px(186.0))
                        .top(px(170.0))
                        .w(px(216.0))
                        .h(px(108.0))
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .rounded(px(8.0))
                        .bg(rgba(theme.surface))
                        .border_1()
                        .border_color(rgba(theme.border))
                        .child(
                            div()
                                .text_size(px(fonts::scaled_size(13.0)))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgba(theme.text_primary))
                                .child("GitHub"),
                        )
                        .child(
                            div()
                                .pt(px(4.0))
                                .border_t_1()
                                .border_color(rgba(theme.border))
                                .text_size(px(fonts::scaled_size(12.0)))
                                .text_color(rgba(theme.text_primary))
                                .child(loc::t("PinTrayIcon")),
                        )
                        .child(
                            div()
                                .text_size(px(fonts::scaled_size(12.0)))
                                .text_color(rgba(theme.text_secondary))
                                .child(loc::t("CloseWindow")),
                        ),
                );
            }
            3 => {
                preview = preview.child(
                    div()
                        .absolute()
                        .left(px(34.0))
                        .right(px(34.0))
                        .top(px(62.0))
                        .bottom(px(12.0))
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .rounded(px(8.0))
                        .bg(rgba(theme.surface))
                        .border_1()
                        .border_color(rgba(theme.border))
                        .child(
                            div()
                                .pb(px(8.0))
                                .border_b_1()
                                .border_color(rgba(theme.border))
                                .text_size(px(fonts::scaled_size(12.0)))
                                .text_color(rgba(theme.text_secondary))
                                .child(loc::t("GettingStartedWorkWindow")),
                        )
                        .child(
                            div()
                                .mt(px(3.0))
                                .text_size(px(fonts::scaled_size(20.0)))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgba(theme.text_primary))
                                .child(loc::t("GettingStartedOverlappingDockArea")),
                        )
                        .child(
                            div()
                                .text_size(px(fonts::scaled_size(14.0)))
                                .text_color(rgba(theme.text_secondary))
                                .child(loc::t("GettingStartedOverlapDockDescription")),
                        )
                        .child(
                            div()
                                .mt(px(6.0))
                                .pt(px(14.0))
                                .border_t_1()
                                .border_color(rgba(theme.border))
                                .text_size(px(fonts::scaled_size(14.0)))
                                .text_color(rgba(theme.text_primary))
                                .child(loc::t("GettingStartedMovePointerReveal")),
                        ),
                );
            }
            4 => {
                if self.getting_started_preview.island == TutorialIslandState::Expanded {
                    preview = preview.child(
                        div()
                            .absolute()
                            .left(px(136.0))
                            .top(px(124.0))
                            .w(px(388.0))
                            .h(px(148.0))
                            .p(px(14.0))
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .rounded(px(16.0))
                            .bg(rgba(theme.surface))
                            .border_1()
                            .border_color(rgba(theme.border))
                            .text_size(px(fonts::scaled_size(13.0)))
                            .text_color(rgba(theme.text_primary))
                            .child(loc::t("GettingStartedWeatherForecast"))
                            .child(loc::t_fmt("WeatherFeelsLike", &["5°"]))
                            .child(format!("{} 64%", loc::t("WeatherHumidity")))
                            .child(format!(
                                "{} {}",
                                loc::t("WeatherWind"),
                                loc::t_fmt("WeatherWindSpeed", &["12"])
                            )),
                    );
                }
                let island = apply_focus_ring(
                    div()
                        .id("getting-started-weather-island")
                        .track_focus(&self.tutorial_target_focus)
                        .tab_index(0)
                        .absolute()
                        .left(px(109.0))
                        .top(px(71.0))
                        .w(px(440.0))
                        .h(px(50.0))
                        .px(px(16.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .rounded(px(25.0))
                        .bg(rgba(theme.accent))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.practice_getting_started(window, cx);
                        }))
                        .text_color(rgba(theme.text_primary))
                        .child(loc::t_fmt(
                            "GettingStartedWeatherCompact",
                            &[&loc::t("WeatherRain")],
                        ))
                        .child(icon_glyph(
                            if self.getting_started_preview.island == TutorialIslandState::Expanded
                            {
                                "\u{E70D}"
                            } else {
                                "\u{E70E}"
                            },
                            14.0,
                            theme.text_primary,
                        )),
                    theme,
                    FocusPolicy::FocusVisible,
                );
                preview = preview.child(island);
                preview = preview.child(
                    div()
                        .absolute()
                        .left(px(68.0))
                        .right(px(68.0))
                        .top(px(290.0))
                        .h(px(40.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .bg(rgba(theme.surface))
                        .text_size(px(fonts::scaled_size(13.0)))
                        .text_color(rgba(theme.text_primary))
                        .text_center()
                        .child(loc::t("GettingStartedWeatherDetails")),
                );
            }
            5 => {
                if self.getting_started_preview.settings == TutorialSettingsState::OpenPanel {
                    preview = preview.child(
                        div()
                            .absolute()
                            .left(px(112.0))
                            .right(px(112.0))
                            .top(px(52.0))
                            .bottom(px(86.0))
                            .flex()
                            .rounded(px(10.0))
                            .bg(rgba(theme.surface))
                            .border_1()
                            .border_color(rgba(theme.border))
                            .child(
                                div()
                                    .w(px(126.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(7.0))
                                    .p(px(12.0))
                                    .border_r_1()
                                    .border_color(rgba(theme.border))
                                    .children(["Dock", "Widgets", "Appearance"].map(|key| {
                                        div()
                                            .px(px(9.0))
                                            .py(px(7.0))
                                            .rounded(px(6.0))
                                            .when(key == "Appearance", |item| {
                                                item.bg(rgba(theme.accent_soft))
                                            })
                                            .text_size(px(fonts::scaled_size(12.0)))
                                            .text_color(rgba(theme.text_primary))
                                            .child(loc::t(key))
                                    })),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.0))
                                    .p(px(16.0))
                                    .child(
                                        div()
                                            .text_size(px(fonts::scaled_size(16.0)))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgba(theme.text_primary))
                                            .child(loc::t("Settings")),
                                    )
                                    .child(
                                        div()
                                            .h(px(54.0))
                                            .p(px(10.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(5.0))
                                            .rounded(px(7.0))
                                            .bg(rgba(theme.surface_muted))
                                            .child(
                                                div()
                                                    .text_size(px(fonts::scaled_size(12.0)))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(rgba(theme.text_primary))
                                                    .child(loc::t("Appearance")),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(fonts::scaled_size(11.0)))
                                                    .text_color(rgba(theme.text_secondary))
                                                    .child(loc::t("Theme")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .h(px(38.0))
                                            .p(px(10.0))
                                            .flex()
                                            .items_center()
                                            .rounded(px(7.0))
                                            .bg(rgba(theme.surface_muted))
                                            .text_size(px(fonts::scaled_size(12.0)))
                                            .text_color(rgba(theme.text_primary))
                                            .child(loc::t("Dock")),
                                    ),
                            ),
                    );
                } else {
                    preview = preview.child(
                        div()
                            .absolute()
                            .left(px(90.0))
                            .right(px(90.0))
                            .top(px(160.0))
                            .h(px(40.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.0))
                            .bg(rgba(theme.surface))
                            .text_size(px(fonts::scaled_size(13.0)))
                            .text_color(rgba(theme.text_primary))
                            .child(loc::t("GettingStartedDockContextMenuHint")),
                    );
                    preview = preview.child(
                        div()
                            .absolute()
                            .left(px(190.0))
                            .top(px(203.0))
                            .w(px(190.0))
                            .h(px(78.0))
                            .p(px(12.0))
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .rounded(px(8.0))
                            .bg(rgba(theme.surface))
                            .border_1()
                            .border_color(rgba(theme.border))
                            .child(
                                div()
                                    .pb(px(7.0))
                                    .border_b_1()
                                    .border_color(rgba(theme.border))
                                    .text_size(px(fonts::scaled_size(13.0)))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgba(theme.text_primary))
                                    .child(loc::t("Settings")),
                            )
                            .child(
                                div()
                                    .text_size(px(fonts::scaled_size(12.0)))
                                    .text_color(rgba(theme.text_secondary))
                                    .child(loc::t("AboutTitle")),
                            ),
                    );
                }
            }
            6 => {
                let sample_dark = self
                    .getting_started_preview
                    .theme
                    .is_dark(self.resolve_is_dark());
                let theme_surface = if sample_dark {
                    0xff27_272a
                } else {
                    theme.surface
                };
                let theme_text = if sample_dark {
                    0xfff4_f4f5
                } else {
                    theme.text_primary
                };
                preview = preview.child(
                    div()
                        .absolute()
                        .left(px(100.0))
                        .right(px(100.0))
                        .top(px(47.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .p(px(14.0))
                        .rounded(px(10.0))
                        .bg(rgba(theme_surface))
                        .border_1()
                        .border_color(rgba(theme.border))
                        .child(
                            div()
                                .text_size(px(fonts::scaled_size(12.0)))
                                .text_color(rgba(theme.text_secondary))
                                .child(loc::t("Appearance")),
                        )
                        .child(
                            div()
                                .text_size(px(fonts::scaled_size(18.0)))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgba(theme_text))
                                .child(loc::t("Theme")),
                        )
                        .child(
                            div().flex().justify_between().children(
                                [
                                    ("follow", "GettingStartedFollowWindows"),
                                    ("light", "Light"),
                                    ("dark", "Dark"),
                                ]
                                .map(|(label, key)| {
                                    div()
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(rgba(theme.surface_muted))
                                        .text_size(px(fonts::scaled_size(12.0)))
                                        .text_color(rgba(theme_text))
                                        .child(loc::t(key))
                                        .when(
                                            (label == "dark" && sample_dark)
                                                || (label == "light" && !sample_dark),
                                            |item| item.border_1().border_color(rgba(theme.accent)),
                                        )
                                }),
                            ),
                        )
                        .child(div().mt(px(2.0)).flex().justify_between().children(
                            ["Windows", "Nord", "Catppuccin"].map(|label| {
                                div()
                                    .w(px(94.0))
                                    .h(px(56.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(7.0))
                                    .bg(rgba(theme.surface_muted))
                                    .text_size(px(fonts::scaled_size(11.0)))
                                    .text_color(rgba(theme_text))
                                    .child(label)
                            }),
                        )),
                );
            }
            7 => {
                preview = preview.child(self.render_getting_started_clock_island(theme));
                preview = preview.child(
                    div()
                        .absolute()
                        .left(px(158.0))
                        .right(px(158.0))
                        .top(px(194.0))
                        .h(px(104.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .rounded(px(12.0))
                        .bg(rgba(theme.surface))
                        .border_1()
                        .border_color(rgba(theme.border))
                        .text_color(rgba(theme.text_primary))
                        .child(icon_glyph("\u{E73E}", 22.0, theme.text_primary))
                        .child(
                            div()
                                .text_size(px(fonts::scaled_size(18.0)))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(loc::t("GettingStartedReady")),
                        )
                        .child(
                            div()
                                .text_size(px(fonts::scaled_size(12.0)))
                                .text_color(rgba(theme.text_secondary))
                                .child(loc::t("GettingStartedKeepExploring")),
                        ),
                );
            }
            _ => {}
        }
        if step_index != 3 || self.getting_started_preview.dock != TutorialDockState::Hidden {
            preview = preview.child(self.render_getting_started_dock(step_index, theme, cx));
        } else {
            preview = preview.child(
                div()
                    .absolute()
                    .left(px(24.0))
                    .right(px(24.0))
                    .bottom(px(0.0))
                    .h(px(8.0))
                    .bg(rgba(theme.accent)),
            );
        }
        preview.into_any_element()
    }

    fn render_getting_started_clock_island(&self, theme: &UiTheme) -> AnyElement {
        div()
            .absolute()
            .left(px(109.0))
            .top(px(71.0))
            .w(px(440.0))
            .h(px(50.0))
            .px(px(16.0))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(25.0))
            .bg(rgba(theme.accent))
            .text_color(rgba(theme.text_primary))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(fonts::scaled_size(16.0)))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("14:35"),
                    )
                    .child(
                        div()
                            .text_size(px(fonts::scaled_size(10.0)))
                            .child(loc::t("GettingStartedPreviewDate")),
                    ),
            )
            .child("UTC+3")
            .child(icon_glyph("\u{E70E}", 14.0, theme.text_primary))
            .into_any_element()
    }

    fn render_getting_started_dock(
        &mut self,
        step_index: usize,
        theme: &UiTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut dock = div()
            .id("getting-started-sample-dock")
            .absolute()
            .left(px(0.0))
            .right(px(0.0))
            .bottom(px(0.0))
            .mx_auto()
            .w(px(600.0))
            .max_w_full()
            .h(px(56.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .relative()
            .rounded(px(15.0))
            .bg(rgba(theme.surface));
        let mut apps = Vec::new();
        if self.getting_started_preview.pinned_app == TutorialPinnedAppState::First {
            apps.push(self.render_sample_app(theme, cx));
        }
        apps.push(self.render_tutorial_app_chip(
            self.getting_started_preview.apps.explorer_open(),
            step_index == 1 && self.getting_started_preview.apps.explorer_focus_target(),
            TutorialDemoApp::Explorer,
            theme,
            cx,
        ));
        apps.push(self.render_tutorial_app_chip(
            self.getting_started_preview.apps.terminal_active(),
            step_index == 1 && self.getting_started_preview.apps.terminal_focus_target(),
            TutorialDemoApp::Terminal,
            theme,
            cx,
        ));
        apps.push(self.render_tutorial_app_chip(false, false, TutorialDemoApp::Search, theme, cx));
        if self.getting_started_preview.pinned_app == TutorialPinnedAppState::Pinned {
            apps.push(self.render_sample_app(theme, cx));
        }
        dock = dock.children(apps);
        dock = dock.child(div().w(px(1.0)).h(px(32.0)).bg(rgba(theme.border)));
        if step_index == 4 {
            dock = dock.child(
                div()
                    .h(px(38.0))
                    .w(px(150.0))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(10.0))
                    .bg(rgba(theme.accent))
                    .text_size(px(fonts::scaled_size(12.0)))
                    .text_color(rgba(theme.text_primary))
                    .child("8°")
                    .child(loc::t("WeatherRain")),
            );
        } else {
            dock = dock.child(
                div()
                    .h(px(38.0))
                    .w(px(180.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(10.0))
                    .bg(rgba(theme.accent))
                    .text_size(px(fonts::scaled_size(12.0)))
                    .text_color(rgba(theme.text_primary))
                    .child(icon_glyph("\u{E8A5}", 14.0, theme.text_primary))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("14:35"))
                            .child(
                                div()
                                    .text_size(px(fonts::scaled_size(10.0)))
                                    .child(loc::t("GettingStartedPreviewDate")),
                            ),
                    ),
            );
        }
        dock = dock
            .child(
                div()
                    .h(px(38.0))
                    .w(px(84.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(10.0))
                    .bg(rgba(theme.surface_muted))
                    .text_size(px(fonts::scaled_size(12.0)))
                    .text_color(rgba(theme.text_primary))
                    .child(icon_glyph("\u{E767}", 14.0, theme.text_primary))
                    .child("60%"),
            )
            .child(
                div()
                    .h(px(38.0))
                    .w(px(96.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(10.0))
                    .bg(rgba(theme.surface_muted))
                    .text_size(px(fonts::scaled_size(12.0)))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgba(theme.text_primary))
                    .child(icon_glyph("\u{E945}", 13.0, theme.accent))
                    .child("84%"),
            );
        if self.getting_started_drag_active {
            dock = dock.child(
                div()
                    .id("getting-started-drop-first")
                    .absolute()
                    .left(px(8.0))
                    .top(px(7.0))
                    .w(px(42.0))
                    .h(px(42.0))
                    .rounded(px(9.0))
                    .border_1()
                    .border_color(rgba(theme.accent))
                    .bg(rgba(theme.accent_soft))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.complete_tutorial_reorder(cx);
                    }))
                    .on_drop(cx.listener(|this, _: &SampleAppDrag, _, cx| {
                        this.complete_tutorial_reorder(cx);
                    })),
            );
        }
        dock.into_any_element()
    }

    fn render_tutorial_app_chip(
        &self,
        running: bool,
        focus_target: bool,
        app: TutorialDemoApp,
        theme: &UiTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut chip = div()
            .id(app.element_id())
            .relative()
            .w(px(42.0))
            .h(px(42.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(9.0))
            .cursor_pointer()
            .hover(|style| style.bg(rgba(theme.surface_hover)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate_tutorial_app(app, window, cx);
            }))
            .child(icon_glyph(app.glyph(), 22.0, theme.text_primary));
        if focus_target {
            chip = apply_focus_ring(
                chip.track_focus(&self.tutorial_target_focus).tab_index(0),
                theme,
                FocusPolicy::FocusVisible,
            );
        }
        if running {
            chip = chip.child(
                div()
                    .absolute()
                    .bottom(px(1.0))
                    .w(px(12.0))
                    .h(px(3.0))
                    .rounded(px(2.0))
                    .bg(rgba(theme.accent)),
            );
        }
        chip.into_any_element()
    }

    fn render_sample_app(&self, theme: &UiTheme, cx: &mut Context<Self>) -> AnyElement {
        let mut tile = div()
            .id("getting-started-sample-app")
            .w(px(42.0))
            .h(px(42.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(9.0))
            .bg(rgba(theme.accent_soft))
            .cursor_move()
            .child(icon_glyph("\u{E77B}", 21.0, theme.accent));
        if self
            .getting_started
            .is_some_and(|session| session.step == 2)
        {
            tile = apply_focus_ring(
                tile.track_focus(&self.tutorial_target_focus).tab_index(0),
                theme,
                FocusPolicy::FocusVisible,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                this.practice_getting_started(window, cx);
            }))
            .on_drag(SampleAppDrag, |_, _, _, cx| cx.new(|_| gpui::Empty))
            .on_drag_move::<SampleAppDrag>(cx.listener(|this, _, _, cx| {
                this.getting_started_drag_active = true;
                cx.notify();
            }));
        }
        tile.into_any_element()
    }

    fn render_getting_started_footer(
        &mut self,
        step_index: usize,
        theme: &UiTheme,
        narrow: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inset = if narrow { 14.0 } else { 31.0 };
        let skip = div()
            .h(px(38.0))
            .min_w(px(if narrow { 104.0 } else { 134.0 }))
            .flex()
            .items_center()
            .child(button_with_focus(
                "getting-started-skip",
                theme,
                loc::t("GettingStartedSkip"),
                ButtonVariant::Secondary,
                true,
                self.tutorial_skip_focus.clone(),
                cx.listener(|this, _, window, cx| this.open_getting_started_skip(window, cx)),
            ));
        let back = div()
            .h(px(38.0))
            .min_w(px(if narrow { 72.0 } else { 110.0 }))
            .flex()
            .items_center()
            .child(button_with_focus(
                "getting-started-back",
                theme,
                loc::t("GettingStartedBack"),
                ButtonVariant::Secondary,
                step_index > 0,
                self.tutorial_back_focus.clone(),
                cx.listener(|this, _, window, cx| this.back_getting_started(window, cx)),
            ));
        let next_key = if step_index == 0 {
            "GettingStartedStart"
        } else if step_index == 7 {
            "GettingStartedFinish"
        } else {
            "GettingStartedContinue"
        };
        let next = div()
            .h(px(38.0))
            .min_w(px(if narrow { 104.0 } else { 144.0 }))
            .flex()
            .items_center()
            .child(button_with_focus(
                "getting-started-continue",
                theme,
                loc::t(next_key),
                ButtonVariant::Primary,
                true,
                self.tutorial_continue_focus.clone(),
                cx.listener(|this, _, window, cx| this.advance_getting_started(window, cx)),
            ));
        let footer_actions = if narrow {
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(skip.w_full())
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(back)
                        .child(next),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(skip)
                .child(div().flex_1())
                .child(back)
                .child(next)
                .into_any_element()
        };
        div()
            .flex_shrink_0()
            .w_full()
            .px(px(inset))
            .pt(px(22.0))
            .pb(px(23.0))
            .border_t_1()
            .border_color(rgba(theme.border))
            .child(footer_actions)
            .into_any_element()
    }

    fn render_getting_started_complete(
        &mut self,
        theme: &UiTheme,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let replay = div()
            .h(px(38.0))
            .flex()
            .items_center()
            .child(button_with_focus(
                "getting-started-replay",
                theme,
                loc::t("GettingStartedReplay"),
                ButtonVariant::Secondary,
                true,
                self.tutorial_practice_focus.clone(),
                cx.listener(|this, _, window, cx| this.begin_getting_started(true, window, cx)),
            ));
        let settings = div()
            .h(px(38.0))
            .flex()
            .items_center()
            .child(button_with_focus(
                "getting-started-open-settings",
                theme,
                loc::t("GettingStartedOpenSettings"),
                ButtonVariant::Primary,
                true,
                self.tutorial_continue_focus.clone(),
                cx.listener(|this, _, window, cx| {
                    this.open_settings_from_getting_started(window, cx);
                }),
            ));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .px(px(24.0))
            .child(
                div()
                    .text_size(px(fonts::scaled_size(31.0)))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgba(theme.text_primary))
                    .text_center()
                    .child(loc::t("GettingStartedCompleteTitle")),
            )
            .child(
                div()
                    .max_w(px(520.0))
                    .text_size(px(fonts::scaled_size(15.0)))
                    .line_height(px(fonts::scaled_size(22.0)))
                    .text_color(rgba(theme.text_secondary))
                    .text_center()
                    .child(loc::t("GettingStartedCompleteBody")),
            )
            .child(
                div()
                    .max_w(px(520.0))
                    .text_size(px(fonts::scaled_size(13.0)))
                    .text_color(rgba(theme.text_secondary))
                    .text_center()
                    .child(loc::t("GettingStartedReopenHint")),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .mt(px(8.0))
                    .child(replay)
                    .child(settings),
            )
            .into_any_element()
    }

    fn render_getting_started_skip_dialog(
        &mut self,
        theme: &UiTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let size = window.viewport_size();
        let width = (f32::from(size.width) - 32.0).clamp(280.0, 480.0);
        let height = (f32::from(size.height) - 32.0).clamp(200.0, 240.0);
        let keep_focused = self.tutorial_keep_focus.is_focused(window);
        let skip_focused = self.tutorial_confirm_skip_focus.is_focused(window);
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x7800_0000))
            .child(
                div()
                    .w(px(width))
                    .h(px(height))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .p(px(20.0))
                    .rounded(px(12.0))
                    .bg(rgba(theme.surface))
                    .border_1()
                    .border_color(rgba(theme.border))
                    .child(
                        div()
                            .text_size(px(fonts::scaled_size(20.0)))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(theme.text_primary))
                            .child(loc::t("GettingStartedSkipTitle")),
                    )
                    .child(
                        div()
                            .id("getting-started-skip-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .text_size(px(fonts::scaled_size(14.0)))
                            .line_height(px(fonts::scaled_size(20.0)))
                            .text_color(rgba(theme.text_secondary))
                            .child(loc::t("GettingStartedSkipBody")),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .child(dialog_button(
                                "getting-started-keep-learning",
                                theme,
                                loc::t("GettingStartedKeepLearning"),
                                ButtonVariant::Secondary,
                                self.tutorial_keep_focus.clone(),
                                keep_focused,
                                cx.listener(|this, _, window, cx| {
                                    this.dismiss_getting_started_skip(window, cx);
                                }),
                            ))
                            .child(dialog_button(
                                "getting-started-confirm-skip",
                                theme,
                                loc::t("GettingStartedSkip"),
                                ButtonVariant::DangerSubtle,
                                self.tutorial_confirm_skip_focus.clone(),
                                skip_focused,
                                cx.listener(|this, _, window, cx| {
                                    this.confirm_getting_started_skip(window, cx);
                                }),
                            )),
                    ),
            )
            .into_any_element()
    }

    fn getting_started_status_hint(&self, step_index: usize) -> String {
        match step_index {
            0 => loc::t("GettingStartedWelcomeHint"),
            1..=6 => loc::t("GettingStartedPracticeHint"),
            _ => loc::t("GettingStartedFinishHint"),
        }
    }

    fn getting_started_description(&self, step_index: usize) -> String {
        let key = match step_index {
            0 => "GettingStartedDescriptionWelcome",
            1 => "GettingStartedDescriptionApps",
            2 => "GettingStartedDescriptionArrange",
            3 => "GettingStartedDescriptionVisibility",
            4 => "GettingStartedDescriptionWidgets",
            5 => "GettingStartedDescriptionSettings",
            6 => "GettingStartedDescriptionThemes",
            _ => "GettingStartedDescriptionFinish",
        };
        loc::t(key)
    }

    fn getting_started_instruction(&self, step_index: usize) -> String {
        match step_index {
            0 => loc::t("GettingStartedInstructionWelcome"),
            1 => loc::t("GettingStartedInstructionApps"),
            2 if self.getting_started_preview.pinned_app == TutorialPinnedAppState::First => {
                loc::t("GettingStartedReordered")
            }
            2 if self.getting_started_preview.pinned_app == TutorialPinnedAppState::Pinned => {
                loc::t("GettingStartedPinnedInstruction")
            }
            2 => loc::t("GettingStartedInstructionArrange"),
            3 => loc::t("GettingStartedInstructionVisibility"),
            4 => loc::t("GettingStartedInstructionWidgets"),
            5 => loc::t("GettingStartedInstructionSettings"),
            6 => loc::t("GettingStartedInstructionThemes"),
            _ => loc::t("GettingStartedInstructionFinish"),
        }
    }

    fn getting_started_action(&self, step_index: usize) -> String {
        match step_index {
            1 => loc::t(self.getting_started_preview.apps.action_key()),
            2 if self.getting_started_preview.pinned_app == TutorialPinnedAppState::First => {
                loc::t("GettingStartedReplayExample")
            }
            2 if self.getting_started_preview.pinned_app == TutorialPinnedAppState::Pinned => {
                loc::t("GettingStartedPickUpApp")
            }
            2 => loc::t("GettingStartedPinSampleApp"),
            3 if self.getting_started_preview.dock == TutorialDockState::Visible => {
                loc::t("GettingStartedReplayHide")
            }
            3 => loc::t("GettingStartedRevealDock"),
            4 if self.getting_started_preview.island == TutorialIslandState::Expanded => {
                loc::t("GettingStartedCollapseIsland")
            }
            4 => loc::t("GettingStartedExpandIsland"),
            5 if self.getting_started_preview.settings == TutorialSettingsState::OpenPanel => {
                loc::t("GettingStartedReplayExample")
            }
            5 => loc::t("GettingStartedOpenSettings"),
            6 if self
                .getting_started_preview
                .theme
                .is_dark(self.resolve_is_dark()) =>
            {
                loc::t("GettingStartedPreviewLight")
            }
            6 => loc::t("GettingStartedPreviewDark"),
            _ => String::new(),
        }
    }

    fn activate_tutorial_app(
        &mut self,
        app: TutorialDemoApp,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.getting_started else {
            return;
        };
        if session.step != 1 {
            return;
        }
        match app {
            TutorialDemoApp::Explorer => self.getting_started_preview.apps.select_explorer(),
            TutorialDemoApp::Terminal if self.getting_started_preview.apps.explorer_open() => {
                self.getting_started_preview.apps.select_terminal();
            }
            TutorialDemoApp::Terminal | TutorialDemoApp::Search => return,
        }
        cx.notify();
    }

    fn practice_getting_started(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.getting_started else {
            return;
        };
        if session.complete {
            return;
        }
        match session.step {
            1 => match self.getting_started_preview.apps {
                TutorialAppsState::Idle | TutorialAppsState::BothAppsTerminalActive => {
                    self.getting_started_preview.apps.select_explorer();
                }
                TutorialAppsState::ExplorerActive | TutorialAppsState::BothAppsExplorerActive => {
                    self.getting_started_preview.apps.select_terminal();
                }
            },
            2 if self.getting_started_preview.pinned_app == TutorialPinnedAppState::First => {
                self.getting_started_preview = preview_for_step(session.step);
            }
            2 if self.getting_started_drag_active => {
                self.complete_tutorial_reorder(cx);
                return;
            }
            2 if self.getting_started_preview.pinned_app == TutorialPinnedAppState::Pinned => {
                self.getting_started_drag_active = true;
            }
            2 => self.getting_started_preview.pinned_app = TutorialPinnedAppState::Pinned,
            3 => {
                self.getting_started_preview.dock = match self.getting_started_preview.dock {
                    TutorialDockState::Hidden => TutorialDockState::Visible,
                    TutorialDockState::Visible => TutorialDockState::Hidden,
                };
            }
            4 => {
                self.getting_started_preview.island = match self.getting_started_preview.island {
                    TutorialIslandState::Compact => TutorialIslandState::Expanded,
                    TutorialIslandState::Expanded => TutorialIslandState::Compact,
                };
            }
            5 => {
                self.getting_started_preview.settings = match self.getting_started_preview.settings
                {
                    TutorialSettingsState::DockMenu => TutorialSettingsState::OpenPanel,
                    TutorialSettingsState::OpenPanel => TutorialSettingsState::DockMenu,
                };
            }
            6 => {
                self.getting_started_preview
                    .theme
                    .toggle_preview(self.resolve_is_dark());
            }
            _ => return,
        }
        cx.notify();
    }

    fn advance_getting_started(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut session) = self.getting_started else {
            return;
        };
        if session.complete || self.getting_started_skip_confirmation {
            return;
        }
        if session.step >= 7 {
            session.complete = true;
            if !session.replay {
                self.settings.set_getting_started_state(
                    opentaskbar_core::settings::GettingStartedState::Completed,
                );
                self.save_immediately(cx);
            }
        } else {
            session.step += 1;
            self.getting_started_preview = preview_for_step(session.step);
            if !session.replay {
                self.settings.set_getting_started_state(
                    opentaskbar_core::settings::GettingStartedState::InProgress {
                        step: session.step,
                    },
                );
                self.save_immediately(cx);
            }
        }
        self.getting_started = Some(session);
        self.focus.focus(window);
        cx.notify();
    }

    fn back_getting_started(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut session) = self.getting_started else {
            return;
        };
        if session.complete || session.step == 0 {
            return;
        }
        session.step -= 1;
        self.getting_started_preview = preview_for_step(session.step);
        if !session.replay {
            self.settings.set_getting_started_state(
                opentaskbar_core::settings::GettingStartedState::InProgress { step: session.step },
            );
            self.save_immediately(cx);
        }
        self.getting_started = Some(session);
        self.getting_started_drag_active = false;
        self.focus.focus(window);
        cx.notify();
    }

    fn open_getting_started_skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.getting_started.is_none() {
            return;
        }
        self.getting_started_skip_confirmation = true;
        self.tutorial_keep_focus.focus(window);
        cx.notify();
    }

    fn dismiss_getting_started_skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.getting_started_skip_confirmation = false;
        self.focus.focus(window);
        cx.notify();
    }

    fn confirm_getting_started_skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.getting_started else {
            return;
        };
        if !session.replay {
            self.settings.set_getting_started_state(
                opentaskbar_core::settings::GettingStartedState::Skipped,
            );
            self.save_immediately(cx);
        }
        self.close_getting_started(window, cx);
    }

    fn close_getting_started(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.getting_started else {
            return;
        };
        self.flush_pending_save(cx);
        self.getting_started_skip_confirmation = false;
        self.getting_started_drag_active = false;
        if session.replay {
            self.getting_started = None;
            self.page = SettingsPage::Preferences;
            window.resize(self.settings_window_size);
            self.focus.focus(window);
            cx.notify();
        } else {
            window.remove_window();
        }
    }

    fn open_settings_from_getting_started(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.getting_started = None;
        self.getting_started_skip_confirmation = false;
        self.page = SettingsPage::Dock;
        window.resize(self.settings_window_size);
        self.focus.focus(window);
        cx.notify();
    }

    fn complete_tutorial_reorder(&mut self, cx: &mut Context<Self>) {
        if self.getting_started_drag_active {
            self.getting_started_preview.pinned_app = TutorialPinnedAppState::First;
            self.getting_started_drag_active = false;
            cx.notify();
        }
    }

    fn cancel_tutorial_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.getting_started_drag_active {
            self.getting_started_drag_active = false;
            self.tutorial_practice_focus.focus(window);
            cx.notify();
        }
    }

    fn handle_getting_started_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.getting_started.is_none() || event.is_held {
            return;
        }
        let key = event.keystroke.key.as_str();
        if self.getting_started_skip_confirmation {
            if matches!(key, "enter" | "space")
                && (self.tutorial_keep_focus.is_focused(window)
                    || self.tutorial_confirm_skip_focus.is_focused(window))
            {
                return;
            }
            match key {
                "escape" => self.dismiss_getting_started_skip(window, cx),
                "enter" | "space" => self.dismiss_getting_started_skip(window, cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        if matches!(key, "enter" | "space") && self.getting_started_control_has_focus(window) {
            return;
        }
        match key {
            "escape" if self.getting_started_drag_active => {
                self.cancel_tutorial_drag(window, cx);
            }
            "escape" => self.open_getting_started_skip(window, cx),
            "space" => self.practice_getting_started(window, cx),
            "enter" if self.getting_started.is_some_and(|session| session.complete) => {
                self.open_settings_from_getting_started(window, cx);
            }
            "enter" => self.advance_getting_started(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn getting_started_control_has_focus(&self, window: &mut Window) -> bool {
        self.tutorial_close_focus.is_focused(window)
            || self.tutorial_target_focus.is_focused(window)
            || self.tutorial_practice_focus.is_focused(window)
            || self.tutorial_skip_focus.is_focused(window)
            || self.tutorial_back_focus.is_focused(window)
            || self.tutorial_continue_focus.is_focused(window)
            || self.tutorial_keep_focus.is_focused(window)
            || self.tutorial_confirm_skip_focus.is_focused(window)
    }

    fn focus_getting_started_control(&self, reverse: bool, window: &mut Window) {
        let Some(session) = self.getting_started else {
            return;
        };
        let controls = if self.getting_started_skip_confirmation {
            vec![
                self.tutorial_keep_focus.clone(),
                self.tutorial_confirm_skip_focus.clone(),
            ]
        } else if session.complete {
            vec![
                self.tutorial_close_focus.clone(),
                self.tutorial_practice_focus.clone(),
                self.tutorial_continue_focus.clone(),
            ]
        } else {
            let mut controls = vec![self.tutorial_close_focus.clone()];
            if session.step > 0 && session.step < 7 {
                controls.push(self.tutorial_target_focus.clone());
                controls.push(self.tutorial_practice_focus.clone());
            }
            controls.push(self.tutorial_skip_focus.clone());
            if session.step > 0 {
                controls.push(self.tutorial_back_focus.clone());
            }
            controls.push(self.tutorial_continue_focus.clone());
            controls
        };
        if controls.is_empty() {
            return;
        }
        let current = controls.iter().position(|handle| handle.is_focused(window));
        let next = if reverse {
            current.map_or(controls.len() - 1, |index| {
                index.checked_sub(1).unwrap_or(controls.len() - 1)
            })
        } else {
            current.map_or(0, |index| (index + 1) % controls.len())
        };
        controls[next].focus(window);
    }
}

pub(crate) fn preview_for_step(step: u8) -> GettingStartedPreview {
    GettingStartedPreview {
        dock: if step == 3 {
            TutorialDockState::Hidden
        } else {
            TutorialDockState::Visible
        },
        ..GettingStartedPreview::default()
    }
}

pub(crate) fn getting_started_session_from_args(args: &[String]) -> Option<GettingStartedSession> {
    if !args.iter().any(|arg| arg == GETTING_STARTED_ARG) {
        return None;
    }
    if let Some(step_arg) = args.iter().position(|arg| arg == GETTING_STARTED_STEP_ARG) {
        let step = args
            .get(step_arg + 1)
            .and_then(|value| value.parse::<u8>().ok())
            .filter(|step| *step < opentaskbar_core::settings::GETTING_STARTED_STEP_COUNT)?;
        return Some(GettingStartedSession {
            step,
            replay: false,
            complete: false,
        });
    }
    Some(GettingStartedSession {
        step: 0,
        replay: true,
        complete: false,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        GETTING_STARTED_ARG, GETTING_STARTED_STEP_ARG, GettingStartedSession, TutorialAppsState,
        getting_started_session_from_args,
    };

    #[test]
    fn tutorial_launch_defaults_to_replay_at_the_welcome_step() {
        assert_eq!(
            getting_started_session_from_args(&[GETTING_STARTED_ARG.to_owned()]),
            Some(GettingStartedSession {
                step: 0,
                replay: true,
                complete: false,
            })
        );
    }

    #[test]
    fn first_run_launch_resumes_only_a_valid_step() {
        let launch = [
            GETTING_STARTED_ARG.to_owned(),
            GETTING_STARTED_STEP_ARG.to_owned(),
            "7".to_owned(),
        ];
        assert_eq!(
            getting_started_session_from_args(&launch),
            Some(GettingStartedSession {
                step: 7,
                replay: false,
                complete: false,
            })
        );

        for invalid_step in ["8", "-1", "invalid"] {
            let launch = [
                GETTING_STARTED_ARG.to_owned(),
                GETTING_STARTED_STEP_ARG.to_owned(),
                invalid_step.to_owned(),
            ];
            assert_eq!(getting_started_session_from_args(&launch), None);
        }
    }

    #[test]
    fn unrelated_launch_does_not_start_the_tutorial() {
        assert_eq!(getting_started_session_from_args(&[]), None);
        assert_eq!(
            getting_started_session_from_args(&["--settings".to_owned()]),
            None
        );
    }

    #[test]
    fn app_practice_status_and_action_follow_the_selected_running_app() {
        let mut apps = TutorialAppsState::default();
        assert_eq!(apps.status_key(), "GettingStartedSelectExplorer");
        assert_eq!(apps.action_key(), "GettingStartedOpenExplorer");

        apps.select_explorer();
        assert_eq!(apps.status_key(), "GettingStartedExplorerRunning");
        assert_eq!(apps.action_key(), "GettingStartedSwitchTerminal");
        assert!(apps.terminal_focus_target());

        apps.select_terminal();
        assert_eq!(apps.status_key(), "GettingStartedBothAppsTerminalRunning");
        assert_eq!(apps.action_key(), "GettingStartedSwitchExplorer");
        assert!(apps.explorer_focus_target());

        apps.select_explorer();
        assert_eq!(apps.action_key(), "GettingStartedSwitchTerminal");
        apps.select_terminal();
        assert_eq!(apps.action_key(), "GettingStartedSwitchExplorer");
    }
}
