//! Frozen storage filenames and backward-compatible data directory path resolver.

use std::path::{Path, PathBuf};

use quotabar_model::compat;

/// Persisted preferences file name inside the application data directory.
pub const PREFERENCES_FILE: &str = "preferences.json";

/// Persisted notification policy file name inside the application data directory.
pub const NOTIFICATION_POLICY_FILE: &str = "notification-policy.json";

/// Persisted message-center history file name inside the application data directory.
pub const MESSAGE_CENTER_FILE: &str = "message-center.json";

/// Persisted Bark delivery state file name inside the application data directory.
pub const BARK_DELIVERY_FILE: &str = "bark-delivery.json";

/// Persisted update channel preference file name inside the application data directory.
pub const UPDATE_CHANNEL_FILE: &str = "update-channel.json";

/// Persisted experience state file name inside the application data directory.
pub const EXPERIENCE_STATE_FILE: &str = "experience-state.json";

/// Persisted quota warning state file name inside the application data directory.
pub const WARNING_STATE_FILE: &str = "warning-state.json";

/// Single-instance lock file name inside the application data directory.
pub const INSTANCE_LOCK_FILE: &str = "instance.lock";

/// Returns the frozen application data directory name (`CodexUsageSidebar`) preserved across
/// 1.x macOS and Windows installations.
#[must_use]
pub const fn data_directory_name() -> &'static str {
    compat::DATA_DIR_NAME
}

/// Resolved file paths rooted at a `CodexUsageSidebar` application data directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoragePaths {
    data_dir: PathBuf,
}

impl StoragePaths {
    /// Creates paths anchored under `parent/CodexUsageSidebar` (e.g. `%LOCALAPPDATA%` on Windows
    /// or `~/Library/Application Support` on macOS).
    #[must_use]
    pub fn under_app_support(app_support_dir: impl AsRef<Path>) -> Self {
        Self {
            data_dir: app_support_dir.as_ref().join(compat::DATA_DIR_NAME),
        }
    }

    /// Creates paths rooted directly at `data_dir` (useful for tests and isolated sandboxes).
    #[must_use]
    pub fn from_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    /// Root application data directory.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Path to `preferences.json`.
    #[must_use]
    pub fn preferences(&self) -> PathBuf {
        self.data_dir.join(PREFERENCES_FILE)
    }

    /// Path to `notification-policy.json`.
    #[must_use]
    pub fn notification_policy(&self) -> PathBuf {
        self.data_dir.join(NOTIFICATION_POLICY_FILE)
    }

    /// Path to `message-center.json`.
    #[must_use]
    pub fn message_center(&self) -> PathBuf {
        self.data_dir.join(MESSAGE_CENTER_FILE)
    }

    /// Path to `bark-delivery.json`.
    #[must_use]
    pub fn bark_delivery(&self) -> PathBuf {
        self.data_dir.join(BARK_DELIVERY_FILE)
    }

    /// Path to `update-channel.json`.
    #[must_use]
    pub fn update_channel(&self) -> PathBuf {
        self.data_dir.join(UPDATE_CHANNEL_FILE)
    }

    /// Path to `experience-state.json`.
    #[must_use]
    pub fn experience_state(&self) -> PathBuf {
        self.data_dir.join(EXPERIENCE_STATE_FILE)
    }

    /// Path to `warning-state.json`.
    #[must_use]
    pub fn warning_state(&self) -> PathBuf {
        self.data_dir.join(WARNING_STATE_FILE)
    }

    /// Path to `instance.lock`.
    #[must_use]
    pub fn instance_lock(&self) -> PathBuf {
        self.data_dir.join(INSTANCE_LOCK_FILE)
    }
}
