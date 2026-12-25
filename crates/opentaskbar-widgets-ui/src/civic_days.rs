//! National holidays of Türkiye and widely observed world days, for the Clock widget.

use opentaskbar_core::i18n as loc;
use opentaskbar_design::Rgb;

const TURKISH_RED: Rgb = (0xe3, 0x0a, 0x17);
const MOURNING_GREY: Rgb = (0x9c, 0xa3, 0xaf);

/// A civic day the Clock widget can mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CivicDay {
    // National (Türkiye).
    Canakkale,
    Sovereignty,
    Labour,
    Youth,
    Democracy,
    Victory,
    Republic,
    AtaturkMemorial,
    Teachers,
    // World.
    NewYearsEve,
    NewYear,
    Valentines,
    WomensDay,
    MothersDay,
    FathersDay,
    Christmas,
}

impl CivicDay {
    pub const ALL: [Self; 16] = [
        Self::Canakkale,
        Self::Sovereignty,
        Self::Labour,
        Self::Youth,
        Self::Democracy,
        Self::Victory,
        Self::Republic,
        Self::AtaturkMemorial,
        Self::Teachers,
        Self::NewYearsEve,
        Self::NewYear,
        Self::Valentines,
        Self::WomensDay,
        Self::MothersDay,
        Self::FathersDay,
        Self::Christmas,
    ];

    #[must_use]
    pub const fn is_national(self) -> bool {
        matches!(
            self,
            Self::Canakkale
                | Self::Sovereignty
                | Self::Labour
                | Self::Youth
                | Self::Democracy
                | Self::Victory
                | Self::Republic
                | Self::AtaturkMemorial
                | Self::Teachers
        )
    }

    /// Days of remembrance are marked quietly and greeted with respect, not celebration.
    #[must_use]
    pub const fn is_remembrance(self) -> bool {
        matches!(
            self,
            Self::Canakkale | Self::Democracy | Self::AtaturkMemorial
        )
    }

    /// Stable key, also accepted by the `preview_civic` file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Canakkale => "canakkale",
            Self::Sovereignty => "sovereignty",
            Self::Labour => "labour",
            Self::Youth => "youth",
            Self::Democracy => "democracy",
            Self::Victory => "victory",
            Self::Republic => "republic",
            Self::AtaturkMemorial => "ataturk",
            Self::Teachers => "teachers",
            Self::NewYearsEve => "newyearseve",
            Self::NewYear => "newyear",
            Self::Valentines => "valentines",
            Self::WomensDay => "womensday",
            Self::MothersDay => "mothersday",
            Self::FathersDay => "fathersday",
            Self::Christmas => "christmas",
        }
    }

    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Canakkale => "CivicDayCanakkale",
            Self::Sovereignty => "CivicDaySovereignty",
            Self::Labour => "CivicDayLabour",
            Self::Youth => "CivicDayYouth",
            Self::Democracy => "CivicDayDemocracy",
            Self::Victory => "CivicDayVictory",
            Self::Republic => "CivicDayRepublic",
            Self::AtaturkMemorial => "CivicDayAtaturkMemorial",
            Self::Teachers => "CivicDayTeachers",
            Self::NewYearsEve => "CivicDayNewYearsEve",
            Self::NewYear => "CivicDayNewYear",
            Self::Valentines => "CivicDayValentines",
            Self::WomensDay => "CivicDayWomensDay",
            Self::MothersDay => "CivicDayMothersDay",
            Self::FathersDay => "CivicDayFathersDay",
            Self::Christmas => "CivicDayChristmas",
        }
    }

    #[must_use]
    pub fn localized(self) -> String {
        loc::t(self.label_key()).to_owned()
    }

    #[must_use]
    pub fn greeting(self) -> String {
        loc::t(if self.is_remembrance() {
            "CivicDayRemember"
        } else {
            "CivicDayCelebrate"
        })
        .to_owned()
    }

    /// Pictograph that replaces the clock face.
    #[must_use]
    pub const fn glyph(self) -> char {
        match self {
            // Anchor: the day is a naval victory.
            Self::Canakkale => '\u{2693}',
            // Balloon: it is also Children's Day.
            Self::Sovereignty => '\u{1F388}',
            // Hammer and wrench.
            Self::Labour => '\u{1F6E0}',
            // Runner: it is also Sports Day.
            Self::Youth => '\u{1F3C3}',
            // Trophy.
            Self::Victory => '\u{1F3C6}',
            // Crescent and star of the national flag.
            Self::Democracy | Self::Republic => '\u{262A}',
            // Remembrance ribbon.
            Self::AtaturkMemorial => '\u{1F397}',
            // Graduation cap.
            Self::Teachers => '\u{1F393}',
            // Clinking glasses.
            Self::NewYearsEve => '\u{1F942}',
            // Fireworks.
            Self::NewYear => '\u{1F386}',
            // Heart with an arrow.
            Self::Valentines => '\u{1F498}',
            // Female sign.
            Self::WomensDay => '\u{2640}',
            // Bouquet.
            Self::MothersDay => '\u{1F490}',
            // Shirt and tie.
            Self::FathersDay => '\u{1F454}',
            // Christmas tree.
            Self::Christmas => '\u{1F384}',
        }
    }

    #[must_use]
    pub const fn color(self) -> Rgb {
        match self {
            Self::AtaturkMemorial => MOURNING_GREY,
            Self::Teachers => (0x60, 0xa5, 0xfa),
            Self::WomensDay => (0xc0, 0x84, 0xfc),
            Self::Valentines => (0xf4, 0x72, 0xb6),
            Self::MothersDay => (0xfb, 0x71, 0x85),
            Self::FathersDay => (0x60, 0xa5, 0xfa),
            Self::NewYearsEve | Self::NewYear => (0xf6, 0xc8, 0x5f),
            Self::Christmas => (0x4a, 0xde, 0x80),
            _ => TURKISH_RED,
        }
    }
}

/// Day of the week, `0` = Sunday (Sakamoto's method).
fn weekday(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let m = month.clamp(1, 12) as usize;
    ((y + y / 4 - y / 100 + y / 400 + T[m - 1] + day as i32).rem_euclid(7)) as u32
}

/// Day of the month of the `nth` Sunday (1-based) of `month`.
fn nth_sunday(year: i32, month: u32, nth: u32) -> u32 {
    let first = (7 - weekday(year, month, 1)) % 7 + 1;
    first + (nth - 1) * 7
}

/// The civic days on a date, national ones first.
#[must_use]
pub fn civic_days_on(
    year: i32,
    month: u32,
    day: u32,
    national: bool,
    world: bool,
) -> Vec<CivicDay> {
    use CivicDay as D;
    let fixed = match (month, day) {
        (3, 18) => Some(D::Canakkale),
        (4, 23) => Some(D::Sovereignty),
        (5, 1) => Some(D::Labour),
        (5, 19) => Some(D::Youth),
        (7, 15) => Some(D::Democracy),
        (8, 30) => Some(D::Victory),
        (10, 29) => Some(D::Republic),
        (11, 10) => Some(D::AtaturkMemorial),
        (11, 24) => Some(D::Teachers),
        (12, 31) => Some(D::NewYearsEve),
        (1, 1) => Some(D::NewYear),
        (2, 14) => Some(D::Valentines),
        (3, 8) => Some(D::WomensDay),
        (12, 25) => Some(D::Christmas),
        _ => None,
    };
    let moving = if month == 5 && day == nth_sunday(year, 5, 2) {
        Some(D::MothersDay)
    } else if month == 6 && day == nth_sunday(year, 6, 3) {
        Some(D::FathersDay)
    } else {
        None
    };
    let mut days: Vec<CivicDay> = [fixed, moving]
        .into_iter()
        .flatten()
        .filter(|d| if d.is_national() { national } else { world })
        .collect();
    days.sort_by_key(|d| !d.is_national());
    days
}

/// The civic day the Clock widget shows today, if its switch is on.
/// `OPENTASKBAR_PREVIEW_DAY` set to a day's key previews that day.
#[must_use]
pub fn active_civic_day(national: bool, world: bool) -> Option<CivicDay> {
    if !national && !world {
        return None;
    }
    #[cfg(not(test))]
    {
        if let Some(day) = crate::telemetry::preview_day()
            .and_then(|key| CivicDay::ALL.into_iter().find(|day| day.key() == key))
            .filter(|day| if day.is_national() { national } else { world })
        {
            return Some(day);
        }
        let info = crate::telemetry::local_clock_info();
        civic_days_on(info.year, info.month, info.day, national, world)
            .into_iter()
            .next()
    }
    #[cfg(test)]
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_and_moving_days_follow_their_switches() {
        assert_eq!(
            civic_days_on(2026, 10, 29, true, false),
            vec![CivicDay::Republic]
        );
        assert_eq!(
            civic_days_on(2026, 10, 29, false, true),
            Vec::<CivicDay>::new()
        );
        assert_eq!(
            civic_days_on(2027, 1, 1, false, true),
            vec![CivicDay::NewYear]
        );
        // Mother's Day 2026 is 10 May, Father's Day 2026 is 21 June.
        assert_eq!(
            civic_days_on(2026, 5, 10, false, true),
            vec![CivicDay::MothersDay]
        );
        assert_eq!(
            civic_days_on(2026, 6, 21, false, true),
            vec![CivicDay::FathersDay]
        );
        assert_eq!(
            civic_days_on(2026, 5, 17, true, true),
            Vec::<CivicDay>::new()
        );
    }

    #[test]
    fn days_of_different_character_have_their_own_glyph() {
        assert_eq!(CivicDay::Christmas.glyph(), '\u{1F384}');
        for (i, a) in CivicDay::ALL.iter().enumerate() {
            for b in &CivicDay::ALL[i + 1..] {
                let both_flag = matches!((a, b), (CivicDay::Democracy, CivicDay::Republic));
                assert_eq!(a.glyph() == b.glyph(), both_flag, "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn every_day_has_a_unique_key_and_remembrance_days_are_quiet() {
        for (i, a) in CivicDay::ALL.iter().enumerate() {
            for b in &CivicDay::ALL[i + 1..] {
                assert_ne!(a.key(), b.key());
            }
        }
        assert!(CivicDay::AtaturkMemorial.is_remembrance());
        assert!(!CivicDay::Republic.is_remembrance());
        assert_eq!(weekday(2026, 12, 11), 5);
    }
}
