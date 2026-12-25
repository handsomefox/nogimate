//! The status lines under the profile and the charge limit. They keep apart
//! what was read from the firmware and what nogimate only remembers writing.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use nogimate_core::{
    ApplyRecord, ChargeLimit, ChargeState, FanMode, FirmwareError, Outcome, PowerSource, Profile,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Plain,
    Muted,
    Warning,
    Danger,
}

pub(crate) type Line = (Tone, String);

/// What the window knows about the profile.
pub(crate) struct ProfileStatus<'a> {
    pub(crate) chosen: Option<Profile>,
    pub(crate) record: Option<&'a ApplyRecord<Profile>>,
    pub(crate) fan_mode: &'a Result<FanMode, FirmwareError>,
    pub(crate) source: Option<PowerSource>,
    pub(crate) started_at: u64,
}

pub(crate) fn profile(status: &ProfileStatus<'_>, clock: &Clock) -> Vec<Line> {
    let mut lines = Vec::new();
    match (status.chosen, status.record) {
        (None, _) => lines.push((
            Tone::Muted,
            "No profile chosen yet, so nogimate has not changed one.".to_owned(),
        )),
        (Some(chosen), None) => lines.push((
            Tone::Warning,
            format!("{} is chosen but was never applied.", chosen.label()),
        )),
        (Some(_), Some(record)) => lines.push(profile_record(record, status.started_at, clock)),
    }
    if let (Some(chosen), Some(source)) = (status.chosen, status.source)
        && !chosen.allowed_on(source)
    {
        lines.push((
            Tone::Warning,
            format!(
                "{} runs only on the power adapter. {} stands in until you connect it.",
                chosen.label(),
                chosen.effective(source).label()
            ),
        ));
    }
    lines.push(fan_curve(status));
    lines
}

fn profile_record(record: &ApplyRecord<Profile>, started_at: u64, clock: &Clock) -> Line {
    let name = record.applied.label();
    let when = clock.format(record.at);
    match &record.outcome {
        Outcome::Failed(error) => (
            Tone::Danger,
            format!("{name} was not fully applied at {when}: {error}"),
        ),
        Outcome::Applied if record.is_from_earlier_start(started_at) => (
            Tone::Warning,
            format!(
                "{name} was last applied at {when}, before Windows started. \
                 Its power limits are reset by a restart. Choose it again to apply it."
            ),
        ),
        Outcome::Applied => (
            Tone::Plain,
            format!("{name} last applied at {when}, {}.", record.trigger.label()),
        ),
    }
}

fn fan_curve(status: &ProfileStatus<'_>) -> Line {
    let applied = status
        .record
        // A restart resets the fan curve, which is no surprise.
        .filter(|record| {
            record.outcome == Outcome::Applied && !record.is_from_earlier_start(status.started_at)
        })
        .map(|record| record.applied);
    match status.fan_mode {
        Ok(FanMode::Profile(found)) if applied.is_none_or(|applied| applied == *found) => (
            Tone::Muted,
            format!("Fan curve in the firmware: {}.", found.label()),
        ),
        Ok(FanMode::Profile(found)) => (
            Tone::Warning,
            format!(
                "The firmware now runs the {} fan curve. Something else changed it.",
                found.label()
            ),
        ),
        Ok(FanMode::Other {
            fixed,
            step,
            auto,
            quiet,
        }) => (
            Tone::Warning,
            format!(
                "The fans are in a mode no profile uses \
                 (fixed {fixed}, step {step}, auto {auto}, quiet {quiet})."
            ),
        ),
        Err(error) => (Tone::Danger, format!("Fan curve not readable: {error}")),
    }
}

pub(crate) fn charge_limit(
    chosen: Option<ChargeLimit>,
    record: Option<&ApplyRecord<ChargeLimit>>,
    state: &Result<ChargeState, FirmwareError>,
    clock: &Clock,
) -> Vec<Line> {
    let mut lines = vec![match state {
        Ok(ChargeState::Full) => (Tone::Plain, "The firmware charges to full.".to_owned()),
        Ok(ChargeState::StopsAt(percent)) => (
            Tone::Plain,
            format!("The firmware stops charging at {percent}%."),
        ),
        Ok(ChargeState::Unknown { policy, stop }) => (
            Tone::Warning,
            format!(
                "The firmware holds a setting nogimate does not know \
                 (policy {policy}, stop {stop}%)."
            ),
        ),
        Err(error) => (Tone::Danger, format!("Charge limit not readable: {error}")),
    }];
    if let Some(record) = record
        && let Outcome::Failed(error) = &record.outcome
    {
        lines.push((
            Tone::Danger,
            format!(
                "{}% was not applied at {}: {error}",
                record.chosen.percent(),
                clock.format(record.at)
            ),
        ));
    } else if let (Some(chosen), Ok(state)) = (chosen, state)
        && !state.matches(chosen)
    {
        lines.push((
            Tone::Warning,
            format!(
                "You chose {}%, but the firmware does not hold it. Choose it again to apply it.",
                chosen.percent()
            ),
        ));
    }
    lines
}

/// Formats times of day, with the date when it is not today's.
pub(crate) struct Clock {
    now: Timestamp,
    zone: TimeZone,
}

impl Clock {
    pub(crate) fn system() -> Self {
        Self {
            now: Timestamp::now(),
            zone: TimeZone::system(),
        }
    }

    fn format(&self, seconds: u64) -> String {
        let Some(time) = i64::try_from(seconds)
            .ok()
            .and_then(|seconds| Timestamp::from_second(seconds).ok())
        else {
            return "an unknown time".to_owned();
        };
        let time = time.to_zoned_datetime(self.zone.clone());
        let today = self.now.to_zoned_datetime(self.zone.clone()).date();
        let format = if time.date() == today {
            "%H:%M"
        } else {
            "%Y-%m-%d %H:%M"
        };
        time.strftime(format).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nogimate_core::Trigger;

    /// 2026-12-26 12:00 UTC.
    const NOON: u64 = 1_798_286_400;

    fn clock() -> Clock {
        Clock {
            now: Timestamp::from_second(NOON.cast_signed()).expect("valid"),
            zone: TimeZone::UTC,
        }
    }

    fn record(applied: Profile, outcome: Outcome) -> ApplyRecord<Profile> {
        ApplyRecord {
            chosen: Profile::Performance,
            applied,
            source: PowerSource::Adapter,
            trigger: Trigger::Wake,
            at: NOON - 3600,
            outcome,
        }
    }

    fn lines(
        record: &ApplyRecord<Profile>,
        fan: FanMode,
        source: PowerSource,
        started_at: u64,
    ) -> Vec<Line> {
        profile(
            &ProfileStatus {
                chosen: Some(record.chosen),
                record: Some(record),
                fan_mode: &Ok(fan),
                source: Some(source),
                started_at,
            },
            &clock(),
        )
    }

    #[test]
    fn an_applied_profile_is_only_remembered() {
        let record = record(Profile::Performance, Outcome::Applied);
        let fan = FanMode::Profile(Profile::Performance);
        assert_eq!(
            lines(&record, fan, PowerSource::Adapter, 0),
            [
                (
                    Tone::Plain,
                    "Performance last applied at 11:00, after waking.".to_owned()
                ),
                (
                    Tone::Muted,
                    "Fan curve in the firmware: Performance.".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn a_restart_makes_the_record_stale() {
        let record = record(Profile::Performance, Outcome::Applied);
        let fan = FanMode::Profile(Profile::Balanced);
        let lines = lines(&record, fan, PowerSource::Adapter, NOON - 60);
        assert_eq!(lines[0].0, Tone::Warning);
        assert!(lines[0].1.contains("before Windows started"));
        assert_eq!(lines[1].0, Tone::Muted);
    }

    #[test]
    fn a_changed_fan_curve_is_pointed_out() {
        let record = record(Profile::Performance, Outcome::Applied);
        let fan = FanMode::Profile(Profile::Balanced);
        let lines = lines(&record, fan, PowerSource::Adapter, 0);
        assert_eq!(lines[1].0, Tone::Warning);
        assert!(lines[1].1.contains("Something else changed it"));
    }

    #[test]
    fn battery_power_explains_the_stand_in() {
        let record = record(Profile::Balanced, Outcome::Applied);
        let fan = FanMode::Profile(Profile::Balanced);
        let lines = lines(&record, fan, PowerSource::Battery, 0);
        assert!(lines[1].1.contains("Balanced stands in"));
        assert_eq!(lines[2].0, Tone::Muted);
    }

    #[test]
    fn a_failure_is_shown() {
        let record = record(Profile::Performance, Outcome::Failed("no".to_owned()));
        let fan = FanMode::Profile(Profile::Balanced);
        let lines = lines(&record, fan, PowerSource::Adapter, 0);
        assert_eq!(
            lines[0],
            (
                Tone::Danger,
                "Performance was not fully applied at 11:00: no".to_owned()
            )
        );
    }

    #[test]
    fn a_changed_charge_limit_is_pointed_out() {
        let lines = charge_limit(
            Some(ChargeLimit::Eighty),
            None,
            &Ok(ChargeState::Full),
            &clock(),
        );
        assert_eq!(lines[0].0, Tone::Plain);
        assert_eq!(lines[1].0, Tone::Warning);
        let lines = charge_limit(
            Some(ChargeLimit::Eighty),
            None,
            &Ok(ChargeState::StopsAt(80)),
            &clock(),
        );
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn other_days_carry_their_date() {
        assert_eq!(clock().format(NOON - 86_400), "2026-12-25 12:00");
    }
}
