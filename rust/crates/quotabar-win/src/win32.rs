//! Win32 API boundary for the native Windows shell.
//!
//! Subsequent phases implement the tray icon (`Shell_NotifyIconW`), floating
//! quota window, detail card, settings UI, Job Object child process ownership,
//! and Windows Credential Manager integration here. Every `unsafe` block must
//! include an explicit `// SAFETY:` justification.

/// Returns the Phase 0 readiness status string for the Windows shell entrypoint.
#[must_use]
pub const fn shell_status() -> &'static str {
    "quotabar-win Phase 0 Win32 skeleton"
}
