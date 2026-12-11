//! Pure maths of the adjustable dock icon effects.
//!
//! A pose is what an effect adds to an icon in one frame. Distances are in
//! standard-dock DIPs; the dock scales them by `layout::small_dock_factor`, so
//! effects shrink together with the bar.

use crate::dock::layout::{cubic_ease_out, launch_bounce_dips, restore_hop_dips};
use opentaskbar_core::settings::{
    AppearAnimation, AppearEffect, EventAnimation, IconEffect, VanishAnimation, VanishEffect,
};
use std::time::{Duration, Instant};

/// Heights of a 100% strength jump for each event.
pub const MOUSEOVER_JUMP_DIPS: f32 = 8.0;
pub const LAUNCH_JUMP_DIPS: f32 = 13.0;
pub const RESTORE_JUMP_DIPS: f32 = 3.0;
pub const ATTENTION_JUMP_DIPS: f32 = 6.5;
/// Mouse-over effect key of the Recycle Bin. App slot keys never start with a
/// control character, so it cannot collide with one.
pub const RECYCLE_BIN_EFFECT_KEY: &str = "\u{1}recycle-bin";
/// Rest between two plays of the attention effect.
pub const ATTENTION_PAUSE: Duration = Duration::from_millis(950);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconPose {
    /// Away from the screen edge.
    pub lift: f32,
    /// Along the dock.
    pub shift: f32,
    /// Towards the screen edge, as a fraction of the icon size.
    pub sink: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub angle_degrees: f32,
    pub opacity: f32,
}

impl IconPose {
    pub const REST: Self = Self {
        lift: 0.0,
        shift: 0.0,
        sink: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        angle_degrees: 0.0,
        opacity: 1.0,
    };

    /// Two effects acting on one icon at the same time.
    #[must_use]
    pub fn combine(self, other: Self) -> Self {
        Self {
            lift: self.lift + other.lift,
            shift: self.shift + other.shift,
            sink: self.sink + other.sink,
            scale_x: self.scale_x * other.scale_x,
            scale_y: self.scale_y * other.scale_y,
            angle_degrees: self.angle_degrees + other.angle_degrees,
            opacity: self.opacity * other.opacity,
        }
    }

    fn scaled(scale: f32) -> Self {
        Self {
            scale_x: scale,
            scale_y: scale,
            ..Self::REST
        }
    }
}

/// One play of `anim` at normalized time `t`. Every effect starts and ends at
/// rest. `jump` is the 100% height of a hop or bounce.
pub fn effect_pose(anim: &EventAnimation, jump: f32, t: f32) -> IconPose {
    use std::f32::consts::{PI, TAU};
    if !t.is_finite() || t <= 0.0 || t >= 1.0 {
        return IconPose::REST;
    }
    let strength = anim.strength as f32 / 100.0;
    // Fades the oscillating effects out towards the end of a play.
    let decay = 1.0 - t;
    match anim.effect {
        IconEffect::None | IconEffect::Unknown => IconPose::REST,
        IconEffect::Hop => IconPose {
            lift: restore_hop_dips(t) / 3.0 * jump * strength,
            ..IconPose::REST
        },
        IconEffect::Bounce => IconPose {
            lift: launch_bounce_dips(t) / 13.0 * jump * strength,
            ..IconPose::REST
        },
        IconEffect::Pulse => IconPose::scaled(1.0 + 0.25 * strength * (PI * t).sin()),
        IconEffect::Swing => IconPose {
            angle_degrees: 22.0 * strength * (TAU * 2.0 * t).sin() * decay,
            ..IconPose::REST
        },
        IconEffect::Spin => {
            // Whole turns only, so the icon always lands upright.
            let turns = (anim.strength / 100).max(1) as f32;
            let eased = t * t * (3.0 - 2.0 * t);
            IconPose {
                angle_degrees: 360.0 * turns * eased,
                ..IconPose::REST
            }
        }
        IconEffect::Jelly => {
            let wobble = 0.22 * strength * (TAU * 2.0 * t).sin() * decay;
            IconPose {
                scale_x: (1.0 + wobble).max(0.1),
                scale_y: (1.0 - wobble).max(0.1),
                ..IconPose::REST
            }
        }
        IconEffect::Shake => IconPose {
            shift: 6.0 * strength * (TAU * 4.0 * t).sin() * decay,
            ..IconPose::REST
        },
        IconEffect::Blink => IconPose {
            opacity: 1.0 - (0.45 * strength).min(0.9) * (TAU * t).sin().abs(),
            ..IconPose::REST
        },
    }
}

/// How long all repeats of an event take, pauses included.
pub fn event_total(anim: &EventAnimation, pause: Duration) -> Duration {
    if anim.effect == IconEffect::None {
        return Duration::ZERO;
    }
    let play = Duration::from_millis(u64::from(anim.duration_ms.max(1).unsigned_abs()));
    (play + pause) * anim.repeat.max(1).unsigned_abs()
}

/// Pose of an event started at `started`, or `None` once it has finished.
pub fn event_pose(
    anim: &EventAnimation,
    jump: f32,
    pause: Duration,
    started: Option<Instant>,
    now: Instant,
) -> Option<IconPose> {
    let elapsed = now.saturating_duration_since(started?);
    if elapsed >= event_total(anim, pause) {
        return None;
    }
    Some(cycle_pose(anim, jump, pause, elapsed))
}

/// Pose `elapsed` into an effect that repeats without end.
pub fn cycle_pose(
    anim: &EventAnimation,
    jump: f32,
    pause: Duration,
    elapsed: Duration,
) -> IconPose {
    let play = Duration::from_millis(u64::from(anim.duration_ms.max(1).unsigned_abs()));
    let into = elapsed.as_secs_f32() % (play + pause).as_secs_f32();
    effect_pose(anim, jump, into / play.as_secs_f32())
}

/// Arrival of a new icon at linear progress `p` (`1.0` is at rest).
pub fn appear_pose(anim: &AppearAnimation, p: f32) -> IconPose {
    let p = p.clamp(0.0, 1.0);
    if p >= 1.0 {
        return IconPose::REST;
    }
    let strength = anim.strength as f32 / 100.0;
    let eased = cubic_ease_out(p);
    let fade_in = (p * 1.4).clamp(0.0, 1.0);
    let grown = (1.0 - 0.55 * strength * (1.0 - eased)).max(0.0);
    match anim.effect {
        AppearEffect::None => IconPose::REST,
        AppearEffect::GrowRise | AppearEffect::Unknown => IconPose {
            lift: -8.0 * strength * (1.0 - eased),
            opacity: fade_in,
            ..IconPose::scaled(grown)
        },
        AppearEffect::Fade => IconPose {
            opacity: eased,
            ..IconPose::REST
        },
        AppearEffect::Pop => {
            // Overshoots past full size before settling ("ease out back").
            let overshoot = 1.7 * strength;
            let u = p - 1.0;
            let back = 1.0 + (overshoot + 1.0) * u * u * u + overshoot * u * u;
            IconPose {
                opacity: (p * 2.0).clamp(0.0, 1.0),
                ..IconPose::scaled((0.3 + 0.7 * back).max(0.0))
            }
        }
        AppearEffect::Spin => IconPose {
            angle_degrees: -360.0 * (1.0 - eased),
            opacity: fade_in,
            ..IconPose::scaled(grown)
        },
    }
}

/// Departure of an icon that is leaving the dock, at eased close progress `c`.
pub fn vanish_pose(anim: &VanishAnimation, c: f32) -> IconPose {
    let c = c.clamp(0.0, 1.0);
    let strength = anim.strength as f32 / 100.0;
    let remaining = 1.0 - c;
    let fade_out = 1.0 - c * c;
    match anim.effect {
        VanishEffect::None => IconPose {
            opacity: 0.0,
            ..IconPose::REST
        },
        VanishEffect::ShrinkFade | VanishEffect::Unknown => IconPose {
            sink: 0.22 * strength * c,
            opacity: fade_out,
            ..IconPose::scaled(remaining)
        },
        VanishEffect::Fade => IconPose {
            opacity: remaining,
            ..IconPose::REST
        },
        VanishEffect::Drop => IconPose {
            sink: 1.2 * strength * c,
            opacity: fade_out,
            ..IconPose::scaled(1.0 - 0.3 * c)
        },
        VanishEffect::Spin => IconPose {
            angle_degrees: 360.0 * c,
            opacity: fade_out,
            ..IconPose::scaled(remaining)
        },
    }
}

/// The dip a pinned icon makes when its last window closes (it stays put).
pub fn pinned_close_pose(anim: &VanishAnimation, c: f32) -> IconPose {
    if anim.effect == VanishEffect::None {
        return IconPose::REST;
    }
    let strength = anim.strength as f32 / 100.0;
    let pulse = (c.clamp(0.0, 1.0) * std::f32::consts::PI).sin().max(0.0);
    IconPose {
        sink: 0.08 * strength * pulse,
        ..IconPose::scaled((1.0 - 0.16 * strength * pulse).max(0.0))
    }
}

/// Close animation length; "None" removes the icon on the next frame.
pub fn vanish_duration(anim: &VanishAnimation) -> Duration {
    if anim.effect == VanishEffect::None {
        Duration::from_millis(1)
    } else {
        Duration::from_millis(u64::from(anim.duration_ms.max(1).unsigned_abs()))
    }
}

pub fn appear_duration(anim: &AppearAnimation) -> Duration {
    if anim.effect == AppearEffect::None {
        Duration::from_millis(1)
    } else {
        Duration::from_millis(u64::from(anim.duration_ms.max(1).unsigned_abs()))
    }
}

/// The mouse-over effect of one icon.
#[derive(Clone, Debug)]
pub struct HoverEffect {
    pub(crate) key: String,
    pub(crate) started: Instant,
    /// Replays for as long as the pointer stays on the icon.
    pub(crate) looping: bool,
    /// The pointer is still on the icon.
    pub(crate) held: bool,
}

impl HoverEffect {
    /// The pointer left the icon. A looping effect makes its current play the
    /// last one; any other effect already has an end and keeps running.
    fn release(&mut self, anim: &EventAnimation, now: Instant) {
        self.held = false;
        if !self.looping {
            return;
        }
        self.looping = false;
        let play = Duration::from_millis(u64::from(anim.duration_ms.max(1).unsigned_abs()));
        let into = now.saturating_duration_since(self.started).as_nanos() % play.as_nanos();
        let into = Duration::from_nanos(u64::try_from(into).unwrap_or(0));
        // Move the clock so that this play is the last of the repeat count.
        let earlier = play * (anim.repeat.max(1).unsigned_abs() - 1) + into;
        self.started = now.checked_sub(earlier).unwrap_or(now);
    }

    /// Current pose, or `None` once the effect has played out.
    pub fn pose(&self, anim: &EventAnimation, now: Instant) -> Option<IconPose> {
        if anim.effect == IconEffect::None {
            return None;
        }
        if self.looping {
            let elapsed = now.saturating_duration_since(self.started);
            return Some(cycle_pose(
                anim,
                MOUSEOVER_JUMP_DIPS,
                Duration::ZERO,
                elapsed,
            ));
        }
        event_pose(
            anim,
            MOUSEOVER_JUMP_DIPS,
            Duration::ZERO,
            Some(self.started),
            now,
        )
    }
}

/// Follows the pointer across icons. Each icon has its own effect, which always
/// plays out: moving on never cuts it off. Entering an icon starts one unless
/// that icon's effect is still playing, and resting on an icon never replays it.
/// A looping effect finishes its current play once the pointer leaves. Returns
/// `true` when an effect starts.
pub fn advance_hover_effects(
    effects: &mut Vec<HoverEffect>,
    hovered: Option<&str>,
    anim: &EventAnimation,
    loops: bool,
    now: Instant,
) -> bool {
    for effect in effects.iter_mut() {
        if effect.held && hovered != Some(effect.key.as_str()) {
            effect.release(anim, now);
        }
    }
    effects.retain(|effect| effect.held || effect.pose(anim, now).is_some());

    let Some(key) = hovered else {
        return false;
    };
    if let Some(effect) = effects.iter_mut().find(|effect| effect.key == key) {
        if !effect.held {
            // Back before it finished: carry on from the same point.
            effect.held = true;
            effect.looping = loops;
        }
        return false;
    }
    effects.push(HoverEffect {
        key: key.to_owned(),
        started: now,
        looping: loops,
        held: true,
    });
    true
}

/// `(scale ceiling, velocity)` of the squish a click gives an icon, for a
/// press depth in percent. `14` is the stock feel and `0` disables it.
pub fn tap_impulse(press_depth: i32) -> (f32, f32) {
    let k = press_depth.max(0) as f32 / 14.0;
    (1.0 - 0.08 * k, -1.8 * k)
}

/// Resting scale of a held icon.
pub fn press_scale_for(press_depth: i32) -> f32 {
    1.0 - press_depth.clamp(0, 25) as f32 / 100.0
}

/// Hover target scale of the Recycle Bin. As a trailing shell button it
/// shares Start/Search/Task View's gentle in-place lift (1.07) instead of
/// app-icon fisheye magnification.
pub fn bin_hover_target(hovered: bool) -> f32 {
    if hovered { 1.07 } else { 1.0 }
}
