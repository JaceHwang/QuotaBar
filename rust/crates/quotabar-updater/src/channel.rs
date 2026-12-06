//! Persisted update channel (`update-channel.json`) reader with corruption quarantine.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::{UpdaterError, UpdaterResult};
use crate::package::is_link_or_reparse_point;
use crate::version::new_unique_id;

/// Maximum allowed file size of `update-channel.json`.
const MAX_CHANNEL_BYTES: u64 = 65_536;

/// Reader for `update-channel.json` preserving schema=1 validation, backup/recovery-required
/// protection, and corrupt-file quarantine semantics.
#[derive(Debug, Clone)]
pub struct UpdateChannelStore {
    path: PathBuf,
}

impl UpdateChannelStore {
    /// Creates a store bound to the given `update-channel.json` path.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Loads whether beta channel updates are explicitly enabled.
    ///
    /// Returns `false` when the file is absent, when `.recovery-required` exists, or when the
    /// file is malformed (quarantining the corrupt file unless a `.backup` exists).
    #[must_use]
    pub fn load(&self) -> bool {
        if self.sidecar_path(".recovery-required").exists() {
            return false;
        }
        if !self.path.exists() && fs::symlink_metadata(&self.path).is_err() {
            return false;
        }
        if let Ok(enabled) = self.read_strict() {
            enabled
        } else {
            if self.sidecar_path(".backup").exists() {
                return false;
            }
            let _ = self.quarantine();
            false
        }
    }

    /// Reads and strictly validates `update-channel.json`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if the file is oversized, a link, or violates the exact 2-key schema.
    pub fn read_strict(&self) -> UpdaterResult<bool> {
        if is_link_or_reparse_point(&self.path)? {
            return Err(UpdaterError::format("Invalid channel preference"));
        }
        let meta = fs::metadata(&self.path)?;
        if meta.len() > MAX_CHANNEL_BYTES {
            return Err(UpdaterError::format("Invalid channel preference"));
        }
        let bytes = fs::read(&self.path)?;
        let doc: Value = serde_json::from_slice(&bytes)
            .map_err(|_| UpdaterError::format("Invalid channel preference"))?;
        let Some(map) = doc.as_object() else {
            return Err(UpdaterError::format("Invalid channel preference"));
        };
        if map.len() != 2 {
            return Err(UpdaterError::format("Invalid channel preference"));
        }
        let schema = map
            .get("schema")
            .and_then(Value::as_i64)
            .ok_or_else(|| UpdaterError::format("Invalid channel preference"))?;
        let beta = map
            .get("betaEnabled")
            .and_then(Value::as_bool)
            .ok_or_else(|| UpdaterError::format("Invalid channel preference"))?;
        if schema != 1 {
            return Err(UpdaterError::format("Invalid channel preference"));
        }
        Ok(beta)
    }

    fn sidecar_path(&self, suffix: &str) -> PathBuf {
        let mut os = self.path.as_os_str().to_os_string();
        os.push(suffix);
        PathBuf::from(os)
    }

    fn quarantine(&self) -> UpdaterResult<()> {
        let quarantine = self.sidecar_path(&format!(".corrupt-{}", new_unique_id()));
        match fs::rename(&self.path, &quarantine) {
            Ok(()) => Ok(()),
            Err(err) => {
                let wrapped = UpdaterError::from(err);
                if wrapped.is_invalid_handle() {
                    if is_link_or_reparse_point(&self.path)? {
                        return Err(wrapped);
                    }
                    fs::copy(&self.path, &quarantine)?;
                    fs::remove_file(&self.path)?;
                    Ok(())
                } else {
                    Err(wrapped)
                }
            }
        }
    }

    /// Returns the underlying preference path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}
