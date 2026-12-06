//! Bark Device Key secure storage abstraction backed by Windows Credential Manager.
//!
//! No plaintext fallback is ever written to disk.

use std::sync::Mutex;

use quotabar_policy::BarkPayload;

/// Outcome of querying secure storage for the Bark Device Key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BarkSecretState {
    /// No key has been saved yet.
    Missing,
    /// A valid Device Key is available in secure storage.
    Available(String),
    /// Secure storage is unavailable or contains an invalid secret.
    Unavailable,
}

/// Platform-neutral secret store interface for Bark Device Keys.
pub trait BarkSecretStore: Send + Sync {
    /// Reads the saved Bark Device Key from secure storage.
    fn read(&self) -> BarkSecretState;
    /// Validates and persists `key` into secure storage.
    fn write(&self, key: &str) -> bool;
    /// Deletes any saved Bark Device Key from secure storage.
    fn clear(&self) -> bool;
}

/// In-memory secret store used for cross-platform unit & integration tests.
#[derive(Debug, Default)]
pub struct InMemoryBarkSecretStore {
    state: Mutex<InMemorySecretInner>,
}

#[derive(Debug, Default)]
struct InMemorySecretInner {
    key: Option<String>,
    unavailable: bool,
}

impl InMemoryBarkSecretStore {
    /// Creates an empty in-memory secret store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a store pre-populated with a valid key.
    #[must_use]
    pub fn with_key(key: impl Into<String>) -> Self {
        Self {
            state: Mutex::new(InMemorySecretInner {
                key: Some(key.into()),
                unavailable: false,
            }),
        }
    }

    /// Simulates Windows Credential Manager unavailability.
    pub fn set_unavailable(&self, unavailable: bool) {
        if let Ok(mut guard) = self.state.lock() {
            guard.unavailable = unavailable;
        }
    }
}

impl BarkSecretStore for InMemoryBarkSecretStore {
    fn read(&self) -> BarkSecretState {
        let Ok(guard) = self.state.lock() else {
            return BarkSecretState::Unavailable;
        };
        if guard.unavailable {
            return BarkSecretState::Unavailable;
        }
        match guard.key.as_deref() {
            Some(k) if BarkPayload::is_valid_device_key(k) => {
                BarkSecretState::Available(k.to_owned())
            }
            Some(_) => BarkSecretState::Unavailable,
            None => BarkSecretState::Missing,
        }
    }

    fn write(&self, key: &str) -> bool {
        if !BarkPayload::is_valid_device_key(key) {
            return false;
        }
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        if guard.unavailable {
            return false;
        }
        guard.key = Some(key.trim().to_owned());
        true
    }

    fn clear(&self) -> bool {
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        if guard.unavailable {
            return false;
        }
        guard.key = None;
        true
    }
}

/// Production Windows Credential Manager secret store.
#[cfg(windows)]
#[derive(Debug, Default)]
pub struct WindowsCredentialSecretStore;

#[cfg(windows)]
impl BarkSecretStore for WindowsCredentialSecretStore {
    fn read(&self) -> BarkSecretState {
        crate::win32::credentials::read_bark_key()
    }

    fn write(&self, key: &str) -> bool {
        crate::win32::credentials::write_bark_key(key)
    }

    fn clear(&self) -> bool {
        crate::win32::credentials::clear_bark_key()
    }
}
