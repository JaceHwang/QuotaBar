//! Core quota, credit, bank, token usage, and account identity domain types.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::time::{TimeZoneOffset, UtcTimestamp};

/// Credit balance attached to an account rate-limit snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditBalance {
    /// Whether the account has credits available.
    pub has_credits: bool,
    /// Whether the account has unlimited credits.
    pub unlimited: bool,
    /// Optional raw formatted credit balance string.
    pub balance: Option<String>,
}

/// Individual Bank reset credit item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankResetCredit {
    /// Optional server-assigned credit identifier.
    pub id: Option<String>,
    /// Optional reset credit type string.
    pub reset_type: Option<String>,
    /// Optional credit status (`"available"`, `"used"`, `"expired"`).
    pub status: Option<String>,
    /// Optional grant timestamp.
    pub granted_at: Option<UtcTimestamp>,
    /// Optional expiration timestamp.
    pub expires_at: Option<UtcTimestamp>,
    /// Optional display title.
    pub title: Option<String>,
    /// Optional display description.
    pub description: Option<String>,
}

/// Summary of read-only Bank reset credits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankResetSummary {
    /// Total count of available reset credits reported by the server.
    pub available_count: i64,
    /// Optional per-credit details when supplied by the server.
    pub credits: Option<Vec<BankResetCredit>>,
}

/// Single quota window snapshot (e.g. primary 5-hour or secondary 7-day window).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindowSnapshot {
    /// Raw used percentage (`0.0..=100.0`).
    pub used_percent: f64,
    /// Rounded remaining percentage (`0..=100`).
    pub remaining_percent: i32,
    /// Window reset timestamp.
    pub resets_at: UtcTimestamp,
    /// Optional window duration in minutes.
    pub window_duration_mins: Option<i64>,
}

/// Complete quota allowance snapshot decoded from app-server rate-limit payloads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowanceSnapshot {
    /// Primary quota window.
    pub primary: QuotaWindowSnapshot,
    /// Optional secondary quota window.
    pub secondary: Option<QuotaWindowSnapshot>,
    /// Timestamp when this snapshot was received.
    pub received_at: UtcTimestamp,
    /// Optional plan type identifier (e.g. `"plus"`, `"pro"`).
    pub plan_type: Option<String>,
    /// Optional credit balance information.
    pub credits: Option<CreditBalance>,
    /// Optional Bank reset credits summary.
    pub bank: Option<BankResetSummary>,
}

impl AllowanceSnapshot {
    /// Convenience constructor matching the primary-window fields.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        used_percent: f64,
        remaining_percent: i32,
        resets_at: UtcTimestamp,
        received_at: UtcTimestamp,
        window_duration_mins: Option<i64>,
        plan_type: Option<String>,
        credits: Option<CreditBalance>,
        bank: Option<BankResetSummary>,
        secondary: Option<QuotaWindowSnapshot>,
    ) -> Self {
        Self {
            primary: QuotaWindowSnapshot {
                used_percent,
                remaining_percent,
                resets_at,
                window_duration_mins,
            },
            secondary,
            received_at,
            plan_type,
            credits,
            bank,
        }
    }

    /// Primary used percentage.
    #[must_use]
    pub const fn used_percent(&self) -> f64 {
        self.primary.used_percent
    }

    /// Primary remaining percentage.
    #[must_use]
    pub const fn remaining_percent(&self) -> i32 {
        self.primary.remaining_percent
    }

    /// Primary reset timestamp.
    #[must_use]
    pub const fn resets_at(&self) -> UtcTimestamp {
        self.primary.resets_at
    }

    /// Primary window duration in minutes.
    #[must_use]
    pub const fn window_duration_mins(&self) -> Option<i64> {
        self.primary.window_duration_mins
    }

    /// Returns the period-level quota window used for token usage bucketing.
    ///
    /// In dual-quota accounts, selects the longest available window (normally the 7-day secondary
    /// window) rather than the short 5-hour interaction window.
    #[must_use]
    pub fn token_usage_window(&self) -> &QuotaWindowSnapshot {
        match &self.secondary {
            Some(secondary)
                if secondary.window_duration_mins.unwrap_or(0)
                    > self.primary.window_duration_mins.unwrap_or(0) =>
            {
                secondary
            }
            _ => &self.primary,
        }
    }

    /// Merges missing supplementary fields (window duration, plan, credits, bank, secondary)
    /// from an earlier full snapshot into a partial update snapshot.
    #[must_use]
    pub fn merging_supplementary(&self, previous: Option<&Self>) -> Self {
        let Some(prev) = previous else {
            return self.clone();
        };
        Self {
            primary: QuotaWindowSnapshot {
                used_percent: self.primary.used_percent,
                remaining_percent: self.primary.remaining_percent,
                resets_at: self.primary.resets_at,
                window_duration_mins: self
                    .primary
                    .window_duration_mins
                    .or(prev.primary.window_duration_mins),
            },
            secondary: self.secondary.clone().or_else(|| prev.secondary.clone()),
            received_at: self.received_at,
            plan_type: self.plan_type.clone().or_else(|| prev.plan_type.clone()),
            credits: self.credits.clone().or_else(|| prev.credits.clone()),
            bank: self.bank.clone().or_else(|| prev.bank.clone()),
        }
    }
}

/// Decoding errors for rate-limit responses and notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateLimitDecodingError {
    /// Payload is not a valid JSON object.
    InvalidJson,
    /// Required `codex` rate-limit bucket or `primary` window is missing.
    MissingCodexBucket,
    /// Required `usedPercent` number is missing.
    MissingUsedPercent,
    /// Required `resetsAt` timestamp is missing.
    MissingResetTime,
    /// Numeric value is non-finite or non-positive where invalid.
    InvalidNumber,
}

impl fmt::Display for RateLimitDecodingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson => f.write_str("Invalid rate-limit JSON"),
            Self::MissingCodexBucket => f.write_str("Missing codex rate-limit bucket"),
            Self::MissingUsedPercent => f.write_str("Missing usedPercent"),
            Self::MissingResetTime => f.write_str("Missing resetsAt"),
            Self::InvalidNumber => f.write_str("Invalid rate-limit numeric field"),
        }
    }
}

impl std::error::Error for RateLimitDecodingError {}

/// Availability state for daily token-usage statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenUsageAvailability {
    /// Token usage data is present and valid.
    Available,
    /// Token usage data is temporarily unavailable.
    Unavailable,
    /// Token usage RPC method is unsupported by the bundled runtime.
    Unsupported,
}

/// Token usage count normalized to a local calendar day start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageDay {
    /// Midnight timestamp of the day in the active timezone.
    pub date: UtcTimestamp,
    /// Non-negative token count for the day.
    pub tokens: i64,
}

impl TokenUsageDay {
    /// Creates a daily bucket normalized to start-of-day in `tz`.
    #[must_use]
    pub const fn new(date: UtcTimestamp, tokens: i64, tz: TimeZoneOffset) -> Self {
        Self {
            date: date.start_of_day(tz),
            tokens,
        }
    }
}

/// Optional summary statistics attached to token usage responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageSummary {
    /// Lifetime tokens across all periods.
    pub lifetime_tokens: Option<i64>,
    /// Peak daily token count.
    pub peak_daily_tokens: Option<i64>,
    /// Longest running turn in seconds.
    pub longest_running_turn_sec: Option<i64>,
    /// Current active streak in days.
    pub current_streak_days: Option<i64>,
    /// Longest recorded streak in days.
    pub longest_streak_days: Option<i64>,
}

/// Complete decoded token-usage snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageSnapshot {
    /// Timestamp when this snapshot was received.
    pub received_at: UtcTimestamp,
    /// Daily usage buckets.
    pub daily_buckets: Vec<TokenUsageDay>,
    /// Optional summary statistics.
    pub summary: Option<TokenUsageSummary>,
    /// Availability classification.
    pub availability: TokenUsageAvailability,
}

/// Aggregated token usage for the current quota cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsageCycle {
    /// Daily buckets spanning the current cycle.
    pub daily_buckets: Vec<TokenUsageDay>,
    /// Sum of tokens across all days in the current cycle.
    pub total_tokens: i64,
}

/// Decoding errors for token usage responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenUsageDecodingError {
    /// Payload is not valid JSON or violates container structure.
    InvalidJson,
    /// Server reported a non-method-not-found RPC error.
    Unavailable,
    /// Server reported JSON-RPC `-32601` (method not found / unsupported).
    Unsupported,
    /// Bucket `startDate` is missing or not a valid `YYYY-MM-DD` date.
    InvalidDate,
    /// Bucket `tokens` is missing, non-integer, or negative.
    InvalidTokens,
    /// Summary numeric field is invalid or negative.
    InvalidNumber,
}

impl fmt::Display for TokenUsageDecodingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson => f.write_str("Invalid token usage JSON"),
            Self::Unavailable => f.write_str("Token usage unavailable"),
            Self::Unsupported => f.write_str("Token usage unsupported"),
            Self::InvalidDate => f.write_str("Invalid token usage bucket date"),
            Self::InvalidTokens => f.write_str("Invalid token usage count"),
            Self::InvalidNumber => f.write_str("Invalid token usage summary number"),
        }
    }
}

impl std::error::Error for TokenUsageDecodingError {}

/// Account display identity used in the detail footer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountIdentity {
    /// Optional human display name.
    pub display_name: Option<String>,
    /// Optional email address.
    pub email: Option<String>,
    /// Optional avatar URL string.
    pub avatar_url: Option<String>,
}

impl AccountIdentity {
    /// Returns the trimmed display name if non-empty, otherwise trimmed email if non-empty.
    #[must_use]
    pub fn preferred_name(&self) -> Option<&str> {
        if let Some(name) = self.display_name.as_deref() {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
        if let Some(email) = self.email.as_deref() {
            let trimmed = email.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
        None
    }
}

/// Decoding errors for account identity responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountIdentityDecodingError {
    /// Payload is malformed or missing `result.account`.
    InvalidJson,
    /// Account object contains none of display name, email, or avatar URL.
    MissingAccount,
}

impl fmt::Display for AccountIdentityDecodingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson => f.write_str("Invalid account identity JSON"),
            Self::MissingAccount => f.write_str("Missing account identity fields"),
        }
    }
}

impl std::error::Error for AccountIdentityDecodingError {}
