//! Isolated `codex app-server` stdio JSON-RPC client, process-tree supervisor,
//! and restricted synchronous HTTPS adapter for `QuotaBar`.
//!
//! By design, this crate uses lightweight standard-library threads (`std::thread`),
//! `std::sync::mpsc`, and synchronous OS-native TLS rather than a heavy async
//! runtime (`tokio`), and never scans or interacts with host desktop windows.

pub mod client;
pub mod error;
pub mod http;
pub mod process_tree;
pub mod protocol;

pub use client::{AppServerClient, AppServerConfig, DEFAULT_RESTART_DELAYS_MS, EventCallback};
pub use error::{HttpError, RuntimeError};
pub use http::{
    DownloadCancellation, HttpResponse, HttpSecurityPolicy, MAX_BARK_REQUEST_BYTES,
    MAX_BARK_RESPONSE_BYTES, MAX_DOWNLOAD_REDIRECTS, MAX_UPDATE_FEED_BYTES, RestrictedHttpClient,
    RestrictedUpdateTransport, UpdateFeedFetchResult,
};
pub use protocol::{
    AppServerProtocol, JsonRpcSequencer, LineBuffer, MAX_LINE_BYTES, ProtocolOutput, RuntimeEvent,
};

use quotabar_model::RefreshPhase;
use quotabar_policy::allows_automatic_refresh;

/// Subcommand arguments passed to the bundled official `codex` binary.
pub const APP_SERVER_ARGS: &[&str] = &["app-server", "--stdio"];

/// Per-request JSON-RPC timeout in seconds.
pub const REQUEST_TIMEOUT_SECS: u64 = 20;

/// Maximum bounded consecutive runtime restart attempts before backing off.
pub const MAX_BOUNDED_RESTARTS: u32 = 3;

/// Returns whether the runtime controller may issue a scheduled poll in `phase`.
#[must_use]
pub const fn should_schedule_poll(phase: RefreshPhase) -> bool {
    allows_automatic_refresh(phase)
}

#[cfg(test)]
mod tests {
    use super::{
        APP_SERVER_ARGS, MAX_BOUNDED_RESTARTS, REQUEST_TIMEOUT_SECS, should_schedule_poll,
    };
    use quotabar_model::RefreshPhase;

    #[test]
    fn runtime_contract_defaults_match_specification() {
        assert_eq!(APP_SERVER_ARGS, ["app-server", "--stdio"]);
        assert_eq!(REQUEST_TIMEOUT_SECS, 20);
        assert_eq!(MAX_BOUNDED_RESTARTS, 3);
        assert!(should_schedule_poll(RefreshPhase::Ready));
        assert!(!should_schedule_poll(RefreshPhase::NeedsLogin));
    }
}
