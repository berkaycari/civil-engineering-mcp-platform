//! Cross-platform OS process-tree containment for supervised worker processes.
//!
//! Ensures spawned worker subprocesses cannot leave orphan descendant processes
//! behind when a worker times out, is force-killed, or when its host handle is dropped:
//! - Windows: assigns the child into a dedicated Job Object configured with
//!   `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and explicitly invokes `TerminateJobObject`
//!   on forced termination.
//! - Unix: places the child into a dedicated process group via `setpgid(0, 0)` in
//!   `pre_exec` and delivers `SIGKILL` to `-pgid` on termination or drop.

use std::ffi::c_void;
use std::io;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};

/// Configures `std::process::Command` prior to spawn so the child leads an isolated
/// process tree where supported by the host OS.
pub fn prepare_std_command(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

        // Supervised processes use pipes for I/O and a Job Object for lifetime.
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: `libc::setpgid(0, 0)` is async-signal-safe and puts the new child
        // into its own process group before `exec`, preventing signals or kills from
        // missing detached grandchildren.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setpgid(0, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = cmd;
    }
}

/// Active OS process-tree containment guard bound to a spawned child process.
///
/// Dropping this guard guarantees best-effort termination of the entire contained
/// process tree (Windows `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` on handle close,
/// Unix `kill(-pgid, SIGKILL)` unless already terminated).
#[derive(Debug)]
pub struct ProcessContainmentGuard {
    #[cfg(windows)]
    job_handle: usize,
    #[cfg(unix)]
    pgid: i32,
    terminated: AtomicBool,
}

// SAFETY: `job_handle` stores a process-wide kernel HANDLE owned uniquely by this
// guard and closed once in `Drop`; `TerminateJobObject` / `CloseHandle` and `kill`
// are safe to invoke from any thread.
unsafe impl Send for ProcessContainmentGuard {}
unsafe impl Sync for ProcessContainmentGuard {}

impl ProcessContainmentGuard {
    /// Attaches containment to an already-spawned `std::process::Child`.
    pub fn attach_std_child(child: &Child) -> io::Result<Self> {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            // SAFETY: `child.as_raw_handle()` is valid while `child` is alive and we do not close it.
            unsafe { Self::attach_process(Some(child.id()), Some(child.as_raw_handle())) }
        }
        #[cfg(not(windows))]
        {
            // SAFETY: Non-Windows branch ignores raw handle pointer.
            unsafe { Self::attach_process(Some(child.id()), None) }
        }
    }

    /// Attaches containment using an optional OS PID and optional Windows raw process handle.
    ///
    /// # Safety
    /// If `windows_raw_handle` is `Some`, it must be a valid Windows process `HANDLE`
    /// for the duration of this call (this function borrows the handle and never closes it).
    pub unsafe fn attach_process(
        pid: Option<u32>,
        windows_raw_handle: Option<*mut c_void>,
    ) -> io::Result<Self> {
        #[cfg(windows)]
        {
            Self::attach_windows(pid, windows_raw_handle)
        }
        #[cfg(unix)]
        {
            let _ = windows_raw_handle;
            let pid_val = pid.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "missing child PID for Unix process-group containment",
                )
            })?;
            let pgid = i32::try_from(pid_val).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, "child PID exceeds i32::MAX")
            })?;
            Ok(Self {
                pgid,
                terminated: AtomicBool::new(false),
            })
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = (pid, windows_raw_handle);
            Ok(Self {
                terminated: AtomicBool::new(false),
            })
        }
    }

    #[cfg(windows)]
    unsafe fn attach_windows(
        pid: Option<u32>,
        windows_raw_handle: Option<*mut c_void>,
    ) -> io::Result<Self> {
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
        };

        let job: HANDLE = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }

        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        let ok = unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            let err = io::Error::last_os_error();
            unsafe { CloseHandle(job) };
            return Err(err);
        }

        let (proc_handle, owns_proc_handle): (HANDLE, bool) = if let Some(raw) = windows_raw_handle
        {
            (raw as HANDLE, false)
        } else if let Some(pid_val) = pid {
            let opened = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid_val) };
            if opened.is_null() {
                let err = io::Error::last_os_error();
                unsafe { CloseHandle(job) };
                return Err(err);
            }
            (opened, true)
        } else {
            unsafe { CloseHandle(job) };
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "missing process handle or PID for Windows Job Object containment",
            ));
        };

        let assigned = unsafe { AssignProcessToJobObject(job, proc_handle) };
        let assign_err = if assigned == 0 {
            Some(io::Error::last_os_error())
        } else {
            None
        };
        if owns_proc_handle {
            unsafe { CloseHandle(proc_handle) };
        }
        if let Some(err) = assign_err {
            unsafe { CloseHandle(job) };
            return Err(err);
        }

        Ok(Self {
            job_handle: job as usize,
            terminated: AtomicBool::new(false),
        })
    }

    /// Terminates the entire contained process tree immediately.
    pub fn terminate(&self) -> io::Result<()> {
        if self.terminated.swap(true, Ordering::AcqRel) {
            return Ok(());
        }

        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::HANDLE;
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            if self.job_handle != 0 {
                let ok = unsafe { TerminateJobObject(self.job_handle as HANDLE, 1) };
                if ok == 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        }

        #[cfg(unix)]
        {
            if self.pgid > 0 {
                let rc = unsafe { libc::kill(-self.pgid, libc::SIGKILL) };
                if rc != 0 {
                    let err = io::Error::last_os_error();
                    // ESRCH means all processes in the group have already exited.
                    if err.raw_os_error() != Some(libc::ESRCH) {
                        return Err(err);
                    }
                }
            }
            Ok(())
        }

        #[cfg(not(any(windows, unix)))]
        {
            Ok(())
        }
    }
}

impl Drop for ProcessContainmentGuard {
    fn drop(&mut self) {
        let _ = self.terminate();
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
            if self.job_handle != 0 {
                unsafe { CloseHandle(self.job_handle as HANDLE) };
                self.job_handle = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[cfg(windows)]
    #[test]
    fn windows_job_object_terminates_descendant_subtree() {
        let pid_file = std::env::temp_dir().join(format!(
            "cemp_job_tree_test_{}_{}.pid",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));

        let script = format!(
            "$child = Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 30' -WindowStyle Hidden -PassThru; Set-Content -LiteralPath '{}' -Value $child.Id; Start-Sleep -Seconds 30",
            pid_file.display().to_string().replace('\'', "''")
        );

        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-Command", &script]);
        prepare_std_command(&mut cmd);

        let mut parent = cmd.spawn().expect("spawn powershell parent");
        let guard = ProcessContainmentGuard::attach_std_child(&parent).expect("attach job object");

        // Wait up to 8s for grandchild PID file to appear.
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut grandchild_pid: Option<u32> = None;
        while Instant::now() < deadline {
            if let Ok(raw) = std::fs::read_to_string(&pid_file) {
                if let Ok(parsed) = raw.trim().parse::<u32>() {
                    grandchild_pid = Some(parsed);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }

        let gc_pid = grandchild_pid.expect("grandchild pid should be recorded");

        // Terminate via Job Object — must kill BOTH parent and grandchild.
        guard.terminate().expect("terminate job object");
        let _ = parent.wait();
        drop(guard);

        // Verify grandchild is gone.
        let deadline_gone = Instant::now() + Duration::from_secs(5);
        let mut still_alive = true;
        while Instant::now() < deadline_gone {
            let probe = Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-Command",
                    &format!("if (Get-Process -Id {} -ErrorAction SilentlyContinue) {{ exit 0 }} else {{ exit 1 }}", gc_pid),
                ])
                .status()
                .expect("probe process");
            if !probe.success() {
                still_alive = false;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }

        let _ = std::fs::remove_file(&pid_file);
        assert!(
            !still_alive,
            "grandchild pid {gc_pid} survived Job Object termination"
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_process_group_terminates_descendant_subtree() {
        let pid_file = std::env::temp_dir().join(format!(
            "cemp_pgroup_tree_test_{}_{}.pid",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));

        let script = format!(
            "sleep 30 & echo $! > '{}'; wait",
            pid_file.display().to_string().replace('\'', "'\\''")
        );

        let mut cmd = Command::new("sh");
        cmd.args(["-c", &script]);
        prepare_std_command(&mut cmd);

        let mut parent = cmd.spawn().expect("spawn sh parent");
        let guard = ProcessContainmentGuard::attach_std_child(&parent).expect("attach pgroup");

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut grandchild_pid: Option<i32> = None;
        while Instant::now() < deadline {
            if let Ok(raw) = std::fs::read_to_string(&pid_file) {
                if let Ok(parsed) = raw.trim().parse::<i32>() {
                    grandchild_pid = Some(parsed);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        let gc_pid = grandchild_pid.expect("grandchild pid should be recorded");
        guard.terminate().expect("terminate process group");
        let _ = parent.wait();
        drop(guard);

        let deadline_gone = Instant::now() + Duration::from_secs(3);
        let mut still_alive = true;
        while Instant::now() < deadline_gone {
            let rc = unsafe { libc::kill(gc_pid, 0) };
            if rc != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
                still_alive = false;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        let _ = std::fs::remove_file(&pid_file);
        assert!(
            !still_alive,
            "grandchild pid {gc_pid} survived process group termination"
        );
    }
}
