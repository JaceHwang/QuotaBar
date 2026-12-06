//! CLI argument parsing, update health-check acknowledgement, helper readiness polling,
//! and startup/shutdown diagnostic formatting.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use quotabar_model::{RefreshPhase, UtcTimestamp as ModelTimestamp};
use quotabar_updater::HELPER_READY_TIMEOUT_SECS;
use quotabar_updater::error::{UpdaterError, UpdaterResult};
use quotabar_updater::package::paths_equal;
use quotabar_updater::transaction::{UpdateInstallJob, UpdateLocations};
use quotabar_updater::version::UtcTimestamp;

/// Returns the current wall-clock UTC timestamp as [`quotabar_model::UtcTimestamp`].
#[must_use]
pub fn now_utc() -> ModelTimestamp {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    ModelTimestamp::from_millis(millis)
}

/// Parsed command-line mode for `QuotaBar.exe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliMode {
    /// Signal existing instance to shut down cleanly (`--quit`).
    Quit,
    /// Normal application launch (with optional `--update-health <job-dir> <nonce>` handshake).
    Run {
        /// Optional health acknowledgement parameters passed by `QuotaBar.Setup.exe`.
        update_health: Option<UpdateHealthRequest>,
    },
}

/// Parameters for `--update-health <job-dir> <nonce>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateHealthRequest {
    /// Update job directory passed by the setup helper.
    pub job_dir: PathBuf,
    /// 64-char hex nonce matching `job.json`.
    pub nonce: String,
}

/// Parses `QuotaBar.exe` command-line arguments (excluding argv\[0\]).
#[must_use]
pub fn parse_cli_args<I, S>(args: I) -> CliMode
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let items: Vec<String> = args.into_iter().map(|s| s.as_ref().to_owned()).collect();
    if items.iter().any(|arg| arg == "--quit") {
        return CliMode::Quit;
    }
    let update_health = items
        .iter()
        .position(|arg| arg == "--update-health")
        .map(|idx| UpdateHealthRequest {
            job_dir: PathBuf::from(items.get(idx + 1).cloned().unwrap_or_default()),
            nonce: items.get(idx + 2).cloned().unwrap_or_default(),
        });
    CliMode::Run { update_health }
}

/// Validates and acknowledges an in-app update startup health check by writing `health.json`.
///
/// Mirrors C# `UpdateLocations.AcknowledgeHealth`:
/// 1. Executable must be `<locations.target>/QuotaBar.exe`.
/// 2. `job_dir` must resolve inside `locations.cache` as a GUID directory without links.
/// 3. `job.json` must match `locations.target`, `nonce`, remain unexpired, and have `consumed`.
/// 4. Atomically writes `<job_dir>/health.json`.
///
/// # Errors
/// Returns [`UpdaterError`] if any verification or receipt write fails.
pub fn acknowledge_update_health(
    request: &UpdateHealthRequest,
    executable: &Path,
    locations: &UpdateLocations,
    now: UtcTimestamp,
) -> UpdaterResult<()> {
    if request.job_dir.as_os_str().is_empty() || request.nonce.is_empty() {
        return Err(UpdaterError::io("Unexpected health target"));
    }
    let expected_exe = locations.target.join("QuotaBar.exe");
    if !paths_equal(executable, &expected_exe) {
        return Err(UpdaterError::io("Unexpected health target"));
    }
    let directory = locations.resolve_job_directory(&request.job_dir)?;
    let job = UpdateInstallJob::read(&directory)?;
    let expires = UtcTimestamp::parse_rfc3339(&job.expires_at)
        .map_err(|_| UpdaterError::io("Invalid health handshake"))?;
    if !paths_equal(Path::new(&job.target), &locations.target)
        || job.nonce != request.nonce
        || now.diff_nanos(expires) >= 0
        || !directory.join("consumed").exists()
    {
        return Err(UpdaterError::io("Invalid health handshake"));
    }
    job.write_receipt("health", &directory)?;
    Ok(())
}

/// Waits with a monotonic clock (default 120s) for `QuotaBar.Setup.exe` to write `ready.json`.
///
/// Mirrors C# `UpdateHelperReadiness.WaitAsync`.
///
/// # Errors
/// Returns [`UpdaterError`] if cancelled, helper exits early, or readiness times out.
pub fn wait_for_helper_readiness<R, E, C>(
    mut ready: R,
    mut exited: E,
    mut cancelled: C,
    timeout: Duration,
    poll_interval: Duration,
) -> UpdaterResult<()>
where
    R: FnMut() -> bool,
    E: FnMut() -> bool,
    C: FnMut() -> bool,
{
    let start = Instant::now();
    while !ready() {
        if cancelled() {
            return Err(UpdaterError::io("Update cancelled"));
        }
        if exited() {
            return Err(UpdaterError::io(
                "Update helper exited before becoming ready",
            ));
        }
        if start.elapsed() >= timeout {
            return Err(UpdaterError::io("Update helper readiness timed out"));
        }
        thread::sleep(poll_interval);
    }
    if cancelled() {
        return Err(UpdaterError::io("Update cancelled"));
    }
    Ok(())
}

/// Default bounded readiness wait timeout (`120` seconds).
#[must_use]
pub const fn default_helper_ready_timeout() -> Duration {
    Duration::from_secs(HELPER_READY_TIMEOUT_SECS)
}

/// Formats `RefreshPhase` in `PascalCase` matching existing Windows `standalone-state.txt` contracts
/// checked by `scripts/test-windows-standalone-startup.py`.
#[must_use]
pub const fn phase_diagnostic_name(phase: RefreshPhase) -> &'static str {
    match phase {
        RefreshPhase::Loading => "Loading",
        RefreshPhase::Ready => "Ready",
        RefreshPhase::Offline => "Offline",
        RefreshPhase::NeedsLogin => "NeedsLogin",
        RefreshPhase::SigningIn => "SigningIn",
        RefreshPhase::Unsupported => "Unsupported",
    }
}

/// Formats the `standalone-state.txt` diagnostic line.
#[must_use]
#[allow(clippy::fn_params_excessive_bools)]
pub fn format_standalone_diagnostic(
    pid: u32,
    phase: RefreshPhase,
    has_quota: bool,
    floating_visible: bool,
    floating_enabled: bool,
    detail_visible: bool,
) -> String {
    format!(
        "pid={pid} mode=standalone phase={} has_quota={has_quota} host_ui=false floating_visible={floating_visible} floating_enabled={floating_enabled} detail_visible={detail_visible}\n",
        phase_diagnostic_name(phase),
    )
}

/// Formats the `shutdown-state.txt` diagnostic line.
#[must_use]
pub fn format_shutdown_diagnostic(pid: u32, stage: &str) -> String {
    format!("pid={pid} stage={stage}\n")
}

/// Best-effort write of a diagnostic file, creating parent directories if needed.
pub fn write_diagnostic_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, content);
}
