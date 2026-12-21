//! Safe stateful engine wrappers owned behind opaque C handles in [`crate::abi`].
//!
//! Strictly `unsafe_code = "deny"`: all raw pointer conversions happen in [`crate::abi`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

use quotabar_model::{TimeZoneOffset, UtcTimestamp};
use quotabar_policy::{
    BarkEventIdentity, ExperienceNotification, ExperienceState, MessageCenterKey,
    MessageCenterRecord, NotificationPresentationState, QuotaExperienceEngine,
    QuotaExperiencePreferences, QuotaObservation, QuotaWarningEngine, QuotaWarningState,
};
use quotabar_runtime::{
    AppServerClient, AppServerConfig, AppServerProtocol, DEFAULT_RESTART_DELAYS_MS, EventCallback,
    RuntimeError,
};
use quotabar_store::{
    BarkDeliveryStore, MessageCenterStore, SingleInstanceLock, UpdateDownloadCache,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Standardized JSON envelope returned across the C ABI.
pub(crate) fn ok_json(value: impl Serialize) -> String {
    match serde_json::to_string(&json!({ "ok": value })) {
        Ok(text) => text,
        Err(err) => err_json("serialization_error", &err.to_string()),
    }
}

/// Standardized error JSON envelope returned across the C ABI.
pub(crate) fn err_json(code: &str, message: &str) -> String {
    serde_json::to_string(&json!({
        "error": { "code": code, "message": message }
    }))
    .unwrap_or_else(|_| {
        r#"{"error":{"code":"internal","message":"serialization failed"}}"#.to_owned()
    })
}

/// Opaque wrapper around [`SingleInstanceLock`].
pub struct InstanceLockHandle {
    _lock: SingleInstanceLock,
}

impl InstanceLockHandle {
    /// Acquires an exclusive non-blocking process lock at `path`.
    ///
    /// # Errors
    /// Returns a human-readable error string if acquisition fails.
    pub fn acquire(path: &str) -> Result<Self, String> {
        let lock = SingleInstanceLock::acquire(path).map_err(|e| e.to_string())?;
        Ok(Self { _lock: lock })
    }
}

/// Opaque wrapper around [`UpdateDownloadCache`].
pub struct DownloadCacheHandle {
    _cache: UpdateDownloadCache,
}

impl DownloadCacheHandle {
    /// Opens `<root_path>/downloads/` and acquires its exclusive lock.
    ///
    /// # Errors
    /// Returns a human-readable error string if opening or locking fails.
    pub fn open(root_path: &str) -> Result<Self, String> {
        let cache = UpdateDownloadCache::open(root_path).map_err(|e| e.to_string())?;
        Ok(Self { _cache: cache })
    }
}

/// Opaque thread-safe wrapper around [`AppServerProtocol`].
pub struct ProtocolHandle {
    inner: Mutex<AppServerProtocol>,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum ProtocolCommand {
    BeginSession { now_ms: i64 },
    ResetOnStop,
    OnTransportExit,
    Refresh { now_ms: i64 },
    ReadAccount { now_ms: i64, transport_active: bool },
    Login { now_ms: i64 },
    CancelLogin { now_ms: i64 },
    Logout { now_ms: i64 },
    ExpireRequests { cutoff_ms: i64 },
    HandleLine { line: String, now_ms: i64 },
    SetTimezone { tz_offset_secs: i32 },
    IsInitialized,
}

impl ProtocolHandle {
    /// Creates a new protocol state machine with the specified timezone offset.
    #[must_use]
    pub fn new(tz_offset_secs: i32) -> Self {
        Self {
            inner: Mutex::new(AppServerProtocol::new(TimeZoneOffset::from_offset_secs(
                tz_offset_secs,
            ))),
        }
    }

    /// Executes a single JSON-encoded command against the protocol state machine.
    #[must_use]
    pub fn step(&self, cmd_json: &str) -> String {
        let cmd: ProtocolCommand = match serde_json::from_str(cmd_json) {
            Ok(c) => c,
            Err(err) => return err_json("invalid_request", &err.to_string()),
        };
        let Ok(mut proto) = self.inner.lock() else {
            return err_json("lock_poisoned", "Protocol mutex poisoned");
        };
        match cmd {
            ProtocolCommand::BeginSession { now_ms } => ok_json(proto.begin_session(now_ms)),
            ProtocolCommand::ResetOnStop => {
                proto.reset_on_stop();
                ok_json(true)
            }
            ProtocolCommand::OnTransportExit => ok_json(proto.on_transport_exit()),
            ProtocolCommand::Refresh { now_ms } => match proto.refresh(now_ms) {
                Ok(out) => ok_json(out),
                Err(err) => runtime_err_json(&err),
            },
            ProtocolCommand::ReadAccount {
                now_ms,
                transport_active,
            } => match proto.read_account(now_ms, transport_active) {
                Ok(out) => ok_json(out),
                Err(err) => runtime_err_json(&err),
            },
            ProtocolCommand::Login { now_ms } => match proto.login(now_ms) {
                Ok(out) => ok_json(out),
                Err(err) => runtime_err_json(&err),
            },
            ProtocolCommand::CancelLogin { now_ms } => ok_json(proto.cancel_login(now_ms)),
            ProtocolCommand::Logout { now_ms } => ok_json(proto.logout(now_ms)),
            ProtocolCommand::ExpireRequests { cutoff_ms } => {
                ok_json(proto.expire_requests(cutoff_ms))
            }
            ProtocolCommand::HandleLine { line, now_ms } => {
                ok_json(proto.handle_line(&line, now_ms))
            }
            ProtocolCommand::SetTimezone { tz_offset_secs } => {
                proto.set_timezone_offset(TimeZoneOffset::from_offset_secs(tz_offset_secs));
                ok_json(true)
            }
            ProtocolCommand::IsInitialized => ok_json(proto.is_initialized()),
        }
    }
}

/// Opaque wrapper around [`AppServerClient`].
pub struct RuntimeClientHandle {
    client: AppServerClient,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeConfigDto {
    executable: String,
    #[serde(default)]
    arguments: Option<Vec<String>>,
    #[serde(default)]
    environment_overrides: BTreeMap<String, String>,
    #[serde(default)]
    working_directory: Option<String>,
    #[serde(default)]
    restart_delays_ms: Option<Vec<u64>>,
    #[serde(default)]
    shutdown_grace_ms: Option<u64>,
    #[serde(default)]
    tz_offset_secs: Option<i32>,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum RuntimeCommand {
    Start,
    Refresh,
    ReadAccount,
    Login,
    CancelLogin,
    Logout,
    ExpireRequests { cutoff_ms: i64 },
    SetTimezoneOffset { tz_offset_secs: i32 },
    Stop,
    Status,
}

impl RuntimeClientHandle {
    /// Constructs a new supervised runtime client from JSON configuration and an optional event callback.
    ///
    /// # Errors
    /// Returns a human-readable error if `config_json` cannot be parsed.
    pub fn new(config_json: &str, callback: Option<EventCallback>) -> Result<Self, String> {
        let dto: RuntimeConfigDto = serde_json::from_str(config_json)
            .map_err(|e| format!("Invalid runtime config: {e}"))?;
        let mut cfg = AppServerConfig::new(PathBuf::from(dto.executable));
        if let Some(args) = dto.arguments {
            cfg.arguments = args;
        }
        cfg.environment_overrides = dto.environment_overrides;
        cfg.working_directory = dto.working_directory.map(PathBuf::from);
        cfg.restart_delays_ms = dto
            .restart_delays_ms
            .unwrap_or_else(|| DEFAULT_RESTART_DELAYS_MS.to_vec());
        if let Some(grace) = dto.shutdown_grace_ms {
            cfg.shutdown_grace_ms = grace;
        }
        if let Some(tz) = dto.tz_offset_secs {
            cfg.timezone_offset = TimeZoneOffset::from_offset_secs(tz);
        }
        let (client, _rx) = AppServerClient::new(cfg, callback);
        Ok(Self { client })
    }

    /// Executes a command against the supervised runtime client.
    #[must_use]
    pub fn command(&self, cmd_json: &str) -> String {
        let cmd: RuntimeCommand = match serde_json::from_str(cmd_json) {
            Ok(c) => c,
            Err(err) => return err_json("invalid_request", &err.to_string()),
        };
        match cmd {
            RuntimeCommand::Start => map_runtime_result(self.client.start()),
            RuntimeCommand::Refresh => map_runtime_result(self.client.refresh()),
            RuntimeCommand::ReadAccount => map_runtime_result(self.client.read_account()),
            RuntimeCommand::Login => map_runtime_result(self.client.login()),
            RuntimeCommand::CancelLogin => map_runtime_result(self.client.cancel_login()),
            RuntimeCommand::Logout => map_runtime_result(self.client.logout()),
            RuntimeCommand::ExpireRequests { cutoff_ms } => {
                self.client.expire_requests_before(cutoff_ms);
                ok_json(true)
            }
            RuntimeCommand::SetTimezoneOffset { tz_offset_secs } => {
                self.client
                    .set_timezone_offset(TimeZoneOffset::from_offset_secs(tz_offset_secs));
                ok_json(true)
            }
            RuntimeCommand::Stop => {
                self.client.stop();
                ok_json(true)
            }
            RuntimeCommand::Status => ok_json(json!({
                "running": self.client.is_running(),
                "restartAttemptCount": self.client.restart_attempt_count()
            })),
        }
    }
}

/// Opaque thread-safe wrapper around [`QuotaWarningEngine`].
pub struct WarningEngineHandle {
    inner: Mutex<QuotaWarningEngine>,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum WarningCommand {
    State,
    ConfigureLowThresholds {
        thresholds: Vec<i32>,
    },
    ResetBaseline,
    ConfirmRecovery {
        period_ids: Vec<String>,
    },
    Observe {
        observation: QuotaObservation,
        thresholds: Vec<i32>,
        now: UtcTimestamp,
    },
    ObserveScalar {
        observation: QuotaObservation,
        low_threshold: i32,
        now: UtcTimestamp,
    },
}

impl WarningEngineHandle {
    /// Creates a new warning engine from optional initial JSON state.
    #[must_use]
    pub fn new(state_json: Option<&str>) -> Self {
        let state = state_json
            .and_then(|raw| serde_json::from_str::<QuotaWarningState>(raw).ok())
            .unwrap_or_default();
        Self {
            inner: Mutex::new(QuotaWarningEngine::new(state)),
        }
    }

    /// Runs a command on the warning engine and returns JSON result.
    #[must_use]
    pub fn step(&self, cmd_json: &str) -> String {
        let cmd: WarningCommand = match serde_json::from_str(cmd_json) {
            Ok(c) => c,
            Err(err) => return err_json("invalid_request", &err.to_string()),
        };
        let Ok(mut engine) = self.inner.lock() else {
            return err_json("lock_poisoned", "Warning engine mutex poisoned");
        };
        match cmd {
            WarningCommand::State => ok_json(engine.state()),
            WarningCommand::ConfigureLowThresholds { thresholds } => {
                engine.configure_low_thresholds(&thresholds);
                ok_json(engine.state())
            }
            WarningCommand::ResetBaseline => {
                engine.reset_baseline();
                ok_json(engine.state())
            }
            WarningCommand::ConfirmRecovery { period_ids } => {
                let refs: Vec<&str> = period_ids.iter().map(String::as_str).collect();
                engine.confirm_recovery(&refs);
                ok_json(engine.state())
            }
            WarningCommand::Observe {
                observation,
                thresholds,
                now,
            } => {
                let events = engine.observe(&observation, &thresholds, now);
                ok_json(json!({
                    "events": events,
                    "state": engine.state(),
                }))
            }
            WarningCommand::ObserveScalar {
                observation,
                low_threshold,
                now,
            } => {
                let events = engine.observe_scalar(&observation, low_threshold, now);
                ok_json(json!({
                    "events": events,
                    "state": engine.state(),
                }))
            }
        }
    }
}

/// Opaque thread-safe wrapper around [`QuotaExperienceEngine`].
pub struct ExperienceEngineHandle {
    inner: Mutex<QuotaExperienceEngine>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExperienceInitDto {
    #[serde(default)]
    state: Option<ExperienceState>,
    #[serde(default)]
    suppress_first_bank: bool,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum ExperienceCommand {
    State,
    Preferences,
    Configure {
        preferences: QuotaExperiencePreferences,
    },
    SuppressBankStages {
        stages: Vec<i32>,
    },
    ResetBaseline,
    RotateEpoch {
        new_epoch: String,
    },
    Observe {
        observation: QuotaObservation,
        now: UtcTimestamp,
        #[serde(default)]
        bank_thresholds_hours: Vec<i32>,
    },
    BankEventsAreCurrent {
        events: Vec<quotabar_policy::BankExpiryEvent>,
        observation: QuotaObservation,
        now: UtcTimestamp,
        bank_thresholds_hours: Vec<i32>,
    },
}

impl ExperienceEngineHandle {
    /// Creates a new experience engine from optional JSON configuration.
    #[must_use]
    pub fn new(config_json: Option<&str>) -> Self {
        let init = config_json
            .and_then(|raw| serde_json::from_str::<ExperienceInitDto>(raw).ok())
            .unwrap_or(ExperienceInitDto {
                state: None,
                suppress_first_bank: false,
            });
        let state = init
            .state
            .unwrap_or_else(|| ExperienceState::new("default"));
        Self {
            inner: Mutex::new(QuotaExperienceEngine::new(state, init.suppress_first_bank)),
        }
    }

    /// Executes a command against the experience engine.
    #[must_use]
    pub fn step(&self, cmd_json: &str) -> String {
        let cmd: ExperienceCommand = match serde_json::from_str(cmd_json) {
            Ok(c) => c,
            Err(err) => return err_json("invalid_request", &err.to_string()),
        };
        let Ok(mut engine) = self.inner.lock() else {
            return err_json("lock_poisoned", "Experience engine mutex poisoned");
        };
        match cmd {
            ExperienceCommand::State => ok_json(engine.state()),
            ExperienceCommand::Preferences => ok_json(engine.preferences()),
            ExperienceCommand::Configure { preferences } => {
                engine.configure(preferences);
                ok_json(engine.state())
            }
            ExperienceCommand::SuppressBankStages { stages } => {
                engine.suppress_bank_stages(&stages);
                ok_json(engine.state())
            }
            ExperienceCommand::ResetBaseline => {
                engine.reset_baseline();
                ok_json(engine.state())
            }
            ExperienceCommand::RotateEpoch { new_epoch } => {
                engine.rotate_epoch(new_epoch);
                ok_json(engine.state())
            }
            ExperienceCommand::Observe {
                observation,
                now,
                bank_thresholds_hours,
            } => {
                let update = engine.observe(&observation, now, &bank_thresholds_hours);
                ok_json(json!({
                    "update": update,
                    "state": engine.state(),
                }))
            }
            ExperienceCommand::BankEventsAreCurrent {
                events,
                observation,
                now,
                bank_thresholds_hours,
            } => {
                let current = engine.bank_events_are_current(
                    &events,
                    &observation,
                    now,
                    &bank_thresholds_hours,
                );
                ok_json(current)
            }
        }
    }
}

/// Opaque thread-safe wrapper around [`NotificationPresentationState`].
pub struct PresentationStateHandle {
    inner: Mutex<NotificationPresentationState>,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum PresentationCommand {
    ActiveId,
    Enqueue {
        message: ExperienceNotification,
        can_present: bool,
        now: UtcTimestamp,
    },
    Next {
        can_present: bool,
        now: UtcTimestamp,
    },
    Shown {
        id: String,
        now: UtcTimestamp,
    },
    Dismiss {
        id: String,
        read: bool,
    },
    SetInteracting {
        value: bool,
        now: UtcTimestamp,
    },
    Tick {
        now: UtcTimestamp,
    },
    ObserveQuota {
        observation: QuotaObservation,
        now: UtcTimestamp,
    },
    Suspend,
    Forget {
        id: String,
    },
    Cancel {
        epoch: String,
        #[serde(default)]
        preserving_id: Option<String>,
    },
    Unread {
        now: UtcTimestamp,
    },
    Stop,
}

impl PresentationStateHandle {
    /// Creates an empty presentation state machine.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(NotificationPresentationState::new()),
        }
    }

    /// Executes a command against the presentation state machine.
    #[must_use]
    pub fn step(&self, cmd_json: &str) -> String {
        let cmd: PresentationCommand = match serde_json::from_str(cmd_json) {
            Ok(c) => c,
            Err(err) => return err_json("invalid_request", &err.to_string()),
        };
        let Ok(mut state) = self.inner.lock() else {
            return err_json("lock_poisoned", "Presentation state mutex poisoned");
        };
        match cmd {
            PresentationCommand::ActiveId => ok_json(state.active_id()),
            PresentationCommand::Enqueue {
                message,
                can_present,
                now,
            } => {
                state.enqueue(message, can_present, now);
                ok_json(true)
            }
            PresentationCommand::Next { can_present, now } => ok_json(state.next(can_present, now)),
            PresentationCommand::Shown { id, now } => {
                state.shown(&id, now);
                ok_json(true)
            }
            PresentationCommand::Dismiss { id, read } => {
                state.dismiss(&id, read);
                ok_json(true)
            }
            PresentationCommand::SetInteracting { value, now } => {
                state.set_interacting(value, now);
                ok_json(true)
            }
            PresentationCommand::Tick { now } => ok_json(state.tick(now)),
            PresentationCommand::ObserveQuota { observation, now } => {
                ok_json(state.observe_quota(&observation, now))
            }
            PresentationCommand::Suspend => {
                state.suspend();
                ok_json(true)
            }
            PresentationCommand::Forget { id } => {
                state.forget(&id);
                ok_json(true)
            }
            PresentationCommand::Cancel {
                epoch,
                preserving_id,
            } => {
                state.cancel(&epoch, preserving_id.as_deref());
                ok_json(true)
            }
            PresentationCommand::Unread { now } => ok_json(state.unread(now)),
            PresentationCommand::Stop => {
                state.stop();
                ok_json(true)
            }
        }
    }
}

impl Default for PresentationStateHandle {
    fn default() -> Self {
        Self::new()
    }
}

/// Opaque thread-safe wrapper around [`MessageCenterStore`].
pub struct MessageCenterStoreHandle {
    inner: Mutex<MessageCenterStore>,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum MessageCenterStoreCommand {
    Snapshot,
    Reload,
    Append {
        record: MessageCenterRecord,
    },
    AppendMany {
        records: Vec<MessageCenterRecord>,
    },
    MarkRead {
        key: MessageCenterKey,
        at_milliseconds: i64,
    },
    MarkAllRead {
        at_milliseconds: i64,
    },
    Delete {
        key: MessageCenterKey,
    },
    ClearRead,
    IsPersisted {
        key: MessageCenterKey,
    },
}

impl MessageCenterStoreHandle {
    /// Opens a persistent message center store at `path`.
    #[must_use]
    pub fn open(path: &str) -> Self {
        Self {
            inner: Mutex::new(MessageCenterStore::open(path)),
        }
    }

    /// Executes a command against the message center store.
    #[must_use]
    pub fn step(&self, cmd_json: &str) -> String {
        let cmd: MessageCenterStoreCommand = match serde_json::from_str(cmd_json) {
            Ok(c) => c,
            Err(err) => return err_json("invalid_request", &err.to_string()),
        };
        let Ok(mut store) = self.inner.lock() else {
            return err_json("lock_poisoned", "MessageCenterStore mutex poisoned");
        };
        let persisted = match cmd {
            MessageCenterStoreCommand::Snapshot => true,
            MessageCenterStoreCommand::Reload => store.reload(),
            MessageCenterStoreCommand::Append { record } => store.append(record),
            MessageCenterStoreCommand::AppendMany { records } => store.append_many(&records),
            MessageCenterStoreCommand::MarkRead {
                key,
                at_milliseconds,
            } => store.mark_read(&key, at_milliseconds),
            MessageCenterStoreCommand::MarkAllRead { at_milliseconds } => {
                store.mark_all_read(at_milliseconds)
            }
            MessageCenterStoreCommand::Delete { key } => store.delete(&key),
            MessageCenterStoreCommand::ClearRead => store.clear_read(),
            MessageCenterStoreCommand::IsPersisted { key } => {
                return ok_json(store.is_persisted(&key));
            }
        };
        ok_json(json!({
            "persisted": persisted,
            "records": store.records(),
            "unreadCount": store.unread_count(),
            "hasUnpersistedMessages": store.has_unpersisted_messages(),
            "error": store.error(),
        }))
    }
}

/// Opaque thread-safe wrapper around [`BarkDeliveryStore`].
pub struct BarkDeliveryStoreHandle {
    inner: Mutex<BarkDeliveryStore>,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum BarkDeliveryStoreCommand {
    Status,
    Reserve {
        identity: BarkEventIdentity,
        now: UtcTimestamp,
        #[serde(default)]
        protected: Vec<BarkEventIdentity>,
    },
    MarkAccepted {
        identity: BarkEventIdentity,
        now: UtcTimestamp,
    },
    EstablishBaseline {
        identities: Vec<BarkEventIdentity>,
        now: UtcTimestamp,
    },
}

impl BarkDeliveryStoreHandle {
    /// Opens a persistent Bark delivery store at `path`.
    #[must_use]
    pub fn open(path: &str) -> Self {
        Self {
            inner: Mutex::new(BarkDeliveryStore::open(path)),
        }
    }

    /// Executes a command against the Bark delivery store.
    #[must_use]
    pub fn step(&self, cmd_json: &str) -> String {
        let cmd: BarkDeliveryStoreCommand = match serde_json::from_str(cmd_json) {
            Ok(c) => c,
            Err(err) => return err_json("invalid_request", &err.to_string()),
        };
        let Ok(mut store) = self.inner.lock() else {
            return err_json("lock_poisoned", "BarkDeliveryStore mutex poisoned");
        };
        match cmd {
            BarkDeliveryStoreCommand::Status => ok_json(json!({
                "needsBaseline": store.needs_baseline(),
                "hasPersistenceError": store.has_persistence_error(),
            })),
            BarkDeliveryStoreCommand::Reserve {
                identity,
                now,
                protected,
            } => {
                let protected_set: BTreeSet<BarkEventIdentity> = protected.into_iter().collect();
                ok_json(store.reserve(identity, now, &protected_set))
            }
            BarkDeliveryStoreCommand::MarkAccepted { identity, now } => {
                store.mark_accepted(&identity, now);
                ok_json(true)
            }
            BarkDeliveryStoreCommand::EstablishBaseline { identities, now } => {
                ok_json(store.establish_baseline(&identities, now))
            }
        }
    }
}

fn map_runtime_result(res: Result<(), RuntimeError>) -> String {
    match res {
        Ok(()) => ok_json(true),
        Err(err) => runtime_err_json(&err),
    }
}

fn runtime_err_json(err: &RuntimeError) -> String {
    let code = match err {
        RuntimeError::TransportUnavailable => "transport_unavailable",
        RuntimeError::NotInitialized => "not_initialized",
        RuntimeError::RemoteError(_) => "remote_error",
        RuntimeError::InvalidLine => "invalid_line",
        RuntimeError::AlreadyStarted => "already_started",
        RuntimeError::Io(_) => "io_error",
    };
    err_json(code, &err.to_string())
}
