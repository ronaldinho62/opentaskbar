//! User-adjustable dock icon animations. The defaults reproduce the stock motion.
//!
//! Out-of-range numbers are clamped by [`IconAnimationSettings::sanitized`]
//! rather than rejected, so a hand-edited value never resets the settings file.

use serde::{Deserialize, Serialize};

/// Limits shared by the settings sliders and the dock.
pub mod animation_limits {
    pub const MAGNIFY_SIZE: (i32, i32) = (100, 200);
    pub const MAGNIFY_RANGE: (i32, i32) = (50, 200);
    pub const MAGNIFY_SPEED: (i32, i32) = (25, 200);
    /// Standard-dock DIPs.
    pub const MAGNIFY_LIFT: (i32, i32) = (0, 16);
    /// Percent the icon shrinks while held.
    pub const PRESS_DEPTH: (i32, i32) = (0, 25);
    pub const STRENGTH: (i32, i32) = (25, 200);
    /// Spin counts one turn per 100.
    pub const SPIN_STRENGTH: (i32, i32) = (100, 300);
    pub const EVENT_DURATION_MS: (i32, i32) = (100, 2000);
    pub const TRANSITION_DURATION_MS: (i32, i32) = (60, 1000);
    pub const REPEAT: (i32, i32) = (1, 10);
}

/// Effect played on a dock icon when something happens to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconEffect {
    #[default]
    None,
    /// One jump.
    Hop,
    /// A jump followed by a smaller rebound.
    Bounce,
    Pulse,
    Swing,
    Spin,
    Jelly,
    Shake,
    Blink,
    /// Unrecognised value written by another build; behaves as the default.
    #[serde(other)]
    Unknown,
}

impl IconEffect {
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::Hop,
        Self::Bounce,
        Self::Pulse,
        Self::Swing,
        Self::Spin,
        Self::Jelly,
        Self::Shake,
        Self::Blink,
    ];

    pub fn strength_limits(self) -> (i32, i32) {
        if self == Self::Spin {
            animation_limits::SPIN_STRENGTH
        } else {
            animation_limits::STRENGTH
        }
    }
}

/// How the icon of a newly opened app arrives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppearEffect {
    #[default]
    GrowRise,
    Fade,
    Pop,
    Spin,
    None,
    /// Unrecognised value written by another build; behaves as the default.
    #[serde(other)]
    Unknown,
}

/// How an icon leaves when its app closes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VanishEffect {
    #[default]
    ShrinkFade,
    Fade,
    Drop,
    Spin,
    None,
    /// Unrecognised value written by another build; behaves as the default.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct EventAnimation {
    pub effect: IconEffect,
    /// Percent of the stock height, angle or distance.
    pub strength: i32,
    /// Length of one play.
    pub duration_ms: i32,
    pub repeat: i32,
}

impl EventAnimation {
    pub const fn new(effect: IconEffect, duration_ms: i32, repeat: i32) -> Self {
        Self {
            effect,
            strength: 100,
            duration_ms,
            repeat,
        }
    }

    /// Switches effect, keeping the strength inside the new effect's range.
    pub fn set_effect(&mut self, effect: IconEffect) {
        self.effect = effect;
        let (min, max) = effect.strength_limits();
        self.strength = self.strength.clamp(min, max);
    }

    fn sanitized(mut self) -> Self {
        self.strength = clamp(self.strength, self.effect.strength_limits());
        self.duration_ms = clamp(self.duration_ms, animation_limits::EVENT_DURATION_MS);
        self.repeat = clamp(self.repeat, animation_limits::REPEAT);
        self
    }
}

impl Default for EventAnimation {
    fn default() -> Self {
        Self::new(IconEffect::None, 600, 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppearAnimation {
    pub effect: AppearEffect,
    pub strength: i32,
    pub duration_ms: i32,
}

impl Default for AppearAnimation {
    fn default() -> Self {
        Self {
            effect: AppearEffect::GrowRise,
            strength: 100,
            duration_ms: 220,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct VanishAnimation {
    pub effect: VanishEffect,
    pub strength: i32,
    pub duration_ms: i32,
}

impl Default for VanishAnimation {
    fn default() -> Self {
        Self {
            effect: VanishEffect::ShrinkFade,
            strength: 100,
            duration_ms: 240,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct IconAnimationSettings {
    /// Peak size in percent; `None` follows `FisheyeIntensity`.
    pub magnify_size: Option<i32>,
    /// How far along the dock magnification reaches, in percent.
    pub magnify_range: i32,
    pub magnify_speed: i32,
    pub magnify_lift: i32,
    pub press_depth: i32,
    pub mouseover: EventAnimation,
    pub mouseover_loops: bool,
    pub launch: EventAnimation,
    pub restore: EventAnimation,
    pub attention: EventAnimation,
    pub appear: AppearAnimation,
    pub vanish: VanishAnimation,
}

impl Default for IconAnimationSettings {
    fn default() -> Self {
        Self {
            magnify_size: None,
            magnify_range: 100,
            magnify_speed: 100,
            magnify_lift: 4,
            press_depth: 14,
            mouseover: EventAnimation::new(IconEffect::None, 600, 1),
            mouseover_loops: false,
            launch: EventAnimation::new(IconEffect::Bounce, 680, 1),
            restore: EventAnimation::new(IconEffect::Hop, 260, 1),
            attention: EventAnimation::new(IconEffect::Hop, 550, 3),
            appear: AppearAnimation::default(),
            vanish: VanishAnimation::default(),
        }
    }
}

impl IconAnimationSettings {
    /// A copy with every number inside [`animation_limits`].
    pub fn sanitized(&self) -> Self {
        use animation_limits as limits;
        let mut out = *self;
        out.magnify_size = out.magnify_size.map(|v| clamp(v, limits::MAGNIFY_SIZE));
        out.magnify_range = clamp(out.magnify_range, limits::MAGNIFY_RANGE);
        out.magnify_speed = clamp(out.magnify_speed, limits::MAGNIFY_SPEED);
        out.magnify_lift = clamp(out.magnify_lift, limits::MAGNIFY_LIFT);
        out.press_depth = clamp(out.press_depth, limits::PRESS_DEPTH);
        out.mouseover = out.mouseover.sanitized();
        out.launch = out.launch.sanitized();
        out.restore = out.restore.sanitized();
        out.attention = out.attention.sanitized();
        out.appear.strength = clamp(out.appear.strength, limits::STRENGTH);
        out.appear.duration_ms = clamp(out.appear.duration_ms, limits::TRANSITION_DURATION_MS);
        out.vanish.strength = clamp(out.vanish.strength, limits::STRENGTH);
        out.vanish.duration_ms = clamp(out.vanish.duration_ms, limits::TRANSITION_DURATION_MS);
        out
    }
}

fn clamp(value: i32, (min, max): (i32, i32)) -> i32 {
    value.clamp(min, max)
}
