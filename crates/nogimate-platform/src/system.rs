//! The machine and this process.

use std::path::PathBuf;

use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetTickCount64};
use windows_registry::LOCAL_MACHINE;

use crate::Machine;

/// Reads the model from the registry.
#[must_use]
pub fn machine() -> Machine {
    let Ok(key) = LOCAL_MACHINE.open(r"HARDWARE\DESCRIPTION\System\BIOS") else {
        return Machine::default();
    };
    let value = |name| {
        key.get_string(name)
            .map_or_else(|_| String::new(), |text| text.trim().to_owned())
    };
    Machine {
        manufacturer: value("SystemManufacturer"),
        family: value("SystemFamily"),
        product: value("SystemProductName"),
        sku: value("SystemSKU"),
        bios: value("BIOSVersion"),
    }
}

/// Whether this process has administrator rights.
#[must_use]
pub fn is_elevated() -> bool {
    app_elevation::is_elevated().unwrap_or_else(|error| {
        tracing::warn!(%error, "could not check for administrator rights");
        false
    })
}

/// When Windows started, in Unix seconds.
#[must_use]
pub fn started_at() -> u64 {
    // SAFETY: the function takes no arguments and cannot fail.
    let uptime = unsafe { GetTickCount64() } / 1000;
    crate::now().saturating_sub(uptime)
}

/// `C:\Windows\System32`.
pub(crate) fn system_directory() -> PathBuf {
    let mut buffer = [0_u16; 260];
    // SAFETY: the wrapper passes the buffer's own length.
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    match buffer.get(..length) {
        Some(path) if length > 0 => PathBuf::from(String::from_utf16_lossy(path)),
        _ => PathBuf::from(r"C:\Windows\System32"),
    }
}
