//! Platform-independent domain models and backward-compatibility contracts for `QuotaBar`.
//!
//! Phase 0 establishes the crate boundary and freezes the storage, bundle, and
//! credential identifiers required to preserve 100% compatibility with existing
//! macOS and Windows installations.

/// Frozen identifiers and schema versions preserved across the Rust refactor.
pub mod compat {
    /// macOS application bundle identifier preserved across releases.
    pub const MACOS_BUNDLE_ID: &str = "com.jace.codex-quota";

    /// Application data directory name preserved for existing installations.
    pub const DATA_DIR_NAME: &str = "CodexUsageSidebar";

    /// macOS Keychain generic-password service name for the Bark device key.
    pub const MACOS_KEYCHAIN_BARK_SERVICE: &str = "QuotaBar.Bark";

    /// macOS Keychain generic-password account name for the Bark device key.
    pub const MACOS_KEYCHAIN_BARK_ACCOUNT: &str = "device-key";

    /// Windows Credential Manager target name for the Bark device key.
    pub const WINDOWS_CREDENTIAL_BARK_TARGET: &str = "QuotaBar/Bark/DeviceKey";

    /// Windows Credential Manager user name recorded for the Bark device key.
    pub const WINDOWS_CREDENTIAL_BARK_USER: &str = "QuotaBar";

    /// Persisted preferences JSON schema version.
    pub const PREFERENCES_SCHEMA_VERSION: u32 = 1;

    /// Persisted message-center history JSON schema version.
    pub const MESSAGE_CENTER_SCHEMA_VERSION: u32 = 1;

    /// Persisted notification policy JSON schema version.
    pub const NOTIFICATION_POLICY_SCHEMA_VERSION: u32 = 1;

    /// Persisted Bark delivery receipt JSON schema version.
    pub const BARK_DELIVERY_SCHEMA_VERSION: u32 = 1;

    /// Published update feed JSON schema version.
    pub const UPDATE_FEED_SCHEMA_VERSION: u32 = 1;
}

/// High-level standalone quota refresh lifecycle phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshPhase {
    /// Initial load before the first quota snapshot arrives.
    Loading,
    /// Valid quota snapshot is available.
    Ready,
    /// Network or runtime transport is temporarily offline.
    Offline,
    /// Isolated account requires official browser sign-in.
    NeedsLogin,
    /// Official browser sign-in flow is currently active.
    SigningIn,
    /// Bundled runtime or protocol response is unsupported.
    Unsupported,
}

#[cfg(test)]
mod tests {
    use super::compat;

    #[test]
    fn compatibility_identifiers_match_frozen_contract() {
        assert_eq!(compat::MACOS_BUNDLE_ID, "com.jace.codex-quota");
        assert_eq!(compat::DATA_DIR_NAME, "CodexUsageSidebar");
        assert_eq!(compat::MACOS_KEYCHAIN_BARK_SERVICE, "QuotaBar.Bark");
        assert_eq!(compat::MACOS_KEYCHAIN_BARK_ACCOUNT, "device-key");
        assert_eq!(
            compat::WINDOWS_CREDENTIAL_BARK_TARGET,
            "QuotaBar/Bark/DeviceKey"
        );
        assert_eq!(compat::WINDOWS_CREDENTIAL_BARK_USER, "QuotaBar");
        assert_eq!(compat::PREFERENCES_SCHEMA_VERSION, 1);
        assert_eq!(compat::MESSAGE_CENTER_SCHEMA_VERSION, 1);
        assert_eq!(compat::NOTIFICATION_POLICY_SCHEMA_VERSION, 1);
        assert_eq!(compat::BARK_DELIVERY_SCHEMA_VERSION, 1);
        assert_eq!(compat::UPDATE_FEED_SCHEMA_VERSION, 1);
    }
}
