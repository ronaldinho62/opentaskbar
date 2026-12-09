//! Calendar day reminders: a short text due at a local date and time, shown as a
//! native Windows toast. Reminders persist in `%LOCALAPPDATA%\OpenTaskbar\reminders.json`.
//!
//! Only the next due reminder is scheduled, with the sleep capped at 60 seconds so
//! DST transitions or manual system-clock changes are picked up promptly without
//! polling on every tick. Reminders that came due while OpenTaskbar was not running
//! are shown once on the first tick after start.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use opentaskbar_core::{days_from_civil, i18n as loc};
use serde_json::{Value, json};

use super::format::time_of_day_text;
use super::local_store::{self, JsonDocument, JsonFile};
use super::telemetry;
use crate::design;
use crate::ui::flyout::FlyoutBlock;
use crate::ui::flyout::FlyoutButton;

const FILE_NAME: &str = "reminders.json";
const FORMAT_VERSION: u64 = 1;
const MINUTES_PER_DAY: i64 = 24 * 60;
/// A reminder shown more than this many minutes late was missed, e.g. while
/// OpenTaskbar was not running or the PC slept.
const LATE_MINUTES: i64 = 1;
/// Upper bound on how long the scheduler sleeps before re-checking local wall time,
/// ensuring DST transitions or manual clock adjustments cannot delay a reminder by hours.
const MAX_POLL_SLEEP: Duration = Duration::from_mins(1);
/// The first time offered for a day other than today.
const DEFAULT_MINUTE: u32 = 9 * 60;
const LAST_MINUTE: u32 = 24 * 60 - 1;

/// Calendar flyout click ids owned by the reminder panel.
pub const CREATE_ID: u32 = 20;
pub const TEXT_ID: u32 = 21;
pub const TIME_ID: u32 = 22;
const SAVE_ID: u32 = 23;
const CANCEL_ID: u32 = 24;
const DELETE_ID: u32 = 25;
/// Reminder rows of the selected day are `ROW_BASE + index`.
const ROW_BASE: u32 = 200;
const MAX_ROWS: u32 = 50;

/// `true` for a click id owned by [`ReminderPanel`].
pub fn owns(id: u32) -> bool {
    (CREATE_ID..=DELETE_ID).contains(&id) || (ROW_BASE..ROW_BASE + MAX_ROWS).contains(&id)
}

/// Parses a local time-of-day string (`HH:MM`, `H:MM`, or `h:MM AM/PM`) into minute-of-day (`0..1440`).
pub fn parse_time(input: &str) -> Option<u32> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    let (time_part, meridiem) = if let Some(rest) = upper.strip_suffix("AM") {
        (rest.trim(), Some(false))
    } else if let Some(rest) = upper.strip_suffix("PM") {
        (rest.trim(), Some(true))
    } else {
        (upper.as_str(), None)
    };
    let (hour_str, minute_str) = time_part.split_once(':')?;
    if hour_str.is_empty() || minute_str.len() != 2 {
        return None;
    }
    let raw_hour: u32 = hour_str.parse().ok()?;
    let minute: u32 = minute_str.parse().ok()?;
    if minute > 59 {
        return None;
    }
    let hour = if let Some(is_pm) = meridiem {
        if !(1..=12).contains(&raw_hour) {
            return None;
        }
        match (raw_hour, is_pm) {
            (12, false) => 0,
            (12, true) => 12,
            (h, false) => h,
            (h, true) => h + 12,
        }
    } else {
        if raw_hour > 23 {
            return None;
        }
        raw_hour
    };
    Some(hour * 60 + minute)
}

/// Suggests the next half-hour boundary strictly after `now_minute`, capped at `23:59`.
pub fn default_target(now_minute: u32) -> u32 {
    let next_half_hour = ((now_minute / 30) + 1) * 30;
    next_half_hour.min(LAST_MINUTE)
}

/// A local calendar date as `(year, month, day)`.
pub type LocalDate = (i32, u32, u32);

/// A local date and minute of that day. Ordering is chronological.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalMoment {
    pub date: LocalDate,
    pub minute: u32,
}

impl LocalMoment {
    /// Minutes since 1970-01-01 00:00 local time.
    fn absolute_minutes(self) -> i64 {
        let (year, month, day) = self.date;
        days_from_civil(year.into(), month.into(), day.into()) * MINUTES_PER_DAY
            + i64::from(self.minute)
    }

    /// The local clock right now and the second within its minute.
    pub fn now() -> (Self, u32) {
        let info = telemetry::local_clock_info();
        (
            Self {
                date: (info.year, info.month, info.day),
                minute: info.hour * 60 + info.minute,
            },
            info.second,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reminder {
    pub id: u64,
    pub at: LocalMoment,
    pub text: String,
    /// The toast was shown; the reminder stays on its day until deleted.
    pub shown: bool,
}

/// A reminder whose toast is due now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueReminder {
    pub at: LocalMoment,
    pub text: String,
    /// It came due well before now, so the toast says it was missed.
    pub missed: bool,
}

impl DueReminder {
    pub fn toast_text(&self, use_24_hour: bool) -> String {
        if self.missed {
            loc::t_fmt(
                "ReminderMissedToast",
                &[&moment_text(self.at, use_24_hour), &self.text],
            )
        } else {
            loc::t_fmt("ReminderToast", &[&self.text])
        }
    }
}

/// Why a reminder was not created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddError {
    EmptyText,
    InThePast,
}

/// The saved reminders, independent of disk and clock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReminderBook {
    reminders: Vec<Reminder>,
}

impl JsonDocument for ReminderBook {
    fn to_json(&self) -> String {
        let reminders: Vec<Value> = self
            .reminders
            .iter()
            .map(|r| {
                let (year, month, day) = r.at.date;
                json!({
                    "id": r.id,
                    "date": format!("{year:04}-{month:02}-{day:02}"),
                    "time": format!("{:02}:{:02}", r.at.minute / 60, r.at.minute % 60),
                    "text": r.text,
                    "shown": r.shown,
                })
            })
            .collect();
        let root = json!({ "version": FORMAT_VERSION, "reminders": reminders });
        serde_json::to_string_pretty(&root).unwrap_or_default()
    }

    /// Single malformed entries are skipped.
    fn from_json(text: &str) -> Option<Self> {
        let root: Value = serde_json::from_str(text).ok()?;
        let entries = root.get("reminders")?.as_array()?;
        let mut reminders: Vec<Reminder> = entries.iter().filter_map(parse_entry).collect();
        reminders.sort_by_key(|r| (r.at, r.id));
        reminders.dedup_by_key(|r| r.id);
        Some(Self { reminders })
    }
}

impl ReminderBook {
    pub fn add(&mut self, at: LocalMoment, text: &str, now: LocalMoment) -> Result<u64, AddError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AddError::EmptyText);
        }
        if at <= now {
            return Err(AddError::InThePast);
        }
        let id = self.reminders.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        self.reminders.push(Reminder {
            id,
            at,
            text: text.to_owned(),
            shown: false,
        });
        self.reminders.sort_by_key(|r| (r.at, r.id));
        Ok(id)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.reminders.len();
        self.reminders.retain(|r| r.id != id);
        self.reminders.len() != before
    }

    /// Reminders on `date`, earliest first.
    pub fn on_day(&self, date: LocalDate) -> impl Iterator<Item = &Reminder> {
        self.reminders.iter().filter(move |r| r.at.date == date)
    }

    pub fn has_on(&self, date: LocalDate) -> bool {
        self.on_day(date).next().is_some()
    }

    /// The earliest reminder whose toast has not been shown.
    pub fn next_due(&self) -> Option<LocalMoment> {
        self.reminders
            .iter()
            .filter(|r| !r.shown)
            .map(|r| r.at)
            .min()
    }

    /// Marks every unshown reminder due at or before `now` as shown and returns them.
    pub fn take_due(&mut self, now: LocalMoment) -> Vec<DueReminder> {
        let now_minutes = now.absolute_minutes();
        self.reminders
            .iter_mut()
            .filter(|r| !r.shown && r.at <= now)
            .map(|r| {
                r.shown = true;
                DueReminder {
                    at: r.at,
                    text: r.text.clone(),
                    missed: now_minutes - r.at.absolute_minutes() > LATE_MINUTES,
                }
            })
            .collect()
    }
}

fn parse_entry(entry: &Value) -> Option<Reminder> {
    let text = entry.get("text")?.as_str()?.trim();
    let (year, month, day) = parse_date(entry.get("date")?.as_str()?)?;
    let (hour, minute) = entry.get("time")?.as_str()?.split_once(':')?;
    let (hour, minute): (u32, u32) = (hour.parse().ok()?, minute.parse().ok()?);
    if text.is_empty() || hour > 23 || minute > 59 {
        return None;
    }
    Some(Reminder {
        id: entry.get("id")?.as_u64()?,
        at: LocalMoment {
            date: (year, month, day),
            minute: hour * 60 + minute,
        },
        text: text.to_owned(),
        shown: entry.get("shown").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn parse_date(text: &str) -> Option<LocalDate> {
    let mut parts = text.splitn(3, '-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    ((1..=12).contains(&month) && (1..=telemetry::days_in_month(year, month)).contains(&day))
        .then_some((year, month, day))
}

/// When the scheduler next has to look at the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wake {
    /// On the next poll: the book is unread or just changed.
    Now,
    At(SystemTime),
    /// Every reminder was shown.
    Never,
}

/// The reminder book with its file and the next scheduled wake-up.
#[derive(Debug)]
pub struct ReminderService {
    file: JsonFile<ReminderBook>,
    wake: Wake,
}

impl Default for ReminderService {
    fn default() -> Self {
        Self::with_path(local_store::data_path(FILE_NAME))
    }
}

impl ReminderService {
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            file: JsonFile::new(path),
            wake: Wake::Now,
        }
    }

    /// The book, read from disk on first use.
    pub fn book(&mut self) -> &ReminderBook {
        self.file.get()
    }

    /// Saves the book and looks at the clock again on the next poll. A failed
    /// save keeps the change in memory, so the reminder still shows this session.
    fn save(&mut self) -> std::io::Result<()> {
        self.wake = Wake::Now;
        self.file.save()
    }

    pub fn add(
        &mut self,
        at: LocalMoment,
        text: &str,
        now: LocalMoment,
    ) -> Result<std::io::Result<()>, AddError> {
        self.file.get().add(at, text, now)?;
        Ok(self.save())
    }

    pub fn remove(&mut self, id: u64) -> std::io::Result<()> {
        if self.file.get().remove(id) {
            self.save()
        } else {
            Ok(())
        }
    }

    /// Returns the reminders due now and schedules the next one (persisting synchronously).
    pub fn poll(
        &mut self,
        now: SystemTime,
        local_now: impl FnOnce() -> (LocalMoment, u32),
    ) -> Vec<DueReminder> {
        self.poll_inner(now, local_now, false)
    }

    /// Non-blocking variant for UI ticks: persists marked-as-shown state on a background thread.
    pub fn poll_background(
        &mut self,
        now: SystemTime,
        local_now: impl FnOnce() -> (LocalMoment, u32),
    ) -> Vec<DueReminder> {
        self.poll_inner(now, local_now, true)
    }

    fn poll_inner(
        &mut self,
        now: SystemTime,
        local_now: impl FnOnce() -> (LocalMoment, u32),
        persist_async: bool,
    ) -> Vec<DueReminder> {
        match self.wake {
            Wake::Never => return Vec::new(),
            Wake::At(at) if now < at => return Vec::new(),
            Wake::At(_) | Wake::Now => {}
        }
        let (local, second) = local_now();
        let book = self.file.get();
        let due = book.take_due(local);
        let next = book.next_due();
        if !due.is_empty() {
            if persist_async {
                self.file.save_background();
            } else {
                let _ = self.save();
            }
        }
        self.wake = next.map_or(Wake::Never, |next| {
            // Cap sleep at 60 s so DST changes or manual clock edits never delay a due reminder.
            Wake::At(now + wait_until(local, second, next).min(MAX_POLL_SLEEP))
        });
        due
    }
}

/// Time from `now` (plus `second` into its minute) until `due` starts; zero when it has.
fn wait_until(now: LocalMoment, second: u32, due: LocalMoment) -> Duration {
    let minutes = due.absolute_minutes() - now.absolute_minutes();
    let seconds = minutes * 60 - i64::from(second);
    Duration::from_secs(u64::try_from(seconds).unwrap_or(0))
}

fn day_text((_, month, day): LocalDate) -> String {
    format!("{day} {}", telemetry::month_name(month))
}

fn moment_text(at: LocalMoment, use_24_hour: bool) -> String {
    format!(
        "{} {}",
        day_text(at.date),
        time_of_day_text(at.minute, use_24_hour)
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Notice {
    #[default]
    None,
    InvalidTime,
    EmptyText,
    InThePast,
    SaveFailed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Viewing,
    Creating {
        text: String,
        minute: u32,
    },
    ConfirmDelete(u64),
}

/// The reminder section under the calendar for the selected day.
#[derive(Debug, Default)]
pub struct ReminderPanel {
    mode: Mode,
    notice: Notice,
}

impl ReminderPanel {
    /// A newly selected day starts by listing its reminders.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Handles a click on one of the panel's owned IDs while `day` is selected.
    pub fn click(
        &mut self,
        id: u32,
        day: LocalDate,
        service: &mut ReminderService,
        now: LocalMoment,
    ) {
        match id {
            CREATE_ID => {
                let minute = if day == now.date {
                    let ahead = (now.minute + 1).min(LAST_MINUTE);
                    default_target(now.minute).max(ahead)
                } else {
                    DEFAULT_MINUTE
                };
                self.mode = Mode::Creating {
                    text: String::new(),
                    minute,
                };
                self.notice = Notice::None;
            }
            SAVE_ID => self.save(day, service, now),
            CANCEL_ID => self.reset(),
            DELETE_ID => {
                if let Mode::ConfirmDelete(reminder) = self.mode {
                    self.notice = match service.remove(reminder) {
                        Ok(()) => Notice::None,
                        Err(_) => Notice::SaveFailed,
                    };
                    self.mode = Mode::Viewing;
                }
            }
            row => {
                let index = row.wrapping_sub(ROW_BASE) as usize;
                if let Some(reminder) = service.book().on_day(day).nth(index) {
                    self.mode = Mode::ConfirmDelete(reminder.id);
                    self.notice = Notice::None;
                }
            }
        }
    }

    /// Takes the text typed into the panel's [`TEXT_ID`] or [`TIME_ID`] field.
    pub fn commit(&mut self, id: u32, typed: &str) {
        let Mode::Creating { text, minute } = &mut self.mode else {
            return;
        };
        match id {
            TEXT_ID => {
                typed.trim().clone_into(text);
                if self.notice == Notice::EmptyText {
                    self.notice = Notice::None;
                }
            }
            TIME_ID => match parse_time(typed) {
                Some(parsed) => {
                    *minute = parsed;
                    self.notice = Notice::None;
                }
                None => self.notice = Notice::InvalidTime,
            },
            _ => {}
        }
    }

    fn save(&mut self, day: LocalDate, service: &mut ReminderService, now: LocalMoment) {
        let Mode::Creating { text, minute } = &self.mode else {
            return;
        };
        let at = LocalMoment {
            date: day,
            minute: *minute,
        };
        self.notice = match service.add(at, text, now) {
            Ok(Ok(())) => {
                self.mode = Mode::Viewing;
                Notice::None
            }
            Ok(Err(_)) => {
                self.mode = Mode::Viewing;
                Notice::SaveFailed
            }
            Err(AddError::EmptyText) => Notice::EmptyText,
            Err(AddError::InThePast) => Notice::InThePast,
        };
    }

    /// The panel's blocks: the day's reminders and the create form or controls.
    pub fn blocks(
        &self,
        day: LocalDate,
        book: &ReminderBook,
        use_24_hour: bool,
        is_dark: bool,
    ) -> Vec<FlyoutBlock> {
        let pal = design::palette(is_dark);
        let mut blocks = vec![FlyoutBlock::StatRow {
            label: loc::t_fmt("ReminderDayHeading", &[&day_text(day)]),
            value: String::new(),
        }];
        for (index, reminder) in book.on_day(day).take(MAX_ROWS as usize).enumerate() {
            blocks.push(FlyoutBlock::GlyphActionRow {
                id: ROW_BASE + index as u32,
                glyph: 0xEA8F,
                glyph_color: if reminder.shown {
                    pal.text_secondary
                } else {
                    pal.accent
                },
                title: reminder.text.clone(),
                subtitle: Some(time_of_day_text(reminder.at.minute, use_24_hour)),
                badge: (self.mode == Mode::ConfirmDelete(reminder.id))
                    .then(|| loc::t("ReminderDelete")),
            });
        }
        match &self.mode {
            Mode::Viewing => blocks.push(FlyoutBlock::ButtonBar(vec![FlyoutButton::new(
                CREATE_ID,
                loc::t("ReminderCreate"),
                true,
            )])),
            Mode::Creating { text, minute } => {
                blocks.push(FlyoutBlock::TextInput {
                    id: TEXT_ID,
                    label: loc::t("ReminderText"),
                    value: text.clone(),
                    numeric: false,
                    password: false,
                    min: 0.0,
                    max: 0.0,
                });
                blocks.push(FlyoutBlock::TextInput {
                    id: TIME_ID,
                    label: loc::t("ReminderTime"),
                    value: time_of_day_text(*minute, use_24_hour),
                    numeric: false,
                    password: false,
                    min: 0.0,
                    max: 0.0,
                });
                blocks.push(FlyoutBlock::ButtonBar(vec![
                    FlyoutButton::new(SAVE_ID, loc::t("ReminderSave"), true),
                    FlyoutButton::new(CANCEL_ID, loc::t("Cancel"), false).with_glyph(0xE711),
                ]));
            }
            Mode::ConfirmDelete(_) => blocks.push(FlyoutBlock::ButtonBar(vec![
                FlyoutButton::new(DELETE_ID, loc::t("ReminderDelete"), true),
                FlyoutButton::new(CANCEL_ID, loc::t("Cancel"), false).with_glyph(0xE711),
            ])),
        }
        let notice = match self.notice {
            Notice::None => None,
            Notice::InvalidTime => Some("ReminderTimeInvalid"),
            Notice::EmptyText => Some("ReminderTextEmpty"),
            Notice::InThePast => Some("ReminderInThePast"),
            Notice::SaveFailed => Some("ReminderSaveFailed"),
        };
        blocks.extend(notice.map(|key| FlyoutBlock::Note(loc::t(key))));
        blocks
    }
}

#[cfg(test)]
mod tests;
