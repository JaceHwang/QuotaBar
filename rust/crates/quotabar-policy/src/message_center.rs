//! Pure message-center record validation, immutable snapshot merging, sorting, and schema document.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use quotabar_model::MAX_VALID_TIMESTAMP_MILLIS;
use serde::{Deserialize, Serialize};

use crate::notification_policy::{NotificationCategory, NotificationChannel};

/// Composite identity key for a durable message-center record.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageCenterKey {
    /// Event identifier (`1..=4096` UTF-16 code units).
    pub id: String,
    /// Reminder generation (`"initial"` by default, `1..=4096` UTF-16 code units).
    pub generation: String,
    /// Optional account/session epoch (`1..=4096` UTF-16 code units when present).
    pub epoch: Option<String>,
}

impl MessageCenterKey {
    /// Creates a composite message key.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        generation: impl Into<String>,
        epoch: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            generation: generation.into(),
            epoch,
        }
    }
}

/// Durable immutable message snapshot stored in `message-center.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageCenterRecord {
    /// Composite deduplication key.
    pub key: MessageCenterKey,
    /// Notification category.
    pub category: NotificationCategory,
    /// Snapshot title (immutable once captured).
    pub title: String,
    /// Snapshot body (immutable once captured).
    pub body: String,
    /// Creation time in UTC Unix milliseconds (`0..=253_402_300_799_999`).
    pub created_at_milliseconds: i64,
    /// Optional read time in UTC Unix milliseconds (`None` = unread).
    pub read_at_milliseconds: Option<i64>,
    /// Non-empty set of channels through which this message was routed.
    pub channels: BTreeSet<NotificationChannel>,
}

/// On-disk JSON envelope for `message-center.json` (`schema = 1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageCenterDocument {
    /// Schema version (`1`).
    pub schema: i32,
    /// Persisted message records.
    pub messages: Vec<MessageCenterRecord>,
}

/// Pure validation, deduplication, merging, and ordering rules for [`MessageCenterRecord`].
pub struct MessageCenterRules;

impl MessageCenterRules {
    /// Validates all field bounds matching Swift `MessageCenterStore.valid` and C# `Valid`.
    #[must_use]
    pub fn is_valid_record(row: &MessageCenterRecord) -> bool {
        let id_len = row.key.id.encode_utf16().count();
        let gen_len = row.key.generation.encode_utf16().count();
        let epoch_ok = row.key.epoch.as_deref().is_none_or(|e| {
            let len = e.encode_utf16().count();
            !e.is_empty() && len <= 4_096
        });
        let title_len = row.title.encode_utf16().count();
        let body_len = row.body.encode_utf16().count();
        let created_ok = (0..=MAX_VALID_TIMESTAMP_MILLIS).contains(&row.created_at_milliseconds);
        let read_ok = row
            .read_at_milliseconds
            .is_none_or(|t| (0..=MAX_VALID_TIMESTAMP_MILLIS).contains(&t));

        !row.key.id.is_empty()
            && id_len <= 4_096
            && !row.key.generation.is_empty()
            && gen_len <= 4_096
            && epoch_ok
            && title_len <= 4_096
            && body_len <= 65_536
            && created_ok
            && read_ok
            && !row.channels.is_empty()
    }

    /// Validates an entire [`MessageCenterDocument`]: `schema == 1`, all records valid, and all
    /// keys unique.
    #[must_use]
    pub fn is_valid_document(doc: &MessageCenterDocument) -> bool {
        if doc.schema != 1 {
            return false;
        }
        let mut seen = BTreeSet::new();
        for row in &doc.messages {
            if !Self::is_valid_record(row) || !seen.insert(&row.key) {
                return false;
            }
        }
        true
    }

    /// Merges a duplicate capture `incoming` into the immutable original snapshot `existing`:
    /// preserves original `title`, `body`, `category`, and `created_at_milliseconds`; unions
    /// `channels`; and keeps the earliest `read_at_milliseconds`.
    #[must_use]
    pub fn merge(
        existing: &MessageCenterRecord,
        incoming: &MessageCenterRecord,
    ) -> MessageCenterRecord {
        let mut merged = existing.clone();
        merged.channels.extend(incoming.channels.iter().copied());
        if let Some(other_read) = incoming.read_at_milliseconds {
            merged.read_at_milliseconds = Some(
                existing
                    .read_at_milliseconds
                    .map_or(other_read, |first_read| first_read.min(other_read)),
            );
        }
        merged
    }

    /// Canonical display ordering: newest `created_at_milliseconds` first, then ordinal ascending
    /// by `(id, generation, epoch.unwrap_or(""))`.
    #[must_use]
    pub fn compare_display(a: &MessageCenterRecord, b: &MessageCenterRecord) -> Ordering {
        b.created_at_milliseconds
            .cmp(&a.created_at_milliseconds)
            .then_with(|| a.key.id.cmp(&b.key.id))
            .then_with(|| a.key.generation.cmp(&b.key.generation))
            .then_with(|| {
                a.key
                    .epoch
                    .as_deref()
                    .unwrap_or("")
                    .cmp(b.key.epoch.as_deref().unwrap_or(""))
            })
    }

    /// Combines durable and pending maps using [`Self::merge`].
    #[must_use]
    pub fn combine(
        durable: &BTreeMap<MessageCenterKey, MessageCenterRecord>,
        pending: &BTreeMap<MessageCenterKey, MessageCenterRecord>,
    ) -> BTreeMap<MessageCenterKey, MessageCenterRecord> {
        let mut result = durable.clone();
        for (key, row) in pending {
            let next = result
                .get(key)
                .map_or_else(|| row.clone(), |old| Self::merge(old, row));
            result.insert(key.clone(), next);
        }
        result
    }

    /// Returns records sorted in canonical display order.
    #[must_use]
    pub fn sorted_records(
        map: &BTreeMap<MessageCenterKey, MessageCenterRecord>,
    ) -> Vec<MessageCenterRecord> {
        let mut records: Vec<MessageCenterRecord> = map.values().cloned().collect();
        records.sort_by(Self::compare_display);
        records
    }
}
