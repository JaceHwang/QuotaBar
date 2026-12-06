//! Native Windows `QuotaBar.exe` binary entrypoint.
//!
//! Uses `#![windows_subsystem = "windows"]` so launching `QuotaBar.exe` never flashes a console window.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(windows)]
    {
        let code = quotabar_win::win32::run_windows_app();
        ExitCode::from(u8::try_from(code).unwrap_or(1))
    }
    #[cfg(not(windows))]
    {
        ExitCode::SUCCESS
    }
}
