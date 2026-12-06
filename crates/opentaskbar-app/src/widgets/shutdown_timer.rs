//! "Schedule shutdown" in Quick Settings. Windows' `shutdown.exe` holds the
//! countdown, so the PC still shuts down when OpenTaskbar exits or crashes;
//! the dock only remembers what it asked for, to show it and to cancel it.

use std::ops::RangeInclusive;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use opentaskbar_core::{i18n as loc, log};

use super::format::time_of_day_text;
use crate::design;
use crate::ui::flyout::FlyoutBlock;

/// Quick Settings click ids owned by the section.
pub const SHUTDOWN_IDS: RangeInclusive<u32> = SECTION_ID..=CANCEL_ID;
const SECTION_ID: u32 = 22;
const EARLIER_HOUR_ID: u32 = 23;
const EARLIER_ID: u32 = 24;
const LATER_ID: u32 = 25;
const LATER_HOUR_ID: u32 = 26;
const SCHEDULE_ID: u32 = 27;
const CANCEL_ID: u32 = 28;

const STEP_MINUTES: u32 = 15;
const MINUTES_PER_DAY: u32 = 24 * 60;
const SECONDS_PER_DAY: u32 = MINUTES_PER_DAY * 60;
/// How far ahead a new pick starts, before rounding up to a step.
const DEFAULT_LEAD_MINUTES: u32 = 60;
/// A shutdown still not done this long after its time was cancelled elsewhere.
const EXPIRY_GRACE: Duration = Duration::from_secs(120);
/// `ERROR_SHUTDOWN_IS_SCHEDULED`: a shutdown from elsewhere is already pending.
const ERROR_SHUTDOWN_IS_SCHEDULED: i32 = 1190;
/// `ERROR_NO_SHUTDOWN_IN_PROGRESS`: there was nothing to cancel.
const ERROR_NO_SHUTDOWN_IN_PROGRESS: i32 = 1116;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Schedule {
    #[default]
    None,
    /// Requested for `minute` of the local day; Windows shuts down at `deadline`.
    At { minute: u32, deadline: Instant },
    /// Windows refused a new shutdown because another one is pending.
    Elsewhere,
}

/// State of the section while the dock runs.
#[derive(Debug, Default)]
pub struct ShutdownTimer {
    /// The time picker is unfolded.
    open: bool,
    /// Picked local minute of the day; `None` until a step button moves it.
    target: Option<u32>,
    schedule: Schedule,
    /// The last `shutdown.exe` call failed.
    failed: bool,
}

impl ShutdownTimer {
    /// Handles a click on one of [`SHUTDOWN_IDS`]. `now_seconds` is the local
    /// second of the day; `run` calls `shutdown.exe` and returns its exit code.
    pub fn click(
        &mut self,
        id: u32,
        now_seconds: u32,
        now: Instant,
        run: impl FnOnce(&[&str]) -> Option<i32>,
    ) {
        self.schedule = self.current(now);
        let now_minute = now_seconds / 60;
        match id {
            SECTION_ID => {
                self.open = !self.open;
                self.failed = false;
            }
            EARLIER_HOUR_ID => self.shift(now_minute, -60),
            EARLIER_ID => self.shift(now_minute, -(STEP_MINUTES as i32)),
            LATER_ID => self.shift(now_minute, STEP_MINUTES as i32),
            LATER_HOUR_ID => self.shift(now_minute, 60),
            SCHEDULE_ID => self.schedule(now_seconds, now, run),
            CANCEL_ID => self.cancel(run),
            _ => {}
        }
    }

    fn current(&self, now: Instant) -> Schedule {
        match self.schedule {
            Schedule::At { deadline, .. } if now >= deadline + EXPIRY_GRACE => Schedule::None,
            schedule => schedule,
        }
    }

    fn target(&self, now_minute: u32) -> u32 {
        self.target.unwrap_or_else(|| default_target(now_minute))
    }

    fn shift(&mut self, now_minute: u32, minutes: i32) {
        let moved = self.target(now_minute) as i32 + minutes;
        self.target = Some(moved.rem_euclid(MINUTES_PER_DAY as i32) as u32);
    }

    fn schedule(
        &mut self,
        now_seconds: u32,
        now: Instant,
        run: impl FnOnce(&[&str]) -> Option<i32>,
    ) {
        let minute = self.target(now_seconds / 60);
        let seconds = seconds_until(now_seconds, minute);
        // `/f` closes applications without waiting for them, so an unsaved
        // document or a hung program cannot hold the shutdown back.
        let code = run(&["/s", "/f", "/t", &seconds.to_string()]);
        self.failed = false;
        match code {
            Some(0) => {
                self.schedule = Schedule::At {
                    minute,
                    deadline: now + Duration::from_secs(seconds.into()),
                };
                self.open = false;
            }
            Some(ERROR_SHUTDOWN_IS_SCHEDULED) => self.schedule = Schedule::Elsewhere,
            code => {
                log::warn(format!("Scheduling a shutdown failed: {code:?}"));
                self.failed = true;
            }
        }
    }

    fn cancel(&mut self, run: impl FnOnce(&[&str]) -> Option<i32>) {
        match run(&["/a"]) {
            Some(0 | ERROR_NO_SHUTDOWN_IN_PROGRESS) => {
                self.schedule = Schedule::None;
                self.failed = false;
            }
            code => {
                log::warn(format!("Cancelling the shutdown failed: {code:?}"));
                self.failed = true;
            }
        }
    }

    /// The section's Quick Settings blocks: one row, a cancel button while a
    /// shutdown is pending, and the time picker while it is unfolded.
    pub fn blocks(
        &self,
        now_seconds: u32,
        now: Instant,
        use_24_hour: bool,
        is_dark: bool,
    ) -> Vec<FlyoutBlock> {
        let pal = design::palette(is_dark);
        let schedule = self.current(now);
        let subtitle = match schedule {
            Schedule::None => loc::t("QuickOff"),
            Schedule::At { minute, .. } => {
                loc::t_fmt("ShutdownAt", &[&time_of_day_text(minute, use_24_hour)])
            }
            Schedule::Elsewhere => loc::t("ShutdownElsewhere"),
        };
        let mut blocks = vec![FlyoutBlock::GlyphActionRow {
            id: SECTION_ID,
            glyph: 0xE7E8,
            glyph_color: if schedule == Schedule::None {
                pal.text_secondary
            } else {
                pal.accent
            },
            title: loc::t("ScheduleShutdown"),
            subtitle: Some(subtitle),
            badge: None,
        }];
        if schedule != Schedule::None {
            blocks.push(FlyoutBlock::ButtonBar(vec![(
                CANCEL_ID,
                loc::t("ShutdownCancel"),
                false,
            )]));
        } else if self.open {
            let minute = self.target(now_seconds / 60);
            let hours = |n: u32| loc::t_fmt("ShutdownHours", &[&n.to_string()]);
            let minutes = loc::t_fmt("MinutesFormat", &[&STEP_MINUTES.to_string()]);
            blocks.push(FlyoutBlock::GlyphStatRow {
                glyph: 0xE823,
                glyph_color: pal.text_secondary,
                icon: None,
                label: loc::t("ShutdownTime"),
                detail: Some(loc::t_fmt(
                    "ShutdownIn",
                    &[&duration_text(seconds_until(now_seconds, minute))],
                )),
                value: time_of_day_text(minute, use_24_hour),
            });
            blocks.push(FlyoutBlock::ButtonBar(vec![
                (EARLIER_HOUR_ID, format!("\u{2212}{}", hours(1)), false),
                (EARLIER_ID, format!("\u{2212}{minutes}"), false),
                (LATER_ID, format!("+{minutes}"), false),
                (LATER_HOUR_ID, format!("+{}", hours(1)), false),
            ]));
            blocks.push(FlyoutBlock::ButtonBar(vec![(
                SCHEDULE_ID,
                loc::t("ShutdownStart"),
                true,
            )]));
        }
        if self.failed {
            blocks.push(FlyoutBlock::Note(loc::t("ShutdownFailed")));
        }
        blocks
    }
}

/// Runs `shutdown.exe` without a console window; `None` when it did not start.
pub fn run_shutdown_exe(args: &[&str]) -> Option<i32> {
    match Command::new("shutdown.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
    {
        Ok(status) => status.code(),
        Err(error) => {
            log::warn(format!("shutdown.exe did not start: {error}"));
            None
        }
    }
}

/// An hour from now, rounded up to the next step.
fn default_target(now_minute: u32) -> u32 {
    (now_minute + DEFAULT_LEAD_MINUTES).div_ceil(STEP_MINUTES) * STEP_MINUTES % MINUTES_PER_DAY
}

/// Seconds from `now_seconds` to the next time the local clock reads `minute`;
/// a minute that already started today means tomorrow's.
fn seconds_until(now_seconds: u32, minute: u32) -> u32 {
    let ahead = (minute * 60 + SECONDS_PER_DAY - now_seconds % SECONDS_PER_DAY) % SECONDS_PER_DAY;
    if ahead == 0 { SECONDS_PER_DAY } else { ahead }
}

fn duration_text(seconds: u32) -> String {
    let minutes = seconds.div_ceil(60);
    if minutes < 60 {
        loc::t_fmt("MinutesFormat", &[&minutes.to_string()])
    } else {
        loc::t_fmt(
            "HoursMinutesFormat",
            &[&(minutes / 60).to_string(), &(minutes % 60).to_string()],
        )
    }
}

#[cfg(test)]
mod tests;
