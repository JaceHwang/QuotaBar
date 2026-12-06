//! Exported `extern "C"` entrypoints for the macOS Swift/AppKit shell.
//!
//! All raw-pointer dereferences or FFI invariants added in future phases must
//! be guarded with explicit `// SAFETY:` comments.

use crate::ABI_VERSION;

/// Returns the current `quotabar-ffi` C-ABI contract version.
///
/// Exported with `#[unsafe(no_mangle)]` so the symbol name is stable for Swift
/// callers; the function performs no memory dereferences and cannot unwind.
#[unsafe(no_mangle)]
pub extern "C" fn quotabar_ffi_abi_version() -> u32 {
    ABI_VERSION
}
