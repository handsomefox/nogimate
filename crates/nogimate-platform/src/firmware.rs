//! The ACPI-WMI interface in `root\WMI`.

use std::path::Path;

use nogimate_core::firmware::{GET_CLASS, SET_CLASS};
use nogimate_core::{Firmware, FirmwareError, Getter, SCHEMA, Setter};
use serde::Deserialize;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Wmi::{
    IMofCompiler, MofCompiler, WBEM_COMPILE_STATUS_INFO, WBEM_E_ACCESS_DENIED,
    WBEM_E_INVALID_CLASS, WBEM_E_NOT_FOUND,
};
use windows::core::{HSTRING, PCWSTR, w};
use wmi::{IWbemClassWrapper, Variant, WMIConnection, WMIError};

use crate::ConnectError;

/// The device's instance name in the DSDT: `PNP0C14` with the UID `DCK`.
const INSTANCE: &str = r"ACPI\PNP0C14\DCK";

/// The laptop's firmware through WMI. It stays on the thread that opened it.
pub struct WmiFirmware {
    connection: WMIConnection,
    get_class: IWbemClassWrapper,
    set_class: IWbemClassWrapper,
    get_path: String,
    set_path: String,
}

/// Connects to the firmware. The WMI classes are registered first when Windows
/// has neither of them, which is the case without `GiMATE`.
///
/// # Errors
/// Returns why the firmware cannot be used.
pub fn connect() -> Result<WmiFirmware, ConnectError> {
    if !crate::machine().is_supported() {
        return Err(ConnectError::Unsupported);
    }
    if !crate::is_elevated() {
        return Err(ConnectError::NotElevated);
    }
    let connection = WMIConnection::with_namespace_path(r"ROOT\WMI").map_err(|e| failed(&e))?;
    if find_class(&connection, GET_CLASS)?.is_none()
        || find_class(&connection, SET_CLASS)?.is_none()
    {
        tracing::info!("registering the firmware's WMI classes");
        register_schema()?;
    }
    let get_class = require_class(&connection, GET_CLASS)?;
    let set_class = require_class(&connection, SET_CLASS)?;
    // GiMATE's class has no getter for the quiet fan switch. The profile
    // still works with it, so that one may be missing.
    let getters = Getter::ALL
        .into_iter()
        .filter(|getter| *getter != Getter::QuietFan)
        .map(|getter| (&get_class, getter.method()));
    let setters = Setter::ALL
        .into_iter()
        .map(|setter| (&set_class, setter.method()));
    let missing: Vec<_> = getters
        .chain(setters)
        .filter(|(class, method)| !has_method(class, method))
        .map(|(_, method)| method)
        .collect();
    if !missing.is_empty() {
        return Err(ConnectError::Incomplete(missing.join(", ")));
    }
    Ok(WmiFirmware {
        get_path: instance_path(&connection, GET_CLASS)?,
        set_path: instance_path(&connection, SET_CLASS)?,
        get_class,
        set_class,
        connection,
    })
}

fn failed(error: &WMIError) -> ConnectError {
    if is_status(error, WBEM_E_ACCESS_DENIED.0) {
        ConnectError::NotElevated
    } else {
        ConnectError::Windows(error.to_string())
    }
}

fn is_status(error: &WMIError, status: i32) -> bool {
    matches!(error, WMIError::HResultError { hres } if *hres == status)
}

fn find_class(
    connection: &WMIConnection,
    class: &str,
) -> Result<Option<IWbemClassWrapper>, ConnectError> {
    match connection.get_object(class) {
        Ok(object) => Ok(Some(object)),
        Err(error)
            if is_status(&error, WBEM_E_NOT_FOUND.0)
                || is_status(&error, WBEM_E_INVALID_CLASS.0) =>
        {
            Ok(None)
        }
        Err(error) => Err(failed(&error)),
    }
}

fn require_class(
    connection: &WMIConnection,
    class: &str,
) -> Result<IWbemClassWrapper, ConnectError> {
    find_class(connection, class)?
        .ok_or_else(|| ConnectError::Windows(format!("{class} is missing after registering it")))
}

fn has_method(class: &IWbemClassWrapper, method: &str) -> bool {
    // A method without parameters returns `Ok(None)`, and an unknown one an
    // error.
    class.get_method(method).is_ok()
}

#[derive(Deserialize)]
struct Instance {
    #[serde(rename = "InstanceName")]
    name: String,
}

fn instance_path(connection: &WMIConnection, class: &str) -> Result<String, ConnectError> {
    let instances: Vec<Instance> = connection
        .raw_query(format!("SELECT InstanceName FROM {class}"))
        .map_err(|error| failed(&error))?;
    let name = instances
        .into_iter()
        .map(|instance| instance.name)
        .find(|name| name.to_ascii_uppercase().starts_with(INSTANCE))
        .ok_or(ConnectError::NoInstance)?;
    Ok(format!(
        r#"{class}.InstanceName="{}""#,
        name.replace('\\', r"\\")
    ))
}

/// Compiles [`SCHEMA`] into the WMI repository, where it stays.
///
/// `IMofCompiler::CompileBuffer` would take it from memory, but it rejects
/// every buffer on Windows 11, compiled ones included. The file goes where
/// only administrators can write, so nothing else can swap it.
fn register_schema() -> Result<(), ConnectError> {
    let file = crate::background::install_directory()
        .map_err(ConnectError::Windows)?
        // Both copies of nogimate can get here at the same time.
        .join(format!("firmware-{}.mof", std::process::id()));
    let written = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, SCHEMA));
    let result = written
        .map_err(|error| ConnectError::Windows(format!("could not write the WMI classes: {error}")))
        .and_then(|()| compile(&file));
    if let Err(error) = std::fs::remove_file(&file) {
        tracing::warn!(%error, "could not delete {}", file.display());
    }
    result
}

fn compile(file: &Path) -> Result<(), ConnectError> {
    let windows = |error: windows::core::Error| ConnectError::Windows(error.to_string());
    // SAFETY: the caller's WMI connection initialized COM on this thread.
    let compiler: IMofCompiler =
        unsafe { CoCreateInstance(&MofCompiler, None, CLSCTX_INPROC_SERVER) }.map_err(windows)?;
    let mut status = WBEM_COMPILE_STATUS_INFO::default();
    // SAFETY: the strings and `status` outlive the call, and the null strings
    // mean the current user.
    let result = unsafe {
        compiler.CompileFile(
            &HSTRING::from(file),
            w!(r"root\WMI"),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            0,
            0,
            0,
            &raw mut status,
        )
    };
    // The compiler reports most errors in `status` rather than its result.
    if status.hRes.0 == WBEM_E_ACCESS_DENIED.0 {
        return Err(ConnectError::NotElevated);
    }
    if status.lPhaseError != 0 {
        return Err(ConnectError::Windows(format!(
            "registering the WMI classes failed in phase {}, line {}: {:#010X}",
            status.lPhaseError, status.FirstLine, status.hRes.0
        )));
    }
    result.map_err(windows)
}

impl WmiFirmware {
    fn call(
        &self,
        class: &IWbemClassWrapper,
        path: &str,
        method: &'static str,
        value: Option<u8>,
    ) -> Result<Option<IWbemClassWrapper>, FirmwareError> {
        let failed = |error: WMIError| FirmwareError::Call {
            method,
            detail: error.to_string(),
        };
        let signature = class
            .get_method(method)
            .map_err(|_| FirmwareError::Missing(method))?;
        let parameters = match (signature, value) {
            (Some(signature), Some(value)) => {
                let parameters = signature.spawn_instance().map_err(failed)?;
                parameters.put_property("Data", value).map_err(failed)?;
                Some(parameters)
            }
            _ => None,
        };
        self.connection
            .exec_method(path, method, parameters.as_ref())
            .map_err(failed)
    }
}

impl Firmware for WmiFirmware {
    fn get(&self, getter: Getter) -> Result<u32, FirmwareError> {
        let method = getter.method();
        let unreadable = |detail: String| FirmwareError::Call { method, detail };
        let output = self
            .call(&self.get_class, &self.get_path, method, None)?
            .ok_or_else(|| unreadable("no value came back".to_owned()))?;
        let value = output
            .get_property("Data")
            .map_err(|error| unreadable(error.to_string()))?;
        number(&value).ok_or_else(|| unreadable(format!("{value:?} is not a number")))
    }

    fn set(&self, setter: Setter, value: u8) -> Result<(), FirmwareError> {
        // The output says nothing useful. An id the firmware does not know
        // echoes the value, and some that it does know return nothing.
        self.call(
            &self.set_class,
            &self.set_path,
            setter.method(),
            Some(value),
        )
        .map(drop)
    }
}

fn number(value: &Variant) -> Option<u32> {
    match *value {
        Variant::UI1(value) => Some(value.into()),
        Variant::UI2(value) => Some(value.into()),
        Variant::UI4(value) => Some(value),
        Variant::I1(value) => value.try_into().ok(),
        Variant::I2(value) => value.try_into().ok(),
        Variant::I4(value) => value.try_into().ok(),
        _ => None,
    }
}
