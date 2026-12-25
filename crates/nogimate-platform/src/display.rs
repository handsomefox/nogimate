//! The active displays. This module only queries: it must never call
//! `ChangeDisplaySettings` or `SetDisplayConfig`.

use nogimate_core::readings::{Display, GpuVendor};
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, LUID};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsW,
};
use windows::core::PCWSTR;

/// Reads the active displays.
///
/// # Errors
/// Returns an error when Windows cannot be asked.
pub fn read() -> Result<Vec<Display>, String> {
    Ok(active_paths()?.iter().filter_map(display).collect())
}

fn active_paths() -> Result<Vec<DISPLAYCONFIG_PATH_INFO>, String> {
    // The set of displays can change between the two calls, so try again.
    for _ in 0..3 {
        let (mut paths, mut modes) = (0, 0);
        // SAFETY: both counts are valid out-pointers.
        unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &raw mut paths, &raw mut modes)
        }
        .ok()
        .map_err(|error| error.to_string())?;
        let mut path_buffer = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode_buffer = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        // SAFETY: the buffers hold as many elements as the counts say.
        let result = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &raw mut paths,
                path_buffer.as_mut_ptr(),
                &raw mut modes,
                mode_buffer.as_mut_ptr(),
                None,
            )
        };
        if result == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        result.ok().map_err(|error| error.to_string())?;
        path_buffer.truncate(paths as usize);
        return Ok(path_buffer);
    }
    Err("the displays kept changing".to_owned())
}

fn display(path: &DISPLAYCONFIG_PATH_INFO) -> Option<Display> {
    let source = source_name(path.sourceInfo.adapterId, path.sourceInfo.id)?;
    let current = display_mode(&source, ENUM_CURRENT_SETTINGS)?;
    let rate = path.targetInfo.refreshRate;
    let technology = path.targetInfo.outputTechnology;
    Some(Display {
        internal: [
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
        ]
        .contains(&technology),
        width: current.dmPelsWidth,
        height: current.dmPelsHeight,
        refresh_hz: (rate.Denominator != 0)
            .then(|| f64::from(rate.Numerator) / f64::from(rate.Denominator))
            .filter(|hertz| *hertz > 1.0),
        max_refresh_hz: max_refresh(&source, &current),
        gpu: adapter_vendor(path.targetInfo.adapterId),
    })
}

fn display_mode(source: &[u16; 32], mode: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
    let mut settings = DEVMODEW {
        dmSize: u16::try_from(size_of::<DEVMODEW>()).ok()?,
        ..DEVMODEW::default()
    };
    // SAFETY: `source` is a NUL-terminated name from Windows, and `settings`
    // carries its size.
    let found = unsafe { EnumDisplaySettingsW(PCWSTR(source.as_ptr()), mode, &raw mut settings) };
    found.as_bool().then_some(settings)
}

/// The highest refresh rate listed at the current resolution.
fn max_refresh(source: &[u16; 32], current: &DEVMODEW) -> Option<u32> {
    (0..)
        .map_while(|index| display_mode(source, ENUM_DISPLAY_SETTINGS_MODE(index)))
        .filter(|mode| {
            mode.dmPelsWidth == current.dmPelsWidth && mode.dmPelsHeight == current.dmPelsHeight
        })
        .map(|mode| mode.dmDisplayFrequency)
        // 0 and 1 mean the hardware's default rate.
        .filter(|hertz| *hertz > 1)
        .max()
}

fn source_name(adapter: LUID, id: u32) -> Option<[u16; 32]> {
    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: u32::try_from(size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>()).ok()?,
            adapterId: adapter,
            id,
        },
        ..DISPLAYCONFIG_SOURCE_DEVICE_NAME::default()
    };
    // SAFETY: the header is the first field of the struct whose size it gives.
    let result = unsafe { DisplayConfigGetDeviceInfo((&raw mut name).cast()) };
    (result == 0).then_some(name.viewGdiDeviceName)
}

fn adapter_vendor(adapter: LUID) -> GpuVendor {
    let Ok(size) = u32::try_from(size_of::<DISPLAYCONFIG_ADAPTER_NAME>()) else {
        return GpuVendor::Other;
    };
    let mut name = DISPLAYCONFIG_ADAPTER_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
            size,
            adapterId: adapter,
            id: 0,
        },
        ..DISPLAYCONFIG_ADAPTER_NAME::default()
    };
    // SAFETY: the header is the first field of the struct whose size it gives.
    if unsafe { DisplayConfigGetDeviceInfo((&raw mut name).cast()) } != 0 {
        return GpuVendor::Other;
    }
    GpuVendor::from_device_path(&String::from_utf16_lossy(&name.adapterDevicePath))
}
