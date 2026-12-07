//! The Animations page: one card per dock icon animation, showing only the
//! controls that the chosen effect actually uses.

use crate::ui::settings::*;
use opentaskbar_core::settings::{
    AppearEffect, EventAnimation, IconAnimationSettings, IconEffect, VanishEffect,
    animation_limits as limits,
};

type EventAccessor = fn(&mut IconAnimationSettings) -> &mut EventAnimation;

/// Row and element ids of one event card. They are `'static` because search
/// highlighting and element state key off them.
struct EventCard {
    title_key: &'static str,
    effect_row: &'static str,
    strength_row: &'static str,
    duration_row: &'static str,
    repeat_row: &'static str,
    effect_dropdown: &'static str,
    strength_slider: &'static str,
    duration_slider: &'static str,
    repeat_stepper: &'static str,
    event: EventAccessor,
}

const EVENT_CARDS: [EventCard; 4] = [
    EventCard {
        title_key: "AnimMouseoverSection",
        effect_row: "AnimMouseoverEffect",
        strength_row: "AnimMouseoverStrength",
        duration_row: "AnimMouseoverDuration",
        repeat_row: "AnimMouseoverRepeat",
        effect_dropdown: "anim-hover-effect",
        strength_slider: "anim-hover-strength",
        duration_slider: "anim-hover-duration",
        repeat_stepper: "anim-hover-repeat",
        event: |a| &mut a.mouseover,
    },
    EventCard {
        title_key: "AnimLaunchSection",
        effect_row: "AnimLaunchEffect",
        strength_row: "AnimLaunchStrength",
        duration_row: "AnimLaunchDuration",
        repeat_row: "AnimLaunchRepeat",
        effect_dropdown: "anim-launch-effect",
        strength_slider: "anim-launch-strength",
        duration_slider: "anim-launch-duration",
        repeat_stepper: "anim-launch-repeat",
        event: |a| &mut a.launch,
    },
    EventCard {
        title_key: "AnimRestoreSection",
        effect_row: "AnimRestoreEffect",
        strength_row: "AnimRestoreStrength",
        duration_row: "AnimRestoreDuration",
        repeat_row: "AnimRestoreRepeat",
        effect_dropdown: "anim-restore-effect",
        strength_slider: "anim-restore-strength",
        duration_slider: "anim-restore-duration",
        repeat_stepper: "anim-restore-repeat",
        event: |a| &mut a.restore,
    },
    EventCard {
        title_key: "AnimAttentionSection",
        effect_row: "AnimAttentionEffect",
        strength_row: "AnimAttentionStrength",
        duration_row: "AnimAttentionDuration",
        repeat_row: "AnimAttentionRepeat",
        effect_dropdown: "anim-attention-effect",
        strength_slider: "anim-attention-strength",
        duration_slider: "anim-attention-duration",
        repeat_stepper: "anim-attention-repeat",
        event: |a| &mut a.attention,
    },
];

/// Label of an effect in the pickers.
pub fn icon_effect_label_key(effect: IconEffect) -> &'static str {
    match effect {
        IconEffect::None => "AnimEffectNone",
        IconEffect::Hop => "AnimEffectHop",
        IconEffect::Bounce => "AnimEffectBounce",
        IconEffect::Pulse => "AnimEffectPulse",
        IconEffect::Swing => "AnimEffectSwing",
        IconEffect::Spin => "AnimEffectSpin",
        IconEffect::Jelly => "AnimEffectJelly",
        IconEffect::Shake => "AnimEffectShake",
        IconEffect::Blink => "AnimEffectBlink",
    }
}

/// What the strength slider changes for `effect`.
pub fn strength_label_key(effect: IconEffect) -> &'static str {
    match effect {
        IconEffect::Hop | IconEffect::Bounce => "AnimHeight",
        IconEffect::Pulse => "AnimGrowAmount",
        IconEffect::Swing => "AnimSwingAngle",
        IconEffect::Spin => "AnimTurns",
        IconEffect::Jelly => "AnimStretch",
        IconEffect::Shake => "AnimDistance",
        IconEffect::Blink => "AnimBlinkDepth",
        IconEffect::None => "AnimStrength",
    }
}

/// `(position 0..=1, step count)` of a slider over `min..=max` in `step`s.
pub fn range_slider_position(value: i32, (min, max): (i32, i32), step: i32) -> (f32, usize) {
    let step = step.max(1);
    let steps = ((max - min) / step) as usize + 1;
    let ratio = (value.clamp(min, max) - min) as f32 / (max - min).max(1) as f32;
    (ratio, steps)
}

fn percent_label(value: i32) -> String {
    loc::t_fmt("OpacityPercent", &[&value.to_string()])
}

fn millis_label(value: i32) -> String {
    format!("{value} ms")
}

impl SettingsView {
    /// A live slider over one number of the animation settings.
    #[allow(clippy::too_many_arguments)]
    fn animation_slider(
        &self,
        ids: (&'static str, &'static str),
        t: &UiTheme,
        title: String,
        value: i32,
        range: (i32, i32),
        step: i32,
        label: String,
        write: impl Fn(&mut IconAnimationSettings, i32) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (row, slider) = ids;
        let (ratio, steps) = range_slider_position(value, range, step);
        let control = self.setting_slider(
            slider,
            t,
            ratio,
            steps,
            label,
            move |this, index, _, cx| {
                let next = (range.0 + index as i32 * step.max(1)).min(range.1);
                let before = this.settings.icon_animations;
                write(&mut this.settings.icon_animations, next);
                if this.settings.icon_animations != before {
                    this.live_save(cx);
                }
            },
            cx,
        );
        self.target_row(row, t, Some("\u{E945}"), title, control)
    }

    fn magnification_card(&self, t: &UiTheme, cx: &mut Context<Self>) -> AnyElement {
        let animations = self.settings.icon_animations.sanitized();
        // Without a custom size the preset's peak is what the dock shows.
        let size = animations.magnify_size.unwrap_or_else(|| {
            100 + (self.settings.fisheye_intensity.peak().min(0.5) * 100.0).round() as i32
        });
        let tuning = vec![
            self.animation_slider(
                ("AnimMagnifySize", "anim-mag-size"),
                t,
                loc::t("AnimMagnifySize"),
                size,
                limits::MAGNIFY_SIZE,
                1,
                percent_label(size),
                |a, v| a.magnify_size = Some(v),
                cx,
            ),
            self.animation_slider(
                ("AnimMagnifyRange", "anim-mag-range"),
                t,
                loc::t("AnimMagnifyRange"),
                animations.magnify_range,
                limits::MAGNIFY_RANGE,
                5,
                percent_label(animations.magnify_range),
                |a, v| a.magnify_range = v,
                cx,
            ),
            self.animation_slider(
                ("AnimMagnifySpeed", "anim-mag-speed"),
                t,
                loc::t("AnimMagnifySpeed"),
                animations.magnify_speed,
                limits::MAGNIFY_SPEED,
                5,
                percent_label(animations.magnify_speed),
                |a, v| a.magnify_speed = v,
                cx,
            ),
            self.animation_slider(
                ("AnimMagnifyLift", "anim-mag-lift"),
                t,
                loc::t("AnimMagnifyLift"),
                animations.magnify_lift,
                limits::MAGNIFY_LIFT,
                1,
                loc::t_fmt("PixelsValue", &[&animations.magnify_lift.to_string()]),
                |a, v| a.magnify_lift = v,
                cx,
            ),
        ];
        let mut rows = vec![self.target_row(
            "AnimMagnifySwitch",
            t,
            Some("\u{E71E}"),
            loc::t("Magnification"),
            self.bool_switch(
                "sw-anim-magnify",
                t,
                self.settings.magnification_enabled,
                |s| &mut s.magnification_enabled,
                cx,
            ),
        )];
        let off = !self.settings.magnification_enabled;
        rows.extend(tuning.into_iter().enumerate().map(|(index, row)| {
            disabled_hint(
                SharedString::from(format!("hint-animations-mag-{index}")),
                t,
                off,
                loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("Magnification")]),
                row,
                self.disabled_hint_state(),
                cx,
            )
            .into_any_element()
        }));
        section_card(t, loc::t("AnimMagnifySection"), rows).into_any_element()
    }

    fn press_card(&self, t: &UiTheme, cx: &mut Context<Self>) -> AnyElement {
        let depth = self.settings.icon_animations.sanitized().press_depth;
        let row = self.animation_slider(
            ("AnimPressDepth", "anim-press-depth"),
            t,
            loc::t("AnimPressDepth"),
            depth,
            limits::PRESS_DEPTH,
            1,
            percent_label(depth),
            |a, v| a.press_depth = v,
            cx,
        );
        section_card(t, loc::t("AnimPressSection"), vec![row]).into_any_element()
    }

    fn event_card(&self, card: &EventCard, t: &UiTheme, cx: &mut Context<Self>) -> AnyElement {
        let event = card.event;
        let mut animations = self.settings.icon_animations.sanitized();
        let current = *event(&mut animations);
        let is_mouseover = card.title_key == "AnimMouseoverSection";
        let options = IconEffect::ALL
            .into_iter()
            .map(|effect| (loc::t(icon_effect_label_key(effect)), effect))
            .collect();
        let picker = self.enum_dropdown(
            card.effect_dropdown,
            t,
            options,
            current.effect,
            move |this, effect, cx| {
                event(&mut this.settings.icon_animations).set_effect(effect);
                this.auto_save(cx);
            },
            cx,
        );
        let mut rows = vec![self.target_row(
            card.effect_row,
            t,
            Some("\u{E945}"),
            loc::t("AnimEffect"),
            picker,
        )];
        if current.effect != IconEffect::None {
            let spin = current.effect == IconEffect::Spin;
            rows.push(self.animation_slider(
                (card.strength_row, card.strength_slider),
                t,
                loc::t(strength_label_key(current.effect)),
                current.strength,
                current.effect.strength_limits(),
                // Spin counts whole turns.
                if spin { 100 } else { 5 },
                if spin {
                    (current.strength / 100).to_string()
                } else {
                    percent_label(current.strength)
                },
                move |a, v| event(a).strength = v,
                cx,
            ));
            rows.push(self.animation_slider(
                (card.duration_row, card.duration_slider),
                t,
                loc::t("AnimDuration"),
                current.duration_ms,
                limits::EVENT_DURATION_MS,
                20,
                millis_label(current.duration_ms),
                move |a, v| event(a).duration_ms = v,
                cx,
            ));
            let loops = is_mouseover && animations.mouseover_loops;
            if is_mouseover {
                let switch = ios_switch(
                    "sw-anim-hover-loop",
                    t,
                    loops,
                    cx.listener(|this, _, _, cx| {
                        let slot = &mut this.settings.icon_animations.mouseover_loops;
                        *slot = !*slot;
                        this.auto_save(cx);
                    }),
                );
                rows.push(self.target_row(
                    "AnimMouseoverLoop",
                    t,
                    Some("\u{E8EE}"),
                    loc::t("AnimLoop"),
                    switch,
                ));
            }
            // A looping effect has no repeat count.
            if !loops {
                let (min, max) = limits::REPEAT;
                let stepper = self.number_stepper(
                    card.repeat_stepper,
                    t,
                    current.repeat,
                    min,
                    max,
                    move |s| {
                        let mut animations = s.icon_animations;
                        event(&mut animations).repeat
                    },
                    move |s, v| event(&mut s.icon_animations).repeat = v,
                    cx,
                );
                rows.push(self.target_row(
                    card.repeat_row,
                    t,
                    Some("\u{E8EE}"),
                    loc::t("AnimRepeat"),
                    stepper,
                ));
            }
        }
        section_card(t, loc::t(card.title_key), rows).into_any_element()
    }

    fn appear_card(&self, t: &UiTheme, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings.icon_animations.sanitized().appear;
        let picker = self.enum_dropdown(
            "anim-appear-effect",
            t,
            vec![
                (loc::t("AnimEffectGrowRise"), AppearEffect::GrowRise),
                (loc::t("AnimEffectFade"), AppearEffect::Fade),
                (loc::t("AnimEffectPop"), AppearEffect::Pop),
                (loc::t("AnimEffectSpin"), AppearEffect::Spin),
                (loc::t("AnimEffectNone"), AppearEffect::None),
            ],
            current.effect,
            |this, effect, cx| {
                this.settings.icon_animations.appear.effect = effect;
                this.auto_save(cx);
            },
            cx,
        );
        let mut rows = vec![self.target_row(
            "AnimAppearEffect",
            t,
            Some("\u{E945}"),
            loc::t("AnimEffect"),
            picker,
        )];
        // A plain fade has no strength to adjust.
        if !matches!(current.effect, AppearEffect::None | AppearEffect::Fade) {
            rows.push(self.animation_slider(
                ("AnimAppearStrength", "anim-appear-strength"),
                t,
                loc::t("AnimStrength"),
                current.strength,
                limits::STRENGTH,
                5,
                percent_label(current.strength),
                |a, v| a.appear.strength = v,
                cx,
            ));
        }
        if current.effect != AppearEffect::None {
            rows.push(self.animation_slider(
                ("AnimAppearDuration", "anim-appear-duration"),
                t,
                loc::t("AnimDuration"),
                current.duration_ms,
                limits::TRANSITION_DURATION_MS,
                20,
                millis_label(current.duration_ms),
                |a, v| a.appear.duration_ms = v,
                cx,
            ));
        }
        section_card(t, loc::t("AnimAppearSection"), rows).into_any_element()
    }

    fn vanish_card(&self, t: &UiTheme, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings.icon_animations.sanitized().vanish;
        let picker = self.enum_dropdown(
            "anim-vanish-effect",
            t,
            vec![
                (loc::t("AnimEffectShrinkFade"), VanishEffect::ShrinkFade),
                (loc::t("AnimEffectFade"), VanishEffect::Fade),
                (loc::t("AnimEffectDrop"), VanishEffect::Drop),
                (loc::t("AnimEffectSpin"), VanishEffect::Spin),
                (loc::t("AnimEffectNone"), VanishEffect::None),
            ],
            current.effect,
            |this, effect, cx| {
                this.settings.icon_animations.vanish.effect = effect;
                this.auto_save(cx);
            },
            cx,
        );
        let mut rows = vec![self.target_row(
            "AnimVanishEffect",
            t,
            Some("\u{E945}"),
            loc::t("AnimEffect"),
            picker,
        )];
        // Fade and Spin have nothing that strength would change.
        if matches!(
            current.effect,
            VanishEffect::ShrinkFade | VanishEffect::Drop
        ) {
            rows.push(self.animation_slider(
                ("AnimVanishStrength", "anim-vanish-strength"),
                t,
                loc::t("AnimDistance"),
                current.strength,
                limits::STRENGTH,
                5,
                percent_label(current.strength),
                |a, v| a.vanish.strength = v,
                cx,
            ));
        }
        if current.effect != VanishEffect::None {
            rows.push(self.animation_slider(
                ("AnimVanishDuration", "anim-vanish-duration"),
                t,
                loc::t("AnimDuration"),
                current.duration_ms,
                limits::TRANSITION_DURATION_MS,
                20,
                millis_label(current.duration_ms),
                |a, v| a.vanish.duration_ms = v,
                cx,
            ));
        }
        section_card(t, loc::t("AnimVanishSection"), rows).into_any_element()
    }

    pub(crate) fn render_animations(&self, t: &UiTheme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let enabled = self.settings.animations_enabled;
        let master = section_card(
            t,
            loc::t("Animations"),
            vec![
                self.target_row(
                    "AnimMasterSwitch",
                    t,
                    Some("\u{E945}"),
                    loc::t("Animations"),
                    self.bool_switch(
                        "sw-anim-master",
                        t,
                        enabled,
                        |s| &mut s.animations_enabled,
                        cx,
                    ),
                ),
                disabled_hint(
                    SharedString::from("hint-animations-1"),
                    t,
                    !enabled,
                    loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("Animations")]),
                    self.target_row(
                        "AnimGenieEffect",
                        t,
                        Some("\u{E945}"),
                        loc::t("AnimGenieEffect"),
                        self.bool_switch(
                            "sw-anim-genie",
                            t,
                            self.settings.genie_effect,
                            |s| &mut s.genie_effect,
                            cx,
                        ),
                    ),
                    self.disabled_hint_state(),
                    cx,
                )
                .into_any_element(),
                self.target_row(
                    "AnimResetAll",
                    t,
                    Some("\u{E72C}"),
                    loc::t("AnimResetAll"),
                    button(
                        "btn-reset-animations",
                        t,
                        loc::t("Reset"),
                        ButtonVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.settings.icon_animations = IconAnimationSettings::default();
                            this.settings.genie_effect = false;
                            this.auto_save(cx);
                        }),
                    ),
                ),
            ],
        )
        .into_any_element();

        let mut cards = vec![self.magnification_card(t, cx), self.press_card(t, cx)];
        for card in &EVENT_CARDS {
            cards.push(self.event_card(card, t, cx));
        }
        cards.push(self.appear_card(t, cx));
        cards.push(self.vanish_card(t, cx));

        std::iter::once(master)
            .chain(cards.into_iter().enumerate().map(|(index, card)| {
                disabled_hint(
                    SharedString::from(format!("hint-animations-card-{index}")),
                    t,
                    !enabled,
                    loc::t_fmt("DisabledReasonEnableAbove", &[&loc::t("Animations")]),
                    card,
                    self.disabled_hint_state(),
                    cx,
                )
                .into_any_element()
            }))
            .collect()
    }
}
