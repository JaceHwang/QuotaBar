//! Durable installation state files, exclusive file locks, and resilient directory moves.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::error::{MoveFailureContext, UpdaterError, UpdaterResult};
use crate::package::{
    collect_files_relative, ensure_inside, is_link_or_reparse_point, paths_equal, reject_links,
    sha256_file,
};

/// Exclusive cross-process lock backed by a lock file (`FileShare.None` on Windows, `try_lock` on Unix).
#[derive(Debug)]
pub struct FileLock {
    _file: File,
}

impl FileLock {
    /// Acquires an exclusive non-blocking lock on `path`, creating it if necessary.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if the lock file is already locked or cannot be opened.
    pub fn acquire(path: &Path) -> UpdaterResult<Self> {
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.share_mode(0);
        }
        let file = opts.open(path)?;
        #[cfg(not(windows))]
        {
            file.try_lock()
                .map_err(|err| UpdaterError::io(format!("Lock busy: {err}")))?;
        }
        Ok(Self { _file: file })
    }
}

/// Persisted copy-move journal used when Windows directory rename fails with `ERROR_INVALID_HANDLE`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyMoveRecord {
    /// Source directory being moved.
    #[serde(rename = "Source", alias = "source")]
    pub source: PathBuf,
    /// Destination directory receiving the copied tree.
    #[serde(rename = "Destination", alias = "destination")]
    pub destination: PathBuf,
    /// Expected SHA-256 hash of every relative POSIX file path.
    #[serde(rename = "Files", alias = "files")]
    pub files: BTreeMap<String, String>,
}

/// Pluggable low-level filesystem backend for testing Windows error paths on any OS.
pub trait FileOpsBackend {
    /// Moves a directory from `source` to `destination`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] with the underlying Win32/HRESULT code when a move fails.
    fn move_directory(&self, source: &Path, destination: &Path) -> UpdaterResult<()>;

    /// Copies a file from `source` to `destination`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] when copying fails.
    fn copy_file(&self, source: &Path, destination: &Path, overwrite: bool) -> UpdaterResult<()>;

    /// Recursively removes `path`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] when deletion fails.
    fn delete_directory(&self, path: &Path) -> UpdaterResult<()>;

    /// Sleeps for `duration` between sharing-violation retries.
    fn sleep(&self, duration: Duration);
}

/// Default OS filesystem backend for [`InstallationFileOperations`].
#[derive(Debug, Default, Clone, Copy)]
pub struct OsFileOpsBackend;

impl FileOpsBackend for OsFileOpsBackend {
    fn move_directory(&self, source: &Path, destination: &Path) -> UpdaterResult<()> {
        fs::rename(source, destination).map_err(UpdaterError::from)
    }

    fn copy_file(&self, source: &Path, destination: &Path, overwrite: bool) -> UpdaterResult<()> {
        if !overwrite && (destination.exists() || fs::symlink_metadata(destination).is_ok()) {
            return Err(UpdaterError::io("Copy destination already exists"));
        }
        fs::copy(source, destination)?;
        Ok(())
    }

    fn delete_directory(&self, path: &Path) -> UpdaterResult<()> {
        fs::remove_dir_all(path).map_err(UpdaterError::from)
    }

    fn sleep(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

/// Resilient directory move engine matching Windows sharing-violation retry and
/// `ERROR_INVALID_HANDLE` journaled copy-move recovery semantics.
pub struct InstallationFileOperations<B: FileOpsBackend = OsFileOpsBackend> {
    backend: B,
}

impl Default for InstallationFileOperations<OsFileOpsBackend> {
    fn default() -> Self {
        Self::new(OsFileOpsBackend)
    }
}

impl<B: FileOpsBackend> InstallationFileOperations<B> {
    /// Maximum retries after the initial sharing/lock violation (21 total attempts).
    pub const MAX_SHARING_RETRIES: u32 = 20;

    /// Delay between sharing/lock violation retries.
    pub const RETRY_INTERVAL: Duration = Duration::from_millis(250);

    /// Creates a new file-operations engine using `backend`.
    #[must_use]
    pub const fn new(backend: B) -> Self {
        Self { backend }
    }

    /// Returns true if an interrupted copy-move journal still exists in `store`.
    #[must_use]
    pub fn recovery_pending(&self, store: &Path) -> bool {
        InstallationState::exists(&store.join("copy-move.json"))
    }

    /// Moves `source` to `destination` with bounded retry on sharing/lock violations and
    /// journaled copy-verify-delete fallback on `ERROR_INVALID_HANDLE`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if move and fallback fail or paths violate managed boundaries.
    pub fn move_directory(
        &self,
        source: &Path,
        destination: &Path,
        target: &Path,
        store: &Path,
    ) -> UpdaterResult<()> {
        let mut attempt = 0_u32;
        loop {
            match self.backend.move_directory(source, destination) {
                Ok(()) => return Ok(()),
                Err(err) if err.is_sharing_or_lock_violation() => {
                    let context = MoveFailureContext {
                        source: source.display().to_string(),
                        destination: destination.display().to_string(),
                        attempts: attempt + 1,
                    };
                    if attempt >= Self::MAX_SHARING_RETRIES {
                        return Err(err.with_move_context(context));
                    }
                    attempt += 1;
                    self.backend.sleep(Self::RETRY_INTERVAL);
                }
                Err(err) if err.is_invalid_handle() => break,
                Err(err) => return Err(err),
            }
        }

        validate_copy_paths(source, destination, target, store)?;
        if destination.exists() || fs::symlink_metadata(destination).is_ok() {
            return Err(UpdaterError::io("Copy destination already exists"));
        }
        reject_links(source)?;

        let mut relative_files = Vec::new();
        collect_files_relative(source, source, &mut relative_files)?;
        let mut inventory = BTreeMap::new();
        for rel in relative_files {
            let hash = sha256_file(&source.join(&rel))?;
            inventory.insert(rel, hash);
        }

        let operation = CopyMoveRecord {
            source: source.to_path_buf(),
            destination: destination.to_path_buf(),
            files: inventory,
        };
        let journal = store.join("copy-move.json");
        let complete = append_suffix(&journal, ".complete");
        if InstallationState::exists(&journal) {
            return Err(UpdaterError::io("A directory copy still requires recovery"));
        }
        let _ = fs::remove_file(&complete);
        InstallationState::write(&journal, &operation)?;
        self.copy_tree_durable(source, destination)?;
        verify_copy_move(&operation)?;
        {
            let marker = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&complete)?;
            marker.sync_all()?;
        }
        self.finish(&operation, &journal)
    }

    /// Recovers any interrupted copy-move transaction recorded in `store`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if the journal is corrupted, paths are unmanaged, or recovery fails.
    pub fn recover(&self, target: &Path, store: &Path) -> UpdaterResult<()> {
        let journal = store.join("copy-move.json");
        if !InstallationState::exists(&journal) {
            return Ok(());
        }
        let operation: CopyMoveRecord = InstallationState::read(&journal)
            .map_err(|_| UpdaterError::io("Unreadable copy recovery record"))?;
        validate_copy_paths(&operation.source, &operation.destination, target, store)?;

        let complete = append_suffix(&journal, ".complete");
        if complete.exists() {
            verify_copy_move(&operation)?;
            return self.finish(&operation, &journal);
        }

        if !operation.source.exists() {
            return Err(UpdaterError::io(
                "Incomplete copy lost its source; recovery record retained",
            ));
        }
        reject_links(&operation.source)?;
        if operation.destination.exists() {
            reject_links(&operation.destination)?;
            self.backend.delete_directory(&operation.destination)?;
        }
        InstallationState::delete(&journal)
    }

    fn finish(&self, operation: &CopyMoveRecord, journal: &Path) -> UpdaterResult<()> {
        if operation.source.exists() {
            reject_links(&operation.source)?;
            self.backend.delete_directory(&operation.source)?;
        }
        InstallationState::delete(journal)?;
        let complete = append_suffix(journal, ".complete");
        if complete.exists() {
            fs::remove_file(&complete)?;
        }
        Ok(())
    }

    fn copy_tree_durable(&self, source: &Path, destination: &Path) -> UpdaterResult<()> {
        fs::create_dir_all(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            let target_path = destination.join(entry.file_name());
            if meta.is_dir() {
                self.copy_tree_durable(&path, &target_path)?;
            } else {
                self.backend.copy_file(&path, &target_path, false)?;
                let durable = OpenOptions::new().write(true).open(&target_path)?;
                durable.sync_all()?;
            }
        }
        Ok(())
    }
}

fn verify_copy_move(operation: &CopyMoveRecord) -> UpdaterResult<()> {
    reject_links(&operation.destination)?;
    let mut actual = Vec::new();
    collect_files_relative(&operation.destination, &operation.destination, &mut actual)?;
    if actual.len() != operation.files.len() {
        return Err(UpdaterError::io("Directory copy file count mismatch"));
    }
    for (relative, expected) in &operation.files {
        let path = operation.destination.join(relative);
        ensure_inside(&operation.destination, &path)?;
        if sha256_file(&path)? != *expected {
            return Err(UpdaterError::io(format!(
                "Directory copy checksum mismatch: {relative}"
            )));
        }
    }
    Ok(())
}

fn validate_copy_paths(
    source: &Path,
    destination: &Path,
    target: &Path,
    store: &Path,
) -> UpdaterResult<()> {
    if paths_equal(source, destination)
        || (!paths_equal(source, target) && !paths_equal(destination, target))
    {
        return Err(UpdaterError::io("Unexpected directory copy paths"));
    }
    let managed = if paths_equal(source, target) {
        destination
    } else {
        source
    };
    let parent_matches = managed.parent().is_some_and(|p| paths_equal(p, store));
    let name = managed.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let prefix_ok =
        name.starts_with("stage-") || name.starts_with("backup-") || name.starts_with("failed-");
    if !parent_matches || !prefix_ok {
        return Err(UpdaterError::io(
            "Directory copy outside installation store",
        ));
    }
    if is_link_or_reparse_point(store)? {
        return Err(UpdaterError::io("Linked installation store"));
    }
    if target.exists() && is_link_or_reparse_point(target)? {
        return Err(UpdaterError::io("Linked installation target"));
    }
    Ok(())
}

/// Durable JSON state file helpers supporting `ERROR_INVALID_HANDLE` fallback commits.
pub struct InstallationState;

impl InstallationState {
    /// Returns true if either `path` or its authoritative `path.tmp` file exists.
    #[must_use]
    pub fn exists(path: &Path) -> bool {
        path.exists() || append_suffix(path, ".tmp").exists()
    }

    /// Reads JSON state from `path`, preferring a valid flushed `path.tmp` if present.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if neither file can be read and deserialized.
    pub fn read<T: DeserializeOwned>(path: &Path) -> UpdaterResult<T> {
        let tmp = append_suffix(path, ".tmp");
        if tmp.exists() {
            if let Ok(bytes) = fs::read(&tmp)
                && let Ok(parsed) = serde_json::from_slice::<T>(&bytes)
            {
                return Ok(parsed);
            }
            if !path.exists() {
                let bytes = fs::read(&tmp)?;
                return serde_json::from_slice(&bytes).map_err(UpdaterError::from);
            }
        }
        let bytes = fs::read(path)?;
        serde_json::from_slice(&bytes).map_err(UpdaterError::from)
    }

    /// Writes `value` durably to `path.tmp` and commits it to `path`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if writing, flushing, or committing fails.
    pub fn write<T: Serialize>(path: &Path, value: &T) -> UpdaterResult<()> {
        Self::write_with(
            path,
            value,
            |from, to| fs::rename(from, to).map_err(UpdaterError::from),
            |from, to| {
                fs::copy(from, to)?;
                Ok(())
            },
        )
    }

    /// Writes `value` durably using custom rename/copy callbacks for testing invalid-handle paths.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if serialization, flushing, or committing fails.
    pub fn write_with<T, M, C>(
        path: &Path,
        value: &T,
        move_file: M,
        copy_file: C,
    ) -> UpdaterResult<()>
    where
        T: Serialize,
        M: FnOnce(&Path, &Path) -> UpdaterResult<()>,
        C: FnOnce(&Path, &Path) -> UpdaterResult<()>,
    {
        let tmp = append_suffix(path, ".tmp");
        let bytes = serde_json::to_vec(value)?;
        {
            let mut out = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&tmp)?;
            out.write_all(&bytes)?;
            out.sync_all()?;
        }
        Self::commit_with(&tmp, path, move_file, copy_file)
    }

    /// Commits an already-flushed `temporary` file to `path` with `ERROR_INVALID_HANDLE` fallback.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if committing fails.
    pub fn commit(temporary: &Path, path: &Path) -> UpdaterResult<()> {
        Self::commit_with(
            temporary,
            path,
            |from, to| fs::rename(from, to).map_err(UpdaterError::from),
            |from, to| {
                fs::copy(from, to)?;
                Ok(())
            },
        )
    }

    /// Commits `temporary` to `path` with custom rename/copy callbacks.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if move fails with a non-invalid-handle error or fallback fails.
    pub fn commit_with<M, C>(
        temporary: &Path,
        path: &Path,
        move_file: M,
        copy_file: C,
    ) -> UpdaterResult<()>
    where
        M: FnOnce(&Path, &Path) -> UpdaterResult<()>,
        C: FnOnce(&Path, &Path) -> UpdaterResult<()>,
    {
        match move_file(temporary, path) {
            Ok(()) => Ok(()),
            Err(err) if err.is_invalid_handle() => {
                copy_file(temporary, path)?;
                let durable = OpenOptions::new().write(true).open(path)?;
                durable.sync_all()?;
                fs::remove_file(temporary)?;
                Ok(())
            }
            Err(err) => Err(err),
        }
    }

    /// Deletes `path` first and only then removes `path.tmp`, preserving `path.tmp` on failure.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if removing an existing file fails.
    pub fn delete(path: &Path) -> UpdaterResult<()> {
        if path.exists() {
            fs::remove_file(path)?;
        }
        let tmp = append_suffix(path, ".tmp");
        if tmp.exists() {
            fs::remove_file(&tmp)?;
        }
        Ok(())
    }
}

/// Appends a string suffix directly to a path's OS string representation.
#[must_use]
pub fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}
