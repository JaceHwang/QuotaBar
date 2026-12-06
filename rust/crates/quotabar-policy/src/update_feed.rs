//! `updates.json` feed parsing, stable/beta channel selection, and update reminder suppression policy.

use std::fmt;

use quotabar_model::{ProductVersion, UtcTimestamp};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Single release entry parsed from `updates.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateRelease {
    /// Target version string (without leading `v`).
    pub version: String,
    /// Minimum OS version required for this release.
    #[serde(rename = "minOS")]
    pub min_os: String,
    /// Release notes URL verified against official GitHub tag URLs.
    #[serde(rename = "releaseNotesURL")]
    pub release_notes_url: String,
    /// Optional concise summary (truncated to 240 chars).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Optional full release notes (truncated to 16,000 chars).
    #[serde(
        rename = "releaseNotes",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub release_notes: Option<String>,
}

impl UpdateRelease {
    /// Trimmed notification summary bounded to 240 characters, or `None` if blank.
    #[must_use]
    pub fn notification_summary(&self) -> Option<String> {
        let trimmed = self.summary.as_deref().unwrap_or("").trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(truncate_chars(trimmed, 240))
        }
    }
}

/// Result of selecting the best eligible update across stable and optional beta channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFeedSelection {
    /// Selected eligible release, if any is newer than `current` and satisfies `min_os`.
    pub release: Option<UpdateRelease>,
    /// True if beta parsing failed and selection fell back to `stable`.
    pub beta_error: bool,
}

/// Errors returned by [`UpdateFeed`] parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateFeedError {
    /// Feed payload exceeds 256 KiB limit.
    TooLarge,
    /// Feed JSON, schema version, version syntax, or URL validation failed.
    Corrupt,
}

impl fmt::Display for UpdateFeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => f.write_str("Update feed exceeds 256 KiB limit"),
            Self::Corrupt => f.write_str("Invalid or untrusted update feed"),
        }
    }
}

impl std::error::Error for UpdateFeedError {}

/// Pure parser and channel selector for `https://jacehwang.github.io/QuotaBar/updates.json`.
pub struct UpdateFeed;

impl UpdateFeed {
    /// Maximum allowed feed payload size (256 KiB).
    pub const MAX_FEED_BYTES: usize = 262_144;

    /// Parses a canonical 2- or 3-part OS/product version into `[major, minor, patch]`.
    ///
    /// # Errors
    /// Returns [`UpdateFeedError::Corrupt`] on leading zeros, invalid digits, or wrong part count.
    pub fn version_parts(value: &str, allow_two_parts: bool) -> Result<[u64; 3], UpdateFeedError> {
        let parts: Vec<&str> = value.split('.').collect();
        let valid_len = if allow_two_parts {
            matches!(parts.len(), 2 | 3)
        } else {
            parts.len() == 3
        };
        if !valid_len {
            return Err(UpdateFeedError::Corrupt);
        }
        let mut out = [0_u64; 3];
        for (idx, part) in parts.iter().enumerate() {
            if part.is_empty()
                || !part.bytes().all(|b| b.is_ascii_digit())
                || (part.len() > 1 && part.starts_with('0'))
            {
                return Err(UpdateFeedError::Corrupt);
            }
            out[idx] = part.parse::<u64>().map_err(|_| UpdateFeedError::Corrupt)?;
        }
        Ok(out)
    }

    /// Evaluates the `stable` channel entry for `platform`, `current`, and `os`.
    ///
    /// # Errors
    /// Returns [`UpdateFeedError`] when the payload is oversized, malformed, or untrusted.
    pub fn available(
        data: &[u8],
        platform: &str,
        current: &str,
        os: &str,
    ) -> Result<Option<UpdateRelease>, UpdateFeedError> {
        if data.len() > Self::MAX_FEED_BYTES {
            return Err(UpdateFeedError::TooLarge);
        }
        let root: Value = serde_json::from_slice(data).map_err(|_| UpdateFeedError::Corrupt)?;
        let Some(root_obj) = root.as_object() else {
            return Err(UpdateFeedError::Corrupt);
        };
        if root_obj.get("schemaVersion").and_then(Value::as_i64) != Some(1) {
            return Err(UpdateFeedError::Corrupt);
        }
        let Some(stable) = root_obj.get("stable").and_then(Value::as_object) else {
            return Err(UpdateFeedError::Corrupt);
        };
        let Some(raw_entry) = stable.get(platform) else {
            return Ok(None);
        };
        if !raw_entry.is_object() {
            return Err(UpdateFeedError::Corrupt);
        }
        let mut entry: UpdateRelease =
            serde_json::from_value(raw_entry.clone()).map_err(|_| UpdateFeedError::Corrupt)?;
        let version =
            ProductVersion::parse(&entry.version).map_err(|_| UpdateFeedError::Corrupt)?;
        if version.is_beta()
            || !is_trusted_release_notes_url(&entry.release_notes_url, &entry.version)
        {
            return Err(UpdateFeedError::Corrupt);
        }
        let current_ver = ProductVersion::parse(current).map_err(|_| UpdateFeedError::Corrupt)?;
        let os_parts = Self::version_parts(os, true)?;
        let min_os_parts = Self::version_parts(&entry.min_os, true)?;
        if os_parts < min_os_parts || current_ver >= version {
            return Ok(None);
        }
        entry.summary = entry.summary.map(|s| truncate_chars(&s, 240));
        entry.release_notes = entry.release_notes.map(|s| truncate_chars(&s, 16_000));
        Ok(Some(entry))
    }

    /// Selects the highest eligible release across `stable` and (when `allow_beta` is true) `beta`.
    ///
    /// Invalid `beta` metadata sets `beta_error = true` and safely falls back to `stable`.
    ///
    /// # Errors
    /// Returns [`UpdateFeedError`] if `stable` validation or `current` version parsing fails.
    pub fn select(
        data: &[u8],
        platform: &str,
        current: &str,
        os: &str,
        allow_beta: bool,
    ) -> Result<UpdateFeedSelection, UpdateFeedError> {
        let stable = Self::available(data, platform, current, os)?;
        let installed = ProductVersion::parse(current).map_err(|_| UpdateFeedError::Corrupt)?;
        if !allow_beta {
            return Ok(UpdateFeedSelection {
                release: stable,
                beta_error: false,
            });
        }

        let beta_result = (|| -> Result<Option<UpdateRelease>, UpdateFeedError> {
            let root: Value = serde_json::from_slice(data).map_err(|_| UpdateFeedError::Corrupt)?;
            let Some(root_obj) = root.as_object() else {
                return Err(UpdateFeedError::Corrupt);
            };
            let Some(raw_beta) = root_obj.get("beta") else {
                return Ok(None);
            };
            let Some(beta_obj) = raw_beta.as_object() else {
                return Err(UpdateFeedError::Corrupt);
            };
            let Some(candidate) = beta_obj.get(platform) else {
                return Ok(None);
            };
            if !candidate.is_object() {
                return Err(UpdateFeedError::Corrupt);
            }
            let mut entry: UpdateRelease =
                serde_json::from_value(candidate.clone()).map_err(|_| UpdateFeedError::Corrupt)?;
            let version =
                ProductVersion::parse(&entry.version).map_err(|_| UpdateFeedError::Corrupt)?;
            if !version.is_beta()
                || !is_trusted_release_notes_url(&entry.release_notes_url, &entry.version)
            {
                return Err(UpdateFeedError::Corrupt);
            }
            let minimum = Self::version_parts(&entry.min_os, true)?;
            let os_parts = Self::version_parts(os, true)?;
            if os_parts < minimum || installed >= version {
                return Ok(None);
            }
            if let Some(ref stable_rel) = stable {
                let stable_ver = ProductVersion::parse(&stable_rel.version)
                    .map_err(|_| UpdateFeedError::Corrupt)?;
                if stable_ver >= version {
                    return Ok(None);
                }
            }
            entry.summary = entry.summary.map(|s| truncate_chars(&s, 240));
            entry.release_notes = entry.release_notes.map(|s| truncate_chars(&s, 16_000));
            Ok(Some(entry))
        })();

        match beta_result {
            Ok(Some(beta)) => Ok(UpdateFeedSelection {
                release: Some(beta),
                beta_error: false,
            }),
            Ok(None) => Ok(UpdateFeedSelection {
                release: stable,
                beta_error: false,
            }),
            Err(_) => Ok(UpdateFeedSelection {
                release: stable,
                beta_error: true,
            }),
        }
    }
}

fn is_trusted_release_notes_url(url: &str, version: &str) -> bool {
    url == format!("https://github.com/JaceHwang/QuotaBar/releases/tag/v{version}")
        || url
            == format!("https://github.com/JaceHwang/codex-usage-sidebar/releases/tag/v{version}")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// Persisted reminder suppression state for available application updates.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReminderPolicy {
    /// Last version already notified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notified_version: Option<String>,
    /// Version explicitly skipped by the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_version: Option<String>,
    /// Optional snooze deadline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snooze_until: Option<UtcTimestamp>,
}

impl UpdateReminderPolicy {
    /// Records that `version` was notified, clearing `snooze_until` only if unchanged since `attempted`.
    pub fn record_notification(&mut self, version: impl Into<String>, attempted: &Self) {
        self.notified_version = Some(version.into());
        if self.snooze_until == attempted.snooze_until {
            self.snooze_until = None;
        }
    }

    /// Returns true if `version` should trigger a reminder at `now`.
    #[must_use]
    pub fn should_notify(&self, version: &str, now: UtcTimestamp) -> bool {
        if self.skipped_version.as_deref() == Some(version) {
            return false;
        }
        if let Some(until) = self.snooze_until {
            return now >= until;
        }
        self.notified_version.as_deref() != Some(version)
    }
}
