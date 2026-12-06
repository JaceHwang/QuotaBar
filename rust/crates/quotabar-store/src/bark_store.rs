//! Durable `bark-delivery.json` deduplication receipt store with corruption quarantine and
//! Windows `0x80070006` backup recovery protection.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use quotabar_model::UtcTimestamp;
use quotabar_policy::BarkEventIdentity;
use serde::{Deserialize, Serialize};

use crate::atomic::{AtomicFileCommit, FileCommitBackend, OsFileCommitBackend};

/// Maximum file size permitted for `bark-delivery.json` (1 MiB).
const MAX_BARK_STATE_BYTES: u64 = 1_048_576;

/// Maximum bounded receipts retained in `bark-delivery.json`.
const MAX_RECEIPTS: usize = 256;

/// Receipt retention window in seconds (30 days).
const RETENTION_SECS: f64 = 30.0 * 86_400.0;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BarkDeliveryReceipt {
    #[serde(alias = "Identity")]
    identity: BarkEventIdentity,
    #[serde(alias = "At")]
    at: UtcTimestamp,
    #[serde(alias = "Accepted")]
    accepted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BarkDeliveryState {
    #[serde(alias = "Schema")]
    schema: i32,
    #[serde(alias = "Receipts")]
    receipts: Vec<BarkDeliveryReceipt>,
    #[serde(rename = "needsBaseline", alias = "NeedsBaseline")]
    needs_baseline: bool,
}

impl BarkDeliveryState {
    const fn empty(needs_baseline: bool) -> Self {
        Self {
            schema: 1,
            receipts: Vec::new(),
            needs_baseline,
        }
    }

    fn is_valid(&self) -> bool {
        if self.schema != 1 || self.receipts.len() > MAX_RECEIPTS {
            return false;
        }
        let mut seen = BTreeSet::new();
        for r in &self.receipts {
            if !seen.insert(&r.identity) {
                return false;
            }
        }
        true
    }
}

/// Durable Bark delivery receipt store preserving 1.x deduplication, 256-entry capacity bound,
/// corruption quarantine + baseline recovery, and `0x80070006` backup protection.
#[derive(Debug)]
pub struct BarkDeliveryStore<B: FileCommitBackend = OsFileCommitBackend> {
    commit: AtomicFileCommit<B>,
    state: BarkDeliveryState,
    has_persistence_error: bool,
    preservation_failed: bool,
}

impl BarkDeliveryStore<OsFileCommitBackend> {
    /// Opens or creates a Bark delivery store at `path`.
    #[must_use]
    pub fn open(path: impl Into<PathBuf>) -> Self {
        Self::open_with_backend(path, OsFileCommitBackend)
    }
}

impl<B: FileCommitBackend> BarkDeliveryStore<B> {
    /// Opens a Bark delivery store with a custom [`FileCommitBackend`].
    #[must_use]
    pub fn open_with_backend(path: impl Into<PathBuf>, backend: B) -> Self {
        let mut store = Self {
            commit: AtomicFileCommit::with_backend(path, backend, false),
            state: BarkDeliveryState::empty(false),
            has_persistence_error: false,
            preservation_failed: false,
        };
        store.initialize();
        store
    }

    /// Underlying `bark-delivery.json` path.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.commit.path()
    }

    /// Returns true when the store recovered from corruption and requires an explicit baseline
    /// before allowing new mobile pushes.
    #[must_use]
    pub const fn needs_baseline(&self) -> bool {
        self.state.needs_baseline
    }

    /// Returns true if the last persistence operation failed.
    #[must_use]
    pub const fn has_persistence_error(&self) -> bool {
        self.has_persistence_error
    }

    fn initialize(&mut self) {
        let path = self.commit.path().to_path_buf();
        if !path.exists() {
            if let (Some(parent), Some(file_name)) =
                (path.parent(), path.file_name().and_then(|n| n.to_str()))
                && parent.exists()
            {
                let prefix = format!("{file_name}.corrupt-");
                if let Ok(entries) = fs::read_dir(parent) {
                    let has_corrupt = entries.flatten().any(|entry| {
                        entry
                            .file_name()
                            .to_str()
                            .is_some_and(|name| name.starts_with(&prefix))
                    });
                    if has_corrupt {
                        let next = BarkDeliveryState::empty(true);
                        self.state = next.clone();
                        let _ = self.persist(&next);
                    }
                } else {
                    self.state.needs_baseline = true;
                    self.has_persistence_error = true;
                }
            }
            return;
        }

        let loaded = (|| -> Option<BarkDeliveryState> {
            let meta = fs::metadata(&path).ok()?;
            if meta.len() > MAX_BARK_STATE_BYTES {
                return None;
            }
            let bytes = fs::read(&path).ok()?;
            let decoded: BarkDeliveryState = serde_json::from_slice(&bytes).ok()?;
            decoded.is_valid().then_some(decoded)
        })();

        if let Some(valid) = loaded {
            self.state = valid;
        } else {
            self.state = BarkDeliveryState::empty(true);
            if self.commit.quarantine().is_ok() {
                let next = self.state.clone();
                let _ = self.persist(&next);
            } else {
                self.has_persistence_error = true;
                self.preservation_failed = true;
            }
        }
    }

    fn persist(&mut self, next: &BarkDeliveryState) -> bool {
        if self.preservation_failed {
            return false;
        }
        let Ok(bytes) = serde_json::to_vec(next) else {
            self.has_persistence_error = true;
            return false;
        };
        if self
            .commit
            .write_atomic(&bytes, is_valid_bark_state_bytes)
            .is_ok()
        {
            self.state = next.clone();
            self.has_persistence_error = false;
            true
        } else {
            self.has_persistence_error = true;
            false
        }
    }

    /// Reserves `identity` for at-most-once delivery. Returns `true` only if newly persisted and
    /// `needs_baseline` is false.
    pub fn reserve(
        &mut self,
        identity: BarkEventIdentity,
        now: UtcTimestamp,
        protected: &BTreeSet<BarkEventIdentity>,
    ) -> bool {
        if self.state.receipts.iter().any(|r| r.identity == identity) {
            return false;
        }
        let mut next = self.state.clone();
        next.receipts.retain(|r| {
            now.seconds_since(r.at) <= RETENTION_SECS || protected.contains(&r.identity)
        });
        if next.receipts.len() >= MAX_RECEIPTS {
            return false;
        }
        next.receipts.push(BarkDeliveryReceipt {
            identity,
            at: now,
            accepted: false,
        });
        let baseline = next.needs_baseline;
        self.persist(&next) && !baseline
    }

    /// Marks an existing reserved `identity` as accepted by the Bark server.
    pub fn mark_accepted(&mut self, identity: &BarkEventIdentity, _now: UtcTimestamp) {
        if !self.state.receipts.iter().any(|r| &r.identity == identity) {
            return;
        }
        let mut next = self.state.clone();
        for receipt in &mut next.receipts {
            if &receipt.identity == identity {
                receipt.accepted = true;
            }
        }
        let _ = self.persist(&next);
    }

    /// Establishes a post-corruption or post-reconfiguration baseline covering `identities` and
    /// clears `needs_baseline`.
    pub fn establish_baseline(
        &mut self,
        identities: &[BarkEventIdentity],
        now: UtcTimestamp,
    ) -> bool {
        let protected: BTreeSet<BarkEventIdentity> = identities.iter().cloned().collect();
        let mut next = self.state.clone();
        next.receipts.retain(|r| {
            now.seconds_since(r.at) <= RETENTION_SECS || protected.contains(&r.identity)
        });
        for id in protected {
            if !next.receipts.iter().any(|r| r.identity == id) {
                if next.receipts.len() >= MAX_RECEIPTS {
                    return false;
                }
                next.receipts.push(BarkDeliveryReceipt {
                    identity: id,
                    at: now,
                    accepted: false,
                });
            }
        }
        next.needs_baseline = false;
        self.persist(&next)
    }
}

fn is_valid_bark_state_bytes(bytes: &[u8]) -> bool {
    serde_json::from_slice::<BarkDeliveryState>(bytes).is_ok_and(|s| s.is_valid())
}
