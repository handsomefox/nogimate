//! Applying the choices, shared by the window and the background copy.

use std::time::{Duration, Instant};

use nogimate_core::reapply::{self, already_done};
use nogimate_core::{Choice, Firmware, PowerEvent, Trigger, Triggers};
use nogimate_platform as platform;

/// How long after the last power event the choices go back. The EC and the
/// NVIDIA driver need a moment after waking, and one change of power source
/// can raise several events.
const SETTLE: Duration = Duration::from_secs(4);

/// Applies the saved choices and records how it went. With `since`, does
/// nothing when the other copy already applied them at or after that time.
///
/// # Errors
/// Returns an error when nothing could be attempted. A failed attempt is not
/// an error here: the records hold it.
pub(crate) fn apply_saved(
    firmware: &impl Firmware,
    choice: Choice,
    trigger: Trigger,
    since: Option<u64>,
) -> Result<(), String> {
    let _lock = platform::FirmwareLock::acquire()?;
    let settings = platform::load_settings();
    if !settings.has_choice() {
        return Ok(());
    }
    let source = platform::power_source(firmware)?;
    let mut records = platform::load_records();
    if since.is_some_and(|since| already_done(settings, &records, source, since)) {
        tracing::info!(?trigger, "the other copy already applied the choices");
        return Ok(());
    }
    reapply::apply(
        firmware,
        settings,
        choice,
        source,
        trigger,
        platform::now(),
        &mut records,
    );
    platform::save_records(&records)
}

/// A reapply that waits for the laptop to settle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pending {
    trigger: Trigger,
    /// When the first event of the group arrived, in Unix seconds.
    since: u64,
    due: Instant,
}

/// Collects power events into one reapply.
#[derive(Debug, Default)]
pub(crate) struct Schedule {
    triggers: Triggers,
    pending: Option<Pending>,
}

impl Schedule {
    pub(crate) fn observe(&mut self, event: PowerEvent, now: u64, clock: Instant) {
        let Some(trigger) = self.triggers.observe(event) else {
            return;
        };
        tracing::info!(?event, ?trigger, "power event");
        let since = self.pending.map_or(now, |pending| pending.since);
        self.pending = Some(Pending {
            trigger,
            since,
            due: clock + SETTLE,
        });
    }

    /// How long until the pending reapply is due.
    pub(crate) fn wait(&self, clock: Instant) -> Option<Duration> {
        self.pending
            .map(|pending| pending.due.saturating_duration_since(clock))
    }

    /// Takes the pending reapply once it is due: its trigger, and since when
    /// a reapply by the other copy makes it unnecessary.
    pub(crate) fn take_due(&mut self, clock: Instant) -> Option<(Trigger, u64)> {
        let pending = self.pending.filter(|pending| pending.due <= clock)?;
        self.pending = None;
        Some((pending.trigger, pending.since))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_of_events_becomes_one_reapply() {
        let start = Instant::now();
        let mut schedule = Schedule::default();
        schedule.observe(PowerEvent::ExternalPower(true), 100, start);
        assert_eq!(schedule.wait(start), None);
        schedule.observe(PowerEvent::ExternalPower(false), 100, start);
        let later = start + Duration::from_secs(3);
        schedule.observe(PowerEvent::Resume, 103, later);
        assert_eq!(schedule.take_due(start + SETTLE), None);
        assert_eq!(schedule.wait(later), Some(SETTLE));
        assert_eq!(
            schedule.take_due(later + SETTLE),
            Some((Trigger::Wake, 100))
        );
        assert_eq!(schedule.take_due(later + SETTLE), None);
    }
}
