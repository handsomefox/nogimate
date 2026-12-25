//! The power source, and notifications about power and sleep.

use std::ffi::c_void;

use nogimate_core::{Firmware, Getter, PowerEvent, PowerSource};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, WIN32_ERROR};
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, GetSystemPowerStatus, HPOWERNOTIFY, POWERBROADCAST_SETTING,
    PowerRegisterSuspendResumeNotification, PowerSettingRegisterNotification,
    PowerSettingUnregisterNotification, PowerUnregisterSuspendResumeNotification,
    SYSTEM_POWER_STATUS,
};
use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_CONSOLE_DISPLAY_STATE};
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_POWERSETTINGCHANGE,
};
use windows::core::GUID;

/// Whether Windows sees external power. `None` when it does not know.
#[must_use]
pub fn external_power() -> Option<bool> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid out-pointer.
    unsafe { GetSystemPowerStatus(&raw mut status) }.ok()?;
    match status.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Where the power comes from. Windows knows whether there is external power,
/// and only the firmware knows whether it comes over USB-C.
///
/// # Errors
/// Returns an error when either cannot say.
pub fn power_source(firmware: &impl Firmware) -> Result<PowerSource, String> {
    match external_power() {
        None => Err("Windows does not know the power source".to_owned()),
        Some(false) => Ok(PowerSource::Battery),
        Some(true) => match firmware.get(Getter::UsbCPower) {
            Ok(0) => Ok(PowerSource::Adapter),
            Ok(_) => Ok(PowerSource::UsbC),
            Err(error) => Err(error.to_string()),
        },
    }
}

type Callback = Box<dyn Fn(PowerEvent) + Send + Sync>;

/// Keeps the notifications coming until it drops.
pub struct Watcher {
    resume: Option<HPOWERNOTIFY>,
    settings: Vec<HPOWERNOTIFY>,
    /// What Windows calls. Boxed twice, because it needs a thin pointer.
    callback: *mut Callback,
}

/// Calls `callback` on a Windows thread for each power event.
///
/// # Errors
/// Returns an error when Windows refuses a registration.
pub fn watch(callback: impl Fn(PowerEvent) + Send + Sync + 'static) -> Result<Watcher, String> {
    let mut watcher = Watcher {
        resume: None,
        settings: Vec::new(),
        callback: Box::into_raw(Box::new(Box::new(callback))),
    };
    let mut parameters = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(on_power_event),
        Context: watcher.callback.cast(),
    };
    let recipient = HANDLE((&raw mut parameters).cast());
    let mut handle = std::ptr::null_mut();
    // SAFETY: Windows copies `parameters` during the call. The callback it
    // names stays allocated until the watcher unregisters it.
    let result = unsafe {
        PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, recipient, &raw mut handle)
    };
    registered(result)?;
    watcher.resume = Some(HPOWERNOTIFY(handle as isize));
    for setting in [GUID_ACDC_POWER_SOURCE, GUID_CONSOLE_DISPLAY_STATE] {
        let mut handle = std::ptr::null_mut();
        // SAFETY: as above, and `setting` outlives the call.
        let result = unsafe {
            PowerSettingRegisterNotification(
                &raw const setting,
                DEVICE_NOTIFY_CALLBACK,
                recipient,
                &raw mut handle,
            )
        };
        registered(result)?;
        watcher.settings.push(HPOWERNOTIFY(handle as isize));
    }
    Ok(watcher)
}

fn registered(result: WIN32_ERROR) -> Result<(), String> {
    result
        .ok()
        .map_err(|error| format!("could not watch for power events: {error}"))
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let mut all_gone = true;
        if let Some(handle) = self.resume.take() {
            // SAFETY: the handle came from the matching registration.
            let result = unsafe { PowerUnregisterSuspendResumeNotification(handle) };
            all_gone &= result == ERROR_SUCCESS;
        }
        for handle in self.settings.drain(..) {
            // SAFETY: the handle came from the matching registration.
            let result = unsafe { PowerSettingUnregisterNotification(handle) };
            all_gone &= result == ERROR_SUCCESS;
        }
        if all_gone {
            // SAFETY: the pointer came from `Box::into_raw`, and with every
            // registration gone Windows no longer calls it.
            drop(unsafe { Box::from_raw(self.callback) });
        }
    }
}

unsafe extern "system" fn on_power_event(
    context: *const c_void,
    kind: u32,
    setting: *const c_void,
) -> u32 {
    // SAFETY: the context is the watcher's callback, which outlives its
    // registrations.
    let callback = unsafe { &*context.cast::<Callback>() };
    let event = match kind {
        PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => Some(PowerEvent::Resume),
        // SAFETY: for this kind, Windows passes a POWERBROADCAST_SETTING.
        PBT_POWERSETTINGCHANGE => unsafe { setting.cast::<POWERBROADCAST_SETTING>().as_ref() }
            .and_then(|setting| setting_event(setting.PowerSetting, setting.DataLength, setting)),
        _ => None,
    };
    if let Some(event) = event {
        callback(event);
    }
    ERROR_SUCCESS.0
}

fn setting_event(id: GUID, length: u32, setting: &POWERBROADCAST_SETTING) -> Option<PowerEvent> {
    if length as usize != size_of::<u32>() {
        return None;
    }
    // SAFETY: Windows says that four bytes of data follow the header. They
    // need no alignment for an unaligned read.
    let value = unsafe { (&raw const setting.Data).cast::<u32>().read_unaligned() };
    match id {
        // 0 is the adapter, 1 the battery, and 2 a short-term source such as a
        // UPS.
        GUID_ACDC_POWER_SOURCE => Some(PowerEvent::ExternalPower(value == 0)),
        // 0 is off, 1 on, and 2 dimmed.
        GUID_CONSOLE_DISPLAY_STATE => Some(PowerEvent::Display(value != 0)),
        _ => None,
    }
}
