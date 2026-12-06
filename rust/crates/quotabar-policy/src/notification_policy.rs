//! Notification category/channel routing matrix, policy preferences, migration, and delivery snapshot.

use std::collections::{BTreeMap, BTreeSet};

use quotabar_model::UtcTimestamp;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// Reminder category routed through [`NotificationPolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationCategory {
    /// Quota recovered after exhaustion or cycle reset.
    QuotaRecovered,
    /// Bank credit expiring within 72-hour threshold family.
    BankExpiring72h,
    /// Bank credit expiring within 24-hour threshold family.
    BankExpiring24h,
    /// New application version is available.
    UpdateAvailable,
    /// Remaining quota crossed a configured low-quota threshold.
    QuotaLow,
    /// Quota window reached 0% remaining.
    QuotaExhausted,
}

impl NotificationCategory {
    /// Every notification category in canonical order.
    pub const ALL: [Self; 6] = [
        Self::QuotaRecovered,
        Self::BankExpiring72h,
        Self::BankExpiring24h,
        Self::UpdateAvailable,
        Self::QuotaLow,
        Self::QuotaExhausted,
    ];

    /// Queue priority (`0` is highest urgency, `4` is lowest).
    #[must_use]
    pub const fn priority(self) -> u8 {
        match self {
            Self::QuotaExhausted => 0,
            Self::QuotaLow => 1,
            Self::QuotaRecovered => 2,
            Self::BankExpiring72h | Self::BankExpiring24h => 3,
            Self::UpdateAvailable => 4,
        }
    }

    /// Canonical wire string matching `contracts/notifications/*.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::QuotaRecovered => "quotaRecovered",
            Self::BankExpiring72h => "bankExpiring72h",
            Self::BankExpiring24h => "bankExpiring24h",
            Self::UpdateAvailable => "updateAvailable",
            Self::QuotaLow => "quotaLow",
            Self::QuotaExhausted => "quotaExhausted",
        }
    }

    /// Parses a canonical camelCase category string.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "quotaRecovered" => Some(Self::QuotaRecovered),
            "bankExpiring72h" => Some(Self::BankExpiring72h),
            "bankExpiring24h" => Some(Self::BankExpiring24h),
            "updateAvailable" => Some(Self::UpdateAvailable),
            "quotaLow" => Some(Self::QuotaLow),
            "quotaExhausted" => Some(Self::QuotaExhausted),
            _ => None,
        }
    }
}

/// Delivery channel for a reminder notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationChannel {
    /// In-app floating bubble.
    Bubble,
    /// OS system notification center.
    System,
    /// Remote mobile push via Bark.
    Mobile,
}

impl NotificationChannel {
    /// Every notification channel in canonical order.
    pub const ALL: [Self; 3] = [Self::Bubble, Self::System, Self::Mobile];

    /// Canonical wire string matching `contracts/notifications/*.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bubble => "bubble",
            Self::System => "system",
            Self::Mobile => "mobile",
        }
    }

    /// Parses a canonical channel string.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "bubble" => Some(Self::Bubble),
            "system" => Some(Self::System),
            "mobile" => Some(Self::Mobile),
            _ => None,
        }
    }
}

/// Evaluation outcome produced by [`NotificationPolicy::decision`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationDecision {
    /// Delivery is permitted on the requested channel.
    Allowed,
    /// Category/threshold rule does not select this channel.
    RuleOff,
    /// Channel master switch is disabled.
    ChannelOff,
    /// Bubble channel is temporarily paused.
    Paused,
}

impl NotificationDecision {
    /// Canonical wire string matching `contracts/notifications/matrix-cases.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::RuleOff => "ruleOff",
            Self::ChannelOff => "channelOff",
            Self::Paused => "paused",
        }
    }
}

/// Legacy desktop notification delivery mode preserved for migration and preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationDeliveryMode {
    /// In-app bubble only.
    Bubble,
    /// OS system notification only.
    System,
    /// Both bubble and system notification.
    Both,
    /// Both desktop channels disabled.
    Off,
}

impl NotificationDeliveryMode {
    /// Returns true if bubble delivery is active.
    #[must_use]
    pub const fn uses_bubble(self) -> bool {
        matches!(self, Self::Bubble | Self::Both)
    }

    /// Returns true if OS system notification delivery is active.
    #[must_use]
    pub const fn uses_system(self) -> bool {
        matches!(self, Self::System | Self::Both)
    }

    /// Canonical camelCase string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bubble => "bubble",
            Self::System => "system",
            Self::Both => "both",
            Self::Off => "off",
        }
    }

    /// Numeric wire value used by C# `NotificationDeliveryModeConverter`.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Bubble => 0,
            Self::System => 1,
            Self::Both => 2,
            Self::Off => 3,
        }
    }

    /// Parses from either string (case-insensitive) or numeric code (`0..=3`).
    #[must_use]
    pub fn parse_str(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "bubble" => Some(Self::Bubble),
            "system" => Some(Self::System),
            "both" => Some(Self::Both),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    /// Parses from C# integer enum discriminant (`0..=3`).
    #[must_use]
    pub const fn from_i64(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::Bubble),
            1 => Some(Self::System),
            2 => Some(Self::Both),
            3 => Some(Self::Off),
            _ => None,
        }
    }
}

impl Serialize for NotificationDeliveryMode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for NotificationDeliveryMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl serde::de::Visitor<'_> for Visitor {
            type Value = NotificationDeliveryMode;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a delivery mode string or integer 0..=3")
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(NotificationDeliveryMode::parse_str(value)
                    .unwrap_or(NotificationDeliveryMode::Bubble))
            }

            fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
                Ok(NotificationDeliveryMode::from_i64(value)
                    .unwrap_or(NotificationDeliveryMode::Bubble))
            }

            fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Self::Value, E> {
                let signed = i64::try_from(value).unwrap_or(-1);
                Ok(NotificationDeliveryMode::from_i64(signed)
                    .unwrap_or(NotificationDeliveryMode::Bubble))
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

/// Persisted per-category and per-threshold notification routing matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationPolicyPreferences {
    /// True when decoding recovered from malformed/corrupt JSON (fail-closed, all channels off).
    pub recovered_invalid_data: bool,
    /// Schema version (`1`).
    pub schema: i32,
    /// Globally enabled channels.
    pub enabled_channels: BTreeSet<NotificationChannel>,
    /// Per-category enabled channels.
    pub rules: BTreeMap<NotificationCategory, BTreeSet<NotificationChannel>>,
    /// Legacy scalar low-quota threshold (`1..=99`, default `20`).
    pub low_remaining_threshold: i32,
    /// Optional dynamic list of low-quota thresholds (`1..=99`, descending, max 32).
    pub low_remaining_thresholds: Option<Vec<i32>>,
    /// Optional dynamic list of bank expiry hour stages (`1..=8760`, descending, max 32).
    pub bank_expiry_hours: Option<Vec<i32>>,
    /// Optional per-bank-hour channel map.
    pub bank_threshold_channels: Option<BTreeMap<i32, BTreeSet<NotificationChannel>>>,
    /// Optional bubble pause deadline.
    pub bubble_paused_until: Option<UtcTimestamp>,
}

impl Default for NotificationPolicyPreferences {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationPolicyPreferences {
    /// Creates default policy preferences (bubble enabled for recovery and 72h/24h bank).
    #[must_use]
    pub fn new() -> Self {
        let mut enabled_channels = BTreeSet::new();
        enabled_channels.insert(NotificationChannel::Bubble);
        let mut rules = BTreeMap::new();
        for cat in NotificationCategory::ALL {
            let mut set = BTreeSet::new();
            if matches!(
                cat,
                NotificationCategory::QuotaRecovered
                    | NotificationCategory::BankExpiring72h
                    | NotificationCategory::BankExpiring24h
            ) {
                set.insert(NotificationChannel::Bubble);
            }
            rules.insert(cat, set);
        }
        Self {
            recovered_invalid_data: false,
            schema: 1,
            enabled_channels,
            rules,
            low_remaining_threshold: 20,
            low_remaining_thresholds: None,
            bank_expiry_hours: None,
            bank_threshold_channels: None,
            bubble_paused_until: None,
        }
    }

    /// Creates fresh-install preferences with every category selecting all channels
    /// while keeping only `Bubble` globally enabled.
    #[must_use]
    pub fn all_selected() -> Self {
        let mut p = Self::new();
        let all: BTreeSet<NotificationChannel> = NotificationChannel::ALL.into_iter().collect();
        for cat in NotificationCategory::ALL {
            p.rules.insert(cat, all.clone());
        }
        p
    }

    /// Fail-closed safe fallback returned when policy JSON is corrupt or unknown schema.
    #[must_use]
    pub fn safe_fallback() -> Self {
        Self {
            recovered_invalid_data: true,
            schema: 1,
            enabled_channels: BTreeSet::new(),
            rules: BTreeMap::new(),
            low_remaining_threshold: 20,
            low_remaining_thresholds: None,
            bank_expiry_hours: None,
            bank_threshold_channels: None,
            bubble_paused_until: None,
        }
    }

    /// Deduplicates, filters to `[min, max]`, sorts descending, and caps at 32 items.
    #[must_use]
    pub fn normalize(values: &[i32], min: i32, max: i32) -> Vec<i32> {
        let unique: BTreeSet<i32> = values
            .iter()
            .copied()
            .filter(|&v| v >= min && v <= max)
            .collect();
        unique.into_iter().rev().take(32).collect()
    }

    /// Effective normalized low-remaining thresholds (`1..=99`).
    #[must_use]
    pub fn configured_low_thresholds(&self) -> Vec<i32> {
        match &self.low_remaining_thresholds {
            Some(list) => Self::normalize(list, 1, 99),
            None => Self::normalize(&[self.low_remaining_threshold], 1, 99),
        }
    }

    /// Effective normalized bank expiry hour stages (`1..=8760`).
    #[must_use]
    pub fn configured_bank_hours(&self) -> Vec<i32> {
        match &self.bank_expiry_hours {
            Some(list) => Self::normalize(list, 1, 8_760),
            None => Self::normalize(&[72, 24], 1, 8_760),
        }
    }

    /// Returns the channels enabled for a specific bank expiry stage `hours`.
    #[must_use]
    pub fn bank_channels(&self, hours: i32) -> BTreeSet<NotificationChannel> {
        if let Some(mapping) = &self.bank_threshold_channels {
            return mapping.get(&hours).cloned().unwrap_or_default();
        }
        let cat = if hours == 24 {
            NotificationCategory::BankExpiring24h
        } else {
            NotificationCategory::BankExpiring72h
        };
        self.rules.get(&cat).cloned().unwrap_or_default()
    }

    fn bank_channel_sets(&self) -> Vec<BTreeSet<NotificationChannel>> {
        let configured = self.configured_bank_hours();
        if configured.is_empty() {
            vec![
                self.rules
                    .get(&NotificationCategory::BankExpiring72h)
                    .cloned()
                    .unwrap_or_default(),
                self.rules
                    .get(&NotificationCategory::BankExpiring24h)
                    .cloned()
                    .unwrap_or_default(),
            ]
        } else {
            configured
                .into_iter()
                .map(|h| self.bank_channels(h))
                .collect()
        }
    }

    /// Returns the intersection of channels selected across all active bank hour stages.
    #[must_use]
    pub fn common_bank_channels(&self) -> BTreeSet<NotificationChannel> {
        let mut common: BTreeSet<NotificationChannel> =
            NotificationChannel::ALL.into_iter().collect();
        for set in self.bank_channel_sets() {
            common.retain(|ch| set.contains(ch));
        }
        common
    }

    /// Tri-state selection indicator for a channel across all bank stages:
    /// `Some(true)` = all selected, `Some(false)` = none selected, `None` = mixed.
    #[must_use]
    pub fn bank_channel_selected(&self, channel: NotificationChannel) -> Option<bool> {
        let sets = self.bank_channel_sets();
        let selected = sets.iter().filter(|s| s.contains(&channel)).count();
        if selected == 0 {
            Some(false)
        } else if selected == sets.len() {
            Some(true)
        } else {
            None
        }
    }

    /// Updates dynamic low-remaining thresholds, syncing the legacy scalar threshold to the highest.
    pub fn set_low_thresholds(&mut self, values: &[i32]) {
        let normalized = Self::normalize(values, 1, 99);
        if let Some(&first) = normalized.first() {
            self.low_remaining_threshold = first;
        }
        self.low_remaining_thresholds = Some(normalized);
    }

    /// Updates dynamic bank expiry hours, preserving channels for existing or aliased hours.
    pub fn set_bank_hours(&mut self, values: &[i32], aliases: &BTreeMap<i32, i32>) {
        let hours = Self::normalize(values, 1, 8_760);
        let inherited = self.common_bank_channels();
        let existing: BTreeSet<i32> = self.configured_bank_hours().into_iter().collect();
        let mut mapping = BTreeMap::new();
        for &hour in &hours {
            let channels = if let Some(&source) = aliases.get(&hour) {
                self.bank_channels(source)
            } else if existing.contains(&hour) {
                self.bank_channels(hour)
            } else {
                inherited.clone()
            };
            mapping.insert(hour, channels);
        }
        if hours.is_empty() {
            self.rules
                .insert(NotificationCategory::BankExpiring72h, inherited.clone());
            self.rules
                .insert(NotificationCategory::BankExpiring24h, inherited);
        }
        self.bank_expiry_hours = Some(hours);
        self.bank_threshold_channels = Some(mapping);
    }

    /// Enables or disables `channel` across all bank expiry stages and legacy bank categories.
    pub fn set_bank_channel(&mut self, channel: NotificationChannel, enabled: bool) {
        let mut mapping = BTreeMap::new();
        for hour in self.configured_bank_hours() {
            let mut set = self.bank_channels(hour);
            if enabled {
                set.insert(channel);
            } else {
                set.remove(&channel);
            }
            mapping.insert(hour, set);
        }
        self.bank_threshold_channels = Some(mapping);
        for cat in [
            NotificationCategory::BankExpiring72h,
            NotificationCategory::BankExpiring24h,
        ] {
            let entry = self.rules.entry(cat).or_default();
            if enabled {
                entry.insert(channel);
            } else {
                entry.remove(&channel);
            }
        }
    }

    /// Selects `channel` for every category and bank threshold.
    pub fn select_column(&mut self, channel: NotificationChannel) {
        for cat in NotificationCategory::ALL {
            self.rules.entry(cat).or_default().insert(channel);
        }
        self.set_bank_channel(channel, true);
    }

    /// Toggles `channel` across every category and bank threshold.
    pub fn toggle_column(&mut self, channel: NotificationChannel) {
        let all_ordinary = NotificationCategory::ALL
            .into_iter()
            .filter(|c| {
                !matches!(
                    c,
                    NotificationCategory::BankExpiring72h | NotificationCategory::BankExpiring24h
                )
            })
            .all(|cat| self.rules.get(&cat).is_some_and(|s| s.contains(&channel)));
        let enable = !(all_ordinary && self.bank_channel_selected(channel) == Some(true));
        for cat in NotificationCategory::ALL {
            let entry = self.rules.entry(cat).or_default();
            if enable {
                entry.insert(channel);
            } else {
                entry.remove(&channel);
            }
        }
        self.set_bank_channel(channel, enable);
    }

    /// Fail-closed JSON decoder compatible with both Swift and C# `notification-policy.json`.
    ///
    /// Malformed payloads or unknown schema versions never silently enable a channel; instead they
    /// return [`Self::safe_fallback`] with `recovered_invalid_data = true`.
    #[must_use]
    pub fn decode_json(json: &str) -> Self {
        let Ok(Value::Object(root)) = serde_json::from_str::<Value>(json) else {
            return Self::safe_fallback();
        };
        if root.get("schema").and_then(Value::as_i64) != Some(1) {
            return Self::safe_fallback();
        }
        let Some(enabled_channels) = decode_channel_set(root.get("enabledChannels")) else {
            return Self::safe_fallback();
        };
        let Some(Value::Object(raw_rules)) = root.get("rules") else {
            return Self::safe_fallback();
        };
        let mut rules = BTreeMap::new();
        for (key, value) in raw_rules {
            let Some(channels) = decode_channel_set(Some(value)) else {
                return Self::safe_fallback();
            };
            if let Some(cat) = NotificationCategory::parse(key) {
                rules.insert(cat, channels);
            }
        }

        let raw_threshold = root
            .get("lowRemainingThreshold")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or(20);
        let low_remaining_threshold = if (1..=99).contains(&raw_threshold) {
            raw_threshold
        } else {
            20
        };

        let low_remaining_thresholds =
            read_optional_thresholds(&root, "lowRemainingThresholds", 1, 99);
        let bank_expiry_hours = read_optional_thresholds(&root, "bankExpiryHours", 1, 8_760);
        let bank_threshold_channels = read_optional_bank_channels(&root);
        let bubble_paused_until = root
            .get("bubblePausedUntil")
            .and_then(|v| serde_json::from_value::<Option<UtcTimestamp>>(v.clone()).ok())
            .flatten();

        Self {
            recovered_invalid_data: false,
            schema: 1,
            enabled_channels,
            rules,
            low_remaining_threshold,
            low_remaining_thresholds,
            bank_expiry_hours,
            bank_threshold_channels,
            bubble_paused_until,
        }
    }

    /// Serializes preferences into canonical camelCase JSON matching `notification-policy.json`.
    ///
    /// # Errors
    /// Returns [`serde_json::Error`] if serialization fails.
    pub fn encode_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

fn decode_channel_set(value: Option<&Value>) -> Option<BTreeSet<NotificationChannel>> {
    let Value::Array(items) = value? else {
        return None;
    };
    let mut set = BTreeSet::new();
    for item in items {
        let s = item.as_str()?;
        let ch = NotificationChannel::parse(s)?;
        set.insert(ch);
    }
    Some(set)
}

fn read_optional_thresholds(
    root: &serde_json::Map<String, Value>,
    name: &str,
    min: i32,
    max: i32,
) -> Option<Vec<i32>> {
    let field = root.get(name)?;
    if field.is_null() {
        return None;
    }
    let Value::Array(items) = field else {
        return Some(Vec::new());
    };
    let mut values = Vec::with_capacity(items.len());
    for item in items {
        let Some(n) = item.as_i64().and_then(|v| i32::try_from(v).ok()) else {
            return Some(Vec::new());
        };
        values.push(n);
    }
    Some(NotificationPolicyPreferences::normalize(&values, min, max))
}

fn read_optional_bank_channels(
    root: &serde_json::Map<String, Value>,
) -> Option<BTreeMap<i32, BTreeSet<NotificationChannel>>> {
    let field = root.get("bankThresholdChannels")?;
    if field.is_null() {
        return None;
    }
    let Value::Object(map) = field else {
        return Some(BTreeMap::new());
    };
    let mut result = BTreeMap::new();
    for (k, v) in map {
        let Ok(hours) = k.parse::<i32>() else {
            return Some(BTreeMap::new());
        };
        if !(1..=8_760).contains(&hours) {
            continue;
        }
        let Some(channels) = decode_channel_set(Some(v)) else {
            return Some(BTreeMap::new());
        };
        result.insert(hours, channels);
    }
    Some(result)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PolicyWire<'a> {
    schema: i32,
    enabled_channels: &'a BTreeSet<NotificationChannel>,
    rules: BTreeMap<&'static str, &'a BTreeSet<NotificationChannel>>,
    low_remaining_threshold: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    bubble_paused_until: Option<UtcTimestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    low_remaining_thresholds: Option<&'a Vec<i32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bank_expiry_hours: Option<&'a Vec<i32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bank_threshold_channels: Option<BTreeMap<String, &'a BTreeSet<NotificationChannel>>>,
}

impl Serialize for NotificationPolicyPreferences {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let rules = self
            .rules
            .iter()
            .map(|(cat, ch)| (cat.as_str(), ch))
            .collect();
        let bank_threshold_channels = self.bank_threshold_channels.as_ref().map(|map| {
            map.iter()
                .map(|(hours, ch)| (hours.to_string(), ch))
                .collect()
        });
        let wire = PolicyWire {
            schema: self.schema,
            enabled_channels: &self.enabled_channels,
            rules,
            low_remaining_threshold: self.low_remaining_threshold,
            bubble_paused_until: self.bubble_paused_until,
            low_remaining_thresholds: self.low_remaining_thresholds.as_ref(),
            bank_expiry_hours: self.bank_expiry_hours.as_ref(),
            bank_threshold_channels,
        };
        wire.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for NotificationPolicyPreferences {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Ok(text) = serde_json::to_string(&value) else {
            return Ok(Self::safe_fallback());
        };
        Ok(Self::decode_json(&text))
    }
}

/// Pure notification routing policy evaluator.
pub struct NotificationPolicy;

impl NotificationPolicy {
    /// Evaluates whether `category` may deliver on `channel` at `now` under `preferences`.
    #[must_use]
    pub fn decision(
        category: NotificationCategory,
        channel: NotificationChannel,
        preferences: &NotificationPolicyPreferences,
        now: UtcTimestamp,
        threshold: Option<i32>,
    ) -> NotificationDecision {
        let selected = if let Some(threshold) = threshold {
            if category == NotificationCategory::QuotaLow
                && !preferences.configured_low_thresholds().contains(&threshold)
            {
                return NotificationDecision::RuleOff;
            }
            if matches!(
                category,
                NotificationCategory::BankExpiring72h | NotificationCategory::BankExpiring24h
            ) {
                if !preferences.configured_bank_hours().contains(&threshold) {
                    return NotificationDecision::RuleOff;
                }
                preferences.bank_channels(threshold)
            } else {
                preferences
                    .rules
                    .get(&category)
                    .cloned()
                    .unwrap_or_default()
            }
        } else {
            preferences
                .rules
                .get(&category)
                .cloned()
                .unwrap_or_default()
        };

        if !selected.contains(&channel) {
            return NotificationDecision::RuleOff;
        }
        if !preferences.enabled_channels.contains(&channel) {
            return NotificationDecision::ChannelOff;
        }
        if channel == NotificationChannel::Bubble
            && let Some(until) = preferences.bubble_paused_until
            && now < until
        {
            return NotificationDecision::Paused;
        }
        NotificationDecision::Allowed
    }
}

/// Legacy notification preference flags migrated once into [`NotificationPolicyPreferences`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct LegacyNotificationPreferences {
    /// Legacy desktop delivery mode.
    pub mode: NotificationDeliveryMode,
    /// Legacy recovery alert toggle.
    pub recovery: bool,
    /// Legacy celebration alert toggle.
    pub celebration: bool,
    /// Legacy bank expiry alert toggle.
    pub bank: bool,
    /// Legacy update reminders toggle.
    pub updates_reminders: bool,
    /// Legacy Bark mobile toggle.
    pub bark_enabled: bool,
    /// Optional bubble pause timestamp.
    pub paused_until: Option<UtcTimestamp>,
}

/// One-time migration from legacy preferences to [`NotificationPolicyPreferences`].
pub struct NotificationPolicyMigration;

impl NotificationPolicyMigration {
    /// Migrates `legacy` settings into matrix-based policy preferences without enabling
    /// previously non-existent low/exhausted quota rules.
    #[must_use]
    pub fn migrate(legacy: LegacyNotificationPreferences) -> NotificationPolicyPreferences {
        let mut channels = BTreeSet::new();
        if legacy.mode.uses_bubble() {
            channels.insert(NotificationChannel::Bubble);
        }
        if legacy.mode.uses_system() {
            channels.insert(NotificationChannel::System);
        }
        if legacy.bark_enabled {
            channels.insert(NotificationChannel::Mobile);
        }

        let mut prefs = NotificationPolicyPreferences::new();
        prefs.enabled_channels.clone_from(&channels);
        prefs.bubble_paused_until = legacy.paused_until;
        for cat in NotificationCategory::ALL {
            let enabled = match cat {
                NotificationCategory::QuotaRecovered => legacy.recovery || legacy.celebration,
                NotificationCategory::BankExpiring72h | NotificationCategory::BankExpiring24h => {
                    legacy.bank
                }
                NotificationCategory::UpdateAvailable => legacy.updates_reminders,
                NotificationCategory::QuotaLow | NotificationCategory::QuotaExhausted => false,
            };
            prefs.rules.insert(
                cat,
                if enabled {
                    channels.clone()
                } else {
                    BTreeSet::new()
                },
            );
        }
        prefs
    }
}

/// Immutable-growth delivery eligibility snapshot for an individual notification event.
///
/// Eligibility may shrink when preferences tighten, but never expands if a channel is enabled later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationDeliverySnapshot {
    /// Event category.
    pub category: NotificationCategory,
    /// Optional threshold value associated with the event.
    pub threshold: Option<i32>,
    eligible: BTreeSet<NotificationChannel>,
    accepted: BTreeSet<NotificationChannel>,
}

impl NotificationDeliverySnapshot {
    /// Captures initial channel eligibility for an event at creation time.
    #[must_use]
    pub fn new(
        category: NotificationCategory,
        preferences: &NotificationPolicyPreferences,
        now: UtcTimestamp,
        threshold: Option<i32>,
    ) -> Self {
        let eligible = NotificationChannel::ALL
            .into_iter()
            .filter(|&ch| {
                NotificationPolicy::decision(category, ch, preferences, now, threshold)
                    == NotificationDecision::Allowed
            })
            .collect();
        Self {
            category,
            threshold,
            eligible,
            accepted: BTreeSet::new(),
        }
    }

    /// Returns currently eligible channels.
    #[must_use]
    pub const fn eligible(&self) -> &BTreeSet<NotificationChannel> {
        &self.eligible
    }

    /// Returns channels that have already accepted delivery.
    #[must_use]
    pub const fn accepted(&self) -> &BTreeSet<NotificationChannel> {
        &self.accepted
    }

    /// Shrinks eligibility against updated `preferences`.
    pub fn restrict(&mut self, preferences: &NotificationPolicyPreferences, now: UtcTimestamp) {
        self.eligible.retain(|&ch| {
            NotificationPolicy::decision(self.category, ch, preferences, now, self.threshold)
                == NotificationDecision::Allowed
        });
    }

    /// Returns true if `channel` is still eligible, not yet accepted, and allowed by `preferences`.
    #[must_use]
    pub fn allows(
        &self,
        channel: NotificationChannel,
        preferences: &NotificationPolicyPreferences,
        now: UtcTimestamp,
    ) -> bool {
        self.eligible.contains(&channel)
            && !self.accepted.contains(&channel)
            && NotificationPolicy::decision(
                self.category,
                channel,
                preferences,
                now,
                self.threshold,
            ) == NotificationDecision::Allowed
    }

    /// Records that `channel` accepted delivery of this notification.
    pub fn record_accepted(&mut self, channel: NotificationChannel) {
        self.accepted.insert(channel);
    }
}
