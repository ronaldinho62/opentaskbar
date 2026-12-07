use super::DockSettings;
use serde_json::{Value, json};

const SETTINGS_KEY: &str = "OpenTaskbarGettingStarted";
pub const GETTING_STARTED_STEP_COUNT: u8 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GettingStartedState {
    #[default]
    NotStarted,
    InProgress {
        step: u8,
    },
    Completed,
    Skipped,
}

impl DockSettings {
    pub fn getting_started_state(&self) -> GettingStartedState {
        let Some(value) = self.extra.get(SETTINGS_KEY).and_then(Value::as_object) else {
            return GettingStartedState::NotStarted;
        };

        match value.get("state").and_then(Value::as_str) {
            Some("in_progress") => {
                let Some(step) = value.get("step").and_then(Value::as_u64) else {
                    return GettingStartedState::NotStarted;
                };
                GettingStartedState::InProgress {
                    step: step.min(u64::from(GETTING_STARTED_STEP_COUNT - 1)) as u8,
                }
            }
            Some("completed") => GettingStartedState::Completed,
            Some("skipped") => GettingStartedState::Skipped,
            _ => GettingStartedState::NotStarted,
        }
    }

    pub fn set_getting_started_state(&mut self, state: GettingStartedState) {
        match state {
            GettingStartedState::NotStarted => {
                self.extra.remove(SETTINGS_KEY);
            }
            GettingStartedState::InProgress { step } => {
                self.extra.insert(
                    SETTINGS_KEY.to_owned(),
                    json!({
                        "state": "in_progress",
                        "step": step.min(GETTING_STARTED_STEP_COUNT - 1),
                    }),
                );
            }
            GettingStartedState::Completed => {
                self.extra
                    .insert(SETTINGS_KEY.to_owned(), json!({ "state": "completed" }));
            }
            GettingStartedState::Skipped => {
                self.extra
                    .insert(SETTINGS_KEY.to_owned(), json!({ "state": "skipped" }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn getting_started_progress_round_trips_and_clamps_to_last_step() {
        let mut settings = DockSettings::default();
        settings.set_getting_started_state(GettingStartedState::InProgress { step: 42 });

        let encoded = serde_json::to_string(&settings).expect("serialize settings");
        let restored: DockSettings = serde_json::from_str(&encoded).expect("deserialize settings");

        assert_eq!(
            restored.getting_started_state(),
            GettingStartedState::InProgress { step: 7 }
        );
    }

    #[test]
    fn completed_and_skipped_outcomes_remain_distinct() {
        let mut settings = DockSettings::default();
        settings.set_getting_started_state(GettingStartedState::Completed);
        assert_eq!(
            settings.getting_started_state(),
            GettingStartedState::Completed
        );

        settings.set_getting_started_state(GettingStartedState::Skipped);
        assert_eq!(
            settings.getting_started_state(),
            GettingStartedState::Skipped
        );
    }

    #[test]
    fn invalid_getting_started_state_is_not_resumed() {
        let mut settings = DockSettings::default();
        settings.extra.insert(
            SETTINGS_KEY.to_owned(),
            json!({ "state": "in_progress", "step": -1 }),
        );

        assert_eq!(
            settings.getting_started_state(),
            GettingStartedState::NotStarted
        );
    }
}
