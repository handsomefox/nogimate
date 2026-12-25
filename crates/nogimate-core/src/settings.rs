//! What the user chose, and what was last applied.

use serde::{Deserialize, Serialize};

use crate::charge::ChargeLimit;
use crate::profile::{PowerSource, Profile};
use crate::reapply::Trigger;

/// The user's choices. Nothing is written to the firmware until there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub profile: Option<Profile>,
    pub charge_limit: Option<ChargeLimit>,
    /// Whether the choices go back after start-up, wake, and a change of
    /// power source while the window is closed.
    pub background: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            profile: None,
            charge_limit: None,
            background: true,
        }
    }
}

impl Settings {
    /// Whether there is anything to reapply.
    #[must_use]
    pub const fn has_choice(&self) -> bool {
        self.profile.is_some() || self.charge_limit.is_some()
    }
}

/// How an attempt to apply a choice ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Applied,
    Failed(String),
}

/// One attempt to apply a choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyRecord<T> {
    /// What the user chose.
    pub chosen: T,
    /// What was written.
    pub applied: T,
    pub source: PowerSource,
    pub trigger: Trigger,
    /// Unix time in seconds.
    pub at: u64,
    pub outcome: Outcome,
}

impl<T> ApplyRecord<T> {
    /// Whether the record is from before the last start of Windows, which
    /// resets the power half of a profile.
    #[must_use]
    pub const fn is_from_earlier_start(&self, started: u64) -> bool {
        self.at < started
    }
}

/// The last attempts, shared by the window and the background copy.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Records {
    pub profile: Option<ApplyRecord<Profile>>,
    pub charge_limit: Option<ApplyRecord<ChargeLimit>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_keep_their_saved_form() {
        let settings = Settings {
            profile: Some(Profile::Performance),
            charge_limit: Some(ChargeLimit::Eighty),
            background: false,
        };
        let text = r#"{"profile":"performance","charge_limit":80,"background":false}"#;
        assert_eq!(serde_json::to_string(&settings).expect("saves"), text);
        assert_eq!(
            serde_json::from_str::<Settings>(text).expect("loads"),
            settings
        );
        assert_eq!(
            serde_json::from_str::<Settings>("{}").expect("loads"),
            Settings::default()
        );
    }

    #[test]
    fn records_survive_a_round_trip() {
        let records = Records {
            profile: Some(ApplyRecord {
                chosen: Profile::Performance,
                applied: Profile::Balanced,
                source: PowerSource::Battery,
                trigger: Trigger::PowerSource,
                at: 100,
                outcome: Outcome::Failed("no".to_owned()),
            }),
            charge_limit: None,
        };
        let text = serde_json::to_string(&records).expect("saves");
        assert_eq!(
            serde_json::from_str::<Records>(&text).expect("loads"),
            records
        );
    }
}
