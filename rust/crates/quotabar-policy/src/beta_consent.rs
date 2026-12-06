//! Two-step beta channel opt-in/opt-out consent state machine.

/// Minimal persistence boundary injected into [`BetaConsent`], keeping `quotabar-policy` zero-I/O.
pub trait BetaChannelPersistence {
    /// Error type returned on persistence failure.
    type Error;

    /// Loads whether beta updates are persisted as enabled.
    fn load_beta_enabled(&self) -> bool;

    /// Persists the beta channel enabled state.
    ///
    /// # Errors
    /// Returns `Self::Error` if saving fails.
    fn save_beta_enabled(&mut self, enabled: bool) -> Result<(), Self::Error>;
}

/// Manages persisted vs. effective beta channel state with mandatory two-step opt-in confirmation.
#[derive(Debug, Clone)]
pub struct BetaConsent<S> {
    store: S,
    persisted: bool,
    effective: bool,
}

impl<S: BetaChannelPersistence> BetaConsent<S> {
    /// Initializes consent state by loading from `store`.
    #[must_use]
    pub fn new(store: S) -> Self {
        let persisted = store.load_beta_enabled();
        Self {
            store,
            persisted,
            effective: persisted,
        }
    }

    /// Returns whether beta is currently persisted as enabled.
    #[must_use]
    pub const fn persisted(&self) -> bool {
        self.persisted
    }

    /// Returns whether beta is currently effective in-memory (false while disabling/suspended).
    #[must_use]
    pub const fn effective(&self) -> bool {
        self.effective
    }

    /// Returns a reference to the underlying persistence store.
    #[must_use]
    pub const fn store(&self) -> &S {
        &self.store
    }

    /// Enables beta channel after both confirmation prompts (`confirm(1)` and `confirm(2)`) succeed.
    ///
    /// # Errors
    /// Propagates store save error if persisting `true` fails.
    pub fn enable<F>(&mut self, mut confirm: F) -> Result<bool, S::Error>
    where
        F: FnMut(u8) -> bool,
    {
        if self.persisted {
            return Ok(self.effective);
        }
        if !confirm(1) || !confirm(2) {
            return Ok(false);
        }
        self.store.save_beta_enabled(true)?;
        self.persisted = true;
        self.effective = true;
        Ok(true)
    }

    /// Immediately suspends effective beta eligibility before persistence finishes disabling.
    pub const fn suspend(&mut self) {
        self.effective = false;
    }

    /// Persists beta disabled and clears both persisted and effective flags.
    ///
    /// # Errors
    /// Propagates store save error if persisting `false` fails.
    pub fn finish_disable(&mut self) -> Result<(), S::Error> {
        self.store.save_beta_enabled(false)?;
        self.persisted = false;
        self.effective = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{BetaChannelPersistence, BetaConsent};

    #[derive(Default)]
    struct MemoryStore {
        enabled: bool,
        saves: Vec<bool>,
    }

    impl BetaChannelPersistence for MemoryStore {
        type Error = ();

        fn load_beta_enabled(&self) -> bool {
            self.enabled
        }

        fn save_beta_enabled(&mut self, enabled: bool) -> Result<(), Self::Error> {
            self.enabled = enabled;
            self.saves.push(enabled);
            Ok(())
        }
    }

    #[test]
    fn requires_double_confirmation_and_supports_suspend_disable() {
        let mut consent = BetaConsent::new(MemoryStore::default());
        assert!(!consent.persisted());
        assert!(!consent.effective());

        // Declining step 2 must not persist.
        assert_eq!(consent.enable(|step| step == 1), Ok(false));
        assert!(!consent.persisted());
        assert_eq!(consent.store().saves, Vec::<bool>::new());

        // Accepting both steps persists and activates.
        assert_eq!(consent.enable(|_| true), Ok(true));
        assert!(consent.persisted());
        assert!(consent.effective());
        assert_eq!(consent.store().saves, vec![true]);

        consent.suspend();
        assert!(consent.persisted());
        assert!(!consent.effective());

        assert_eq!(consent.finish_disable(), Ok(()));
        assert!(!consent.persisted());
        assert!(!consent.effective());
        assert_eq!(consent.store().saves, vec![true, false]);
    }
}
