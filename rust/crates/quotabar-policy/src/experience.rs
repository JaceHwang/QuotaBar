//! Quota mood evaluation, confirmed recovery detection, and Bank expiry stage tracking.

use std::collections::{BTreeMap, BTreeSet};

use quotabar_model::{
    AllowanceSnapshot, BankResetCredit, BankResetSummary, QuotaWindowSnapshot, RateLimitDecoder,
    RateLimitDecodingError, UtcTimestamp,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// User preferences for quota moods, recovery notifications, and Bank expiry alerts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct QuotaExperiencePreferences {
    /// Whether status indicator moods are enabled.
    #[serde(default = "default_true", alias = "Moods")]
    pub moods: bool,
    /// Whether quota recovery alerts are enabled.
    #[serde(default = "default_true", alias = "Recovery")]
    pub recovery: bool,
    /// Whether recovery celebration is enabled (also activates recovery alerts).
    #[serde(default = "default_true", alias = "Celebration")]
    pub celebration: bool,
    /// Whether Bank expiry alerts are enabled.
    #[serde(default = "default_true", alias = "Bank")]
    pub bank: bool,
}

const fn default_true() -> bool {
    true
}

impl Default for QuotaExperiencePreferences {
    fn default() -> Self {
        Self {
            moods: true,
            recovery: true,
            celebration: true,
            bank: true,
        }
    }
}

impl QuotaExperiencePreferences {
    /// Returns whether recovery notification detection should run.
    #[must_use]
    pub const fn recovery_notification_enabled(self) -> bool {
        self.recovery || self.celebration
    }
}

/// Derived high-level quota mood shown in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuotaMood {
    /// Quota is healthy (`< 80%` used across all windows).
    Good,
    /// At least one window is `>= 80%` used (but `< 100%`).
    Low,
    /// At least one window is `>= 100%` used.
    Exhausted,
    /// Data is unavailable, stale (`> 120s`), or future-skewed (`> 5s`).
    Unavailable,
    /// Quota recently recovered.
    Recovered,
}

impl QuotaMood {
    /// Resolves mood strictly from raw `used_percent` values and freshness bounds.
    #[must_use]
    pub fn resolve(quota: Option<&AllowanceSnapshot>, ready: bool, now: UtcTimestamp) -> Self {
        let Some(quota) = quota else {
            return Self::Unavailable;
        };
        if !ready {
            return Self::Unavailable;
        }
        let age = now.seconds_since(quota.received_at);
        if !(-5.0..=120.0).contains(&age) {
            return Self::Unavailable;
        }
        let mut windows = vec![&quota.primary];
        if let Some(sec) = &quota.secondary {
            windows.push(sec);
        }
        if !windows
            .iter()
            .all(|w| w.used_percent.is_finite() && (0.0..=100.0).contains(&w.used_percent))
        {
            return Self::Unavailable;
        }
        if windows.iter().any(|w| w.used_percent >= 100.0) {
            return Self::Exhausted;
        }
        if windows.iter().any(|w| w.used_percent >= 80.0) {
            return Self::Low;
        }
        Self::Good
    }
}

/// Presence state of `rateLimitResetCredits` in the raw payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BankFieldState {
    /// Field was omitted from payload.
    Omitted,
    /// Field was explicitly `null`.
    Null,
    /// Field was present with a non-null JSON value.
    Value,
}

/// Origin of a [`QuotaObservation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ObservationSource {
    /// Complete response from `account/rateLimits/read`.
    FullRead,
    /// Incremental push from `account/rateLimits/updated`.
    Notification,
}

/// Sequenced, epoch-tagged quota observation consumed by [`QuotaExperienceEngine`] and
/// [`crate::warning::QuotaWarningEngine`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaObservation {
    /// Account/session epoch identifier.
    pub epoch: String,
    /// Monotonically increasing observation sequence number within `epoch`.
    pub sequence: i64,
    /// Timestamp when the observation was received.
    pub received_at: UtcTimestamp,
    /// Decoded allowance snapshot.
    pub quota: AllowanceSnapshot,
    /// Presence state of the raw Bank credits field.
    pub bank_field_state: BankFieldState,
    /// Source of the observation.
    pub source: ObservationSource,
}

impl QuotaObservation {
    /// Decodes a raw `account/rateLimits/read` JSON payload into a [`QuotaObservation`],
    /// preserving whether `rateLimitResetCredits` was omitted, `null`, or populated.
    ///
    /// # Errors
    /// Returns [`RateLimitDecodingError`] if the JSON or rate-limit fields are invalid.
    pub fn decode(
        data: &[u8],
        epoch: impl Into<String>,
        sequence: i64,
        received_at: UtcTimestamp,
    ) -> Result<Self, RateLimitDecodingError> {
        let value: Value =
            serde_json::from_slice(data).map_err(|_| RateLimitDecodingError::InvalidJson)?;
        let field = value
            .as_object()
            .map(|root| {
                root.get("result")
                    .and_then(Value::as_object)
                    .unwrap_or(root)
            })
            .map_or(BankFieldState::Omitted, |result| {
                match result.get("rateLimitResetCredits") {
                    None => BankFieldState::Omitted,
                    Some(Value::Null) => BankFieldState::Null,
                    Some(_) => BankFieldState::Value,
                }
            });
        let quota = RateLimitDecoder::decode_response(data, received_at)?;
        Ok(Self {
            epoch: epoch.into(),
            sequence,
            received_at,
            quota,
            bank_field_state: field,
            source: ObservationSource::FullRead,
        })
    }
}

/// Persisted deduplication receipt for a single Bank reset credit key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BankReceipt {
    /// Lowest (most urgent) hour stage already emitted for this credit.
    #[serde(alias = "Stage")]
    pub stage: i32,
    /// Expiration timestamp of the credit.
    #[serde(rename = "expiresAt", alias = "ExpiresAt")]
    pub expires_at: UtcTimestamp,
}

/// Persisted state for [`QuotaExperienceEngine`] (`schema = 1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperienceState {
    /// Schema version (`1`).
    #[serde(default = "default_schema", alias = "Schema")]
    pub schema: i32,
    /// Active account/session epoch identifier.
    #[serde(alias = "Epoch")]
    pub epoch: String,
    /// Bounded map (`<= 2048`) of hashed credit identity -> receipt.
    #[serde(default, alias = "Receipts")]
    pub receipts: BTreeMap<String, BankReceipt>,
    /// Optional bank hour stages whose first complete-inventory observation should be baselined
    /// silently without emitting alerts.
    #[serde(
        rename = "pendingBankBaselines",
        alias = "PendingBankBaselines",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub pending_bank_baselines: Option<BTreeSet<i32>>,
}

const fn default_schema() -> i32 {
    1
}

impl ExperienceState {
    /// Creates an empty state for `epoch`.
    #[must_use]
    pub fn new(epoch: impl Into<String>) -> Self {
        Self {
            schema: 1,
            epoch: epoch.into(),
            receipts: BTreeMap::new(),
            pending_bank_baselines: None,
        }
    }
}

/// Emitted Bank credit expiry event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankExpiryEvent {
    /// Deterministic SHA-256 identity key for the credit group.
    pub key: String,
    /// Hour stage crossed (e.g. `72`, `24`, `12`).
    pub stage: i32,
    /// Number of matching available credits in this group.
    pub count: i64,
    /// Credit expiration timestamp.
    pub expires_at: UtcTimestamp,
}

/// Events detected during a single [`QuotaExperienceEngine::observe`] call.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperienceUpdate {
    /// Window IDs (`"primary"`, `"secondary"`) whose quota recovery was confirmed.
    pub recoveries: Vec<String>,
    /// Newly crossed Bank credit expiry events.
    pub bank: Vec<BankExpiryEvent>,
}

#[derive(Debug, Clone)]
struct RecoveryCandidate {
    old: QuotaWindowSnapshot,
    at: UtcTimestamp,
}

/// Pure, deterministic quota recovery and Bank credit expiry engine.
#[derive(Debug, Clone)]
pub struct QuotaExperienceEngine {
    state: ExperienceState,
    preferences: QuotaExperiencePreferences,
    baseline: Option<AllowanceSnapshot>,
    sequence: i64,
    candidates: BTreeMap<&'static str, RecoveryCandidate>,
    suppress_first_bank: bool,
}

impl QuotaExperienceEngine {
    /// Default bank expiry hour thresholds (`[72, 24]`).
    pub const DEFAULT_BANK_THRESHOLDS: [i32; 2] = [72, 24];

    /// Creates a new experience engine with persisted `state`.
    #[must_use]
    pub const fn new(state: ExperienceState, suppress_first_bank: bool) -> Self {
        Self {
            state,
            preferences: QuotaExperiencePreferences {
                moods: true,
                recovery: true,
                celebration: true,
                bank: true,
            },
            baseline: None,
            sequence: -1,
            candidates: BTreeMap::new(),
            suppress_first_bank,
        }
    }

    /// Returns a reference to the persistable [`ExperienceState`].
    #[must_use]
    pub const fn state(&self) -> &ExperienceState {
        &self.state
    }

    /// Returns the active [`QuotaExperiencePreferences`].
    #[must_use]
    pub const fn preferences(&self) -> QuotaExperiencePreferences {
        self.preferences
    }

    /// Updates preferences; toggling recovery or celebration resets the recovery baseline.
    pub fn configure(&mut self, value: QuotaExperiencePreferences) {
        if self.preferences.recovery != value.recovery
            || self.preferences.celebration != value.celebration
        {
            self.reset_baseline();
        }
        self.preferences = value;
    }

    /// Marks newly added bank stages to be silently baselined on the next complete inventory.
    pub fn suppress_bank_stages(&mut self, stages: &[i32]) {
        let mut set = self.state.pending_bank_baselines.take().unwrap_or_default();
        for &stage in stages {
            if (1..=8_760).contains(&stage) {
                set.insert(stage);
            }
        }
        self.state.pending_bank_baselines = Some(set);
    }

    /// Clears in-memory recovery baseline and pending candidates.
    pub fn reset_baseline(&mut self) {
        self.baseline = None;
        self.candidates.clear();
        self.sequence = -1;
    }

    /// Rotates to a fresh epoch, clearing receipts and baselines.
    pub fn rotate_epoch(&mut self, new_epoch: impl Into<String>) {
        self.state = ExperienceState::new(new_epoch);
        self.reset_baseline();
        self.suppress_first_bank = false;
    }

    /// Observes a quota snapshot and returns confirmed recovery and Bank expiry events.
    #[allow(clippy::too_many_lines)]
    pub fn observe(
        &mut self,
        observation: &QuotaObservation,
        now: UtcTimestamp,
        bank_thresholds: &[i32],
    ) -> ExperienceUpdate {
        let thresholds = Self::normalize_bank_thresholds(bank_thresholds);
        let mut output = ExperienceUpdate::default();
        let age = now.seconds_since(observation.received_at);
        if observation.epoch != self.state.epoch
            || observation.source != ObservationSource::FullRead
            || observation.sequence <= self.sequence
            || !(-5.0..=120.0).contains(&age)
        {
            return output;
        }
        self.sequence = observation.sequence;
        let q = &observation.quota;

        let valid = is_valid_window(&q.primary) && q.secondary.as_ref().is_none_or(is_valid_window);
        if !valid {
            self.reset_baseline();
            return output;
        }

        if self.preferences.recovery_notification_enabled() {
            let metadata_known = q.plan_type.as_deref().is_some_and(|p| !p.trim().is_empty())
                && q.primary.window_duration_mins.unwrap_or(0) > 0
                && q.secondary
                    .as_ref()
                    .is_none_or(|s| s.window_duration_mins.unwrap_or(0) > 0);
            let compatible = metadata_known
                && self.baseline.as_ref().is_some_and(|base| {
                    base.plan_type == q.plan_type
                        && base.primary.window_duration_mins == q.primary.window_duration_mins
                        && base.secondary.as_ref().and_then(|s| s.window_duration_mins)
                            == q.secondary.as_ref().and_then(|s| s.window_duration_mins)
                        && base.secondary.is_some() == q.secondary.is_some()
                });

            if compatible && let Some(previous) = self.baseline.as_ref() {
                let pairs: [(
                    &'static str,
                    Option<&QuotaWindowSnapshot>,
                    Option<&QuotaWindowSnapshot>,
                ); 2] = [
                    ("primary", Some(&previous.primary), Some(&q.primary)),
                    (
                        "secondary",
                        previous.secondary.as_ref(),
                        q.secondary.as_ref(),
                    ),
                ];
                for (name, old_opt, cur_opt) in pairs {
                    let (Some(old), Some(current)) = (old_opt, cur_opt) else {
                        continue;
                    };
                    if let Some(pending) = self.candidates.get(name) {
                        let elapsed = observation.received_at.seconds_since(pending.at);
                        if elapsed > 120.0 || !Self::restored(&pending.old, current) {
                            self.candidates.remove(name);
                        } else if elapsed >= 15.0 {
                            output.recoveries.push(name.to_owned());
                            self.candidates.remove(name);
                        }
                    } else if Self::restored(old, current) {
                        self.candidates.insert(
                            name,
                            RecoveryCandidate {
                                old: old.clone(),
                                at: observation.received_at,
                            },
                        );
                    }
                }
            } else {
                self.candidates.clear();
            }
            self.baseline = Some(q.clone());
        }

        if self.preferences.bank
            && observation.bank_field_state == BankFieldState::Value
            && let Some(bank) = &q.bank
        {
            output.bank = self.bank_events(bank, now, &thresholds);
            if let Some(pending) = self.state.pending_bank_baselines.as_ref() {
                output.bank.retain(|ev| !pending.contains(&ev.stage));
                if self.bank_inventory_is_complete(bank) {
                    self.state.pending_bank_baselines = None;
                }
            }
            if self.suppress_first_bank {
                output.bank.clear();
                if self.bank_inventory_is_complete(bank) {
                    self.suppress_first_bank = false;
                }
            }
        }

        let min_expiry = now.add_secs(-86_400);
        let max_expiry = now.add_secs(8_760 * 3_600 + 1);
        self.state.receipts.retain(|_, receipt| {
            receipt.expires_at > min_expiry && receipt.expires_at < max_expiry
        });
        if self.state.receipts.len() > 2_048 {
            let trimmed: BTreeMap<String, BankReceipt> = self
                .state
                .receipts
                .iter()
                .take(2_048)
                .map(|(k, v)| (k.clone(), *v))
                .collect();
            self.state.receipts = trimmed;
            // Fail closed if inventory exceeds bounded receipt capacity.
            output.bank.clear();
        }

        output
    }

    /// Normalizes bank expiry hour thresholds (`1..=8760`, deduplicated, descending, capped at 32).
    #[must_use]
    pub fn normalize_bank_thresholds(values: &[i32]) -> Vec<i32> {
        let unique: BTreeSet<i32> = values
            .iter()
            .copied()
            .filter(|&v| (1..=8_760).contains(&v))
            .collect();
        unique.into_iter().rev().take(32).collect()
    }

    fn bank_stage(remaining_secs: f64, thresholds: &[i32]) -> Option<i32> {
        thresholds
            .iter()
            .copied()
            .rev()
            .find(|&hours| remaining_secs <= f64::from(hours) * 3_600.0)
    }

    fn restored(old: &QuotaWindowSnapshot, new: &QuotaWindowSnapshot) -> bool {
        let delta = new.resets_at.seconds_since(old.resets_at);
        (old.used_percent >= 100.0 && new.used_percent <= 99.0)
            || (delta >= 60.0 && old.used_percent - new.used_percent >= 10.0)
            || (delta.abs() < 60.0 && old.used_percent >= 10.0 && new.used_percent <= 1.0)
    }

    /// Computes the deterministic SHA-256 receipt key for a Bank reset credit.
    #[must_use]
    pub fn bank_key(&self, credit: &BankResetCredit) -> String {
        let identity = if let Some(id) = credit.id.as_deref() {
            format!("id:{id}")
        } else {
            let granted = credit.granted_at.map_or(0_i64, |t| t.secs);
            let reset_type = credit.reset_type.as_deref().unwrap_or("");
            format!("fallback:{granted}:{reset_type}")
        };
        let expires = credit.expires_at.map_or(0_i64, |t| t.secs);
        let input = format!("{}|{identity}|{expires}", self.state.epoch);
        let digest = Sha256::digest(input.as_bytes());
        hex_lower(&digest)
    }

    /// Verifies that previously queued Bank expiry events are still valid and current against
    /// a fresh `observation`.
    #[must_use]
    pub fn bank_events_are_current(
        &self,
        events: &[BankExpiryEvent],
        observation: &QuotaObservation,
        now: UtcTimestamp,
        bank_thresholds: &[i32],
    ) -> bool {
        let thresholds = Self::normalize_bank_thresholds(bank_thresholds);
        let age = now.seconds_since(observation.received_at);
        let Some(&max_hours) = thresholds.first() else {
            return false;
        };
        if events.is_empty()
            || observation.epoch != self.state.epoch
            || observation.source != ObservationSource::FullRead
            || observation.bank_field_state != BankFieldState::Value
            || !(-5.0..=120.0).contains(&age)
        {
            return false;
        }
        let Some(bank) = &observation.quota.bank else {
            return false;
        };
        if bank.available_count <= 0 {
            return false;
        }
        let Some(credits) = &bank.credits else {
            return false;
        };

        let horizon = now.add_secs(i64::from(max_hours) * 3_600);
        let mut inventory: BTreeMap<String, i64> = BTreeMap::new();
        for credit in credits {
            if credit.status.as_deref() != Some("available") {
                continue;
            }
            let Some(expires) = credit.expires_at else {
                continue;
            };
            if expires <= now || expires > horizon {
                continue;
            }
            let key = self.bank_key(credit);
            let next_count = if credit.id.is_none() {
                inventory.get(&key).copied().unwrap_or(0) + 1
            } else {
                1
            };
            inventory.insert(key, next_count);
        }

        let inv_total: i64 = inventory.values().sum();
        let ev_total: i64 = events.iter().map(|e| e.count).sum();
        if inv_total > bank.available_count || ev_total > bank.available_count {
            return false;
        }

        events.iter().all(|event| {
            let matched: Vec<&BankResetCredit> = credits
                .iter()
                .filter(|c| {
                    c.status.as_deref() == Some("available") && self.bank_key(c) == event.key
                })
                .collect();
            let count = if matched.first().is_some_and(|c| c.id.is_none()) {
                i64::try_from(matched.len()).unwrap_or(0)
            } else {
                i64::from(!matched.is_empty())
            };
            let remaining = event.expires_at.seconds_since(now);
            event.count > 0
                && count >= event.count
                && remaining > 0.0
                && Self::bank_stage(remaining, &thresholds) == Some(event.stage)
        })
    }

    fn bank_inventory_is_complete(&self, bank: &BankResetSummary) -> bool {
        if bank.available_count < 0 {
            return false;
        }
        let available: Vec<&BankResetCredit> = bank
            .credits
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|c| c.status.as_deref() == Some("available"))
            .collect();
        if bank.available_count == 0 {
            return available.is_empty();
        }
        if bank.credits.is_none() || available.iter().any(|c| c.expires_at.is_none()) {
            return false;
        }
        let mut groups: BTreeMap<String, (bool, i64)> = BTreeMap::new();
        for credit in available {
            let key = self.bank_key(credit);
            let entry = groups.entry(key).or_insert((credit.id.is_none(), 0));
            entry.1 = if credit.id.is_none() { entry.1 + 1 } else { 1 };
        }
        let counted: i64 = groups.values().map(|(_, c)| *c).sum();
        counted == bank.available_count
    }

    fn bank_events(
        &mut self,
        bank: &BankResetSummary,
        now: UtcTimestamp,
        thresholds: &[i32],
    ) -> Vec<BankExpiryEvent> {
        let Some(&max_hours) = thresholds.first() else {
            return Vec::new();
        };
        if bank.available_count <= 0 {
            return Vec::new();
        }
        let Some(credits) = &bank.credits else {
            return Vec::new();
        };
        let horizon = now.add_secs(i64::from(max_hours) * 3_600);
        let mut groups: BTreeMap<String, (i64, UtcTimestamp)> = BTreeMap::new();
        for credit in credits {
            if credit.status.as_deref() != Some("available") {
                continue;
            }
            let Some(expires) = credit.expires_at else {
                continue;
            };
            if expires <= now || expires > horizon {
                continue;
            }
            let key = self.bank_key(credit);
            let prev_count = groups.get(&key).map_or(0, |(c, _)| *c);
            let next_count = if credit.id.is_none() {
                prev_count + 1
            } else {
                1
            };
            groups.insert(key, (next_count, expires));
        }

        let total_grouped: i64 = groups.values().map(|(c, _)| *c).sum();
        if total_grouped > bank.available_count {
            return Vec::new();
        }

        let complete = self.bank_inventory_is_complete(bank);
        let mut emitted = Vec::new();
        for (key, (count, expires)) in groups {
            let Some(stage) = Self::bank_stage(expires.seconds_since(now), thresholds) else {
                continue;
            };
            let pending_stage = self
                .state
                .pending_bank_baselines
                .as_ref()
                .is_some_and(|s| s.contains(&stage));
            if (self.suppress_first_bank || pending_stage) && !complete {
                continue;
            }
            if let Some(receipt) = self.state.receipts.get(&key)
                && receipt.stage <= stage
            {
                continue;
            }
            self.state.receipts.insert(
                key.clone(),
                BankReceipt {
                    stage,
                    expires_at: expires,
                },
            );
            emitted.push(BankExpiryEvent {
                key,
                stage,
                count,
                expires_at: expires,
            });
        }
        emitted
    }
}

fn is_valid_window(w: &QuotaWindowSnapshot) -> bool {
    w.used_percent.is_finite() && (0.0..=100.0).contains(&w.used_percent)
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}
