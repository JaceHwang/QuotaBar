//! Cross-platform single-instance exclusive file lock and symlink/reparse-point safety checks.
//!
//! Zero `unsafe`: uses Rust's standard `File::try_lock()` on Unix and
//! `OpenOptionsExt::share_mode(0)` on Windows.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use crate::error::{StoreError, StoreResult};

/// Exclusive non-blocking cross-process lock backed by a lock file.
///
/// The lock is automatically released when this handle is dropped.
#[derive(Debug)]
pub struct SingleInstanceLock {
    path: PathBuf,
    #[cfg_attr(windows, allow(dead_code))]
    file: File,
}

impl SingleInstanceLock {
    /// Acquires an exclusive non-blocking lock on `path`, creating parent directories and the lock
    /// file if needed. Rejects symbolic links and Windows reparse points.
    ///
    /// # Errors
    /// Returns [`StoreError`] if `path` is a link, already locked by another instance, or cannot
    /// be opened.
    pub fn acquire(path: impl AsRef<Path>) -> StoreResult<Self> {
        let path = path.as_ref();
        if is_link_or_reparse_point(path)? {
            return Err(StoreError::io("Lock path cannot be a link"));
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.share_mode(0);
        }
        let file = opts.open(path)?;

        // Re-check file type after opening to ensure it is a regular file.
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(StoreError::io("Lock path is not a regular file"));
        }

        #[cfg(not(windows))]
        {
            file.try_lock()
                .map_err(|err| StoreError::io(format!("Instance lock already held: {err}")))?;
        }

        Ok(Self {
            path: path.to_path_buf(),
            file,
        })
    }

    /// Returns the lock file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(not(windows))]
impl Drop for SingleInstanceLock {
    fn drop(&mut self) {
        // Explicitly release the kernel flock on the open file description before closing the
        // descriptor so a concurrent `fork()` before `exec()` on another thread cannot keep the
        // lock held briefly after this handle is dropped.
        let _ = self.file.unlock();
    }
}

/// Returns `Ok(true)` if `path` exists and is a symbolic link or Windows reparse point.
///
/// Returns `Ok(false)` when `path` does not exist.
///
/// # Errors
/// Returns [`StoreError`] for unexpected metadata I/O failures other than `NotFound`.
pub fn is_link_or_reparse_point(path: &Path) -> StoreResult<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            let is_symlink = meta.file_type().is_symlink();
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                Ok(is_symlink || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0)
            }
            #[cfg(not(windows))]
            {
                Ok(is_symlink)
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(StoreError::from(err)),
    }
}
