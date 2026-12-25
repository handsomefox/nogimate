//! What the window shows, as plain data. A value that could not be read stays
//! an error or `None` all the way to the screen. Nothing here fills a gap.

use crate::firmware::{Firmware, FirmwareError, Getter};

/// Above this, a temperature is a failed read rather than a hot CPU.
const MAX_TEMPERATURE: u32 = 125;
/// Above this, a fan speed is a failed or byte-swapped read. The fans top out
/// well below it.
const MAX_FAN_RPM: u32 = 10_000;

/// Reads the CPU temperature in °C.
///
/// # Errors
/// Returns an error when the call fails or the value cannot be a temperature.
pub fn cpu_temperature(firmware: &impl Firmware) -> Result<u32, FirmwareError> {
    checked(firmware, Getter::CpuTemperature, 1..=MAX_TEMPERATURE)
}

/// Reads a fan speed in RPM. `fan` is [`Getter::CpuFan`] or
/// [`Getter::GpuFan`].
///
/// # Errors
/// Returns an error when the call fails or the value cannot be a fan speed.
pub fn fan_speed(firmware: &impl Firmware, fan: Getter) -> Result<u32, FirmwareError> {
    checked(firmware, fan, 0..=MAX_FAN_RPM)
}

fn checked(
    firmware: &impl Firmware,
    getter: Getter,
    range: std::ops::RangeInclusive<u32>,
) -> Result<u32, FirmwareError> {
    let value = firmware.get(getter)?;
    if range.contains(&value) {
        Ok(value)
    } else {
        Err(FirmwareError::Implausible {
            method: getter.method(),
            value,
        })
    }
}

/// The battery, as Windows reports it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Battery {
    pub percent: Option<u8>,
    pub charging: bool,
    /// Seconds left, which Windows reports only while the battery discharges.
    pub seconds_left: Option<u32>,
    /// Capacity when new, in mWh.
    pub design_capacity: Option<u32>,
    /// Capacity when full today, in mWh.
    pub full_capacity: Option<u32>,
    /// Power into (positive) or out of the battery, in mW.
    pub rate: Option<i32>,
}

impl Battery {
    /// Full capacity as a percentage of the design capacity. A new battery can
    /// be a little above 100.
    #[must_use]
    pub fn health(&self) -> Option<u32> {
        let design = self.design_capacity.filter(|design| *design > 0)?;
        let full = self.full_capacity.filter(|full| *full > 0)?;
        let percent = (u64::from(full) * 100 + u64::from(design) / 2) / u64::from(design);
        u32::try_from(percent).ok()
    }
}

/// Which GPU a display is connected to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Amd,
    Nvidia,
    Other,
}

impl GpuVendor {
    /// Finds the PCI vendor in a display adapter's device path.
    #[must_use]
    pub fn from_device_path(path: &str) -> Self {
        let path = path.to_ascii_uppercase();
        if path.contains("VEN_10DE") {
            Self::Nvidia
        } else if path.contains("VEN_1002") {
            Self::Amd
        } else {
            Self::Other
        }
    }
}

/// An active display.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    /// The laptop's own panel.
    pub internal: bool,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: Option<f64>,
    /// The highest refresh rate the display offers at this resolution.
    pub max_refresh_hz: Option<u32>,
    pub gpu: GpuVendor,
}

impl Display {
    /// The highest refresh rate, when the display runs below it.
    #[must_use]
    pub fn faster_rate(&self) -> Option<u32> {
        let max = self.max_refresh_hz?;
        // Rates such as 59.94 Hz are listed as 59 and 60.
        (self.refresh_hz? + 1.5 < f64::from(max)).then_some(max)
    }
}

/// How the panel is wired to the GPUs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuMode {
    /// The panel is on the AMD GPU, and the NVIDIA GPU renders on demand.
    MsHybrid,
    /// The panel is on the NVIDIA GPU.
    Discrete,
}

impl GpuMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::MsHybrid => "MSHybrid",
            Self::Discrete => "Discrete",
        }
    }

    /// The mode in use, from the GPU that drives the laptop's panel. `None`
    /// while the panel is off, or when neither GPU drives it.
    #[must_use]
    pub fn in_use(displays: &[Display]) -> Option<Self> {
        let panel = displays.iter().find(|display| display.internal)?;
        match panel.gpu {
            GpuVendor::Amd => Some(Self::MsHybrid),
            GpuVendor::Nvidia => Some(Self::Discrete),
            GpuVendor::Other => None,
        }
    }

    /// Decodes [`Getter::NextGpuMode`], the mode for the next start. GiMATE
    /// writes 0 for hybrid on this model and 2 on others.
    #[must_use]
    pub const fn from_firmware(value: u32) -> Option<Self> {
        match value {
            0 | 2 => Some(Self::MsHybrid),
            1 => Some(Self::Discrete),
            _ => None,
        }
    }
}

/// The discrete GPU.
#[derive(Debug, Clone, PartialEq)]
pub enum Gpu {
    /// Windows lists no NVIDIA GPU.
    Absent,
    /// Powered down. Reading it would wake it, so nogimate does not.
    Asleep,
    Awake(GpuReadings),
    /// The GPU is there, but its driver did not answer.
    Unreadable(String),
}

/// Values from the NVIDIA driver. Each can be missing on its own.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuReadings {
    pub name: String,
    pub temperature: Result<u32, String>,
    /// Power draw in mW.
    pub power_draw: Result<u32, String>,
    /// The limit the driver enforces right now, in mW.
    pub power_limit: Result<u32, String>,
}

/// Formats a duration in whole hours and minutes.
#[must_use]
pub fn format_duration(seconds: u32) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// Formats milliwatts as watts with one decimal.
#[must_use]
pub fn format_watts(milliwatts: u32) -> String {
    format!("{:.1} W", f64::from(milliwatts) / 1000.0)
}

/// Formats milliwatt-hours as watt-hours with one decimal.
#[must_use]
pub fn format_watt_hours(milliwatt_hours: u32) -> String {
    format!("{:.1} Wh", f64::from(milliwatt_hours) / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::SimFirmware;

    #[test]
    fn impossible_readings_are_errors() {
        let firmware = SimFirmware::new();
        assert_eq!(cpu_temperature(&firmware), Ok(58));
        for bad in [0, 255] {
            firmware.put(Getter::CpuTemperature, bad);
            assert!(cpu_temperature(&firmware).is_err(), "{bad}");
        }
        // 2173 RPM with its bytes swapped.
        firmware.put(Getter::CpuFan, 2173_u32.swap_bytes() >> 16);
        assert!(fan_speed(&firmware, Getter::CpuFan).is_err());
        firmware.put(Getter::CpuFan, 0);
        assert_eq!(fan_speed(&firmware, Getter::CpuFan), Ok(0));
    }

    #[test]
    fn health_needs_both_capacities() {
        let battery = |design_capacity, full_capacity| Battery {
            design_capacity,
            full_capacity,
            ..Battery::default()
        };
        assert_eq!(battery(Some(76_000), Some(71_500)).health(), Some(94));
        assert_eq!(battery(Some(0), Some(71_500)).health(), None);
        assert_eq!(battery(None, Some(71_500)).health(), None);
        assert_eq!(battery(Some(76_000), Some(0)).health(), None);
    }

    fn panel(gpu: GpuVendor, refresh_hz: f64) -> Display {
        Display {
            internal: true,
            width: 1920,
            height: 1200,
            refresh_hz: Some(refresh_hz),
            max_refresh_hz: Some(165),
            gpu,
        }
    }

    #[test]
    fn gpu_mode_comes_from_the_panel() {
        let mut external = panel(GpuVendor::Nvidia, 60.0);
        external.internal = false;
        assert_eq!(GpuMode::in_use(std::slice::from_ref(&external)), None);
        let hybrid = [external, panel(GpuVendor::Amd, 165.0)];
        assert_eq!(GpuMode::in_use(&hybrid), Some(GpuMode::MsHybrid));
        assert_eq!(
            GpuMode::in_use(&[panel(GpuVendor::Nvidia, 165.0)]),
            Some(GpuMode::Discrete)
        );
        assert_eq!(GpuMode::in_use(&[panel(GpuVendor::Other, 165.0)]), None);
        assert_eq!(GpuMode::from_firmware(0x81), None);
    }

    #[test]
    fn finds_the_vendor_in_a_device_path() {
        let path = r"\\?\pci#ven_10de&dev_2d58&subsys_00000000#{guid}";
        assert_eq!(GpuVendor::from_device_path(path), GpuVendor::Nvidia);
        assert_eq!(
            GpuVendor::from_device_path(r"\\?\ROOT#BasicDisplay"),
            GpuVendor::Other
        );
    }

    #[test]
    fn notices_a_dropped_refresh_rate() {
        assert_eq!(panel(GpuVendor::Amd, 60.0).faster_rate(), Some(165));
        assert_eq!(panel(GpuVendor::Amd, 164.98).faster_rate(), None);
    }

    #[test]
    fn formats() {
        assert_eq!(format_duration(59), "0 min");
        assert_eq!(format_duration(3 * 3600 + 5 * 60), "3 h 5 min");
        assert_eq!(format_watts(84_960), "85.0 W");
    }
}
