//! Pure JSON decoders for rate limits, daily token usage, and account identity payloads.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::quota::{
    AccountIdentity, AccountIdentityDecodingError, AllowanceSnapshot, BankResetCredit,
    BankResetSummary, CreditBalance, QuotaWindowSnapshot, RateLimitDecodingError,
    TokenUsageAvailability, TokenUsageCycle, TokenUsageDay, TokenUsageDecodingError,
    TokenUsageSnapshot, TokenUsageSummary,
};
use crate::time::{TimeZoneOffset, UtcTimestamp};

/// Decoder for `account/rateLimits/read` responses and `account/rateLimits/updated` notifications.
pub struct RateLimitDecoder;

impl RateLimitDecoder {
    /// Decodes a rate-limit read response JSON payload into an [`AllowanceSnapshot`].
    ///
    /// # Errors
    /// Returns [`RateLimitDecodingError`] when the payload is malformed or missing required fields.
    pub fn decode_response(
        data: &[u8],
        received_at: UtcTimestamp,
    ) -> Result<AllowanceSnapshot, RateLimitDecodingError> {
        let root = parse_json_object(data)?;
        let container = root
            .get("result")
            .and_then(Value::as_object)
            .unwrap_or(&root);
        decode_container(container, received_at)
    }

    /// Decodes an `account/rateLimits/updated` notification JSON payload.
    ///
    /// # Errors
    /// Returns [`RateLimitDecodingError`] when the method does not match or fields are invalid.
    pub fn decode_notification(
        data: &[u8],
        received_at: UtcTimestamp,
    ) -> Result<AllowanceSnapshot, RateLimitDecodingError> {
        let root = parse_json_object(data)?;
        let method = root.get("method").and_then(Value::as_str);
        let Some(params) = root.get("params").and_then(Value::as_object) else {
            return Err(RateLimitDecodingError::MissingCodexBucket);
        };
        if method != Some("account/rateLimits/updated") {
            return Err(RateLimitDecodingError::MissingCodexBucket);
        }
        decode_container(params, received_at)
    }
}

fn parse_json_object(data: &[u8]) -> Result<Map<String, Value>, RateLimitDecodingError> {
    let value: Value =
        serde_json::from_slice(data).map_err(|_| RateLimitDecodingError::InvalidJson)?;
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(RateLimitDecodingError::InvalidJson),
    }
}

fn decode_container(
    container: &Map<String, Value>,
    received_at: UtcTimestamp,
) -> Result<AllowanceSnapshot, RateLimitDecodingError> {
    let bucket: Option<&Map<String, Value>> = if let Some(codex) = container
        .get("rateLimitsByLimitId")
        .and_then(Value::as_object)
        .and_then(|buckets| buckets.get("codex"))
        .and_then(Value::as_object)
    {
        Some(codex)
    } else if let Some(direct) = container.get("rateLimits").and_then(Value::as_object) {
        let limit_id = direct.get("limitId").and_then(Value::as_str);
        if limit_id.is_none() || limit_id == Some("codex") {
            Some(direct)
        } else {
            None
        }
    } else if container
        .get("primary")
        .and_then(Value::as_object)
        .is_some()
    {
        Some(container)
    } else {
        None
    };

    let Some(bucket) = bucket else {
        return Err(RateLimitDecodingError::MissingCodexBucket);
    };
    let Some(primary) = bucket.get("primary").and_then(Value::as_object) else {
        return Err(RateLimitDecodingError::MissingCodexBucket);
    };

    let used_percent =
        json_f64(primary.get("usedPercent")).ok_or(RateLimitDecodingError::MissingUsedPercent)?;
    let reset_timestamp =
        json_f64(primary.get("resetsAt")).ok_or(RateLimitDecodingError::MissingResetTime)?;
    if !used_percent.is_finite() || !reset_timestamp.is_finite() || reset_timestamp <= 0.0 {
        return Err(RateLimitDecodingError::InvalidNumber);
    }
    let resets_at = UtcTimestamp::from_secs_f64(reset_timestamp)
        .ok_or(RateLimitDecodingError::InvalidNumber)?;

    let remaining_percent = rounded_remaining_percent(used_percent);
    let window_duration_mins = json_i64_trunc(primary.get("windowDurationMins"));
    let plan_type = bucket
        .get("planType")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let credits = decode_credits(bucket.get("credits"));
    let bank = decode_bank(container.get("rateLimitResetCredits"));
    let secondary = decode_window(bucket.get("secondary").and_then(Value::as_object));

    Ok(AllowanceSnapshot::new(
        used_percent,
        remaining_percent,
        resets_at,
        received_at,
        window_duration_mins,
        plan_type,
        credits,
        bank,
        secondary,
    ))
}

fn decode_window(window: Option<&Map<String, Value>>) -> Option<QuotaWindowSnapshot> {
    let window = window?;
    let used_percent = json_f64(window.get("usedPercent"))?;
    let reset_timestamp = json_f64(window.get("resetsAt"))?;
    if !used_percent.is_finite() || !reset_timestamp.is_finite() || reset_timestamp <= 0.0 {
        return None;
    }
    let resets_at = UtcTimestamp::from_secs_f64(reset_timestamp)?;
    Some(QuotaWindowSnapshot {
        used_percent,
        remaining_percent: rounded_remaining_percent(used_percent),
        resets_at,
        window_duration_mins: json_i64_trunc(window.get("windowDurationMins")),
    })
}

fn decode_credits(value: Option<&Value>) -> Option<CreditBalance> {
    let obj = value?.as_object()?;
    Some(CreditBalance {
        has_credits: obj
            .get("hasCredits")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        unlimited: obj
            .get("unlimited")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        balance: obj
            .get("balance")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

fn decode_bank(value: Option<&Value>) -> Option<BankResetSummary> {
    let obj = value?.as_object()?;
    let raw_count = json_i64_trunc(obj.get("availableCount"))?;
    let details = match obj.get("credits") {
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .filter_map(Value::as_object)
                .map(|detail| BankResetCredit {
                    id: detail.get("id").and_then(Value::as_str).map(str::to_owned),
                    reset_type: detail
                        .get("resetType")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    status: detail
                        .get("status")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    granted_at: json_timestamp(detail.get("grantedAt")),
                    expires_at: json_timestamp(detail.get("expiresAt")),
                    title: detail
                        .get("title")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    description: detail
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                })
                .collect(),
        ),
        _ => None,
    };
    Some(BankResetSummary {
        available_count: raw_count.max(0),
        credits: details,
    })
}

#[allow(clippy::cast_possible_truncation)]
fn rounded_remaining_percent(used_percent: f64) -> i32 {
    (100.0 - used_percent).clamp(0.0, 100.0).round() as i32
}

fn json_f64(value: Option<&Value>) -> Option<f64> {
    let Value::Number(num) = value? else {
        return None;
    };
    num.as_f64()
}

#[allow(clippy::cast_possible_truncation)]
fn json_i64_trunc(value: Option<&Value>) -> Option<i64> {
    let Value::Number(num) = value? else {
        return None;
    };
    if let Some(i) = num.as_i64() {
        return Some(i);
    }
    if let Some(u) = num.as_u64() {
        return i64::try_from(u).ok();
    }
    let f = num.as_f64()?;
    if !f.is_finite() {
        return None;
    }
    Some(f.trunc() as i64)
}

fn json_timestamp(value: Option<&Value>) -> Option<UtcTimestamp> {
    let ts = json_f64(value)?;
    if !ts.is_finite() || ts <= 0.0 {
        return None;
    }
    UtcTimestamp::from_secs_f64(ts)
}

/// Decoder for daily token-usage JSON-RPC responses.
pub struct TokenUsageDecoder;

impl TokenUsageDecoder {
    /// Decodes a token-usage JSON-RPC response into a [`TokenUsageSnapshot`].
    ///
    /// # Errors
    /// Returns [`TokenUsageDecodingError`] on malformed JSON, RPC error (`-32601` -> `Unsupported`),
    /// or invalid bucket/summary numbers.
    pub fn decode_response(
        data: &[u8],
        received_at: UtcTimestamp,
        tz: TimeZoneOffset,
    ) -> Result<TokenUsageSnapshot, TokenUsageDecodingError> {
        let value: Value =
            serde_json::from_slice(data).map_err(|_| TokenUsageDecodingError::InvalidJson)?;
        let Value::Object(root) = value else {
            return Err(TokenUsageDecodingError::InvalidJson);
        };
        if let Some(error) = root.get("error").and_then(Value::as_object) {
            if error.get("code").and_then(Value::as_i64) == Some(-32601) {
                return Err(TokenUsageDecodingError::Unsupported);
            }
            return Err(TokenUsageDecodingError::Unavailable);
        }

        let response = root
            .get("result")
            .and_then(Value::as_object)
            .unwrap_or(&root);
        let daily_buckets = decode_token_buckets(response.get("dailyUsageBuckets"), tz)?;
        let summary = decode_token_summary(response.get("summary"))?;
        Ok(TokenUsageSnapshot {
            received_at,
            daily_buckets,
            summary,
            availability: TokenUsageAvailability::Available,
        })
    }
}

fn decode_token_buckets(
    value: Option<&Value>,
    tz: TimeZoneOffset,
) -> Result<Vec<TokenUsageDay>, TokenUsageDecodingError> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(raw_buckets)) => {
            let mut result = Vec::with_capacity(raw_buckets.len());
            for item in raw_buckets {
                let Some(bucket) = item.as_object() else {
                    return Err(TokenUsageDecodingError::InvalidDate);
                };
                let Some(start_date) = bucket.get("startDate").and_then(Value::as_str) else {
                    return Err(TokenUsageDecodingError::InvalidDate);
                };
                let date = UtcTimestamp::parse_ymd(start_date, tz)
                    .map_err(|_| TokenUsageDecodingError::InvalidDate)?;
                let Some(tokens) = strict_non_negative_i64(bucket.get("tokens")) else {
                    return Err(TokenUsageDecodingError::InvalidTokens);
                };
                result.push(TokenUsageDay::new(date, tokens, tz));
            }
            Ok(result)
        }
        Some(_) => Err(TokenUsageDecodingError::InvalidJson),
    }
}

fn decode_token_summary(
    value: Option<&Value>,
) -> Result<Option<TokenUsageSummary>, TokenUsageDecodingError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(summary)) => Ok(Some(TokenUsageSummary {
            lifetime_tokens: optional_non_negative_i64(summary.get("lifetimeTokens"))?,
            peak_daily_tokens: optional_non_negative_i64(summary.get("peakDailyTokens"))?,
            longest_running_turn_sec: optional_non_negative_i64(
                summary.get("longestRunningTurnSec"),
            )?,
            current_streak_days: optional_non_negative_i64(summary.get("currentStreakDays"))?,
            longest_streak_days: optional_non_negative_i64(summary.get("longestStreakDays"))?,
        })),
        Some(_) => Err(TokenUsageDecodingError::InvalidJson),
    }
}

fn optional_non_negative_i64(
    value: Option<&Value>,
) -> Result<Option<i64>, TokenUsageDecodingError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(v) => strict_non_negative_i64(Some(v))
            .map(Some)
            .ok_or(TokenUsageDecodingError::InvalidNumber),
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn strict_non_negative_i64(value: Option<&Value>) -> Option<i64> {
    let Value::Number(num) = value? else {
        return None;
    };
    if let Some(i) = num.as_i64() {
        return (i >= 0).then_some(i);
    }
    if let Some(u) = num.as_u64() {
        return i64::try_from(u).ok();
    }
    let f = num.as_f64()?;
    // `i64::MAX as f64` rounds up to `2^63` (`9223372036854775808.0`), so `>=`
    // rejects `2^63` and every larger value without clamping.
    if !f.is_finite() || f < 0.0 || f >= (i64::MAX as f64) || f.fract() != 0.0 {
        return None;
    }
    Some(f as i64)
}

/// Pure windowing calculations aligning daily token usage with the active quota cycle.
pub struct TokenUsageWindow;

impl TokenUsageWindow {
    /// Returns the 7 reference days displayed in the token-usage chart.
    #[must_use]
    pub fn reference_days(
        snapshot: &TokenUsageSnapshot,
        allowance: &AllowanceSnapshot,
        now: UtcTimestamp,
        tz: TimeZoneOffset,
    ) -> Vec<TokenUsageDay> {
        let usage_window = allowance.token_usage_window();
        let Some(duration_mins) = usage_window.window_duration_mins.filter(|&m| m > 0) else {
            let end_day = now.start_of_day(tz);
            return (-6..=0)
                .map(|offset| TokenUsageDay::new(end_day.add_days(offset), 0, tz))
                .collect();
        };

        let period_start = usage_window
            .resets_at
            .add_secs(duration_mins.saturating_mul(-60));
        let start_day = period_start.start_of_day(tz);
        let latest_known_day = now.min(usage_window.resets_at).start_of_day(tz);
        let reference_dates: Vec<UtcTimestamp> =
            (0..7).map(|offset| start_day.add_days(offset)).collect();

        if snapshot.availability != TokenUsageAvailability::Available {
            return reference_dates
                .into_iter()
                .map(|date| TokenUsageDay::new(date, 0, tz))
                .collect();
        }

        let mut tokens_by_day: BTreeMap<UtcTimestamp, i64> = BTreeMap::new();
        for bucket in &snapshot.daily_buckets {
            let date = bucket.date.start_of_day(tz);
            if date < start_day || date > latest_known_day {
                continue;
            }
            let current = tokens_by_day.get(&date).copied().unwrap_or(0);
            let Some(next) = current.checked_add(bucket.tokens) else {
                return reference_dates
                    .into_iter()
                    .map(|d| TokenUsageDay::new(d, 0, tz))
                    .collect();
            };
            tokens_by_day.insert(date, next);
        }

        reference_dates
            .into_iter()
            .map(|date| {
                let tokens = if date <= latest_known_day {
                    tokens_by_day.get(&date).copied().unwrap_or(0)
                } else {
                    0
                };
                TokenUsageDay::new(date, tokens, tz)
            })
            .collect()
    }

    /// Computes the current quota cycle's daily buckets and total token count.
    #[must_use]
    pub fn current_cycle(
        snapshot: &TokenUsageSnapshot,
        allowance: &AllowanceSnapshot,
        now: UtcTimestamp,
        tz: TimeZoneOffset,
    ) -> Option<TokenUsageCycle> {
        let usage_window = allowance.token_usage_window();
        let duration_mins = usage_window.window_duration_mins.filter(|&m| m > 0)?;

        let period_start = usage_window
            .resets_at
            .add_secs(duration_mins.saturating_mul(-60));
        let start_day = period_start.start_of_day(tz);
        let end_day = now.min(usage_window.resets_at).start_of_day(tz);
        if start_day > end_day {
            return Some(TokenUsageCycle {
                daily_buckets: Vec::new(),
                total_tokens: 0,
            });
        }

        let mut tokens_by_day: BTreeMap<UtcTimestamp, i64> = BTreeMap::new();
        for bucket in &snapshot.daily_buckets {
            let date = bucket.date.start_of_day(tz);
            let current = tokens_by_day.get(&date).copied().unwrap_or(0);
            let next = current.checked_add(bucket.tokens)?;
            tokens_by_day.insert(date, next);
        }

        let mut days = Vec::new();
        let mut total_tokens = 0_i64;
        let mut day = start_day;
        while day <= end_day {
            let tokens = tokens_by_day.get(&day).copied().unwrap_or(0);
            total_tokens = total_tokens.checked_add(tokens)?;
            days.push(TokenUsageDay::new(day, tokens, tz));
            day = day.add_days(1);
        }

        Some(TokenUsageCycle {
            daily_buckets: days,
            total_tokens,
        })
    }
}

/// Decoder for account profile JSON-RPC responses.
pub struct AccountIdentityDecoder;

impl AccountIdentityDecoder {
    /// Decodes an account response JSON payload into an [`AccountIdentity`].
    ///
    /// # Errors
    /// Returns [`AccountIdentityDecodingError`] when `result.account` is missing or empty.
    pub fn decode_response(data: &[u8]) -> Result<AccountIdentity, AccountIdentityDecodingError> {
        let value: Value =
            serde_json::from_slice(data).map_err(|_| AccountIdentityDecodingError::InvalidJson)?;
        let Some(account) = value
            .as_object()
            .and_then(|root| root.get("result"))
            .and_then(Value::as_object)
            .and_then(|res| res.get("account"))
            .and_then(Value::as_object)
        else {
            return Err(AccountIdentityDecodingError::InvalidJson);
        };

        let profile = account.get("profile").and_then(Value::as_object);
        let display_name =
            first_string(account, &["displayName", "display_name", "name"]).or_else(|| {
                profile.and_then(|p| first_string(p, &["displayName", "display_name", "name"]))
            });
        let email = first_string(account, &["email"])
            .or_else(|| profile.and_then(|p| first_string(p, &["email"])));
        let avatar_url = first_string(
            account,
            &[
                "avatarUrl",
                "avatarURL",
                "avatar_url",
                "imageUrl",
                "image_url",
            ],
        )
        .or_else(|| {
            profile.and_then(|p| {
                first_string(
                    p,
                    &[
                        "avatarUrl",
                        "avatarURL",
                        "avatar_url",
                        "imageUrl",
                        "image_url",
                    ],
                )
            })
        });

        if display_name.is_none() && email.is_none() && avatar_url.is_none() {
            return Err(AccountIdentityDecodingError::MissingAccount);
        }

        Ok(AccountIdentity {
            display_name,
            email,
            avatar_url,
        })
    }
}

fn first_string(obj: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| obj.get(*key).and_then(Value::as_str).map(str::to_owned))
}
