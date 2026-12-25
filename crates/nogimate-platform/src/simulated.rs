//! Stand-ins for running the window off Windows. Every value is made up.

use std::cell::RefCell;
use std::sync::Mutex;

use nogimate_core::readings::{Battery, Display, Gpu, GpuReadings, GpuVendor};
use nogimate_core::sim::SimFirmware;
use nogimate_core::{
    Firmware, FirmwareError, Getter, PowerEvent, PowerSource, Records, Setter, Settings,
};

use crate::{Background, ConnectError, Machine};

static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);
static RECORDS: Mutex<Option<Records>> = Mutex::new(None);
static BACKGROUND: Mutex<bool> = Mutex::new(false);

pub struct WmiFirmware(RefCell<SimFirmware>);

impl Firmware for WmiFirmware {
    fn get(&self, getter: Getter) -> Result<u32, FirmwareError> {
        self.0.borrow().get(getter)
    }

    fn set(&self, setter: Setter, value: u8) -> Result<(), FirmwareError> {
        self.0.borrow().set(setter, value)
    }
}

/// # Errors
/// Never fails off Windows.
pub fn connect() -> Result<WmiFirmware, ConnectError> {
    Ok(WmiFirmware(RefCell::new(SimFirmware::new())))
}

#[must_use]
pub fn machine() -> Machine {
    Machine {
        manufacturer: "GIGABYTE".to_owned(),
        family: "GIGABYTE GAMING".to_owned(),
        product: "GIGABYTE GAMING A16".to_owned(),
        sku: "simulated".to_owned(),
        bios: String::new(),
    }
}

#[must_use]
pub fn is_elevated() -> bool {
    true
}

#[must_use]
pub fn started_at() -> u64 {
    crate::now().saturating_sub(3600)
}

fn locked<T: Clone + Default>(value: &Mutex<Option<T>>) -> T {
    value
        .lock()
        .ok()
        .and_then(|value| value.clone())
        .unwrap_or_default()
}

#[must_use]
pub fn load_settings() -> Settings {
    locked(&SETTINGS)
}

/// # Errors
/// Never fails off Windows.
pub fn save_settings(settings: Settings) -> Result<(), String> {
    if let Ok(mut saved) = SETTINGS.lock() {
        *saved = Some(settings);
    }
    Ok(())
}

#[must_use]
pub fn load_records() -> Records {
    locked(&RECORDS)
}

/// # Errors
/// Never fails off Windows.
pub fn save_records(records: &Records) -> Result<(), String> {
    if let Ok(mut saved) = RECORDS.lock() {
        *saved = Some(records.clone());
    }
    Ok(())
}

pub struct FirmwareLock;

impl FirmwareLock {
    /// # Errors
    /// Never fails off Windows.
    pub fn acquire() -> Result<Self, String> {
        Ok(Self)
    }
}

pub struct Watcher;

/// # Errors
/// Never fails off Windows, where no event ever arrives.
pub fn watch(_callback: impl Fn(PowerEvent) + Send + Sync + 'static) -> Result<Watcher, String> {
    Ok(Watcher)
}

#[must_use]
pub fn external_power() -> Option<bool> {
    Some(true)
}

/// # Errors
/// Never fails off Windows.
pub fn power_source(_firmware: &impl Firmware) -> Result<PowerSource, String> {
    Ok(PowerSource::Adapter)
}

/// # Errors
/// Never fails off Windows.
pub fn battery() -> Result<Battery, String> {
    Ok(Battery {
        percent: Some(79),
        charging: true,
        seconds_left: None,
        design_capacity: Some(76_000),
        full_capacity: Some(71_500),
        rate: Some(45_200),
    })
}

/// # Errors
/// Never fails off Windows.
pub fn displays() -> Result<Vec<Display>, String> {
    Ok(vec![Display {
        internal: true,
        width: 1920,
        height: 1200,
        refresh_hz: Some(165.0),
        max_refresh_hz: Some(165),
        gpu: GpuVendor::Amd,
    }])
}

pub struct GpuMonitor;

impl GpuMonitor {
    #[must_use]
    #[expect(clippy::new_without_default, reason = "matches the Windows type")]
    pub const fn new() -> Self {
        Self
    }

    #[must_use]
    pub fn read(&mut self) -> Gpu {
        // Moves, so the chart has something to draw.
        let step = u32::try_from(crate::now() / 2 % 30).unwrap_or(0);
        let load = step.min(30 - step) * 4_000;
        Gpu::Awake(GpuReadings {
            name: "NVIDIA GeForce RTX 5060 Laptop GPU".to_owned(),
            temperature: Ok(48 + load / 5_000),
            power_draw: Ok(18_000 + load * 9 / 10 + step % 3 * 1_300),
            power_limit: Ok(if load > 30_000 { 85_000 } else { 80_000 }),
        })
    }
}

#[must_use]
pub fn background_status() -> Background {
    if BACKGROUND.lock().is_ok_and(|on| *on) {
        Background::Running
    } else {
        Background::Off
    }
}

/// # Errors
/// Never fails off Windows.
pub fn install() -> Result<(), String> {
    set_background(true)
}

/// # Errors
/// Never fails off Windows.
pub fn remove() -> Result<(), String> {
    set_background(false)
}

#[expect(clippy::unnecessary_wraps, reason = "matches the Windows functions")]
fn set_background(on: bool) -> Result<(), String> {
    if let Ok(mut background) = BACKGROUND.lock() {
        *background = on;
    }
    Ok(())
}
