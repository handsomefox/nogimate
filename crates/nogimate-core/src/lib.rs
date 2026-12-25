//! Portable logic for nogimate: which firmware methods it calls, what each
//! profile and charge limit writes, how a write is checked, and when the
//! chosen settings go back.
//!
//! Nothing here talks to Windows. [`Firmware`] stands for the laptop's
//! ACPI-WMI interface, and [`sim::SimFirmware`] models the part of the DSDT
//! that nogimate uses, so all of this runs in tests on any system.

pub mod charge;
pub mod firmware;
pub mod profile;
pub mod readings;
pub mod reapply;
pub mod settings;
pub mod sim;

pub use charge::{ChargeLimit, ChargeState};
pub use firmware::{Firmware, FirmwareError, Getter, SCHEMA, Setter};
pub use profile::{FanMode, PowerSource, Profile};
pub use reapply::{Choice, PowerEvent, Trigger, Triggers};
pub use settings::{ApplyRecord, Outcome, Records, Settings};

/// The user-visible application title.
pub const APP_TITLE: &str = "nogimate";
/// The name of the executable, the log files, and the data folder.
pub const APP_SLUG: &str = "nogimate";
