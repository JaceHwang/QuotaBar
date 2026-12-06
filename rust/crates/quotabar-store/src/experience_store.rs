//! Durable `experience-state.json` store with corrupt-file quarantine and `0x80070006` backup protection.

use std::fs;
use std::path::{Path, PathBuf};

use quotabar_policy::ExperienceState;

use crate::atomic::{AtomicFileCommit, FileCommitBackend, OsFileCommitBackend, unique_token};
use crate::error::StoreResult;

/// Durable store for [`ExperienceState`].
#[derive(Debug)]
pub struct QuotaExperienceStore<B: FileCommitBackend = OsFileCommitBackend> {
    commit: AtomicFileCommit<B>,
    corrupted: bool,
}

impl QuotaExperienceStore<OsFileCommitBackend> {
    /// Creates an experience state store bound to `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_backend(path, OsFileCommitBackend)
    }
}

impl<B: FileCommitBackend> QuotaExperienceStore<B> {
    /// Creates an experience state store with an injectable filesystem backend.
    #[must_use]
    pub fn with_backend(path: impl Into<PathBuf>, backend: B) -> Self {
        Self {
            commit: AtomicFileCommit::with_backend(path, backend, false),
            corrupted: false,
        }
    }

    /// Underlying file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.commit.path()
    }

    /// True if the last load quarantined a corrupt file.
    #[must_use]
    pub const fn corrupted(&self) -> bool {
        self.corrupted
    }

    /// Loads experience state, quarantining corrupt/invalid files without overwriting older copies.
    pub fn load(&mut self) -> ExperienceState {
        if !self.commit.path().exists() {
            return ExperienceState::new(unique_token());
        }
        match fs::read(self.commit.path())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<ExperienceState>(&bytes).ok())
        {
            Some(state)
                if state.schema == 1
                    && !state.epoch.is_empty()
                    && state.receipts.len() <= 2_048 =>
            {
                self.corrupted = false;
                state
            }
            _ => {
                self.corrupted = true;
                let _ = self.commit.quarantine();
                ExperienceState::new(unique_token())
            }
        }
    }

    /// Atomically persists `state` with `0x80070006` backup recovery protection.
    ///
    /// # Errors
    /// Returns [`crate::error::StoreError`] on I/O or recovery lock failure.
    pub fn save(&mut self, state: &ExperienceState) -> StoreResult<()> {
        let bytes = serde_json::to_vec(state)?;
        self.commit.write_atomic(&bytes, is_valid_experience_bytes)
    }
}

fn is_valid_experience_bytes(bytes: &[u8]) -> bool {
    serde_json::from_slice::<ExperienceState>(bytes)
        .is_ok_and(|s| s.schema == 1 && !s.epoch.is_empty() && s.receipts.len() <= 2_048)
}
