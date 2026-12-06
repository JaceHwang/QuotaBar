//! Legacy plugin flag migration (`~/.codex/config.toml`) and captured legacy state.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{UpdaterError, UpdaterResult};
use crate::version::new_unique_id;

/// Captured state of any pre-standalone legacy `CodexUsageSidebar` installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyState {
    /// Original `enabled` flag value in `~/.codex/config.toml`, if present.
    #[serde(rename = "PluginEnabled", alias = "pluginEnabled")]
    pub plugin_enabled: Option<bool>,
    /// Whether the legacy executable was running prior to installation.
    #[serde(rename = "WasRunning", alias = "wasRunning")]
    pub was_running: bool,
    /// Registry Run value names pointing to the legacy executable.
    #[serde(rename = "StartupKeys", alias = "startupKeys")]
    pub startup_keys: Vec<String>,
}

/// Narrow migration helper for the known legacy plugin registration in `~/.codex/config.toml`.
#[derive(Debug, Clone)]
pub struct LegacyPluginFlag {
    path: PathBuf,
}

impl LegacyPluginFlag {
    const SECTION_HEADER: &'static str = r#"[plugins."codex-usage-sidebar@codex-usage-sidebar"]"#;

    /// Creates a migration helper targeting `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Reads the current `enabled` flag value, returning `Ok(None)` if the file or section is absent.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if the section exists without an explicit `enabled = true|false` flag.
    pub fn read(&self) -> UpdaterResult<Option<bool>> {
        self.change(None)
    }

    /// Updates the `enabled` flag atomically if the file and section exist.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] if the section lacks an explicit boolean flag or atomic write fails.
    pub fn set(&self, enabled: bool) -> UpdaterResult<Option<bool>> {
        self.change(Some(enabled))
    }

    fn change(&self, target: Option<bool>) -> UpdaterResult<Option<bool>> {
        if !self.path.exists() {
            return Ok(None);
        }
        let content = fs::read_to_string(&self.path)?;
        let Some((flag_start, flag_end, old_value)) = find_legacy_flag(&content)? else {
            return Ok(None);
        };
        let Some(new_value) = target else {
            return Ok(Some(old_value));
        };
        if new_value == old_value {
            return Ok(Some(old_value));
        }

        let mut replacement = String::with_capacity(content.len() + 8);
        replacement.push_str(&content[..flag_start]);
        replacement.push_str(if new_value { "true" } else { "false" });
        replacement.push_str(&content[flag_end..]);

        atomic_replace_preserving_mode(&self.path, replacement.as_bytes())?;
        Ok(Some(old_value))
    }

    /// Returns the underlying config path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Finds `(value_start_byte, value_end_byte, current_bool)` for the legacy plugin section.
fn find_legacy_flag(content: &str) -> UpdaterResult<Option<(usize, usize, bool)>> {
    let mut offset = 0_usize;
    let mut in_section = false;
    let mut saw_section = false;

    for raw_line in content.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start_matches([' ', '\t']);

        if !in_section {
            if trimmed.starts_with(LegacyPluginFlag::SECTION_HEADER) {
                in_section = true;
                saw_section = true;
            }
            continue;
        }

        if trimmed.starts_with('[') {
            break;
        }

        if let Some((rel_start, rel_end, val)) = parse_enabled_line(line) {
            return Ok(Some((line_start + rel_start, line_start + rel_end, val)));
        }
    }

    if saw_section {
        return Err(UpdaterError::io(
            "Legacy plugin registration has no explicit enabled flag; configuration unchanged",
        ));
    }
    Ok(None)
}

fn parse_enabled_line(line: &str) -> Option<(usize, usize, bool)> {
    let bytes = line.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if !line[i..].starts_with("enabled") {
        return None;
    }
    i += "enabled".len();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) != Some(&b'=') {
        return None;
    }
    i += 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let val_start = i;
    if line[val_start..].starts_with("true") && is_word_boundary(line, val_start + 4) {
        return Some((val_start, val_start + 4, true));
    }
    if line[val_start..].starts_with("false") && is_word_boundary(line, val_start + 5) {
        return Some((val_start, val_start + 5, false));
    }
    None
}

fn is_word_boundary(text: &str, idx: usize) -> bool {
    match text.as_bytes().get(idx) {
        None => true,
        Some(&b) => !(b.is_ascii_alphanumeric() || b == b'_'),
    }
}

fn atomic_replace_preserving_mode(path: &Path, bytes: &[u8]) -> UpdaterResult<()> {
    let mut temp_os = path.as_os_str().to_os_string();
    temp_os.push(format!(".quotabar-{}.tmp", new_unique_id()));
    let temp = PathBuf::from(temp_os);

    let result = (|| -> UpdaterResult<()> {
        {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        #[cfg(unix)]
        {
            let perms = fs::metadata(path)?.permissions();
            fs::set_permissions(&temp, perms)?;
        }
        fs::rename(&temp, path)?;
        Ok(())
    })();

    if temp.exists() {
        let _ = fs::remove_file(&temp);
    }
    result
}
