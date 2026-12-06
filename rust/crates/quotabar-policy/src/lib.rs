//! Pure deterministic state machines and business policies for `QuotaBar`.
//!
//! Strictly zero-I/O and zero-`unsafe`: owns refresh scheduling/backoff,
//! `QuotaWarningEngine`, `NotificationPolicy`, `NotificationPresentation`,
//! `MessageCenter` rules, `QuotaExperience`, `Bark`, `UpdateFeed`,
//! `TrustedUpdateRelease`, and `BetaConsent`.

pub mod bark;
pub mod beta_consent;
pub mod experience;
pub mod message_center;
pub mod notification_policy;
pub mod presentation;
pub mod refresh;
pub mod trusted_release;
pub mod update_feed;
pub mod warning;

pub use bark::{BarkEventIdentity, BarkPayload, BarkPayloadError, BarkPreferences, BarkResponse};
pub use beta_consent::{BetaChannelPersistence, BetaConsent};
pub use experience::{
    BankExpiryEvent, BankFieldState, BankReceipt, ExperienceState, ExperienceUpdate,
    ObservationSource, QuotaExperienceEngine, QuotaExperiencePreferences, QuotaMood,
    QuotaObservation,
};
pub use message_center::{
    MessageCenterDocument, MessageCenterKey, MessageCenterRecord, MessageCenterRules,
};
pub use notification_policy::{
    LegacyNotificationPreferences, NotificationCategory, NotificationChannel, NotificationDecision,
    NotificationDeliveryMode, NotificationDeliverySnapshot, NotificationPolicy,
    NotificationPolicyMigration, NotificationPolicyPreferences,
};
pub use presentation::{
    ExperienceCopy, ExperienceNotification, ExperienceNotificationKind,
    ExperienceNotificationQueue, NotificationPresentationPreferences,
    NotificationPresentationState, NotificationUnreadItem,
};
pub use refresh::{
    MAX_BACKOFF_INTERVAL_SECS, RefreshState, STEADY_REFRESH_INTERVAL_SECS, allows_automatic_refresh,
};
pub use trusted_release::{
    MAX_DOWNLOAD_BYTES, MAX_PROVENANCE_BYTES, MAX_RELEASE_JSON_BYTES, MAX_TAG_JSON_BYTES,
    TrustedReleaseError, TrustedUpdateRelease, UpdateAsset, allowed_download_redirect,
    verify_provenance_bytes,
};
pub use update_feed::{
    UpdateFeed, UpdateFeedError, UpdateFeedSelection, UpdateRelease, UpdateReminderPolicy,
};
pub use warning::{
    QuotaWarningEngine, QuotaWarningEvent, QuotaWarningPeriodState, QuotaWarningState,
};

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
