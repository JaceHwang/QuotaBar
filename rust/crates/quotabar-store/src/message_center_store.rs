//! Durable `message-center.json` history store with immutable snapshot merging, corrupt-file
//! preservation, 10,000+ record capacity without pruning, and Windows `0x80070006` recovery protection.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use quotabar_model::MAX_VALID_TIMESTAMP_MILLIS;
use quotabar_policy::{
    MessageCenterDocument, MessageCenterKey, MessageCenterRecord, MessageCenterRules,
};

use crate::atomic::{AtomicFileCommit, FileCommitBackend, OsFileCommitBackend};

/// Durable business-message archive compatible with 1.x macOS and Windows `message-center.json`.
#[derive(Debug)]
pub struct MessageCenterStore<B: FileCommitBackend = OsFileCommitBackend> {
    commit: AtomicFileCommit<B>,
    durable: BTreeMap<MessageCenterKey, MessageCenterRecord>,
    pending: BTreeMap<MessageCenterKey, MessageCenterRecord>,
    load_blocked: bool,
    records: Vec<MessageCenterRecord>,
    error: Option<String>,
}

impl MessageCenterStore<OsFileCommitBackend> {
    /// Opens or creates a message-center store at `path` and immediately loads existing history.
    #[must_use]
    pub fn open(path: impl Into<PathBuf>) -> Self {
        Self::open_with_backend(path, OsFileCommitBackend)
    }
}

impl<B: FileCommitBackend> MessageCenterStore<B> {
    /// Opens a message-center store with a custom [`FileCommitBackend`] and immediately reloads.
    #[must_use]
    pub fn open_with_backend(path: impl Into<PathBuf>, backend: B) -> Self {
        let mut store = Self {
            commit: AtomicFileCommit::with_backend(path, backend, false),
            durable: BTreeMap::new(),
            pending: BTreeMap::new(),
            load_blocked: false,
            records: Vec::new(),
            error: None,
        };
        let _ = store.reload();
        store
    }

    /// Underlying `message-center.json` path.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.commit.path()
    }

    /// Sorted display records (newest first, deterministic key tie-breakers).
    #[must_use]
    pub fn records(&self) -> &[MessageCenterRecord] {
        &self.records
    }

    /// Most recent persistence or decode error, if any.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Number of unread records in the combined durable + pending view.
    #[must_use]
    pub fn unread_count(&self) -> usize {
        self.records
            .iter()
            .filter(|r| r.read_at_milliseconds.is_none())
            .count()
    }

    /// Returns true if volatile pending records have not yet been committed to disk.
    #[must_use]
    pub fn has_unpersisted_messages(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Returns true if `key` is durably persisted with no unpersisted overlay changes.
    #[must_use]
    pub fn is_persisted(&self, key: &MessageCenterKey) -> bool {
        self.durable.contains_key(key) && !self.pending.contains_key(key)
    }

    /// Reloads durable state from disk, merging and attempting to persist any staged pending records.
    ///
    /// Never overwrites corrupt or future-schema files.
    pub fn reload(&mut self) -> bool {
        let bytes = match fs::read(self.commit.path()) {
            Ok(data) => data,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                let known = MessageCenterRules::combine(&self.durable, &self.pending);
                self.durable.clear();
                self.pending.clone_from(&known);
                self.load_blocked = false;
                if known.is_empty() {
                    self.error = None;
                    self.refresh();
                    return true;
                }
                return self.persist(&known, true);
            }
            Err(err) => {
                self.load_blocked = true;
                self.error = Some(err.to_string());
                self.refresh();
                return false;
            }
        };

        let Ok(doc) = serde_json::from_slice::<MessageCenterDocument>(&bytes) else {
            self.load_blocked = true;
            self.error = Some("Invalid message history document.".to_owned());
            self.refresh();
            return false;
        };
        if !MessageCenterRules::is_valid_document(&doc) {
            self.load_blocked = true;
            self.error = Some("Invalid message history document.".to_owned());
            self.refresh();
            return false;
        }

        self.durable = doc
            .messages
            .into_iter()
            .map(|r| (r.key.clone(), r))
            .collect();
        self.load_blocked = false;
        if self.pending.is_empty() {
            self.error = None;
            self.refresh();
            return true;
        }
        let combined = MessageCenterRules::combine(&self.durable, &self.pending);
        self.persist(&combined, true)
    }

    /// Appends a single message record, merging channels if its key already exists.
    pub fn append(&mut self, row: MessageCenterRecord) -> bool {
        self.append_many(&[row])
    }

    /// Appends a batch of message records atomically, merging duplicates without overwriting original
    /// snapshot text or clearing read timestamps.
    pub fn append_many(&mut self, rows: &[MessageCenterRecord]) -> bool {
        if !rows.iter().all(MessageCenterRules::is_valid_record) {
            self.error = Some("Invalid message record.".to_owned());
            return false;
        }
        let mut next = MessageCenterRules::combine(&self.durable, &self.pending);
        for row in rows {
            let merged = next
                .get(&row.key)
                .map_or_else(|| row.clone(), |old| MessageCenterRules::merge(old, row));
            next.insert(row.key.clone(), merged);
        }
        if self.load_blocked {
            self.stage(&next);
            self.refresh();
            return false;
        }
        if self.pending.is_empty() && next == self.durable {
            return true;
        }
        self.persist(&next, true)
    }

    /// Marks a single message record read at `at_milliseconds`, persisting before updating state.
    pub fn mark_read(&mut self, key: &MessageCenterKey, at_milliseconds: i64) -> bool {
        if self.load_blocked || !(0..=MAX_VALID_TIMESTAMP_MILLIS).contains(&at_milliseconds) {
            return false;
        }
        let mut next = MessageCenterRules::combine(&self.durable, &self.pending);
        let Some(row) = next.get_mut(key) else {
            return false;
        };
        if row.read_at_milliseconds.is_some() {
            return true;
        }
        row.read_at_milliseconds = Some(row.created_at_milliseconds.max(at_milliseconds));
        self.persist(&next, false)
    }

    /// Marks every unread record read at `at_milliseconds`, persisting before updating state.
    pub fn mark_all_read(&mut self, at_milliseconds: i64) -> bool {
        if self.load_blocked || !(0..=MAX_VALID_TIMESTAMP_MILLIS).contains(&at_milliseconds) {
            return false;
        }
        let mut next = MessageCenterRules::combine(&self.durable, &self.pending);
        if next.values().all(|r| r.read_at_milliseconds.is_some()) {
            return true;
        }
        for row in next.values_mut() {
            if row.read_at_milliseconds.is_none() {
                row.read_at_milliseconds = Some(row.created_at_milliseconds.max(at_milliseconds));
            }
        }
        self.persist(&next, false)
    }

    /// Permanently deletes a single message record by `key`, persisting atomically.
    pub fn delete(&mut self, key: &MessageCenterKey) -> bool {
        if self.load_blocked {
            return false;
        }
        let mut next = MessageCenterRules::combine(&self.durable, &self.pending);
        if next.remove(key).is_none() {
            return false;
        }
        self.persist(&next, false)
    }

    /// Permanently removes all read message records, persisting atomically.
    ///
    /// Returns `true` if storage succeeded (including when no read messages existed).
    pub fn clear_read(&mut self) -> bool {
        if self.load_blocked {
            return false;
        }
        let mut next = MessageCenterRules::combine(&self.durable, &self.pending);
        let before = next.len();
        next.retain(|_, row| row.read_at_milliseconds.is_none());
        if next.len() == before {
            return true;
        }
        self.persist(&next, false)
    }

    fn stage(&mut self, next: &BTreeMap<MessageCenterKey, MessageCenterRecord>) {
        self.pending = next
            .iter()
            .filter(|(k, v)| self.durable.get(*k) != Some(*v))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
    }

    fn refresh(&mut self) {
        let combined = MessageCenterRules::combine(&self.durable, &self.pending);
        self.records = MessageCenterRules::sorted_records(&combined);
    }

    fn persist(
        &mut self,
        next: &BTreeMap<MessageCenterKey, MessageCenterRecord>,
        stage_on_failure: bool,
    ) -> bool {
        let doc = MessageCenterDocument {
            schema: 1,
            messages: next.values().cloned().collect(),
        };
        let bytes = match serde_json::to_vec(&doc) {
            Ok(b) => b,
            Err(err) => {
                self.error = Some(err.to_string());
                if stage_on_failure {
                    self.stage(next);
                }
                self.refresh();
                return false;
            }
        };

        match self.commit.write_atomic(&bytes, is_valid_message_doc_bytes) {
            Ok(()) => {
                self.durable.clone_from(next);
                self.pending.clear();
                self.error = None;
                self.load_blocked = false;
                self.refresh();
                true
            }
            Err(err) => {
                if self.commit.is_recovery_required() {
                    self.load_blocked = true;
                }
                self.error = Some(err.to_string());
                if stage_on_failure {
                    self.stage(next);
                }
                self.refresh();
                false
            }
        }
    }
}

fn is_valid_message_doc_bytes(bytes: &[u8]) -> bool {
    serde_json::from_slice::<MessageCenterDocument>(bytes)
        .is_ok_and(|doc| MessageCenterRules::is_valid_document(&doc))
}
