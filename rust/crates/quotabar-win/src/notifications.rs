//! Notification routing, quota experience/warning orchestration, message center storage,
//! and background Bark mobile push delivery built directly on `quotabar-policy` & `quotabar-store`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, mpsc};
use std::thread;

use quotabar_model::{CodexDisplayLanguage, TimeZoneOffset, UtcTimestamp};
use quotabar_policy::{
    BarkEventIdentity, BarkPayload, BarkPreferences, BarkResponse, ExperienceCopy,
    ExperienceNotification, ExperienceNotificationKind, ExperienceNotificationQueue,
    LegacyNotificationPreferences, MessageCenterKey, MessageCenterRecord, NotificationCategory,
    NotificationChannel, NotificationDecision, NotificationDeliverySnapshot, NotificationPolicy,
    NotificationPolicyPreferences, NotificationPresentationPreferences,
    NotificationPresentationState, QuotaExperienceEngine, QuotaExperiencePreferences,
    QuotaObservation, QuotaWarningEngine, QuotaWarningState,
};
use quotabar_runtime::RestrictedHttpClient;
use quotabar_store::{
    BarkDeliveryStore, MessageCenterStore, NotificationPolicyStore, QuotaExperienceStore,
    QuotaWarningStore, unique_token,
};

use crate::health::now_utc;
use crate::paths::WindowsAppPaths;
use crate::secrets::{BarkSecretState, BarkSecretStore};

/// Official Bark push endpoint (`https://api.day.app/push`).
pub const BARK_PUSH_ENDPOINT: &str = "https://api.day.app/push";

/// Status of the Bark mobile push integration displayed in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarkStatus {
    /// No Device Key configured yet.
    NotConfigured,
    /// Valid Device Key saved in Windows Credential Manager.
    Configured,
    /// Windows Credential Manager unavailable or secret corrupted.
    StorageUnavailable,
    /// Push request currently in flight.
    Sending,
    /// Bark service accepted the latest push.
    Accepted,
    /// Bark service rejected the payload or key.
    Rejected,
    /// Transport failure or indeterminate outcome.
    Unknown,
    /// User entered an invalid Device Key (e.g. full URL).
    InvalidKey,
    /// Delivery history persistence failed; automatic delivery paused.
    PersistenceUnavailable,
    /// Delivery history recovered; user must re-enable to resume pushes.
    HistoryRecovery,
}

/// Asynchronous result returned from the Bark background push worker thread.
#[derive(Debug, Clone)]
pub struct BarkSendOutcome {
    /// Event identity (`None` for explicit test push).
    pub identity: Option<BarkEventIdentity>,
    /// Configuration generation at the time the push was queued.
    pub generation: String,
    /// Classified Bark HTTP/JSON response.
    pub response: BarkResponse,
    /// Timestamp when the push completed.
    pub completed_at: UtcTimestamp,
}

/// Pluggable Bark push transport (production uses [`RestrictedHttpClient`]).
pub trait BarkPushTransport: Send + Sync {
    /// Sends an encoded Bark JSON payload to [`BARK_PUSH_ENDPOINT`].
    fn send(&self, payload: &[u8]) -> BarkResponse;
}

/// Production Bark transport backed by [`RestrictedHttpClient`].
#[derive(Debug, Default)]
pub struct ProductionBarkTransport {
    client: RestrictedHttpClient,
}

impl ProductionBarkTransport {
    /// Creates a production HTTPS-only Bark transport.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            client: RestrictedHttpClient::new(),
        }
    }
}

impl BarkPushTransport for ProductionBarkTransport {
    fn send(&self, payload: &[u8]) -> BarkResponse {
        self.client.send_bark_push(BARK_PUSH_ENDPOINT, payload)
    }
}

/// Bark mobile push controller managing credential checks, deduplication, and background sends.
pub struct BarkController {
    secrets: Arc<dyn BarkSecretStore>,
    transport: Arc<dyn BarkPushTransport>,
    deliveries: BarkDeliveryStore,
    preferences: BarkPreferences,
    status: BarkStatus,
    last_operation: Option<UtcTimestamp>,
    has_key: bool,
    testing: bool,
    in_flight: usize,
    known: BTreeSet<BarkEventIdentity>,
    outcome_tx: mpsc::Sender<BarkSendOutcome>,
    outcome_rx: mpsc::Receiver<BarkSendOutcome>,
}

impl BarkController {
    /// Initializes the Bark controller from persisted delivery state and preferences.
    #[must_use]
    pub fn new(
        secrets: Arc<dyn BarkSecretStore>,
        transport: Arc<dyn BarkPushTransport>,
        deliveries_path: &std::path::Path,
        preferences: BarkPreferences,
    ) -> (Self, bool) {
        let deliveries = BarkDeliveryStore::open(deliveries_path);
        let mut prefs = preferences.validated("default");
        let (outcome_tx, outcome_rx) = mpsc::channel();
        let mut controller = Self {
            secrets,
            transport,
            deliveries,
            preferences: prefs.clone(),
            status: BarkStatus::NotConfigured,
            last_operation: None,
            has_key: false,
            testing: false,
            in_flight: 0,
            known: BTreeSet::new(),
            outcome_tx,
            outcome_rx,
        };
        controller.refresh_secret_status();
        let mut needs_pref_save = false;
        if controller.deliveries.needs_baseline() {
            prefs.enabled = false;
            controller.preferences = prefs;
            controller.status = BarkStatus::HistoryRecovery;
            needs_pref_save = true;
        }
        (controller, needs_pref_save)
    }

    /// Current Bark preferences.
    #[must_use]
    pub const fn preferences(&self) -> &BarkPreferences {
        &self.preferences
    }

    /// Current UI status.
    #[must_use]
    pub const fn status(&self) -> BarkStatus {
        self.status
    }

    /// Timestamp of the most recent status update.
    #[must_use]
    pub const fn last_operation(&self) -> Option<UtcTimestamp> {
        self.last_operation
    }

    /// Whether a valid Device Key is stored in secure storage.
    #[must_use]
    pub const fn has_key(&self) -> bool {
        self.has_key
    }

    /// Whether an explicit test push is currently in flight.
    #[must_use]
    pub const fn is_testing(&self) -> bool {
        self.testing
    }

    /// Refreshes secret availability from Windows Credential Manager.
    pub fn refresh_secret_status(&mut self) {
        let secret = self.secrets.read();
        self.has_key = matches!(secret, BarkSecretState::Available(_));
        if self.in_flight > 0 || self.testing {
            return;
        }
        self.status = match secret {
            BarkSecretState::Available(_) => BarkStatus::Configured,
            BarkSecretState::Missing => BarkStatus::NotConfigured,
            BarkSecretState::Unavailable => BarkStatus::StorageUnavailable,
        };
    }

    /// Reads the Device Key on explicit user reveal request; never caches the plaintext secret.
    pub fn reveal_key(&mut self, now: UtcTimestamp) -> Option<String> {
        match self.secrets.read() {
            BarkSecretState::Available(key) => Some(key),
            BarkSecretState::Missing => {
                self.set_status(BarkStatus::NotConfigured, now);
                None
            }
            BarkSecretState::Unavailable => {
                self.set_status(BarkStatus::StorageUnavailable, now);
                None
            }
        }
    }

    /// Validates and saves a new Device Key, rotating configuration generation and establishing baseline.
    pub fn save_key(&mut self, draft: &str, now: UtcTimestamp) -> bool {
        if !BarkPayload::is_valid_device_key(draft) {
            self.set_status(BarkStatus::InvalidKey, now);
            return false;
        }
        if !self.secrets.write(draft.trim()) {
            self.set_status(BarkStatus::StorageUnavailable, now);
            return false;
        }
        self.has_key = true;
        self.preferences.configuration_generation = unique_token();
        if !self
            .deliveries
            .establish_baseline(&self.known.iter().cloned().collect::<Vec<_>>(), now)
        {
            self.preferences.enabled = false;
            self.set_status(BarkStatus::PersistenceUnavailable, now);
            return false;
        }
        self.set_status(BarkStatus::Configured, now);
        true
    }

    /// Clears the saved Device Key and disables mobile push.
    pub fn clear_key(&mut self, now: UtcTimestamp) -> bool {
        let cleared = self.secrets.clear();
        self.preferences.enabled = false;
        self.preferences.configuration_generation = unique_token();
        self.has_key = !cleared;
        let _ = self
            .deliveries
            .establish_baseline(&self.known.iter().cloned().collect::<Vec<_>>(), now);
        self.set_status(
            if cleared {
                BarkStatus::NotConfigured
            } else {
                BarkStatus::StorageUnavailable
            },
            now,
        );
        cleared
    }

    /// Enables or disables Bark mobile push delivery.
    pub fn set_enabled(&mut self, enabled: bool, now: UtcTimestamp) -> bool {
        if enabled {
            self.refresh_secret_status();
            if !self.has_key {
                return false;
            }
        }
        if self.preferences.enabled == enabled {
            return true;
        }
        self.preferences.enabled = enabled;
        self.preferences.configuration_generation = unique_token();
        if !self
            .deliveries
            .establish_baseline(&self.known.iter().cloned().collect::<Vec<_>>(), now)
        {
            self.preferences.enabled = false;
            self.set_status(BarkStatus::PersistenceUnavailable, now);
            return false;
        }
        true
    }

    /// Enqueues a production notification for asynchronous Bark push delivery.
    pub fn enqueue(&mut self, message: &ExperienceNotification, now: UtcTimestamp) -> bool {
        if message.kind == ExperienceNotificationKind::Test || !message.is_valid(now) {
            return false;
        }
        let identity = BarkEventIdentity::new(&message.id, &message.reminder_generation);
        if self.known.len() < 256 {
            self.known.insert(identity.clone());
        }
        if self.deliveries.needs_baseline() {
            let _ = self
                .deliveries
                .establish_baseline(&self.known.iter().cloned().collect::<Vec<_>>(), now);
            return false;
        }
        if !self.preferences.enabled || !self.has_key || self.in_flight >= 32 {
            return false;
        }
        if !self.deliveries.reserve(identity.clone(), now, &self.known) {
            if self.deliveries.has_persistence_error() {
                self.set_status(BarkStatus::PersistenceUnavailable, now);
            }
            return false;
        }
        let BarkSecretState::Available(key) = self.secrets.read() else {
            self.set_status(BarkStatus::StorageUnavailable, now);
            return false;
        };
        let Ok(payload) = BarkPayload::encode(&key, &message.title, &message.body) else {
            self.set_status(BarkStatus::InvalidKey, now);
            return false;
        };

        self.in_flight = self.in_flight.saturating_add(1);
        self.set_status(BarkStatus::Sending, now);
        let transport = Arc::clone(&self.transport);
        let tx = self.outcome_tx.clone();
        let generation = self.preferences.configuration_generation.clone();
        let _ = thread::Builder::new()
            .name("quotabar-bark-push".to_owned())
            .spawn(move || {
                let response = transport.send(&payload);
                let _ = tx.send(BarkSendOutcome {
                    identity: Some(identity),
                    generation,
                    response,
                    completed_at: now_utc(),
                });
            });
        true
    }

    /// Sends an explicit sample Bark test push asynchronously.
    pub fn send_test(&mut self, title: &str, body: &str, now: UtcTimestamp) -> bool {
        if self.testing {
            return false;
        }
        let BarkSecretState::Available(key) = self.secrets.read() else {
            self.set_status(BarkStatus::StorageUnavailable, now);
            return false;
        };
        let Ok(payload) = BarkPayload::encode(&key, title, body) else {
            self.set_status(BarkStatus::InvalidKey, now);
            return false;
        };
        self.testing = true;
        self.set_status(BarkStatus::Sending, now);
        let transport = Arc::clone(&self.transport);
        let tx = self.outcome_tx.clone();
        let generation = self.preferences.configuration_generation.clone();
        let _ = thread::Builder::new()
            .name("quotabar-bark-test".to_owned())
            .spawn(move || {
                let response = transport.send(&payload);
                let _ = tx.send(BarkSendOutcome {
                    identity: None,
                    generation,
                    response,
                    completed_at: now_utc(),
                });
            });
        true
    }

    /// Drains any completed background Bark sends and returns accepted event identities.
    pub fn poll_outcomes(&mut self) -> Vec<BarkEventIdentity> {
        let mut accepted = Vec::new();
        while let Ok(outcome) = self.outcome_rx.try_recv() {
            if outcome.identity.is_none() {
                self.testing = false;
            } else {
                self.in_flight = self.in_flight.saturating_sub(1);
            }
            if outcome.generation == self.preferences.configuration_generation {
                if let Some(ref identity) = outcome.identity
                    && outcome.response == BarkResponse::Accepted
                {
                    self.deliveries
                        .mark_accepted(identity, outcome.completed_at);
                    accepted.push(identity.clone());
                }
                self.set_status(map_bark_response(outcome.response), outcome.completed_at);
            }
        }
        accepted
    }

    fn set_status(&mut self, status: BarkStatus, now: UtcTimestamp) {
        self.status = status;
        self.last_operation = Some(now);
    }
}

const fn map_bark_response(resp: BarkResponse) -> BarkStatus {
    match resp {
        BarkResponse::Accepted => BarkStatus::Accepted,
        BarkResponse::Rejected => BarkStatus::Rejected,
        BarkResponse::Unknown => BarkStatus::Unknown,
    }
}

/// Outbound presentation actions emitted by [`NotificationHub`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationEffect {
    /// Display or refresh the character notification bubble.
    ShowBubble(ExperienceNotification),
    /// Hide the character notification bubble.
    HideBubble,
    /// Display a Windows system tray balloon notification.
    ShowSystemBalloon {
        /// Notification ID for click routing.
        id: String,
        /// Balloon title.
        title: String,
        /// Balloon body text.
        body: String,
    },
    /// Trigger the floating badge recovery celebration animation.
    Celebrate,
    /// Cancel any active celebration animation.
    CancelCelebration,
}

/// Unified notification router, message center, experience/warning engine, and Bark hub.
#[allow(clippy::struct_excessive_bools)]
pub struct NotificationHub {
    policy_store: NotificationPolicyStore,
    policy_legacy: Option<LegacyNotificationPreferences>,
    policy_active: bool,
    policy_load_failed: bool,
    policy_error: bool,
    policy_failure: Option<String>,
    policy: NotificationPolicyPreferences,

    message_store: MessageCenterStore,
    current_epoch: String,

    experience_store: QuotaExperienceStore,
    experience_engine: QuotaExperienceEngine,
    warning_store: QuotaWarningStore,
    warning_engine: QuotaWarningEngine,
    warning_categories: BTreeSet<NotificationCategory>,
    bank_hours: Option<BTreeSet<i32>>,
    last_observation: Option<QuotaObservation>,
    sequence: i64,
    storage_ready: bool,
    experience_status_warning: Option<String>,

    presentation_prefs: NotificationPresentationPreferences,
    presentation_state: NotificationPresentationState,
    bubble_timer: Option<BubbleTimer>,
    system_queue: ExperienceNotificationQueue,
    messages: BTreeMap<String, ExperienceNotification>,
    snapshots: BTreeMap<BarkEventIdentity, NotificationDeliverySnapshot>,
    snapshot_order: VecDeque<BarkEventIdentity>,
    previews: BTreeSet<String>,
    consumed: BTreeSet<String>,
    can_present: bool,
    bubble_temporarily_hidden: bool,
    active_system_id: Option<String>,

    /// Bark mobile push controller.
    pub bark: BarkController,
}

impl NotificationHub {
    /// Initializes all notification stores and engines from `paths`.
    #[must_use]
    pub fn new(
        paths: &WindowsAppPaths,
        presentation_prefs: NotificationPresentationPreferences,
        experience_prefs: QuotaExperiencePreferences,
        bark_prefs: BarkPreferences,
        legacy: Option<LegacyNotificationPreferences>,
        secrets: Arc<dyn BarkSecretStore>,
        bark_transport: Arc<dyn BarkPushTransport>,
    ) -> (Self, bool) {
        let mut policy_store = NotificationPolicyStore::new(paths.notification_policy());
        let (policy, policy_active, policy_load_failed, policy_error, policy_failure) =
            match policy_store.load_or_migrate(legacy) {
                Ok(p) => (p, true, false, policy_store.corrupted(), None),
                Err(err) => (
                    NotificationPolicyPreferences::new(),
                    false,
                    true,
                    true,
                    Some(err.to_string()),
                ),
            };

        let message_store = MessageCenterStore::open(paths.message_center());
        let mut experience_store = QuotaExperienceStore::new(paths.experience_state());
        let exp_state = experience_store.load();
        let current_epoch = exp_state.epoch.clone();
        let mut experience_engine =
            QuotaExperienceEngine::new(exp_state, experience_store.corrupted());
        experience_engine.configure(experience_prefs);

        let warning_store = QuotaWarningStore::new(paths.warning_state());
        let warning_engine = QuotaWarningEngine::new(warning_store.load());

        let (bark, bark_pref_changed) = BarkController::new(
            secrets,
            bark_transport,
            &paths.bark_deliveries(),
            bark_prefs,
        );

        let mut hub = Self {
            policy_store,
            policy_legacy: legacy,
            policy_active,
            policy_load_failed,
            policy_error,
            policy_failure,
            policy,
            message_store,
            current_epoch,
            experience_store,
            experience_engine,
            warning_store,
            warning_engine,
            warning_categories: BTreeSet::new(),
            bank_hours: None,
            last_observation: None,
            sequence: 0,
            storage_ready: true,
            experience_status_warning: None,
            presentation_prefs,
            presentation_state: NotificationPresentationState::new(),
            bubble_timer: None,
            system_queue: ExperienceNotificationQueue::new(),
            messages: BTreeMap::new(),
            snapshots: BTreeMap::new(),
            snapshot_order: VecDeque::new(),
            previews: BTreeSet::new(),
            consumed: BTreeSet::new(),
            can_present: false,
            bubble_temporarily_hidden: false,
            active_system_id: None,
            bark,
        };
        hub.sync_experience_configuration(experience_prefs);
        hub.persist_experience();
        (hub, bark_pref_changed)
    }

    /// Current notification policy matrix preferences.
    #[must_use]
    pub const fn policy(&self) -> &NotificationPolicyPreferences {
        &self.policy
    }

    /// Whether the policy matrix is active.
    #[must_use]
    pub const fn policy_active(&self) -> bool {
        self.policy_active
    }

    /// Whether loading `notification-policy.json` failed (read-only mode).
    #[must_use]
    pub const fn policy_load_failed(&self) -> bool {
        self.policy_load_failed
    }

    /// Whether the policy store reported a read/write error or corruption.
    #[must_use]
    pub const fn policy_error(&self) -> bool {
        self.policy_error
    }

    /// Optional policy failure message.
    #[must_use]
    pub fn policy_failure(&self) -> Option<&str> {
        self.policy_failure.as_deref()
    }

    /// Current authentication epoch string.
    #[must_use]
    pub fn current_epoch(&self) -> &str {
        &self.current_epoch
    }

    /// Message center history records (newest first).
    #[must_use]
    pub fn message_history(&self) -> &[MessageCenterRecord] {
        self.message_store.records()
    }

    /// Total unread message count.
    #[must_use]
    pub fn unread_count(&self) -> usize {
        self.message_store.unread_count()
    }

    /// Optional message storage error string.
    #[must_use]
    pub fn message_storage_error(&self) -> Option<&str> {
        self.message_store.error()
    }

    /// Whether some captured messages have not yet been flushed to disk.
    #[must_use]
    pub fn has_unpersisted_messages(&self) -> bool {
        self.message_store.has_unpersisted_messages()
    }

    /// Whether a specific message record is durably persisted.
    #[must_use]
    pub fn is_message_persisted(&self, key: &MessageCenterKey) -> bool {
        self.message_store.is_persisted(key)
    }

    /// Currently active bubble notification ID, if any.
    #[must_use]
    pub fn active_bubble_id(&self) -> Option<&str> {
        self.presentation_state.active_id()
    }

    /// Optional warning message from experience/reminder persistence.
    #[must_use]
    pub fn experience_status_warning(&self) -> Option<&str> {
        self.experience_status_warning.as_deref()
    }

    /// Whether update notifications are enabled by the active policy or legacy preference.
    #[must_use]
    pub fn update_reminders_enabled(&self, legacy_update_reminders: bool) -> bool {
        if self.policy_active {
            self.policy
                .rules
                .get(&NotificationCategory::UpdateAvailable)
                .is_some_and(|channels| !channels.is_empty())
        } else {
            legacy_update_reminders
        }
    }

    /// Retries loading `notification-policy.json`.
    pub fn retry_policy(&mut self, experience_prefs: QuotaExperiencePreferences) -> bool {
        match self.policy_store.load_or_migrate(self.policy_legacy) {
            Ok(p) => {
                self.policy = p;
                self.policy_active = true;
                self.policy_load_failed = false;
                self.policy_error = self.policy_store.corrupted();
                self.policy_failure = None;
                self.sync_experience_configuration(experience_prefs);
                true
            }
            Err(err) => {
                self.policy_load_failed = true;
                self.policy_error = true;
                self.policy_failure = Some(err.to_string());
                false
            }
        }
    }

    /// Persists and applies updated [`NotificationPolicyPreferences`].
    pub fn configure_policy(
        &mut self,
        value: NotificationPolicyPreferences,
        experience_prefs: QuotaExperiencePreferences,
        now: UtcTimestamp,
    ) -> (bool, Vec<NotificationEffect>) {
        if self.policy_load_failed {
            return (false, Vec::new());
        }
        if let Err(err) = self.policy_store.save(&value) {
            self.policy_error = true;
            self.policy_failure = Some(err.to_string());
            return (false, Vec::new());
        }
        self.policy_error = false;
        self.policy_failure = None;
        self.policy_active = true;
        self.policy = value;
        for snap in self.snapshots.values_mut() {
            snap.restrict(&self.policy, now);
        }
        let mut effects = Vec::new();
        let active_id = self.presentation_state.active_id().map(str::to_owned);
        if let Some(id) = active_id
            && let Some(msg) = self.messages.get(&id)
            && !self.previews.contains(&id)
            && !self.channel_allowed(msg, NotificationChannel::Bubble, now)
        {
            self.presentation_state.dismiss(&id, false);
            effects.push(NotificationEffect::HideBubble);
        }
        self.sync_experience_configuration(experience_prefs);
        effects.extend(self.dispatch_all(now));
        (true, effects)
    }

    /// Toggles a master channel switch (`Bubble`, `System`, `Mobile`) atomically with Bark state.
    pub fn set_channel_enabled(
        &mut self,
        channel: NotificationChannel,
        enabled: bool,
        experience_prefs: QuotaExperiencePreferences,
        now: UtcTimestamp,
    ) -> (bool, Vec<NotificationEffect>) {
        if self.policy_load_failed {
            return (false, Vec::new());
        }
        let old_mobile = self.bark.preferences().enabled;
        if channel == NotificationChannel::Mobile && !self.bark.set_enabled(enabled, now) {
            return (false, Vec::new());
        }
        let mut next = self.policy.clone();
        if enabled {
            next.enabled_channels.insert(channel);
        } else {
            next.enabled_channels.remove(&channel);
        }
        let (saved, effects) = self.configure_policy(next, experience_prefs, now);
        if !saved && channel == NotificationChannel::Mobile {
            let _ = self.bark.set_enabled(old_mobile, now);
        }
        (saved, effects)
    }

    /// Updates presentation preferences and synchronizes experience/warning engines.
    pub fn configure_preferences(
        &mut self,
        presentation: NotificationPresentationPreferences,
        experience_prefs: QuotaExperiencePreferences,
    ) -> Vec<NotificationEffect> {
        self.presentation_prefs = presentation;
        self.sync_experience_configuration(experience_prefs);
        if !self.experience_engine.preferences().celebration {
            return vec![NotificationEffect::CancelCelebration];
        }
        Vec::new()
    }

    /// Updates whether the desktop environment currently allows presenting a floating bubble.
    pub fn update_environment(
        &mut self,
        can_present: bool,
        now: UtcTimestamp,
    ) -> Vec<NotificationEffect> {
        self.can_present = can_present;
        if !can_present {
            if self.presentation_state.active_id().is_some() && !self.bubble_temporarily_hidden {
                self.bubble_temporarily_hidden = true;
                return vec![NotificationEffect::HideBubble];
            }
            return Vec::new();
        }
        if self.bubble_temporarily_hidden
            && let Some(id) = self.presentation_state.active_id()
            && let Some(msg) = self.messages.get(id).cloned()
        {
            self.bubble_temporarily_hidden = false;
            return vec![NotificationEffect::ShowBubble(msg)];
        }
        if self.presentation_state.active_id().is_none() {
            self.bubble_temporarily_hidden = false;
        }
        self.dispatch_bubble(now)
    }

    /// Resets experience/warning baselines (e.g. on sleep, reload, or error).
    pub fn reset_baseline(&mut self, preserve_active: bool) -> Vec<NotificationEffect> {
        let preserve_id = if preserve_active {
            self.presentation_state.active_id().map(str::to_owned)
        } else {
            None
        };
        let had_active = self.presentation_state.active_id().is_some();
        self.presentation_state
            .cancel(&self.current_epoch, preserve_id.as_deref());
        self.system_queue.cancel(&self.current_epoch);
        self.experience_engine.reset_baseline();
        self.warning_engine.reset_baseline();
        self.last_observation = None;
        let mut effects = vec![NotificationEffect::CancelCelebration];
        if had_active && self.presentation_state.active_id().is_none() {
            effects.push(NotificationEffect::HideBubble);
        }
        effects
    }

    /// Rotates authentication epoch on logout / account switch.
    pub fn clear_account(&mut self) -> Vec<NotificationEffect> {
        let had_active = self.presentation_state.active_id().is_some();
        self.presentation_state.cancel(&self.current_epoch, None);
        self.system_queue.cancel(&self.current_epoch);
        let next_epoch = unique_token();
        self.experience_engine.rotate_epoch(next_epoch.clone());
        self.current_epoch = next_epoch;
        self.warning_engine = QuotaWarningEngine::new(QuotaWarningState::default());
        self.sequence = 0;
        self.last_observation = None;
        self.persist_experience();
        let mut effects = vec![NotificationEffect::CancelCelebration];
        if had_active {
            effects.push(NotificationEffect::HideBubble);
        }
        effects
    }

    /// Processes a freshly decoded [`QuotaObservation`] through experience & warning engines.
    #[allow(clippy::too_many_lines)]
    pub fn observe_quota(
        &mut self,
        mut observation: QuotaObservation,
        experience_prefs: QuotaExperiencePreferences,
        language: CodexDisplayLanguage,
        tz: TimeZoneOffset,
        now: UtcTimestamp,
    ) -> Vec<NotificationEffect> {
        self.sync_experience_configuration(experience_prefs);
        self.sequence = self.sequence.saturating_add(1);
        observation.epoch = self.current_epoch.clone();
        observation.sequence = self.sequence;
        self.last_observation = Some(observation.clone());
        self.presentation_state.observe_quota(&observation, now);

        let bank_stages = if self.policy_active {
            self.policy.configured_bank_hours()
        } else {
            QuotaExperienceEngine::DEFAULT_BANK_THRESHOLDS.to_vec()
        };
        let exp_update = self
            .experience_engine
            .observe(&observation, now, &bank_stages);

        let warnings = if self.policy_active {
            let thresholds = self.policy.configured_low_thresholds();
            self.warning_engine.observe(&observation, &thresholds, now)
        } else {
            Vec::new()
        };
        let recovery_refs: Vec<&str> = exp_update.recoveries.iter().map(String::as_str).collect();
        self.warning_engine.confirm_recovery(&recovery_refs);

        if !self.persist_experience() {
            return Vec::new();
        }

        let copy = ExperienceCopy::new(language);
        let mut effects = Vec::new();

        for warning in warnings {
            let title = if warning.category == NotificationCategory::QuotaLow {
                copy.text("Quota low", "额度偏低", "額度偏低")
            } else {
                copy.text("Quota depleted", "额度已耗尽", "額度已耗盡")
            };
            let body = copy.recovery_body(&observation.quota);
            let mut msg = ExperienceNotification::new(
                format!("quotabar-warning-{}", warning.incident_id),
                ExperienceNotificationKind::Recovery,
                Some(self.current_epoch.clone()),
                title,
                body,
                now,
            );
            msg.valid_until = Some(now.add_secs(120));
            msg.category = Some(warning.category);
            msg.reminder_threshold = Some(warning.threshold);
            effects.extend(self.enqueue(msg, false, now));
        }

        if !exp_update.recoveries.is_empty() {
            if self.experience_engine.preferences().celebration {
                effects.push(NotificationEffect::Celebrate);
            }
            let allow_recovery = if self.policy_active {
                self.has_rule(NotificationCategory::QuotaRecovered)
            } else {
                self.experience_engine
                    .preferences()
                    .recovery_notification_enabled()
            };
            if allow_recovery {
                let mut msg = ExperienceNotification::new(
                    format!("quotabar-{}", unique_token()),
                    ExperienceNotificationKind::Recovery,
                    Some(self.current_epoch.clone()),
                    copy.text("Quota restored", "额度已恢复", "額度已恢復"),
                    copy.recovery_body(&observation.quota),
                    now,
                );
                msg.category = self
                    .policy_active
                    .then_some(NotificationCategory::QuotaRecovered);
                effects.extend(self.enqueue(msg, false, now));
            }
        }

        if self.policy_active {
            for stage in self.policy.configured_bank_hours() {
                let events: Vec<_> = exp_update
                    .bank
                    .iter()
                    .filter(|e| e.stage == stage)
                    .cloned()
                    .collect();
                if !events.is_empty() {
                    let min_expiry = events.iter().map(|e| e.expires_at).min();
                    let body = copy.bank_body(&events, tz);
                    let mut msg = ExperienceNotification::new(
                        format!("quotabar-{}", unique_token()),
                        ExperienceNotificationKind::Bank,
                        Some(self.current_epoch.clone()),
                        copy.text(
                            "Bank credits expiring",
                            "Bank 权益即将到期",
                            "Bank 權益即將到期",
                        ),
                        body,
                        now,
                    );
                    msg.valid_until = min_expiry.map(|exp| {
                        let cap = now.add_secs(120);
                        if exp.as_millis() < cap.as_millis() {
                            exp
                        } else {
                            cap
                        }
                    });
                    msg.category = Some(if stage == 24 {
                        NotificationCategory::BankExpiring24h
                    } else {
                        NotificationCategory::BankExpiring72h
                    });
                    msg.reminder_threshold = Some(stage);
                    effects.extend(self.enqueue(msg, false, now));
                }
            }
        } else if !exp_update.bank.is_empty() {
            let min_expiry = exp_update.bank.iter().map(|e| e.expires_at).min();
            let body = copy.bank_body(&exp_update.bank, tz);
            let mut msg = ExperienceNotification::new(
                format!("quotabar-{}", unique_token()),
                ExperienceNotificationKind::Bank,
                Some(self.current_epoch.clone()),
                copy.text(
                    "Bank credits expiring",
                    "Bank 权益即将到期",
                    "Bank 權益即將到期",
                ),
                body,
                now,
            );
            msg.valid_until = min_expiry;
            effects.extend(self.enqueue(msg, false, now));
        }

        effects
    }

    /// Enqueues a software update reminder notification.
    pub fn enqueue_update_reminder(
        &mut self,
        version: &str,
        title: String,
        body: String,
        generation: String,
        now: UtcTimestamp,
    ) -> Vec<NotificationEffect> {
        let mut msg = ExperienceNotification::new(
            format!("update-{version}"),
            ExperienceNotificationKind::Update,
            None,
            title,
            body,
            now,
        );
        msg.reminder_generation = generation;
        msg.category = self
            .policy_active
            .then_some(NotificationCategory::UpdateAvailable);
        self.enqueue(msg, false, now)
    }

    /// Cancels a previously queued or displayed notification by ID.
    pub fn cancel_message(&mut self, id: &str) -> Vec<NotificationEffect> {
        let was_active = self.presentation_state.active_id() == Some(id);
        self.presentation_state.forget(id);
        self.messages.remove(id);
        self.previews.remove(id);
        if was_active {
            vec![NotificationEffect::HideBubble]
        } else {
            Vec::new()
        }
    }

    /// Sends a sample test notification across all enabled channels (does not pollute history).
    pub fn send_test_notification(
        &mut self,
        title: &str,
        body: &str,
        now: UtcTimestamp,
    ) -> Vec<NotificationEffect> {
        if self.policy_active && self.policy.enabled_channels.is_empty() {
            return Vec::new();
        }
        let mut msg = ExperienceNotification::new(
            format!("channel-test-{}", unique_token()),
            ExperienceNotificationKind::Test,
            None,
            title,
            body,
            now,
        );
        msg.valid_until = Some(now.add_secs(30));
        if self.policy_active
            && self
                .policy
                .enabled_channels
                .contains(&NotificationChannel::Mobile)
        {
            let _ = self.bark.send_test(title, body, now);
        }
        self.enqueue(msg, false, now)
    }

    /// Previews a character bubble immediately if the floating bar is visible and unobstructed.
    pub fn preview_bubble(
        &mut self,
        title: String,
        body: String,
        now: UtcTimestamp,
    ) -> (bool, Vec<NotificationEffect>) {
        if !self.can_present || self.presentation_state.active_id().is_some() {
            return (false, Vec::new());
        }
        self.presentation_state.suspend();
        let id = format!("preview-{}", unique_token());
        self.previews.insert(id.clone());
        let msg = ExperienceNotification::new(
            id.clone(),
            ExperienceNotificationKind::Test,
            None,
            title,
            body,
            now,
        );
        let effects = self.enqueue(msg, true, now);
        (
            self.presentation_state.active_id() == Some(id.as_str()),
            effects,
        )
    }

    /// Acknowledges/dismisses the active bubble notification and marks its history record read.
    pub fn acknowledge_bubble(
        &mut self,
        id: &str,
        delivery_token: Option<&str>,
        now: UtcTimestamp,
    ) -> Vec<NotificationEffect> {
        if let Some(msg) = self.messages.get(id).cloned() {
            if let Some(tok) = delivery_token
                && msg.delivery_token.as_deref() != Some(tok)
            {
                return Vec::new();
            }
            if msg.kind != ExperienceNotificationKind::Test && !self.previews.contains(id) {
                let key = MessageCenterKey::new(
                    msg.id.clone(),
                    msg.reminder_generation.clone(),
                    msg.epoch.clone(),
                );
                let _ = self.message_store.mark_read(&key, now.as_millis());
            }
            self.consumed.insert(id.to_owned());
        }
        let was_active = self.presentation_state.active_id() == Some(id);
        self.presentation_state.dismiss(id, true);
        self.previews.remove(id);
        let mut effects = Vec::new();
        if was_active {
            effects.push(NotificationEffect::HideBubble);
        }
        effects.extend(self.dispatch_bubble(now));
        effects
    }

    /// Activates the primary action on a bubble notification, dismissing it and returning its kind.
    pub fn activate_bubble(
        &mut self,
        id: &str,
        delivery_token: Option<&str>,
        now: UtcTimestamp,
    ) -> (Option<ExperienceNotificationKind>, Vec<NotificationEffect>) {
        let kind = self.messages.get(id).map(|m| m.kind);
        let effects = self.acknowledge_bubble(id, delivery_token, now);
        (kind, effects)
    }

    /// Marks a single message center record read and dismisses any matching live bubble.
    pub fn mark_message_read(
        &mut self,
        key: &MessageCenterKey,
        now: UtcTimestamp,
    ) -> (bool, Vec<NotificationEffect>) {
        let saved = self.message_store.mark_read(key, now.as_millis());
        let mut effects = Vec::new();
        if saved
            && let Some(live) = self.messages.get(&key.id)
            && live.reminder_generation == key.generation
            && live.epoch == key.epoch
        {
            self.consumed.insert(key.id.clone());
            let was_active = self.presentation_state.active_id() == Some(key.id.as_str());
            self.presentation_state.dismiss(&key.id, true);
            if was_active {
                effects.push(NotificationEffect::HideBubble);
            }
        }
        (saved, effects)
    }

    /// Marks all message center records read and dismisses live bubbles.
    pub fn mark_all_messages_read(&mut self, now: UtcTimestamp) -> (bool, Vec<NotificationEffect>) {
        let saved = self.message_store.mark_all_read(now.as_millis());
        let mut effects = Vec::new();
        if saved {
            let keys: BTreeSet<MessageCenterKey> = self
                .message_store
                .records()
                .iter()
                .map(|r| r.key.clone())
                .collect();
            let had_active = self.presentation_state.active_id().is_some();
            for live in self.messages.values() {
                let k = MessageCenterKey::new(
                    live.id.clone(),
                    live.reminder_generation.clone(),
                    live.epoch.clone(),
                );
                if keys.contains(&k) {
                    self.consumed.insert(live.id.clone());
                    self.presentation_state.dismiss(&live.id, true);
                }
            }
            if had_active {
                effects.push(NotificationEffect::HideBubble);
            }
        }
        (saved, effects)
    }

    /// Deletes a single message center record.
    pub fn delete_message(&mut self, key: &MessageCenterKey) -> bool {
        self.message_store.delete(key)
    }

    /// Clears all read messages from message center history.
    pub fn clear_read_messages(&mut self) -> bool {
        self.message_store.clear_read()
    }

    /// Retries loading/persisting message center storage after an I/O failure.
    pub fn retry_message_storage(&mut self) -> bool {
        self.message_store.reload()
    }

    /// Pauses the visible bubble's timeout while the pointer is over it.
    pub fn set_interacting(&mut self, interacting: bool, now: UtcTimestamp) {
        self.bubble_timer = match (self.bubble_timer, interacting) {
            (Some(BubbleTimer::Running(deadline)), true) => Some(BubbleTimer::Paused(
                deadline.saturating_sub(now.as_millis()),
            )),
            (Some(BubbleTimer::Paused(remaining)), false) => Some(BubbleTimer::Running(
                now.as_millis().saturating_add(remaining),
            )),
            (timer, _) => timer,
        };
    }

    /// Advances bubble timers and drains completed Bark sends.
    pub fn tick(&mut self, now: UtcTimestamp) -> Vec<NotificationEffect> {
        let _ = self.bark.poll_outcomes();
        let mut effects = Vec::new();
        if self.presentation_state.tick(now) {
            self.previews.clear();
            effects.push(NotificationEffect::HideBubble);
        }
        if !self.bubble_temporarily_hidden
            && let Some(BubbleTimer::Running(deadline)) = self.bubble_timer
            && now.as_millis() >= deadline
        {
            self.bubble_timer = None;
            if let Some(id) = self.presentation_state.active_id().map(str::to_owned) {
                self.presentation_state.dismiss(&id, false);
                self.previews.remove(&id);
                effects.push(NotificationEffect::HideBubble);
            }
        }
        if self.presentation_state.active_id().is_none() {
            effects.extend(self.dispatch_bubble(now));
        }
        effects
    }

    /// Records that the currently active system balloon finished or was dismissed.
    pub fn system_balloon_closed(&mut self, now: UtcTimestamp) -> Vec<NotificationEffect> {
        self.active_system_id = None;
        self.dispatch_system(now)
    }

    /// Looks up a notification by ID (e.g. when a system balloon is clicked).
    #[must_use]
    pub fn message_by_id(&self, id: &str) -> Option<&ExperienceNotification> {
        self.messages.get(id)
    }

    fn enqueue(
        &mut self,
        mut message: ExperienceNotification,
        force_bubble: bool,
        now: UtcTimestamp,
    ) -> Vec<NotificationEffect> {
        message.delivery_token = Some(unique_token());
        if self.messages.contains_key(&message.id) || !message.is_valid(now) {
            return Vec::new();
        }
        if !force_bubble {
            self.capture_message(&message, now);
        }
        if let Some(category) = message.category {
            let identity = BarkEventIdentity::new(&message.id, &message.reminder_generation);
            if !self.snapshots.contains_key(&identity) {
                let threshold = message.reminder_threshold;
                let snap =
                    NotificationDeliverySnapshot::new(category, &self.policy, now, threshold);
                self.snapshots.insert(identity.clone(), snap);
                self.snapshot_order.push_back(identity);
                if self.snapshot_order.len() > 256
                    && let Some(oldest) = self.snapshot_order.pop_front()
                {
                    self.snapshots.remove(&oldest);
                }
            }
        }

        self.messages.insert(message.id.clone(), message.clone());
        if self.messages.len() > 128
            && let Some(oldest_id) = self
                .messages
                .values()
                .filter(|m| {
                    self.presentation_state.active_id() != Some(m.id.as_str())
                        && self.active_system_id.as_deref() != Some(m.id.as_str())
                })
                .min_by_key(|m| m.created_at.as_millis())
                .map(|m| m.id.clone())
        {
            self.messages.remove(&oldest_id);
        }

        if !force_bubble && self.can_start_channel(&message, NotificationChannel::Mobile, now) {
            let _ = self.bark.enqueue(&message, now);
        }
        if force_bubble || self.can_start_channel(&message, NotificationChannel::Bubble, now) {
            self.presentation_state
                .enqueue(message.clone(), self.can_present, now);
        }
        if !force_bubble && self.can_start_channel(&message, NotificationChannel::System, now) {
            self.system_queue.enqueue(message);
        }
        self.dispatch_all(now)
    }

    fn capture_message(&mut self, message: &ExperienceNotification, now: UtcTimestamp) {
        if message.kind == ExperienceNotificationKind::Test {
            return;
        }
        let category = message.category.unwrap_or(match message.kind {
            ExperienceNotificationKind::Bank => NotificationCategory::BankExpiring72h,
            ExperienceNotificationKind::Update => NotificationCategory::UpdateAvailable,
            ExperienceNotificationKind::Recovery | ExperienceNotificationKind::Test => {
                NotificationCategory::QuotaRecovered
            }
        });
        let mut channels = BTreeSet::new();
        if message.category.is_some() {
            let threshold = message.reminder_threshold;
            for ch in NotificationChannel::ALL {
                if matches!(
                    NotificationPolicy::decision(category, ch, &self.policy, now, threshold),
                    NotificationDecision::Allowed | NotificationDecision::Paused
                ) {
                    channels.insert(ch);
                }
            }
        } else {
            if self.presentation_prefs.mode.uses_bubble() {
                channels.insert(NotificationChannel::Bubble);
            }
            if self.presentation_prefs.mode.uses_system() {
                channels.insert(NotificationChannel::System);
            }
            if self.bark.preferences().enabled {
                channels.insert(NotificationChannel::Mobile);
            }
        }
        if channels.is_empty() {
            return;
        }
        let record = MessageCenterRecord {
            key: MessageCenterKey::new(
                message.id.clone(),
                message.reminder_generation.clone(),
                message.epoch.clone(),
            ),
            category,
            title: message.title.clone(),
            body: message.body.clone(),
            created_at_milliseconds: message.created_at.as_millis(),
            read_at_milliseconds: self
                .consumed
                .contains(&message.id)
                .then_some(now.as_millis()),
            channels,
        };
        let _ = self.message_store.append(record);
    }

    fn channel_allowed(
        &self,
        message: &ExperienceNotification,
        channel: NotificationChannel,
        now: UtcTimestamp,
    ) -> bool {
        if message.category.is_none()
            && self.policy_active
            && message.kind == ExperienceNotificationKind::Test
        {
            return self.policy.enabled_channels.contains(&channel)
                && (channel != NotificationChannel::Bubble
                    || self
                        .policy
                        .bubble_paused_until
                        .is_none_or(|until| until.as_millis() <= now.as_millis()));
        }
        let Some(category) = message.category else {
            return match channel {
                NotificationChannel::Bubble => {
                    self.presentation_prefs.mode.uses_bubble()
                        && !self.presentation_prefs.is_paused(now)
                }
                NotificationChannel::System => self.presentation_prefs.mode.uses_system(),
                NotificationChannel::Mobile => true,
            };
        };
        let identity = BarkEventIdentity::new(&message.id, &message.reminder_generation);
        let threshold = message.reminder_threshold;
        self.snapshots
            .get(&identity)
            .is_some_and(|snap| snap.eligible().contains(&channel))
            && NotificationPolicy::decision(category, channel, &self.policy, now, threshold)
                == NotificationDecision::Allowed
    }

    fn can_start_channel(
        &self,
        message: &ExperienceNotification,
        channel: NotificationChannel,
        now: UtcTimestamp,
    ) -> bool {
        if message.category.is_none() {
            return self.channel_allowed(message, channel, now);
        }
        let identity = BarkEventIdentity::new(&message.id, &message.reminder_generation);
        self.snapshots
            .get(&identity)
            .is_some_and(|snap| snap.allows(channel, &self.policy, now))
    }

    fn record_channel(&mut self, message: &ExperienceNotification, channel: NotificationChannel) {
        let identity = BarkEventIdentity::new(&message.id, &message.reminder_generation);
        if let Some(snap) = self.snapshots.get_mut(&identity) {
            snap.record_accepted(channel);
        }
    }

    fn dispatch_all(&mut self, now: UtcTimestamp) -> Vec<NotificationEffect> {
        let mut effects = self.dispatch_bubble(now);
        effects.extend(self.dispatch_system(now));
        effects
    }

    fn dispatch_bubble(&mut self, now: UtcTimestamp) -> Vec<NotificationEffect> {
        if !self.can_present {
            return Vec::new();
        }
        while let Some(msg) = self.presentation_state.next(true, now) {
            if !self.previews.contains(&msg.id)
                && !self.channel_allowed(&msg, NotificationChannel::Bubble, now)
            {
                self.presentation_state.dismiss(&msg.id, false);
                continue;
            }
            self.bubble_temporarily_hidden = false;
            self.presentation_state.shown(&msg.id, now);
            self.bubble_timer = Some(BubbleTimer::Running(now.as_millis().saturating_add(8_000)));
            self.record_channel(&msg, NotificationChannel::Bubble);
            return vec![NotificationEffect::ShowBubble(msg)];
        }
        Vec::new()
    }

    fn dispatch_system(&mut self, now: UtcTimestamp) -> Vec<NotificationEffect> {
        if self.active_system_id.is_some() {
            return Vec::new();
        }
        while let Some(msg) = self.system_queue.next(now) {
            if !self.channel_allowed(&msg, NotificationChannel::System, now) {
                continue;
            }
            self.active_system_id = Some(msg.id.clone());
            self.record_channel(&msg, NotificationChannel::System);
            return vec![NotificationEffect::ShowSystemBalloon {
                id: msg.id,
                title: msg.title,
                body: msg.body,
            }];
        }
        Vec::new()
    }

    fn has_rule(&self, category: NotificationCategory) -> bool {
        if matches!(
            category,
            NotificationCategory::BankExpiring72h | NotificationCategory::BankExpiring24h
        ) {
            self.policy
                .configured_bank_hours()
                .into_iter()
                .any(|h| !self.policy.bank_channels(h).is_empty())
        } else {
            self.policy
                .rules
                .get(&category)
                .is_some_and(|channels| !channels.is_empty())
        }
    }

    fn sync_experience_configuration(&mut self, mut prefs: QuotaExperiencePreferences) {
        if self.policy_active {
            prefs.recovery = self.has_rule(NotificationCategory::QuotaRecovered)
                || self.has_rule(NotificationCategory::QuotaExhausted);
            prefs.bank = true;

            let selected_bank: BTreeSet<i32> = self
                .policy
                .configured_bank_hours()
                .into_iter()
                .filter(|&h| !self.policy.bank_channels(h).is_empty())
                .collect();
            if let Some(prev) = &self.bank_hours {
                let added: Vec<i32> = selected_bank.difference(prev).copied().collect();
                if !added.is_empty() {
                    self.experience_engine.suppress_bank_stages(&added);
                    self.persist_experience();
                }
            }
            self.bank_hours = Some(selected_bank);

            let mut cats = BTreeSet::new();
            for cat in [
                NotificationCategory::QuotaLow,
                NotificationCategory::QuotaExhausted,
            ] {
                if self.has_rule(cat) {
                    cats.insert(cat);
                }
            }
            if cats.contains(&NotificationCategory::QuotaExhausted)
                != self
                    .warning_categories
                    .contains(&NotificationCategory::QuotaExhausted)
            {
                self.warning_engine.reset_baseline();
            }
            self.warning_categories = cats;

            let low_thresholds = if self.has_rule(NotificationCategory::QuotaLow) {
                self.policy.configured_low_thresholds()
            } else {
                Vec::new()
            };
            self.warning_engine
                .configure_low_thresholds(&low_thresholds);
        }
        self.experience_engine.configure(prefs);
    }

    fn persist_experience(&mut self) -> bool {
        let exp_res = self.experience_store.save(self.experience_engine.state());
        let warn_res = self.warning_store.save(self.warning_engine.state());
        if exp_res.is_ok() && warn_res.is_ok() {
            self.storage_ready = true;
            self.experience_status_warning = None;
            true
        } else {
            self.storage_ready = false;
            self.experience_status_warning =
                Some("Could not save reminder state; no alert sent".to_owned());
            false
        }
    }
}

#[derive(Clone, Copy)]
enum BubbleTimer {
    Running(i64),
    Paused(i64),
}
