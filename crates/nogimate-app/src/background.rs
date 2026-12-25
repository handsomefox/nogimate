//! The copy without a window. It applies the choices when it starts, then
//! sleeps until Windows reports a wake or a change of power source.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError};
use nogimate_core::{Choice, PowerEvent, Trigger};
use nogimate_platform::{self as platform, ConnectError};

use crate::apply::{Schedule, apply_saved};

/// How often to try reaching the firmware. At sign-in, and right after a
/// wake, WMI may not answer yet.
const TRIES: u32 = 10;
const RETRY_WAIT: Duration = Duration::from_secs(3);

/// The window applies a choice right before it starts this copy, which then
/// has nothing to do. No sign-in follows a choice this soon.
const JUST_CHOSEN: Duration = Duration::from_secs(20);

pub(crate) fn run() {
    let (sender, events) = crossbeam_channel::unbounded();
    let watcher = platform::watch(move |event| {
        // The receiver lives as long as this function, so this cannot fail
        // while events arrive.
        _ = sender.send(event);
    });
    // `events` disconnects only when there is no watcher to feed it.
    let _watcher = match watcher {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            tracing::error!(%error, "the choices will go back only at sign-in");
            None
        }
    };
    let just_chosen = platform::now().saturating_sub(JUST_CHOSEN.as_secs());
    apply(Trigger::Start, Some(just_chosen));
    reapply_on(&events);
}

fn reapply_on(events: &Receiver<PowerEvent>) {
    let mut schedule = Schedule::default();
    loop {
        let event = match schedule.wait(Instant::now()) {
            Some(wait) => events.recv_timeout(wait),
            None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match event {
            Ok(event) => schedule.observe(event, platform::now(), Instant::now()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if let Some((trigger, since)) = schedule.take_due(Instant::now()) {
            apply(trigger, Some(since));
        }
    }
}

/// Connects for this one run. A connection kept through sleep can go stale,
/// and holding none leaves nothing running in between.
fn apply(trigger: Trigger, since: Option<u64>) {
    for attempt in 1..=TRIES {
        let result = match platform::connect() {
            Ok(firmware) => apply_saved(&firmware, Choice::Both, trigger, since),
            Err(error @ (ConnectError::Unsupported | ConnectError::NotElevated)) => {
                tracing::error!(%error, "cannot reapply the choices");
                return;
            }
            Err(error) => Err(error.to_string()),
        };
        match result {
            Ok(()) => return,
            Err(error) => tracing::warn!(%error, attempt, "could not reapply the choices yet"),
        }
        std::thread::sleep(RETRY_WAIT);
    }
    tracing::error!("gave up on reapplying the choices");
}
