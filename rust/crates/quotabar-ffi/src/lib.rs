//! C-ABI boundary for integrating the shared Rust core with the macOS
//! Swift/AppKit thin shell.
//!
//! `unsafe_code` remains denied across the crate root and safe bridge helpers;
//! only [`abi`] permits `unsafe` for `#[unsafe(no_mangle)]` exports and raw
//! pointer validation, and every `unsafe` block must carry a `// SAFETY:`
//! justification enforced by `clippy::undocumented_unsafe_blocks = "deny"`.

use quotabar_model::{RefreshPhase, compat};
use quotabar_policy::allows_automatic_refresh;

/// C-ABI export boundary (the sole module in this crate where `unsafe` is permitted).
#[allow(unsafe_code)]
pub mod abi;

/// Current C-ABI contract version shared with the macOS Swift shell.
pub const ABI_VERSION: u32 = 1;

/// Returns the frozen macOS bundle identifier validated by the FFI boundary.
#[must_use]
pub const fn macos_bundle_id() -> &'static str {
    compat::MACOS_BUNDLE_ID
}

/// Safe internal bridge helper backing future FFI polling checks.
#[must_use]
pub const fn phase_allows_auto_refresh(phase: RefreshPhase) -> bool {
    allows_automatic_refresh(phase)
}

#[cfg(test)]
mod tests {
    use super::{ABI_VERSION, abi, macos_bundle_id, phase_allows_auto_refresh};
    use quotabar_model::RefreshPhase;

    #[test]
    fn ffi_abi_version_and_metadata_match_contract() {
        assert_eq!(abi::quotabar_ffi_abi_version(), ABI_VERSION);
        assert_eq!(macos_bundle_id(), "com.jace.codex-quota");
        assert!(phase_allows_auto_refresh(RefreshPhase::Ready));
        assert!(!phase_allows_auto_refresh(RefreshPhase::NeedsLogin));
    }
}
