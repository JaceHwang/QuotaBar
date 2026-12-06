//! 1.x-compatible `preferences.json` model and resilient store.

use std::fs;
use std::path::{Path, PathBuf};

use quotabar_policy::{
    BarkPreferences, NotificationPresentationPreferences, QuotaExperiencePreferences,
};
use serde::{Deserialize, Serialize};

use crate::atomic::{AtomicFileCommit, FileCommitBackend, OsFileCommitBackend};
use crate::error::StoreResult;

/// Persisted application preferences matching Windows `preferences.json` (`schema = 1`)
/// with camelCase alias support for cross-platform interoperability.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct AppPreferences {
    /// Schema version (`1`).
    #[serde(rename = "Schema", alias = "schema", default = "default_schema")]
    pub schema: i32,
    /// Bark mobile push preferences.
    #[serde(rename = "Bark", alias = "bark", default)]
    pub bark: BarkPreferences,
    /// Legacy desktop notification presentation preferences.
    #[serde(rename = "Notifications", alias = "notifications", default)]
    pub notifications: NotificationPresentationPreferences,
    /// Quota experience feature toggles.
    #[serde(rename = "Experience", alias = "experience", default)]
    pub experience: QuotaExperiencePreferences,
    /// Whether automatic background update checks are enabled.
    #[serde(
        rename = "AutomaticUpdates",
        alias = "automaticUpdates",
        default = "default_true"
    )]
    pub automatic_updates: bool,
    /// Whether legacy update reminders are enabled.
    #[serde(rename = "UpdateReminders", alias = "updateReminders", default)]
    pub update_reminders: bool,
    /// Whether the free-floating quota badge is enabled.
    #[serde(
        rename = "FloatingEnabled",
        alias = "floatingEnabled",
        default = "default_true"
    )]
    pub floating_enabled: bool,
    /// Floating badge background transparency percentage (`0.0..=100.0`, default `20.0`).
    #[serde(
        rename = "FloatingBackgroundTransparency",
        alias = "floatingBackgroundTransparency",
        default = "default_transparency"
    )]
    pub floating_background_transparency: f64,
    /// Whether the status bar / tray shows full quota text vs. monochrome icon.
    #[serde(
        rename = "ShowsQuotaInformation",
        alias = "showsQuotaInformation",
        default = "default_true"
    )]
    pub shows_quota_information: bool,
    /// Optional saved floating badge X coordinate.
    #[serde(rename = "FloatingX", alias = "floatingX", default)]
    pub floating_x: Option<f64>,
    /// Optional saved floating badge Y coordinate.
    #[serde(rename = "FloatingY", alias = "floatingY", default)]
    pub floating_y: Option<f64>,
    /// Saved detail window height (`>= 220.0`, default `580.0`).
    #[serde(
        rename = "DetailHeight",
        alias = "detailHeight",
        default = "default_detail_height"
    )]
    pub detail_height: f64,
    /// Interface theme (`"system"`, `"light"`, `"dark"`).
    #[serde(rename = "Theme", alias = "theme", default = "default_system")]
    pub theme: String,
    /// Interface language (`"system"`, `"zh-CN"`, `"zh-TW"`, `"en"`).
    #[serde(rename = "Language", alias = "language", default = "default_system")]
    pub language: String,
}

const fn default_schema() -> i32 {
    1
}

const fn default_true() -> bool {
    true
}

const fn default_transparency() -> f64 {
    20.0
}

const fn default_detail_height() -> f64 {
    580.0
}

fn default_system() -> String {
    "system".to_owned()
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            schema: 1,
            bark: BarkPreferences::default(),
            notifications: NotificationPresentationPreferences::default(),
            experience: QuotaExperiencePreferences::default(),
            automatic_updates: true,
            update_reminders: false,
            floating_enabled: true,
            floating_background_transparency: 20.0,
            shows_quota_information: true,
            floating_x: None,
            floating_y: None,
            detail_height: 580.0,
            theme: "system".to_owned(),
            language: "system".to_owned(),
        }
    }
}

impl AppPreferences {
    /// Clamps and sanitizes all fields to safe bounds matching C# `Preferences.Validated()`.
    #[must_use]
    pub fn validated(mut self) -> Self {
        self.schema = 1;
        self.bark = self.bark.validated("default");
        self.notifications = self.notifications.validated();
        self.floating_x = self.floating_x.filter(|x| x.is_finite());
        self.floating_y = self.floating_y.filter(|y| y.is_finite());
        self.floating_background_transparency = if self.floating_background_transparency.is_finite()
        {
            self.floating_background_transparency.clamp(0.0, 100.0)
        } else {
            20.0
        };
        self.detail_height = if self.detail_height.is_finite() {
            self.detail_height.max(220.0)
        } else {
            580.0
        };
        if !matches!(self.theme.as_str(), "system" | "light" | "dark") {
            "system".clone_into(&mut self.theme);
        }
        if !matches!(self.language.as_str(), "system" | "zh-CN" | "zh-TW" | "en") {
            "system".clone_into(&mut self.language);
        }
        self
    }
}

/// Durable `preferences.json` store with atomic rename and `0x80070006` backup recovery protection.
#[derive(Debug)]
pub struct PreferencesStore<B: FileCommitBackend = OsFileCommitBackend> {
    commit: AtomicFileCommit<B>,
}

impl PreferencesStore<OsFileCommitBackend> {
    /// Creates a preferences store bound to `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_backend(path, OsFileCommitBackend)
    }
}

impl<B: FileCommitBackend> PreferencesStore<B> {
    /// Creates a preferences store with an injectable filesystem backend.
    #[must_use]
    pub fn with_backend(path: impl Into<PathBuf>, backend: B) -> Self {
        Self {
            commit: AtomicFileCommit::with_backend(path, backend, false),
        }
    }

    /// Underlying file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.commit.path()
    }

    /// Loads preferences from disk, returning defaults if absent, unreadable, corrupt, or wrong schema.
    #[must_use]
    pub fn load(&self) -> AppPreferences {
        let Ok(bytes) = fs::read(self.commit.path()) else {
            return AppPreferences::default();
        };
        match serde_json::from_slice::<AppPreferences>(&bytes) {
            Ok(prefs) if prefs.schema == 1 => prefs.validated(),
            _ => AppPreferences::default(),
        }
    }

    /// Validates and atomically saves `preferences`, preserving `.backup` on `0x80070006` fallback.
    ///
    /// # Errors
    /// Returns [`crate::error::StoreError`] on I/O failure or recovery lock.
    pub fn save(&mut self, preferences: &AppPreferences) -> StoreResult<()> {
        let validated = preferences.clone().validated();
        let bytes = serde_json::to_vec_pretty(&validated)?;
        self.commit.write_atomic(&bytes, is_valid_preferences_bytes)
    }
}

fn is_valid_preferences_bytes(bytes: &[u8]) -> bool {
    serde_json::from_slice::<AppPreferences>(bytes).is_ok_and(|p| p.schema == 1)
}
