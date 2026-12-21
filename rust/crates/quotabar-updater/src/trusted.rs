//! Trusted GitHub release metadata, provenance, and asset checksum verification
//! backed by `quotabar-policy`.

use std::fs;
use std::path::Path;

pub use quotabar_policy::{
    MAX_DOWNLOAD_BYTES, MAX_PROVENANCE_BYTES, MAX_RELEASE_JSON_BYTES, MAX_TAG_JSON_BYTES,
    TrustedUpdateRelease, UpdateAsset, allowed_download_redirect,
};

use crate::error::{UpdaterError, UpdaterResult};
use crate::package::{is_link_or_reparse_point, sha256_file};

/// Official GitHub repository (`owner/name`) for `QuotaBar` releases.
pub const REPOSITORY: &str = quotabar_model::product_links::REPOSITORY_SLUG;

/// Verifies a local file's non-link status, exact byte size, and SHA-256 digest against `asset`.
///
/// # Errors
/// Returns [`UpdaterError`] if the file is a link, has an unexpected size, or fails SHA-256 verification.
pub fn verify_file_asset(path: &Path, asset: &UpdateAsset) -> UpdaterResult<()> {
    if is_link_or_reparse_point(path)? {
        return Err(UpdaterError::io("Invalid update file"));
    }
    let meta = fs::metadata(path)?;
    if meta.len() != asset.size {
        return Err(UpdaterError::io("Invalid update file"));
    }
    let digest = sha256_file(path)?;
    if digest != asset.sha256 {
        return Err(UpdaterError::io("Update checksum mismatch"));
    }
    Ok(())
}

/// Verifies provenance JSON bytes match the trusted release commit, version, and tag.
///
/// # Errors
/// Returns [`UpdaterError`] if provenance JSON is oversized, malformed, dirty, or mismatched.
pub fn verify_provenance(bytes: &[u8], release: &TrustedUpdateRelease) -> UpdaterResult<()> {
    quotabar_policy::verify_provenance_bytes(bytes, release).map_err(UpdaterError::from)
}
