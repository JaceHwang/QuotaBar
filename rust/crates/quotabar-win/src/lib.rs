//! Native Windows Win32 shell crate for `QuotaBar`.
//!
//! Directly consumes `quotabar-model`, `quotabar-policy`, `quotabar-store`,
//! `quotabar-runtime`, and `quotabar-updater` with zero FFI overhead and zero `.NET`
//! or async-runtime (`tokio`) dependencies.
//!
//! All state machines, view models, dirty-diffing, notification/experience routing,
//! update orchestration, and health-handshake validation live in cross-platform safe
//! modules (`unsafe_code = "deny"`), tested on both macOS and Windows.
//! Only the `#[cfg(windows)]` [`win32`] boundary permits `unsafe`, and every `unsafe`
//! block carries a `// SAFETY:` comment enforced by clippy.

pub mod assets;
pub mod coordinator;
pub mod health;
pub mod notifications;
pub mod paths;
pub mod png_codec;
pub mod secrets;
pub mod theme;
pub mod updates;
pub mod view_model;

/// Windows-only Win32 API boundary (the sole module where `unsafe` is permitted).
#[cfg(windows)]
#[allow(unsafe_code)]
pub mod win32;

use quotabar_model::{RefreshPhase, compat};
use quotabar_policy::allows_automatic_refresh;
use quotabar_runtime::APP_SERVER_ARGS;
use quotabar_store::data_directory_name;
use quotabar_updater::UPDATE_PROTOCOL_VERSION;

/// Crate target name for diagnostics and shell metadata.
pub const SHELL_NAME: &str = "quotabar-win";

/// Returns the Windows Credential Manager target name for the Bark device key.
#[must_use]
pub const fn bark_credential_target() -> &'static str {
    compat::WINDOWS_CREDENTIAL_BARK_TARGET
}

/// Returns a summary of wired shared-core contracts for smoke verification.
#[must_use]
pub const fn wired_contract_summary() -> (&'static str, &'static [&'static str], u32, bool) {
    (
        data_directory_name(),
        APP_SERVER_ARGS,
        UPDATE_PROTOCOL_VERSION,
        allows_automatic_refresh(RefreshPhase::Ready),
    )
}
