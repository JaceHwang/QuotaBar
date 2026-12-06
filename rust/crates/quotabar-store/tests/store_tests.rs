//! Comprehensive integration tests for `quotabar-store`:
//! - 1.x macOS/Windows JSON schema compatibility
//! - 10,000-record message history persistence, deduplication, and round-trip stress test
//! - Windows `ERROR_INVALID_HANDLE (0x80070006)` backup recovery and anti-overwrite regressions
//! - Single-instance lock and verified update download cache

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use quotabar_model::{APPLE_REFERENCE_EPOCH_SECS, UtcTimestamp};
use quotabar_policy::{
    BarkEventIdentity, BetaConsent, ExperienceState, LegacyNotificationPreferences,
    MessageCenterKey, MessageCenterRecord, NotificationCategory, NotificationChannel,
    NotificationDeliveryMode, NotificationPolicyPreferences, QuotaWarningState, UpdateAsset,
};
use quotabar_store::{
    AppPreferences, BarkDeliveryStore, DOWNLOAD_SPACE_HEADROOM_BYTES, DownloadTransport,
    FileCommitBackend, HRESULT_ACCESS_DENIED, HRESULT_INVALID_HANDLE, HRESULT_SHARING_VIOLATION,
    MessageCenterStore, NotificationPolicyStore, PreferencesStore, QuotaExperienceStore,
    QuotaWarningStore, SingleInstanceLock, StoreError, StoreResult, UpdateChannelStore,
    UpdateDownloadCache, sha256_file, sidecar_path, unique_token,
};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("{prefix}-{}", unique_token()));
        let _ = fs::create_dir_all(&path);
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn has_tmp_files(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tmp"))
        })
    })
}

fn msg_row(
    id: &str,
    at_ms: i64,
    generation: &str,
    epoch: Option<&str>,
    channels: &[NotificationChannel],
) -> MessageCenterRecord {
    MessageCenterRecord {
        key: MessageCenterKey::new(id, generation, epoch.map(str::to_owned)),
        category: NotificationCategory::QuotaLow,
        title: "Quota low".to_owned(),
        body: "15% snapshot".to_owned(),
        created_at_milliseconds: at_ms,
        read_at_milliseconds: None,
        channels: channels.iter().copied().collect(),
    }
}

/// Fault-injecting backend simulating Windows `0x80070006` (`ERROR_INVALID_HANDLE`) and
/// partial-write / restore-failure scenarios deterministically on any OS.
#[derive(Clone, Copy)]
enum FaultMode {
    /// Always fail `move_file` with `HRESULT_INVALID_HANDLE`; normal `copy_file`.
    InvalidHandleOnly,
    /// Fail `move_file` with a non-invalid-handle HRESULT (must NOT trigger fallback).
    OtherMoveError(i32),
    /// Fail `move_file` with `0x80070006`; write `{broken` and fail on the 2nd `copy_file`
    /// (the destination overwrite), allowing the 3rd `copy_file` (restore) to succeed.
    PartialWriteThenRestore,
    /// Fail `move_file` with `0x80070006`; corrupt destination on 2nd copy AND fail 3rd copy
    /// (restore), exercising anti-overwrite backup protection.
    PartialWriteAndRestoreFail,
    /// Fail `move_file` with `0x80070006`; write complete valid temp bytes on destination copy,
    /// then throw I/O error AND fail restore (tests `.recovery-required` marker on `UpdateChannelStore`).
    ValidWriteThenRestoreFail,
    /// Fail `move_file` with `0x80070006`; fail on 1st `copy_file` (first-save partial write).
    FirstSavePartialWrite,
    /// Fail `move_file` normally? No, succeed `move_file`, fail `copy_file` if called.
    MoveSucceedsCopyPanics,
}

struct FaultBackend {
    mode: FaultMode,
    copies: AtomicUsize,
}

impl FaultBackend {
    const fn new(mode: FaultMode) -> Self {
        Self {
            mode,
            copies: AtomicUsize::new(0),
        }
    }
}

impl FileCommitBackend for FaultBackend {
    fn move_file(&self, source: &Path, destination: &Path, overwrite: bool) -> StoreResult<()> {
        match self.mode {
            FaultMode::MoveSucceedsCopyPanics => {
                if !overwrite && destination.exists() {
                    return Err(StoreError::io("destination exists"));
                }
                fs::rename(source, destination).map_err(StoreError::from)
            }
            FaultMode::OtherMoveError(hr) => {
                Err(StoreError::with_hresult("injected unrelated error", hr))
            }
            _ => Err(StoreError::with_hresult(
                "injected ERROR_INVALID_HANDLE",
                HRESULT_INVALID_HANDLE,
            )),
        }
    }

    fn copy_file(&self, source: &Path, destination: &Path, overwrite: bool) -> StoreResult<()> {
        if !overwrite && destination.exists() {
            return Err(StoreError::io("copy destination exists"));
        }
        let n = self.copies.fetch_add(1, Ordering::SeqCst) + 1;
        match self.mode {
            FaultMode::MoveSucceedsCopyPanics => {
                Err(StoreError::io("unexpected compatibility copy fallback"))
            }
            FaultMode::InvalidHandleOnly | FaultMode::OtherMoveError(_) => {
                fs::copy(source, destination)?;
                Ok(())
            }
            FaultMode::PartialWriteThenRestore => {
                if n == 2 {
                    fs::write(destination, b"{broken")?;
                    return Err(StoreError::io("injected partial write"));
                }
                fs::copy(source, destination)?;
                Ok(())
            }
            FaultMode::PartialWriteAndRestoreFail => {
                if n == 2 {
                    fs::write(destination, b"{broken")?;
                    return Err(StoreError::io("injected partial write"));
                }
                if n == 3 {
                    return Err(StoreError::io("injected restore failure"));
                }
                fs::copy(source, destination)?;
                Ok(())
            }
            FaultMode::ValidWriteThenRestoreFail => {
                if n == 2 {
                    fs::copy(source, destination)?;
                    return Err(StoreError::io("injected post-write failure"));
                }
                if n == 3 {
                    return Err(StoreError::io("injected restore failure"));
                }
                fs::copy(source, destination)?;
                Ok(())
            }
            FaultMode::FirstSavePartialWrite => {
                fs::write(destination, b"{broken")?;
                Err(StoreError::io("injected first-save partial write"))
            }
        }
    }

    fn remove_file(&self, path: &Path) -> StoreResult<()> {
        fs::remove_file(path).map_err(StoreError::from)
    }
}

#[test]
fn message_center_contract_round_trip_corrupt_protection_and_reload_merge() {
    let dir = TempDir::new("qb-msg-contract");
    let path = dir.path().join("message-center.json");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join("contracts/notifications/message-center-cases.json");
    assert!(fs::copy(&fixture, &path).is_ok());

    let mut store = MessageCenterStore::open(&path);
    assert!(store.error().is_none());
    assert_eq!(store.records().len(), 3);
    assert_eq!(store.unread_count(), 2);

    let original = store.records().iter().find(|r| r.key.id == "low").cloned();
    assert!(original.is_some());
    if let Some(original) = original {
        let mut duplicate = original.clone();
        duplicate.body = "mutated snapshot must not replace original".to_owned();
        duplicate.channels = BTreeSet::from([NotificationChannel::Mobile]);
        assert!(store.append(duplicate));
        assert_eq!(store.records().len(), 3);
        let kept = store.records().iter().find(|r| r.key.id == "low");
        assert_eq!(kept.map(|r| r.body.as_str()), Some(original.body.as_str()));
        assert_eq!(
            kept.map(|r| &r.channels),
            Some(&BTreeSet::from([
                NotificationChannel::Bubble,
                NotificationChannel::System,
                NotificationChannel::Mobile,
            ]))
        );
    }

    assert!(store.mark_all_read(1_900_000_010_000));
    assert_eq!(MessageCenterStore::open(&path).unread_count(), 0);

    // Corrupt file is never overwritten; pending overlay merges after reload once disk is valid.
    assert!(fs::write(&path, b"{broken history").is_ok());
    let mut blocked = MessageCenterStore::open(&path);
    assert!(blocked.error().is_some());
    let pending_row = msg_row(
        "new",
        1_900_000_000_000,
        "initial",
        Some("one"),
        &[NotificationChannel::Bubble],
    );
    assert!(!blocked.append(pending_row.clone()));
    assert!(blocked.has_unpersisted_messages());
    assert!(!blocked.mark_read(&pending_row.key, 1_900_000_001_000));
    assert_eq!(
        fs::read(&path).ok().as_deref(),
        Some(b"{broken history".as_slice())
    );

    assert!(fs::write(&path, br#"{"schema":1,"messages":[]}"#).is_ok());
    assert!(blocked.reload());
    assert!(blocked.error().is_none());
    assert!(!blocked.has_unpersisted_messages());
    assert_eq!(MessageCenterStore::open(&path).unread_count(), 1);

    // Future schema remains untouched.
    let future = br#"{"schema":999,"messages":[]}"#;
    assert!(fs::write(&path, future).is_ok());
    let mut future_store = MessageCenterStore::open(&path);
    assert!(future_store.error().is_some());
    assert!(!future_store.append(msg_row(
        "held",
        1_900_000_000_000,
        "initial",
        Some("one"),
        &[NotificationChannel::Bubble]
    )));
    assert_eq!(fs::read(&path).ok().as_deref(), Some(future.as_slice()));
}

#[test]
fn stress_ten_thousand_message_history_round_trip() {
    let dir = TempDir::new("qb-msg-10k");
    let path = dir.path().join("message-center.json");
    let mut store = MessageCenterStore::open(&path);

    let batch: Vec<MessageCenterRecord> = (0_i64..10_000)
        .map(|i| {
            msg_row(
                &i.to_string(),
                1_600_000_000_000 + i,
                "initial",
                Some("one"),
                &[NotificationChannel::Bubble],
            )
        })
        .collect();

    let t_write = Instant::now();
    assert!(store.append_many(&batch));
    let write_ms = t_write.elapsed().as_millis();
    assert_eq!(store.records().len(), 10_000);
    assert_eq!(store.unread_count(), 10_000);

    // Deduplication + channel merge across 500 duplicate records must keep count == 10,000.
    let dup_batch: Vec<MessageCenterRecord> = (0_i64..500)
        .map(|i| {
            let mut r = msg_row(
                &i.to_string(),
                1_600_000_000_000 + i,
                "initial",
                Some("one"),
                &[NotificationChannel::Mobile],
            );
            r.body = "duplicate body ignored".to_owned();
            r
        })
        .collect();
    let t_dedup = Instant::now();
    assert!(store.append_many(&dup_batch));
    let dedup_ms = t_dedup.elapsed().as_millis();
    assert_eq!(store.records().len(), 10_000);

    let file_size_bytes = fs::metadata(&path).map_or(0, |m| m.len());
    assert!(file_size_bytes > 1_000_000);

    let t_read = Instant::now();
    let reloaded = MessageCenterStore::open(&path);
    let read_ms = t_read.elapsed().as_millis();
    assert!(reloaded.error().is_none());
    assert_eq!(reloaded.records().len(), 10_000);
    assert_eq!(reloaded.records()[0].key.id, "9999");
    assert_eq!(reloaded.records()[9_999].key.id, "0");
    assert_eq!(
        reloaded.records()[9_999].channels,
        BTreeSet::from([NotificationChannel::Bubble, NotificationChannel::Mobile])
    );
    assert_eq!(reloaded.records()[9_999].body, "15% snapshot");

    let t_mark = Instant::now();
    assert!(store.mark_all_read(1_900_000_000_000));
    let mark_ms = t_mark.elapsed().as_millis();
    assert_eq!(MessageCenterStore::open(&path).unread_count(), 0);
    assert!(!has_tmp_files(dir.path()));

    eprintln!(
        "[10k stress] write={write_ms}ms dedup500={dedup_ms}ms read={read_ms}ms mark_all_read={mark_ms}ms file_bytes={file_size_bytes}"
    );
}

#[test]
fn windows_invalid_handle_preferences_backup_restore_and_anti_overwrite() {
    let dir = TempDir::new("qb-prefs-0x80070006");

    // Normal atomic save must NOT invoke compatibility copy or create .backup.
    let ordinary_path = dir.path().join("ordinary.json");
    let mut ordinary = PreferencesStore::with_backend(
        &ordinary_path,
        FaultBackend::new(FaultMode::MoveSucceedsCopyPanics),
    );
    assert!(ordinary.save(&AppPreferences::default()).is_ok());
    assert!(ordinary_path.exists());
    assert!(!sidecar_path(&ordinary_path, ".backup").exists());

    // 0x80070006 fallback persists updates and backs up previous snapshot.
    let path = dir.path().join("preferences.json");
    let mut store =
        PreferencesStore::with_backend(&path, FaultBackend::new(FaultMode::InvalidHandleOnly));
    let first = AppPreferences {
        floating_background_transparency: 35.0,
        theme: "dark".to_owned(),
        language: "zh-CN".to_owned(),
        ..AppPreferences::default()
    };
    assert!(store.save(&first).is_ok());
    let mut second = store.load();
    second.floating_background_transparency = 65.0;
    assert!(store.save(&second).is_ok());

    let loaded = PreferencesStore::new(&path).load();
    assert!((loaded.floating_background_transparency - 65.0).abs() < f64::EPSILON);
    assert_eq!(loaded.theme, "dark");
    assert_eq!(loaded.language, "zh-CN");
    let backed = PreferencesStore::new(sidecar_path(&path, ".backup")).load();
    assert!((backed.floating_background_transparency - 35.0).abs() < f64::EPSILON);

    let saved_bytes = fs::read(&path).unwrap_or_default();

    // Unrelated error (0x80070005 Access Denied) must NOT trigger fallback.
    let mut denied = PreferencesStore::with_backend(
        &path,
        FaultBackend::new(FaultMode::OtherMoveError(HRESULT_ACCESS_DENIED)),
    );
    assert!(denied.save(&AppPreferences::default()).is_err());
    assert_eq!(fs::read(&path).unwrap_or_default(), saved_bytes);

    // Partial write failure restores exact previous preferences from .backup.
    let mut partial = PreferencesStore::with_backend(
        &path,
        FaultBackend::new(FaultMode::PartialWriteThenRestore),
    );
    assert!(partial.save(&AppPreferences::default()).is_err());
    assert_eq!(fs::read(&path).unwrap_or_default(), saved_bytes);

    // Write + restore failure locks retries AND fresh restarted instances from overwriting .backup.
    let mut failed_restore = PreferencesStore::with_backend(
        &path,
        FaultBackend::new(FaultMode::PartialWriteAndRestoreFail),
    );
    assert!(failed_restore.save(&AppPreferences::default()).is_err());
    let protected_backup = fs::read(sidecar_path(&path, ".backup")).unwrap_or_default();
    assert_eq!(protected_backup, saved_bytes);
    assert!(failed_restore.save(&AppPreferences::default()).is_err());
    let mut restarted =
        PreferencesStore::with_backend(&path, FaultBackend::new(FaultMode::InvalidHandleOnly));
    assert!(restarted.save(&AppPreferences::default()).is_err());
    assert_eq!(
        fs::read(sidecar_path(&path, ".backup")).unwrap_or_default(),
        protected_backup
    );
    assert!(!has_tmp_files(dir.path()));
}

#[test]
#[allow(clippy::too_many_lines)]
fn windows_invalid_handle_message_center_and_reminder_stores_recovery() {
    let dir = TempDir::new("qb-reminders-0x80070006");

    // 1. MessageCenterStore 0x80070006 create, read, restore, and anti-overwrite across restart.
    let msg_path = dir.path().join("message-center.json");
    let mut msg = MessageCenterStore::open_with_backend(
        &msg_path,
        FaultBackend::new(FaultMode::InvalidHandleOnly),
    );
    let r1 = msg_row(
        "first",
        1_900_000_000_000,
        "initial",
        Some("one"),
        &[NotificationChannel::Bubble],
    );
    let r2 = msg_row(
        "second",
        1_900_000_000_100,
        "initial",
        Some("one"),
        &[NotificationChannel::Bubble],
    );
    assert!(msg.append_many(&[r1.clone(), r2]));
    assert!(msg.mark_read(&r1.key, 1_900_000_010_000));
    assert_eq!(MessageCenterStore::open(&msg_path).unread_count(), 1);
    assert!(msg.mark_all_read(1_900_000_020_000));
    assert_eq!(MessageCenterStore::open(&msg_path).unread_count(), 0);
    assert_eq!(
        MessageCenterStore::open(sidecar_path(&msg_path, ".backup")).unread_count(),
        1
    );

    let saved_msg = fs::read(&msg_path).unwrap_or_default();
    let mut denied_msg = MessageCenterStore::open_with_backend(
        &msg_path,
        FaultBackend::new(FaultMode::OtherMoveError(HRESULT_ACCESS_DENIED)),
    );
    assert!(!denied_msg.append(msg_row(
        "denied",
        1_900_000_000_200,
        "initial",
        Some("one"),
        &[NotificationChannel::Bubble]
    )));
    assert_eq!(fs::read(&msg_path).unwrap_or_default(), saved_msg);

    let mut partial_msg = MessageCenterStore::open_with_backend(
        &msg_path,
        FaultBackend::new(FaultMode::PartialWriteThenRestore),
    );
    assert!(!partial_msg.append(msg_row(
        "partial",
        1_900_000_000_300,
        "initial",
        Some("one"),
        &[NotificationChannel::Bubble]
    )));
    assert_eq!(fs::read(&msg_path).unwrap_or_default(), saved_msg);

    let mut unrecoverable_msg = MessageCenterStore::open_with_backend(
        &msg_path,
        FaultBackend::new(FaultMode::PartialWriteAndRestoreFail),
    );
    assert!(!unrecoverable_msg.append(msg_row(
        "bad",
        1_900_000_000_400,
        "initial",
        Some("one"),
        &[NotificationChannel::Bubble]
    )));
    let good_msg_backup = fs::read(sidecar_path(&msg_path, ".backup")).unwrap_or_default();
    assert!(!unrecoverable_msg.append(msg_row(
        "retry",
        1_900_000_000_500,
        "initial",
        Some("one"),
        &[NotificationChannel::Bubble]
    )));
    assert!(!MessageCenterStore::open(&msg_path).mark_all_read(1_900_000_030_000));
    assert_eq!(
        fs::read(sidecar_path(&msg_path, ".backup")).unwrap_or_default(),
        good_msg_backup
    );

    // 2. NotificationPolicyStore 0x80070006 fallback & restore protection.
    let policy_path = dir.path().join("notification-policy.json");
    let mut policy_store = NotificationPolicyStore::with_backend(
        &policy_path,
        FaultBackend::new(FaultMode::InvalidHandleOnly),
    );
    let mut p1 = NotificationPolicyPreferences::all_selected();
    p1.set_low_thresholds(&[30, 10]);
    assert!(policy_store.save(&p1).is_ok());
    let mut p2 = p1.clone();
    p2.toggle_column(NotificationChannel::Bubble);
    assert!(policy_store.save(&p2).is_ok());
    let reloaded_p = NotificationPolicyStore::new(&policy_path).load_or_migrate(None);
    assert!(reloaded_p.is_ok());
    if let Ok(loaded) = reloaded_p {
        assert_eq!(loaded.configured_low_thresholds(), vec![30, 10]);
        assert!(
            !loaded
                .rules
                .get(&NotificationCategory::QuotaLow)
                .is_some_and(|s| s.contains(&NotificationChannel::Bubble))
        );
    }

    // 3. QuotaExperienceStore & QuotaWarningStore & BarkDeliveryStore 0x80070006 fallback.
    let exp_path = dir.path().join("experience-state.json");
    let mut exp_store = QuotaExperienceStore::with_backend(
        &exp_path,
        FaultBackend::new(FaultMode::InvalidHandleOnly),
    );
    assert!(exp_store.save(&ExperienceState::new("first")).is_ok());
    assert!(exp_store.save(&ExperienceState::new("second")).is_ok());
    assert_eq!(QuotaExperienceStore::new(&exp_path).load().epoch, "second");
    assert_eq!(
        QuotaExperienceStore::new(sidecar_path(&exp_path, ".backup"))
            .load()
            .epoch,
        "first"
    );

    let warn_path = dir.path().join("warning-state.json");
    let mut warn_store = QuotaWarningStore::with_backend(
        &warn_path,
        FaultBackend::new(FaultMode::InvalidHandleOnly),
    );
    let mut w1 = QuotaWarningState::new();
    w1.epoch = "first".to_owned();
    let mut w2 = QuotaWarningState::new();
    w2.epoch = "second".to_owned();
    assert!(warn_store.save(&w1).is_ok());
    assert!(warn_store.save(&w2).is_ok());
    assert_eq!(QuotaWarningStore::new(&warn_path).load().epoch, "second");
    assert_eq!(
        QuotaWarningStore::new(sidecar_path(&warn_path, ".backup"))
            .load()
            .epoch,
        "first"
    );

    let bark_path = dir.path().join("bark-delivery.json");
    let now = UtcTimestamp::from_secs(1_800_000_000);
    let mut bark = BarkDeliveryStore::open_with_backend(
        &bark_path,
        FaultBackend::new(FaultMode::InvalidHandleOnly),
    );
    let id = BarkEventIdentity::initial("fixture");
    assert!(bark.reserve(id.clone(), now, &BTreeSet::new()));
    bark.mark_accepted(&id, now);
    assert!(!bark.has_persistence_error());
    assert!(!BarkDeliveryStore::open(&bark_path).reserve(id.clone(), now, &BTreeSet::new()));

    let mut failing_bark = BarkDeliveryStore::open_with_backend(
        &bark_path,
        FaultBackend::new(FaultMode::PartialWriteThenRestore),
    );
    assert!(!failing_bark.reserve(BarkEventIdentity::initial("other"), now, &BTreeSet::new()));
    assert!(failing_bark.has_persistence_error());
    assert!(!BarkDeliveryStore::open(&bark_path).reserve(id, now, &BTreeSet::new()));
    assert!(!has_tmp_files(dir.path()));
}

#[test]
fn windows_invalid_handle_update_channel_recovery_marker_and_beta_consent() {
    let dir = TempDir::new("qb-channel-0x80070006");
    let path = dir.path().join("update-channel.json");

    // BetaConsent double-confirmation backed by UpdateChannelStore with 0x80070006 fallback.
    let store =
        UpdateChannelStore::with_backend(&path, FaultBackend::new(FaultMode::InvalidHandleOnly));
    let mut consent = BetaConsent::new(store);
    assert_eq!(consent.enable(|step| step == 1).ok(), Some(false));
    assert!(!UpdateChannelStore::new(&path).load());
    assert_eq!(consent.enable(|_| true).ok(), Some(true));
    assert!(UpdateChannelStore::new(&path).load());
    assert!(consent.finish_disable().is_ok());
    assert!(!UpdateChannelStore::new(&path).load());
    assert!(UpdateChannelStore::new(sidecar_path(&path, ".backup")).load());

    // Non-invalid-handle errors (Access Denied / Sharing Violation) must NOT use fallback.
    let saved = fs::read(&path).unwrap_or_default();
    for hr in [HRESULT_ACCESS_DENIED, HRESULT_SHARING_VIOLATION] {
        let mut other = UpdateChannelStore::with_backend(
            &path,
            FaultBackend::new(FaultMode::OtherMoveError(hr)),
        );
        assert!(other.save(true).is_err());
        assert_eq!(fs::read(&path).unwrap_or_default(), saved);
    }

    // First-save partial write removes partial file so retry can succeed.
    let fresh = dir.path().join("fresh.json");
    let mut first_fail = UpdateChannelStore::with_backend(
        &fresh,
        FaultBackend::new(FaultMode::FirstSavePartialWrite),
    );
    assert!(first_fail.save(true).is_err());
    assert!(!fresh.exists());
    let mut first_ok =
        UpdateChannelStore::with_backend(&fresh, FaultBackend::new(FaultMode::InvalidHandleOnly));
    assert!(first_ok.save(true).is_ok());
    assert!(UpdateChannelStore::new(&fresh).load());

    // Valid-file-after-failed-restore retains .recovery-required marker so restarted store
    // refuses to enable beta or overwrite .backup.
    let marker_path = dir.path().join("valid-failed-restore.json");
    assert!(fs::write(&marker_path, br#"{"schema":1,"betaEnabled":false}"#).is_ok());
    let original = fs::read(&marker_path).unwrap_or_default();
    let mut valid_fail = UpdateChannelStore::with_backend(
        &marker_path,
        FaultBackend::new(FaultMode::ValidWriteThenRestoreFail),
    );
    assert!(valid_fail.save(true).is_err());
    assert!(!valid_fail.load());
    let mut restarted = UpdateChannelStore::with_backend(
        &marker_path,
        FaultBackend::new(FaultMode::InvalidHandleOnly),
    );
    assert!(!restarted.load());
    assert!(restarted.save(true).is_err());
    assert_eq!(
        fs::read(sidecar_path(&marker_path, ".backup")).unwrap_or_default(),
        original
    );
    assert!(sidecar_path(&marker_path, ".recovery-required").exists());

    // Corrupt file quarantined on load under 0x80070006 fallback.
    let corrupt_path = dir.path().join("corrupt.json");
    assert!(fs::write(&corrupt_path, br#"{"schema":1,"betaEnabled":"yes"}"#).is_ok());
    let corrupt_store = UpdateChannelStore::with_backend(
        &corrupt_path,
        FaultBackend::new(FaultMode::InvalidHandleOnly),
    );
    assert!(!corrupt_store.load());
    assert!(!corrupt_path.exists());
    assert!(!has_tmp_files(dir.path()));
}

#[test]
fn cross_platform_legacy_swift_and_windows_json_schemas_load_cleanly() {
    let dir = TempDir::new("qb-legacy-compat");

    // 1. Legacy macOS Swift bark-delivery.json (camelCase + Apple Reference Date float).
    let swift_ts = 1_800_000_000_i64 - APPLE_REFERENCE_EPOCH_SECS;
    let bark_path = dir.path().join("bark-delivery.json");
    let swift_bark_json = format!(
        r#"{{"schema":1,"needsBaseline":false,"receipts":[{{"identity":{{"id":"evt-1","generation":"initial"}},"at":{swift_ts}.0,"accepted":true}}]}}"#
    );
    assert!(fs::write(&bark_path, swift_bark_json).is_ok());
    let mut bark = BarkDeliveryStore::open(&bark_path);
    assert!(!bark.needs_baseline());
    assert!(!bark.reserve(
        BarkEventIdentity::initial("evt-1"),
        UtcTimestamp::from_secs(1_800_000_000),
        &BTreeSet::new()
    ));

    // 2. Legacy Windows preferences.json (PascalCase + numeric NotificationDeliveryMode + RFC 3339).
    let prefs_path = dir.path().join("preferences.json");
    let win_prefs_json = r#"{
        "Schema": 1,
        "Bark": { "Schema": 1, "Enabled": true, "ConfigurationGeneration": "gen-42" },
        "Notifications": { "Schema": 1, "Mode": 2, "PausedUntil": "2026-12-06T12:00:00Z" },
        "Experience": { "Moods": true, "Recovery": false, "Celebration": true, "Bank": true },
        "AutomaticUpdates": true,
        "UpdateReminders": true,
        "FloatingEnabled": false,
        "FloatingBackgroundTransparency": 45.5,
        "ShowsQuotaInformation": false,
        "FloatingX": 120.0,
        "FloatingY": 240.0,
        "DetailHeight": 610.0,
        "Theme": "dark",
        "Language": "zh-TW"
    }"#;
    assert!(fs::write(&prefs_path, win_prefs_json).is_ok());
    let loaded = PreferencesStore::new(&prefs_path).load();
    assert!(loaded.bark.enabled);
    assert_eq!(loaded.bark.configuration_generation, "gen-42");
    assert_eq!(loaded.notifications.mode, NotificationDeliveryMode::Both);
    assert!(loaded.notifications.paused_until.is_some());
    assert!(!loaded.experience.recovery);
    assert!(!loaded.floating_enabled);
    assert!((loaded.floating_background_transparency - 45.5).abs() < f64::EPSILON);
    assert_eq!(loaded.theme, "dark");
    assert_eq!(loaded.language, "zh-TW");

    // 3. Policy migration preserves legacy preferences once without overwriting on second load.
    let policy_path = dir.path().join("notification-policy.json");
    let mut policy_store = NotificationPolicyStore::new(&policy_path);
    let legacy = LegacyNotificationPreferences {
        mode: NotificationDeliveryMode::Both,
        recovery: true,
        celebration: false,
        bank: true,
        updates_reminders: true,
        bark_enabled: true,
        paused_until: None,
    };
    let first = policy_store.load_or_migrate(Some(legacy));
    assert!(first.is_ok());
    let second = policy_store.load_or_migrate(Some(LegacyNotificationPreferences {
        mode: NotificationDeliveryMode::Off,
        recovery: false,
        celebration: false,
        bank: false,
        updates_reminders: false,
        bark_enabled: false,
        paused_until: None,
    }));
    assert_eq!(first.ok(), second.ok());
}

#[test]
fn single_instance_lock_enforces_exclusivity_until_drop() {
    let dir = TempDir::new("qb-lock");
    let lock_path = dir.path().join("instance.lock");
    let first = SingleInstanceLock::acquire(&lock_path);
    assert!(first.is_ok());
    let second = SingleInstanceLock::acquire(&lock_path);
    assert!(second.is_err());
    drop(first);
    let third = SingleInstanceLock::acquire(&lock_path);
    assert!(third.is_ok());
}

struct MockTransport {
    payload: Vec<u8>,
    calls: usize,
}

impl DownloadTransport for MockTransport {
    fn download(
        &mut self,
        _asset: &UpdateAsset,
        destination: &Path,
        on_progress: &mut dyn FnMut(u64),
    ) -> StoreResult<()> {
        self.calls += 1;
        fs::write(destination, &self.payload)?;
        on_progress(u64::try_from(self.payload.len()).unwrap_or(0));
        Ok(())
    }
}

#[test]
fn update_download_cache_verifies_imports_legacy_and_enforces_lock_and_space() {
    let dir = TempDir::new("qb-dl-cache");
    let payload = b"QuotaBar-test-release-archive-payload".to_vec();
    let sample_file = dir.path().join("sample.bin");
    assert!(fs::write(&sample_file, &payload).is_ok());
    let digest = sha256_file(&sample_file).unwrap_or_default();
    let asset = UpdateAsset {
        name: "QuotaBar-2.0.0-windows-x64.zip".to_owned(),
        url: "https://github.com/JaceHwang/QuotaBar/releases/download/v2.0.0/QuotaBar-2.0.0-windows-x64.zip".to_owned(),
        size: u64::try_from(payload.len()).unwrap_or(0),
        sha256: digest,
    };

    let cache = UpdateDownloadCache::open(dir.path());
    assert!(cache.is_ok());
    if let Ok(cache) = cache {
        // Exclusive lock prevents concurrent open.
        assert!(UpdateDownloadCache::open(dir.path()).is_err());

        // Insufficient disk space fails before transport runs.
        let mut transport = MockTransport {
            payload: payload.clone(),
            calls: 0,
        };
        let low_space = cache.get(
            &asset,
            &mut transport,
            |_| Ok(DOWNLOAD_SPACE_HEADROOM_BYTES - 1),
            |_| {},
        );
        assert!(low_space.is_err());
        assert_eq!(transport.calls, 0);

        // Fresh download succeeds and caches by SHA-256.
        let mut reported = Vec::new();
        let downloaded = cache.get(
            &asset,
            &mut transport,
            |_| Ok(DOWNLOAD_SPACE_HEADROOM_BYTES * 4),
            |p| reported.push(p),
        );
        assert!(downloaded.is_ok());
        assert_eq!(transport.calls, 1);
        assert_eq!(reported.last().copied(), Some(asset.size));

        // Second request hits verified cache without invoking transport.
        let cached = cache.get(&asset, &mut transport, |_| Ok(0), |_| {});
        assert!(cached.is_ok());
        assert_eq!(transport.calls, 1);

        // Legacy GUID directory import reuses verified file when cache entry is absent.
        if let Ok(cached_path) = cached {
            let legacy_dir = dir.path().join("12345678-1234-1234-1234-123456789abc");
            assert!(fs::create_dir_all(&legacy_dir).is_ok());
            assert!(fs::write(legacy_dir.join(&asset.name), &payload).is_ok());
            assert!(fs::remove_file(&cached_path).is_ok());

            let imported = cache.get(&asset, &mut transport, |_| Ok(0), |_| {});
            assert!(imported.is_ok());
            assert_eq!(transport.calls, 1);
        }
    }
}
