//! Religious, national and world days as the Clock and Prayer widgets show them.

use crate::civic_days::{CivicDay, active_civic_day};
use crate::telemetry::{self, ReligiousDayKind};
use crate::{
    CLOCK_NATIONAL_DAYS_SETTING, CLOCK_RELIGIOUS_DAYS_SETTING, CLOCK_WORLD_DAYS_SETTING,
    setting_bool,
};
use opentaskbar_core::settings::DockSettings;
use opentaskbar_design::Rgb;
use opentaskbar_ui::atmosphere::SpecialDayMotif;

/// Crescent glyph and gold tone of a kandil.
pub(crate) const KANDIL_MARK: (char, Rgb) = ('\u{E708}', (0xf6, 0xc8, 0x5f));

/// Religious days under way. Unit tests never see one, so they do not depend on the date
/// or on files on the machine running them.
fn religious_days_now() -> Vec<ReligiousDayKind> {
    #[cfg(not(test))]
    return telemetry::current_religious_days();
    #[cfg(test)]
    Vec::new()
}

/// Look of a religious day.
fn motif(kind: ReligiousDayKind) -> SpecialDayMotif {
    use ReligiousDayKind as K;
    match kind {
        k if k.is_kandil() => SpecialDayMotif::Kandil,
        K::RamadanBayram(_) | K::SacrificeBayram(_) | K::RamadanEve | K::SacrificeEve => {
            SpecialDayMotif::Bayram
        }
        K::RamadanStart => SpecialDayMotif::Ramadan,
        _ => SpecialDayMotif::Hijri,
    }
}

/// The most important look among `days`: a kandil, then a bayram (or its eve), the start of
/// Ramadan, then the Hijri days.
fn leading_motif(days: impl IntoIterator<Item = ReligiousDayKind>) -> Option<SpecialDayMotif> {
    days.into_iter().map(motif).min_by_key(|motif| *motif as u8)
}

/// Look of the religious day under way.
pub(crate) fn active_special_day() -> Option<SpecialDayMotif> {
    leading_motif(religious_days_now())
}

/// The observed days the user switched on for the Clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ClockDays {
    pub special_day: Option<SpecialDayMotif>,
    pub kandil: Option<ReligiousDayKind>,
    pub civic: Option<CivicDay>,
}

impl ClockDays {
    pub(crate) fn active(settings: &DockSettings) -> Self {
        let religious = if setting_bool(settings, CLOCK_RELIGIOUS_DAYS_SETTING, false) {
            religious_days_now()
        } else {
            Vec::new()
        };
        Self {
            kandil: religious.iter().copied().find(|kind| kind.is_kandil()),
            special_day: leading_motif(religious),
            civic: active_civic_day(
                setting_bool(settings, CLOCK_NATIONAL_DAYS_SETTING, false),
                setting_bool(settings, CLOCK_WORLD_DAYS_SETTING, false),
            ),
        }
    }

    /// Glyph and colour that replace the clock's own; a kandil comes before a civic day.
    pub(crate) fn mark(self) -> Option<(char, Rgb)> {
        self.kandil
            .map(|_| KANDIL_MARK)
            .or_else(|| self.civic.map(|day| (day.glyph(), day.color())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kandil_leads_the_other_religious_days_and_the_civic_day() {
        use ReligiousDayKind as K;
        assert_eq!(
            leading_motif([K::HijriNewYear, K::RamadanStart, K::Regaip]),
            Some(SpecialDayMotif::Kandil)
        );
        assert_eq!(
            leading_motif([K::RamadanStart, K::SacrificeEve]),
            Some(SpecialDayMotif::Bayram)
        );
        assert_eq!(leading_motif([]), None);

        let civic = ClockDays {
            civic: Some(CivicDay::Republic),
            ..ClockDays::default()
        };
        assert_eq!(
            civic.mark(),
            Some((CivicDay::Republic.glyph(), CivicDay::Republic.color()))
        );
        let kandil = ClockDays {
            kandil: Some(K::Regaip),
            ..civic
        };
        assert_eq!(kandil.mark(), Some(KANDIL_MARK));
        assert_eq!(ClockDays::default().mark(), None);
    }
}
