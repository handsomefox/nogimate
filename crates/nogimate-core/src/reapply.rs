//! Applying the user's choices, and deciding when they have to go back.

use serde::{Deserialize, Serialize};

use crate::charge::ChargeLimit;
use crate::firmware::{Firmware, FirmwareError};
use crate::profile::{PowerSource, Profile};
use crate::settings::{ApplyRecord, Outcome, Records, Settings};

/// Why a choice was applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// The user picked it in the window.
    Chosen,
    /// The background copy started, which happens at sign-in.
    Start,
    Wake,
    /// The power adapter was connected or removed.
    PowerSource,
}

impl Trigger {
    /// The trigger as the end of "applied at 14:02, …".
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Chosen => "when you chose it",
            Self::Start => "when nogimate started",
            Self::Wake => "after waking",
            Self::PowerSource => "after a power source change",
        }
    }
}

/// A notification from Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent {
    Resume,
    /// Whether the laptop runs on external power.
    ExternalPower(bool),
    /// Whether the display is on.
    Display(bool),
}

/// Turns Windows' notifications into triggers.
///
/// Windows reports the current power source and display state as soon as a
/// program asks for them, so the first of each only sets the baseline. The
/// laptop has no S3 sleep, only Modern Standby, so the display coming back on
/// counts as a wake too, in case no resume notification arrives.
#[derive(Debug, Default)]
pub struct Triggers {
    external_power: Option<bool>,
    display: Option<bool>,
}

impl Triggers {
    pub fn observe(&mut self, event: PowerEvent) -> Option<Trigger> {
        match event {
            PowerEvent::Resume => Some(Trigger::Wake),
            PowerEvent::ExternalPower(now) => {
                let before = self.external_power.replace(now);
                (before.is_some_and(|before| before != now)).then_some(Trigger::PowerSource)
            }
            PowerEvent::Display(now) => {
                let before = self.display.replace(now);
                (before == Some(false) && now).then_some(Trigger::Wake)
            }
        }
    }
}

/// The part of the settings to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Profile,
    ChargeLimit,
    Both,
}

/// Applies the chosen settings and records each attempt in `records`. A
/// choice the user has not made is left alone.
///
/// A failed profile does not keep the charge limit from being applied.
pub fn apply(
    firmware: &impl Firmware,
    settings: Settings,
    choice: Choice,
    source: PowerSource,
    trigger: Trigger,
    now: u64,
    records: &mut Records,
) {
    if matches!(choice, Choice::Profile | Choice::Both)
        && let Some(chosen) = settings.profile
    {
        let applied = chosen.effective(source);
        let outcome = outcome("profile", applied.label(), applied.apply(firmware));
        records.profile = Some(ApplyRecord {
            chosen,
            applied,
            source,
            trigger,
            at: now,
            outcome,
        });
    }
    if matches!(choice, Choice::ChargeLimit | Choice::Both)
        && let Some(limit) = settings.charge_limit
    {
        let name = format!("{}%", limit.percent());
        let outcome = outcome("charge limit", &name, limit.apply(firmware));
        records.charge_limit = Some(ApplyRecord {
            chosen: limit,
            applied: limit,
            source,
            trigger,
            at: now,
            outcome,
        });
    }
}

fn outcome(what: &str, name: &str, result: Result<(), FirmwareError>) -> Outcome {
    match result {
        Ok(()) => {
            tracing::info!("applied the {what} {name}");
            Outcome::Applied
        }
        Err(error) => {
            tracing::error!(%error, "could not apply the {what} {name}");
            Outcome::Failed(error.to_string())
        }
    }
}

/// Whether everything chosen was already applied for `source` at or after
/// `since`. The window and the background copy both hear about a wake, and
/// the second one has nothing left to do.
#[must_use]
pub fn already_done(
    settings: Settings,
    records: &Records,
    source: PowerSource,
    since: u64,
) -> bool {
    fn done<T: PartialEq>(
        chosen: Option<T>,
        record: Option<&ApplyRecord<T>>,
        source: PowerSource,
        since: u64,
    ) -> bool {
        chosen.is_none_or(|chosen| {
            record.is_some_and(|record| {
                record.chosen == chosen
                    && record.source == source
                    && record.at >= since
                    && record.outcome == Outcome::Applied
            })
        })
    }
    done::<Profile>(settings.profile, records.profile.as_ref(), source, since)
        && done::<ChargeLimit>(
            settings.charge_limit,
            records.charge_limit.as_ref(),
            source,
            since,
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charge::{self, ChargeState};
    use crate::firmware::Setter;
    use crate::sim::SimFirmware;

    const CHOSEN: Settings = Settings {
        profile: Some(Profile::Performance),
        charge_limit: Some(ChargeLimit::Eighty),
        background: true,
    };

    fn run(firmware: &SimFirmware, settings: Settings, source: PowerSource) -> Records {
        let mut records = Records::default();
        apply(
            firmware,
            settings,
            Choice::Both,
            source,
            Trigger::Wake,
            50,
            &mut records,
        );
        records
    }

    #[test]
    fn without_a_choice_nothing_is_written() {
        let firmware = SimFirmware::new();
        let records = run(&firmware, Settings::default(), PowerSource::Adapter);
        assert_eq!(firmware.writes(), []);
        assert_eq!(records, Records::default());
    }

    #[test]
    fn on_battery_performance_becomes_balanced_and_stays_chosen() {
        let firmware = SimFirmware::new();
        let record = run(&firmware, CHOSEN, PowerSource::Battery)
            .profile
            .expect("recorded");
        assert_eq!(record.chosen, Profile::Performance);
        assert_eq!(record.applied, Profile::Balanced);
        assert_eq!(firmware.writes()[0], (Setter::PowerMode, 1));
    }

    #[test]
    fn a_failed_profile_does_not_block_the_charge_limit() {
        let firmware = SimFirmware::new();
        firmware.fail(Setter::PowerMode);
        let records = run(&firmware, CHOSEN, PowerSource::Adapter);
        assert!(matches!(
            records.profile.expect("recorded").outcome,
            Outcome::Failed(_)
        ));
        assert_eq!(charge::read(&firmware), Ok(ChargeState::StopsAt(80)));
        assert_eq!(
            records.charge_limit.expect("recorded").outcome,
            Outcome::Applied
        );
    }

    #[test]
    fn only_changes_trigger() {
        let mut triggers = Triggers::default();
        assert_eq!(triggers.observe(PowerEvent::ExternalPower(true)), None);
        assert_eq!(triggers.observe(PowerEvent::Display(true)), None);
        assert_eq!(triggers.observe(PowerEvent::ExternalPower(true)), None);
        assert_eq!(
            triggers.observe(PowerEvent::ExternalPower(false)),
            Some(Trigger::PowerSource)
        );
        assert_eq!(triggers.observe(PowerEvent::Display(false)), None);
        assert_eq!(
            triggers.observe(PowerEvent::Display(true)),
            Some(Trigger::Wake)
        );
        assert_eq!(triggers.observe(PowerEvent::Resume), Some(Trigger::Wake));
    }

    #[test]
    fn a_second_copy_skips_only_finished_work() {
        let firmware = SimFirmware::new();
        let records = run(&firmware, CHOSEN, PowerSource::Adapter);
        assert!(already_done(CHOSEN, &records, PowerSource::Adapter, 50));
        assert!(!already_done(CHOSEN, &records, PowerSource::Adapter, 51));
        assert!(!already_done(CHOSEN, &records, PowerSource::Battery, 50));
        let quiet = Settings {
            profile: Some(Profile::Quiet),
            ..CHOSEN
        };
        assert!(!already_done(quiet, &records, PowerSource::Adapter, 50));
        firmware.fail(Setter::PowerMode);
        let failed = run(&firmware, CHOSEN, PowerSource::Adapter);
        assert!(!already_done(CHOSEN, &failed, PowerSource::Adapter, 50));
    }
}
