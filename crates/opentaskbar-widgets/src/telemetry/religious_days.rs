//! Religious days for the Prayer Times widget: bayrams, kandils and other special days
//! that fall within the coming week, plus the approximate bayram prayer time.
//!
//! The Hijri calendar comes from Aladhan's `gToHCalendar` (the Diyanet method when the
//! prayer method is Diyanet), two Gregorian months at a time, cached on disk so a restart
//! needs no network. Every rule follows the Diyanet religious-days calendar: a kandil is
//! listed on the Gregorian day whose evening begins the holy night.

use crate::telemetry::*;
use serde::{Deserialize, Serialize};

/// One Hijri date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HijriDate {
    pub y: u16,
    pub m: u8,
    pub d: u8,
}

/// A religious day the Prayer flyout can list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReligiousDayKind {
    ThreeMonths,
    Regaip,
    Mirac,
    Berat,
    RamadanStart,
    Kadir,
    RamadanEve,
    /// Day `1..=3` of Ramazan Bayramı.
    RamadanBayram(u8),
    SacrificeEve,
    /// Day `1..=4` of Kurban Bayramı.
    SacrificeBayram(u8),
    HijriNewYear,
    Ashura,
    Mawlid,
}

impl ReligiousDayKind {
    pub fn localized(self) -> String {
        match self {
            Self::RamadanBayram(n) => {
                loc::t_fmt("PrayerReligiousRamadanBayramDay", &[&n.to_string()])
            }
            Self::SacrificeBayram(n) => {
                loc::t_fmt("PrayerReligiousSacrificeBayramDay", &[&n.to_string()])
            }
            other => loc::t(match other {
                Self::ThreeMonths => "PrayerReligiousThreeMonths",
                Self::Regaip => "PrayerReligiousRegaip",
                Self::Mirac => "PrayerReligiousMirac",
                Self::Berat => "PrayerReligiousBerat",
                Self::RamadanStart => "PrayerReligiousRamadanStart",
                Self::Kadir => "PrayerReligiousKadir",
                Self::RamadanEve => "PrayerReligiousRamadanEve",
                Self::SacrificeEve => "PrayerReligiousSacrificeEve",
                Self::HijriNewYear => "PrayerReligiousHijriNewYear",
                Self::Ashura => "PrayerReligiousAshura",
                _ => "PrayerReligiousMawlid",
            })
            .to_owned(),
        }
    }

    /// The five holy nights (kandils) of the Diyanet calendar.
    pub fn is_kandil(self) -> bool {
        matches!(
            self,
            Self::Regaip | Self::Mirac | Self::Berat | Self::Kadir | Self::Mawlid
        )
    }

    /// First day of a bayram: the day of the bayram prayer.
    pub fn is_bayram_prayer_day(self) -> bool {
        matches!(self, Self::RamadanBayram(1) | Self::SacrificeBayram(1))
    }
}

/// One upcoming religious day: its kind, Gregorian day number (days since 1970-01-01)
/// and how many days from today (0 = today).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReligiousEvent {
    pub kind: ReligiousDayKind,
    pub day: i64,
    pub days_from_today: i64,
}

/// Days of the coming week the flyout looks ahead.
pub const RELIGIOUS_HORIZON_DAYS: i64 = 7;
/// Days before a bayram that its prayer time is shown.
pub const BAYRAM_PRAYER_LEAD_DAYS: i64 = 2;
/// Minutes after sunrise of the bayram prayer in Diyanet's Istanbul tables.
pub const BAYRAM_PRAYER_AFTER_SUNRISE_MIN: i64 = 38;

/// Thursday in a days-since-1970 count (1970-01-01 was a Thursday).
fn is_thursday(day: i64) -> bool {
    day.rem_euclid(7) == 0
}

/// The religious days on `day`, given its Hijri date and the next day's.
pub fn religious_days_on(
    day: i64,
    hijri: HijriDate,
    next: Option<HijriDate>,
) -> Vec<ReligiousDayKind> {
    use ReligiousDayKind::{
        Ashura, Berat, HijriNewYear, Kadir, Mawlid, Mirac, RamadanBayram, RamadanEve, RamadanStart,
        Regaip, SacrificeBayram, SacrificeEve, ThreeMonths,
    };
    let mut out = Vec::new();
    match (hijri.m, hijri.d) {
        (1, 1) => out.push(HijriNewYear),
        (1, 10) => out.push(Ashura),
        (3, 11) => out.push(Mawlid),
        (7, 1) => out.push(ThreeMonths),
        (7, 26) => out.push(Mirac),
        (8, 14) => out.push(Berat),
        (9, 1) => out.push(RamadanStart),
        (9, 26) => out.push(Kadir),
        (10, d @ 1..=3) => out.push(RamadanBayram(d)),
        (12, 9) => out.push(SacrificeEve),
        (12, d @ 10..=13) => out.push(SacrificeBayram(d - 9)),
        _ => {}
    }
    // Regaip: the Thursday night before the first Friday of Rajab.
    if is_thursday(day) && next.is_some_and(|n| n.m == 7 && n.d <= 7) {
        out.insert(0, Regaip);
    }
    // Arife of Ramazan Bayramı: the last day of Ramadan (29th or 30th).
    if hijri.m == 9 && next.is_some_and(|n| n.m == 10 && n.d == 1) {
        out.push(RamadanEve);
    }
    out
}

/// Religious days from `today` through `today + horizon`, in date order.
pub fn upcoming_religious_days(
    calendar: &[(i64, HijriDate)],
    today: i64,
    horizon: i64,
) -> Vec<ReligiousEvent> {
    let mut out = Vec::new();
    for (idx, &(day, hijri)) in calendar.iter().enumerate() {
        if day < today || day > today + horizon {
            continue;
        }
        let next = calendar
            .get(idx + 1)
            .filter(|(d, _)| *d == day + 1)
            .map(|(_, h)| *h);
        for kind in religious_days_on(day, hijri, next) {
            out.push(ReligiousEvent {
                kind,
                day,
                days_from_today: day - today,
            });
        }
    }
    out
}

/// Approximate bayram prayer instant (UTC minutes): the bayram day's sunrise plus
/// [`BAYRAM_PRAYER_AFTER_SUNRISE_MIN`]. `sunrise_utc_min` is a known sunrise on
/// `sunrise_day`; a later day reuses it shifted by whole days (sunrise moves only a
/// minute or two over two days).
pub fn bayram_prayer_utc_min(sunrise_day: i64, sunrise_utc_min: i64, bayram_day: i64) -> i64 {
    sunrise_utc_min + (bayram_day - sunrise_day) * 1_440 + BAYRAM_PRAYER_AFTER_SUNRISE_MIN
}

/// When the event is relative to today: "Today", "Tomorrow", or "Thursday · in 3 days".
pub fn religious_day_when_text(event: &ReligiousEvent) -> String {
    match event.days_from_today {
        0 => loc::t("Today").to_owned(),
        1 => loc::t("WeatherTomorrow").to_owned(),
        n => {
            let weekday = loc::t(match event.day.rem_euclid(7) {
                0 => "WeekdayThursday",
                1 => "WeekdayFriday",
                2 => "WeekdaySaturday",
                3 => "WeekdaySunday",
                4 => "WeekdayMonday",
                5 => "WeekdayTuesday",
                _ => "WeekdayWednesday",
            });
            format!(
                "{weekday} · {}",
                loc::t_fmt("PrayerReligiousInDays", &[&n.to_string()])
            )
        }
    }
}

// ---- Aladhan Hijri calendar ----

/// Parses one `gToHCalendar` response into `(Gregorian day number, Hijri date)` pairs.
pub fn parse_hijri_calendar(body: &str) -> Option<Vec<(i64, HijriDate)>> {
    let root: serde_json::Value = serde_json::from_str(body).ok()?;
    if root.get("code")?.as_i64()? != 200 {
        return None;
    }
    let mut out = Vec::new();
    for entry in root.get("data")?.as_array()? {
        let greg = entry.get("gregorian")?.get("date")?.as_str()?;
        let (gd, rest) = greg.split_once('-')?;
        let (gm, gy) = rest.split_once('-')?;
        let (y, m, d) = parse_civil_date(&format!("{gy}-{gm}-{gd}"))?;
        let hijri = entry.get("hijri")?;
        let h = HijriDate {
            y: hijri.get("year")?.as_str()?.parse().ok()?,
            m: u8::try_from(hijri.get("month")?.get("number")?.as_u64()?).ok()?,
            d: hijri.get("day")?.as_str()?.parse().ok()?,
        };
        if !(1..=12).contains(&h.m) || !(1..=30).contains(&h.d) {
            return None;
        }
        out.push((opentaskbar_core::days_from_civil(y, m as i64, d as i64), h));
    }
    (!out.is_empty()).then_some(out)
}

fn hijri_calendar_method(prayer_method: u8) -> &'static str {
    if prayer_method == 13 {
        "DIYANET"
    } else {
        "HJCoSA"
    }
}

fn fetch_hijri_month(year: i64, month: u64, method: &str) -> Option<Vec<(i64, HijriDate)>> {
    let path = format!("/v1/gToHCalendar/{month}/{year}?calendarMethod={method}");
    let (status, body) = winhttp_get("api.aladhan.com", &path, &[])?;
    (status == 200).then_some(())?;
    parse_hijri_calendar(&body)
}

/// Cached Hijri calendar covering one Gregorian month and the next.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HijriCalendarCache {
    /// `YYYY-MM|METHOD` of the first month covered.
    pub k: String,
    pub days: Vec<(i64, HijriDate)>,
}

fn hijri_cache_key(year: i64, month: u64, method: &str) -> String {
    format!("{year:04}-{month:02}|{method}")
}

fn hijri_cache_path() -> PathBuf {
    opentaskbar_core::paths::shared_app_data_dir().join("hijri_calendar.json")
}

#[derive(Default)]
struct HijriState {
    cache: Option<HijriCalendarCache>,
    disk_loaded: bool,
    in_flight: bool,
    retry_at: Option<Instant>,
}

fn hijri_state() -> &'static Mutex<HijriState> {
    static STATE: OnceLock<Mutex<HijriState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(HijriState::default()))
}

/// Local hour before which the previous day's holy night is still under way.
pub const KANDIL_NIGHT_ENDS_HOUR: i64 = 5;

/// The religious days under way at local time `local_secs` (seconds since 1970 in
/// local time): a listed day lasts until 05:00 the next morning, so a holy night
/// keeps its look until dawn. Reads only the Hijri calendar already cached by the
/// Prayer flyout: it never fetches.
pub fn cached_religious_days_at(local_secs: i64) -> Vec<ReligiousDayKind> {
    let day = (local_secs - KANDIL_NIGHT_ENDS_HOUR * 3600).div_euclid(86_400);
    let mut state = hijri_state()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !state.disk_loaded {
        state.disk_loaded = true;
        state.cache = std::fs::read_to_string(hijri_cache_path())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok());
    }
    let days = state
        .cache
        .as_ref()
        .map(|cache| religious_days_listed_on(&cache.days, day))
        .unwrap_or_default();
    drop(state);
    days
}

/// The religious days listed on `day` in `calendar`.
pub fn religious_days_listed_on(calendar: &[(i64, HijriDate)], day: i64) -> Vec<ReligiousDayKind> {
    let Some(index) = calendar.iter().position(|(d, _)| *d == day) else {
        return Vec::new();
    };
    let next = calendar
        .get(index + 1)
        .filter(|(d, _)| *d == day + 1)
        .map(|(_, h)| *h);
    religious_days_on(day, calendar[index].1, next)
}

/// The kandil listed on `day` in `calendar`, if any.
pub fn kandil_on(calendar: &[(i64, HijriDate)], day: i64) -> Option<ReligiousDayKind> {
    religious_days_listed_on(calendar, day)
        .into_iter()
        .find(|kind| kind.is_kandil())
}

/// The religious days under way now, in local time. `OPENTASKBAR_PREVIEW_DAY` set to
/// `kandil`, `bayram`, `ramazan` or `hicri` previews a day's look.
pub fn current_religious_days() -> Vec<ReligiousDayKind> {
    match preview_day() {
        Some("kandil") => vec![ReligiousDayKind::Regaip],
        Some("bayram") => vec![ReligiousDayKind::RamadanBayram(1)],
        Some("ramazan") => vec![ReligiousDayKind::RamadanStart],
        Some("hicri") => vec![ReligiousDayKind::HijriNewYear],
        _ => cached_religious_days_at(now_unix_sec().unwrap_or(0) + local_utc_offset_secs()),
    }
}

/// Value of `OPENTASKBAR_PREVIEW_DAY`, read once per run.
pub fn preview_day() -> Option<&'static str> {
    static PREVIEW: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PREVIEW
        .get_or_init(|| std::env::var("OPENTASKBAR_PREVIEW_DAY").ok())
        .as_deref()
}

/// The kandil whose holy night is under way now, in local time.
pub fn current_kandil() -> Option<ReligiousDayKind> {
    current_religious_days()
        .into_iter()
        .find(|kind| kind.is_kandil())
}

/// The Hijri calendar around the current local date; see [`religious_calendar`].
pub fn religious_calendar_now(prayer_method: u8) -> Option<Vec<(i64, HijriDate)>> {
    let info = local_clock_info();
    let today = format!("{:04}-{:02}-{:02}", info.year, info.month, info.day);
    religious_calendar(&today, prayer_method, || {})
}

/// The Hijri calendar for the month of `today` (a `YYYY-MM-DD` city date) and the next
/// one. Loads the disk cache, and starts one background fetch when it is missing or for
/// another month; `on_ready` runs after a successful fetch.
pub fn religious_calendar(
    today: &str,
    prayer_method: u8,
    on_ready: impl Fn() + Send + 'static,
) -> Option<Vec<(i64, HijriDate)>> {
    let (year, month, _) = parse_civil_date(today)?;
    let method = hijri_calendar_method(prayer_method);
    let key = hijri_cache_key(year, month, method);
    let mut state = hijri_state()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !state.disk_loaded {
        state.disk_loaded = true;
        state.cache = std::fs::read_to_string(hijri_cache_path())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok());
    }
    let current = state
        .cache
        .as_ref()
        .filter(|c| c.k == key)
        .map(|c| c.days.clone());
    if current.is_none() && !state.in_flight && state.retry_at.is_none_or(|at| Instant::now() >= at)
    {
        state.in_flight = true;
        let spawned = std::thread::Builder::new()
            .name("opentaskbar-hijri".to_owned())
            .spawn(move || {
                let (ny, nm) = if month == 12 {
                    (year + 1, 1)
                } else {
                    (year, month + 1)
                };
                let fetched = fetch_hijri_month(year, month, method).and_then(|mut days| {
                    days.extend(fetch_hijri_month(ny, nm, method)?);
                    Some(days)
                });
                let mut state = hijri_state()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                state.in_flight = false;
                match fetched {
                    Some(mut days) => {
                        days.sort_by_key(|(d, _)| *d);
                        let cache = HijriCalendarCache { k: key, days };
                        if let Ok(json) = serde_json::to_string(&cache) {
                            let path = hijri_cache_path();
                            if let Some(parent) = path.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            let _ = std::fs::write(path, json);
                        }
                        state.cache = Some(cache);
                        state.retry_at = None;
                        drop(state);
                        on_ready();
                    }
                    None => {
                        state.retry_at = Some(Instant::now() + Duration::from_secs(120));
                    }
                }
            });
        if spawned.is_err() {
            state.in_flight = false;
        }
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i64, m: i64, d: i64) -> i64 {
        opentaskbar_core::days_from_civil(y, m, d)
    }

    fn h(m: u8, d: u8) -> HijriDate {
        HijriDate { y: 1448, m, d }
    }

    #[test]
    fn kandil_on_finds_only_holy_nights() {
        let thu = day(2026, 12, 10);
        let calendar = vec![(thu - 1, h(6, 30)), (thu, h(7, 1)), (thu + 1, h(7, 2))];
        assert_eq!(kandil_on(&calendar, thu), Some(ReligiousDayKind::Regaip));
        // "Three months" alone is not a kandil, nor is a day missing from the calendar.
        assert_eq!(kandil_on(&calendar, thu + 1), None);
        assert_eq!(kandil_on(&calendar, thu + 5), None);
    }

    #[test]
    fn regaip_is_the_thursday_before_the_first_friday_of_rajab() {
        // 10 Dec 2026 (Thursday) is 1 Rajab 1448 in the Diyanet calendar.
        let thu = day(2026, 12, 10);
        let kinds = religious_days_on(thu, h(7, 1), Some(h(7, 2)));
        assert_eq!(
            kinds,
            vec![ReligiousDayKind::Regaip, ReligiousDayKind::ThreeMonths]
        );
        // A Thursday at the end of Jumada II counts when Rajab starts on Friday.
        let kinds = religious_days_on(thu, h(6, 30), Some(h(7, 1)));
        assert_eq!(kinds, vec![ReligiousDayKind::Regaip]);
        // The second Thursday of Rajab does not.
        assert_eq!(
            religious_days_on(thu + 7, h(7, 8), Some(h(7, 9))),
            Vec::<ReligiousDayKind>::new()
        );
    }

    #[test]
    fn bayrams_and_their_eves() {
        let d = day(2027, 3, 8);
        assert_eq!(
            religious_days_on(d, h(9, 29), Some(h(10, 1))),
            vec![ReligiousDayKind::RamadanEve]
        );
        assert_eq!(
            religious_days_on(d, h(10, 1), Some(h(10, 2))),
            vec![ReligiousDayKind::RamadanBayram(1)]
        );
        assert_eq!(
            religious_days_on(d, h(12, 13), None),
            vec![ReligiousDayKind::SacrificeBayram(4)]
        );
        assert_eq!(
            religious_days_on(d, h(9, 29), Some(h(9, 30))),
            Vec::<ReligiousDayKind>::new()
        );
    }

    #[test]
    fn upcoming_lists_only_the_coming_week() {
        let today = day(2026, 12, 8);
        let calendar: Vec<_> = (0..20)
            .map(|i| {
                let hijri = if i < 2 {
                    h(6, 29 + i as u8)
                } else {
                    h(7, i as u8 - 1)
                };
                (today + i, hijri)
            })
            .collect();
        let events = upcoming_religious_days(&calendar, today, RELIGIOUS_HORIZON_DAYS);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, ReligiousDayKind::Regaip);
        assert_eq!(events[0].days_from_today, 2);
    }

    #[test]
    fn parses_the_aladhan_calendar() {
        let body = r#"{"code":200,"data":[{"hijri":{"day":"01","month":{"number":7},"year":"1448"},"gregorian":{"date":"10-12-2026"}}]}"#;
        let days = parse_hijri_calendar(body).unwrap();
        assert_eq!(days, vec![(day(2026, 12, 10), h(7, 1))]);
    }

    #[test]
    fn bayram_prayer_follows_sunrise() {
        assert_eq!(bayram_prayer_utc_min(10, 300, 12), 300 + 2 * 1_440 + 38);
    }
}
