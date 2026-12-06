//! Verified update download cache with exclusive lock, SHA-256 verification, and legacy job import.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use quotabar_model::is_valid_guid;
use quotabar_policy::UpdateAsset;
use sha2::{Digest, Sha256};

use crate::error::{StoreError, StoreResult};
use crate::lock::{SingleInstanceLock, is_link_or_reparse_point};

/// Minimum free disk space headroom required beyond remaining download bytes (64 MiB).
pub const DOWNLOAD_SPACE_HEADROOM_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum legacy GUID job directories scanned during cache import.
const MAX_LEGACY_JOBS_SCANNED: usize = 100;

/// Injectable transport used by [`UpdateDownloadCache::get`] when an asset is not already cached.
pub trait DownloadTransport {
    /// Downloads `asset` into `destination`, invoking `on_progress` with cumulative bytes received.
    ///
    /// # Errors
    /// Returns [`StoreError`] if the download fails or is cancelled.
    fn download(
        &mut self,
        asset: &UpdateAsset,
        destination: &Path,
        on_progress: &mut dyn FnMut(u64),
    ) -> StoreResult<()>;
}

/// Content-addressed download cache rooted at `<cache_root>/downloads/` with an exclusive
/// `download.lock` held for the lifetime of the cache handle.
#[derive(Debug)]
pub struct UpdateDownloadCache {
    root: PathBuf,
    directory: PathBuf,
    _reservation: SingleInstanceLock,
}

impl UpdateDownloadCache {
    /// Opens `<root>/downloads/` and acquires its exclusive `download.lock`.
    ///
    /// Rejects symbolic links and reparse points on `root`, `downloads`, and `download.lock`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if any path is a link, directory creation fails, or lock is busy.
    pub fn open(root: impl Into<PathBuf>) -> StoreResult<Self> {
        let root = root.into();
        if is_link_or_reparse_point(&root)? {
            return Err(StoreError::io("Linked download cache root"));
        }
        fs::create_dir_all(&root)?;
        let directory = root.join("downloads");
        if is_link_or_reparse_point(&directory)? {
            return Err(StoreError::io("Linked download cache"));
        }
        fs::create_dir_all(&directory)?;
        let lock_path = directory.join("download.lock");
        let reservation = SingleInstanceLock::acquire(&lock_path)?;
        Ok(Self {
            root,
            directory,
            _reservation: reservation,
        })
    }

    /// Returns the `<root>/downloads` directory path.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Returns a verified local path for `asset`, reusing cached or legacy-imported files when
    /// exact size + SHA-256 match, or downloading via `transport` after enforcing disk headroom.
    ///
    /// # Errors
    /// Returns [`StoreError`] on link violation, insufficient free space, transport error, or
    /// checksum mismatch.
    pub fn get<T, S, P>(
        &self,
        asset: &UpdateAsset,
        transport: &mut T,
        available_space: S,
        mut on_progress: P,
    ) -> StoreResult<PathBuf>
    where
        T: DownloadTransport,
        S: FnOnce(&Path) -> StoreResult<u64>,
        P: FnMut(u64),
    {
        let path = self.directory.join(&asset.sha256);
        if is_link_or_reparse_point(&path)? {
            return Err(StoreError::io("Linked cached asset"));
        }

        if path.exists() {
            let len = fs::metadata(&path)?.len();
            if len >= asset.size {
                if verify_file_asset(&path, asset).is_ok() {
                    on_progress(asset.size);
                    return Ok(path);
                }
                fs::remove_file(&path)?;
            }
        }

        if self.import_legacy(&path, asset)? {
            on_progress(asset.size);
            return Ok(path);
        }

        let received = if path.exists() {
            fs::metadata(&path)?.len()
        } else {
            0
        };
        let remaining = asset.size.saturating_sub(received);
        let required = remaining
            .checked_add(DOWNLOAD_SPACE_HEADROOM_BYTES)
            .ok_or_else(|| StoreError::io("Insufficient download space"))?;
        let free = available_space(&self.directory)?;
        if free < required {
            return Err(StoreError::io("Insufficient download space"));
        }

        on_progress(received);
        transport.download(asset, &path, &mut on_progress)?;
        if let Err(err) = verify_file_asset(&path, asset) {
            let _ = fs::remove_file(&path);
            return Err(err);
        }
        Ok(path)
    }

    fn import_legacy(&self, destination: &Path, asset: &UpdateAsset) -> StoreResult<bool> {
        let mut jobs: Vec<(SystemTime, PathBuf)> = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_valid_guid(name) || is_link_or_reparse_point(&path)? {
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if !meta.is_dir() {
                continue;
            }
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            jobs.push((modified, path));
        }

        jobs.sort_by_key(|a| std::cmp::Reverse(a.0));
        for (_, job_dir) in jobs.into_iter().take(MAX_LEGACY_JOBS_SCANNED) {
            let source = job_dir.join(&asset.name);
            if verify_file_asset(&source, asset).is_err() {
                continue;
            }
            if destination.exists() {
                fs::remove_file(destination)?;
            }
            fs::copy(&source, destination)?;
            verify_file_asset(destination, asset)?;
            return Ok(true);
        }
        Ok(false)
    }
}

/// Verifies a file is not a link, matches `asset.size`, and has matching lowercase SHA-256.
///
/// # Errors
/// Returns [`StoreError`] if the file is missing, a link, wrong size, or checksum mismatch.
pub fn verify_file_asset(path: &Path, asset: &UpdateAsset) -> StoreResult<()> {
    if is_link_or_reparse_point(path)? {
        return Err(StoreError::io("Invalid update file"));
    }
    let meta = fs::metadata(path)?;
    if !meta.is_file() || meta.len() != asset.size {
        return Err(StoreError::io("Invalid update file"));
    }
    let digest = sha256_file(path)?;
    if digest != asset.sha256 {
        return Err(StoreError::io("Update checksum mismatch"));
    }
    Ok(())
}

/// Computes lowercase hex SHA-256 digest of a file using streaming reads.
///
/// # Errors
/// Returns [`StoreError`] if opening or reading `path` fails.
pub fn sha256_file(path: &Path) -> StoreResult<String> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; 16 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    Ok(out)
}
