// Best-effort async city refresh; dropped entity updates are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
use crate::ui::components::setting_row;
use crate::ui::settings::*;
use crate::widgets::telemetry::{PRAYER_METHODS, auto_prayer_method, prayer_method_key};

/// Resolves a first-open `(ISO alpha-2 country code, city)` suggestion from `settings.weather_city`.
///
/// Trims `weather_city`, splits on its last comma into `(city, country_hint)` and matches an
/// ISO alpha-2 code or country name against the offline country catalogue. For a bare city,
/// consults `country_city::find_cached_country_for_city`. Returns `None` for empty cities,
/// unknown country hints or unresolved bare cities (never falls back to a default country).
pub fn suggest_prayer_location_from_weather(weather_city: &str) -> Option<(String, String)> {
    let trimmed = weather_city.trim();
    if trimmed.is_empty() {
        return None;
    }
    let countries = country_city::countries();
    let find_code = |hint: &str| -> Option<String> {
        let h = hint.trim();
        if h.is_empty() {
            return None;
        }
        countries
            .iter()
            .find(|(code, name)| code.eq_ignore_ascii_case(h) || name.eq_ignore_ascii_case(h))
            .map(|(code, _)| code.clone())
    };
    if let Some((city_raw, country_raw)) = trimmed.rsplit_once(',') {
        let city = city_raw.trim();
        let code = find_code(country_raw)?;
        if city.is_empty() {
            return None;
        }
        return Some((code, city.to_owned()));
    }
    let country_name = country_city::find_cached_country_for_city(trimmed)?;
    let code = find_code(country_name)?;
    Some((code, trimmed.to_owned()))
}

impl SettingsView {
    /// Refreshes the Prayer city list off the UI thread, discarding delayed responses
    /// if the selected country or reload generation changed in the meantime.
    pub(crate) fn refresh_prayer_cities(
        &mut self,
        country_code: String,
        country_name: String,
        cx: &mut Context<Self>,
    ) {
        if country_name.is_empty() {
            return;
        }
        self.prayer_reload_generation = self.prayer_reload_generation.wrapping_add(1);
        let generation = self.prayer_reload_generation;
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_executor()
                .spawn(async move { country_city::fetch_cities(&country_name) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if !fetched.is_empty()
                    && view.prayer_reload_generation == generation
                    && view
                        .settings
                        .prayer_country
                        .eq_ignore_ascii_case(&country_code)
                {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn render_prayer_picker(
        &self,
        t: &UiTheme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let countries = country_city::countries();
        let selected_country_idx = countries
            .iter()
            .position(|(code, _)| code.eq_ignore_ascii_case(&self.settings.prayer_country));
        let country_name = selected_country_idx
            .map(|i| countries[i].1.clone())
            .unwrap_or_default();

        let country_opts: Vec<DropdownOption> = countries
            .iter()
            .map(|(code, name)| {
                let entity = cx.entity().downgrade();
                let code_val = code.clone();
                let name_val = name.clone();
                let selected = self.settings.prayer_country.eq_ignore_ascii_case(&code_val);
                DropdownOption {
                    label: SharedString::from(name.clone()),
                    flag_path: country_flag_path(name).or_else(|| country_flag_path(code)),
                    glyph: None,
                    selected,
                    on_select: std::rc::Rc::new(move |_win, app| {
                        let _ = entity.update(app, |this, cx| {
                            this.open_dropdown = None;
                            this.prayer_country_picker.clear();
                            this.prayer_city_picker.clear();
                            if !this.settings.prayer_country.eq_ignore_ascii_case(&code_val) {
                                // Country change clears dependent city selection atomically.
                                this.settings.prayer_country.clone_from(&code_val);
                                this.settings.prayer_city.clear();
                                this.auto_save(cx);
                            }
                            this.refresh_prayer_cities(code_val.clone(), name_val.clone(), cx);
                            cx.notify();
                        });
                    }),
                }
            })
            .collect();

        let mut cities = if country_name.is_empty() {
            Vec::new()
        } else {
            country_city::cities(&country_name)
        };
        let saved_city = self.settings.prayer_city.trim();
        if !saved_city.is_empty() && !cities.iter().any(|c| c.eq_ignore_ascii_case(saved_city)) {
            cities.push(saved_city.to_owned());
        }
        // Allow typed custom cities when remote lookup is unavailable or omits a town.
        let typed_city = self.prayer_city_picker.query.trim();
        if !country_name.is_empty()
            && !typed_city.is_empty()
            && !cities.iter().any(|c| c.eq_ignore_ascii_case(typed_city))
        {
            cities.push(typed_city.to_owned());
        }

        let city_opts: Vec<DropdownOption> = cities
            .into_iter()
            .map(|city| {
                let entity = cx.entity().downgrade();
                let selected = !saved_city.is_empty() && city.eq_ignore_ascii_case(saved_city);
                let city_val = city.clone();
                DropdownOption {
                    label: SharedString::from(city),
                    flag_path: None,
                    glyph: None,
                    selected,
                    on_select: std::rc::Rc::new(move |_win, app| {
                        let _ = entity.update(app, |this, cx| {
                            this.open_dropdown = None;
                            this.prayer_city_picker.clear();
                            this.settings.prayer_city.clone_from(&city_val);
                            this.auto_save(cx);
                            cx.notify();
                        });
                    }),
                }
            })
            .collect();

        let auto_label = if self.settings.prayer_country.trim().is_empty() {
            loc::t("PrayerMethodAuto")
        } else if let Some(key) =
            prayer_method_key(auto_prayer_method(&self.settings.prayer_country))
        {
            format!("{} · {}", loc::t("PrayerMethodAuto"), loc::t(key))
        } else {
            loc::t("PrayerMethodAuto")
        };
        let mut methods = vec![(auto_label, None)];
        methods.extend(
            PRAYER_METHODS
                .iter()
                .map(|(id, key)| (loc::t(key), Some(*id))),
        );
        let method = self.enum_dropdown(
            "prayer-method",
            t,
            methods,
            self.settings.prayer_method,
            |view, m, cx| {
                view.settings.prayer_method = m;
                view.auto_save(cx);
            },
            cx,
        );

        let mut rows = Vec::new();
        // First-open suggestion from Weather city: displayed only while unconfigured and
        // persisted strictly upon explicit user confirmation.
        if self.settings.prayer_country.trim().is_empty()
            && self.settings.prayer_city.trim().is_empty()
            && let Some((s_code, s_city)) =
                suggest_prayer_location_from_weather(&self.settings.weather_city)
        {
            let s_country_name = countries
                .iter()
                .find(|(code, _)| code.eq_ignore_ascii_case(&s_code))
                .map_or_else(|| s_code.clone(), |(_, name)| name.clone());
            let suggestion_text = format!("{s_city}, {s_country_name}");
            let code_for_apply = s_code;
            let city_for_apply = s_city;
            let name_for_fetch = s_country_name;
            rows.push(
                setting_row_desc(
                    t,
                    Some("\u{E81D}"),
                    loc::t("PrayerChooseCity"),
                    suggestion_text,
                    button(
                        "btn-prayer-apply-suggestion",
                        t,
                        loc::t("Apply"),
                        ButtonVariant::Primary,
                        cx.listener(move |this, _, _, cx| {
                            this.settings.prayer_country.clone_from(&code_for_apply);
                            this.settings.prayer_city.clone_from(&city_for_apply);
                            this.auto_save(cx);
                            this.refresh_prayer_cities(
                                code_for_apply.clone(),
                                name_for_fetch.clone(),
                                cx,
                            );
                        }),
                    ),
                )
                .into_any_element(),
            );
        }

        rows.push(self.target_row(
            "PrayerCountryLabel",
            t,
            Some("\u{E774}"),
            loc::t("PrayerCountryLabel"),
            self.make_searchable_dropdown(
                "prayer-country",
                t,
                &self.prayer_country_picker_focus,
                &country_opts,
                cx,
            ),
        ));
        rows.push(self.target_row(
            "PrayerCityLabel",
            t,
            Some("\u{E707}"),
            loc::t("PrayerCityLabel"),
            self.make_searchable_dropdown(
                "prayer-city",
                t,
                &self.prayer_city_picker_focus,
                &city_opts,
                cx,
            ),
        ));
        rows.push(self.target_row(
            "PrayerMethodLabel",
            t,
            Some("\u{E823}"),
            loc::t("PrayerMethodLabel"),
            method,
        ));
        rows.push(
            setting_row(
                t,
                Some("\u{E916}"),
                loc::t("PrayerCountdownHours"),
                self.extra_bool_switch(
                    "prayer-countdown-hours",
                    t,
                    widgets::telemetry::PRAYER_COUNTDOWN_HOURS_SETTING,
                    false,
                    cx,
                ),
            )
            .into_any_element(),
        );
        let reminder = self.bool_switch(
            "prayer-reminders",
            t,
            self.settings.prayer_reminder_enabled,
            |s| &mut s.prayer_reminder_enabled,
            cx,
        );
        rows.push(self.target_row(
            "PrayerReminders",
            t,
            Some("\u{EA8F}"),
            loc::t("PrayerReminders"),
            reminder,
        ));

        if self.settings.prayer_reminder_enabled {
            let options = [
                ("PrayerReminderAtTime", 0),
                ("PrayerReminderLead5", 5),
                ("PrayerReminderLead10", 10),
                ("PrayerReminderLead15", 15),
            ]
            .map(|(key, v)| (loc::t(key), v))
            .to_vec();
            let lead = self.enum_dropdown(
                "prayer-lead",
                t,
                options,
                self.settings.prayer_reminder_lead_minutes,
                |view, v, cx| {
                    view.settings.prayer_reminder_lead_minutes = v;
                    view.auto_save(cx);
                },
                cx,
            );
            rows.push(self.target_row(
                "PrayerReminderAtTime",
                t,
                Some("\u{E916}"),
                loc::t("PrayerReminderAtTime"),
                lead,
            ));
        }

        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_city_handoff_resolves_iso_country_and_cached_bare_city() {
        assert_eq!(
            suggest_prayer_location_from_weather("Ankara, TR"),
            Some(("TR".to_owned(), "Ankara".to_owned()))
        );
        assert_eq!(
            suggest_prayer_location_from_weather("  Istanbul, Turkey  "),
            Some(("TR".to_owned(), "Istanbul".to_owned()))
        );
        assert_eq!(
            suggest_prayer_location_from_weather("Istanbul"),
            Some(("TR".to_owned(), "Istanbul".to_owned()))
        );
        // Unknown hint, empty city or unresolved bare city stay empty (no default-country fallback).
        assert_eq!(suggest_prayer_location_from_weather(""), None);
        assert_eq!(suggest_prayer_location_from_weather("   "), None);
        assert_eq!(suggest_prayer_location_from_weather(", TR"), None);
        assert_eq!(
            suggest_prayer_location_from_weather("Atlantis, NowhereLand"),
            None
        );
        assert_eq!(
            suggest_prayer_location_from_weather("UnresolvedBareTownXYZ"),
            None
        );
    }
}
