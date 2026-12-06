//! Native Windows Win32 shell crate for `QuotaBar`.
//!
//! On non-Windows hosts (such as macOS development machines and macOS CI),
//! platform-specific Win32 calls are gated behind `#[cfg(windows)]` so the full
//! Rust workspace passes `cargo check`, `cargo clippy`, and `cargo test`
//! cross-platform.
//!
//! `unsafe_code` remains denied across safe shell state and wiring; only the
//! `#[cfg(windows)]` [`win32`] boundary permits `unsafe`, and every `unsafe`
//! block requires a `// SAFETY:` comment enforced by clippy.

use quotabar_model::{RefreshPhase, compat};
use quotabar_policy::allows_automatic_refresh;
use quotabar_runtime::APP_SERVER_ARGS;
use quotabar_store::data_directory_name;
use quotabar_updater::UPDATE_PROTOCOL_VERSION;

/// Windows-only Win32 API boundary (the sole module where `unsafe` is permitted).
#[cfg(windows)]
#[allow(unsafe_code)]
pub mod win32;

/// Crate target name for diagnostics and shell metadata.
pub const SHELL_NAME: &str = "quotabar-win";

/// Returns the Windows Credential Manager target name for the Bark device key.
#[must_use]
pub const fn bark_credential_target() -> &'static str {
    compat::WINDOWS_CREDENTIAL_BARK_TARGET
}

/// Returns a Phase 0 summary of wired shared-core contracts for smoke verification.
#[must_use]
pub const fn wired_contract_summary() -> (&'static str, &'static [&'static str], u32, bool) {
    (
        data_directory_name(),
        APP_SERVER_ARGS,
        UPDATE_PROTOCOL_VERSION,
        allows_automatic_refresh(RefreshPhase::Ready),
    )
}

#[cfg(test)]
mod tests {
    use super::{SHELL_NAME, bark_credential_target, wired_contract_summary};

    #[test]
    fn windows_shell_preserves_credential_and_core_contracts() {
        assert_eq!(SHELL_NAME, "quotabar-win");
        assert_eq!(bark_credential_target(), "QuotaBar/Bark/DeviceKey");
        assert_eq!(
            wired_contract_summary(),
            ("CodexUsageSidebar", &["app-server", "--stdio"][..], 1, true)
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_boundary_module_is_reachable_on_windows() {
        assert_eq!(
            crate::win32::shell_status(),
            "quotabar-win Phase 0 Win32 skeleton"
        );
    }
}
