//! Schema-compatible local persistence boundary for `QuotaBar`.
//!
//! Subsequent phases implement atomic writes, backup-preserving Windows invalid
//! handle fallback, and JSON schema compatibility for preferences, message
//! history, notification policy, Bark delivery receipts, and update channels.

use quotabar_model::compat;

/// Persisted notification policy file name inside the application data directory.
pub const NOTIFICATION_POLICY_FILE: &str = "notification-policy.json";

/// Persisted message-center history file name inside the application data directory.
pub const MESSAGE_CENTER_FILE: &str = "message-center.json";

/// Persisted Bark delivery state file name inside the application data directory.
pub const BARK_DELIVERY_FILE: &str = "bark-delivery.json";

/// Persisted update channel preference file name inside the application data directory.
pub const UPDATE_CHANNEL_FILE: &str = "update-channel.json";

/// Returns the frozen application data directory name preserved across migrations.
#[must_use]
pub const fn data_directory_name() -> &'static str {
    compat::DATA_DIR_NAME
}

#[cfg(test)]
mod tests {
    use super::{
        BARK_DELIVERY_FILE, MESSAGE_CENTER_FILE, NOTIFICATION_POLICY_FILE, UPDATE_CHANNEL_FILE,
        data_directory_name,
    };

    #[test]
    fn storage_paths_preserve_legacy_filenames() {
        assert_eq!(data_directory_name(), "CodexUsageSidebar");
        assert_eq!(NOTIFICATION_POLICY_FILE, "notification-policy.json");
        assert_eq!(MESSAGE_CENTER_FILE, "message-center.json");
        assert_eq!(BARK_DELIVERY_FILE, "bark-delivery.json");
        assert_eq!(UPDATE_CHANNEL_FILE, "update-channel.json");
    }
}
