//! The window's background thread. Every firmware call, driver query, and
//! registry access runs here, so none of them stalls the window.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use eframe::egui;
use nogimate_core::profile::read_fan_mode;
use nogimate_core::readings::{Battery, Display, Gpu, cpu_temperature, fan_speed};
use nogimate_core::{
    ChargeLimit, ChargeState, Choice, FanMode, Firmware, FirmwareError, Getter, PowerEvent,
    PowerSource, Profile, Records, Settings, Trigger, charge,
};
use nogimate_platform::{self as platform, Background, ConnectError, GpuMonitor, WmiFirmware};

use crate::apply::{Schedule, apply_saved};

/// How long to wait between two attempts to reach the firmware.
const RECONNECT_WAIT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy)]
pub(crate) enum Command {
    Refresh,
    SetProfile(Profile),
    SetChargeLimit(ChargeLimit),
    SetBackground(bool),
}

/// What the firmware reports. Each value can fail on its own.
pub(crate) struct FirmwareReadings {
    pub(crate) source: Result<PowerSource, String>,
    pub(crate) fan_mode: Result<FanMode, FirmwareError>,
    pub(crate) charge: Result<ChargeState, FirmwareError>,
    pub(crate) cpu_temperature: Result<u32, FirmwareError>,
    pub(crate) cpu_fan: Result<u32, FirmwareError>,
    pub(crate) gpu_fan: Result<u32, FirmwareError>,
    pub(crate) next_gpu_mode: Result<u32, FirmwareError>,
}

impl FirmwareReadings {
    fn read(firmware: &impl Firmware) -> Self {
        Self {
            source: platform::power_source(firmware),
            fan_mode: read_fan_mode(firmware),
            charge: charge::read(firmware),
            cpu_temperature: cpu_temperature(firmware),
            cpu_fan: fan_speed(firmware, Getter::CpuFan),
            gpu_fan: fan_speed(firmware, Getter::GpuFan),
            next_gpu_mode: firmware.get(Getter::NextGpuMode),
        }
    }

    /// Whether every value failed, as after the connection is lost.
    fn is_lost(&self) -> bool {
        self.fan_mode.is_err()
            && self.charge.is_err()
            && self.cpu_temperature.is_err()
            && self.cpu_fan.is_err()
            && self.gpu_fan.is_err()
            && self.next_gpu_mode.is_err()
    }
}

/// Everything the window shows, read in one pass.
pub(crate) struct Snapshot {
    pub(crate) firmware: Result<FirmwareReadings, ConnectError>,
    pub(crate) external_power: Option<bool>,
    pub(crate) battery: Result<Battery, String>,
    pub(crate) displays: Result<Vec<Display>, String>,
    pub(crate) gpu: Gpu,
    pub(crate) settings: Settings,
    pub(crate) records: Records,
    pub(crate) background: Background,
    /// When Windows started, in Unix seconds.
    pub(crate) started_at: u64,
}

pub(crate) enum Event {
    Snapshot(Box<Snapshot>),
    /// A command ended. The error is what the records cannot hold.
    Done(Result<(), String>),
}

pub(crate) struct Worker {
    commands: Sender<Command>,
    events: Receiver<Event>,
}

impl Worker {
    pub(crate) fn spawn(ctx: egui::Context) -> Self {
        let (commands, command_receiver) = crossbeam_channel::unbounded();
        let (event_sender, events) = crossbeam_channel::unbounded();
        std::thread::spawn(move || {
            State {
                firmware: Err(ConnectError::NoInstance),
                connected_at: None,
                gpu: GpuMonitor::new(),
                events: event_sender,
                ctx,
            }
            .run(&command_receiver);
        });
        Self { commands, events }
    }

    /// Returns false when the worker thread has stopped.
    pub(crate) fn send(&self, command: Command) -> bool {
        self.commands.send(command).is_ok()
    }

    pub(crate) fn try_recv(&self) -> Result<Event, TryRecvError> {
        self.events.try_recv()
    }
}

struct State {
    /// Lives on this thread only, because a WMI connection cannot move.
    firmware: Result<WmiFirmware, ConnectError>,
    /// When `firmware` was last tried.
    connected_at: Option<Instant>,
    gpu: GpuMonitor,
    events: Sender<Event>,
    ctx: egui::Context,
}

impl State {
    fn run(mut self, commands: &Receiver<Command>) {
        let (power_sender, power_events) = crossbeam_channel::unbounded::<PowerEvent>();
        // Kept here as well, so the channel stays open without a watcher.
        let watch_sender = power_sender.clone();
        let _watcher = platform::watch(move |event| _ = watch_sender.send(event))
            .inspect_err(|error| tracing::error!(%error, "not reapplying after a wake"));
        let mut schedule = Schedule::default();
        self.update_background_copy();
        loop {
            // Any long wait does when nothing is pending.
            let wait = schedule
                .wait(Instant::now())
                .unwrap_or(Duration::from_secs(3600));
            crossbeam_channel::select! {
                recv(commands) -> command => match command {
                    Ok(command) => self.execute(command),
                    Err(_) => return,
                },
                recv(power_events) -> event => if let Ok(event) = event {
                    schedule.observe(event, platform::now(), Instant::now());
                },
                default(wait) => {}
            }
            if let Some((trigger, since)) = schedule.take_due(Instant::now()) {
                // A connection kept through sleep can be stale.
                self.connect();
                if let Err(error) = self.apply(Choice::Both, trigger, Some(since)) {
                    tracing::error!(%error, "could not reapply the choices");
                }
                self.send_snapshot();
            }
        }
    }

    fn execute(&mut self, command: Command) {
        let result = match command {
            Command::Refresh => {
                self.send_snapshot();
                return;
            }
            Command::SetProfile(profile) => self.choose(Choice::Profile, |settings| {
                settings.profile = Some(profile);
            }),
            Command::SetChargeLimit(limit) => self.choose(Choice::ChargeLimit, |settings| {
                settings.charge_limit = Some(limit);
            }),
            Command::SetBackground(on) => set_background(on),
        };
        if let Err(error) = &result {
            tracing::error!(%error, "a command failed");
        }
        self.send_snapshot();
        self.send(Event::Done(result));
    }

    /// Saves a choice, applies it, and sets up the background copy that keeps
    /// it applied.
    fn choose(&mut self, choice: Choice, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        self.connected()?;
        let mut settings = platform::load_settings();
        change(&mut settings);
        platform::save_settings(settings)?;
        self.apply(choice, Trigger::Chosen, None)?;
        if settings.background {
            platform::install()?;
        }
        Ok(())
    }

    fn apply(&self, choice: Choice, trigger: Trigger, since: Option<u64>) -> Result<(), String> {
        apply_saved(self.connected()?, choice, trigger, since)
    }

    fn connect(&mut self) {
        self.firmware = platform::connect();
        self.connected_at = Some(Instant::now());
    }

    fn connected(&self) -> Result<&WmiFirmware, String> {
        self.firmware.as_ref().map_err(ToString::to_string)
    }

    /// Brings the background copy up to this version after an update.
    fn update_background_copy(&self) {
        let settings = platform::load_settings();
        if settings.background
            && settings.has_choice()
            && platform::is_elevated()
            && let Err(error) = platform::install()
        {
            tracing::error!(%error, "could not update the background copy");
            self.send(Event::Done(Err(error)));
        }
    }

    fn send_snapshot(&mut self) {
        let due = self
            .connected_at
            .is_none_or(|at| at.elapsed() >= RECONNECT_WAIT);
        if self.firmware.is_err() && due {
            self.connect();
        }
        let firmware = match &self.firmware {
            Ok(firmware) => Ok(FirmwareReadings::read(firmware)),
            Err(error) => Err(error.clone()),
        };
        if firmware.as_ref().is_ok_and(FirmwareReadings::is_lost) {
            // Connect again at a later refresh.
            self.firmware = Err(ConnectError::NoInstance);
        }
        let snapshot = Snapshot {
            firmware,
            external_power: platform::external_power(),
            battery: platform::battery(),
            displays: platform::displays(),
            gpu: self.gpu.read(),
            settings: platform::load_settings(),
            records: platform::load_records(),
            background: platform::background_status(),
            started_at: platform::started_at(),
        };
        self.send(Event::Snapshot(Box::new(snapshot)));
    }

    fn send(&self, event: Event) {
        // Fails only once the window is gone.
        _ = self.events.send(event);
        self.ctx.request_repaint();
    }
}

fn set_background(on: bool) -> Result<(), String> {
    let mut settings = platform::load_settings();
    settings.background = on;
    platform::save_settings(settings)?;
    if !on {
        return platform::remove();
    }
    if settings.has_choice() {
        platform::install()?;
    }
    Ok(())
}
