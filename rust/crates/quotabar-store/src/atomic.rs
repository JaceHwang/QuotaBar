//! Atomic temp-file write + flush/sync + rename, with Windows `ERROR_INVALID_HANDLE` (`0x80070006`)
//! backup-preserving recovery and anti-overwrite protection.

use std::collections::hash_map::RandomState;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{StoreError, StoreResult};
use crate::lock::is_link_or_reparse_point;

/// Pluggable filesystem operations backend allowing deterministic `0x80070006` fault injection
/// on every OS while delegating directly to `std::fs` in production.
pub trait FileCommitBackend {
    /// Atomically moves/replaces `destination` with `source`.
    ///
    /// # Errors
    /// Returns [`StoreError`] with the underlying Win32/HRESULT error code on failure.
    fn move_file(&self, source: &Path, destination: &Path, overwrite: bool) -> StoreResult<()>;

    /// Copies `source` to `destination`, optionally overwriting an existing file.
    ///
    /// # Errors
    /// Returns [`StoreError`] on copy failure.
    fn copy_file(&self, source: &Path, destination: &Path, overwrite: bool) -> StoreResult<()>;

    /// Removes `path` from the filesystem.
    ///
    /// # Errors
    /// Returns [`StoreError`] on deletion failure.
    fn remove_file(&self, path: &Path) -> StoreResult<()>;
}

/// Default production OS filesystem backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsFileCommitBackend;

impl FileCommitBackend for OsFileCommitBackend {
    fn move_file(&self, source: &Path, destination: &Path, overwrite: bool) -> StoreResult<()> {
        if !overwrite && (destination.exists() || fs::symlink_metadata(destination).is_ok()) {
            return Err(StoreError::io("Move destination already exists"));
        }
        fs::rename(source, destination).map_err(StoreError::from)
    }

    fn copy_file(&self, source: &Path, destination: &Path, overwrite: bool) -> StoreResult<()> {
        if !overwrite && (destination.exists() || fs::symlink_metadata(destination).is_ok()) {
            return Err(StoreError::io("Copy destination already exists"));
        }
        fs::copy(source, destination)?;
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> StoreResult<()> {
        fs::remove_file(path).map_err(StoreError::from)
    }
}

/// Generates a unique 32-character lowercase hex suffix for temp/quarantine paths.
#[must_use]
pub fn unique_token() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_nanos());
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u128(nanos);
    h1.write_u64(seq);
    h1.write_u32(std::process::id());
    let p1 = h1.finish();

    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(p1);
    h2.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let p2 = h2.finish();

    format!("{p1:016x}{p2:016x}")
}

/// Appends `suffix` directly to a path's filename (e.g. `file.json` -> `file.json.backup`).
#[must_use]
pub fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Writes `bytes` to a brand-new sibling temporary file, flushes and fsyncs it, and returns its path.
///
/// # Errors
/// Returns [`StoreError`] if parent creation, file creation, write, or `sync_all` fails.
pub fn write_synced_temp_file(target: &Path, bytes: &[u8]) -> StoreResult<PathBuf> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let temp = sidecar_path(target, &format!(".{}.tmp", unique_token()));
    let write_res = (|| -> StoreResult<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&temp);
        return Err(err);
    }
    Ok(temp)
}

/// Resilient file commit engine using atomic rename normally and backup-preserving copy/restore
/// strictly when Windows rejects rename with `ERROR_INVALID_HANDLE` (`0x80070006`).
#[derive(Debug)]
pub struct AtomicFileCommit<B: FileCommitBackend = OsFileCommitBackend> {
    path: PathBuf,
    backend: B,
    recovery_required: bool,
    use_recovery_marker: bool,
}

impl AtomicFileCommit<OsFileCommitBackend> {
    /// Creates an atomic committer backed by the OS filesystem.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>, use_recovery_marker: bool) -> Self {
        Self::with_backend(path, OsFileCommitBackend, use_recovery_marker)
    }
}

impl<B: FileCommitBackend> AtomicFileCommit<B> {
    /// Creates an atomic committer with a custom [`FileCommitBackend`].
    #[must_use]
    pub fn with_backend(path: impl Into<PathBuf>, backend: B, use_recovery_marker: bool) -> Self {
        Self {
            path: path.into(),
            backend,
            recovery_required: false,
            use_recovery_marker,
        }
    }

    /// Returns the primary target file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the `.backup` sidecar path.
    #[must_use]
    pub fn backup_path(&self) -> PathBuf {
        sidecar_path(&self.path, ".backup")
    }

    /// Returns the `.recovery-required` sidecar marker path.
    #[must_use]
    pub fn recovery_marker_path(&self) -> PathBuf {
        sidecar_path(&self.path, ".recovery-required")
    }

    /// Returns true if a prior restore failure locked this committer until manual recovery.
    #[must_use]
    pub fn is_recovery_required(&self) -> bool {
        self.recovery_required || (self.use_recovery_marker && self.recovery_marker_path().exists())
    }

    /// Returns a reference to the underlying backend.
    #[must_use]
    pub const fn backend(&self) -> &B {
        &self.backend
    }

    /// Moves a corrupt primary file into a unique `.corrupt-<token>` quarantine file, supporting
    /// the `0x80070006` copy+delete fallback (while rejecting symlinks/reparse points).
    ///
    /// # Errors
    /// Returns [`StoreError`] if quarantine fails or `self.path` is a link.
    pub fn quarantine(&self) -> StoreResult<PathBuf> {
        let quarantine = sidecar_path(&self.path, &format!(".corrupt-{}", unique_token()));
        match self.backend.move_file(&self.path, &quarantine, false) {
            Ok(()) => Ok(quarantine),
            Err(err) if err.is_invalid_handle() => {
                if is_link_or_reparse_point(&self.path)? {
                    return Err(err);
                }
                self.backend.copy_file(&self.path, &quarantine, false)?;
                self.backend.remove_file(&self.path)?;
                Ok(quarantine)
            }
            Err(err) => Err(err),
        }
    }

    /// Checks whether an existing `.backup` + invalid/missing primary or `.recovery-required`
    /// marker requires blocking writes so the only valid backup is never overwritten.
    ///
    /// # Errors
    /// Returns [`StoreError`] when recovery is required.
    pub fn protect_recovery_backup<V>(&mut self, validate_existing: V) -> StoreResult<()>
    where
        V: Fn(&[u8]) -> bool,
    {
        if self.is_recovery_required() {
            return Err(StoreError::io(
                "State recovery required; the previous backup was retained.",
            ));
        }
        let backup = self.backup_path();
        if !backup.exists() {
            return Ok(());
        }
        let existing_valid = fs::read(&self.path).is_ok_and(|bytes| validate_existing(&bytes));
        if !existing_valid {
            if !self.use_recovery_marker {
                self.recovery_required = true;
            }
            return Err(StoreError::io(
                "State recovery required; the previous backup was retained.",
            ));
        }
        Ok(())
    }

    /// Atomically writes `bytes` to `self.path` with full `sync_all`, temp cleanup, and Windows
    /// `0x80070006` backup/restore/anti-overwrite fallback.
    ///
    /// # Errors
    /// Returns [`StoreError`] on I/O failure or recovery lock.
    pub fn write_atomic<V>(&mut self, bytes: &[u8], validate_existing: V) -> StoreResult<()>
    where
        V: Fn(&[u8]) -> bool,
    {
        if self.is_recovery_required() {
            return Err(StoreError::io(
                "State recovery required; the previous backup was retained.",
            ));
        }
        let temp = write_synced_temp_file(&self.path, bytes)?;
        let res = self.commit_temp(&temp, validate_existing);
        let _ = fs::remove_file(&temp);
        res
    }

    /// Commits a pre-written temporary file into `self.path`.
    ///
    /// # Errors
    /// Returns [`StoreError`] on I/O failure or recovery lock.
    pub fn commit_temp<V>(&mut self, temp: &Path, validate_existing: V) -> StoreResult<()>
    where
        V: Fn(&[u8]) -> bool,
    {
        if self.is_recovery_required() {
            return Err(StoreError::io(
                "State recovery required; the previous backup was retained.",
            ));
        }

        match self.backend.move_file(temp, &self.path, true) {
            Ok(()) => return Ok(()),
            Err(err) if err.is_invalid_handle() => {}
            Err(err) => return Err(err),
        }

        // Fallback strictly for ERROR_INVALID_HANDLE (0x80070006).
        let backup = self.backup_path();
        let had_previous = self.path.exists();

        if backup.exists() {
            let valid =
                had_previous && fs::read(&self.path).is_ok_and(|bytes| validate_existing(&bytes));
            if !valid {
                self.recovery_required = true;
                return Err(StoreError::io(
                    "State recovery required; the previous backup was retained.",
                ));
            }
        }

        let marker = self.recovery_marker_path();
        if self.use_recovery_marker {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&marker)?;
            file.write_all(&[1])?;
            file.sync_all()?;
        }

        let mut retain_marker = false;
        let outcome = (|| -> StoreResult<()> {
            if had_previous {
                self.backend.copy_file(&self.path, &backup, true)?;
            }
            if let Err(write_err) = self.backend.copy_file(temp, &self.path, true) {
                let restore_res = if had_previous {
                    self.backend.copy_file(&backup, &self.path, true)
                } else if self.path.exists() {
                    self.backend.remove_file(&self.path)
                } else {
                    Ok(())
                };
                if let Err(restore_err) = restore_res {
                    self.recovery_required = true;
                    retain_marker = true;
                    return Err(StoreError::io(format!(
                        "Write and restore failed; the previous backup was retained (write: {write_err}; restore: {restore_err})."
                    )));
                }
                return Err(write_err);
            }
            Ok(())
        })();

        if self.use_recovery_marker && !retain_marker {
            let _ = fs::remove_file(&marker);
        }

        outcome
    }

    /// Marks the committer as requiring recovery (used when external corruption is detected).
    pub const fn mark_recovery_required(&mut self) {
        self.recovery_required = true;
    }
}
