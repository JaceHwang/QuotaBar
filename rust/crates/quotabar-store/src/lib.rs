//! Schema-compatible local persistence, atomic write, and Windows `ERROR_INVALID_HANDLE`
//! (`0x80070006`) backup-recovery storage boundary for `QuotaBar`.
//!
//! Strictly `unsafe_code = "deny"` across all modules: preserves 100% backward compatibility
//! with existing 1.x `CodexUsageSidebar` directory layouts, filenames, and JSON schemas on both
//! macOS and Windows.

pub mod atomic;
pub mod bark_store;
pub mod download_cache;
pub mod error;
pub mod experience_store;
pub mod lock;
pub mod message_center_store;
pub mod paths;
pub mod policy_store;
pub mod preferences;
pub mod update_channel_store;
pub mod warning_store;

pub use atomic::{
    AtomicFileCommit, FileCommitBackend, OsFileCommitBackend, sidecar_path, unique_token,
    write_synced_temp_file,
};
pub use bark_store::BarkDeliveryStore;
pub use download_cache::{
    DOWNLOAD_SPACE_HEADROOM_BYTES, DownloadTransport, UpdateDownloadCache, sha256_file,
    verify_file_asset,
};
pub use error::{
    HRESULT_ACCESS_DENIED, HRESULT_INVALID_HANDLE, HRESULT_IO_DEFAULT, HRESULT_SHARING_VIOLATION,
    StoreError, StoreResult, WIN32_ERROR_ACCESS_DENIED, WIN32_ERROR_INVALID_HANDLE,
    WIN32_ERROR_SHARING_VIOLATION, hresult_from_win32, win32_from_hresult,
};
pub use experience_store::QuotaExperienceStore;
pub use lock::{SingleInstanceLock, is_link_or_reparse_point};
pub use message_center_store::MessageCenterStore;
pub use paths::{
    BARK_DELIVERY_FILE, EXPERIENCE_STATE_FILE, INSTANCE_LOCK_FILE, MESSAGE_CENTER_FILE,
    NOTIFICATION_POLICY_FILE, PREFERENCES_FILE, StoragePaths, UPDATE_CHANNEL_FILE,
    WARNING_STATE_FILE, data_directory_name,
};
pub use policy_store::NotificationPolicyStore;
pub use preferences::{AppPreferences, PreferencesStore};
pub use update_channel_store::UpdateChannelStore;
pub use warning_store::QuotaWarningStore;

#[cfg(test)]
mod tests {
    use super::{
        BARK_DELIVERY_FILE, MESSAGE_CENTER_FILE, NOTIFICATION_POLICY_FILE, PREFERENCES_FILE,
        StoragePaths, UPDATE_CHANNEL_FILE, data_directory_name,
    };

    #[test]
    fn storage_paths_preserve_legacy_filenames() {
        assert_eq!(data_directory_name(), "CodexUsageSidebar");
        assert_eq!(PREFERENCES_FILE, "preferences.json");
        assert_eq!(NOTIFICATION_POLICY_FILE, "notification-policy.json");
        assert_eq!(MESSAGE_CENTER_FILE, "message-center.json");
        assert_eq!(BARK_DELIVERY_FILE, "bark-delivery.json");
        assert_eq!(UPDATE_CHANNEL_FILE, "update-channel.json");

        let paths = StoragePaths::under_app_support("/tmp/app-support");
        assert!(paths.data_dir().ends_with("CodexUsageSidebar"));
        assert!(paths.message_center().ends_with("message-center.json"));
    }
}
