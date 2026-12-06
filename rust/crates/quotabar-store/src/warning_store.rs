//! Durable `warning-state.json` store with corrupt-file quarantine and `0x80070006` backup protection.

use std::fs;
use std::path::{Path, PathBuf};

use quotabar_policy::QuotaWarningState;

use crate::atomic::{AtomicFileCommit, FileCommitBackend, OsFileCommitBackend};
use crate::error::StoreResult;

/// Durable store for [`QuotaWarningState`].
#[derive(Debug)]
pub struct QuotaWarningStore<B: FileCommitBackend = OsFileCommitBackend> {
    commit: AtomicFileCommit<B>,
}

impl QuotaWarningStore<OsFileCommitBackend> {
    /// Creates a warning state store bound to `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_backend(path, OsFileCommitBackend)
    }
}

impl<B: FileCommitBackend> QuotaWarningStore<B> {
    /// Creates a warning state store with an injectable filesystem backend.
    #[must_use]
    pub fn with_backend(path: impl Into<PathBuf>, backend: B) -> Self {
        Self {
            commit: AtomicFileCommit::with_backend(path, backend, false),
        }
    }

    /// Underlying file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.commit.path()
    }

    /// Loads warning state from disk, quarantining corrupt JSON and falling back to an empty state.
    #[must_use]
    pub fn load(&self) -> QuotaWarningState {
        if !self.commit.path().exists() {
            return QuotaWarningState::new();
        }
        match fs::read(self.commit.path())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<QuotaWarningState>(&bytes).ok())
        {
            Some(state) if state.schema == 1 && state.periods.len() <= 2 => state,
            _ => {
                let _ = self.commit.quarantine();
                QuotaWarningState::new()
            }
        }
    }

    /// Atomically persists `state` with `0x80070006` backup recovery protection.
    ///
    /// # Errors
    /// Returns [`crate::error::StoreError`] on I/O or recovery lock failure.
    pub fn save(&mut self, state: &QuotaWarningState) -> StoreResult<()> {
        let bytes = serde_json::to_vec(state)?;
        self.commit.write_atomic(&bytes, is_valid_warning_bytes)
    }
}

fn is_valid_warning_bytes(bytes: &[u8]) -> bool {
    serde_json::from_slice::<QuotaWarningState>(bytes)
        .is_ok_and(|s| s.schema == 1 && s.periods.len() <= 2)
}
