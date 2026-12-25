//! The scheduled task that runs the background copy at sign-in.
//!
//! The task runs with administrator rights and no prompt, so what it runs must
//! be out of reach of the user's other programs. It therefore starts a copy of
//! the executable under `Program Files`, where only administrators can write,
//! and not the downloaded file.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameSamCompatible};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::TaskScheduler::{
    IRegisteredTask, ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE,
    TASK_LOGON_INTERACTIVE_TOKEN, TASK_STATE_RUNNING, TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{BSTR, HRESULT, PWSTR};

use crate::Background;

const TASK: &str = "nogimate";
/// The argument that starts the copy without a window.
const ARGUMENT: &str = "--background";
/// How long the old copy gets to end, and then to let go of its file.
const STOP_WAIT: Duration = Duration::from_secs(10);

/// Whether the background copy is set up and running.
#[must_use]
pub fn status() -> Background {
    match find_task() {
        Ok(None) => Background::Off,
        Ok(Some(task)) => match is_running(&task) {
            Ok(true) => Background::Running,
            Ok(false) => Background::Stopped,
            Err(error) => Background::Unknown(error),
        },
        Err(error) => Background::Unknown(error),
    }
}

/// Sets up the background copy and starts it, or brings an existing one up to
/// this version. Does nothing when it already runs this version.
///
/// # Errors
/// Returns which step failed.
pub fn install() -> Result<(), String> {
    let current = std::env::current_exe().map_err(|error| error.to_string())?;
    let installed = installed_executable()?;
    let up_to_date = same_file(&current, &installed);
    if let Some(task) = find_task()? {
        if up_to_date && is_running(&task)? {
            return Ok(());
        }
        stop(&task)?;
    }
    if !up_to_date {
        copy(&current, &installed)
            .map_err(|error| format!("could not copy nogimate to Program Files: {error}"))?;
    }
    let xml = task_xml(&user_name()?, &installed.to_string_lossy());
    let empty = VARIANT::default();
    let folder = folder()?;
    // SAFETY: every argument outlives the call, and the empty variants mean
    // the current user and the default access rights.
    let task = unsafe {
        folder.RegisterTask(
            &BSTR::from(TASK),
            &BSTR::from(xml),
            TASK_CREATE_OR_UPDATE.0,
            &empty,
            &empty,
            TASK_LOGON_INTERACTIVE_TOKEN,
            &empty,
        )
    }
    .map_err(|error| format!("could not create the sign-in task: {error}"))?;
    // SAFETY: the task was just registered, and an empty variant passes no
    // arguments.
    unsafe { task.Run(&empty) }
        .map_err(|error| format!("could not start the background copy: {error}"))?;
    tracing::info!(path = %installed.display(), "set up the background copy");
    Ok(())
}

/// Stops the background copy and removes its task and files.
///
/// # Errors
/// Returns which step failed.
pub fn remove() -> Result<(), String> {
    if let Some(task) = find_task()? {
        stop(&task)?;
        // SAFETY: the folder is a live interface and the name a valid string.
        unsafe { folder()?.DeleteTask(&BSTR::from(TASK), 0) }
            .map_err(|error| format!("could not remove the sign-in task: {error}"))?;
    }
    let installed = installed_executable()?;
    match once_released(|| std::fs::remove_file(&installed)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("could not delete {}: {error}", installed.display())),
    }
    if let Some(directory) = installed.parent()
        && let Err(error) = std::fs::remove_dir(directory)
    {
        tracing::debug!(%error, "left {}", directory.display());
    }
    tracing::info!("removed the background copy");
    Ok(())
}

/// `C:\Program Files\nogimate\nogimate.exe`.
fn installed_executable() -> Result<PathBuf, String> {
    Ok(install_directory()?.join("nogimate.exe"))
}

/// `C:\Program Files\nogimate`, where only administrators can write.
pub(crate) fn install_directory() -> Result<PathBuf, String> {
    // SAFETY: the id is a constant, and no token means the current user.
    let path = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }
        .map_err(|error| format!("could not find Program Files: {error}"))?;
    // SAFETY: on success Windows returns a NUL-terminated string.
    let text = unsafe { path.to_string() };
    // SAFETY: the string came from SHGetKnownFolderPath and is not used again.
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(path.as_ptr().cast())) };
    let folder = text.map_err(|error| error.to_string())?;
    Ok(Path::new(&folder).join("nogimate"))
}

fn same_file(left: &Path, right: &Path) -> bool {
    let size = |path: &Path| std::fs::metadata(path).map(|data| data.len());
    match (size(left), size(right)) {
        (Ok(left_size), Ok(right_size)) if left_size == right_size => {
            matches!((std::fs::read(left), std::fs::read(right)), (Ok(a), Ok(b)) if a == b)
        }
        _ => false,
    }
}

/// Copies under another name first, so a failed copy never leaves half an
/// executable for the task to run.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(directory) = to.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let staged = to.with_extension("new");
    std::fs::copy(from, &staged)?;
    once_released(|| std::fs::rename(&staged, to))
}

/// Retries while the old copy still holds its file. The task counts as
/// stopped a moment before its process is gone.
fn once_released<T>(mut operation: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let deadline = Instant::now() + STOP_WAIT;
    loop {
        match operation() {
            Err(error)
                if error.kind() == std::io::ErrorKind::PermissionDenied
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

fn service() -> Result<ITaskService, String> {
    let text = |error: windows::core::Error| format!("could not reach the task scheduler: {error}");
    // Keeps COM initialized for the rest of the call on threads that have not
    // done so. The worker threads already have, through their WMI connection.
    // SAFETY: no reserved argument, and the thread asks for no message loop.
    let entered = unsafe {
        windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        )
    };
    tracing::trace!(?entered, "COM for the task scheduler");
    // SAFETY: COM is initialized on this thread.
    let service: ITaskService =
        unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }.map_err(text)?;
    let empty = VARIANT::default();
    // SAFETY: empty variants mean the local machine and the current user.
    unsafe { service.Connect(&empty, &empty, &empty, &empty) }.map_err(text)?;
    Ok(service)
}

fn folder() -> Result<ITaskFolder, String> {
    // SAFETY: the service is connected and the path a valid string.
    unsafe { service()?.GetFolder(&BSTR::from("\\")) }
        .map_err(|error| format!("could not open the task folder: {error}"))
}

fn find_task() -> Result<Option<IRegisteredTask>, String> {
    // SAFETY: the folder is a live interface and the name a valid string.
    match unsafe { folder()?.GetTask(&BSTR::from(TASK)) } {
        Ok(task) => Ok(Some(task)),
        Err(error)
            if [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND]
                .map(|code| HRESULT::from_win32(code.0))
                .contains(&error.code()) =>
        {
            Ok(None)
        }
        Err(error) => Err(format!("could not look up the sign-in task: {error}")),
    }
}

fn is_running(task: &IRegisteredTask) -> Result<bool, String> {
    // SAFETY: the task is a live interface.
    unsafe { task.State() }
        .map(|state| state == TASK_STATE_RUNNING)
        .map_err(|error| format!("could not read the sign-in task: {error}"))
}

fn stop(task: &IRegisteredTask) -> Result<(), String> {
    if !is_running(task)? {
        return Ok(());
    }
    // SAFETY: the task is a live interface, and the flags must be 0.
    unsafe { task.Stop(0) }
        .map_err(|error| format!("could not stop the background copy: {error}"))?;
    let deadline = Instant::now() + STOP_WAIT;
    while is_running(task)? {
        if Instant::now() > deadline {
            return Err("the background copy did not stop".to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// The current user as `DOMAIN\name`.
fn user_name() -> Result<String, String> {
    let mut buffer = [0_u16; 512];
    let mut length = 512;
    // SAFETY: `length` is the buffer's length in characters.
    let found = unsafe {
        GetUserNameExW(
            NameSamCompatible,
            Some(PWSTR(buffer.as_mut_ptr())),
            &raw mut length,
        )
    };
    if !found {
        return Err("could not find the current user's name".to_owned());
    }
    let name = buffer.get(..length as usize).unwrap_or_default();
    Ok(String::from_utf16_lossy(name))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The task's definition. By default the task scheduler starts nothing on
/// battery, stops tasks when the adapter is removed, and ends them after three
/// days. This one has to run through all of that.
fn task_xml(user: &str, executable: &str) -> String {
    let user = escape(user);
    let executable = escape(executable);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Reapplies the power profile and battery charge limit chosen in nogimate at sign-in, after waking, and when the power source changes.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>3</Count>
    </RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{executable}"</Command>
      <Arguments>{ARGUMENT}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_survives_battery_power_and_time() {
        let xml = task_xml(r"PC\a&b", r"C:\Program Files\nogimate\nogimate.exe");
        for line in [
            "<DisallowStartIfOnBatteries>false<",
            "<StopIfGoingOnBatteries>false<",
            "<ExecutionTimeLimit>PT0S<",
            r"<UserId>PC\a&amp;b</UserId>",
            r#"<Command>"C:\Program Files\nogimate\nogimate.exe"</Command>"#,
        ] {
            assert!(xml.contains(line), "{line}");
        }
    }

    #[test]
    fn waits_for_a_file_in_use() {
        let mut tries = 0;
        let result = once_released(|| {
            tries += 1;
            if tries < 3 {
                Err(std::io::ErrorKind::PermissionDenied.into())
            } else {
                Ok(tries)
            }
        });
        assert_eq!(result.expect("released"), 3);
        let missing = once_released(|| Err::<(), _>(std::io::ErrorKind::NotFound.into()));
        assert_eq!(
            missing.expect_err("not retried").kind(),
            std::io::ErrorKind::NotFound
        );
    }

    #[test]
    fn copies_replace_the_old_file() {
        let directory = std::env::temp_dir().join(format!("nogimate-copy-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("creates");
        let (from, to) = (directory.join("a.exe"), directory.join("sub").join("b.exe"));
        std::fs::write(&from, "one").expect("writes");
        copy(&from, &to).expect("copies");
        assert!(same_file(&from, &to));
        std::fs::write(&from, "two").expect("writes");
        assert!(!same_file(&from, &to));
        copy(&from, &to).expect("replaces");
        assert!(same_file(&from, &to));
        std::fs::remove_dir_all(&directory).expect("cleans up");
    }
}
