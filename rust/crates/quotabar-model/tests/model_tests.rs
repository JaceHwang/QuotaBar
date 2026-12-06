//! Integration tests for `quotabar-model` decoders, windowing, detail formatting, and reset summaries.

use quotabar_model::{
    AccountIdentityDecoder, AllowanceSnapshot, BankResetCredit, BankResetSummary,
    CodexDisplayLanguage, CreditBalance, QuotaDetailFormatter, QuotaDetailRowValueStyle,
    QuotaWindowSnapshot, RateLimitDecoder, RateLimitDecodingError, ResetFormatter, TimeZoneOffset,
    TokenUsageAvailability, TokenUsageDecoder, TokenUsageDecodingError, TokenUsageWindow,
    UtcTimestamp,
};

#[test]
fn rate_limit_decoder_handles_variants_merging_and_errors() {
    let now = UtcTimestamp::from_secs(1_785_000_000);
    let full = br#"{
        "result": {
            "rateLimitsByLimitId": {
                "codex": {
                    "planType": "plus",
                    "primary": { "usedPercent": 24, "windowDurationMins": 300, "resetsAt": 1785628824 },
                    "secondary": { "usedPercent": 2, "windowDurationMins": 10080, "resetsAt": 1786233624 },
                    "credits": { "hasCredits": true, "unlimited": false, "balance": "12.50" }
                }
            },
            "rateLimitResetCredits": {
                "availableCount": 2,
                "credits": [
                    { "status": "available", "grantedAt": 1785000000, "expiresAt": 1785900000, "id": "c1" }
                ]
            }
        }
    }"#;
    let snap = RateLimitDecoder::decode_response(full, now);
    assert!(snap.is_ok());
    if let Ok(snap) = snap {
        assert_eq!(snap.remaining_percent(), 76);
        assert_eq!(snap.token_usage_window().window_duration_mins, Some(10_080));

        let notif = br#"{
            "method": "account/rateLimits/updated",
            "params": {
                "rateLimits": {
                    "limitId": "codex",
                    "primary": { "usedPercent": 31, "resetsAt": 1785628824 }
                }
            }
        }"#;
        let partial = RateLimitDecoder::decode_notification(notif, now.add_secs(60));
        assert!(partial.is_ok());
        if let Ok(partial) = partial {
            let merged = partial.merging_supplementary(Some(&snap));
            assert_eq!(merged.remaining_percent(), 69);
            assert_eq!(merged.window_duration_mins(), Some(300));
            assert_eq!(merged.plan_type.as_deref(), Some("plus"));
            assert_eq!(merged.bank.as_ref().map(|b| b.available_count), Some(2));
        }
    }

    assert_eq!(
        RateLimitDecoder::decode_response(b"not json", now),
        Err(RateLimitDecodingError::InvalidJson)
    );
    assert_eq!(
        RateLimitDecoder::decode_response(br#"{"result":{}}"#, now),
        Err(RateLimitDecodingError::MissingCodexBucket)
    );
    assert_eq!(
        RateLimitDecoder::decode_response(br#"{"primary":{"resetsAt":100}}"#, now),
        Err(RateLimitDecodingError::MissingUsedPercent)
    );
    assert_eq!(
        RateLimitDecoder::decode_response(br#"{"primary":{"usedPercent":10}}"#, now),
        Err(RateLimitDecodingError::MissingResetTime)
    );
    assert_eq!(
        RateLimitDecoder::decode_response(br#"{"primary":{"usedPercent":10,"resetsAt":0}}"#, now),
        Err(RateLimitDecodingError::InvalidNumber)
    );
}

#[test]
fn token_usage_decoder_and_window_compute_cycle_totals() {
    let tz = TimeZoneOffset::UTC;
    let now = UtcTimestamp::parse_rfc3339("2026-12-06T12:00:00Z").unwrap_or_default();
    let payload = br#"{
        "result": {
            "dailyUsageBuckets": [
                { "startDate": "2026-12-04", "tokens": 1200 },
                { "startDate": "2026-12-05", "tokens": 2300 },
                { "startDate": "2026-12-06", "tokens": 500 }
            ],
            "summary": {
                "lifetimeTokens": 100000,
                "peakDailyTokens": 5000,
                "longestRunningTurnSec": 120,
                "currentStreakDays": 3,
                "longestStreakDays": 10
            }
        }
    }"#;
    let snap = TokenUsageDecoder::decode_response(payload, now, tz);
    assert!(snap.is_ok());
    if let Ok(snap) = snap {
        assert_eq!(snap.availability, TokenUsageAvailability::Available);
        assert_eq!(snap.daily_buckets.len(), 3);
        let allowance = AllowanceSnapshot::new(
            20.0,
            80,
            UtcTimestamp::parse_rfc3339("2026-12-10T00:00:00Z").unwrap_or_default(),
            now,
            Some(10_080),
            Some("plus".to_owned()),
            None,
            None,
            None,
        );
        let cycle = TokenUsageWindow::current_cycle(&snap, &allowance, now, tz);
        assert!(cycle.is_some());
        if let Some(cycle) = cycle {
            assert_eq!(cycle.total_tokens, 4_000);
        }
        let ref_days = TokenUsageWindow::reference_days(&snap, &allowance, now, tz);
        assert_eq!(ref_days.len(), 7);
    }

    assert_eq!(
        TokenUsageDecoder::decode_response(
            br#"{"error":{"code":-32601,"message":"method not found"}}"#,
            now,
            tz
        ),
        Err(TokenUsageDecodingError::Unsupported)
    );
}

#[test]
fn account_identity_and_detail_formatter_render_trilingual_content() {
    let payload = br#"{
        "result": {
            "account": {
                "email": "user@example.com",
                "profile": {
                    "display_name": "  Quota User  ",
                    "avatar_url": "https://example.com/a.png"
                }
            }
        }
    }"#;
    let acct = AccountIdentityDecoder::decode_response(payload);
    assert!(acct.is_ok());
    if let Ok(acct) = acct {
        assert_eq!(acct.preferred_name(), Some("Quota User"));
        assert_eq!(
            acct.avatar_url.as_deref(),
            Some("https://example.com/a.png")
        );
    }

    let now = UtcTimestamp::parse_rfc3339("2026-12-06T08:00:00Z").unwrap_or_default();
    let tz = TimeZoneOffset::UTC;
    let snap = AllowanceSnapshot::new(
        24.0,
        76,
        now.add_secs(3 * 3_600),
        now.add_secs(-120),
        Some(300),
        Some("plus".to_owned()),
        Some(CreditBalance {
            has_credits: true,
            unlimited: false,
            balance: Some("12.50".to_owned()),
        }),
        Some(BankResetSummary {
            available_count: 2,
            credits: Some(vec![
                BankResetCredit {
                    id: Some("b2".to_owned()),
                    reset_type: None,
                    status: Some("available".to_owned()),
                    granted_at: None,
                    expires_at: None,
                    title: None,
                    description: None,
                },
                BankResetCredit {
                    id: Some("b1".to_owned()),
                    reset_type: None,
                    status: Some("available".to_owned()),
                    granted_at: None,
                    expires_at: Some(now.add_secs(2 * 86_400)),
                    title: None,
                    description: None,
                },
            ]),
        }),
        Some(QuotaWindowSnapshot {
            used_percent: 10.0,
            remaining_percent: 90,
            resets_at: now.add_secs(5 * 86_400),
            window_duration_mins: Some(10_080),
        }),
    );

    let content = QuotaDetailFormatter::content(
        &snap,
        None,
        Some("Quota User".to_owned()),
        None,
        now,
        CodexDisplayLanguage::SimplifiedChinese,
        tz,
    );
    assert_eq!(content.title, "Codex 剩余额度");
    assert_eq!(content.quota_windows.len(), 2);
    assert_eq!(content.window_reset_rows.len(), 2);
    assert_eq!(
        content.window_reset_rows[0].value_style,
        QuotaDetailRowValueStyle::ResetCountdown
    );
    // Known expiry sorts before unknown expiry, and partial-expiry note is appended.
    assert!(
        content
            .bank_rows
            .iter()
            .any(|r| r.value == "部分权益未提供到期时间")
    );
    assert_eq!(content.credits_summary.as_deref(), Some("12.50"));

    let summary =
        ResetFormatter::indicator_summary(&snap, CodexDisplayLanguage::English, tz, 150.0);
    assert!(summary.primary.contains("5 hours 76%"));
    assert!(
        summary
            .secondary
            .as_deref()
            .is_some_and(|s| s.contains("7 days 90%"))
    );
}
