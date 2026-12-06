//! Durable `notification-policy.json` store with one-time migration and `0x80070006` backup protection.

use std::fs;
use std::path::{Path, PathBuf};

use quotabar_policy::{
    LegacyNotificationPreferences, NotificationPolicyMigration, NotificationPolicyPreferences,
};

use crate::atomic::{AtomicFileCommit, FileCommitBackend, OsFileCommitBackend};
use crate::error::StoreResult;

/// Durable store for `notification-policy.json`.
#[derive(Debug)]
pub struct NotificationPolicyStore<B: FileCommitBackend = OsFileCommitBackend> {
    commit: AtomicFileCommit<B>,
    corrupted: bool,
}

impl NotificationPolicyStore<OsFileCommitBackend> {
    /// Creates a policy store bound to `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_backend(path, OsFileCommitBackend)
    }
}

impl<B: FileCommitBackend> NotificationPolicyStore<B> {
    /// Creates a policy store with an injectable filesystem backend.
    #[must_use]
    pub fn with_backend(path: impl Into<PathBuf>, backend: B) -> Self {
        Self {
            commit: AtomicFileCommit::with_backend(path, backend, false),
            corrupted: false,
        }
    }

    /// Returns the underlying file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.commit.path()
    }

    /// Returns true if the last load recovered from malformed/corrupt JSON without overwriting it.
    #[must_use]
    pub const fn corrupted(&self) -> bool {
        self.corrupted
    }

    /// Loads existing `notification-policy.json` or migrates once from `legacy` (or selects all
    /// rules on fresh install when `legacy` is `None`).
    ///
    /// Corrupt existing files are preserved untouched on disk while returning fail-closed safe
    /// defaults (`enabled_channels = []`, `rules = {}`, `corrupted = true`).
    ///
    /// # Errors
    /// Returns [`crate::error::StoreError`] if reading an existing file fails or persisting the
    /// initial migrated policy fails.
    pub fn load_or_migrate(
        &mut self,
        legacy: Option<LegacyNotificationPreferences>,
    ) -> StoreResult<NotificationPolicyPreferences> {
        if self.commit.path().exists() {
            let text = fs::read_to_string(self.commit.path())?;
            let decoded = NotificationPolicyPreferences::decode_json(&text);
            self.corrupted = decoded.recovered_invalid_data;
            return Ok(decoded);
        }
        let migrated = legacy.map_or_else(
            NotificationPolicyPreferences::all_selected,
            NotificationPolicyMigration::migrate,
        );
        self.save(&migrated)?;
        Ok(migrated)
    }

    /// Atomically saves `preferences`, protecting `.backup` under Windows `0x80070006` fallback.
    ///
    /// # Errors
    /// Returns [`crate::error::StoreError`] on serialization, I/O, or recovery lock failure.
    pub fn save(&mut self, preferences: &NotificationPolicyPreferences) -> StoreResult<()> {
        let json = preferences.encode_json()?;
        self.commit
            .write_atomic(json.as_bytes(), is_valid_policy_bytes)?;
        self.corrupted = false;
        Ok(())
    }
}

fn is_valid_policy_bytes(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .is_ok_and(|text| !NotificationPolicyPreferences::decode_json(text).recovered_invalid_data)
}
