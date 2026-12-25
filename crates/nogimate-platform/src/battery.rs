//! The battery, from the power status and the battery report.

use nogimate_core::readings::Battery;
use windows::Devices::Power::Battery as WindowsBattery;
use windows::System::Power::BatteryStatus;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// `BatteryFlag` when there is no battery.
const NO_BATTERY: u8 = 128;
/// The value Windows uses for "unknown" in a byte.
const UNKNOWN: u8 = 255;

/// Reads the battery.
///
/// # Errors
/// Returns an error when Windows reports no battery or cannot be asked.
pub fn read() -> Result<Battery, String> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid out-pointer.
    unsafe { GetSystemPowerStatus(&raw mut status) }.map_err(|error| error.to_string())?;
    if status.BatteryFlag != UNKNOWN && status.BatteryFlag & NO_BATTERY != 0 {
        return Err("Windows reports no battery".to_owned());
    }
    let mut battery = Battery {
        percent: (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent),
        seconds_left: (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime),
        ..Battery::default()
    };
    let report = WindowsBattery::AggregateBattery()
        .and_then(|battery| battery.GetReport())
        .map_err(|error| format!("could not read the battery report: {error}"))?;
    battery.charging = report
        .Status()
        .is_ok_and(|status| status == BatteryStatus::Charging);
    // Each value is missing, not zero, when the battery does not report it.
    let capacity = |value: windows::core::Result<windows::Foundation::IReference<i32>>| {
        value.and_then(|value| value.Value()).ok()
    };
    battery.design_capacity =
        capacity(report.DesignCapacityInMilliwattHours()).and_then(|value| value.try_into().ok());
    battery.full_capacity = capacity(report.FullChargeCapacityInMilliwattHours())
        .and_then(|value| value.try_into().ok());
    battery.rate = capacity(report.ChargeRateInMilliwatts());
    Ok(battery)
}
