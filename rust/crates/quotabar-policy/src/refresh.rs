//! Standalone refresh lifecycle and bounded exponential backoff state machine.

use quotabar_model::{RefreshPhase, UtcTimestamp};
use serde::{Deserialize, Serialize};

/// Normal background refresh interval in seconds after a successful quota read.
pub const STEADY_REFRESH_INTERVAL_SECS: u64 = 60;

/// Maximum exponential failure backoff interval in seconds.
pub const MAX_BACKOFF_INTERVAL_SECS: u64 = 300;

/// Returns whether background automatic polling is allowed in the given phase.
#[must_use]
pub const fn allows_automatic_refresh(phase: RefreshPhase) -> bool {
    matches!(
        phase,
        RefreshPhase::Loading | RefreshPhase::Ready | RefreshPhase::Offline
    )
}

/// Pure refresh phase and exponential backoff state machine matching Swift `StandaloneState`
/// and C# `RefreshState`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshState {
    phase: RefreshPhase,
    last_success: Option<UtcTimestamp>,
    next_refresh: UtcTimestamp,
    failure_count: u32,
}

impl Default for RefreshState {
    fn default() -> Self {
        Self::new()
    }
}

impl RefreshState {
    /// Creates an initial loading state ready for an immediate refresh.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: RefreshPhase::Loading,
            last_success: None,
            next_refresh: UtcTimestamp::DISTANT_PAST,
            failure_count: 0,
        }
    }

    /// Current lifecycle phase.
    #[must_use]
    pub const fn phase(&self) -> RefreshPhase {
        self.phase
    }

    /// Timestamp of the last successful quota read.
    #[must_use]
    pub const fn last_success(&self) -> Option<UtcTimestamp> {
        self.last_success
    }

    /// Transitions into active official browser login flow.
    pub const fn begin_login(&mut self) {
        self.phase = RefreshPhase::SigningIn;
    }

    /// Records a successful quota fetch, resetting backoff and scheduling the next steady poll.
    pub const fn received_quota(&mut self, at: UtcTimestamp) {
        self.phase = RefreshPhase::Ready;
        self.last_success = Some(at);
        self.failure_count = 0;
        self.next_refresh = at.add_secs(60);
    }

    /// Completes a browser login flow, queuing an immediate refresh on success.
    pub const fn login_completed(&mut self, success: bool) {
        self.phase = if success {
            RefreshPhase::Loading
        } else {
            RefreshPhase::NeedsLogin
        };
        self.next_refresh = UtcTimestamp::DISTANT_PAST;
    }

    /// Processes an RPC error from `account/rateLimits/read` or `initialize`.
    pub fn receive_error(&mut self, method: &str, message: &str, at: UtcTimestamp) {
        if method != "account/rateLimits/read" && method != "initialize" {
            return;
        }
        let lower = message.to_ascii_lowercase();
        if lower.contains("401")
            || lower.contains("token_expired")
            || lower.contains("authentication")
            || lower.contains("not logged")
        {
            self.phase = RefreshPhase::NeedsLogin;
        } else if lower.contains("method not found") || lower.contains("unsupported") {
            self.phase = RefreshPhase::Unsupported;
        } else {
            self.phase = RefreshPhase::Offline;
            let shift = self.failure_count.min(5);
            self.failure_count = self.failure_count.saturating_add(1);
            let delay = (15_i64.saturating_mul(1_i64 << shift)).min(300);
            self.next_refresh = at.add_secs(delay);
        }
    }

    /// Returns whether a background poll is due at `at`.
    #[must_use]
    pub fn should_refresh(&self, at: UtcTimestamp) -> bool {
        allows_automatic_refresh(self.phase) && at >= self.next_refresh
    }
}

#[cfg(test)]
mod tests {
    use super::RefreshState;
    use quotabar_model::{RefreshPhase, UtcTimestamp};

    #[test]
    fn backoff_caps_at_300_seconds_and_resets_on_success() {
        let mut state = RefreshState::new();
        let t0 = UtcTimestamp::from_secs(1_800_000_000);
        assert!(state.should_refresh(t0));

        // 15, 30, 60, 120, 240, 300, 300
        let expected_delays = [15, 30, 60, 120, 240, 300, 300];
        for delay in expected_delays {
            state.receive_error("account/rateLimits/read", "network timeout", t0);
            assert_eq!(state.phase(), RefreshPhase::Offline);
            assert!(!state.should_refresh(t0.add_secs(delay - 1)));
            assert!(state.should_refresh(t0.add_secs(delay)));
        }

        state.received_quota(t0);
        assert_eq!(state.phase(), RefreshPhase::Ready);
        assert!(!state.should_refresh(t0.add_secs(59)));
        assert!(state.should_refresh(t0.add_secs(60)));
    }
}
