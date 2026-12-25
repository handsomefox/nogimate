//! The choices and the last attempts, in `HKLM\SOFTWARE\nogimate`.
//!
//! They are settings of the machine, and both the window and the background
//! copy write them with administrator rights. In a file under the user's
//! profile, those writes could be redirected by any program the user runs. In
//! this key, only administrators can write.

use nogimate_core::{Records, Settings};
use windows_registry::LOCAL_MACHINE;

const KEY: &str = r"SOFTWARE\nogimate";
const SETTINGS: &str = "Settings";
const RECORDS: &str = "LastApplied";

/// Loads the user's choices, or the defaults when there are none.
#[must_use]
pub fn load_settings() -> Settings {
    load(SETTINGS)
}

/// Saves the user's choices.
///
/// # Errors
/// Returns why the registry refused the write.
pub fn save_settings(settings: Settings) -> Result<(), String> {
    save(SETTINGS, &settings)
}

/// Loads the last attempts to apply a choice.
#[must_use]
pub fn load_records() -> Records {
    load(RECORDS)
}

/// Saves the last attempts to apply a choice.
///
/// # Errors
/// Returns why the registry refused the write.
pub fn save_records(records: &Records) -> Result<(), String> {
    save(RECORDS, records)
}

fn load<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    let Ok(text) = LOCAL_MACHINE.open(KEY).and_then(|key| key.get_string(name)) else {
        return T::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|error| {
        tracing::warn!(%error, "ignoring the saved {name}");
        T::default()
    })
}

fn save<T: serde::Serialize>(name: &str, value: &T) -> Result<(), String> {
    let text = serde_json::to_string(value).map_err(|error| error.to_string())?;
    LOCAL_MACHINE
        .create(KEY)
        .and_then(|key| key.set_string(name, &text))
        .map_err(|error| format!("could not save the settings: {error}"))
}
