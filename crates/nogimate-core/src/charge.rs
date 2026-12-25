//! The battery charge limit.

use serde::{Deserialize, Serialize};

use crate::firmware::{Firmware, FirmwareError, Getter, Setter, write_checked};

/// Charge to full and ignore the stop percentage.
const POLICY_FULL: u8 = 0;
/// Stop at the stop percentage. The field is four bits wide, and only bit 2
/// is known to matter.
const POLICY_STOP: u8 = 4;

/// A charge limit the user can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub enum ChargeLimit {
    Sixty,
    Eighty,
    /// No limit.
    Full,
}

impl ChargeLimit {
    pub const ALL: [Self; 3] = [Self::Sixty, Self::Eighty, Self::Full];

    #[must_use]
    pub const fn percent(self) -> u8 {
        match self {
            Self::Sixty => 60,
            Self::Eighty => 80,
            Self::Full => 100,
        }
    }

    const fn policy(self) -> u8 {
        match self {
            Self::Sixty | Self::Eighty => POLICY_STOP,
            Self::Full => POLICY_FULL,
        }
    }

    /// Applies the limit, unless the firmware already has it.
    ///
    /// The percentage goes first and must read back before the policy is
    /// written. Turning the policy on uses whatever percentage the EC holds,
    /// and that has been seen at 0 after a power cycle.
    ///
    /// # Errors
    /// Stops at the first write that fails or does not stick.
    pub fn apply(self, firmware: &impl Firmware) -> Result<(), FirmwareError> {
        let policy = firmware.get(Getter::ChargePolicy)?;
        let stop = firmware.get(Getter::ChargeStop)?;
        if policy == u32::from(self.policy()) && stop == u32::from(self.percent()) {
            return Ok(());
        }
        write_checked(firmware, Setter::ChargeStop, self.percent())?;
        write_checked(firmware, Setter::ChargePolicy, self.policy())
    }
}

impl From<ChargeLimit> for u8 {
    fn from(limit: ChargeLimit) -> Self {
        limit.percent()
    }
}

impl TryFrom<u8> for ChargeLimit {
    type Error = String;

    fn try_from(percent: u8) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|limit| limit.percent() == percent)
            .ok_or_else(|| format!("{percent}% is not a charge limit nogimate sets"))
    }
}

/// The charge limit in the firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeState {
    /// The battery charges to full.
    Full,
    /// Charging stops at this percentage.
    StopsAt(u8),
    /// Values with no known meaning, shown as they are.
    Unknown { policy: u32, stop: u32 },
}

impl ChargeState {
    #[must_use]
    pub fn decode(policy: u32, stop: u32) -> Self {
        if policy == u32::from(POLICY_FULL) {
            return Self::Full;
        }
        match u8::try_from(stop) {
            Ok(percent @ 1..=100) if policy == u32::from(POLICY_STOP) => Self::StopsAt(percent),
            _ => Self::Unknown { policy, stop },
        }
    }

    /// Whether the firmware state is what `limit` asks for.
    #[must_use]
    pub fn matches(self, limit: ChargeLimit) -> bool {
        match self {
            Self::Full => limit == ChargeLimit::Full,
            Self::StopsAt(percent) => limit.percent() == percent,
            Self::Unknown { .. } => false,
        }
    }
}

/// Reads the charge limit.
///
/// # Errors
/// Returns the first call that fails.
pub fn read(firmware: &impl Firmware) -> Result<ChargeState, FirmwareError> {
    Ok(ChargeState::decode(
        firmware.get(Getter::ChargePolicy)?,
        firmware.get(Getter::ChargeStop)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::SimFirmware;

    #[test]
    fn writes_the_percentage_before_the_policy() {
        let firmware = SimFirmware::new();
        ChargeLimit::Eighty.apply(&firmware).expect("applies");
        assert_eq!(
            firmware.writes(),
            [(Setter::ChargeStop, 80), (Setter::ChargePolicy, 4)]
        );
        assert_eq!(read(&firmware), Ok(ChargeState::StopsAt(80)));
        ChargeLimit::Full.apply(&firmware).expect("applies");
        assert_eq!(read(&firmware), Ok(ChargeState::Full));
    }

    #[test]
    fn leaves_a_limit_that_is_already_set_alone() {
        let firmware = SimFirmware::new();
        ChargeLimit::Sixty.apply(&firmware).expect("applies");
        let before = firmware.writes().len();
        ChargeLimit::Sixty.apply(&firmware).expect("applies");
        assert_eq!(firmware.writes().len(), before);
    }

    #[test]
    fn never_turns_the_limit_on_over_a_wrong_percentage() {
        let firmware = SimFirmware::new();
        firmware.ignore_writes(Setter::ChargeStop);
        assert!(ChargeLimit::Eighty.apply(&firmware).is_err());
        assert!(
            firmware
                .writes()
                .iter()
                .all(|(setter, _)| *setter != Setter::ChargePolicy)
        );
    }

    #[test]
    fn reports_values_it_does_not_know() {
        assert_eq!(ChargeState::decode(0, 60), ChargeState::Full);
        // What GigabyteA16Tuner writes.
        assert_eq!(
            ChargeState::decode(1, 80),
            ChargeState::Unknown {
                policy: 1,
                stop: 80
            }
        );
        assert_eq!(
            ChargeState::decode(4, 0),
            ChargeState::Unknown { policy: 4, stop: 0 }
        );
        assert!(!ChargeState::decode(1, 80).matches(ChargeLimit::Eighty));
    }

    #[test]
    fn only_loads_limits_it_offers() {
        assert_eq!(
            serde_json::from_str::<ChargeLimit>("80").ok(),
            Some(ChargeLimit::Eighty)
        );
        for bad in ["0", "79", "101", "\"80\""] {
            assert!(serde_json::from_str::<ChargeLimit>(bad).is_err(), "{bad}");
        }
    }
}
