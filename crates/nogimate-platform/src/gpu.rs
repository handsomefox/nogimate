//! The NVIDIA GPU, through its driver's management library.

use std::ffi::OsStr;

use nogimate_core::readings::{Gpu, GpuReadings};
use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use nvml_wrapper::error::NvmlError;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_CLASS, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW,
    CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL,
    CM_Locate_DevNodeW, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_PowerData, DEVPROPTYPE};
use windows::Win32::System::Power::{CM_POWER_DATA, PowerDeviceD0};
use windows::core::{HSTRING, PCWSTR, w};

/// The device class of display adapters.
const DISPLAY_CLASS: PCWSTR = w!("{4d36e968-e325-11ce-bfc1-08002be10318}");
const NVIDIA: &str = r"PCI\VEN_10DE";

/// Reads the GPU without waking it. The driver's library stays loaded only
/// while the GPU is awake.
pub struct GpuMonitor {
    nvml: Option<Nvml>,
}

impl GpuMonitor {
    #[must_use]
    #[expect(
        clippy::new_without_default,
        reason = "an empty monitor is no default value"
    )]
    pub const fn new() -> Self {
        Self { nvml: None }
    }

    #[must_use]
    pub fn read(&mut self) -> Gpu {
        let Some(device) = nvidia_device() else {
            self.nvml = None;
            return Gpu::Absent;
        };
        // An unknown power state counts as asleep: asking the driver could
        // wake the GPU, and the answer would then be about our own question.
        if !is_awake(&device) {
            self.nvml = None;
            return Gpu::Asleep;
        }
        match self.query() {
            Ok(readings) => Gpu::Awake(readings),
            Err(error) => {
                self.nvml = None;
                Gpu::Unreadable(error.to_string())
            }
        }
    }

    fn query(&mut self) -> Result<GpuReadings, NvmlError> {
        if self.nvml.is_none() {
            // By full path, so a file of that name beside the executable is
            // never loaded with administrator rights.
            let library = crate::system::system_directory().join("nvml.dll");
            self.nvml = Some(Nvml::builder().lib_path(OsStr::new(&library)).init()?);
        }
        let nvml = self.nvml.as_ref().ok_or(NvmlError::Uninitialized)?;
        let device = nvml.device_by_index(0)?;
        let text = |error: NvmlError| error.to_string();
        Ok(GpuReadings {
            name: device.name()?,
            temperature: device.temperature(TemperatureSensor::Gpu).map_err(text),
            power_draw: device.power_usage().map_err(text),
            power_limit: device.enforced_power_limit().map_err(text),
        })
    }
}

/// The device id of the NVIDIA GPU, if Windows lists one.
fn nvidia_device() -> Option<HSTRING> {
    let flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    let mut length = 0;
    // SAFETY: `length` is a valid out-pointer and the filter is a constant.
    let result = unsafe { CM_Get_Device_ID_List_SizeW(&raw mut length, DISPLAY_CLASS, flags) };
    if result != CR_SUCCESS {
        return None;
    }
    let mut buffer = vec![0_u16; usize::try_from(length).ok()?];
    // SAFETY: the wrapper passes the buffer's own length.
    let result = unsafe { CM_Get_Device_ID_ListW(DISPLAY_CLASS, &mut buffer, flags) };
    if result != CR_SUCCESS {
        return None;
    }
    buffer
        .split(|unit| *unit == 0)
        .map(String::from_utf16_lossy)
        .find(|id| id.to_ascii_uppercase().starts_with(NVIDIA))
        .map(HSTRING::from)
}

/// Whether the device is in D0. Windows answers from its own records, so the
/// question does not reach the device.
fn is_awake(device: &HSTRING) -> bool {
    let mut node = 0;
    // SAFETY: `node` is a valid out-pointer and `device` a valid string.
    let result = unsafe { CM_Locate_DevNodeW(&raw mut node, device, CM_LOCATE_DEVNODE_NORMAL) };
    if result != CR_SUCCESS {
        return false;
    }
    let property = DEVPKEY_Device_PowerData;
    let mut data = CM_POWER_DATA::default();
    let mut kind = DEVPROPTYPE::default();
    let Ok(mut size) = u32::try_from(size_of::<CM_POWER_DATA>()) else {
        return false;
    };
    // SAFETY: `size` is the size of `data`, a plain struct that any bytes from
    // the property fit.
    let result = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &raw const property,
            &raw mut kind,
            Some((&raw mut data).cast()),
            &raw mut size,
            0,
        )
    };
    result == CR_SUCCESS && data.PD_MostRecentPowerState == PowerDeviceD0
}
