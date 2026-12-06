//! Backward-compatible Windows application paths and installed product identity resolution.
//!
//! Preserves 100% of 1.x Windows paths (`%LOCALAPPDATA%\QuotaBar`, `%LOCALAPPDATA%\Programs\QuotaBar`,
//! `CodexHome`, `Updates`, `bark-deliveries.json`, `updates.json`, etc.) while keeping macOS
//! `CodexUsageSidebar` compatibility identifiers exposed via [`quotabar_model::compat`].

use std::fs;
use std::path::{Path, PathBuf};

use quotabar_model::{ProductIdentity, ProductVersion, QuotaLocalization, compat};
use quotabar_store::{
    BARK_DELIVERY_FILE, EXPERIENCE_STATE_FILE, MESSAGE_CENTER_FILE, NOTIFICATION_POLICY_FILE,
    PREFERENCES_FILE, UPDATE_CHANNEL_FILE, WARNING_STATE_FILE,
};
use quotabar_updater::package::paths_equal;
use quotabar_updater::transaction::UpdateLocations;
use serde_json::Value;

/// Frozen Windows per-user data directory name under `%LOCALAPPDATA%`.
pub const WINDOWS_DATA_DIR_NAME: &str = "QuotaBar";

/// Legacy Windows Bark delivery receipts filename (`bark-deliveries.json`).
pub const WINDOWS_BARK_DELIVERIES_FILE: &str = "bark-deliveries.json";

/// Persisted update feed check & reminder state filename (`updates.json`).
pub const UPDATES_STATE_FILE: &str = "updates.json";

/// Startup & runtime diagnostic file read by Windows smoke tests (`standalone-state.txt`).
pub const STANDALONE_STATE_FILE: &str = "standalone-state.txt";

/// Graceful shutdown stage diagnostic file (`shutdown-state.txt`).
pub const SHUTDOWN_STATE_FILE: &str = "shutdown-state.txt";

/// Windows Credential Manager target name (`QuotaBar/Bark/DeviceKey`).
pub const BARK_CREDENTIAL_TARGET: &str = compat::WINDOWS_CREDENTIAL_BARK_TARGET;

/// Windows Credential Manager user name (`QuotaBar`).
pub const BARK_CREDENTIAL_USER: &str = compat::WINDOWS_CREDENTIAL_BARK_USER;

/// Registry subkey path for per-user Windows login autostart.
pub const RUN_REGISTRY_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Registry value name for `QuotaBar` login autostart.
pub const RUN_REGISTRY_VALUE: &str = "QuotaBar";

/// Registry subkey path for Windows light/dark theme detection.
pub const PERSONALIZE_REGISTRY_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Single-instance Windows named mutex (`Local\QuotaBar.Standalone`).
pub const SINGLE_INSTANCE_MUTEX: &str = r"Local\QuotaBar.Standalone";

/// Named auto-reset event signaled by `QuotaBar.exe --quit` (`Local\QuotaBar.Shutdown`).
pub const SHUTDOWN_EVENT_NAME: &str = r"Local\QuotaBar.Shutdown";

/// Named auto-reset event signaled by a second launch to wake settings (`Local\QuotaBar.ShowSettings`).
pub const SHOW_SETTINGS_EVENT_NAME: &str = r"Local\QuotaBar.ShowSettings";

/// Embedded full product version string compiled from `version.txt`.
pub const EMBEDDED_VERSION: &str = env!("QUOTABAR_EMBEDDED_VERSION");

/// Embedded 3-part numeric version (`Major.Minor.Build`) compiled from `version.txt`.
pub const EMBEDDED_NUMERIC_VERSION: &str = env!("QUOTABAR_EMBEDDED_NUMERIC");

/// Resolved Windows paths for data storage, installation directory, runtime, and update cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsAppPaths {
    /// Root per-user data directory (`%LOCALAPPDATA%\QuotaBar`).
    pub data_root: PathBuf,
    /// Directory containing the running `QuotaBar.exe`.
    pub app_dir: PathBuf,
    /// Standard per-user installation target (`%LOCALAPPDATA%\Programs\QuotaBar`).
    pub install_target: PathBuf,
}

impl WindowsAppPaths {
    /// Constructs paths from `%LOCALAPPDATA%` and the running executable's directory.
    #[must_use]
    pub fn from_roots(local_app_data: impl AsRef<Path>, app_dir: impl Into<PathBuf>) -> Self {
        let local = local_app_data.as_ref();
        Self {
            data_root: local.join(WINDOWS_DATA_DIR_NAME),
            app_dir: app_dir.into(),
            install_target: local.join("Programs").join("QuotaBar"),
        }
    }

    /// Resolves standard paths from the current environment (`LOCALAPPDATA` + `current_exe`).
    #[must_use]
    pub fn resolve_default() -> Self {
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .unwrap_or_else(|| PathBuf::from("."));
        let app_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        Self::from_roots(local_app_data, app_dir)
    }

    /// Path to `preferences.json`.
    #[must_use]
    pub fn preferences(&self) -> PathBuf {
        self.data_root.join(PREFERENCES_FILE)
    }

    /// Path to `notification-policy.json`.
    #[must_use]
    pub fn notification_policy(&self) -> PathBuf {
        self.data_root.join(NOTIFICATION_POLICY_FILE)
    }

    /// Path to `message-center.json`.
    #[must_use]
    pub fn message_center(&self) -> PathBuf {
        self.data_root.join(MESSAGE_CENTER_FILE)
    }

    /// Path to Windows Bark delivery store (`bark-deliveries.json`), falling back to legacy
    /// `bark-delivery.json` only if that file exists while `bark-deliveries.json` does not.
    #[must_use]
    pub fn bark_deliveries(&self) -> PathBuf {
        let primary = self.data_root.join(WINDOWS_BARK_DELIVERIES_FILE);
        if primary.exists() {
            return primary;
        }
        let alt = self.data_root.join(BARK_DELIVERY_FILE);
        if alt.exists() { alt } else { primary }
    }

    /// Path to `experience-state.json`.
    #[must_use]
    pub fn experience_state(&self) -> PathBuf {
        self.data_root.join(EXPERIENCE_STATE_FILE)
    }

    /// Path to `warning-state.json`.
    #[must_use]
    pub fn warning_state(&self) -> PathBuf {
        self.data_root.join(WARNING_STATE_FILE)
    }

    /// Path to `update-channel.json`.
    #[must_use]
    pub fn update_channel(&self) -> PathBuf {
        self.data_root.join(UPDATE_CHANNEL_FILE)
    }

    /// Path to `updates.json`.
    #[must_use]
    pub fn updates_state(&self) -> PathBuf {
        self.data_root.join(UPDATES_STATE_FILE)
    }

    /// Path to isolated `CodexHome` directory (`%LOCALAPPDATA%\QuotaBar\CodexHome`).
    #[must_use]
    pub fn codex_home(&self) -> PathBuf {
        self.data_root.join("CodexHome")
    }

    /// Path to update download & handoff cache (`%LOCALAPPDATA%\QuotaBar\Updates`).
    #[must_use]
    pub fn updates_cache(&self) -> PathBuf {
        self.data_root.join("Updates")
    }

    /// Path to `standalone-state.txt`.
    #[must_use]
    pub fn standalone_state(&self) -> PathBuf {
        self.data_root.join(STANDALONE_STATE_FILE)
    }

    /// Path to `shutdown-state.txt`.
    #[must_use]
    pub fn shutdown_state(&self) -> PathBuf {
        self.data_root.join(SHUTDOWN_STATE_FILE)
    }

    /// Path to bundled official `codex.exe` runtime (`<app_dir>\runtime\codex.exe`).
    #[must_use]
    pub fn bundled_codex_runtime(&self) -> PathBuf {
        self.app_dir.join("runtime").join("codex.exe")
    }

    /// Path to bundled setup/update helper directory (`<app_dir>\setup`).
    #[must_use]
    pub fn bundled_setup_dir(&self) -> PathBuf {
        self.app_dir.join("setup")
    }

    /// Path to bundled assets directory (`<app_dir>\assets`).
    #[must_use]
    pub fn bundled_assets_dir(&self) -> PathBuf {
        self.app_dir.join("assets")
    }

    /// Returns whether this process is running from the standard per-user installation directory.
    #[must_use]
    pub fn is_standard_install(&self) -> bool {
        paths_equal(&self.app_dir, &self.install_target)
    }

    /// Converts paths into [`UpdateLocations`] for `quotabar-updater`.
    #[must_use]
    pub fn update_locations(&self) -> UpdateLocations {
        UpdateLocations {
            target: self.install_target.clone(),
            cache: self.updates_cache(),
            channel_preferences: self.update_channel(),
        }
    }

    /// Returns true if either legacy `preferences.json` or `experience-state.json` exists.
    #[must_use]
    pub fn has_legacy_settings(&self) -> bool {
        self.preferences().exists() || self.experience_state().exists()
    }
}

/// Resolved version metadata for the currently running installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledVersionInfo {
    /// Raw version string (e.g. `"1.7.0"`, `"1.7.1-beta.2"`, or `"—"` if provenance is invalid).
    pub version: String,
    /// True if running from a local development candidate rather than an official release.
    pub is_development_candidate: bool,
}

impl InstalledVersionInfo {
    /// Resolves version and release/candidate status from `PROVENANCE.json` and `package.json`
    /// in `paths.app_dir`, matching C# `UpdateController.Version` & `DisplayVersion`.
    #[must_use]
    pub fn resolve(paths: &WindowsAppPaths, embedded_numeric: &str) -> Self {
        let proof_path = paths.app_dir.join("PROVENANCE.json");
        let Ok(proof_text) = fs::read_to_string(&proof_path) else {
            let version = if paths.is_standard_install() {
                "—".to_owned()
            } else {
                embedded_numeric.to_owned()
            };
            return Self {
                version,
                is_development_candidate: true,
            };
        };

        let is_dev = serde_json::from_str::<Value>(&proof_text)
            .ok()
            .and_then(|v| {
                v.get("kind")
                    .and_then(Value::as_str)
                    .map(|k| k != "release")
            })
            .unwrap_or(true);

        let full_from_manifest = fs::read_to_string(paths.app_dir.join("package.json"))
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|v| v.get("version").and_then(Value::as_str).map(str::to_owned));

        let version = match ProductIdentity::resolve(
            embedded_numeric,
            full_from_manifest.as_deref(),
            proof_text.as_bytes(),
        ) {
            Ok(identity) => identity.version,
            Err(_) => "—".to_owned(),
        };

        Self {
            version,
            is_development_candidate: is_dev,
        }
    }

    /// Returns whether this version is a beta prerelease.
    #[must_use]
    pub fn is_beta(&self) -> bool {
        ProductVersion::parse(&self.version).is_ok_and(|v| v.is_beta())
    }

    /// Formats the localized display version string (including Beta / development candidate tags).
    #[must_use]
    pub fn display_version(&self, copy: &QuotaLocalization) -> String {
        let mut out = self.version.clone();
        if self.is_beta() {
            out.push_str(" (");
            out.push_str(copy.text("Beta", "内测版", "內測版"));
            out.push(')');
        }
        if self.is_development_candidate {
            out.push_str(" (");
            out.push_str(copy.text("development candidate", "开发候选", "開發候選"));
            out.push(')');
        }
        out
    }
}
