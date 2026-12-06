//! Trusted update feed verification, package staging, and transactional install/rollback core.
//!
//! All modules in this library crate are strictly safe (`unsafe_code = "deny"` inherited from the
//! workspace) and cross-platform so every validation, staging, recovery, and update handshake
//! path can be tested on both macOS and Windows.

pub mod channel;
pub mod error;
pub mod file_ops;
pub mod installer;
pub mod legacy;
pub mod package;
pub mod pe_identity;
pub mod staging;
pub mod transaction;
pub mod trusted;
pub mod version;

use quotabar_model::compat;
use quotabar_store::UPDATE_CHANNEL_FILE;

/// In-app update helper handshake protocol version.
pub const UPDATE_PROTOCOL_VERSION: u32 = 1;

/// Maximum bounded wait in seconds for the update helper readiness handshake.
pub const HELPER_READY_TIMEOUT_SECS: u64 = 120;

/// Returns the expected update feed schema version and channel preference file.
#[must_use]
pub const fn feed_contract() -> (u32, &'static str) {
    (compat::UPDATE_FEED_SCHEMA_VERSION, UPDATE_CHANNEL_FILE)
}

#[cfg(test)]
mod tests {
    use super::{HELPER_READY_TIMEOUT_SECS, UPDATE_PROTOCOL_VERSION, feed_contract};

    #[test]
    fn updater_protocol_constants_match_contract() {
        assert_eq!(UPDATE_PROTOCOL_VERSION, 1);
        assert_eq!(HELPER_READY_TIMEOUT_SECS, 120);
        assert_eq!(feed_contract(), (1, "update-channel.json"));
    }
}
