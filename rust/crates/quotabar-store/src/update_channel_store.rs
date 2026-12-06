//! Durable `update-channel.json` store with strict 2-key schema validation, `.recovery-required`
//! transaction markers, corrupt quarantine, and Windows `0x80070006` backup protection.

use std::fs;
use std::path::{Path, PathBuf};

use quotabar_policy::BetaChannelPersistence;
use serde::Serialize;
use serde_json::Value;

use crate::atomic::{AtomicFileCommit, FileCommitBackend, OsFileCommitBackend};
use crate::error::{StoreError, StoreResult};
use crate::lock::is_link_or_reparse_point;

/// Maximum permitted size of `update-channel.json` (64 KiB).
const MAX_CHANNEL_BYTES: u64 = 65_536;

/// Durable `update-channel.json` store implementing [`BetaChannelPersistence`].
#[derive(Debug)]
pub struct UpdateChannelStore<B: FileCommitBackend = OsFileCommitBackend> {
    commit: AtomicFileCommit<B>,
}

impl UpdateChannelStore<OsFileCommitBackend> {
    /// Creates an update channel store bound to `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_backend(path, OsFileCommitBackend)
    }
}

impl<B: FileCommitBackend> UpdateChannelStore<B> {
    /// Creates an update channel store with an injectable [`FileCommitBackend`].
    #[must_use]
    pub fn with_backend(path: impl Into<PathBuf>, backend: B) -> Self {
        Self {
            commit: AtomicFileCommit::with_backend(path, backend, true),
        }
    }

    /// Underlying `update-channel.json` path.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.commit.path()
    }

    /// Strictly reads and validates `update-channel.json` (non-link, `<= 64 KiB`, exact 2 keys
    /// `schema: 1` and `betaEnabled: bool`).
    ///
    /// # Errors
    /// Returns [`StoreError`] if the file is missing, a link, oversized, or invalid.
    pub fn read_strict(&self) -> StoreResult<bool> {
        let path = self.commit.path();
        if is_link_or_reparse_point(path)? {
            return Err(StoreError::format("Invalid channel preference"));
        }
        let meta = fs::metadata(path)?;
        if meta.len() > MAX_CHANNEL_BYTES {
            return Err(StoreError::format("Invalid channel preference"));
        }
        let bytes = fs::read(path)?;
        parse_strict_channel_bytes(&bytes)
    }

    /// Loads whether beta channel updates are explicitly enabled.
    ///
    /// Returns `false` when absent, when `.recovery-required` exists, or when malformed
    /// (quarantining corrupt files unless `.backup` exists).
    #[must_use]
    pub fn load(&self) -> bool {
        if self.commit.is_recovery_required() {
            return false;
        }
        let path = self.commit.path();
        if !path.exists() && fs::symlink_metadata(path).is_err() {
            return false;
        }
        if let Ok(enabled) = self.read_strict() {
            enabled
        } else {
            if self.commit.backup_path().exists() {
                return false;
            }
            let _ = self.commit.quarantine();
            false
        }
    }

    /// Saves `enabled` to `update-channel.json`, quarantining corrupt files beforehand and
    /// protecting `.backup` + `.recovery-required` on Windows `0x80070006` fallback.
    ///
    /// # Errors
    /// Returns [`StoreError`] on recovery lock, quarantine failure, or commit I/O error.
    pub fn save(&mut self, enabled: bool) -> StoreResult<()> {
        #[derive(Serialize)]
        struct ChannelDoc {
            schema: i32,
            #[serde(rename = "betaEnabled")]
            beta_enabled: bool,
        }
        self.commit
            .protect_recovery_backup(|bytes| parse_strict_channel_bytes(bytes).is_ok())?;
        if let Some(parent) = self.commit.path().parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        if self.commit.path().exists() && self.read_strict().is_err() {
            self.commit.quarantine()?;
        }

        let bytes = serde_json::to_vec(&ChannelDoc {
            schema: 1,
            beta_enabled: enabled,
        })?;
        self.commit
            .write_atomic(&bytes, |b| parse_strict_channel_bytes(b).is_ok())
    }
}

impl<B: FileCommitBackend> BetaChannelPersistence for UpdateChannelStore<B> {
    type Error = StoreError;

    fn load_beta_enabled(&self) -> bool {
        self.load()
    }

    fn save_beta_enabled(&mut self, enabled: bool) -> Result<(), Self::Error> {
        self.save(enabled)
    }
}

fn parse_strict_channel_bytes(bytes: &[u8]) -> StoreResult<bool> {
    let doc: Value = serde_json::from_slice(bytes)
        .map_err(|_| StoreError::format("Invalid channel preference"))?;
    let Some(map) = doc.as_object() else {
        return Err(StoreError::format("Invalid channel preference"));
    };
    if map.len() != 2 {
        return Err(StoreError::format("Invalid channel preference"));
    }
    let schema = map
        .get("schema")
        .and_then(Value::as_i64)
        .ok_or_else(|| StoreError::format("Invalid channel preference"))?;
    let beta = map
        .get("betaEnabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| StoreError::format("Invalid channel preference"))?;
    if schema != 1 {
        return Err(StoreError::format("Invalid channel preference"));
    }
    Ok(beta)
}
