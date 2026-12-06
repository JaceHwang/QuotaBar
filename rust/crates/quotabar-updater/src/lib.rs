//! Trusted update feed verification and transactional install/rollback logic.
//!
//! Subsequent phases migrate update feed decoding, SHA-256 package validation,
//! and helper readiness handshake semantics here while preserving update
//! protocol compatibility.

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
