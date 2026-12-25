//! One writer at a time: the window and the background copy both apply the
//! choices, and a profile is five writes that must not interleave.

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::w;

/// Longer than a full reapply takes, read-back retries included.
const WAIT: Duration = Duration::from_secs(20);

/// Held while writing to the firmware or the records. It must drop on the
/// thread that took it, which the raw handle inside already enforces.
pub struct FirmwareLock(HANDLE);

impl FirmwareLock {
    /// Waits for the lock.
    ///
    /// # Errors
    /// Returns an error when the other copy keeps it too long.
    pub fn acquire() -> Result<Self, String> {
        // SAFETY: the name is a valid NUL-terminated string.
        let handle = unsafe { CreateMutexW(None, false, w!(r"Local\nogimate.firmware")) }
            .map_err(|error| format!("could not create the firmware lock: {error}"))?;
        let wait = u32::try_from(WAIT.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: `handle` is the open mutex from above.
        let result = unsafe { WaitForSingleObject(handle, wait) };
        // An abandoned mutex was held by a copy that ended mid-write. The
        // choices are about to be written again in full, so take it.
        if result == WAIT_OBJECT_0 || result == WAIT_ABANDONED {
            return Ok(Self(handle));
        }
        // SAFETY: `handle` is open and not used again.
        let closed = unsafe { CloseHandle(handle) };
        drop(closed);
        Err("another copy of nogimate is still writing to the firmware".to_owned())
    }
}

impl Drop for FirmwareLock {
    fn drop(&mut self) {
        // SAFETY: this thread owns the mutex behind the open handle.
        let released = unsafe { ReleaseMutex(self.0) };
        // SAFETY: the handle is open and not used again.
        let closed = unsafe { CloseHandle(self.0) };
        if let Err(error) = released.and(closed) {
            tracing::warn!(%error, "could not release the firmware lock");
        }
    }
}
