//! Package manifest verification, SHA-256 hashing, and path/link safety checks.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{UpdaterError, UpdaterResult};

/// Expected standalone package schema version.
pub const PACKAGE_SCHEMA_VERSION: i32 = 1;

/// Expected standalone product name.
pub const PACKAGE_PRODUCT_NAME: &str = "QuotaBar";

/// Expected Windows standalone platform key.
pub const WINDOWS_PLATFORM_KEY: &str = "windows-x64";

/// Expected pinned official Codex runtime version.
pub const EXPECTED_RUNTIME_VERSION: &str = "0.144.1";

/// Manifest stored in `package.json` inside every standalone Windows package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageManifest {
    /// Manifest schema version (`1`).
    #[serde(alias = "Schema")]
    pub schema: i32,
    /// Product name (`"QuotaBar"`).
    #[serde(alias = "Product")]
    pub product: String,
    /// Target platform (`"windows-x64"`).
    #[serde(alias = "Platform")]
    pub platform: String,
    /// Product version string.
    #[serde(alias = "Version")]
    pub version: String,
    /// Pinned bundled Codex runtime version (`"0.144.1"`).
    #[serde(rename = "runtimeVersion", alias = "RuntimeVersion")]
    pub runtime_version: String,
    /// Map of relative POSIX paths to lowercase hex SHA-256 digests.
    #[serde(alias = "Files")]
    pub files: BTreeMap<String, String>,
}

/// Computes the lowercase hex SHA-256 digest of a byte slice.
#[must_use]
pub fn sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    encode_hex_lower(&digest)
}

/// Computes the lowercase hex SHA-256 digest of a file using streaming reads.
///
/// # Errors
/// Returns [`UpdaterError`] if the file cannot be opened or read.
pub fn sha256_file(path: &Path) -> UpdaterResult<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 65_536];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(encode_hex_lower(&hasher.finalize()))
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0F)]));
    }
    out
}

/// Returns true if `path` is a symlink or (on Windows) a reparse point / junction.
///
/// # Errors
/// Returns [`UpdaterError`] if metadata cannot be queried.
pub fn is_link_or_reparse_point(path: &Path) -> UpdaterResult<bool> {
    let metadata = fs::symlink_metadata(path)?;
    Ok(metadata_is_link(&metadata))
}

fn metadata_is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        metadata.file_type().is_symlink()
            || (metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// Recursively verifies that `root` and all descendants contain no symlinks or reparse points.
///
/// # Errors
/// Returns [`UpdaterError`] if any symlink, junction, or reparse point is encountered.
pub fn reject_links(root: &Path) -> UpdaterResult<()> {
    let meta = fs::symlink_metadata(root)?;
    if metadata_is_link(&meta) {
        return Err(UpdaterError::io(
            "Linked package directory is not supported",
        ));
    }
    if !meta.is_dir() {
        return Ok(());
    }
    reject_links_children(root)
}

fn reject_links_children(dir: &Path) -> UpdaterResult<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if metadata_is_link(&meta) {
            return Err(UpdaterError::io("Linked package content is not supported"));
        }
        if meta.is_dir() {
            reject_links_children(&path)?;
        }
    }
    Ok(())
}

/// Lexically normalizes a path without hitting the filesystem, resolving `.` and `..`.
#[must_use]
pub fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    normalized.push(component);
                }
            }
            other => normalized.push(other),
        }
    }
    normalized
}

/// Resolves `path` against the current working directory and lexically normalizes it.
///
/// # Errors
/// Returns [`UpdaterError`] if the current working directory cannot be determined.
pub fn to_absolute_path(path: &Path) -> UpdaterResult<PathBuf> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    Ok(normalize_lexical(&joined))
}

/// Compares two paths using platform semantics (case-insensitive on Windows).
#[must_use]
pub fn paths_equal(left: &Path, right: &Path) -> bool {
    let l = normalize_lexical(left);
    let r = normalize_lexical(right);
    #[cfg(windows)]
    {
        l.to_string_lossy()
            .eq_ignore_ascii_case(&r.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        l == r
    }
}

/// Returns true if `candidate` is strictly inside `root`.
///
/// # Errors
/// Returns [`UpdaterError`] if either path cannot be resolved to an absolute path.
pub fn ensure_inside(root: &Path, candidate: &Path) -> UpdaterResult<()> {
    let root_abs = to_absolute_path(root)?;
    let cand_abs = to_absolute_path(candidate)?;
    if !is_strictly_inside(&cand_abs, &root_abs) {
        return Err(UpdaterError::io("Path outside managed directory"));
    }
    Ok(())
}

/// Returns true if `candidate` is strictly inside `root` (both assumed normalized/absolute).
#[must_use]
pub fn is_strictly_inside(candidate: &Path, root: &Path) -> bool {
    let root_norm = normalize_lexical(root);
    let cand_norm = normalize_lexical(candidate);
    if paths_equal(&cand_norm, &root_norm) {
        return false;
    }
    #[cfg(windows)]
    {
        let mut prefix = root_norm.to_string_lossy().to_ascii_lowercase();
        if !prefix.ends_with('\\') && !prefix.ends_with('/') {
            prefix.push('\\');
        }
        let target = cand_norm
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();
        let prefix = prefix.replace('/', "\\");
        target.starts_with(&prefix)
    }
    #[cfg(not(windows))]
    {
        cand_norm.starts_with(&root_norm)
    }
}

/// Returns true if `candidate` equals `root` or is inside `root`.
#[must_use]
pub fn is_same_or_inside(candidate: &Path, root: &Path) -> bool {
    paths_equal(candidate, root) || is_strictly_inside(candidate, root)
}

/// Validates that a bundled Codex runtime version uses strict `MAJOR.MINOR.PATCH` ASCII digits.
#[must_use]
pub fn is_valid_runtime_version(value: &str) -> bool {
    let mut parts = value.split('.');
    let (Some(major), Some(minor), Some(patch), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    [major, minor, patch]
        .into_iter()
        .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// Verifies a standalone Windows package directory against its `package.json` manifest.
///
/// # Errors
/// Returns [`UpdaterError`] on any missing required file, link, path traversal, checksum
/// mismatch, or unlisted file.
pub fn verify_package_dir(directory: &Path) -> UpdaterResult<PackageManifest> {
    reject_links(directory)?;
    let manifest_bytes = fs::read(directory.join("package.json"))
        .map_err(|err| UpdaterError::io(format!("Invalid package: {err}")))?;
    let manifest: PackageManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|err| UpdaterError::io(format!("Invalid package: {err}")))?;

    if manifest.schema != PACKAGE_SCHEMA_VERSION
        || manifest.product != PACKAGE_PRODUCT_NAME
        || manifest.platform != WINDOWS_PLATFORM_KEY
        || !is_valid_runtime_version(&manifest.runtime_version)
        || manifest.files.is_empty()
    {
        return Err(UpdaterError::io("Unsupported package manifest"));
    }

    if !manifest.files.contains_key("QuotaBar.exe")
        || !manifest.files.contains_key("runtime/codex.exe")
        || !manifest.files.contains_key("setup/QuotaBar.Setup.exe")
    {
        return Err(UpdaterError::io("Incomplete standalone package"));
    }

    for (relative, expected) in &manifest.files {
        validate_manifest_relative_path(relative)?;
        let path = directory.join(relative);
        ensure_inside(directory, &path)?;
        let actual = sha256_file(&path)?;
        if actual != *expected {
            return Err(UpdaterError::io(format!(
                "Package checksum mismatch: {relative}"
            )));
        }
    }

    let mut listed_files = Vec::new();
    collect_files_relative(directory, directory, &mut listed_files)?;
    for relative in listed_files {
        if relative != "package.json" && !manifest.files.contains_key(&relative) {
            return Err(UpdaterError::io(format!(
                "Unlisted package file: {relative}"
            )));
        }
    }

    Ok(manifest)
}

fn validate_manifest_relative_path(relative: &str) -> UpdaterResult<()> {
    if relative.contains('\\')
        || relative.starts_with('/')
        || relative
            .split('/')
            .any(|part| matches!(part, ".." | "." | ""))
    {
        return Err(UpdaterError::io("Invalid manifest path"));
    }
    Ok(())
}

/// Recursively collects all file paths under `dir` as POSIX-relative strings from `root`.
///
/// # Errors
/// Returns [`UpdaterError`] if reading directory entries fails.
pub fn collect_files_relative(root: &Path, dir: &Path, out: &mut Vec<String>) -> UpdaterResult<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            collect_files_relative(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| UpdaterError::io("Path outside managed directory"))?;
            let posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            out.push(posix);
        }
    }
    Ok(())
}
