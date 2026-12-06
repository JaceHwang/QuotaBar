//! Extended behavioral unit tests for `quotabar-policy` covering update feed, reminder policy,
//! delivery snapshot shrinking, presentation queue priority/expiry, experience moods, and copy.

use std::collections::{BTreeMap, BTreeSet};

use quotabar_model::{
    AllowanceSnapshot, BankResetCredit, BankResetSummary, CodexDisplayLanguage,
    QuotaWindowSnapshot, TimeZoneOffset, UtcTimestamp,
};
use quotabar_policy::{
    BankExpiryEvent, BankFieldState, ExperienceCopy, ExperienceNotification,
    ExperienceNotificationKind, ExperienceNotificationQueue, ExperienceState, NotificationCategory,
    NotificationChannel, NotificationDecision, NotificationDeliverySnapshot, NotificationPolicy,
    NotificationPolicyPreferences, NotificationPresentationState, ObservationSource,
    QuotaExperienceEngine, QuotaExperiencePreferences, QuotaMood, QuotaObservation, UpdateFeed,
    UpdateReminderPolicy, allowed_download_redirect,
};

#[test]
fn update_feed_selects_stable_beta_and_handles_corrupt_beta_fallback() {
    let feed = br#"{
        "schemaVersion": 1,
        "stable": {
            "macos-arm64": {
                "version": "1.7.0",
                "minOS": "14.0",
                "releaseNotesURL": "https://github.com/JaceHwang/QuotaBar/releases/tag/v1.7.0",
                "summary": "  Stable release  "
            }
        },
        "beta": {
            "macos-arm64": {
                "version": "1.7.1-beta.2",
                "minOS": "14.0",
                "releaseNotesURL": "https://github.com/JaceHwang/QuotaBar/releases/tag/v1.7.1-beta.2",
                "summary": "Beta preview"
            }
        }
    }"#;

    let stable_only = UpdateFeed::select(feed, "macos-arm64", "1.6.0", "14.5", false);
    assert!(stable_only.is_ok());
    if let Ok(sel) = stable_only {
        assert!(!sel.beta_error);
        assert_eq!(
            sel.release.as_ref().map(|r| r.version.as_str()),
            Some("1.7.0")
        );
        assert_eq!(
            sel.release
                .as_ref()
                .and_then(quotabar_policy::UpdateRelease::notification_summary),
            Some("Stable release".to_owned())
        );
    }

    let with_beta = UpdateFeed::select(feed, "macos-arm64", "1.7.0", "14.5", true);
    assert!(with_beta.is_ok());
    if let Ok(sel) = with_beta {
        assert!(!sel.beta_error);
        assert_eq!(
            sel.release.as_ref().map(|r| r.version.as_str()),
            Some("1.7.1-beta.2")
        );
    }

    // Corrupt beta falls back cleanly to stable with beta_error = true.
    let bad_beta = br#"{
        "schemaVersion": 1,
        "stable": {
            "macos-arm64": {
                "version": "1.7.0",
                "minOS": "14.0",
                "releaseNotesURL": "https://github.com/JaceHwang/QuotaBar/releases/tag/v1.7.0"
            }
        },
        "beta": {
            "macos-arm64": {
                "version": "1.7.1",
                "minOS": "14.0",
                "releaseNotesURL": "https://github.com/JaceHwang/QuotaBar/releases/tag/v1.7.1"
            }
        }
    }"#;
    let fallback = UpdateFeed::select(bad_beta, "macos-arm64", "1.6.0", "14.5", true);
    assert!(fallback.is_ok());
    if let Ok(sel) = fallback {
        assert!(sel.beta_error);
        assert_eq!(
            sel.release.as_ref().map(|r| r.version.as_str()),
            Some("1.7.0")
        );
    }

    // Redirect allowlist check.
    assert!(allowed_download_redirect(
        "https://objects.githubusercontent.com/release/file.zip"
    ));
    assert!(!allowed_download_redirect(
        "http://objects.githubusercontent.com/release/file.zip"
    ));
    assert!(!allowed_download_redirect("https://evil.example/file.zip"));
}

#[test]
fn update_reminder_policy_respects_skip_snooze_and_notified() {
    let now = UtcTimestamp::from_secs(1_800_000_000);
    let mut policy = UpdateReminderPolicy::default();
    assert!(policy.should_notify("1.8.0", now));

    let attempted = policy.clone();
    policy.record_notification("1.8.0", &attempted);
    assert!(!policy.should_notify("1.8.0", now));
    assert!(policy.should_notify("1.9.0", now));

    policy.snooze_until = Some(now.add_secs(3_600));
    assert!(!policy.should_notify("1.8.0", now.add_secs(3_599)));
    assert!(policy.should_notify("1.8.0", now.add_secs(3_600)));

    policy.skipped_version = Some("1.8.0".to_owned());
    assert!(!policy.should_notify("1.8.0", now.add_secs(10_000)));
}

#[test]
fn delivery_snapshot_only_shrinks_and_tracks_channel_receipts() {
    let now = UtcTimestamp::from_secs(1_800_000_000);
    let mut prefs = NotificationPolicyPreferences::new();
    prefs.enabled_channels =
        BTreeSet::from([NotificationChannel::Bubble, NotificationChannel::Mobile]);
    prefs.rules.insert(
        NotificationCategory::QuotaRecovered,
        BTreeSet::from([NotificationChannel::Bubble, NotificationChannel::Mobile]),
    );

    let mut snap =
        NotificationDeliverySnapshot::new(NotificationCategory::QuotaRecovered, &prefs, now, None);
    assert!(snap.allows(NotificationChannel::Mobile, &prefs, now));
    snap.record_accepted(NotificationChannel::Bubble);
    assert!(!snap.allows(NotificationChannel::Bubble, &prefs, now));
    assert!(snap.allows(NotificationChannel::Mobile, &prefs, now));

    prefs.enabled_channels = BTreeSet::from([NotificationChannel::Bubble]);
    snap.restrict(&prefs, now);
    prefs.enabled_channels.insert(NotificationChannel::Mobile);
    assert!(!snap.allows(NotificationChannel::Mobile, &prefs, now));

    // Enabling system later cannot expand original eligibility.
    prefs.enabled_channels.insert(NotificationChannel::System);
    prefs
        .rules
        .entry(NotificationCategory::QuotaRecovered)
        .or_default()
        .insert(NotificationChannel::System);
    assert!(!snap.allows(NotificationChannel::System, &prefs, now));
}

#[test]
fn notification_policy_column_toggle_and_bank_hours_inheritance() {
    let now = UtcTimestamp::from_secs(1_800_000_000);
    let mut prefs = NotificationPolicyPreferences::all_selected();
    prefs.set_low_thresholds(&[30, 10]);
    assert_eq!(prefs.configured_low_thresholds(), vec![30, 10]);
    assert_eq!(
        NotificationPolicy::decision(
            NotificationCategory::QuotaLow,
            NotificationChannel::Bubble,
            &prefs,
            now,
            Some(20)
        ),
        NotificationDecision::RuleOff
    );
    assert_eq!(
        NotificationPolicy::decision(
            NotificationCategory::QuotaLow,
            NotificationChannel::Bubble,
            &prefs,
            now,
            Some(30)
        ),
        NotificationDecision::Allowed
    );

    prefs.toggle_column(NotificationChannel::Bubble);
    assert_eq!(
        NotificationPolicy::decision(
            NotificationCategory::QuotaLow,
            NotificationChannel::Bubble,
            &prefs,
            now,
            Some(30)
        ),
        NotificationDecision::RuleOff
    );

    let aliases = BTreeMap::from([(12, 24)]);
    prefs.set_bank_hours(&[72, 24, 12], &aliases);
    assert_eq!(prefs.configured_bank_hours(), vec![72, 24, 12]);
}

#[test]
fn presentation_state_and_queue_prioritize_urgency_and_bound_capacity() {
    let now = UtcTimestamp::from_secs(1_800_000_000);
    let mut queue = ExperienceNotificationQueue::new();
    let mut state = NotificationPresentationState::new();

    for category in [
        NotificationCategory::UpdateAvailable,
        NotificationCategory::QuotaLow,
        NotificationCategory::QuotaExhausted,
    ] {
        let mut msg = ExperienceNotification::new(
            category.as_str(),
            ExperienceNotificationKind::Recovery,
            Some("a".to_owned()),
            "title",
            "body",
            now,
        );
        msg.category = Some(category);
        queue.enqueue(msg.clone());
        state.enqueue(msg, true, now);
    }

    assert_eq!(
        queue.next(now).and_then(|m| m.category),
        Some(NotificationCategory::QuotaExhausted)
    );
    assert_eq!(
        state.next(true, now).and_then(|m| m.category),
        Some(NotificationCategory::QuotaExhausted)
    );

    // Capacity bound at 32 items evicts oldest lowest-priority entries.
    let mut capped = NotificationPresentationState::new();
    for n in 0..33 {
        let msg = ExperienceNotification::new(
            n.to_string(),
            ExperienceNotificationKind::Update,
            None,
            "u",
            "b",
            now,
        );
        capped.enqueue(msg, false, now);
    }
    let unread = capped.unread(now);
    assert_eq!(unread.len(), 32);
    assert!(!unread.iter().any(|u| u.message.id == "0"));
}

#[test]
#[allow(clippy::too_many_lines)]
fn experience_mood_pending_baseline_and_copy_match_contract() {
    let now = UtcTimestamp::from_secs(1_800_000_000);
    let quota_low = AllowanceSnapshot::new(
        99.6,
        0,
        now.add_secs(1_000),
        now,
        Some(300),
        Some("plus".to_owned()),
        None,
        None,
        None,
    );
    assert_eq!(
        QuotaMood::resolve(Some(&quota_low), true, now),
        QuotaMood::Low
    );
    assert_eq!(
        QuotaMood::resolve(Some(&quota_low), true, now.add_secs(121)),
        QuotaMood::Unavailable
    );

    let quota_ex = AllowanceSnapshot::new(
        100.0,
        0,
        now.add_secs(1_000),
        now,
        Some(300),
        Some("plus".to_owned()),
        None,
        None,
        Some(QuotaWindowSnapshot {
            used_percent: 25.0,
            remaining_percent: 75,
            resets_at: now.add_secs(604_800),
            window_duration_mins: Some(10_080),
        }),
    );
    assert_eq!(
        QuotaMood::resolve(Some(&quota_ex), true, now),
        QuotaMood::Exhausted
    );

    let copy_zh = ExperienceCopy::new(CodexDisplayLanguage::SimplifiedChinese);
    assert_eq!(
        copy_zh.recovery_body(&quota_ex),
        "5 小时额度剩余 0%（仍耗尽）; 7 天额度剩余 75%"
    );
    let bank_line = copy_zh.bank_body(
        &[BankExpiryEvent {
            key: "k".to_owned(),
            stage: 24,
            count: 2,
            expires_at: UtcTimestamp::from_secs(1_800_000_000),
        }],
        TimeZoneOffset::UTC,
    );
    assert!(bank_line.contains("已知 2 次重置权益将在 24 小时内到期"));

    // Pending bank baseline waits for complete inventory across restart.
    let credit = BankResetCredit {
        id: Some("one".to_owned()),
        reset_type: None,
        status: Some("available".to_owned()),
        granted_at: None,
        expires_at: Some(now.add_secs(10 * 3_600)),
        title: None,
        description: None,
    };
    let make_obs = |count: i64, seq: i64| QuotaObservation {
        epoch: "a".to_owned(),
        sequence: seq,
        received_at: now,
        quota: AllowanceSnapshot::new(
            0.0,
            100,
            now,
            now,
            None,
            None,
            None,
            Some(BankResetSummary {
                available_count: count,
                credits: Some(vec![credit.clone()]),
            }),
            None,
        ),
        bank_field_state: BankFieldState::Value,
        source: ObservationSource::FullRead,
    };

    let mut engine = QuotaExperienceEngine::new(ExperienceState::new("a"), false);
    engine.configure(QuotaExperiencePreferences::default());
    engine.suppress_bank_stages(&[12]);
    assert_eq!(
        engine
            .observe(&make_obs(2, 0), now, &[72, 24, 12])
            .bank
            .len(),
        0
    );
    assert!(engine.state().receipts.is_empty());
    assert_eq!(
        engine.state().pending_bank_baselines,
        Some(BTreeSet::from([12]))
    );

    let encoded = serde_json::to_string(engine.state()).unwrap_or_default();
    let decoded: ExperienceState =
        serde_json::from_str(&encoded).unwrap_or_else(|_| ExperienceState::new("a"));
    let mut restarted = QuotaExperienceEngine::new(decoded, false);
    assert_eq!(
        restarted
            .observe(&make_obs(1, 1), now, &[72, 24, 12])
            .bank
            .len(),
        0
    );
    assert!(restarted.state().pending_bank_baselines.is_none());
    assert_eq!(
        restarted.state().receipts.values().next().map(|r| r.stage),
        Some(12)
    );
}
