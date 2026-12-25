//! The firmware methods nogimate calls, and nothing else.
//!
//! The laptop publishes one block of getters (`WMBC` in the DSDT) and one of
//! setters (`WMBD`) over ACPI-WMI. The ids below are the DSDT's case values.
//! `docs/firmware.md` says what each one does.
//!
//! Two setters are missing on purpose. `SetNvPowerConfig` (0x51) can cut the
//! discrete GPU's power and leave that in CMOS, and `SetPEG2orSG2` (0xE6)
//! writes the MUX mode to CMOS. No type here can name either one, and
//! [`SCHEMA`] does not declare them.

/// The WMI class definitions, registered when Windows lacks them or has an
/// older version.
pub const SCHEMA: &str = include_str!("firmware.mof");

/// The WMI class that holds the getters. The names are nogimate's own: `GiMATE`
/// registers `GB_WMIACPI_Get` and `GB_WMIACPI_Set` for the same GUIDs, without
/// one of these getters, and its uninstaller can delete them.
pub const GET_CLASS: &str = "Nogimate_Get";
/// The WMI class that holds the setters.
pub const SET_CLASS: &str = "Nogimate_Set";

/// A value nogimate reads from the firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Getter {
    /// Quiet fan mode (`CRAF`). GiMATE's own classes do not declare it.
    QuietFan,
    /// Charge policy (`BCPS`, four bits).
    ChargePolicy,
    /// Charge stop percentage (`BCPC`).
    ChargeStop,
    /// Step fan mode (`TENF`).
    StepFan,
    /// Fixed fan mode (`ADJF`).
    FixedFan,
    /// The unrestricted fan curve (`FANB`).
    AutoFan,
    /// Charging over USB-C: the EC's power source, masked with 4.
    UsbCPower,
    /// CPU temperature in °C (`CTMP`).
    CpuTemperature,
    /// CPU fan speed in RPM (`RPM1`).
    CpuFan,
    /// GPU fan speed in RPM (`RPM2`).
    GpuFan,
    /// The GPU mode the firmware applies at the next start, from CMOS 0xD0.
    NextGpuMode,
}

impl Getter {
    pub const ALL: [Self; 11] = [
        Self::QuietFan,
        Self::ChargePolicy,
        Self::ChargeStop,
        Self::StepFan,
        Self::FixedFan,
        Self::AutoFan,
        Self::UsbCPower,
        Self::CpuTemperature,
        Self::CpuFan,
        Self::GpuFan,
        Self::NextGpuMode,
    ];

    /// The method's name in the WMI class.
    #[must_use]
    pub const fn method(self) -> &'static str {
        match self {
            Self::QuietFan => "GetNvThermalTarget",
            Self::ChargePolicy => "GetChargePolicy",
            Self::ChargeStop => "GetChargeStop",
            Self::StepFan => "GetStepFanStatus",
            Self::FixedFan => "GetFixedFanStatus",
            Self::AutoFan => "GetAutoFanStatus",
            Self::UsbCPower => "getPdChargeInStatus",
            Self::CpuTemperature => "getCpuTemp",
            Self::CpuFan => "getRpm1",
            Self::GpuFan => "getRpm2",
            Self::NextGpuMode => "GetPEG2orSG2",
        }
    }

    /// The method id, which is the case value in the DSDT's `WMBC`.
    #[must_use]
    pub const fn id(self) -> u8 {
        match self {
            Self::QuietFan => 0x57,
            Self::ChargePolicy => 0x64,
            Self::ChargeStop => 0x65,
            Self::StepFan => 0x67,
            Self::FixedFan => 0x6A,
            Self::AutoFan => 0x71,
            Self::UsbCPower => 0xA2,
            Self::CpuTemperature => 0xE1,
            Self::CpuFan => 0xE4,
            Self::GpuFan => 0xE5,
            Self::NextGpuMode => 0xE6,
        }
    }
}

/// A value nogimate writes to the firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Setter {
    /// Quiet fan mode (`CRAF`). The WMI name is about the GPU's thermal
    /// target, but the DSDT only sets this EC bit.
    QuietFan,
    /// Charge policy: 4 stops at the percentage, 0 charges to full.
    ChargePolicy,
    /// Charge stop percentage.
    ChargeStop,
    /// Step fan mode.
    StepFan,
    /// Fixed fan mode.
    FixedFan,
    /// The unrestricted fan curve.
    AutoFan,
    /// The power half of a profile: the CPU's limits in the EC and the GPU's
    /// through NVIDIA's platform controller. It has no getter.
    PowerMode,
}

impl Setter {
    pub const ALL: [Self; 7] = [
        Self::QuietFan,
        Self::ChargePolicy,
        Self::ChargeStop,
        Self::StepFan,
        Self::FixedFan,
        Self::AutoFan,
        Self::PowerMode,
    ];

    /// The method's name in the WMI class.
    #[must_use]
    pub const fn method(self) -> &'static str {
        match self {
            Self::QuietFan => "SetNvThermalTarget",
            Self::ChargePolicy => "SetChargePolicy",
            Self::ChargeStop => "SetChargeStop",
            Self::StepFan => "SetStepFanStatus",
            Self::FixedFan => "SetFixedFanStatus",
            Self::AutoFan => "SetAutoFanStatus",
            Self::PowerMode => "SetFanModeNotify",
        }
    }

    /// The method id, which is the case value in the DSDT's `WMBD`.
    #[must_use]
    pub const fn id(self) -> u8 {
        match self {
            Self::QuietFan => 0x57,
            Self::ChargePolicy => 0x64,
            Self::ChargeStop => 0x65,
            Self::StepFan => 0x67,
            Self::FixedFan => 0x6A,
            Self::AutoFan => 0x71,
            Self::PowerMode => 0xED,
        }
    }

    /// The getter that reads the same field back, where the firmware has one.
    #[must_use]
    pub const fn getter(self) -> Option<Getter> {
        match self {
            Self::QuietFan => Some(Getter::QuietFan),
            Self::ChargePolicy => Some(Getter::ChargePolicy),
            Self::ChargeStop => Some(Getter::ChargeStop),
            Self::StepFan => Some(Getter::StepFan),
            Self::FixedFan => Some(Getter::FixedFan),
            Self::AutoFan => Some(Getter::AutoFan),
            Self::PowerMode => None,
        }
    }
}

/// Why a firmware call or a change made of several calls failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FirmwareError {
    /// The WMI class in Windows does not have the method.
    #[error("Windows has no definition of the firmware method {0}")]
    Missing(&'static str),
    /// Windows or the firmware rejected the call.
    #[error("{method} failed: {detail}")]
    Call {
        method: &'static str,
        detail: String,
    },
    /// The write went through, but the firmware reports another value.
    #[error("{method} wrote {wrote}, but the firmware still reports {read}")]
    NotKept {
        method: &'static str,
        wrote: u8,
        read: u32,
    },
    /// The value cannot be what the method is meant to return.
    #[error("{method} returned {value}, which is not a possible reading")]
    Implausible { method: &'static str, value: u32 },
}

/// The laptop's ACPI-WMI interface.
pub trait Firmware {
    /// Reads one value.
    ///
    /// # Errors
    /// Returns an error when the method is missing, the call fails, or it
    /// returns no number.
    fn get(&self, getter: Getter) -> Result<u32, FirmwareError>;

    /// Writes one value. Success means the firmware ran the method, not that
    /// it kept the value.
    ///
    /// # Errors
    /// Returns an error when the method is missing or the call fails.
    fn set(&self, setter: Setter, value: u8) -> Result<(), FirmwareError>;

    /// Waits before another try at reading a value back.
    fn settle(&self) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// How often a value is read back before the write counts as lost.
const READ_BACK_TRIES: u32 = 5;

/// Writes `value` and reads it back where the firmware has a getter.
///
/// # Errors
/// Returns the failed call, or [`FirmwareError::NotKept`] when the firmware
/// still reports another value after a few tries.
pub fn write_checked(
    firmware: &impl Firmware,
    setter: Setter,
    value: u8,
) -> Result<(), FirmwareError> {
    firmware.set(setter, value)?;
    let Some(getter) = setter.getter() else {
        return Ok(());
    };
    let mut read = firmware.get(getter)?;
    for _ in 1..READ_BACK_TRIES {
        if read == u32::from(value) {
            return Ok(());
        }
        firmware.settle();
        read = firmware.get(getter)?;
    }
    if read == u32::from(value) {
        return Ok(());
    }
    Err(FirmwareError::NotKept {
        method: setter.method(),
        wrote: value,
        read,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::SimFirmware;

    /// The body of one class in [`SCHEMA`], without comments.
    fn class_body(name: &str) -> String {
        let code = SCHEMA
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let start = code.find(&format!("class {name}\n")).expect("class exists");
        let body = &code[start..];
        body[..body.find("};").expect("class ends")].to_owned()
    }

    fn declared(name: &str) -> Vec<(u8, String)> {
        class_body(name)
            .lines()
            .filter_map(|line| {
                let (_, rest) = line.split_once("WmiMethodId(")?;
                let (id, rest) = rest.split_once(')')?;
                let (_, rest) = rest.split_once("void ")?;
                let (method, _) = rest.split_once('(')?;
                Some((id.parse().expect("numeric id"), method.to_owned()))
            })
            .collect()
    }

    #[test]
    fn schema_declares_exactly_the_methods_in_use() {
        let getters: Vec<_> = Getter::ALL
            .iter()
            .map(|getter| (getter.id(), getter.method().to_owned()))
            .collect();
        assert_eq!(declared(GET_CLASS), getters);
        let setters: Vec<_> = Setter::ALL
            .iter()
            .map(|setter| (setter.id(), setter.method().to_owned()))
            .collect();
        assert_eq!(declared(SET_CLASS), setters);
    }

    #[test]
    fn gpu_power_and_mux_cannot_be_written() {
        for setter in Setter::ALL {
            assert!(![0x51, 0xE6].contains(&setter.id()), "{setter:?}");
        }
        let body = class_body(SET_CLASS);
        for forbidden in ["(81)", "(230)", "SetNvPowerConfig", "SetPEG2orSG2"] {
            assert!(!body.contains(forbidden), "{forbidden}");
        }
    }

    #[test]
    fn schema_is_ascii() {
        assert!(SCHEMA.is_ascii());
    }

    #[test]
    fn a_lost_write_is_an_error() {
        let firmware = SimFirmware::new();
        firmware.ignore_writes(Setter::ChargeStop);
        assert_eq!(
            write_checked(&firmware, Setter::ChargeStop, 80),
            Err(FirmwareError::NotKept {
                method: "SetChargeStop",
                wrote: 80,
                read: 100,
            })
        );
    }

    #[test]
    fn a_late_write_is_accepted() {
        let firmware = SimFirmware::new();
        firmware.delay_writes(3);
        assert_eq!(write_checked(&firmware, Setter::ChargeStop, 80), Ok(()));
    }
}
