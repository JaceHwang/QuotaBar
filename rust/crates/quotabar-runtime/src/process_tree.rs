//! OS-isolated child process tree spawning and deterministic termination.
//!
//! This is the sole module in `quotabar-runtime` that permits `unsafe_code` so
//! that Unix process groups (`setpgid`/`killpg`) and Windows Job Objects
//! (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) guarantee zero orphaned `codex`
//! subprocesses after shutdown or crash.

#![allow(unsafe_code)]

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Environment variable names stripped from the isolated child runtime unless explicitly overridden.
const STRIPPED_ENV_KEYS: &[&str] = &["OPENAI_API_KEY", "CODEX_API_KEY"];

/// Running child process owned by a process group (Unix) or Job Object (Windows).
pub struct ManagedProcess {
    child: Child,
    #[cfg(unix)]
    pgid: libc::pid_t,
    #[cfg(windows)]
    job: Option<WindowsJob>,
}

/// Split stdio pipes detached from a newly spawned [`ManagedProcess`].
pub struct ProcessPipes {
    /// Stdin handle for writing JSON-RPC requests.
    pub stdin: ChildStdin,
    /// Stdout handle for reading newline-delimited JSON-RPC responses.
    pub stdout: ChildStdout,
    /// Stderr handle drained on a background thread.
    pub stderr: ChildStderr,
}

impl ManagedProcess {
    /// Spawns `executable` with `arguments`, isolated environment, and process-tree ownership.
    ///
    /// # Errors
    /// Returns [`io::Error`] if spawning fails or stdio pipes cannot be attached.
    pub fn spawn(
        executable: &Path,
        arguments: &[String],
        environment_overrides: &BTreeMap<String, String>,
        working_directory: Option<&Path>,
    ) -> io::Result<(Self, ProcessPipes)> {
        let mut cmd = Command::new(executable);
        cmd.args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if let Some(dir) = working_directory {
            cmd.current_dir(dir);
        }

        for key in STRIPPED_ENV_KEYS {
            if !environment_overrides.contains_key(*key) {
                cmd.env_remove(key);
            }
        }
        for (key, value) in environment_overrides {
            cmd.env(key, value);
        }

        configure_command(&mut cmd);

        let mut child = cmd.spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Failed to capture child stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Failed to capture child stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("Failed to capture child stderr"))?;

        #[cfg(unix)]
        let pgid =
            i32::try_from(child.id()).map_err(|_| io::Error::other("Child PID out of range"))?;

        #[cfg(windows)]
        let job = WindowsJob::attach(&child).ok();

        let managed = Self {
            child,
            #[cfg(unix)]
            pgid,
            #[cfg(windows)]
            job,
        };
        Ok((
            managed,
            ProcessPipes {
                stdin,
                stdout,
                stderr,
            },
        ))
    }

    /// Returns the OS process identifier of the child process.
    #[must_use]
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Checks whether the child process has already exited without blocking.
    pub fn has_exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    /// Gracefully waits for the child to exit after stdin closure, escalating to
    /// process-tree termination (`SIGTERM` -> `SIGKILL` on Unix, Job Object termination on Windows).
    pub fn terminate_tree(&mut self, grace: Duration) {
        if self.wait_until_exited(grace) {
            return;
        }

        #[cfg(unix)]
        {
            send_unix_group_signal(self.pgid, libc::SIGTERM);
            if self.wait_until_exited(Duration::from_secs(2)) {
                return;
            }
            send_unix_group_signal(self.pgid, libc::SIGKILL);
        }

        #[cfg(windows)]
        {
            if let Some(job) = self.job.as_ref() {
                job.terminate();
            }
        }

        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn wait_until_exited(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) | Err(_) => return true,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        return false;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }
}

impl Drop for ManagedProcess {
    fn drop(&mut self) {
        if !self.has_exited() {
            self.terminate_tree(Duration::from_millis(250));
        }
    }
}

#[cfg(unix)]
fn enter_own_process_group() -> io::Result<()> {
    // SAFETY: `libc::setpgid(0, 0)` is async-signal-safe per POSIX and sets PGID = PID
    // for the newly forked child process before `exec`.
    let rc = unsafe { libc::setpgid(0, 0) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(unix)]
fn configure_command(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;

    // SAFETY: `enter_own_process_group` invokes only POSIX async-signal-safe `setpgid(0, 0)`.
    unsafe {
        cmd.pre_exec(enter_own_process_group);
    }
}

#[cfg(unix)]
fn send_unix_group_signal(pgid: libc::pid_t, signal: libc::c_int) {
    if pgid <= 1 {
        return;
    }
    // SAFETY: Sending a signal to `-pgid` targets only the child process group
    // created via `setpgid(0, 0)` during spawn; `pgid > 1` prevents signaling PID 0/-1.
    let _ = unsafe { libc::kill(-pgid, signal) };
}

#[cfg(windows)]
fn configure_command(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(windows)]
struct WindowsJob {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl WindowsJob {
    fn attach(child: &Child) -> io::Result<Self> {
        use std::mem::{size_of, zeroed};
        use std::os::windows::io::AsRawHandle;
        use std::ptr::null;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };

        // SAFETY: Creating an anonymous Windows Job Object with default security attributes.
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }

        // SAFETY: Zero-initializing a POD Win32 struct before setting `LimitFlags`.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        let info_size =
            u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).unwrap_or(0);
        // SAFETY: `handle` is a valid job object handle and `info` points to an initialized
        // `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` struct of size `info_size`.
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                info_size,
            )
        };
        if ok == 0 {
            let err = io::Error::last_os_error();
            // SAFETY: Closing our newly created job handle on error.
            unsafe {
                CloseHandle(handle);
            }
            return Err(err);
        }

        let proc_handle = child.as_raw_handle();
        // SAFETY: `handle` is a valid job handle and `proc_handle` is the live child process handle.
        let assigned = unsafe { AssignProcessToJobObject(handle, proc_handle.cast()) };
        if assigned == 0 {
            let err = io::Error::last_os_error();
            // SAFETY: Closing our job handle when assignment fails.
            unsafe {
                CloseHandle(handle);
            }
            return Err(err);
        }

        Ok(Self { handle })
    }

    fn terminate(&self) {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        if !self.handle.is_null() {
            // SAFETY: `self.handle` is a live job object owned by `Self`.
            let _ = unsafe { TerminateJobObject(self.handle, 1) };
        }
    }
}

#[cfg(windows)]
impl Drop for WindowsJob {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        if !self.handle.is_null() {
            // SAFETY: `self.handle` is closed exactly once on drop.
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

#[cfg(not(any(unix, windows)))]
fn configure_command(_cmd: &mut Command) {}
