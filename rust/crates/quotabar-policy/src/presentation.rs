//! Notification presentation queue, bubble lifecycle state machine, and trilingual experience copy.

use std::collections::BTreeMap;

use quotabar_model::{
    AllowanceSnapshot, CodexDisplayLanguage, QuotaLocalization, TimeZoneOffset, UtcTimestamp,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::experience::{BankExpiryEvent, QuotaMood, QuotaObservation};
use crate::notification_policy::{NotificationCategory, NotificationDeliveryMode};

/// Legacy desktop presentation preferences (`schema = 1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationPresentationPreferences {
    /// Schema version (`1`).
    pub schema: i32,
    /// Desktop delivery mode (`bubble`, `system`, `both`, `off`).
    pub mode: NotificationDeliveryMode,
    /// Optional bubble pause deadline.
    pub paused_until: Option<UtcTimestamp>,
}

impl Default for NotificationPresentationPreferences {
    fn default() -> Self {
        Self::new(NotificationDeliveryMode::Bubble, None)
    }
}

impl NotificationPresentationPreferences {
    /// Creates presentation preferences.
    #[must_use]
    pub const fn new(mode: NotificationDeliveryMode, paused_until: Option<UtcTimestamp>) -> Self {
        Self {
            schema: 1,
            mode,
            paused_until,
        }
    }

    /// Validates schema version, returning defaults on mismatch.
    #[must_use]
    pub const fn validated(self) -> Self {
        if self.schema == 1 {
            self
        } else {
            Self::new(NotificationDeliveryMode::Bubble, None)
        }
    }

    /// Returns true if bubble presentation is currently paused at `now`.
    #[must_use]
    pub fn is_paused(&self, now: UtcTimestamp) -> bool {
        self.paused_until.is_some_and(|until| until > now)
    }
}

impl Serialize for NotificationPresentationPreferences {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire {
            #[serde(rename = "Schema")]
            schema: i32,
            #[serde(rename = "Mode")]
            mode: u8,
            #[serde(rename = "PausedUntil", skip_serializing_if = "Option::is_none")]
            paused_until: Option<UtcTimestamp>,
        }
        Wire {
            schema: 1,
            mode: self.mode.as_u8(),
            paused_until: self.paused_until,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for NotificationPresentationPreferences {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(obj) = value.as_object() else {
            return Ok(Self::default());
        };
        let schema = obj
            .get("Schema")
            .or_else(|| obj.get("schema"))
            .and_then(Value::as_i64)
            .unwrap_or(1);
        if schema != 1 {
            return Ok(Self::default());
        }
        let mode = obj
            .get("Mode")
            .or_else(|| obj.get("mode"))
            .and_then(|v| serde_json::from_value::<NotificationDeliveryMode>(v.clone()).ok())
            .unwrap_or(NotificationDeliveryMode::Bubble);
        let paused_until = obj
            .get("PausedUntil")
            .or_else(|| obj.get("pausedUntil"))
            .and_then(|v| serde_json::from_value::<Option<UtcTimestamp>>(v.clone()).ok())
            .flatten();
        Ok(Self::new(mode, paused_until))
    }
}

/// Legacy notification kind preserved alongside [`NotificationCategory`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExperienceNotificationKind {
    /// Quota recovery alert.
    Recovery,
    /// Bank reset credit expiry alert.
    Bank,
    /// Application update alert.
    Update,
    /// Diagnostic test alert.
    Test,
}

/// Notification payload queued for bubble, system, or mobile presentation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperienceNotification {
    /// Reminder generation (`"initial"` by default).
    pub reminder_generation: String,
    /// Unique event identifier.
    pub id: String,
    /// Optional delivery receipt token.
    pub delivery_token: Option<String>,
    /// Optional category driving policy routing and priority.
    pub category: Option<NotificationCategory>,
    /// Optional threshold associated with low-quota or bank-expiry events.
    pub reminder_threshold: Option<i32>,
    /// Legacy kind.
    pub kind: ExperienceNotificationKind,
    /// Optional account/session epoch.
    pub epoch: Option<String>,
    /// Localized title.
    pub title: String,
    /// Localized body.
    pub body: String,
    /// Creation timestamp.
    pub created_at: UtcTimestamp,
    /// Optional explicit validity deadline.
    pub valid_until: Option<UtcTimestamp>,
}

impl ExperienceNotification {
    /// Creates a new notification with default generation `"initial"`.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        kind: ExperienceNotificationKind,
        epoch: Option<String>,
        title: impl Into<String>,
        body: impl Into<String>,
        created_at: UtcTimestamp,
    ) -> Self {
        Self {
            reminder_generation: "initial".to_owned(),
            id: id.into(),
            delivery_token: None,
            category: None,
            reminder_threshold: None,
            kind,
            epoch,
            title: title.into(),
            body: body.into(),
            created_at,
            valid_until: None,
        }
    }

    /// Effective queue priority (`0` = highest urgency).
    #[must_use]
    pub const fn priority(&self) -> u8 {
        if let Some(cat) = self.category {
            return cat.priority();
        }
        match self.kind {
            ExperienceNotificationKind::Recovery => 2,
            ExperienceNotificationKind::Bank => 3,
            ExperienceNotificationKind::Update => 4,
            ExperienceNotificationKind::Test => 5,
        }
    }

    /// Returns whether this notification is still valid for presentation at `now`.
    #[must_use]
    pub fn is_valid(&self, now: UtcTimestamp) -> bool {
        if now < self.created_at.add_secs(-5) {
            return false;
        }
        if let Some(until) = self.valid_until
            && now >= until
        {
            return false;
        }
        !(self.kind == ExperienceNotificationKind::Recovery
            && now.seconds_since(self.created_at) > 300.0)
    }
}

/// Bounded (32-item) priority queue of pending [`ExperienceNotification`] items.
#[derive(Debug, Clone, Default)]
pub struct ExperienceNotificationQueue {
    messages: Vec<ExperienceNotification>,
}

impl ExperienceNotificationQueue {
    /// Creates an empty queue.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            messages: Vec::new(),
        }
    }

    /// Enqueues `message` if its ID is not already present, maintaining priority order and max 32 items.
    pub fn enqueue(&mut self, message: ExperienceNotification) {
        if self.messages.iter().any(|m| m.id == message.id) {
            return;
        }
        self.messages.push(message);
        self.messages.sort_by_key(ExperienceNotification::priority);
        if self.messages.len() > 32 {
            self.messages.pop();
        }
    }

    /// Removes all queued notifications belonging to `epoch`.
    pub fn cancel(&mut self, epoch: &str) {
        self.messages.retain(|m| m.epoch.as_deref() != Some(epoch));
    }

    /// Discards expired notifications and pops the highest-priority valid notification.
    pub fn next(&mut self, now: UtcTimestamp) -> Option<ExperienceNotification> {
        self.messages.retain(|m| m.is_valid(now));
        if self.messages.is_empty() {
            None
        } else {
            Some(self.messages.remove(0))
        }
    }
}

/// Unread item returned by [`NotificationPresentationState::unread`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationUnreadItem {
    /// Underlying notification snapshot.
    pub message: ExperienceNotification,
    /// True if the notification is no longer valid for live presentation.
    pub stale: bool,
}

#[derive(Debug, Clone)]
struct PresentationEntry {
    message: ExperienceNotification,
    deferred: bool,
    presented: bool,
    read: bool,
}

/// Pure notification bubble presentation state machine.
#[derive(Debug, Clone, Default)]
pub struct NotificationPresentationState {
    entries: Vec<PresentationEntry>,
    active_id: Option<String>,
    stopped: bool,
}

impl NotificationPresentationState {
    /// Creates an empty presentation state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            active_id: None,
            stopped: false,
        }
    }

    /// ID of the currently displayed notification, if any.
    #[must_use]
    pub fn active_id(&self) -> Option<&str> {
        self.active_id.as_deref()
    }

    /// Enqueues a notification (deferred when `can_present` is false), bounded to 32 entries.
    pub fn enqueue(
        &mut self,
        message: ExperienceNotification,
        can_present: bool,
        now: UtcTimestamp,
    ) {
        if self.stopped || self.entries.iter().any(|e| e.message.id == message.id) {
            return;
        }
        self.prune(now);
        self.entries.push(PresentationEntry {
            message,
            deferred: !can_present,
            presented: false,
            read: false,
        });
        if self.entries.len() > 32
            && let Some(worst_priority) = self
                .entries
                .iter()
                .filter(|e| Some(e.message.id.as_str()) != self.active_id.as_deref())
                .map(|e| e.message.priority())
                .max()
            && let Some(idx) = self.entries.iter().position(|e| {
                Some(e.message.id.as_str()) != self.active_id.as_deref()
                    && e.message.priority() == worst_priority
            })
        {
            self.entries.remove(idx);
        }
    }

    /// Selects the highest-priority valid, non-deferred, unpresented notification to show next.
    pub fn next(&mut self, can_present: bool, now: UtcTimestamp) -> Option<ExperienceNotification> {
        self.prune(now);
        if self.stopped || !can_present || self.active_id.is_some() {
            return None;
        }
        let best_idx = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.deferred && !e.presented && !e.read && e.message.is_valid(now))
            .min_by_key(|(_, e)| e.message.priority())
            .map(|(idx, _)| idx)?;
        let message = self.entries[best_idx].message.clone();
        self.active_id = Some(message.id.clone());
        Some(message)
    }

    /// Marks the currently active notification as shown.
    pub fn shown(&mut self, id: &str, _now: UtcTimestamp) {
        if self.active_id.as_deref() != Some(id) {
            return;
        }
        if let Some(entry) = self.entries.iter_mut().find(|e| e.message.id == id) {
            entry.presented = true;
        }
    }

    /// Dismisses a notification, optionally marking it read.
    pub fn dismiss(&mut self, id: &str, read: bool) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.message.id == id) {
            entry.read = entry.read || read;
            entry.deferred = true;
        }
        if self.active_id.as_deref() == Some(id) {
            self.active_id = None;
        }
    }

    /// No-op interaction hook (presentation ends only on explicit dismiss or lifecycle cancel).
    pub const fn set_interacting(&mut self, _value: bool, _now: UtcTimestamp) {}

    /// Prunes entries older than 24 hours; never auto-dismisses the active bubble.
    pub fn tick(&mut self, now: UtcTimestamp) -> bool {
        self.prune(now);
        false
    }

    /// Quota observation hook; active bubbles stay displayed despite subsequent quota changes.
    pub const fn observe_quota(
        &mut self,
        _observation: &QuotaObservation,
        _now: UtcTimestamp,
    ) -> bool {
        false
    }

    /// Suspends the currently active bubble without marking it read.
    pub fn suspend(&mut self) {
        if let Some(id) = self.active_id.clone() {
            self.dismiss(&id, false);
        }
    }

    /// Removes a specific notification by ID, suspending it first if active.
    pub fn forget(&mut self, id: &str) {
        if self.active_id.as_deref() == Some(id) {
            self.suspend();
        }
        self.entries.retain(|e| e.message.id != id);
    }

    /// Cancels all notifications for `epoch`, optionally preserving one `preserving_id`.
    pub fn cancel(&mut self, epoch: &str, preserving_id: Option<&str>) {
        let should_suspend = self.entries.iter().any(|e| {
            Some(e.message.id.as_str()) == self.active_id.as_deref()
                && e.message.epoch.as_deref() == Some(epoch)
                && Some(e.message.id.as_str()) != preserving_id
        });
        if should_suspend {
            self.suspend();
        }
        self.entries.retain(|e| {
            !(e.message.epoch.as_deref() == Some(epoch)
                && Some(e.message.id.as_str()) != preserving_id)
        });
    }

    /// Returns unread notifications newest-first, flagging whether each is stale at `now`.
    pub fn unread(&mut self, now: UtcTimestamp) -> Vec<NotificationUnreadItem> {
        self.prune(now);
        self.entries
            .iter()
            .filter(|e| !e.read)
            .rev()
            .map(|e| NotificationUnreadItem {
                message: e.message.clone(),
                stale: !e.message.is_valid(now),
            })
            .collect()
    }

    /// Permanently stops this presentation state and clears all entries.
    pub fn stop(&mut self) {
        self.suspend();
        self.entries.clear();
        self.stopped = true;
    }

    fn prune(&mut self, now: UtcTimestamp) {
        self.entries.retain(|e| {
            Some(e.message.id.as_str()) == self.active_id.as_deref()
                || now.seconds_since(e.message.created_at) <= 86_400.0
        });
    }
}

/// Trilingual copy formatter for experience moods, recovery bodies, and bank expiry summaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExperienceCopy {
    language: CodexDisplayLanguage,
}

impl ExperienceCopy {
    /// Creates an experience copy helper for `language`.
    #[must_use]
    pub const fn new(language: CodexDisplayLanguage) -> Self {
        Self { language }
    }

    /// Selects localized copy across English, Simplified Chinese, and Traditional Chinese.
    #[must_use]
    pub const fn text<'a>(self, en: &'a str, zh: &'a str, tw: &'a str) -> &'a str {
        QuotaLocalization::new(self.language).text(en, zh, tw)
    }

    /// Formats a window duration for recovery alert copy.
    #[must_use]
    pub fn period(self, minutes: Option<i64>) -> String {
        let Some(minutes) = minutes else {
            return self.text("Quota", "额度", "額度").to_owned();
        };
        if minutes < 60 {
            return format!("{minutes}{}", self.text(" minutes", " 分钟", " 分鐘"));
        }
        if minutes >= 1_440 {
            return format!("{}{}", minutes / 1_440, self.text(" days", " 天", " 天"));
        }
        format!("{}{}", minutes / 60, self.text(" hours", " 小时", " 小時"))
    }

    /// Localized accessibility/status label for a [`QuotaMood`].
    #[must_use]
    pub const fn mood_label(self, mood: QuotaMood) -> &'static str {
        match mood {
            QuotaMood::Good => self.text("Quota available", "额度充足", "額度充足"),
            QuotaMood::Low => self.text("Quota low", "额度偏低", "額度偏低"),
            QuotaMood::Exhausted => self.text(
                "A quota window is depleted",
                "有额度周期已耗尽",
                "有額度週期已耗盡",
            ),
            QuotaMood::Unavailable => self.text(
                "Quota data unavailable or stale",
                "额度数据暂不可用或已过期",
                "額度資料暫不可用或已過期",
            ),
            QuotaMood::Recovered => self.text("Quota restored", "额度已恢复", "額度已恢復"),
        }
    }

    /// Formats the recovery notification body describing each quota window.
    #[must_use]
    pub fn recovery_body(self, quota: &AllowanceSnapshot) -> String {
        let mut parts = Vec::new();
        let mut windows = vec![&quota.primary];
        if let Some(sec) = &quota.secondary {
            windows.push(sec);
        }
        for w in windows {
            let depleted = if w.used_percent >= 100.0 {
                self.text(" (still depleted)", "（仍耗尽）", "（仍耗盡）")
            } else {
                ""
            };
            parts.push(format!(
                "{}{}{}%{depleted}",
                self.period(w.window_duration_mins),
                self.text(" remaining ", "额度剩余 ", "額度剩餘 "),
                w.remaining_percent
            ));
        }
        parts.join("; ")
    }

    /// Formats grouped Bank expiry alerts sorted descending by stage hours.
    #[must_use]
    pub fn bank_body(self, events: &[BankExpiryEvent], tz: TimeZoneOffset) -> String {
        let mut groups: BTreeMap<i32, Vec<&BankExpiryEvent>> = BTreeMap::new();
        for ev in events {
            groups.entry(ev.stage).or_default().push(ev);
        }
        let mut lines = Vec::new();
        for (stage, rows) in groups.into_iter().rev() {
            let count: i64 = rows.iter().map(|r| r.count).sum();
            let earliest = rows
                .iter()
                .map(|r| r.expires_at)
                .min()
                .unwrap_or(UtcTimestamp::UNIX_EPOCH);
            let stamp = QuotaLocalization::format_reset_timestamp(earliest, tz);
            let prefix = match self.language {
                CodexDisplayLanguage::English => {
                    format!("{count} known reset credits expire within {stage} hours; earliest: ")
                }
                CodexDisplayLanguage::SimplifiedChinese => {
                    format!("已知 {count} 次重置权益将在 {stage} 小时内到期，最近：")
                }
                CodexDisplayLanguage::TraditionalChinese => {
                    format!("已知 {count} 次重置權益將在 {stage} 小時內到期，最近：")
                }
            };
            lines.push(format!("{prefix}{stamp}"));
        }
        lines.join("\n")
    }
}
