//! Standalone native Windows transactional installer and in-app update helper (`quotabar-setup`).

#[cfg(windows)]
#[allow(unsafe_code)]
mod win32;

use std::process::ExitCode;

#[cfg(windows)]
mod app {
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode, Stdio};

    use quotabar_updater::error::{UpdaterError, UpdaterResult};
    use quotabar_updater::installer::{InstallHooks, TransactionInstaller, copy_dir_recursive};
    use quotabar_updater::legacy::{LegacyPluginFlag, LegacyState};
    use quotabar_updater::package::{is_same_or_inside, paths_equal, verify_package_dir};
    use quotabar_updater::transaction::{
        UpdateInstallJob, UpdateLocations, run_update_transaction,
    };
    use quotabar_updater::version::new_unique_id;

    use crate::win32;

    const LEGACY_STARTUP_NAMES: [&str; 2] = ["CodexUsageSidebar", "Codex Usage Sidebar"];

    struct WindowsInstallHooks {
        target: PathBuf,
        local_app_data: PathBuf,
        shortcut: PathBuf,
        legacy_exe: PathBuf,
        legacy_flag: LegacyPluginFlag,
    }

    impl WindowsInstallHooks {
        fn is_legacy_command(&self, value: Option<&str>) -> bool {
            let Some(cmd) = value else {
                return false;
            };
            let trimmed = cmd.trim().trim_matches('"');
            paths_equal(Path::new(trimmed), &self.legacy_exe)
        }
    }

    impl InstallHooks for WindowsInstallHooks {
        fn stop_owned_application(&mut self) -> UpdaterResult<()> {
            win32::stop_owned_application(&self.target.join("QuotaBar.exe"))
        }

        fn startup_enabled(&mut self) -> UpdaterResult<bool> {
            Ok(win32::read_run_value("QuotaBar")?.is_some())
        }

        fn activate(&mut self, directory: &Path, startup: bool) -> UpdaterResult<()> {
            let exe = directory.join("QuotaBar.exe");
            if let Some(parent) = self.shortcut.parent() {
                fs::create_dir_all(parent)?;
            }
            win32::create_shortcut(&self.shortcut, &exe, directory, "QuotaBar")?;

            if startup {
                let quoted = format!("\"{}\"", exe.to_string_lossy());
                win32::set_run_value("QuotaBar", &quoted)?;
            } else {
                win32::delete_run_value("QuotaBar")?;
            }

            let cache = self
                .local_app_data
                .join("QuotaBarSetup")
                .join(new_unique_id());
            copy_dir_recursive(&directory.join("setup"), &cache)?;
            let uninstall = cache.join("QuotaBar.Setup.exe");
            let manifest = verify_package_dir(directory)?;
            win32::write_uninstall_registration(&manifest.version, directory, &exe, &uninstall)?;
            Ok(())
        }

        fn deactivate(&mut self) -> UpdaterResult<()> {
            win32::delete_run_value("QuotaBar")?;
            win32::delete_uninstall_registration()?;
            if self.shortcut.exists() {
                fs::remove_file(&self.shortcut)?;
            }
            Ok(())
        }

        fn capture_legacy(&mut self) -> UpdaterResult<Option<LegacyState>> {
            let mut keys = Vec::new();
            for name in LEGACY_STARTUP_NAMES {
                let val = win32::read_run_value(name)?;
                if self.is_legacy_command(val.as_deref()) {
                    keys.push(name.to_owned());
                }
            }
            let running = win32::is_legacy_running(&self.legacy_exe)?;
            Ok(Some(LegacyState {
                plugin_enabled: self.legacy_flag.read()?,
                was_running: running,
                startup_keys: keys,
            }))
        }

        fn suspend_legacy(&mut self) -> UpdaterResult<()> {
            let _ = self.legacy_flag.set(false)?;
            for name in LEGACY_STARTUP_NAMES {
                let val = win32::read_run_value(name)?;
                if self.is_legacy_command(val.as_deref()) {
                    win32::delete_run_value(name)?;
                }
            }
            win32::stop_legacy_processes(&self.legacy_exe)
        }

        fn restore_legacy(&mut self, state: &LegacyState) -> UpdaterResult<()> {
            if let Some(enabled) = state.plugin_enabled {
                let _ = self.legacy_flag.set(enabled)?;
                if self.legacy_flag.read()? != Some(enabled) {
                    return Err(UpdaterError::io(
                        "Legacy registration changed during recovery",
                    ));
                }
            }
            if !state.startup_keys.is_empty() {
                let quoted = format!("\"{}\"", self.legacy_exe.to_string_lossy());
                for name in &state.startup_keys {
                    if !LEGACY_STARTUP_NAMES.contains(&name.as_str()) {
                        return Err(UpdaterError::io("Unexpected legacy startup key"));
                    }
                    let existing = win32::read_run_value(name)?;
                    if existing.is_some() && !self.is_legacy_command(existing.as_deref()) {
                        return Err(UpdaterError::io(
                            "Legacy startup key changed during recovery",
                        ));
                    }
                    win32::set_run_value(name, &quoted)?;
                }
            }
            if state.was_running
                && self.legacy_exe.exists()
                && !win32::is_legacy_running(&self.legacy_exe)?
            {
                let mut cmd = Command::new(&self.legacy_exe);
                if let Some(parent) = self.legacy_exe.parent() {
                    cmd.current_dir(parent);
                }
                cmd.stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let _ = cmd.spawn()?;
            }
            Ok(())
        }
    }

    pub fn run() -> ExitCode {
        if !win32::is_windows11_x64() {
            eprintln!("QuotaBar candidate requires Windows 11 x64.");
            return ExitCode::FAILURE;
        }

        let args: Vec<String> = std::env::args().skip(1).collect();
        let command = args.first().map_or("install", String::as_str);
        let mut resolved_update_dir: Option<PathBuf> = None;

        let folders = match win32::known_folders() {
            Ok(folders) => folders,
            Err(err) => {
                eprintln!("QuotaBar setup failed: {err}");
                return ExitCode::FAILURE;
            }
        };
        let locations = UpdateLocations::from_local_app_data(&folders.local_app_data);
        match execute(
            &args,
            command,
            &folders,
            &locations,
            &mut resolved_update_dir,
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                record_preparing_failure(
                    command,
                    &args,
                    &locations,
                    resolved_update_dir.as_deref(),
                    &err,
                );
                eprintln!("QuotaBar setup failed: {err}");
                ExitCode::FAILURE
            }
        }
    }

    fn execute(
        args: &[String],
        command: &str,
        folders: &win32::WindowsKnownFolders,
        locations: &UpdateLocations,
        resolved_update_dir: &mut Option<PathBuf>,
    ) -> UpdaterResult<()> {
        let exe_path = std::env::current_exe()?;
        let exe_dir = exe_path
            .parent()
            .ok_or_else(|| UpdaterError::io("Unable to resolve setup directory"))?
            .to_path_buf();

        if is_same_or_inside(&exe_dir, &locations.target) {
            return Err(UpdaterError::io(
                "Run setup from the extracted download or the registered uninstall entry, not the active application folder.",
            ));
        }

        let hooks = WindowsInstallHooks {
            target: locations.target.clone(),
            local_app_data: folders.local_app_data.clone(),
            shortcut: folders.start_menu_programs.join("QuotaBar.lnk"),
            legacy_exe: folders
                .local_app_data
                .join("CodexUsageSidebar")
                .join("Current")
                .join("CodexUsageSidebar.Windows.exe"),
            legacy_flag: LegacyPluginFlag::new(
                folders.user_profile.join(".codex").join("config.toml"),
            ),
        };
        let mut installer = TransactionInstaller::new(&locations.target, hooks)?;

        match command {
            "update" => {
                if args.len() != 2 {
                    return Err(UpdaterError::io("Expected managed update job"));
                }
                let directory = locations.resolve_job_directory(Path::new(&args[1]))?;
                *resolved_update_dir = Some(directory.clone());
                let job = UpdateInstallJob::read(&directory)?;
                let inherited = std::env::current_dir().unwrap_or_default();
                std::env::set_current_dir(&exe_dir)?;
                let effective = std::env::current_dir().unwrap_or_else(|_| exe_dir.clone());
                if let Ok(mut log) = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(directory.join("helper-context.log"))
                {
                    let _ = writeln!(
                        log,
                        "PID={} inheritedCWD={} effectiveCWD={}",
                        std::process::id(),
                        inherited.display(),
                        effective.display()
                    );
                }
                let mut runtime = win32::WindowsUpdateRuntime;
                run_update_transaction(&job, &directory, locations, &mut installer, &mut runtime)?;
            }
            "install" => {
                let candidate = parse_candidate_arg(args, &exe_dir)?;
                installer.install(&candidate, None)?;
                println!("QuotaBar installed. Account and preferences preserved.");
                if !args.iter().any(|a| a == "--no-launch") {
                    let _ = Command::new(locations.target.join("QuotaBar.exe"))
                        .current_dir(&locations.target)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()?;
                }
            }
            "rollback" => {
                installer.rollback()?;
                println!("Recovered previous installation.");
            }
            "uninstall" => {
                installer.uninstall()?;
                println!("Uninstalled. Backup, account and preferences preserved.");
            }
            "recover" => {
                installer.recover_interrupted()?;
                println!("Interrupted transaction recovered.");
            }
            _ => {
                return Err(UpdaterError::io(
                    "Commands: install [--candidate folder] [--no-launch], rollback, uninstall, recover",
                ));
            }
        }
        Ok(())
    }

    fn parse_candidate_arg(args: &[String], exe_dir: &Path) -> UpdaterResult<PathBuf> {
        if let Some(pos) = args.iter().position(|a| a == "--candidate")
            && let Some(value) = args.get(pos + 1)
        {
            return Ok(PathBuf::from(value));
        }
        exe_dir
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| UpdaterError::io("Unable to resolve candidate package directory"))
    }

    fn record_preparing_failure(
        command: &str,
        args: &[String],
        locations: &UpdateLocations,
        resolved: Option<&Path>,
        err: &UpdaterError,
    ) {
        if command != "update" || args.len() != 2 {
            return;
        }
        let dir = resolved
            .map(Path::to_path_buf)
            .or_else(|| locations.resolve_job_directory(Path::new(&args[1])).ok());
        if let Some(directory) = dir
            && !directory.join("failure.json").exists()
            && let Ok(job) = UpdateInstallJob::read(&directory)
        {
            job.record_failure("preparing", err, &directory);
        }
    }
}

fn main() -> ExitCode {
    #[cfg(windows)]
    {
        app::run()
    }
    #[cfg(not(windows))]
    {
        eprintln!("QuotaBar candidate requires Windows 11 x64.");
        ExitCode::FAILURE
    }
}
