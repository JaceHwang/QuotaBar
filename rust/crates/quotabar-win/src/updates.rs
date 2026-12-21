//! Software update feed checking, Beta consent management, and in-app update download/handoff
//! controller built directly on `quotabar-policy`, `quotabar-store`, `quotabar-runtime`, and
//! `quotabar-updater`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use quotabar_model::{ProductVersion, QuotaLocalization, UtcTimestamp, product_links};
use quotabar_policy::{BetaConsent, UpdateFeedSelection, UpdateRelease, UpdateReminderPolicy};
use quotabar_runtime::{RestrictedHttpClient, RestrictedUpdateTransport};
use quotabar_store::{UpdateChannelStore, UpdateDownloadCache, sha256_file};
use quotabar_updater::package::{is_link_or_reparse_point, sha256_bytes};
use quotabar_updater::staging::{DownloadedUpdate, verify_package};
use quotabar_updater::transaction::{UpdateInstallJob, UpdateOutcomePhase};
use quotabar_updater::trusted::{
    TrustedUpdateRelease as UpdaterTrustedRelease, UpdateAsset as UpdaterAsset,
};
use quotabar_updater::version::{UtcTimestamp as UpdaterTimestamp, new_unique_id};
use serde::{Deserialize, Serialize};

use crate::health::{default_helper_ready_timeout, now_utc, wait_for_helper_readiness};
use crate::paths::{InstalledVersionInfo, WindowsAppPaths};

/// Lifecycle phase of an in-app software update operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateOperationPhase {
    /// No update operation in progress.
    Idle,
    /// Resolving release metadata and assets from GitHub API.
    Resolving,
    /// Downloading release ZIP + provenance with Range resume.
    Downloading,
    /// Verifying SHA-256 digests, package manifest, and binary version identity.
    Verifying,
    /// Copying current setup helper and waiting up to 120s for `ready.json`.
    Preparing,
    /// Writing `handoff.json` and requesting graceful app shutdown.
    HandingOff,
    /// Previous in-app update completed successfully.
    Succeeded,
    /// Previous in-app update failed health checks and rolled back cleanly.
    RolledBack,
    /// User cancelled the in-progress download.
    Cancelled,
    /// Update failed; current version remains installed.
    Failed,
}

impl UpdateOperationPhase {
    /// Returns true if an active update operation is in progress.
    #[must_use]
    pub const fn is_busy(self) -> bool {
        matches!(
            self,
            Self::Resolving
                | Self::Downloading
                | Self::Verifying
                | Self::Preparing
                | Self::HandingOff
        )
    }

    /// Returns true if the user may cancel the current update phase.
    #[must_use]
    pub const fn can_cancel(self) -> bool {
        matches!(
            self,
            Self::Resolving | Self::Downloading | Self::Verifying | Self::Preparing
        )
    }
}

/// Progress snapshot for an in-app update operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateProgress {
    /// Current phase.
    pub phase: UpdateOperationPhase,
    /// Downloaded bytes so far.
    pub received_bytes: u64,
    /// Expected total bytes.
    pub total_bytes: u64,
    /// Target version string for the active operation.
    pub target_version: Option<String>,
}

impl Default for UpdateProgress {
    fn default() -> Self {
        Self {
            phase: UpdateOperationPhase::Idle,
            received_bytes: 0,
            total_bytes: 0,
            target_version: None,
        }
    }
}

/// Localized status triple `(en, zh-CN, zh-TW)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalizedStatus {
    /// English status message.
    pub en: &'static str,
    /// Simplified Chinese status message.
    pub zh: &'static str,
    /// Traditional Chinese status message.
    pub tw: &'static str,
}

impl LocalizedStatus {
    /// Resolves the localized text for `copy`.
    #[must_use]
    pub const fn resolve(self, copy: &QuotaLocalization) -> &'static str {
        copy.text(self.en, self.zh, self.tw)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedUpdateState {
    #[serde(rename = "LastSuccess", alias = "lastSuccess", default)]
    last_success: Option<UtcTimestamp>,
    #[serde(rename = "Policy", alias = "policy", default)]
    policy: UpdateReminderPolicy,
}

enum FeedCheckEvent {
    Completed {
        generation: u64,
        etag: Option<String>,
        raw_body: Vec<u8>,
        selection: UpdateFeedSelection,
        completed_at: UtcTimestamp,
    },
    Failed {
        generation: u64,
        completed_at: UtcTimestamp,
    },
}

enum InstallWorkerEvent {
    Progress {
        phase: UpdateOperationPhase,
        received: u64,
        total: u64,
    },
    ReadyForHandoff {
        helper: Child,
        job: Box<UpdateInstallJob>,
        job_dir: PathBuf,
        is_beta: bool,
    },
    Cancelled,
    Failed,
}

/// Update reminder metadata returned by [`UpdateController::poll`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingUpdateReminder {
    /// Available version string.
    pub version: String,
    /// Optional release summary text.
    pub summary: Option<String>,
    /// Reminder generation string (`"initial"` or `"snooze:<ms>"`).
    pub generation: String,
}

/// Aggregated result from polling background feed check and install worker threads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdatePollResult {
    /// Whether update state changed and settings UI should refresh.
    pub state_changed: bool,
    /// Whether `handoff.json` was written and the application should quit for replacement.
    pub should_quit_for_handoff: bool,
    /// Optional reminder notification to enqueue.
    pub reminder: Option<PendingUpdateReminder>,
}

/// Manages update feed checks, Beta consent, reminder policy, and in-app helper handoff.
pub struct UpdateController {
    paths: WindowsAppPaths,
    installed: InstalledVersionInfo,
    os_version: String,
    beta: BetaConsent<UpdateChannelStore>,
    state: PersistedUpdateState,
    available: Option<UpdateRelease>,
    status_message: Option<LocalizedStatus>,
    beta_error: Option<LocalizedStatus>,
    checking: bool,
    channel_generation: u64,
    next_check_at: UtcTimestamp,
    last_manual_check_at: Option<UtcTimestamp>,
    failures: u32,
    etag: Option<String>,
    cached_body: Option<Vec<u8>>,
    pending_reminder_version: Option<String>,
    retry_reminder_at: Option<UtcTimestamp>,
    progress: UpdateProgress,
    cancel_flag: Option<Arc<AtomicBool>>,
    feed_tx: mpsc::Sender<FeedCheckEvent>,
    feed_rx: mpsc::Receiver<FeedCheckEvent>,
    install_tx: mpsc::Sender<InstallWorkerEvent>,
    install_rx: mpsc::Receiver<InstallWorkerEvent>,
}

impl UpdateController {
    /// Initializes the update controller, loading `update-channel.json`, `updates.json`, and
    /// consuming any pending startup outcome receipt from a completed in-app update.
    #[must_use]
    pub fn new(
        paths: WindowsAppPaths,
        embedded_numeric: &str,
        os_version: String,
        now: UtcTimestamp,
    ) -> Self {
        let installed = InstalledVersionInfo::resolve(&paths, embedded_numeric);
        let beta = BetaConsent::new(UpdateChannelStore::new(paths.update_channel()));
        let state = fs::read_to_string(paths.updates_state())
            .ok()
            .and_then(|raw| serde_json::from_str::<PersistedUpdateState>(&raw).ok())
            .unwrap_or_default();

        let mut progress = UpdateProgress::default();
        if paths.is_standard_install()
            && let Some(outcome) = UpdateInstallJob::consume_result(
                &paths.updates_cache(),
                &paths.install_target,
                UpdaterTimestamp::now(),
            )
        {
            progress.phase = match outcome {
                UpdateOutcomePhase::Succeeded => UpdateOperationPhase::Succeeded,
                UpdateOutcomePhase::RolledBack => UpdateOperationPhase::RolledBack,
                UpdateOutcomePhase::Failed => UpdateOperationPhase::Failed,
            };
        }

        let (feed_tx, feed_rx) = mpsc::channel();
        let (install_tx, install_rx) = mpsc::channel();

        Self {
            paths,
            installed,
            os_version,
            beta,
            state,
            available: None,
            status_message: None,
            beta_error: None,
            checking: false,
            channel_generation: 0,
            next_check_at: now.add_secs(10),
            last_manual_check_at: None,
            failures: 0,
            etag: None,
            cached_body: None,
            pending_reminder_version: None,
            retry_reminder_at: None,
            progress,
            cancel_flag: None,
            feed_tx,
            feed_rx,
            install_tx,
            install_rx,
        }
    }

    /// Resolved installed version metadata.
    #[must_use]
    pub const fn installed(&self) -> &InstalledVersionInfo {
        &self.installed
    }

    /// Whether a newer release is currently available.
    #[must_use]
    pub const fn available(&self) -> Option<&UpdateRelease> {
        self.available.as_ref()
    }

    /// Whether a feed check is currently in flight.
    #[must_use]
    pub const fn is_checking(&self) -> bool {
        self.checking
    }

    /// Current in-app update operation progress.
    #[must_use]
    pub const fn progress(&self) -> &UpdateProgress {
        &self.progress
    }

    /// Whether beta channel is persisted as enabled.
    #[must_use]
    pub const fn beta_enabled(&self) -> bool {
        self.beta.persisted()
    }

    /// Whether beta channel is effectively active right now.
    #[must_use]
    pub const fn beta_effective(&self) -> bool {
        self.beta.effective()
    }

    /// Whether beta toggle should be locked due to active handoff/install.
    #[must_use]
    pub const fn beta_busy(&self) -> bool {
        matches!(self.progress.phase, UpdateOperationPhase::HandingOff)
    }

    /// Localized beta error string, if any.
    #[must_use]
    pub fn beta_error(&self, copy: &QuotaLocalization) -> Option<&'static str> {
        self.beta_error.map(|s| s.resolve(copy))
    }

    /// Current localized status text for the About/Updates page.
    #[must_use]
    pub fn status_text(&self, copy: &QuotaLocalization) -> String {
        if self.progress.phase != UpdateOperationPhase::Idle {
            return match self.progress.phase {
                UpdateOperationPhase::Resolving => copy
                    .text(
                        "Resolving official release…",
                        "正在获取官方版本…",
                        "正在取得官方版本…",
                    )
                    .to_owned(),
                UpdateOperationPhase::Downloading => {
                    #[allow(clippy::cast_precision_loss)]
                    let recv_mb = (self.progress.received_bytes as f64) / 1_048_576.0;
                    #[allow(clippy::cast_precision_loss)]
                    let total_mb = (self.progress.total_bytes as f64) / 1_048_576.0;
                    format!(
                        "{} {recv_mb:.1} / {total_mb:.1} MB",
                        copy.text("Downloading", "正在下载", "正在下載")
                    )
                }
                UpdateOperationPhase::Verifying => copy
                    .text("Verifying download…", "正在校验安装包…", "正在驗證安裝套件…")
                    .to_owned(),
                UpdateOperationPhase::Preparing => copy
                    .text("Preparing update…", "正在准备更新…", "正在準備更新…")
                    .to_owned(),
                UpdateOperationPhase::HandingOff => copy
                    .text(
                        "Installing and restarting…",
                        "正在安装并重启…",
                        "正在安裝並重新啟動…",
                    )
                    .to_owned(),
                UpdateOperationPhase::Succeeded => copy
                    .text(
                        "Update installed successfully.",
                        "更新安装成功。",
                        "更新安裝成功。",
                    )
                    .to_owned(),
                UpdateOperationPhase::RolledBack => copy
                    .text(
                        "The update failed. Your previous version was restored.",
                        "更新失败，已恢复旧版本。",
                        "更新失敗，已恢復舊版本。",
                    )
                    .to_owned(),
                UpdateOperationPhase::Cancelled => copy
                    .text(
                        "Download cancelled; current version unchanged.",
                        "已取消下载，当前版本未变更。",
                        "已取消下載，目前版本未變更。",
                    )
                    .to_owned(),
                UpdateOperationPhase::Failed => copy
                    .text(
                        "Update failed. Retry or install manually from the release page. Use the standard per-user installation.",
                        "更新失败，可重试或从更新页面手动安装。请使用标准每用户安装目录。",
                        "更新失敗，可重試或從更新頁面手動安裝。請使用標準每使用者安裝目錄。",
                    )
                    .to_owned(),
                UpdateOperationPhase::Idle => String::new(),
            };
        }
        self.status_message
            .map_or_else(String::new, |s| s.resolve(copy).to_owned())
    }

    /// Triggers an asynchronous update feed check if allowed by cadence/throttling.
    pub fn check(&mut self, manual: bool, automatic_updates_enabled: bool, now: UtcTimestamp) {
        if self.checking {
            return;
        }
        if manual {
            if let Some(last) = self.last_manual_check_at
                && now.as_millis().saturating_sub(last.as_millis()) < 10_000
            {
                return;
            }
            self.last_manual_check_at = Some(now);
        } else if !automatic_updates_enabled || now.as_millis() < self.next_check_at.as_millis() {
            return;
        }

        self.checking = true;
        self.status_message = Some(LocalizedStatus {
            en: "Checking…",
            zh: "正在检查…",
            tw: "正在檢查…",
        });

        let generation = self.channel_generation;
        let etag = self.etag.clone();
        let cached_body = self.cached_body.clone();
        let current_version = self.installed.version.clone();
        let os_version = self.os_version.clone();
        let allow_beta = self.beta.effective();
        let tx = self.feed_tx.clone();

        let _ = thread::Builder::new()
            .name("quotabar-update-feed".to_owned())
            .spawn(move || {
                let client = RestrictedHttpClient::new();
                let res = client.fetch_update_feed(
                    product_links::UPDATE_FEED_ENDPOINT,
                    etag.as_deref(),
                    cached_body.as_deref(),
                    "windows-x64",
                    &current_version,
                    &os_version,
                    allow_beta,
                );
                let completed_at = now_utc();
                match res {
                    Ok(fetched) => {
                        let _ = tx.send(FeedCheckEvent::Completed {
                            generation,
                            etag: fetched.etag,
                            raw_body: fetched.raw_body,
                            selection: fetched.selection,
                            completed_at,
                        });
                    }
                    Err(_) => {
                        let _ = tx.send(FeedCheckEvent::Failed {
                            generation,
                            completed_at,
                        });
                    }
                }
            });
    }

    /// Starts an asynchronous in-app update download, verification, and helper readiness wait.
    pub fn start_install(&mut self) -> bool {
        if self.progress.phase.is_busy() {
            return false;
        }
        let Some(release) = self.available.clone() else {
            return false;
        };
        let is_beta = ProductVersion::parse(&release.version).is_ok_and(|v| v.is_beta());
        if is_beta && !self.beta.effective() {
            return false;
        }
        if !self.paths.is_standard_install() {
            self.progress.phase = UpdateOperationPhase::Failed;
            return false;
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(Arc::clone(&cancel));
        self.progress = UpdateProgress {
            phase: UpdateOperationPhase::Resolving,
            received_bytes: 0,
            total_bytes: 0,
            target_version: Some(release.version.clone()),
        };

        let tx = self.install_tx.clone();
        let current_version = self.installed.version.clone();
        let paths = self.paths.clone();
        let allow_beta = self.beta.effective();
        let target_version = release.version;

        let _ = thread::Builder::new()
            .name("quotabar-update-install".to_owned())
            .spawn(move || {
                run_install_worker(
                    &target_version,
                    &current_version,
                    &paths,
                    allow_beta,
                    &cancel,
                    &tx,
                );
            });
        true
    }

    /// Requests cancellation of an in-progress update download/verification.
    pub fn cancel_install(&mut self) {
        if self.progress.phase.can_cancel()
            && let Some(flag) = &self.cancel_flag
        {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// Postpones update reminders for 24 hours.
    pub fn snooze(&mut self, now: UtcTimestamp) -> Option<String> {
        let version = self.available.as_ref().map(|r| r.version.clone());
        self.pending_reminder_version = None;
        self.retry_reminder_at = None;
        if self.state.policy.skipped_version == version {
            self.state.policy.skipped_version = None;
        }
        self.state.policy.snooze_until = Some(now.add_secs(86_400));
        self.status_message = Some(LocalizedStatus {
            en: "Reminder postponed for 24 hours",
            zh: "已延后提醒 24 小时",
            tw: "已延後提醒 24 小時",
        });
        self.persist_state();
        version
    }

    /// Permanently skips notifications for the currently available version.
    pub fn skip(&mut self) -> Option<String> {
        let version = self.available.as_ref().map(|r| r.version.clone());
        self.pending_reminder_version = None;
        self.state.policy.skipped_version.clone_from(&version);
        self.state.policy.snooze_until = None;
        self.status_message = Some(LocalizedStatus {
            en: "Version skipped",
            zh: "已跳过此版本",
            tw: "已跳過此版本",
        });
        self.persist_state();
        version
    }

    /// Toggles Beta channel enrollment with a 2-step confirmation callback when enabling.
    pub fn set_beta<F>(&mut self, enabled: bool, confirm: F) -> Option<String>
    where
        F: FnMut(u8) -> bool,
    {
        if self.beta_busy() {
            return None;
        }
        let mut cancelled_beta_version = None;
        if enabled {
            if self.beta.persisted() {
                return None;
            }
            match self.beta.enable(confirm) {
                Ok(true) => {
                    self.beta_error = None;
                    cancelled_beta_version = self.invalidate_channel();
                    self.status_message = Some(LocalizedStatus {
                        en: "Beta experience enabled",
                        zh: "内测体验已开启",
                        tw: "內測體驗已開啟",
                    });
                }
                Ok(false) => {}
                Err(_) => {
                    let err = LocalizedStatus {
                        en: "Could not save beta setting",
                        zh: "无法保存内测设置",
                        tw: "無法儲存內測設定",
                    };
                    self.beta_error = Some(err);
                    self.status_message = Some(err);
                }
            }
        } else {
            if !self.beta.persisted() {
                return None;
            }
            if self.progress.phase.can_cancel()
                && self
                    .progress
                    .target_version
                    .as_deref()
                    .is_some_and(|v| ProductVersion::parse(v).is_ok_and(|p| p.is_beta()))
            {
                self.cancel_install();
            }
            self.beta.suspend();
            cancelled_beta_version = self.invalidate_channel();
            if let Err(_err) = self.beta.finish_disable() {
                let err = LocalizedStatus {
                    en: "Could not save. Beta remains enabled after restart.",
                    zh: "未能保存，重启后内测仍会开启。",
                    tw: "未能儲存，重新啟動後內測仍會開啟。",
                };
                self.beta_error = Some(err);
                self.status_message = Some(err);
            } else {
                self.beta_error = None;
                self.status_message = Some(LocalizedStatus {
                    en: "Beta experience disabled",
                    zh: "内测体验已关闭",
                    tw: "內測體驗已關閉",
                });
            }
        }
        cancelled_beta_version
    }

    /// Polls background feed checks and update install workers.
    #[allow(clippy::too_many_lines)]
    pub fn poll(&mut self, reminders_enabled: bool, now: UtcTimestamp) -> UpdatePollResult {
        let mut changed = false;
        let mut should_quit = false;

        while let Ok(evt) = self.feed_rx.try_recv() {
            self.checking = false;
            changed = true;
            match evt {
                FeedCheckEvent::Completed {
                    generation,
                    etag,
                    raw_body,
                    selection,
                    completed_at,
                } => {
                    if generation != self.channel_generation {
                        continue;
                    }
                    self.available = selection.release;
                    self.cached_body = Some(raw_body);
                    if etag.is_some() {
                        self.etag = etag;
                    }
                    self.failures = 0;
                    self.next_check_at = completed_at.add_secs(86_400);
                    self.state.last_success = Some(completed_at);
                    self.persist_state();
                    self.status_message = Some(if selection.beta_error {
                        LocalizedStatus {
                            en: "Could not check beta updates. Stable updates remain available.",
                            zh: "内测更新检查失败，正式更新仍可用。",
                            tw: "內測更新檢查失敗，正式更新仍可用。",
                        }
                    } else if self.available.is_none() {
                        LocalizedStatus {
                            en: "No newer release found",
                            zh: "未发现更新版本",
                            tw: "未發現更新版本",
                        }
                    } else {
                        LocalizedStatus {
                            en: "Update available",
                            zh: "有新版本可用",
                            tw: "有新版本可用",
                        }
                    });
                }
                FeedCheckEvent::Failed {
                    generation,
                    completed_at,
                } => {
                    if generation != self.channel_generation {
                        continue;
                    }
                    self.failures = (self.failures + 1).min(6);
                    let delay_secs = (300_i64 << (self.failures.saturating_sub(1))).min(21_600);
                    self.next_check_at = completed_at.add_secs(delay_secs);
                    self.status_message = Some(LocalizedStatus {
                        en: "Could not check. Try again later.",
                        zh: "检查失败，请稍后重试。",
                        tw: "檢查失敗，請稍後重試。",
                    });
                }
            }
        }

        while let Ok(evt) = self.install_rx.try_recv() {
            changed = true;
            match evt {
                InstallWorkerEvent::Progress {
                    phase,
                    received,
                    total,
                } => {
                    self.progress.phase = phase;
                    self.progress.received_bytes = received;
                    self.progress.total_bytes = total;
                }
                InstallWorkerEvent::ReadyForHandoff {
                    mut helper,
                    job,
                    job_dir,
                    is_beta,
                } => {
                    if is_beta && !self.beta.effective() {
                        let _ = helper.kill();
                        let _ = helper.wait();
                        let _ = fs::remove_dir_all(&job_dir);
                        self.progress.phase = UpdateOperationPhase::Failed;
                    } else if helper.try_wait().ok().flatten().is_some() {
                        let _ = fs::remove_dir_all(&job_dir);
                        self.progress.phase = UpdateOperationPhase::Failed;
                    } else if job.write_receipt("handoff", &job_dir).is_ok() {
                        self.progress.phase = UpdateOperationPhase::HandingOff;
                        should_quit = true;
                    } else {
                        let _ = helper.kill();
                        let _ = helper.wait();
                        let _ = fs::remove_dir_all(&job_dir);
                        self.progress.phase = UpdateOperationPhase::Failed;
                    }
                    self.cancel_flag = None;
                }
                InstallWorkerEvent::Cancelled => {
                    self.progress.phase = UpdateOperationPhase::Cancelled;
                    self.cancel_flag = None;
                }
                InstallWorkerEvent::Failed => {
                    self.progress.phase = UpdateOperationPhase::Failed;
                    self.cancel_flag = None;
                }
            }
        }

        let reminder = self.maybe_emit_reminder(reminders_enabled, now);
        UpdatePollResult {
            state_changed: changed,
            should_quit_for_handoff: should_quit,
            reminder,
        }
    }

    fn maybe_emit_reminder(
        &mut self,
        reminders_enabled: bool,
        now: UtcTimestamp,
    ) -> Option<PendingUpdateReminder> {
        if !reminders_enabled {
            return None;
        }
        let release = self.available.as_ref()?;
        if !self.state.policy.should_notify(&release.version, now) {
            return None;
        }
        if let Some(retry) = self.retry_reminder_at
            && now.as_millis() < retry.as_millis()
        {
            return None;
        }
        let version = release.version.clone();
        let summary = release.notification_summary();
        let generation = self.state.policy.snooze_until.map_or_else(
            || "initial".to_owned(),
            |u| format!("snooze:{}", u.as_millis()),
        );
        self.pending_reminder_version = Some(version.clone());
        self.retry_reminder_at = Some(now.add_secs(1800));
        let attempted = self.state.policy.clone();
        self.state.policy.record_notification(&version, &attempted);
        self.persist_state();
        Some(PendingUpdateReminder {
            version,
            summary,
            generation,
        })
    }

    fn invalidate_channel(&mut self) -> Option<String> {
        self.channel_generation = self.channel_generation.saturating_add(1);
        self.pending_reminder_version = None;
        self.retry_reminder_at = None;
        self.next_check_at = UtcTimestamp::from_millis(0);
        if let Some(release) = &self.available
            && ProductVersion::parse(&release.version).is_ok_and(|v| v.is_beta())
        {
            let ver = release.version.clone();
            self.available = None;
            return Some(ver);
        }
        None
    }

    fn persist_state(&mut self) {
        let path = self.paths.updates_state();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec(&self.state) {
            let temp = path.with_extension("json.tmp");
            if fs::write(&temp, &bytes).is_ok() && fs::rename(&temp, &path).is_err() {
                let _ = fs::write(&path, &bytes);
                let _ = fs::remove_file(&temp);
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
fn run_install_worker(
    target_version: &str,
    current_version: &str,
    paths: &WindowsAppPaths,
    allow_beta: bool,
    cancel: &Arc<AtomicBool>,
    tx: &mpsc::Sender<InstallWorkerEvent>,
) {
    let client = RestrictedHttpClient::new();
    let Ok(release) =
        client.resolve_trusted_release(target_version, "windows-x64", current_version, allow_beta)
    else {
        let _ = tx.send(if cancel.load(Ordering::SeqCst) {
            InstallWorkerEvent::Cancelled
        } else {
            InstallWorkerEvent::Failed
        });
        return;
    };

    let Ok(cache) = UpdateDownloadCache::open(paths.updates_cache()) else {
        let _ = tx.send(InstallWorkerEvent::Failed);
        return;
    };
    let mut transport = RestrictedUpdateTransport::new(client, Some(Arc::clone(cancel)));
    let total_bytes = release.package.size;
    let progress_tx = tx.clone();
    let Ok(cached_archive) = cache.get(
        &release.package,
        &mut transport,
        |path| {
            available_space_for_path(path)
                .map_err(|error| quotabar_store::StoreError::io(error.to_string()))
        },
        |received| {
            let _ = progress_tx.send(InstallWorkerEvent::Progress {
                phase: UpdateOperationPhase::Downloading,
                received,
                total: total_bytes,
            });
        },
    ) else {
        let _ = tx.send(if cancel.load(Ordering::SeqCst) {
            InstallWorkerEvent::Cancelled
        } else {
            InstallWorkerEvent::Failed
        });
        return;
    };
    let Ok(cached_provenance) = cache.get(
        &release.provenance,
        &mut transport,
        |path| {
            available_space_for_path(path)
                .map_err(|error| quotabar_store::StoreError::io(error.to_string()))
        },
        |_| {},
    ) else {
        let _ = tx.send(if cancel.load(Ordering::SeqCst) {
            InstallWorkerEvent::Cancelled
        } else {
            InstallWorkerEvent::Failed
        });
        return;
    };

    if cancel.load(Ordering::SeqCst) {
        let _ = tx.send(InstallWorkerEvent::Cancelled);
        return;
    }

    let operation_id = new_unique_id();
    let job_dir = paths.updates_cache().join(&operation_id);
    if fs::create_dir_all(&job_dir).is_err() {
        let _ = tx.send(InstallWorkerEvent::Failed);
        return;
    }
    let archive_path = job_dir.join(&release.package.name);
    let provenance_path = job_dir.join(&release.provenance.name);
    if fs::copy(&cached_archive, &archive_path).is_err()
        || fs::copy(&cached_provenance, &provenance_path).is_err()
    {
        let _ = fs::remove_dir_all(&job_dir);
        let _ = tx.send(InstallWorkerEvent::Failed);
        return;
    }

    let _ = tx.send(InstallWorkerEvent::Progress {
        phase: UpdateOperationPhase::Verifying,
        received: total_bytes,
        total: total_bytes,
    });

    let updater_release = UpdaterTrustedRelease {
        version: release.version.clone(),
        platform: release.platform.clone(),
        source_commit: release.source_commit.clone(),
        package: UpdaterAsset {
            name: release.package.name.clone(),
            url: release.package.url.clone(),
            size: release.package.size,
            sha256: release.package.sha256.clone(),
        },
        provenance: UpdaterAsset {
            name: release.provenance.name.clone(),
            url: release.provenance.url.clone(),
            size: release.provenance.size,
            sha256: release.provenance.sha256.clone(),
        },
    };
    let downloaded = DownloadedUpdate {
        release: updater_release.clone(),
        directory: job_dir.clone(),
        archive: archive_path,
        provenance: provenance_path,
    };

    let expanded = job_dir.join("expanded");
    let _ = fs::remove_dir_all(&expanded);
    if verify_package(&downloaded, &expanded, available_space_for_path).is_err() {
        let _ = fs::remove_dir_all(&job_dir);
        let _ = tx.send(InstallWorkerEvent::Failed);
        return;
    }

    if cancel.load(Ordering::SeqCst) {
        let _ = fs::remove_dir_all(&job_dir);
        let _ = tx.send(InstallWorkerEvent::Cancelled);
        return;
    }

    let _ = tx.send(InstallWorkerEvent::Progress {
        phase: UpdateOperationPhase::Preparing,
        received: total_bytes,
        total: total_bytes,
    });

    let copied_setup = job_dir.join("current-setup");
    let _ = fs::remove_dir_all(&copied_setup);
    if copy_helper_verified(&paths.bundled_setup_dir(), &copied_setup, cancel).is_err() {
        let _ = fs::remove_dir_all(&job_dir);
        let _ = tx.send(if cancel.load(Ordering::SeqCst) {
            InstallWorkerEvent::Cancelled
        } else {
            InstallWorkerEvent::Failed
        });
        return;
    }

    let nonce = generate_hex_nonce_64();
    let job = UpdateInstallJob {
        schema: 1,
        operation_id,
        target: paths.install_target.to_string_lossy().into_owned(),
        parent_pid: i32::try_from(std::process::id()).unwrap_or(2),
        nonce,
        expires_at: now_utc().add_secs(600).to_rfc3339(),
        release: updater_release,
    };
    if job.write(&job_dir).is_err() {
        let _ = fs::remove_dir_all(&job_dir);
        let _ = tx.send(InstallWorkerEvent::Failed);
        return;
    }

    let setup_exe = copied_setup.join("QuotaBar.Setup.exe");
    let mut cmd = Command::new(&setup_exe);
    cmd.arg("update")
        .arg(&job_dir)
        .current_dir(&copied_setup)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let Ok(mut helper) = cmd.spawn() else {
        let _ = fs::remove_dir_all(&job_dir);
        let _ = tx.send(InstallWorkerEvent::Failed);
        return;
    };

    let ready_res = wait_for_helper_readiness(
        || job.has_receipt("ready", &job_dir),
        || helper.try_wait().ok().flatten().is_some(),
        || cancel.load(Ordering::SeqCst),
        default_helper_ready_timeout(),
        Duration::from_millis(50),
    );
    if ready_res.is_err() {
        let _ = helper.kill();
        let _ = helper.wait();
        let _ = fs::remove_dir_all(&job_dir);
        let _ = tx.send(if cancel.load(Ordering::SeqCst) {
            InstallWorkerEvent::Cancelled
        } else {
            InstallWorkerEvent::Failed
        });
        return;
    }

    let is_beta = ProductVersion::parse(&release.version).is_ok_and(|v| v.is_beta());
    let _ = tx.send(InstallWorkerEvent::ReadyForHandoff {
        helper,
        job: Box::new(job),
        job_dir,
        is_beta,
    });
}

fn copy_helper_verified(source: &Path, dest: &Path, cancel: &AtomicBool) -> Result<(), ()> {
    if is_link_or_reparse_point(source).unwrap_or(true) {
        return Err(());
    }
    fs::create_dir_all(dest).map_err(|_| ())?;
    let entries = fs::read_dir(source).map_err(|_| ())?;
    for entry in entries.flatten() {
        if cancel.load(Ordering::SeqCst) {
            return Err(());
        }
        let src_path = entry.path();
        if is_link_or_reparse_point(&src_path).unwrap_or(true) {
            return Err(());
        }
        let out_path = dest.join(entry.file_name());
        if src_path.is_dir() {
            copy_helper_verified(&src_path, &out_path, cancel)?;
        } else {
            fs::copy(&src_path, &out_path).map_err(|_| ())?;
            let src_hash = sha256_file(&src_path).map_err(|_| ())?;
            let dst_hash = sha256_file(&out_path).map_err(|_| ())?;
            if src_hash != dst_hash {
                return Err(());
            }
        }
    }
    Ok(())
}

fn generate_hex_nonce_64() -> String {
    let seed = format!(
        "{}:{}:{}",
        new_unique_id(),
        std::process::id(),
        UpdaterTimestamp::now().to_rfc3339()
    );
    sha256_bytes(seed.as_bytes())
}

#[allow(clippy::unnecessary_wraps)]
fn available_space_for_path(path: &Path) -> quotabar_updater::error::UpdaterResult<u64> {
    #[cfg(windows)]
    {
        crate::win32::platform::available_disk_space(path)
            .ok_or_else(|| quotabar_updater::error::UpdaterError::io("Disk space query failed"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(10 * 1024 * 1024 * 1024)
    }
}
