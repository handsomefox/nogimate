//! Power profiles: what each one writes, and which one applies on which power
//! source.

use serde::{Deserialize, Serialize};

use crate::firmware::{Firmware, FirmwareError, Getter, Setter, write_checked};

/// A power profile the user can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Quiet,
    Balanced,
    /// Only while the power adapter is connected.
    Performance,
}

/// Where the laptop's power comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerSource {
    /// Plugged in, and the firmware does not report USB-C charging.
    Adapter,
    /// Charging over USB-C.
    UsbC,
    Battery,
}

impl PowerSource {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Adapter => "Power adapter",
            Self::UsbC => "USB-C power",
            Self::Battery => "On battery",
        }
    }
}

/// The fan curve the EC runs, read from the firmware. This is the half of a
/// profile that can be read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FanMode {
    /// The curve that belongs to a profile.
    Profile(Profile),
    /// A combination none of the profiles writes, such as fans held at a
    /// fixed speed by another tool.
    Other {
        fixed: u32,
        step: u32,
        auto: u32,
        quiet: u32,
    },
}

/// The fan switches one profile writes, in the order GiMATE writes them.
type FanWrites = [(Setter, u8); 4];

impl Profile {
    pub const ALL: [Self; 3] = [Self::Quiet, Self::Balanced, Self::Performance];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Quiet => "Quiet",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    /// Whether the profile may run on `source`.
    #[must_use]
    pub const fn allowed_on(self, source: PowerSource) -> bool {
        !matches!(self, Self::Performance) || matches!(source, PowerSource::Adapter)
    }

    /// The profile to apply on `source` when the user chose this one.
    /// Performance falls back to Balanced away from the power adapter, as in
    /// GiMATE.
    #[must_use]
    pub const fn effective(self, source: PowerSource) -> Self {
        if self.allowed_on(source) {
            self
        } else {
            Self::Balanced
        }
    }

    /// The value for [`Setter::PowerMode`].
    const fn power_mode(self) -> u8 {
        match self {
            Self::Quiet => 0,
            Self::Balanced => 1,
            Self::Performance => 2,
        }
    }

    const fn fan_writes(self) -> FanWrites {
        let (auto, quiet) = match self {
            Self::Quiet => (0, 1),
            Self::Balanced => (0, 0),
            Self::Performance => (1, 0),
        };
        [
            (Setter::FixedFan, 0),
            (Setter::StepFan, 0),
            (Setter::AutoFan, auto),
            (Setter::QuietFan, quiet),
        ]
    }

    /// Applies the profile: the power limits first, then the fan switches.
    /// Each fan switch is read back. The power half has no getter.
    ///
    /// # Errors
    /// Stops at the first write that fails or does not stick. The profile is
    /// then only partly applied.
    pub fn apply(self, firmware: &impl Firmware) -> Result<(), FirmwareError> {
        write_checked(firmware, Setter::PowerMode, self.power_mode())?;
        for (setter, value) in self.fan_writes() {
            match write_checked(firmware, setter, value) {
                // The class came from GiMATE, which declares no getter for
                // this one. The write itself went through.
                Err(FirmwareError::Missing(method)) if method == Getter::QuietFan.method() => {
                    tracing::warn!("cannot read back {}: {method} is missing", setter.method());
                }
                other => other?,
            }
        }
        Ok(())
    }
}

/// Reads which fan curve the EC runs.
///
/// # Errors
/// Returns the first call that fails.
pub fn read_fan_mode(firmware: &impl Firmware) -> Result<FanMode, FirmwareError> {
    let fixed = firmware.get(Getter::FixedFan)?;
    let step = firmware.get(Getter::StepFan)?;
    let auto = firmware.get(Getter::AutoFan)?;
    let quiet = firmware.get(Getter::QuietFan)?;
    let found = Profile::ALL.into_iter().find(|profile| {
        let expected = profile.fan_writes().map(|(_, value)| u32::from(value));
        expected == [fixed, step, auto, quiet]
    });
    Ok(found.map_or(
        FanMode::Other {
            fixed,
            step,
            auto,
            quiet,
        },
        FanMode::Profile,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::SimFirmware;

    #[test]
    fn performance_needs_the_adapter() {
        for source in [PowerSource::UsbC, PowerSource::Battery] {
            assert_eq!(Profile::Performance.effective(source), Profile::Balanced);
            assert_eq!(Profile::Quiet.effective(source), Profile::Quiet);
            assert_eq!(Profile::Balanced.effective(source), Profile::Balanced);
        }
        assert_eq!(
            Profile::Performance.effective(PowerSource::Adapter),
            Profile::Performance
        );
    }

    #[test]
    fn writes_match_gimate() {
        let expected = [
            (Profile::Quiet, [0, 0, 0, 0, 1]),
            (Profile::Balanced, [1, 0, 0, 0, 0]),
            (Profile::Performance, [2, 0, 0, 1, 0]),
        ];
        for (profile, values) in expected {
            let firmware = SimFirmware::new();
            profile.apply(&firmware).expect("applies");
            let setters = [
                Setter::PowerMode,
                Setter::FixedFan,
                Setter::StepFan,
                Setter::AutoFan,
                Setter::QuietFan,
            ];
            let expected: Vec<_> = setters.into_iter().zip(values).collect();
            assert_eq!(firmware.writes(), expected, "{profile:?}");
        }
    }

    #[test]
    fn every_profile_reads_back_as_itself() {
        let firmware = SimFirmware::new();
        for profile in Profile::ALL {
            profile.apply(&firmware).expect("applies");
            assert_eq!(read_fan_mode(&firmware), Ok(FanMode::Profile(profile)));
        }
    }

    #[test]
    fn releases_fans_another_tool_fixed() {
        let firmware = SimFirmware::new();
        firmware.set(Setter::FixedFan, 1).expect("writes");
        firmware.set(Setter::StepFan, 1).expect("writes");
        assert!(matches!(
            read_fan_mode(&firmware),
            Ok(FanMode::Other {
                fixed: 1,
                step: 1,
                ..
            })
        ));
        Profile::Balanced.apply(&firmware).expect("applies");
        assert_eq!(
            read_fan_mode(&firmware),
            Ok(FanMode::Profile(Profile::Balanced))
        );
    }

    #[test]
    fn stops_when_the_power_half_fails() {
        let firmware = SimFirmware::new();
        firmware.fail(Setter::PowerMode);
        assert!(Profile::Performance.apply(&firmware).is_err());
        assert_eq!(firmware.writes(), []);
    }

    #[test]
    fn reports_a_fan_switch_that_does_not_stick() {
        let firmware = SimFirmware::new();
        firmware.ignore_writes(Setter::AutoFan);
        assert!(matches!(
            Profile::Performance.apply(&firmware),
            Err(FirmwareError::NotKept {
                method: "SetAutoFanStatus",
                ..
            })
        ));
    }

    #[test]
    fn works_with_gimates_classes() {
        let firmware = SimFirmware::new();
        firmware.remove(Getter::QuietFan);
        Profile::Quiet.apply(&firmware).expect("applies");
        assert!(read_fan_mode(&firmware).is_err());
    }
}
