//! Pure deterministic state machines and business policies for `QuotaBar`.
//!
//! Subsequent phases migrate refresh scheduling/backoff, detail card
//! interaction state, warning/dynamic-reminder rules, notification routing, and
//! formatting logic into this crate with zero platform or I/O dependencies.

use quotabar_model::RefreshPhase;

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

#[cfg(test)]
mod tests {
    use super::{
        MAX_BACKOFF_INTERVAL_SECS, STEADY_REFRESH_INTERVAL_SECS, allows_automatic_refresh,
    };
    use quotabar_model::RefreshPhase;

    #[test]
    fn automatic_refresh_pauses_for_auth_and_unsupported_phases() {
        assert!(allows_automatic_refresh(RefreshPhase::Loading));
        assert!(allows_automatic_refresh(RefreshPhase::Ready));
        assert!(allows_automatic_refresh(RefreshPhase::Offline));
        assert!(!allows_automatic_refresh(RefreshPhase::NeedsLogin));
        assert!(!allows_automatic_refresh(RefreshPhase::SigningIn));
        assert!(!allows_automatic_refresh(RefreshPhase::Unsupported));
        assert_eq!(STEADY_REFRESH_INTERVAL_SECS, 60);
        assert_eq!(MAX_BACKOFF_INTERVAL_SECS, 300);
    }
}
