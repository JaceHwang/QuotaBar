//! Transactional installer supporting atomic install, upgrade, rollback, uninstall, and recovery.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{UpdaterError, UpdaterResult, WIN32_ERROR_PARTIAL_COPY};
use crate::file_ops::{
    FileLock, FileOpsBackend, InstallationFileOperations, InstallationState, OsFileOpsBackend,
};
use crate::legacy::LegacyState;
use crate::package::{
    ensure_inside, is_same_or_inside, paths_equal, to_absolute_path, verify_package_dir,
};
use crate::version::new_unique_id;

/// Platform hooks invoked during transactional installation, rollback, uninstall, and recovery.
pub trait InstallHooks {
    /// Stops any running owned application instance targeting the managed installation folder.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if an owned instance cannot be identified safely or refuses to exit.
    fn stop_owned_application(&mut self) -> UpdaterResult<()>;

    /// Returns whether login startup is currently enabled for `QuotaBar`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if querying startup state fails.
    fn startup_enabled(&mut self) -> UpdaterResult<bool>;

    /// Activates shortcuts, login startup registration, and uninstall entry for `directory`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if activation fails.
    fn activate(&mut self, directory: &Path, startup: bool) -> UpdaterResult<()>;

    /// Removes shortcuts, login startup registration, and uninstall entry.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if deactivation fails.
    fn deactivate(&mut self) -> UpdaterResult<()>;

    /// Captures any legacy pre-standalone state before migration.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if inspecting legacy state fails.
    fn capture_legacy(&mut self) -> UpdaterResult<Option<LegacyState>> {
        Ok(None)
    }

    /// Suspends any legacy pre-standalone plugin/startup/process before activating `QuotaBar`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if suspending legacy state fails.
    fn suspend_legacy(&mut self) -> UpdaterResult<()> {
        Ok(())
    }

    /// Restores previously captured legacy state when installation rolls back.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if restoring legacy state fails.
    fn restore_legacy(&mut self, _state: &LegacyState) -> UpdaterResult<()> {
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Journal {
    #[serde(rename = "Target", alias = "target")]
    target: PathBuf,
    #[serde(rename = "Stage", alias = "stage")]
    stage: String,
    #[serde(rename = "Backup", alias = "backup")]
    backup: PathBuf,
    #[serde(rename = "HadPrevious", alias = "hadPrevious")]
    had_previous: bool,
    #[serde(rename = "Startup", alias = "startup")]
    startup: bool,
    #[serde(rename = "PreviousHistory", alias = "previousHistory")]
    previous_history: Option<String>,
    #[serde(rename = "Legacy", alias = "legacy")]
    legacy: Option<LegacyState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct History {
    #[serde(rename = "Backup", alias = "backup")]
    backup: PathBuf,
    #[serde(rename = "Startup", alias = "startup")]
    startup: bool,
}

/// Transactional per-user installer preserving backup history and interrupted-transaction recovery.
pub struct TransactionInstaller<H: InstallHooks, B: FileOpsBackend = OsFileOpsBackend> {
    target: PathBuf,
    store: PathBuf,
    journal_path: PathBuf,
    history_path: PathBuf,
    hooks: H,
    files: InstallationFileOperations<B>,
}

impl<H: InstallHooks> TransactionInstaller<H, OsFileOpsBackend> {
    /// Creates a transactional installer targeting `target` with the default OS filesystem backend.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if `target` cannot be resolved to an absolute path with a parent.
    pub fn new(target: &Path, hooks: H) -> UpdaterResult<Self> {
        Self::with_file_ops(target, hooks, InstallationFileOperations::default())
    }
}

impl<H: InstallHooks, B: FileOpsBackend> TransactionInstaller<H, B> {
    /// Creates a transactional installer with an explicit [`InstallationFileOperations`] backend.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if `target` cannot be resolved to an absolute path with a parent.
    pub fn with_file_ops(
        target: &Path,
        hooks: H,
        files: InstallationFileOperations<B>,
    ) -> UpdaterResult<Self> {
        let target_abs = to_absolute_path(target)?;
        let parent = target_abs
            .parent()
            .ok_or_else(|| UpdaterError::io("Installation target has no parent directory"))?;
        let store = parent.join(".QuotaBar-install");
        let journal_path = store.join("journal.json");
        let history_path = store.join("history.json");
        Ok(Self {
            target: target_abs,
            store,
            journal_path,
            history_path,
            hooks,
            files,
        })
    }

    /// Returns true if an interrupted installation or copy-move transaction still requires recovery.
    #[must_use]
    pub fn recovery_pending(&self) -> bool {
        InstallationState::exists(&self.journal_path) || self.files.recovery_pending(&self.store)
    }

    /// Returns the managed installation target directory.
    #[must_use]
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// Returns the sibling `.QuotaBar-install` metadata and backup store directory.
    #[must_use]
    pub fn store(&self) -> &Path {
        &self.store
    }

    /// Accesses the platform hooks (useful for testing and inspection).
    #[must_use]
    pub const fn hooks(&self) -> &H {
        &self.hooks
    }

    fn lock(&self) -> UpdaterResult<FileLock> {
        fs::create_dir_all(&self.store)?;
        FileLock::acquire(&self.store.join("install.lock"))
    }

    /// Installs or upgrades from a verified `candidate` package directory.
    ///
    /// When `verify_health` is supplied and returns an error, the transaction automatically
    /// restores the previous installation while still holding the transaction lock.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] on validation, copy, activation, health, or recovery failures.
    pub fn install(
        &mut self,
        candidate: &Path,
        verify_health: Option<&mut dyn FnMut() -> UpdaterResult<()>>,
    ) -> UpdaterResult<()> {
        let _lock = self.lock()?;
        self.recover()?;

        let candidate_abs = to_absolute_path(candidate)?;
        verify_package_dir(&candidate_abs)?;
        if is_same_or_inside(&candidate_abs, &self.target) {
            return Err(UpdaterError::io(
                "Candidate cannot be inside active installation",
            ));
        }

        let stage = self.store.join(format!("stage-{}", new_unique_id()));
        let backup = self.store.join(format!("backup-{}", new_unique_id()));
        copy_dir_recursive(&candidate_abs, &stage)?;
        verify_package_dir(&stage)?;

        let journal = Journal {
            target: self.target.clone(),
            stage: stage.to_string_lossy().into_owned(),
            backup: backup.clone(),
            had_previous: self.target.exists(),
            startup: self.hooks.startup_enabled()?,
            previous_history: self.history_snapshot()?,
            legacy: self.hooks.capture_legacy()?,
        };
        InstallationState::write(&self.journal_path, &journal)?;

        let result = (|| -> UpdaterResult<()> {
            self.hooks.stop_owned_application()?;
            self.hooks.suspend_legacy()?;
            if journal.had_previous {
                self.move_dir(&self.target.clone(), &backup)?;
            }
            self.move_dir(&stage, &self.target.clone())?;
            self.hooks.activate(&self.target, journal.startup)?;
            if let Some(check) = verify_health {
                check()?;
            }
            if journal.had_previous {
                InstallationState::write(
                    &self.history_path,
                    &History {
                        backup,
                        startup: journal.startup,
                    },
                )?;
            }
            InstallationState::delete(&self.journal_path)?;
            Ok(())
        })();

        if let Err(err) = result {
            return Err(self.recover_after_failure(err));
        }
        Ok(())
    }

    /// Rolls back to the previous verified backup recorded in `history.json`.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if no recoverable backup exists or switching fails.
    pub fn rollback(&mut self) -> UpdaterResult<()> {
        let _lock = self.lock()?;
        self.recover()?;

        if !InstallationState::exists(&self.history_path) {
            return Err(UpdaterError::io("No recoverable backup"));
        }
        let history: History = InstallationState::read(&self.history_path)
            .map_err(|_| UpdaterError::io("No recoverable backup"))?;
        self.validate_managed(&history.backup)?;
        verify_package_dir(&history.backup)?;

        let backup = self.store.join(format!("backup-{}", new_unique_id()));
        let journal = Journal {
            target: self.target.clone(),
            stage: history.backup.to_string_lossy().into_owned(),
            backup: backup.clone(),
            had_previous: self.target.exists(),
            startup: self.hooks.startup_enabled()?,
            previous_history: self.history_snapshot()?,
            legacy: self.hooks.capture_legacy()?,
        };
        InstallationState::write(&self.journal_path, &journal)?;

        let result = (|| -> UpdaterResult<()> {
            self.hooks.stop_owned_application()?;
            if journal.had_previous {
                self.move_dir(&self.target.clone(), &backup)?;
            }
            self.hooks.suspend_legacy()?;
            self.move_dir(&history.backup, &self.target.clone())?;
            self.hooks.activate(&self.target, history.startup)?;
            if journal.had_previous {
                InstallationState::write(
                    &self.history_path,
                    &History {
                        backup,
                        startup: journal.startup,
                    },
                )?;
            } else {
                InstallationState::delete(&self.history_path)?;
            }
            InstallationState::delete(&self.journal_path)?;
            Ok(())
        })();

        if let Err(err) = result {
            return Err(self.recover_after_failure(err));
        }
        Ok(())
    }

    /// Uninstalls the active application into a recoverable backup while preserving user data.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if stopping, moving, or deactivating fails.
    pub fn uninstall(&mut self) -> UpdaterResult<()> {
        let _lock = self.lock()?;
        self.recover()?;
        if !self.target.exists() {
            return Ok(());
        }

        let backup = self.store.join(format!("backup-{}", new_unique_id()));
        let journal = Journal {
            target: self.target.clone(),
            stage: String::new(),
            backup: backup.clone(),
            had_previous: true,
            startup: self.hooks.startup_enabled()?,
            previous_history: self.history_snapshot()?,
            legacy: None,
        };
        InstallationState::write(&self.journal_path, &journal)?;

        let result = (|| -> UpdaterResult<()> {
            self.hooks.stop_owned_application()?;
            self.move_dir(&self.target.clone(), &backup)?;
            self.hooks.deactivate()?;
            InstallationState::write(
                &self.history_path,
                &History {
                    backup,
                    startup: journal.startup,
                },
            )?;
            InstallationState::delete(&self.journal_path)?;
            Ok(())
        })();

        if let Err(err) = result {
            return Err(self.recover_after_failure(err));
        }
        Ok(())
    }

    /// Explicitly recovers any pending interrupted transaction.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if recovery cannot complete cleanly.
    pub fn recover_interrupted(&mut self) -> UpdaterResult<()> {
        let _lock = self.lock()?;
        self.recover()
    }

    fn recover_after_failure(&mut self, original: UpdaterError) -> UpdaterError {
        match self.recover() {
            Ok(()) => original,
            Err(recovery_err) => UpdaterError::io(format!(
                "Installation failed and recovery is incomplete; recovery records retained (original: {original}; recovery: {recovery_err})"
            )),
        }
    }

    fn recover(&mut self) -> UpdaterResult<()> {
        if !self.recovery_pending() {
            return Ok(());
        }
        self.hooks.stop_owned_application()?;
        self.files.recover(&self.target, &self.store)?;
        if !InstallationState::exists(&self.journal_path) {
            return Ok(());
        }

        let journal: Journal = InstallationState::read(&self.journal_path)
            .map_err(|_| UpdaterError::io("Unreadable installation journal"))?;
        if !paths_equal(&journal.target, &self.target) {
            return Err(UpdaterError::io("Unexpected recovery target"));
        }
        self.validate_managed(&journal.backup)?;
        let stage_path = if journal.stage.is_empty() {
            None
        } else {
            let path = PathBuf::from(&journal.stage);
            self.validate_managed(&path)?;
            Some(path)
        };

        if journal.backup.exists() {
            if self.target.exists() {
                let destination = match &stage_path {
                    Some(stage)
                        if stage
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("backup-"))
                            && !stage.exists() =>
                    {
                        stage.clone()
                    }
                    _ => self.store.join(format!("failed-{}", new_unique_id())),
                };
                self.move_dir(&self.target.clone(), &destination)?;
            }
            self.move_dir(&journal.backup, &self.target.clone())?;
        } else if !journal.had_previous
            && self.target.exists()
            && stage_path.as_ref().is_none_or(|p| !p.exists())
        {
            let failed = self.store.join(format!("failed-{}", new_unique_id()));
            self.move_dir(&self.target.clone(), &failed)?;
        }

        let mut failures: Vec<String> = Vec::new();
        if let Some(ref legacy) = journal.legacy
            && let Err(err) = self.hooks.restore_legacy(legacy)
        {
            failures.push(err.to_string());
        }
        let reg_result = if self.target.exists() {
            self.hooks.activate(&self.target, journal.startup)
        } else {
            self.hooks.deactivate()
        };
        if let Err(err) = reg_result {
            failures.push(err.to_string());
        }
        let history_result: UpdaterResult<()> = match &journal.previous_history {
            None => InstallationState::delete(&self.history_path),
            Some(raw) => {
                let old: History = serde_json::from_str(raw)
                    .map_err(|_| UpdaterError::io("Invalid previous installation history"))?;
                self.validate_managed(&old.backup)?;
                InstallationState::write(&self.history_path, &old)
            }
        };
        if let Err(err) = history_result {
            failures.push(err.to_string());
        }

        if !failures.is_empty() {
            return Err(UpdaterError::io(format!(
                "Installation recovery incomplete; journal retained for retry: {}",
                failures.join("; ")
            )));
        }
        InstallationState::delete(&self.journal_path)
    }

    fn history_snapshot(&self) -> UpdaterResult<Option<String>> {
        if !InstallationState::exists(&self.history_path) {
            return Ok(None);
        }
        let history: History = InstallationState::read(&self.history_path)
            .map_err(|_| UpdaterError::io("Invalid installation state"))?;
        Ok(Some(serde_json::to_string(&history)?))
    }

    fn move_dir(&self, source: &Path, destination: &Path) -> UpdaterResult<()> {
        self.files
            .move_directory(source, destination, &self.target, &self.store)
    }

    fn validate_managed(&self, path: &Path) -> UpdaterResult<()> {
        ensure_inside(&self.store, path)
    }
}

/// Recursively copies `source` directory contents into `destination`.
///
/// # Errors
/// Returns [`UpdaterError`] if creating directories or copying files fails.
pub fn copy_dir_recursive(source: &Path, destination: &Path) -> UpdaterResult<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        let target = destination.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

/// Verifies whether a candidate process executable matches `expected`, treating a Win32
/// `ERROR_PARTIAL_COPY` (299) race safely only when the process is confirmed to have exited.
///
/// # Errors
/// Propagates the executable query error if the process is still alive and cannot be identified.
pub fn process_identity_matches<F, E>(
    executable: F,
    exited: E,
    expected: &Path,
) -> UpdaterResult<bool>
where
    F: FnOnce() -> UpdaterResult<Option<PathBuf>>,
    E: FnOnce() -> bool,
{
    match executable() {
        Ok(Some(path)) => Ok(paths_equal(&path, expected)),
        Ok(None) => Ok(false),
        Err(err) if err.os_error() == Some(WIN32_ERROR_PARTIAL_COPY) && exited() => Ok(false),
        Err(err) => Err(err),
    }
}
