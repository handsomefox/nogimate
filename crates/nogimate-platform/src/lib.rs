//! Windows integration for nogimate.
//!
//! This crate is the only place that talks to Windows. Off Windows it stands
//! in simulated readings, so the window can be worked on elsewhere. The
//! window says so whenever [`SIMULATED`] is true.
//!
//! Nothing in this crate can change the display mode: it only calls the
//! functions that query it.

/// Whether every reading is made up, which is the case off Windows.
pub const SIMULATED: bool = cfg!(not(windows));

/// The folder for the logs and the window's own state.
#[must_use]
pub fn logs_dir() -> Option<std::path::PathBuf> {
    app_folders::app_data_dir(nogimate_core::APP_SLUG).map(|dir| dir.join("logs"))
}

/// Seconds since the Unix epoch.
#[must_use]
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// The laptop, from the SMBIOS values Windows keeps in the registry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Machine {
    pub manufacturer: String,
    pub family: String,
    pub product: String,
    pub sku: String,
    pub bios: String,
}

impl Machine {
    /// Whether this is a GIGABYTE GAMING A16, the family whose firmware the
    /// method table was checked against. Other models may use the same ids for
    /// something else, so nogimate does not call their firmware.
    #[must_use]
    pub fn is_supported(&self) -> bool {
        let gigabyte = self.manufacturer.to_uppercase().contains("GIGABYTE");
        let name = format!("{} {}", self.family, self.product).to_uppercase();
        gigabyte && name.contains("GAMING") && name.contains("A16")
    }

    /// The model as shown to the user.
    #[must_use]
    pub fn name(&self) -> String {
        let name = match (self.product.is_empty(), self.sku.is_empty()) {
            (true, true) => "Unknown model".to_owned(),
            (false, true) => self.product.clone(),
            (true, false) => self.sku.clone(),
            (false, false) => format!("{} ({})", self.product, self.sku),
        };
        if self.bios.is_empty() {
            name
        } else {
            format!("{name}, BIOS {}", self.bios)
        }
    }
}

/// Why the firmware cannot be reached.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConnectError {
    #[error("Reading and changing the firmware needs administrator rights.")]
    NotElevated,
    #[error("This is not a GIGABYTE GAMING A16, so nogimate leaves its firmware alone.")]
    Unsupported,
    #[error(
        "Windows shows no firmware interface. The BIOS may not offer it, or its device is turned off."
    )]
    NoInstance,
    #[error(
        "Another program registered an older definition of the firmware interface without {0}. The README says how to remove it."
    )]
    Incomplete(String),
    #[error("Could not reach the firmware: {0}")]
    Windows(String),
}

/// The copy of nogimate that runs without a window and reapplies the choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Background {
    Off,
    Running,
    /// Set up, but not running right now.
    Stopped,
    Unknown(String),
}

#[cfg(windows)]
mod background;
#[cfg(windows)]
mod battery;
#[cfg(windows)]
mod display;
#[cfg(windows)]
mod firmware;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod lock;
#[cfg(windows)]
mod power;
#[cfg(windows)]
mod store;
#[cfg(windows)]
mod system;

#[cfg(windows)]
pub use self::{
    background::{install, remove, status as background_status},
    battery::read as battery,
    display::read as displays,
    firmware::{WmiFirmware, connect},
    gpu::GpuMonitor,
    lock::FirmwareLock,
    power::{Watcher, external_power, power_source, watch},
    store::{load_records, load_settings, save_records, save_settings},
    system::{is_elevated, machine, started_at},
};

#[cfg(not(windows))]
mod simulated;
#[cfg(not(windows))]
pub use simulated::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(manufacturer: &str, family: &str, product: &str) -> Machine {
        Machine {
            manufacturer: manufacturer.to_owned(),
            family: family.to_owned(),
            product: product.to_owned(),
            ..Machine::default()
        }
    }

    #[test]
    fn only_the_gaming_a16_is_supported() {
        for (manufacturer, family, product) in [
            ("GIGABYTE", "GIGABYTE GAMING", "GIGABYTE GAMING A16 3VH"),
            ("Gigabyte Technology Co., Ltd.", "", "GAMING A16"),
        ] {
            assert!(machine(manufacturer, family, product).is_supported());
        }
        for (manufacturer, family, product) in [
            ("GIGABYTE", "AERO", "AERO 16 XE5"),
            ("GIGABYTE", "GIGABYTE GAMING", "G6 KF"),
            ("QEMU", "", "Standard PC (Q35 + ICH9, 2009)"),
            ("", "", ""),
        ] {
            assert!(!machine(manufacturer, family, product).is_supported());
        }
    }
}
