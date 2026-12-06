//! Managed in-app update job validation, handshake receipts, and transactional execution.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::channel::UpdateChannelStore;
use crate::error::{UpdaterError, UpdaterResult};
use crate::file_ops::{FileLock, FileOpsBackend, InstallationState};
use crate::installer::{InstallHooks, TransactionInstaller};
use crate::package::{
    is_link_or_reparse_point, paths_equal, reject_links, to_absolute_path, verify_package_dir,
};
use crate::staging::{DownloadedUpdate, verify_staged};
use crate::trusted::{TrustedUpdateRelease, verify_file_asset, verify_provenance};
use crate::version::{
    ProductVersion, UtcTimestamp, is_lowercase_hex, is_valid_guid, new_unique_id,
};

/// Maximum permitted size of `job.json` (64 KiB exclusive).
pub const MAX_JOB_BYTES: u64 = 65_536;

/// Maximum permitted size of a receipt JSON file (4 KiB exclusive).
pub const MAX_RECEIPT_BYTES: u64 = 4096;

/// Maximum permitted expiry window for an update job (601 seconds).
pub const MAX_JOB_TTL_SECS: i64 = 601;

/// Maximum age after `expiresAt` during which a completed result receipt is still surfaced (1 day).
pub const RESULT_RETENTION_SECS: i64 = 86_400;

/// Maximum time to wait for the parent application to exit after writing `ready.json`.
pub const PARENT_EXIT_TIMEOUT: Duration = Duration::from_secs(20);

/// Maximum time to wait for the newly installed application to write `health.json`.
pub const HEALTH_ACK_TIMEOUT: Duration = Duration::from_secs(15);

/// Post-acknowledgement stability window during which the new application must remain alive.
pub const HEALTH_STABILITY_WINDOW: Duration = Duration::from_secs(2);

/// Polling interval while waiting for `health.json`.
pub const HEALTH_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Terminal outcome phase reported back to the restarted application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateOutcomePhase {
    /// Update completed and health check succeeded.
    Succeeded,
    /// Update failed and automatically rolled back to the previous installation.
    RolledBack,
    /// Update failed before replacement or left recovery pending.
    Failed,
}

/// Managed update job specification written by `QuotaBar.Windows` to `<job-dir>/job.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInstallJob {
    /// Job schema version (`1`).
    #[serde(alias = "Schema")]
    pub schema: i32,
    /// Unique operation GUID.
    #[serde(rename = "operationID", alias = "OperationID")]
    pub operation_id: String,
    /// Expected installation target directory.
    #[serde(alias = "Target")]
    pub target: String,
    /// Process ID of the launching parent `QuotaBar.exe`.
    #[serde(rename = "parentPID", alias = "ParentPID")]
    pub parent_pid: i32,
    /// 64-char lowercase hex handshake nonce.
    #[serde(alias = "Nonce")]
    pub nonce: String,
    /// RFC 3339 UTC expiration timestamp.
    #[serde(rename = "expiresAt", alias = "ExpiresAt")]
    pub expires_at: String,
    /// Verified release metadata and asset digests.
    #[serde(alias = "Release")]
    pub release: TrustedUpdateRelease,
}

/// Signed-by-nonce handshake/outcome receipt stored as `<kind>.json` inside the job directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateReceipt {
    /// Receipt schema version (`1`).
    #[serde(alias = "Schema")]
    pub schema: i32,
    /// Operation GUID matching `job.json`.
    #[serde(rename = "operationID", alias = "OperationID")]
    pub operation_id: String,
    /// Nonce matching `job.json`.
    #[serde(alias = "Nonce")]
    pub nonce: String,
    /// Receipt kind (`ready`, `handoff`, `health`, `succeeded`, `rolledBack`, `failed`).
    #[serde(alias = "Kind")]
    pub kind: String,
}

#[derive(Debug, Serialize)]
struct FailureRecord<'a> {
    schema: i32,
    #[serde(rename = "operationID")]
    operation_id: &'a str,
    stage: &'a str,
    #[serde(rename = "hResult")]
    hresult: i32,
    error: String,
    #[serde(rename = "helperPID")]
    helper_pid: u32,
    #[serde(rename = "workingDirectory")]
    working_directory: String,
    #[serde(rename = "moveSource")]
    move_source: Option<&'a str>,
    #[serde(rename = "moveDestination")]
    move_destination: Option<&'a str>,
    #[serde(rename = "moveAttempts")]
    move_attempts: Option<u32>,
    #[serde(rename = "recordedAt")]
    recorded_at: String,
}

impl UpdateInstallJob {
    /// Validates job schema, GUID, target path, parent PID, nonce, expiration, replay marker,
    /// beta consent, commit SHA, and absence of symlinks/reparse points.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if any contract check fails.
    pub fn validate(
        &self,
        directory: &Path,
        expected_target: &Path,
        now: UtcTimestamp,
        allow_beta: bool,
    ) -> UpdaterResult<()> {
        let expires = UtcTimestamp::parse_rfc3339(&self.expires_at)
            .map_err(|_| UpdaterError::io("Invalid, expired or consumed update job"))?;
        let ttl_nanos = expires.diff_nanos(now);
        let max_ttl_nanos = i128::from(MAX_JOB_TTL_SECS) * 1_000_000_000;

        if self.schema != 1
            || !is_valid_guid(&self.operation_id)
            || !paths_equal(Path::new(&self.target), expected_target)
            || self.parent_pid <= 1
            || !is_lowercase_hex(&self.nonce, 64)
            || ttl_nanos <= 0
            || ttl_nanos > max_ttl_nanos
            || directory.join("consumed").exists()
            || !is_lowercase_hex(&self.release.source_commit, 40)
        {
            return Err(UpdaterError::io("Invalid, expired or consumed update job"));
        }

        let version = ProductVersion::parse(&self.release.version)
            .map_err(|_| UpdaterError::io("Invalid update version"))?;
        if version.is_beta() && !allow_beta {
            return Err(UpdaterError::io("Beta consent is required"));
        }
        reject_links(directory)?;
        Ok(())
    }

    /// Reads and parses `<directory>/job.json`, rejecting oversized files.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if `job.json` is missing, `>= 64 KiB`, or invalid JSON.
    pub fn read(directory: &Path) -> UpdaterResult<Self> {
        let path = directory.join("job.json");
        let meta = fs::metadata(&path)?;
        if meta.len() >= MAX_JOB_BYTES {
            return Err(UpdaterError::io("Oversized job"));
        }
        let bytes = fs::read(&path)?;
        serde_json::from_slice(&bytes).map_err(|_| UpdaterError::io("Invalid update job"))
    }

    /// Atomically writes `job.json` into `directory`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if writing or committing fails.
    pub fn write(&self, directory: &Path) -> UpdaterResult<()> {
        atomic_json_write(&directory.join("job.json"), self)
    }

    /// Atomically writes a `<kind>.json` receipt into `directory`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if writing or committing the receipt fails.
    pub fn write_receipt(&self, kind: &str, directory: &Path) -> UpdaterResult<()> {
        let receipt = UpdateReceipt {
            schema: 1,
            operation_id: self.operation_id.clone(),
            nonce: self.nonce.clone(),
            kind: kind.to_owned(),
        };
        atomic_json_write(&directory.join(format!("{kind}.json")), &receipt)
    }

    /// Best-effort receipt write that suppresses filesystem errors (matching `TryReceipt`).
    pub fn try_write_receipt(&self, kind: &str, directory: &Path) {
        let _ = self.write_receipt(kind, directory);
    }

    /// Returns true if `<directory>/<kind>.json` exists, is `< 4 KiB`, and matches this job's
    /// schema, operation ID, nonce, and kind.
    #[must_use]
    pub fn has_receipt(&self, kind: &str, directory: &Path) -> bool {
        let path = directory.join(format!("{kind}.json"));
        let Ok(meta) = fs::metadata(&path) else {
            return false;
        };
        if !meta.is_file() || meta.len() >= MAX_RECEIPT_BYTES {
            return false;
        }
        let Ok(bytes) = fs::read(&path) else {
            return false;
        };
        let Ok(receipt) = serde_json::from_slice::<UpdateReceipt>(&bytes) else {
            return false;
        };
        receipt.schema == 1
            && receipt.operation_id == self.operation_id
            && receipt.nonce == self.nonce
            && receipt.kind == kind
    }

    /// Best-effort diagnostic failure log written to `<directory>/failure.json`.
    pub fn record_failure(&self, stage: &str, error: &UpdaterError, directory: &Path) {
        let cwd = std::env::current_dir().map_or_default(|p| p.display().to_string());
        let move_ctx = error.move_context();
        let record = FailureRecord {
            schema: 1,
            operation_id: &self.operation_id,
            stage,
            hresult: error.hresult(),
            error: error.to_string(),
            helper_pid: std::process::id(),
            working_directory: cwd,
            move_source: move_ctx.map(|c| c.source.as_str()),
            move_destination: move_ctx.map(|c| c.destination.as_str()),
            move_attempts: move_ctx.map(|c| c.attempts),
            recorded_at: UtcTimestamp::now().to_rfc3339(),
        };
        let _ = atomic_json_write(&directory.join("failure.json"), &record);
    }

    /// Scans `cache` for the newest unpresented completed update job targeting `expected_target`,
    /// marks it `presented`, and returns its outcome phase.
    #[must_use]
    pub fn consume_result(
        cache: &Path,
        expected_target: &Path,
        now: UtcTimestamp,
    ) -> Option<UpdateOutcomePhase> {
        let entries = fs::read_dir(cache).ok()?;
        let mut dirs: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&path)
                && meta.is_dir()
            {
                let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                dirs.push((modified, path));
            }
        }
        dirs.sort_by_key(|a| std::cmp::Reverse(a.0));

        for (_, directory) in dirs.into_iter().take(100) {
            let Some(name) = directory.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_valid_guid(name) || directory.join("presented").exists() {
                continue;
            }
            if reject_links(&directory).is_err() {
                continue;
            }
            let Ok(job) = Self::read(&directory) else {
                continue;
            };
            let Ok(expires) = UtcTimestamp::parse_rfc3339(&job.expires_at) else {
                continue;
            };
            if !paths_equal(Path::new(&job.target), expected_target) {
                continue;
            }
            if now.diff_nanos(expires) > i128::from(RESULT_RETENTION_SECS) * 1_000_000_000 {
                continue;
            }
            for (kind, phase) in [
                ("succeeded", UpdateOutcomePhase::Succeeded),
                ("rolledBack", UpdateOutcomePhase::RolledBack),
                ("failed", UpdateOutcomePhase::Failed),
            ] {
                if job.has_receipt(kind, &directory) {
                    if fs::write(directory.join("presented"), b"").is_ok() {
                        return Some(phase);
                    }
                    break;
                }
            }
        }
        None
    }
}

/// Atomically writes JSON to `path` via a unique temp file + flush + `InstallationState::commit`.
///
/// # Errors
/// Returns [`UpdaterError`] if writing, flushing, or committing fails.
pub fn atomic_json_write<T: Serialize>(path: &Path, value: &T) -> UpdaterResult<()> {
    let mut temp_os = path.as_os_str().to_os_string();
    temp_os.push(format!(".{}", new_unique_id()));
    let temp = PathBuf::from(temp_os);

    let bytes = serde_json::to_vec(value)?;
    let write_res = (|| -> UpdaterResult<()> {
        {
            let mut out = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)?;
            out.write_all(&bytes)?;
            out.sync_all()?;
        }
        InstallationState::commit(&temp, path)?;
        Ok(())
    })();

    if write_res.is_err() && temp.exists() {
        let _ = fs::remove_file(&temp);
    }
    write_res
}

/// Exclusive update handoff reservation held in `<target-parent>/.QuotaBar-install/handoff.lock`.
#[derive(Debug)]
pub struct UpdateHandoffReservation {
    _lock: FileLock,
}

impl UpdateHandoffReservation {
    /// Acquires the update handoff lock for `target`, rejecting links on the store or lock file.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if the store/lock is a link or another helper holds the lock.
    pub fn acquire(target: &Path) -> UpdaterResult<Self> {
        let target_abs = to_absolute_path(target)?;
        let parent = target_abs
            .parent()
            .ok_or_else(|| UpdaterError::io("Installation target has no parent directory"))?;
        let store = parent.join(".QuotaBar-install");
        fs::create_dir_all(&store)?;
        let path = store.join("handoff.lock");
        if is_link_or_reparse_point(&store)?
            || ((path.exists() || fs::symlink_metadata(&path).is_ok())
                && is_link_or_reparse_point(&path)?)
        {
            return Err(UpdaterError::io("Linked update reservation"));
        }
        let lock = FileLock::acquire(&path)?;
        Ok(Self { _lock: lock })
    }
}

/// Standard per-user update locations.
#[derive(Debug, Clone)]
pub struct UpdateLocations {
    /// Per-user installation target (`%LOCALAPPDATA%\Programs\QuotaBar`).
    pub target: PathBuf,
    /// Per-user update job cache (`%LOCALAPPDATA%\QuotaBar\Updates`).
    pub cache: PathBuf,
    /// Per-user channel preference file (`%LOCALAPPDATA%\QuotaBar\update-channel.json`).
    pub channel_preferences: PathBuf,
}

impl UpdateLocations {
    /// Constructs standard Windows locations rooted under `%LOCALAPPDATA%`.
    #[must_use]
    pub fn from_local_app_data(local_app_data: &Path) -> Self {
        Self {
            target: local_app_data.join("Programs").join("QuotaBar"),
            cache: local_app_data.join("QuotaBar").join("Updates"),
            channel_preferences: local_app_data
                .join("QuotaBar")
                .join(quotabar_store::UPDATE_CHANNEL_FILE),
        }
    }

    /// Resolves and validates a managed update job directory against `self.cache`.
    ///
    /// Must be called before changing the process working directory so relative paths resolve
    /// against the caller's inherited working directory.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if `path` is outside `self.cache`, is not a GUID folder, or
    /// contains links/reparse points.
    pub fn resolve_job_directory(&self, path: &Path) -> UpdaterResult<PathBuf> {
        let full = to_absolute_path(path)?;
        let cache_abs = to_absolute_path(&self.cache)?;
        let parent_ok = full.parent().is_some_and(|p| paths_equal(p, &cache_abs));
        let name_ok = full
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_valid_guid);
        if !parent_ok || !name_ok {
            return Err(UpdaterError::io("Unmanaged update directory"));
        }
        reject_links(&full)?;
        Ok(full)
    }
}

/// Handle to the verified launching parent process.
pub trait ParentProcessHandle {
    /// Waits up to `timeout` for the parent process to exit. Returns `Ok(true)` if it exited.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if waiting fails.
    fn wait_for_exit(&mut self, timeout: Duration) -> UpdaterResult<bool>;
}

/// Handle to a newly launched application process during startup health verification.
pub trait ChildProcessHandle {
    /// Returns true if the child process has already exited.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if querying exit state fails.
    fn has_exited(&mut self) -> UpdaterResult<bool>;

    /// Waits up to `timeout` for the child process to exit. Returns `Ok(true)` if it exited.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if waiting fails.
    fn wait_for_exit(&mut self, timeout: Duration) -> UpdaterResult<bool>;

    /// Kills the child process (and its process tree) and waits up to `timeout` for termination.
    fn kill_tree_and_wait(&mut self, timeout: Duration);
}

/// Platform runtime abstraction for process lifecycle and disk-space queries during `update`.
pub trait UpdateRuntime {
    /// Parent process handle type.
    type Parent: ParentProcessHandle;
    /// Spawned child process handle type.
    type Child: ChildProcessHandle;

    /// Returns available free bytes for the filesystem containing `path`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if free space cannot be determined.
    fn available_disk_space(&self, path: &Path) -> UpdaterResult<u64>;

    /// Opens `pid` and verifies its executable path matches `expected_exe`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if the process cannot be opened or does not match `expected_exe`.
    fn open_verified_parent(
        &mut self,
        pid: u32,
        expected_exe: &Path,
    ) -> UpdaterResult<Self::Parent>;

    /// Spawns `exe` with working directory `working_dir` and `args`, returning a controllable handle.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if spawning fails.
    fn spawn_health_checked(
        &mut self,
        exe: &Path,
        working_dir: &Path,
        args: &[String],
    ) -> UpdaterResult<Self::Child>;

    /// Launches `exe` detached with working directory `working_dir` and `args`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if launching fails.
    fn launch_detached(
        &mut self,
        exe: &Path,
        working_dir: &Path,
        args: &[String],
    ) -> UpdaterResult<()>;

    /// Timing configuration for parent exit and startup health verification.
    fn timings(&self) -> UpdateTimings {
        UpdateTimings::default()
    }
}

/// Configurable timeouts for [`run_update_transaction`], allowing deterministic fast unit tests.
#[derive(Debug, Clone, Copy)]
pub struct UpdateTimings {
    /// Maximum wait for parent process exit.
    pub parent_exit_timeout: Duration,
    /// Maximum wait for `health.json`.
    pub health_ack_timeout: Duration,
    /// Post-health stability window.
    pub health_stability_window: Duration,
    /// Polling interval while waiting for `health.json`.
    pub health_poll_interval: Duration,
}

impl Default for UpdateTimings {
    fn default() -> Self {
        Self {
            parent_exit_timeout: PARENT_EXIT_TIMEOUT,
            health_ack_timeout: HEALTH_ACK_TIMEOUT,
            health_stability_window: HEALTH_STABILITY_WINDOW,
            health_poll_interval: HEALTH_POLL_INTERVAL,
        }
    }
}

/// Executes the complete managed in-app update transaction:
/// verification -> handoff reservation -> parent identity check -> `consumed` + `ready.json` ->
/// parent exit + `handoff.json` + beta re-check -> transactional install + health handshake ->
/// rollback & relaunch on failure -> `succeeded.json`.
///
/// # Errors
/// Returns [`UpdaterError`] on any validation, handshake, install, or startup-health failure.
pub fn run_update_transaction<H, B, R>(
    job: &UpdateInstallJob,
    directory: &Path,
    locations: &UpdateLocations,
    installer: &mut TransactionInstaller<H, B>,
    runtime: &mut R,
) -> UpdaterResult<()>
where
    H: InstallHooks,
    B: FileOpsBackend,
    R: UpdateRuntime,
{
    let allow_beta = UpdateChannelStore::new(&locations.channel_preferences).load();
    job.validate(
        directory,
        &locations.target,
        UtcTimestamp::now(),
        allow_beta,
    )?;
    let _reservation = UpdateHandoffReservation::acquire(&locations.target)?;

    let candidate = verify_prepared_candidate(job, directory, runtime)?;

    let target_dir = PathBuf::from(&job.target);
    let target_exe = target_dir.join("QuotaBar.exe");
    let parent_pid =
        u32::try_from(job.parent_pid).map_err(|_| UpdaterError::io("Invalid parent PID"))?;
    let mut parent = runtime.open_verified_parent(parent_pid, &target_exe)?;

    let _op_lock = FileLock::acquire(&directory.join("operation.lock"))?;
    {
        let consumed = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join("consumed"))?;
        consumed.sync_all()?;
    }

    job.write_receipt("ready", directory)?;
    let timings = runtime.timings();
    if !parent.wait_for_exit(timings.parent_exit_timeout)? {
        job.write_receipt("failed", directory)?;
        return Err(UpdaterError::io(
            "Parent did not exit; installation unchanged",
        ));
    }
    if !job.has_receipt("handoff", directory) {
        job.write_receipt("failed", directory)?;
        return Err(UpdaterError::io(
            "Parent exited without update handoff permission",
        ));
    }

    if ProductVersion::parse(&job.release.version)?.is_beta()
        && !UpdateChannelStore::new(&locations.channel_preferences).load()
    {
        job.try_write_receipt("failed", directory);
        let _ = runtime.launch_detached(&target_exe, &target_dir, &[]);
        return Err(UpdaterError::io("Beta consent was revoked"));
    }

    let mut started: Option<R::Child> = None;
    let mut stage = "installation";
    let dir_arg = directory.to_string_lossy().into_owned();
    let health_args = vec!["--update-health".to_owned(), dir_arg, job.nonce.clone()];

    let install_result = {
        let mut verify_health = || -> UpdaterResult<()> {
            stage = "startup";
            let mut child = runtime.spawn_health_checked(&target_exe, &target_dir, &health_args)?;
            let deadline = Instant::now() + timings.health_ack_timeout;
            while !job.has_receipt("health", directory) {
                if child.has_exited()? || Instant::now() >= deadline {
                    started = Some(child);
                    return Err(UpdaterError::io("Updated app did not acknowledge startup"));
                }
                thread::sleep(timings.health_poll_interval);
            }
            if child.wait_for_exit(timings.health_stability_window)? {
                started = Some(child);
                return Err(UpdaterError::io("Updated app exited during startup"));
            }
            started = Some(child);
            stage = "installation";
            Ok(())
        };
        installer.install(&candidate, Some(&mut verify_health))
    };

    if let Err(err) = install_result {
        job.record_failure(stage, &err, directory);
        if let Some(mut child) = started
            && !child.has_exited().unwrap_or(true)
        {
            child.kill_tree_and_wait(Duration::from_secs(6));
        }
        let kind = if installer.recovery_pending() {
            "failed"
        } else {
            "rolledBack"
        };
        job.try_write_receipt(kind, directory);
        if !installer.recovery_pending() {
            let _ = runtime.launch_detached(&target_exe, &target_dir, &[]);
        }
        return Err(err);
    }

    job.try_write_receipt("succeeded", directory);
    Ok(())
}

fn verify_prepared_candidate<R: UpdateRuntime>(
    job: &UpdateInstallJob,
    directory: &Path,
    runtime: &R,
) -> UpdaterResult<PathBuf> {
    let archive = directory.join(&job.release.package.name);
    let proof = directory.join(&job.release.provenance.name);
    verify_file_asset(&archive, &job.release.package)?;
    verify_file_asset(&proof, &job.release.provenance)?;

    let download = DownloadedUpdate {
        release: job.release.clone(),
        directory: directory.to_path_buf(),
        archive,
        provenance: proof.clone(),
    };
    let candidate = verify_staged(
        &download,
        &directory.join("expanded").join("QuotaBar"),
        &directory.join("revalidated"),
        |p| runtime.available_disk_space(p),
    )?;
    let proof_bytes = fs::read(&proof)?;
    verify_provenance(&proof_bytes, &job.release)?;
    let candidate_proof = fs::read(candidate.join("PROVENANCE.json"))?;
    if candidate_proof != proof_bytes
        || verify_package_dir(&candidate)?.version != job.release.version
    {
        return Err(UpdaterError::io("Prepared package changed"));
    }
    Ok(candidate)
}
