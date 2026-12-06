//! Isolated `codex app-server` stdio JSON-RPC client and lifecycle boundary.
//!
//! By design, this crate uses lightweight standard-library threads and bounded
//! queues rather than a heavy async runtime (`tokio`), and never scans or
//! interacts with host desktop windows.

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
