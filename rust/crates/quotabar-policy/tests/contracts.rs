//! Exhaustive integration tests covering all 12 shared JSON contract fixtures under `contracts/`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use quotabar_model::{
    AllowanceSnapshot, BankResetCredit, BankResetSummary, QuotaWindowSnapshot, RateLimitDecoder,
    UtcTimestamp,
};
use quotabar_policy::{
    BankFieldState, BarkPayload, BarkResponse, ExperienceNotification, ExperienceNotificationKind,
    ExperienceState, LegacyNotificationPreferences, MessageCenterDocument, MessageCenterRules,
    NotificationCategory, NotificationChannel, NotificationDeliveryMode, NotificationPolicy,
    NotificationPolicyMigration, NotificationPolicyPreferences, NotificationPresentationState,
    ObservationSource, QuotaExperienceEngine, QuotaExperiencePreferences, QuotaObservation,
    QuotaWarningEngine, QuotaWarningState, TrustedUpdateRelease,
};
use serde::Deserialize;
use serde_json::Value;

fn contracts_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join("contracts")
}

fn read_contract(relative: &str) -> Vec<u8> {
    let path = contracts_root().join(relative);
    let result = fs::read(&path);
    assert!(
        result.is_ok(),
        "failed to read contract {}: {:?}",
        path.display(),
        result.err()
    );
    result.unwrap_or_default()
}

fn collect_json_files(dir: &Path, root: &Path, out: &mut BTreeSet<String>) {
    let entries = fs::read_dir(dir);
    assert!(entries.is_ok(), "failed to read dir {}", dir.display());
    if let Ok(entries) = entries {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_json_files(&path, root, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("json")
                && let Ok(rel) = path.strip_prefix(root)
            {
                let posix = rel.to_string_lossy().replace('\\', "/");
                out.insert(posix);
            }
        }
    }
}

#[test]
fn contract_manifest_covers_every_fixture_in_contracts_directory() {
    let root = contracts_root();
    let mut discovered = BTreeSet::new();
    collect_json_files(&root, &root, &mut discovered);

    let expected: BTreeSet<String> = [
        "bark/scenarios.json",
        "experience/recovery-sequences.json",
        "in-app-updates/release-cases.json",
        "notifications/dynamic-bank-cases.json",
        "notifications/dynamic-warning-cases.json",
        "notifications/matrix-cases.json",
        "notifications/message-center-cases.json",
        "notifications/migration-cases.json",
        "notifications/presentation-sequences.json",
        "notifications/warning-cases.json",
        "rate-limits/read-response.json",
        "rate-limits/updated-notification.json",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();

    assert_eq!(discovered.len(), 12);
    assert_eq!(discovered, expected);
}

#[test]
fn contract_01_bark_scenarios() {
    #[derive(Deserialize)]
    struct ResponseCase {
        status: u16,
        body: String,
        result: String,
    }
    #[derive(Deserialize)]
    struct BarkScenarios {
        #[serde(rename = "validKeys")]
        valid_keys: Vec<String>,
        #[serde(rename = "invalidKeys")]
        invalid_keys: Vec<String>,
        responses: Vec<ResponseCase>,
    }

    let raw = read_contract("bark/scenarios.json");
    let parsed: Result<BarkScenarios, _> = serde_json::from_slice(&raw);
    assert!(parsed.is_ok());
    if let Ok(scenarios) = parsed {
        assert_eq!(scenarios.valid_keys.len(), 3);
        assert_eq!(scenarios.invalid_keys.len(), 8);
        assert_eq!(scenarios.responses.len(), 7);
        for key in &scenarios.valid_keys {
            assert!(
                BarkPayload::is_valid_device_key(key),
                "expected valid key: {key:?}"
            );
        }
        for key in &scenarios.invalid_keys {
            assert!(
                !BarkPayload::is_valid_device_key(key),
                "expected invalid key: {key:?}"
            );
        }
        for row in &scenarios.responses {
            let classified = BarkResponse::classify(row.status, row.body.as_bytes());
            assert_eq!(
                classified.as_str(),
                row.result,
                "status={} body={}",
                row.status,
                row.body
            );
        }
    }
}

#[test]
fn contract_02_experience_recovery_sequences() {
    #[derive(Deserialize)]
    struct RecoveryCase {
        name: String,
        used: Vec<f64>,
        reset: Vec<f64>,
        seconds: Vec<f64>,
        events: Vec<usize>,
    }

    let raw = read_contract("experience/recovery-sequences.json");
    let cases: Vec<RecoveryCase> = serde_json::from_slice(&raw).unwrap_or_default();
    assert_eq!(cases.len(), 7);

    let now = UtcTimestamp::from_secs(1_800_000_000);
    for case in cases {
        let mut engine = QuotaExperienceEngine::new(ExperienceState::new("a"), false);
        engine.configure(QuotaExperiencePreferences {
            moods: false,
            recovery: true,
            celebration: false,
            bank: false,
        });
        for i in 0..case.used.len() {
            let at = now.add_secs_f64(case.seconds[i]);
            #[allow(clippy::cast_possible_truncation)]
            let remaining = (100.0 - case.used[i]).round() as i32;
            let quota = AllowanceSnapshot::new(
                case.used[i],
                remaining,
                now.add_secs_f64(case.reset[i]),
                at,
                Some(300),
                Some("plus".to_owned()),
                None,
                None,
                None,
            );
            let obs = QuotaObservation {
                epoch: "a".to_owned(),
                sequence: i64::try_from(i + 1).unwrap_or(0),
                received_at: at,
                quota,
                bank_field_state: BankFieldState::Omitted,
                source: ObservationSource::FullRead,
            };
            let update = engine.observe(&obs, at, &QuotaExperienceEngine::DEFAULT_BANK_THRESHOLDS);
            assert_eq!(update.recoveries.len(), case.events[i], "{}", case.name);
        }
    }
}

#[test]
fn contract_03_in_app_updates_release_cases() {
    #[derive(Deserialize)]
    struct ReleaseCase {
        name: String,
        release: Value,
        tag: Value,
        version: String,
        platform: String,
        current: String,
        #[serde(rename = "allowBeta", default)]
        allow_beta: bool,
        valid: bool,
    }

    let raw = read_contract("in-app-updates/release-cases.json");
    let cases: Vec<ReleaseCase> = serde_json::from_slice(&raw).unwrap_or_default();
    assert!(!cases.is_empty());

    for case in cases {
        let release_str = serde_json::to_string(&case.release).unwrap_or_default();
        let tag_str = serde_json::to_string(&case.tag).unwrap_or_default();
        let res = TrustedUpdateRelease::parse(
            &release_str,
            &tag_str,
            &case.version,
            &case.platform,
            &case.current,
            case.allow_beta,
        );
        assert_eq!(
            res.is_ok(),
            case.valid,
            "release case '{}' expected valid={} got {:?}",
            case.name,
            case.valid,
            res
        );
    }
}

#[test]
fn contract_04_dynamic_bank_cases() {
    #[derive(Deserialize)]
    struct BankCase {
        name: String,
        thresholds: Vec<i32>,
        hours: Vec<i64>,
        stages: Vec<i32>,
    }

    let raw = read_contract("notifications/dynamic-bank-cases.json");
    let cases: Vec<BankCase> = serde_json::from_slice(&raw).unwrap_or_default();
    assert_eq!(cases.len(), 7);

    let expiry = UtcTimestamp::from_secs(1_900_000_000);
    for case in cases {
        let mut engine = QuotaExperienceEngine::new(ExperienceState::new("a"), false);
        for i in 0..case.hours.len() {
            let now = expiry.add_secs(-case.hours[i] * 3_600);
            let credit = BankResetCredit {
                id: Some("one".to_owned()),
                reset_type: None,
                status: Some("available".to_owned()),
                granted_at: None,
                expires_at: Some(expiry),
                title: None,
                description: None,
            };
            let quota = AllowanceSnapshot::new(
                0.0,
                100,
                expiry,
                now,
                None,
                None,
                None,
                Some(BankResetSummary {
                    available_count: 1,
                    credits: Some(vec![credit]),
                }),
                None,
            );
            let obs = QuotaObservation {
                epoch: "a".to_owned(),
                sequence: i64::try_from(i).unwrap_or(0),
                received_at: now,
                quota,
                bank_field_state: BankFieldState::Value,
                source: ObservationSource::FullRead,
            };
            let events = engine.observe(&obs, now, &case.thresholds).bank;
            let got_stage = events.first().map_or(0, |e| e.stage);
            assert_eq!(got_stage, case.stages[i], "{} step {i}", case.name);
            if !events.is_empty() {
                assert!(engine.bank_events_are_current(&events, &obs, now, &case.thresholds));
                assert!(!engine.bank_events_are_current(&events, &obs, now, &[]));
            }
            // Simulate restart via JSON round-trip of ExperienceState.
            let encoded = serde_json::to_string(engine.state()).unwrap_or_default();
            let decoded: ExperienceState =
                serde_json::from_str(&encoded).unwrap_or_else(|_| ExperienceState::new("a"));
            engine = QuotaExperienceEngine::new(decoded, false);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn make_warning_observation(
    now: UtcTimestamp,
    remaining: i32,
    sequence: i64,
    reset: f64,
    second: Option<i32>,
    epoch: &str,
    age: f64,
    time: Option<f64>,
    used: Option<f64>,
) -> QuotaObservation {
    #[allow(clippy::cast_precision_loss)]
    let at = now.add_secs_f64(time.unwrap_or((sequence as f64) * 20.0) - age);
    let primary_used = used.unwrap_or_else(|| f64::from(100 - remaining));
    let secondary = second.map(|sec| QuotaWindowSnapshot {
        used_percent: f64::from(100 - sec),
        remaining_percent: sec,
        resets_at: now.add_secs(604_800),
        window_duration_mins: Some(10_080),
    });
    let quota = AllowanceSnapshot::new(
        primary_used,
        remaining,
        now.add_secs_f64(reset),
        at,
        Some(300),
        Some("plus".to_owned()),
        None,
        None,
        secondary,
    );
    QuotaObservation {
        epoch: epoch.to_owned(),
        sequence,
        received_at: at,
        quota,
        bank_field_state: BankFieldState::Omitted,
        source: ObservationSource::FullRead,
    }
}

#[test]
fn contract_05_dynamic_warning_cases() {
    #[derive(Deserialize)]
    struct DynamicStep {
        remaining: i32,
        second: Option<i32>,
        thresholds: Vec<i32>,
        #[serde(default)]
        legacy: bool,
        #[serde(default)]
        restart: bool,
        configure: Option<Vec<Vec<i32>>>,
        #[serde(default)]
        stale: bool,
        expected: Vec<i32>,
        periods: Option<Vec<String>>,
    }
    #[derive(Deserialize)]
    struct DynamicCase {
        name: String,
        steps: Vec<DynamicStep>,
    }

    let raw = read_contract("notifications/dynamic-warning-cases.json");
    let cases: Vec<DynamicCase> = serde_json::from_slice(&raw).unwrap_or_default();
    assert!(!cases.is_empty());

    let now = UtcTimestamp::from_secs(1_800_000_000);
    for case in cases {
        let mut engine = QuotaWarningEngine::default();
        for (i, step) in case.steps.iter().enumerate() {
            if step.legacy {
                let mut val = serde_json::to_value(engine.state()).unwrap_or(Value::Null);
                if let Some(obj) = val.as_object_mut() {
                    obj.remove("thresholds");
                    if let Some(periods) = obj.get_mut("periods").and_then(Value::as_object_mut) {
                        for period in periods.values_mut() {
                            if let Some(p_obj) = period.as_object_mut() {
                                p_obj.remove("consumedThresholds");
                            }
                        }
                    }
                }
                let decoded: QuotaWarningState = serde_json::from_value(val).unwrap_or_default();
                engine = QuotaWarningEngine::new(decoded);
            }
            if step.restart {
                let encoded = serde_json::to_string(engine.state()).unwrap_or_default();
                let decoded: QuotaWarningState = serde_json::from_str(&encoded).unwrap_or_default();
                engine = QuotaWarningEngine::new(decoded);
            }
            if let Some(configs) = &step.configure {
                for levels in configs {
                    engine.configure_low_thresholds(levels);
                }
            }
            let seq = i64::try_from(i + 1).unwrap_or(1);
            let obs = make_warning_observation(
                now,
                step.remaining,
                seq,
                3_600.0,
                step.second,
                "a",
                if step.stale { 121.0 } else { 0.0 },
                None,
                None,
            );
            let eval_now = now.add_secs(seq * 20);
            let events = engine.observe(&obs, &step.thresholds, eval_now);
            let actual: Vec<i32> = events
                .iter()
                .map(|e| {
                    if e.category == NotificationCategory::QuotaExhausted {
                        0
                    } else {
                        e.threshold
                    }
                })
                .collect();
            assert_eq!(actual, step.expected, "{} step {i}", case.name);
            if let Some(expected_periods) = &step.periods {
                let got_periods = events.first().map(|e| e.period_ids.clone());
                assert_eq!(
                    got_periods.as_ref(),
                    Some(expected_periods),
                    "{}",
                    case.name
                );
            }
        }
    }
}

#[test]
fn contract_06_matrix_cases() {
    #[derive(Deserialize)]
    struct MatrixRow {
        category: String,
        selected: String,
        channel: String,
        expected: String,
    }

    let raw = read_contract("notifications/matrix-cases.json");
    let rows: Vec<MatrixRow> = serde_json::from_slice(&raw).unwrap_or_default();
    assert_eq!(rows.len(), 54);

    let now = UtcTimestamp::from_secs(1_800_000_000);
    for row in rows {
        let cat = NotificationCategory::parse(&row.category);
        let selected = NotificationChannel::parse(&row.selected);
        let channel = NotificationChannel::parse(&row.channel);
        assert!(cat.is_some() && selected.is_some() && channel.is_some());
        if let (Some(cat), Some(selected), Some(channel)) = (cat, selected, channel) {
            let mut prefs = NotificationPolicyPreferences::new();
            prefs.enabled_channels = NotificationChannel::ALL.into_iter().collect();
            prefs.rules = BTreeMap::from([(cat, BTreeSet::from([selected]))]);
            let decision = NotificationPolicy::decision(cat, channel, &prefs, now, None);
            assert_eq!(decision.as_str(), row.expected);
        }
    }
}

#[test]
fn contract_07_message_center_cases() {
    let raw = read_contract("notifications/message-center-cases.json");
    let doc: Result<MessageCenterDocument, _> = serde_json::from_slice(&raw);
    assert!(doc.is_ok());
    if let Ok(doc) = doc {
        assert!(MessageCenterRules::is_valid_document(&doc));
        assert_eq!(doc.schema, 1);
        assert_eq!(doc.messages.len(), 3);

        let durable: BTreeMap<_, _> = doc
            .messages
            .into_iter()
            .map(|r| (r.key.clone(), r))
            .collect();
        let sorted = MessageCenterRules::sorted_records(&durable);
        assert_eq!(sorted[0].key.id, "update");
        assert_eq!(sorted[1].key.id, "low");
        assert_eq!(sorted[2].key.id, "bank");

        let unread = sorted
            .iter()
            .filter(|r| r.read_at_milliseconds.is_none())
            .count();
        assert_eq!(unread, 2);

        // Duplicate capture merges channels while preserving original body & read state.
        let original = &sorted[1];
        let mut dup = original.clone();
        dup.body = "mutated snapshot must not replace original".to_owned();
        dup.channels = BTreeSet::from([NotificationChannel::Mobile]);
        let merged = MessageCenterRules::merge(original, &dup);
        assert_eq!(merged.body, original.body);
        assert_eq!(merged.read_at_milliseconds, original.read_at_milliseconds);
        assert_eq!(
            merged.channels,
            BTreeSet::from([
                NotificationChannel::Bubble,
                NotificationChannel::System,
                NotificationChannel::Mobile,
            ])
        );
    }
}

#[test]
fn contract_08_migration_cases() {
    #[derive(Deserialize)]
    #[allow(clippy::struct_excessive_bools)]
    struct MigrationRow {
        mode: NotificationDeliveryMode,
        mobile: bool,
        recovery: bool,
        celebration: bool,
        bank: bool,
        updates: bool,
        channels: BTreeSet<NotificationChannel>,
    }

    let raw = read_contract("notifications/migration-cases.json");
    let rows: Vec<MigrationRow> = serde_json::from_slice(&raw).unwrap_or_default();
    assert_eq!(rows.len(), 128);

    for row in rows {
        let p = NotificationPolicyMigration::migrate(LegacyNotificationPreferences {
            mode: row.mode,
            recovery: row.recovery,
            celebration: row.celebration,
            bank: row.bank,
            updates_reminders: row.updates,
            bark_enabled: row.mobile,
            paused_until: None,
        });
        assert_eq!(p.enabled_channels, row.channels);
        let empty = BTreeSet::new();
        assert_eq!(
            p.rules.get(&NotificationCategory::QuotaRecovered),
            Some(if row.recovery || row.celebration {
                &row.channels
            } else {
                &empty
            })
        );
        assert_eq!(
            p.rules.get(&NotificationCategory::BankExpiring72h),
            Some(if row.bank { &row.channels } else { &empty })
        );
        assert_eq!(
            p.rules.get(&NotificationCategory::BankExpiring24h),
            Some(if row.bank { &row.channels } else { &empty })
        );
        assert_eq!(
            p.rules.get(&NotificationCategory::UpdateAvailable),
            Some(if row.updates { &row.channels } else { &empty })
        );
        assert_eq!(p.rules.get(&NotificationCategory::QuotaLow), Some(&empty));
        assert_eq!(
            p.rules.get(&NotificationCategory::QuotaExhausted),
            Some(&empty)
        );
    }
}

#[test]
fn contract_09_presentation_sequences() {
    #[derive(Deserialize)]
    struct PresentationRow {
        id: String,
        visible: bool,
        expected: Option<String>,
    }

    let raw = read_contract("notifications/presentation-sequences.json");
    let rows: Vec<PresentationRow> = serde_json::from_slice(&raw).unwrap_or_default();
    assert_eq!(rows.len(), 2);

    let now = UtcTimestamp::from_secs(1_800_000_000);
    for row in rows {
        let mut state = NotificationPresentationState::new();
        let msg = ExperienceNotification::new(
            row.id.clone(),
            ExperienceNotificationKind::Recovery,
            Some("a".to_owned()),
            row.id,
            "body",
            now,
        );
        state.enqueue(msg, row.visible, now);
        let next = state.next(true, now).map(|m| m.id);
        assert_eq!(next, row.expected);
    }
}

#[test]
fn contract_10_warning_cases() {
    #[derive(Deserialize)]
    struct WarningStep {
        remaining: i32,
        used: Option<f64>,
        second: Option<i32>,
        reset: Option<f64>,
        threshold: Option<i32>,
        age: Option<f64>,
        seconds: Option<f64>,
        epoch: Option<String>,
        #[serde(default)]
        restart: bool,
        #[serde(default)]
        confirm: bool,
        expected: Vec<NotificationCategory>,
    }
    #[derive(Deserialize)]
    struct WarningCase {
        name: String,
        steps: Vec<WarningStep>,
    }

    let raw = read_contract("notifications/warning-cases.json");
    let cases: Vec<WarningCase> = serde_json::from_slice(&raw).unwrap_or_default();
    assert_eq!(cases.len(), 22);

    let now = UtcTimestamp::from_secs(1_800_000_000);
    for case in cases {
        let mut engine = QuotaWarningEngine::default();
        for (i, step) in case.steps.iter().enumerate() {
            if step.restart {
                let encoded = serde_json::to_string(engine.state()).unwrap_or_default();
                let decoded: QuotaWarningState = serde_json::from_str(&encoded).unwrap_or_default();
                engine = QuotaWarningEngine::new(decoded);
            }
            if step.confirm {
                engine.confirm_recovery(&["primary", "secondary"]);
            }
            let seq = i64::try_from(i + 1).unwrap_or(1);
            let obs = make_warning_observation(
                now,
                step.remaining,
                seq,
                step.reset.unwrap_or(3_600.0),
                step.second,
                step.epoch.as_deref().unwrap_or("a"),
                step.age.unwrap_or(0.0),
                step.seconds,
                step.used,
            );
            #[allow(clippy::cast_precision_loss)]
            let eval_now = now.add_secs_f64(step.seconds.unwrap_or((seq as f64) * 20.0));
            let categories: Vec<NotificationCategory> = engine
                .observe_scalar(&obs, step.threshold.unwrap_or(20), eval_now)
                .into_iter()
                .map(|e| e.category)
                .collect();
            assert_eq!(categories, step.expected, "{} step {i}", case.name);
        }
    }
}

#[test]
fn contract_11_rate_limits_read_response() {
    let raw = read_contract("rate-limits/read-response.json");
    let received_at = UtcTimestamp::from_secs(1_785_000_000);
    let snapshot = RateLimitDecoder::decode_response(&raw, received_at);
    assert!(snapshot.is_ok());
    if let Ok(snapshot) = snapshot {
        assert!((snapshot.used_percent() - 24.0).abs() < f64::EPSILON);
        assert_eq!(snapshot.remaining_percent(), 76);
        assert_eq!(snapshot.resets_at().secs, 1_785_628_824);
        assert_eq!(snapshot.window_duration_mins(), Some(300));
        assert_eq!(
            snapshot.secondary.as_ref().map(|s| s.remaining_percent),
            Some(98)
        );
        assert_eq!(
            snapshot
                .secondary
                .as_ref()
                .and_then(|s| s.window_duration_mins),
            Some(10_080)
        );
        assert_eq!(snapshot.plan_type.as_deref(), Some("plus"));
        assert_eq!(
            snapshot.credits.as_ref().and_then(|c| c.balance.as_deref()),
            Some("12.50")
        );
        assert_eq!(snapshot.bank.as_ref().map(|b| b.available_count), Some(2));
        assert_eq!(
            snapshot
                .bank
                .as_ref()
                .and_then(|b| b.credits.as_ref())
                .map(Vec::len),
            Some(2)
        );
    }

    let obs = QuotaObservation::decode(&raw, "a", 1, received_at);
    assert!(obs.is_ok());
    if let Ok(obs) = obs {
        assert_eq!(obs.bank_field_state, BankFieldState::Value);
    }
}

#[test]
fn contract_12_rate_limits_updated_notification() {
    let raw = read_contract("rate-limits/updated-notification.json");
    let snapshot = RateLimitDecoder::decode_notification(&raw, UtcTimestamp::DISTANT_PAST);
    assert!(snapshot.is_ok());
    if let Ok(snapshot) = snapshot {
        assert!((snapshot.used_percent() - 31.0).abs() < f64::EPSILON);
        assert_eq!(snapshot.remaining_percent(), 69);
        assert_eq!(snapshot.resets_at().secs, 1_785_628_824);
    }
}
