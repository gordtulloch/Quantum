//! Operating-system differences (SDD 4.4, 4.8): containing driver processes.

use std::io;
use tokio::process::{Child, Command};

/// Makes sure drivers do not outlive the server. Keep it alive for as long as the server runs.
pub struct Containment {
    #[cfg(windows)]
    job: windows_sys::Win32::Foundation::HANDLE,
}

// SAFETY: a job handle is a process-wide kernel handle and may be used from any thread.
#[cfg(windows)]
unsafe impl Send for Containment {}
#[cfg(windows)]
unsafe impl Sync for Containment {}

impl Containment {
    #[cfg(windows)]
    pub fn new() -> io::Result<Self> {
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: plain Win32 calls with a zero-initialised structure of the size we pass.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            );
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Containment { job })
        }
    }

    #[cfg(not(windows))]
    pub fn new() -> io::Result<Self> {
        Ok(Containment {})
    }

    /// Start a driver so that it is contained and does not receive the console's Ctrl-C.
    pub fn spawn(&self, mut command: Command) -> io::Result<Child> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;
            command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        }
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(target_os = "linux")]
        // SAFETY: prctl is async-signal-safe and touches only the new child.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            });
        }
        command.kill_on_drop(true);
        let child = command.spawn()?;
        #[cfg(windows)]
        if let Some(handle) = child.raw_handle() {
            use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
            // SAFETY: both handles are valid for the duration of the call.
            if unsafe { AssignProcessToJobObject(self.job, handle) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(child)
    }
}
