//! Bark mobile push preferences, device key validation, grapheme-safe payload encoding, and HTTP response classification.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// Persisted Bark mobile push configuration (schema version 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarkPreferences {
    /// Schema version (`1`).
    pub schema: i32,
    /// Whether Bark remote mobile push is enabled.
    pub enabled: bool,
    /// Unique configuration generation rotated whenever credentials change.
    pub configuration_generation: String,
}

impl Default for BarkPreferences {
    fn default() -> Self {
        Self::new(false, "default")
    }
}

impl BarkPreferences {
    /// Creates Bark preferences with explicit generation string.
    #[must_use]
    pub fn new(enabled: bool, configuration_generation: impl Into<String>) -> Self {
        Self {
            schema: 1,
            enabled,
            configuration_generation: configuration_generation.into(),
        }
    }

    /// Validates schema and generation, falling back to disabled defaults if invalid.
    #[must_use]
    pub fn validated(self, fallback_generation: &str) -> Self {
        if self.schema == 1 && !self.configuration_generation.trim().is_empty() {
            self
        } else {
            Self::new(false, fallback_generation)
        }
    }
}

impl Serialize for BarkPreferences {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            #[serde(rename = "Schema")]
            schema: i32,
            #[serde(rename = "Enabled")]
            enabled: bool,
            #[serde(rename = "ConfigurationGeneration")]
            configuration_generation: &'a str,
        }
        Wire {
            schema: 1,
            enabled: self.enabled,
            configuration_generation: &self.configuration_generation,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for BarkPreferences {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let Some(obj) = value.as_object() else {
            return Ok(Self::default());
        };
        if let Some(schema) = obj.get("Schema").or_else(|| obj.get("schema"))
            && schema.as_i64() != Some(1)
        {
            return Ok(Self::default());
        }
        let enabled = obj
            .get("Enabled")
            .or_else(|| obj.get("enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let generation = obj
            .get("ConfigurationGeneration")
            .or_else(|| obj.get("configurationGeneration"))
            .and_then(Value::as_str)
            .map_or_else(|| "default".to_owned(), str::to_owned);
        Ok(Self::new(enabled, generation).validated("default"))
    }
}

/// Unique identity for deduplicating Bark push attempts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BarkEventIdentity {
    /// Event identifier.
    #[serde(alias = "Id")]
    pub id: String,
    /// Reminder generation (`"initial"` by default).
    #[serde(alias = "Generation")]
    pub generation: String,
}

impl BarkEventIdentity {
    /// Creates an event identity with explicit generation.
    #[must_use]
    pub fn new(id: impl Into<String>, generation: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            generation: generation.into(),
        }
    }

    /// Creates an event identity with the default `"initial"` generation.
    #[must_use]
    pub fn initial(id: impl Into<String>) -> Self {
        Self::new(id, "initial")
    }
}

/// Errors returned by [`BarkPayload::encode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarkPayloadError {
    /// Device key failed validation constraints.
    InvalidKey,
    /// Payload still exceeded 3000 bytes after truncation.
    PayloadTooLarge,
}

impl fmt::Display for BarkPayloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey => f.write_str("Invalid Bark device key"),
            Self::PayloadTooLarge => f.write_str("Bark payload exceeds 3000-byte limit"),
        }
    }
}

impl std::error::Error for BarkPayloadError {}

/// Bark device key validator and 3000-byte grapheme-safe JSON payload encoder.
pub struct BarkPayload;

impl BarkPayload {
    /// Maximum UTF-8 byte length of a Bark device key.
    pub const MAX_DEVICE_KEY_BYTES: usize = 512;
    /// Maximum serialized JSON payload size in bytes.
    pub const MAX_PAYLOAD_BYTES: usize = 3_000;

    /// Validates a Bark device key (trimmed, 1..=512 UTF-8 bytes, no whitespace/control/`/\\?#`/`: //`).
    #[must_use]
    pub fn is_valid_device_key(key: &str) -> bool {
        let trimmed = key.trim();
        !trimmed.is_empty()
            && trimmed.len() <= Self::MAX_DEVICE_KEY_BYTES
            && !trimmed
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\' | '?' | '#'))
            && !trimmed.contains("://")
    }

    /// Encodes a Bark push request JSON payload bounded to 3000 UTF-8 bytes without splitting
    /// combining-mark or ZWJ emoji grapheme clusters.
    ///
    /// # Errors
    /// Returns [`BarkPayloadError`] if `device_key` is invalid or the minimal payload exceeds 3000 bytes.
    pub fn encode(device_key: &str, title: &str, body: &str) -> Result<Vec<u8>, BarkPayloadError> {
        if !Self::is_valid_device_key(device_key) {
            return Err(BarkPayloadError::InvalidKey);
        }
        let key = device_key.trim();

        let title_bounds = grapheme_boundaries(title);
        let mut title_end_idx = title_bounds.len().saturating_sub(1);
        let mut t = title;
        while encode_wire(key, t, "").len() > Self::MAX_PAYLOAD_BYTES && title_end_idx > 0 {
            title_end_idx -= 1;
            t = &title[..title_bounds[title_end_idx]];
        }

        let body_bounds = grapheme_boundaries(body);
        let mut lo = 0_usize;
        let mut hi = body_bounds.len().saturating_sub(1);
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            let candidate = &body[..body_bounds[mid]];
            if encode_wire(key, t, candidate).len() <= Self::MAX_PAYLOAD_BYTES {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }

        let b = &body[..body_bounds[lo]];
        let data = encode_wire(key, t, b);
        if data.len() > Self::MAX_PAYLOAD_BYTES {
            return Err(BarkPayloadError::PayloadTooLarge);
        }
        Ok(data)
    }
}

fn encode_wire(device_key: &str, title: &str, body: &str) -> Vec<u8> {
    let mut map = Map::new();
    map.insert("body".to_owned(), Value::String(body.to_owned()));
    map.insert(
        "device_key".to_owned(),
        Value::String(device_key.to_owned()),
    );
    map.insert("group".to_owned(), Value::String("QuotaBar".to_owned()));
    map.insert("level".to_owned(), Value::String("active".to_owned()));
    map.insert("title".to_owned(), Value::String(title.to_owned()));
    serde_json::to_vec(&Value::Object(map)).unwrap_or_default()
}

/// Computes extended grapheme cluster byte boundaries (`[0, ..., text.len()]`) preserving
/// combining marks, variation selectors, skin-tone modifiers, ZWJ emoji sequences, and CRLF.
fn grapheme_boundaries(text: &str) -> Vec<usize> {
    let mut boundaries = vec![0_usize];
    let mut chars = text.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        let mut end = idx + ch.len_utf8();

        // CRLF stays together.
        if ch == '\r'
            && let Some(&(next_idx, '\n')) = chars.peek()
        {
            end = next_idx + 1;
            chars.next();
            boundaries.push(end);
            continue;
        }

        // Regional indicator flag pairs.
        if is_regional_indicator(ch)
            && let Some(&(next_idx, next_ch)) = chars.peek()
            && is_regional_indicator(next_ch)
        {
            end = next_idx + next_ch.len_utf8();
            chars.next();
        }

        // Extend with combining marks, variation selectors, skin tone modifiers, tags, and ZWJ chains.
        loop {
            while let Some(&(next_idx, next_ch)) = chars.peek() {
                if is_grapheme_extend(next_ch) {
                    end = next_idx + next_ch.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            if let Some(&(zwj_idx, '\u{200D}')) = chars.peek() {
                end = zwj_idx + '\u{200D}'.len_utf8();
                chars.next();
                if let Some((joined_idx, joined_ch)) = chars.next() {
                    end = joined_idx + joined_ch.len_utf8();
                    continue;
                }
            }
            break;
        }

        boundaries.push(end);
    }

    boundaries
}

const fn is_regional_indicator(ch: char) -> bool {
    matches!(ch, '\u{1F1E6}'..='\u{1F1FF}')
}

const fn is_grapheme_extend(ch: char) -> bool {
    matches!(
        ch,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FE20}'..='\u{FE2F}'
            | '\u{1F3FB}'..='\u{1F3FF}'
            | '\u{E0020}'..='\u{E007F}'
            | '\u{E0100}'..='\u{E01EF}'
    )
}

/// Classification of an HTTP response returned by a Bark push endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BarkResponse {
    /// HTTP 2xx and numeric JSON `code == 200`.
    Accepted,
    /// Non-2xx HTTP status or numeric JSON `code != 200`.
    Rejected,
    /// Oversized body, malformed JSON, or missing/non-numeric `code` field.
    Unknown,
}

impl BarkResponse {
    /// Maximum response body size inspected (64 KiB).
    pub const MAX_BODY_BYTES: usize = 65_536;

    /// Canonical contract string (`"accepted"`, `"rejected"`, `"unknown"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Unknown => "unknown",
        }
    }

    /// Classifies an HTTP status code and response body bytes.
    #[must_use]
    pub fn classify(status_code: u16, body: &[u8]) -> Self {
        if body.len() > Self::MAX_BODY_BYTES {
            return Self::Unknown;
        }
        if !(200..300).contains(&status_code) {
            return Self::Rejected;
        }
        let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(body) else {
            return Self::Unknown;
        };
        let Some(Value::Number(code)) = map.get("code") else {
            return Self::Unknown;
        };
        let Some(value) = code.as_f64() else {
            return Self::Unknown;
        };
        if (value - 200.0).abs() < f64::EPSILON {
            Self::Accepted
        } else {
            Self::Rejected
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BarkPayload, BarkPreferences, BarkResponse};

    #[test]
    fn malformed_bark_preferences_fail_closed() {
        let decoded: BarkPreferences =
            serde_json::from_str(r#"{"schema":"bad","enabled":true}"#).unwrap_or_default();
        assert!(!decoded.enabled);
    }

    #[test]
    fn payload_truncates_on_grapheme_boundaries() {
        let unit = "e\u{0301}👨‍👩‍👧‍👦";
        let repeated = unit.repeat(1_000);
        let data = BarkPayload::encode(" fake-key ", "title", &repeated);
        assert!(data.is_ok());
        if let Ok(bytes) = data {
            assert!(bytes.len() <= 3_000);
            let parsed: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
            assert_eq!(parsed["device_key"], "fake-key");
            assert_eq!(parsed["group"], "QuotaBar");
            let body = parsed["body"].as_str().unwrap_or("");
            assert!(repeated.starts_with(body));
            assert!(!body.ends_with('e'));
            assert!(!body.ends_with('\u{200D}'));
        }
        assert_eq!(
            BarkResponse::classify(200, &vec![b' '; 65_537]),
            BarkResponse::Unknown
        );
    }
}
