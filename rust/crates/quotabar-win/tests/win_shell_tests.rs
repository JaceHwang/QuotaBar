//! Comprehensive cross-platform integration tests for `quotabar-win`.
//!
//! Runs on both macOS and Windows, covering backward-compatible paths, CLI & update health
//! handshakes, dirty-diffing zero-repaint guarantees, floating/detail/bubble state machines,
//! trilingual 5-page settings, Bark Credential Manager flows, 2-step Beta consent, and
//! 10,000-record Message Center operations.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use quotabar_model::{
    AccountIdentity, AllowanceSnapshot, CodexDisplayLanguage, Point, QuotaLocalization,
    QuotaWindowSnapshot, RefreshPhase, TimeZoneOffset, UtcTimestamp, WorkArea,
};
use quotabar_policy::{
    BarkResponse, MessageCenterKey, MessageCenterRecord, NotificationCategory, NotificationChannel,
};
use quotabar_runtime::RuntimeEvent;
use quotabar_store::{MessageCenterStore, unique_token};
use quotabar_updater::transaction::{UpdateInstallJob, UpdateLocations};
use quotabar_updater::trusted::{TrustedUpdateRelease, UpdateAsset};
use quotabar_updater::version::new_unique_id;
use quotabar_win::coordinator::AppCoordinator;
use quotabar_win::health::{
    CliMode, UpdateHealthRequest, acknowledge_update_health, format_shutdown_diagnostic,
    format_standalone_diagnostic, now_utc, parse_cli_args, wait_for_helper_readiness,
};
use quotabar_win::notifications::BarkPushTransport;
use quotabar_win::paths::{
    BARK_CREDENTIAL_TARGET, BARK_CREDENTIAL_USER, InstalledVersionInfo, RUN_REGISTRY_SUBKEY,
    RUN_REGISTRY_VALUE, SHOW_SETTINGS_EVENT_NAME, SHUTDOWN_EVENT_NAME, SINGLE_INSTANCE_MUTEX,
    WindowsAppPaths,
};
use quotabar_win::secrets::{BarkSecretState, BarkSecretStore, InMemoryBarkSecretStore};
use quotabar_win::view_model::{
    AppCommand, RgbColor, SettingsPage, ShellEffect, build_floating_rows, clamped_span,
    scaled_top_level_bounds,
};
use quotabar_win::{SHELL_NAME, bark_credential_target, wired_contract_summary};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("{prefix}-{}", unique_token()));
        let _ = fs::create_dir_all(&path);
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct MockBarkTransport {
    calls: AtomicUsize,
    response: BarkResponse,
}

impl MockBarkTransport {
    fn accepting() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            response: BarkResponse::Accepted,
        }
    }
}

impl BarkPushTransport for MockBarkTransport {
    fn send(&self, _payload: &[u8]) -> BarkResponse {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.response
    }
}

fn sample_quota(primary_used: f64, secondary_used: f64, now: UtcTimestamp) -> AllowanceSnapshot {
    #[allow(clippy::cast_possible_truncation)]
    let p_rem = (100.0 - primary_used).round() as i32;
    #[allow(clippy::cast_possible_truncation)]
    let s_rem = (100.0 - secondary_used).round() as i32;
    AllowanceSnapshot {
        plan_type: Some("Plus".to_owned()),
        primary: QuotaWindowSnapshot {
            used_percent: primary_used,
            remaining_percent: p_rem,
            window_duration_mins: Some(300),
            resets_at: now.add_secs(7200),
        },
        secondary: Some(QuotaWindowSnapshot {
            used_percent: secondary_used,
            remaining_percent: s_rem,
            window_duration_mins: Some(10_080),
            resets_at: now.add_secs(259_200),
        }),
        credits: None,
        bank: None,
        received_at: now,
    }
}

fn make_coordinator(
    tmp: &TempDir,
    secrets: Arc<InMemoryBarkSecretStore>,
    transport: Arc<MockBarkTransport>,
    now: UtcTimestamp,
) -> AppCoordinator {
    let app_dir = tmp.path.join("Programs").join("QuotaBar");
    let _ = fs::create_dir_all(&app_dir);
    let paths = WindowsAppPaths::from_roots(&tmp.path, &app_dir);
    AppCoordinator::new(
        paths,
        "1.7.0",
        "10.0.22631".to_owned(),
        "en-US".to_owned(),
        TimeZoneOffset::UTC,
        false,
        false,
        secrets,
        transport,
        now,
    )
}

#[test]
fn frozen_windows_compatibility_contracts_are_preserved() {
    assert_eq!(SHELL_NAME, "quotabar-win");
    assert_eq!(bark_credential_target(), "QuotaBar/Bark/DeviceKey");
    assert_eq!(BARK_CREDENTIAL_TARGET, "QuotaBar/Bark/DeviceKey");
    assert_eq!(BARK_CREDENTIAL_USER, "QuotaBar");
    assert_eq!(
        RUN_REGISTRY_SUBKEY,
        r"Software\Microsoft\Windows\CurrentVersion\Run"
    );
    assert_eq!(RUN_REGISTRY_VALUE, "QuotaBar");
    assert_eq!(SINGLE_INSTANCE_MUTEX, r"Local\QuotaBar.Standalone");
    assert_eq!(SHUTDOWN_EVENT_NAME, r"Local\QuotaBar.Shutdown");
    assert_eq!(SHOW_SETTINGS_EVENT_NAME, r"Local\QuotaBar.ShowSettings");
    assert_eq!(
        wired_contract_summary(),
        ("CodexUsageSidebar", &["app-server", "--stdio"][..], 1, true)
    );

    let tmp = TempDir::new("qb-win-paths");
    let paths = WindowsAppPaths::from_roots(&tmp.path, tmp.path.join("Programs/QuotaBar"));
    assert!(paths.data_root.ends_with("QuotaBar"));
    assert!(paths.bark_deliveries().ends_with("bark-deliveries.json"));
    assert!(paths.updates_state().ends_with("updates.json"));
    assert!(paths.codex_home().ends_with("CodexHome"));
    assert!(paths.standalone_state().ends_with("standalone-state.txt"));
    assert!(paths.shutdown_state().ends_with("shutdown-state.txt"));
    assert!(paths.is_standard_install());

    let diag =
        format_standalone_diagnostic(1234, RefreshPhase::NeedsLogin, false, true, true, false);
    assert!(diag.contains("pid=1234"));
    assert!(diag.contains("phase=NeedsLogin"));
    assert!(diag.contains("host_ui=false"));
    assert_eq!(
        format_shutdown_diagnostic(1234, "runtime-disposed"),
        "pid=1234 stage=runtime-disposed\n"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn cli_parsing_health_acknowledgement_and_helper_readiness_match_contract() {
    assert_eq!(parse_cli_args(["--quit"]), CliMode::Quit);
    assert_eq!(
        parse_cli_args(["--update-health", "/tmp/job", "abc"]),
        CliMode::Run {
            update_health: Some(UpdateHealthRequest {
                job_dir: PathBuf::from("/tmp/job"),
                nonce: "abc".to_owned(),
            })
        }
    );
    assert_eq!(
        parse_cli_args::<[&str; 0], &str>([]),
        CliMode::Run {
            update_health: None
        }
    );

    let tmp = TempDir::new("qb-win-health");
    let locations = UpdateLocations::from_local_app_data(&tmp.path);
    let job_id = new_unique_id();
    let job_dir = locations.cache.join(&job_id);
    assert!(fs::create_dir_all(&job_dir).is_ok());

    let nonce = "a".repeat(64);
    let job = UpdateInstallJob {
        schema: 1,
        operation_id: job_id,
        target: locations.target.to_string_lossy().into_owned(),
        parent_pid: 4242,
        nonce: nonce.clone(),
        expires_at: now_utc().add_secs(300).to_rfc3339(),
        release: TrustedUpdateRelease {
            version: "1.8.0".to_owned(),
            platform: "windows-x64".to_owned(),
            source_commit: "b".repeat(40),
            package: UpdateAsset {
                name: "archive.zip".to_owned(),
                url: "https://github.com/JaceHwang/QuotaBar/releases/download/v1.8.0/archive.zip"
                    .to_owned(),
                size: 100,
                sha256: "c".repeat(64),
            },
            provenance: UpdateAsset {
                name: "proof.json".to_owned(),
                url: "https://github.com/JaceHwang/QuotaBar/releases/download/v1.8.0/proof.json"
                    .to_owned(),
                size: 100,
                sha256: "d".repeat(64),
            },
        },
    };
    assert!(job.write(&job_dir).is_ok());
    let req = UpdateHealthRequest {
        job_dir: job_dir.clone(),
        nonce: nonce.clone(),
    };
    let expected_exe = locations.target.join("QuotaBar.exe");

    // Missing `consumed` file must reject.
    assert!(acknowledge_update_health(&req, &expected_exe, &locations, now_utc()).is_err());
    assert!(fs::write(job_dir.join("consumed"), b"").is_ok());

    // Wrong executable path must reject.
    assert!(
        acknowledge_update_health(
            &req,
            &tmp.path.join("Other/QuotaBar.exe"),
            &locations,
            now_utc()
        )
        .is_err()
    );

    // Valid acknowledgement must write `health.json`.
    assert!(acknowledge_update_health(&req, &expected_exe, &locations, now_utc()).is_ok());
    assert!(job.has_receipt("health", &job_dir));

    // Helper readiness wait: immediate ready, early exit, cancel, timeout.
    assert!(
        wait_for_helper_readiness(
            || true,
            || false,
            || false,
            Duration::from_secs(1),
            Duration::from_millis(5)
        )
        .is_ok()
    );
    assert!(
        wait_for_helper_readiness(
            || false,
            || true,
            || false,
            Duration::from_secs(1),
            Duration::from_millis(5)
        )
        .is_err()
    );
    assert!(
        wait_for_helper_readiness(
            || false,
            || false,
            || true,
            Duration::from_secs(1),
            Duration::from_millis(5)
        )
        .is_err()
    );
    assert!(
        wait_for_helper_readiness(
            || false,
            || false,
            || false,
            Duration::from_millis(15),
            Duration::from_millis(5)
        )
        .is_err()
    );
}

#[test]
fn dirty_diffing_emits_zero_redundant_repaints_when_idle() {
    let tmp = TempDir::new("qb-win-dirty");
    let now = UtcTimestamp::from_millis(1_760_000_000_000);
    let secrets = Arc::new(InMemoryBarkSecretStore::new());
    let transport = Arc::new(MockBarkTransport::accepting());
    let mut coord = make_coordinator(&tmp, secrets, transport, now);

    let initial = coord.start(now);
    assert!(
        initial
            .iter()
            .any(|e| matches!(e, ShellEffect::RenderFloating(_)))
    );
    assert!(
        initial
            .iter()
            .any(|e| matches!(e, ShellEffect::RenderTray(_)))
    );

    // Next tick with identical state must emit ZERO floating/tray/detail redraw effects!
    let idle_tick = coord.tick(now.add_secs(1));
    assert!(
        !idle_tick
            .iter()
            .any(|e| matches!(e, ShellEffect::RenderFloating(_))),
        "unexpected redundant floating redraw on idle tick"
    );
    assert!(
        !idle_tick
            .iter()
            .any(|e| matches!(e, ShellEffect::RenderTray(_))),
        "unexpected redundant tray update on idle tick"
    );
    assert!(
        !idle_tick
            .iter()
            .any(|e| matches!(e, ShellEffect::RenderDetail(_))),
        "unexpected redundant detail redraw on idle tick"
    );
}

#[test]
fn active_bubble_stays_visible_without_acknowledgment() {
    use quotabar_win::notifications::NotificationEffect;

    let tmp = TempDir::new("qb-win-persistent-bubble");
    let now = UtcTimestamp::from_millis(1_760_000_000_000);
    let mut coord = make_coordinator(
        &tmp,
        Arc::new(InMemoryBarkSecretStore::new()),
        Arc::new(MockBarkTransport::accepting()),
        now,
    );
    let hub = &mut coord.notifications;
    hub.update_environment(true, now);
    let (shown, _) = hub.preview_bubble("Preview".to_owned(), "Body".to_owned(), now);
    assert!(shown);
    let id = hub.active_bubble_id().map(str::to_owned);
    assert_ne!(id, None);
    hub.set_interacting(true, now.add_secs(1));
    hub.set_interacting(false, now.add_secs(2));
    let effects = hub.tick(now.add_secs(11));
    assert_eq!(hub.active_bubble_id(), id.as_deref());
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, NotificationEffect::HideBubble))
    );
}

#[test]
fn celebration_expires_after_two_seconds() {
    let tmp = TempDir::new("qb-win-celebration");
    let now = UtcTimestamp::from_millis(1_760_000_000_000);
    let mut coord = make_coordinator(
        &tmp,
        Arc::new(InMemoryBarkSecretStore::new()),
        Arc::new(MockBarkTransport::accepting()),
        now,
    );
    coord.handle_command(AppCommand::SetFloatingEnabled(true), now);
    coord.handle_runtime_event(
        RuntimeEvent::Quota {
            snapshot: sample_quota(25.0, 40.0, now),
        },
        now,
    );
    let preview = coord.handle_command(AppCommand::PreviewCelebration, now);
    assert!(
        preview.iter().any(
            |effect| matches!(effect, ShellEffect::RenderFloating(state) if state.celebrating)
        )
    );
    assert!(
        !coord.tick(now.add_secs(1)).iter().any(
            |effect| matches!(effect, ShellEffect::RenderFloating(state) if !state.celebrating)
        )
    );
    assert!(
        coord.tick(now.add_secs(2)).iter().any(
            |effect| matches!(effect, ShellEffect::RenderFloating(state) if !state.celebrating)
        )
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn floating_detail_trilingual_and_five_settings_pages_work_end_to_end() {
    let tmp = TempDir::new("qb-win-e2e");
    let now = UtcTimestamp::from_millis(1_760_000_000_000);
    let secrets = Arc::new(InMemoryBarkSecretStore::new());
    let transport = Arc::new(MockBarkTransport::accepting());
    let mut coord = make_coordinator(&tmp, Arc::clone(&secrets), Arc::clone(&transport), now);
    let _ = coord.start(now);

    // Feed quota + account events from runtime.
    let quota = sample_quota(25.0, 40.0, now);
    let _ = coord.handle_runtime_event(
        RuntimeEvent::Identity {
            identity: AccountIdentity {
                email: Some("dev@example.com".to_owned()),
                display_name: Some("QuotaDev".to_owned()),
                avatar_url: None,
            },
        },
        now,
    );
    let quota_effects = coord.handle_runtime_event(RuntimeEvent::Quota { snapshot: quota }, now);
    assert!(quota_effects.iter().any(|e| {
        matches!(
            e,
            ShellEffect::RenderFloating(f) if f.rows.len() == 2 && f.rows[0].percent_text == "75%"
        )
    }));

    // Floating hover opens detail card; outside click dismisses when unlocked; lock keeps it open.
    let hover_effects = coord.handle_command(AppCommand::FloatingHover(true), now);
    assert!(
        hover_effects
            .iter()
            .any(|e| matches!(e, ShellEffect::RenderDetail(d) if d.visible))
    );
    let _ = coord.handle_command(AppCommand::ToggleDetailLock, now);
    let locked_outside = coord.handle_command(
        AppCommand::OutsideClick {
            inside_app_surface: false,
        },
        now,
    );
    assert!(
        !locked_outside
            .iter()
            .any(|e| matches!(e, ShellEffect::RenderDetail(d) if !d.visible))
    );

    // Drag floating bar persists coordinates.
    let _ = coord.handle_command(AppCommand::FloatingDragStart, now);
    let _ = coord.handle_command(AppCommand::FloatingDragEnd(Point::new(320.0, 88.0)), now);
    assert_eq!(coord.preferences().floating_x, Some(320.0));
    assert_eq!(coord.preferences().floating_y, Some(88.0));

    // Trilingual switch: zh-CN -> zh-TW -> en.
    let zh_effects = coord.handle_command(AppCommand::SetLanguage("zh-CN".to_owned()), now);
    assert!(zh_effects.iter().any(|e| {
        matches!(e, ShellEffect::RenderTray(t) if t.menu.quit == "退出" && t.menu.settings == "设置…")
    }));
    let tw_effects = coord.handle_command(AppCommand::SetLanguage("zh-TW".to_owned()), now);
    assert!(tw_effects.iter().any(|e| {
        matches!(e, ShellEffect::RenderTray(t) if t.menu.quit == "結束" && t.menu.settings == "設定…")
    }));
    assert_eq!(
        SettingsPage::About.label(&QuotaLocalization::new(
            CodexDisplayLanguage::TraditionalChinese
        )),
        "關於應用"
    );

    // Page 3: Reminders matrix + dynamic thresholds + bubble pause.
    let _ = coord.handle_command(AppCommand::SelectSettingsPage(SettingsPage::Reminders), now);
    let _ = coord.handle_command(AppCommand::SetLowThresholds(vec![15, 30]), now);
    let _ = coord.handle_command(AppCommand::SetBankHours(vec![48, 12]), now);
    let _ = coord.handle_command(AppCommand::ToggleBubblePause, now);
    let vm_rem = coord.settings_view_model(now);
    assert_eq!(vm_rem.low_thresholds, vec![30, 15]);
    assert_eq!(vm_rem.bank_hours, vec![48, 12]);
    assert!(vm_rem.bubbles_paused);

    // Page 4: Bark Device Key save/enable/test/clear.
    let _ = coord.handle_command(AppCommand::SelectSettingsPage(SettingsPage::Mobile), now);
    let _ = coord.handle_command(
        AppCommand::SaveBarkKey("validDeviceKey123456".to_owned()),
        now,
    );
    assert_eq!(
        secrets.read(),
        BarkSecretState::Available("validDeviceKey123456".to_owned())
    );
    let _ = coord.handle_command(
        AppCommand::SetNotificationChannel {
            channel: NotificationChannel::Mobile,
            enabled: true,
        },
        now,
    );
    let vm_bark = coord.settings_view_model(now);
    assert!(vm_bark.bark_has_key);
    assert!(vm_bark.bark_enabled);
    let _ = coord.handle_command(AppCommand::SendBarkTestPush, now);
    // Wait briefly for the spawned mock transport thread to complete.
    std::thread::sleep(Duration::from_millis(40));
    let _ = coord.tick(now.add_secs(2));
    assert_eq!(transport.calls.load(Ordering::SeqCst), 1);

    let _ = coord.handle_command(AppCommand::ClearBarkKey, now);
    assert_eq!(secrets.read(), BarkSecretState::Missing);
    assert!(!coord.settings_view_model(now).bark_enabled);

    // Page 5: Beta 2-step confirmation (reject step 2 -> stays disabled; confirm both -> enabled).
    let _ = coord.handle_command(AppCommand::SelectSettingsPage(SettingsPage::About), now);
    let _ = coord.handle_command(
        AppCommand::SetBetaEnabled {
            enabled: true,
            confirmed_step1: true,
            confirmed_step2: false,
        },
        now,
    );
    assert!(!coord.settings_view_model(now).beta_enabled);
    let _ = coord.handle_command(
        AppCommand::SetBetaEnabled {
            enabled: true,
            confirmed_step1: true,
            confirmed_step2: true,
        },
        now,
    );
    assert!(coord.settings_view_model(now).beta_enabled);
    let _ = coord.handle_command(
        AppCommand::SetBetaEnabled {
            enabled: false,
            confirmed_step1: false,
            confirmed_step2: false,
        },
        now,
    );
    assert!(!coord.settings_view_model(now).beta_enabled);

    // Color scale smoke check.
    let green = RgbColor::for_remaining_percent(95);
    let red = RgbColor::for_remaining_percent(5);
    assert!(green.g > green.r);
    assert!(red.r > red.g);
}

#[test]
fn message_center_handles_ten_thousand_records_and_delete_clear_cleanly() {
    let tmp = TempDir::new("qb-win-10k-msg");
    let store_path = tmp.path.join("message-center.json");
    let mut store = MessageCenterStore::open(&store_path);

    let mut rows = Vec::with_capacity(10_000);
    for idx in 0..10_000_i64 {
        rows.push(MessageCenterRecord {
            key: MessageCenterKey::new(format!("msg-{idx}"), "initial", Some("epoch-1".to_owned())),
            category: NotificationCategory::QuotaRecovered,
            title: format!("Quota restored #{idx}"),
            body: "5h 80% · 7d 65%".to_owned(),
            created_at_milliseconds: 1_760_000_000_000 + idx * 1000,
            read_at_milliseconds: None,
            channels: [NotificationChannel::Bubble].into_iter().collect(),
        });
    }
    assert!(store.append_many(&rows));
    assert_eq!(store.records().len(), 10_000);
    assert_eq!(store.unread_count(), 10_000);

    // Mark newest record read, delete second record, clear read -> 9,998 unread remain.
    let first_key = store.records()[0].key.clone();
    let second_key = store.records()[1].key.clone();
    assert!(store.mark_read(&first_key, 1_760_099_999_000));
    assert_eq!(store.unread_count(), 9_999);
    assert!(store.delete(&second_key));
    assert_eq!(store.records().len(), 9_999);
    assert!(store.clear_read());
    assert_eq!(store.records().len(), 9_998);
    assert_eq!(store.unread_count(), 9_998);

    // Reload from disk verifies persistence integrity.
    let reloaded = MessageCenterStore::open(&store_path);
    assert_eq!(reloaded.records().len(), 9_998);
    assert_eq!(reloaded.unread_count(), 9_998);
}

#[test]
fn installed_version_resolution_handles_release_and_candidate_provenance() {
    let tmp = TempDir::new("qb-win-ver");
    let app_dir = tmp.path.join("Programs/QuotaBar");
    assert!(fs::create_dir_all(&app_dir).is_ok());
    let paths = WindowsAppPaths::from_roots(&tmp.path, &app_dir);

    assert!(
        fs::write(
            app_dir.join("package.json"),
            r#"{"schema":1,"product":"QuotaBar","platform":"windows-x64","version":"1.7.0-beta.1","runtimeVersion":"0.144.1","files":{}}"#
        )
        .is_ok()
    );
    assert!(
        fs::write(
            app_dir.join("PROVENANCE.json"),
            format!(
                r#"{{"kind":"release","workingTreeDirty":false,"sourceCommit":"{}","version":"1.7.0-beta.1","releaseTag":"v1.7.0-beta.1","updateProtocol":1}}"#,
                "a".repeat(40)
            )
        )
        .is_ok()
    );
    let resolved = InstalledVersionInfo::resolve(&paths, "1.7.0");
    assert_eq!(resolved.version, "1.7.0-beta.1");
    assert!(resolved.is_beta());
    assert!(!resolved.is_development_candidate);
    let copy = QuotaLocalization::new(CodexDisplayLanguage::SimplifiedChinese);
    assert_eq!(resolved.display_version(&copy), "1.7.0-beta.1 (内测版)");
}

#[test]
fn build_floating_rows_formats_future_reset_countdowns() {
    let now = UtcTimestamp::from_secs(1_760_000_000.0);
    let quota = sample_quota(30.0, 44.0, now);
    let zh = QuotaLocalization::new(CodexDisplayLanguage::SimplifiedChinese);
    let rows_zh = build_floating_rows(&quota, now, CodexDisplayLanguage::SimplifiedChinese, &zh);
    assert_eq!(rows_zh.len(), 2);
    assert_eq!(rows_zh[0].reset_text, "· 0天2小时");
    assert_eq!(rows_zh[1].reset_text, "· 3天0小时");

    let en = QuotaLocalization::new(CodexDisplayLanguage::English);
    let rows_en = build_floating_rows(&quota, now, CodexDisplayLanguage::English, &en);
    assert_eq!(rows_en[0].reset_text, "· 0d 2h");
    assert_eq!(rows_en[1].reset_text, "· 3d 0h");
}

#[test]
fn clamped_span_never_panics_when_min_exceeds_max() {
    assert_eq!(clamped_span(240, 216, 173), 173);
    assert_eq!(clamped_span(120, 216, 173), 173);
    assert_eq!(clamped_span(50, 216, 0), 1);
    assert_eq!(clamped_span(50, 216, -12), 1);
    assert_eq!(clamped_span(140, 108, 300), 140);
    assert_eq!(clamped_span(80, 108, 300), 108);
    assert_eq!(clamped_span(400, 108, 300), 300);
}

#[test]
fn scaled_top_level_bounds_scales_for_hidpi_and_fits_work_area() {
    // 100% DPI desktop (1920x1040): keeps 1100x780 and centers it.
    let (x1, y1, w1, h1) =
        scaled_top_level_bounds(WorkArea::new(0.0, 0.0, 1920.0, 1040.0), 1100.0, 780.0, 1.0);
    assert_eq!((w1, h1), (1100, 780));
    assert_eq!((x1, y1), (410, 130));

    // 200% DPI desktop (3000x1904): scales 1100x780 to 2200x1560 and centers it.
    let (x2, y2, w2, h2) =
        scaled_top_level_bounds(WorkArea::new(0.0, 0.0, 3000.0, 1904.0), 1100.0, 780.0, 2.0);
    assert_eq!((w2, h2), (2200, 1560));
    assert_eq!((x2, y2), (400, 172));

    // Compact 150% DPI display (1920x1008): height clamps inside work-area margin.
    let (x3, y3, w3, h3) =
        scaled_top_level_bounds(WorkArea::new(0.0, 0.0, 1920.0, 1008.0), 1100.0, 780.0, 1.5);
    assert_eq!((w3, h3), (1650, 936));
    assert_eq!((x3, y3), (135, 36));
}

#[cfg(windows)]
#[test]
fn windows_boundary_module_is_reachable_on_windows() {
    assert_eq!(
        quotabar_win::win32::shell_status(),
        "quotabar-win native Win32 shell"
    );
}
