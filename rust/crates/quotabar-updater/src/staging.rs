//! Safe ZIP extraction, disk-space enforcement, and staged update package verification.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;
use zip::ZipArchive;

use crate::error::{UpdaterError, UpdaterResult};
use crate::package::{ensure_inside, reject_links, to_absolute_path, verify_package_dir};
use crate::pe_identity::{read_managed_assembly_identity, read_native_pe_version_identity};
use crate::trusted::{TrustedUpdateRelease, verify_file_asset};
use crate::version::ProductVersion;

/// Maximum total expanded bytes permitted from a release archive (2 GiB).
pub const MAX_EXPANDED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Safety margin required in addition to `2 * expanded_bytes` (64 MiB).
pub const SPACE_MARGIN_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum permitted number of entries in an update ZIP archive.
pub const MAX_ZIP_ENTRIES: usize = 20_000;

/// Maximum permitted length of a single ZIP entry path.
pub const MAX_ZIP_ENTRY_NAME_LEN: usize = 4096;

/// Maximum permitted size of `PRODUCT-VERSION.json`.
pub const MAX_PRODUCT_IDENTITY_BYTES: u64 = 65_536;

/// Downloaded update archive and provenance paths alongside trusted release metadata.
#[derive(Debug, Clone)]
pub struct DownloadedUpdate {
    /// Verified release metadata.
    pub release: TrustedUpdateRelease,
    /// Job working directory.
    pub directory: PathBuf,
    /// Downloaded archive path.
    pub archive: PathBuf,
    /// Downloaded provenance JSON path.
    pub provenance: PathBuf,
}

/// Requires provenance metadata to declare `updateProtocol == 1`.
///
/// # Errors
/// Returns [`UpdaterError`] if JSON is invalid or `updateProtocol` is missing or not `1`.
pub fn require_update_protocol(proof_bytes: &[u8]) -> UpdaterResult<()> {
    let doc: Value = serde_json::from_slice(proof_bytes)
        .map_err(|err| UpdaterError::io(format!("Invalid update protocol: {err}")))?;
    let protocol = doc
        .get("updateProtocol")
        .and_then(Value::as_i64)
        .ok_or_else(|| UpdaterError::io("Package does not support this updater protocol"))?;
    if protocol != 1 {
        return Err(UpdaterError::io(
            "Package does not support this updater protocol",
        ));
    }
    Ok(())
}

/// Requires sufficient available disk space (`expanded * 2 + 64 MiB`) and bounds `expanded`.
///
/// # Errors
/// Returns [`UpdaterError`] when `expanded_bytes` exceeds [`MAX_EXPANDED_BYTES`] or
/// `available_bytes` is insufficient.
pub fn require_space(expanded_bytes: u64, available_bytes: u64) -> UpdaterResult<()> {
    if expanded_bytes > MAX_EXPANDED_BYTES {
        return Err(UpdaterError::io("Insufficient update space"));
    }
    let required = expanded_bytes
        .checked_mul(2)
        .and_then(|v| v.checked_add(SPACE_MARGIN_BYTES))
        .ok_or_else(|| UpdaterError::io("Insufficient update space"))?;
    if available_bytes < required {
        return Err(UpdaterError::io("Insufficient update space"));
    }
    Ok(())
}

fn validate_zip_entry(
    name: &str,
    uncompressed_size: u64,
    external_attributes: u32,
) -> UpdaterResult<()> {
    if name.len() > MAX_ZIP_ENTRY_NAME_LEN
        || name.contains('\\')
        || name.starts_with('/')
        || (external_attributes & 0x0400) != 0
        || ((external_attributes >> 16) & 0xF000) == 0xA000
    {
        return Err(UpdaterError::io("Unsafe ZIP entry"));
    }

    let trimmed = name.trim_end_matches('/');
    let parts: Vec<&str> = trimmed.split('/').collect();
    if parts.is_empty() || parts[0] != "QuotaBar" {
        return Err(UpdaterError::io("Unexpected update root"));
    }

    for part in parts {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with('.')
            || part.ends_with(' ')
            || part
                .chars()
                .any(|c| (c as u32) < 32 || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        {
            return Err(UpdaterError::io("Unsafe ZIP path"));
        }
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        if is_reserved_windows_name(&stem) {
            return Err(UpdaterError::io("Reserved ZIP name"));
        }
    }

    if name.ends_with('/') && uncompressed_size != 0 {
        return Err(UpdaterError::io("Invalid ZIP directory"));
    }
    Ok(())
}

fn is_reserved_windows_name(stem: &str) -> bool {
    if matches!(stem, "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    if stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) {
        return stem.as_bytes()[3].is_ascii_digit();
    }
    false
}

/// Safely extracts an update ZIP archive into a fresh `destination` directory.
///
/// The `available_space` callback supplies available free bytes for `destination`'s parent volume.
///
/// # Errors
/// Returns [`UpdaterError`] if `destination` already exists, the archive violates safety
/// constraints, disk space is insufficient, or extraction fails.
pub fn extract_archive<F>(
    archive_path: &Path,
    destination: &Path,
    available_space: F,
) -> UpdaterResult<PathBuf>
where
    F: FnOnce(&Path) -> UpdaterResult<u64>,
{
    if destination.exists() || fs::symlink_metadata(destination).is_ok() {
        return Err(UpdaterError::io("Staging destination exists"));
    }

    let mut file = File::open(archive_path)?;
    reject_unsafe_central_dir_attributes(&mut file)?;
    file.seek(SeekFrom::Start(0))?;
    let mut zip = ZipArchive::new(file)
        .map_err(|err| UpdaterError::io(format!("Invalid ZIP archive: {err}")))?;
    if zip.len() > MAX_ZIP_ENTRIES {
        return Err(UpdaterError::io("Too many ZIP entries"));
    }

    let mut seen_names = HashSet::with_capacity(zip.len());
    let mut expanded: u64 = 0;

    for idx in 0..zip.len() {
        let entry = zip
            .by_index_raw(idx)
            .map_err(|err| UpdaterError::io(format!("Invalid ZIP entry: {err}")))?;
        let name = entry.name().to_owned();
        let size = entry.size();
        let ext_attrs = entry.unix_mode().map_or(0, |m| m << 16);
        let raw_attrs = entry_external_attributes_from_zip(&entry, ext_attrs);
        validate_zip_entry(&name, size, raw_attrs)?;
        let key = name.trim_end_matches('/').to_ascii_lowercase();
        if !seen_names.insert(key) {
            return Err(UpdaterError::io("Duplicate ZIP path"));
        }
        if size > MAX_EXPANDED_BYTES.saturating_sub(expanded) {
            return Err(UpdaterError::io("Oversized ZIP"));
        }
        expanded += size;
    }

    let dest_abs = to_absolute_path(destination)?;
    let parent = dest_abs
        .parent()
        .ok_or_else(|| UpdaterError::io("Staging destination has no parent"))?;
    reject_links(parent)?;
    let free_bytes = available_space(parent)?;
    require_space(expanded, free_bytes)?;

    fs::create_dir_all(&dest_abs)?;
    let result = extract_entries(&mut zip, &dest_abs);
    if result.is_err() {
        let _ = fs::remove_dir_all(&dest_abs);
    }
    result?;

    reject_links(&dest_abs)?;
    Ok(dest_abs.join("QuotaBar"))
}

fn entry_external_attributes_from_zip<R: Read>(
    entry: &zip::read::ZipFile<'_, R>,
    unix_shifted: u32,
) -> u32 {
    // `zip` exposes `unix_mode()` (upper 16 bits of external attributes) and `is_symlink()`.
    let mut attrs = unix_shifted;
    if entry.is_symlink() {
        attrs |= 0xA000_0000;
    }
    attrs
}

/// Scans the ZIP central directory directly to inspect raw 32-bit `external_file_attributes`
/// regardless of `version_made_by`, rejecting Windows reparse-point bits (`0x0400`) and Unix
/// symlink bits (`0xA000` in the upper 16 bits).
fn reject_unsafe_central_dir_attributes(file: &mut File) -> UpdaterResult<()> {
    const EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
    const CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
    let len = file.seek(SeekFrom::End(0))?;
    if len < 22 {
        return Ok(());
    }
    let tail_len = len.min(65_557);
    let tail_start = len - tail_len;
    file.seek(SeekFrom::Start(tail_start))?;
    let mut tail = vec![0_u8; usize::try_from(tail_len).unwrap_or(0)];
    file.read_exact(&mut tail)?;

    let Some(eocd_pos) = tail.windows(4).rposition(|w| w == EOCD_SIG) else {
        return Ok(());
    };
    if eocd_pos + 22 > tail.len() {
        return Ok(());
    }
    let cd_size = u64::from(u32::from_le_bytes([
        tail[eocd_pos + 12],
        tail[eocd_pos + 13],
        tail[eocd_pos + 14],
        tail[eocd_pos + 15],
    ]));
    let cd_offset = u64::from(u32::from_le_bytes([
        tail[eocd_pos + 16],
        tail[eocd_pos + 17],
        tail[eocd_pos + 18],
        tail[eocd_pos + 19],
    ]));
    // ZIP64 sentinel values are handled by the ZipArchive pass; standard ZIP central directories are scanned here.
    if cd_offset == u64::from(u32::MAX)
        || cd_size == u64::from(u32::MAX)
        || cd_offset.saturating_add(cd_size) > len
    {
        return Ok(());
    }
    if cd_size > 64 * 1024 * 1024 {
        return Err(UpdaterError::io("Oversized ZIP central directory"));
    }
    file.seek(SeekFrom::Start(cd_offset))?;
    let mut cd = vec![0_u8; usize::try_from(cd_size).unwrap_or(0)];
    file.read_exact(&mut cd)?;

    let mut pos = 0_usize;
    while pos + 46 <= cd.len() {
        if cd[pos..pos + 4] != CD_SIG {
            break;
        }
        let name_len = usize::from(u16::from_le_bytes([cd[pos + 28], cd[pos + 29]]));
        let extra_len = usize::from(u16::from_le_bytes([cd[pos + 30], cd[pos + 31]]));
        let comment_len = usize::from(u16::from_le_bytes([cd[pos + 32], cd[pos + 33]]));
        let ext_attrs =
            u32::from_le_bytes([cd[pos + 38], cd[pos + 39], cd[pos + 40], cd[pos + 41]]);
        if (ext_attrs & 0x0400) != 0 || ((ext_attrs >> 16) & 0xF000) == 0xA000 {
            return Err(UpdaterError::io("Unsafe ZIP entry"));
        }
        pos = pos
            .saturating_add(46)
            .saturating_add(name_len)
            .saturating_add(extra_len)
            .saturating_add(comment_len);
    }
    Ok(())
}

fn extract_entries(zip: &mut ZipArchive<File>, dest_abs: &Path) -> UpdaterResult<()> {
    let mut buffer = vec![0_u8; 65_536];
    for idx in 0..zip.len() {
        let mut entry = zip
            .by_index(idx)
            .map_err(|err| UpdaterError::io(format!("Invalid ZIP entry: {err}")))?;
        let name = entry.name().to_owned();
        let expected_size = entry.size();
        let out_path = dest_abs.join(&name);
        ensure_inside(dest_abs, &out_path)?;

        if name.ends_with('/') {
            fs::create_dir_all(&out_path)?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out_path)?;
        let mut written: u64 = 0;
        loop {
            let count = entry.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            written = written
                .checked_add(u64::try_from(count).unwrap_or(u64::MAX))
                .ok_or_else(|| UpdaterError::io("Invalid expanded entry"))?;
            if written > expected_size {
                return Err(UpdaterError::io("Invalid expanded entry"));
            }
            out_file.write_all(&buffer[..count])?;
        }
        if written != expected_size {
            return Err(UpdaterError::io("Incomplete ZIP entry"));
        }
    }
    Ok(())
}

/// Extracts and fully verifies an update package, including provenance, manifest, and
/// `PRODUCT-VERSION.json` + managed `QuotaBar.dll` assembly identity when present or beta.
///
/// # Errors
/// Returns [`UpdaterError`] if any protocol, extraction, manifest, provenance, or identity check fails.
pub fn verify_package<F>(
    download: &DownloadedUpdate,
    destination: &Path,
    available_space: F,
) -> UpdaterResult<PathBuf>
where
    F: FnOnce(&Path) -> UpdaterResult<u64>,
{
    let proof_bytes = fs::read(&download.provenance)?;
    require_update_protocol(&proof_bytes)?;
    let package = extract_archive(&download.archive, destination, available_space)?;
    let manifest = verify_package_dir(&package)?;
    let staged_proof = fs::read(package.join("PROVENANCE.json"))?;
    if manifest.version != download.release.version || staged_proof != proof_bytes {
        return Err(UpdaterError::io(
            "Staged package version or provenance mismatch",
        ));
    }

    let version = ProductVersion::parse(&download.release.version)?;
    let identity_path = package.join("PRODUCT-VERSION.json");
    if version.is_beta() || identity_path.exists() {
        let meta = fs::metadata(&identity_path)
            .map_err(|err| UpdaterError::io(format!("Invalid product identity: {err}")))?;
        if meta.len() > MAX_PRODUCT_IDENTITY_BYTES {
            return Err(UpdaterError::io("Oversized product identity"));
        }
        let identity_bytes = fs::read(&identity_path)
            .map_err(|err| UpdaterError::io(format!("Invalid product identity: {err}")))?;
        let identity: Value = serde_json::from_slice(&identity_bytes)
            .map_err(|err| UpdaterError::io(format!("Invalid product identity: {err}")))?;
        let id_ver = identity
            .get("version")
            .and_then(Value::as_str)
            .ok_or_else(|| UpdaterError::io("Invalid product identity"))?;
        let id_num = identity
            .get("numericVersion")
            .and_then(Value::as_str)
            .ok_or_else(|| UpdaterError::io("Invalid product identity"))?;
        if id_ver != download.release.version || id_num != version.numeric_version() {
            return Err(UpdaterError::io("Product identity mismatch"));
        }
        if manifest.files.contains_key("QuotaBar.dll") {
            let assembly = read_managed_assembly_identity(&package.join("QuotaBar.dll"))?;
            if assembly.name != "QuotaBar"
                || assembly.numeric_version() != version.numeric_version()
            {
                return Err(UpdaterError::io("Managed application version mismatch"));
            }
            if is_pe_binary(&package.join("QuotaBar.exe"))? {
                let native = read_native_pe_version_identity(&package.join("QuotaBar.exe"))?;
                if native.product_name != "QuotaBar"
                    || native.numeric_version() != version.numeric_version()
                {
                    return Err(UpdaterError::io("Native application version mismatch"));
                }
            }
        } else {
            let native = read_native_pe_version_identity(&package.join("QuotaBar.exe"))?;
            if native.product_name != "QuotaBar"
                || native.numeric_version() != version.numeric_version()
            {
                return Err(UpdaterError::io("Native application version mismatch"));
            }
        }
    }

    Ok(package)
}

fn is_pe_binary(path: &Path) -> UpdaterResult<bool> {
    let mut file = File::open(path)?;
    let mut magic = [0_u8; 2];
    let read = file.read(&mut magic)?;
    Ok(read == 2 && &magic == b"MZ")
}

/// Re-verifies the downloaded archive & provenance, checks the staged directory, extracts a fresh
/// trusted copy into `verification_directory`, and verifies that `package.json` matches byte-for-byte.
///
/// # Errors
/// Returns [`UpdaterError`] if either archive or staged payload fails integrity checks or diverges.
pub fn verify_staged<F>(
    download: &DownloadedUpdate,
    staged: &Path,
    verification_directory: &Path,
    available_space: F,
) -> UpdaterResult<PathBuf>
where
    F: FnOnce(&Path) -> UpdaterResult<u64>,
{
    verify_file_asset(&download.archive, &download.release.package)?;
    verify_file_asset(&download.provenance, &download.release.provenance)?;
    verify_package_dir(staged)?;
    let trusted = verify_package(download, verification_directory, available_space)?;
    let staged_manifest = fs::read(staged.join("package.json"))?;
    let trusted_manifest = fs::read(trusted.join("package.json"))?;
    if staged_manifest != trusted_manifest {
        return Err(UpdaterError::io(
            "Prepared payload differs from trusted archive",
        ));
    }
    Ok(trusted)
}
