//! Pure trusted GitHub release metadata, redirect host, and provenance JSON verification.

use std::collections::BTreeSet;
use std::fmt;

use quotabar_model::{ProductVersion, is_lowercase_hex, product_links};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum permitted download size for a release archive (512 MiB).
pub const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

/// Maximum permitted download size for release provenance metadata (1 MiB).
pub const MAX_PROVENANCE_BYTES: u64 = 1024 * 1024;

/// Maximum permitted release JSON response size (2 MiB).
pub const MAX_RELEASE_JSON_BYTES: usize = 2 * 1024 * 1024;

/// Maximum permitted git tag ref JSON response size (1 MiB).
pub const MAX_TAG_JSON_BYTES: usize = 1024 * 1024;

/// Error returned when release or provenance metadata fails security policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedReleaseError {
    message: &'static str,
}

impl TrustedReleaseError {
    const fn new(message: &'static str) -> Self {
        Self { message }
    }
}

impl fmt::Display for TrustedReleaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message)
    }
}

impl std::error::Error for TrustedReleaseError {}

/// Verified release asset descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateAsset {
    /// Asset filename.
    #[serde(alias = "Name")]
    pub name: String,
    /// Verified HTTPS download URL.
    #[serde(alias = "Url")]
    pub url: String,
    /// Exact expected byte size.
    #[serde(alias = "Size")]
    pub size: u64,
    /// Lowercase 64-char hex SHA-256 digest.
    #[serde(alias = "Sha256")]
    pub sha256: String,
}

/// Verified release identity and required assets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedUpdateRelease {
    /// Target product version (without leading `v`).
    #[serde(alias = "Version")]
    pub version: String,
    /// Target platform key (`"windows-x64"` or `"macos-arm64"`).
    #[serde(alias = "Platform")]
    pub platform: String,
    /// Lowercase 40-char git commit SHA resolved from the tag ref.
    #[serde(rename = "sourceCommit", alias = "SourceCommit")]
    pub source_commit: String,
    /// Verified package archive asset.
    #[serde(alias = "Package")]
    pub package: UpdateAsset,
    /// Verified provenance JSON asset.
    #[serde(alias = "Provenance")]
    pub provenance: UpdateAsset,
}

impl TrustedUpdateRelease {
    /// Parses and validates GitHub Release and Git Tag Ref JSON payloads against security policy.
    ///
    /// # Errors
    /// Returns [`TrustedReleaseError`] when version, repository URL, tag commit, channel policy,
    /// or asset metadata fails verification.
    pub fn parse(
        release_json: &str,
        tag_json: &str,
        version: &str,
        platform: &str,
        current_version: &str,
        allow_beta: bool,
    ) -> Result<Self, TrustedReleaseError> {
        let target = ProductVersion::parse(version)
            .map_err(|_| TrustedReleaseError::new("Invalid update version"))?;
        let current = ProductVersion::parse(current_version)
            .map_err(|_| TrustedReleaseError::new("Invalid update version"))?;
        if release_json.len() > MAX_RELEASE_JSON_BYTES
            || tag_json.len() > MAX_TAG_JSON_BYTES
            || (target.is_beta() && !allow_beta)
            || current >= target
        {
            return Err(TrustedReleaseError::new("Invalid update version"));
        }

        let release: Value = serde_json::from_str(release_json)
            .map_err(|_| TrustedReleaseError::new("Invalid release metadata"))?;
        let tag: Value = serde_json::from_str(tag_json)
            .map_err(|_| TrustedReleaseError::new("Invalid release metadata"))?;

        let obj = tag
            .get("object")
            .ok_or_else(|| TrustedReleaseError::new("Invalid release metadata"))?;
        let commit = obj
            .get("sha")
            .and_then(Value::as_str)
            .ok_or_else(|| TrustedReleaseError::new("Invalid release metadata"))?;
        let obj_type = obj
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| TrustedReleaseError::new("Invalid release metadata"))?;

        let expected_tag = format!("v{version}");
        let expected_html = format!(
            "https://github.com/{}/releases/tag/v{version}",
            product_links::REPOSITORY_SLUG
        );
        let tag_name = release
            .get("tag_name")
            .and_then(Value::as_str)
            .ok_or_else(|| TrustedReleaseError::new("Invalid release metadata"))?;
        let draft = release
            .get("draft")
            .and_then(Value::as_bool)
            .ok_or_else(|| TrustedReleaseError::new("Invalid release metadata"))?;
        let prerelease = release
            .get("prerelease")
            .and_then(Value::as_bool)
            .ok_or_else(|| TrustedReleaseError::new("Invalid release metadata"))?;
        let html_url = release
            .get("html_url")
            .and_then(Value::as_str)
            .ok_or_else(|| TrustedReleaseError::new("Invalid release metadata"))?;

        if tag_name != expected_tag
            || draft
            || prerelease != target.is_beta()
            || html_url != expected_html
            || obj_type != "commit"
            || !is_lowercase_hex(commit, 40)
        {
            return Err(TrustedReleaseError::new("Untrusted release"));
        }

        let assets = release
            .get("assets")
            .and_then(Value::as_array)
            .ok_or_else(|| TrustedReleaseError::new("Invalid release metadata"))?;
        if assets.len() > 1_000 {
            return Err(TrustedReleaseError::new("Duplicate release asset"));
        }
        let mut seen = BTreeSet::new();
        for asset in assets {
            let name = asset
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| TrustedReleaseError::new("Invalid release metadata"))?;
            if !seen.insert(name.to_ascii_lowercase()) {
                return Err(TrustedReleaseError::new("Duplicate release asset"));
            }
        }

        let (package_name, proof_name) = match platform {
            "macos-arm64" => (
                format!("codex-quota-v{version}-macos-arm64.dmg"),
                "CODEX-QUOTA-PROVENANCE.json",
            ),
            "windows-x64" => (
                format!("QuotaBar-{version}-windows-x64.zip"),
                "QUOTABAR-WINDOWS-PROVENANCE.json",
            ),
            _ => return Err(TrustedReleaseError::new("Unsupported platform")),
        };

        let package = select_asset(assets, version, &package_name, MAX_DOWNLOAD_BYTES)?;
        let provenance = select_asset(assets, version, proof_name, MAX_PROVENANCE_BYTES)?;

        Ok(Self {
            version: version.to_owned(),
            platform: platform.to_owned(),
            source_commit: commit.to_owned(),
            package,
            provenance,
        })
    }
}

fn select_asset(
    assets: &[Value],
    version: &str,
    expected_name: &str,
    limit: u64,
) -> Result<UpdateAsset, TrustedReleaseError> {
    let mut matched = assets
        .iter()
        .filter(|a| a.get("name").and_then(Value::as_str) == Some(expected_name));
    let asset = matched
        .next()
        .ok_or_else(|| TrustedReleaseError::new("Missing release asset"))?;
    if matched.next().is_some() {
        return Err(TrustedReleaseError::new("Duplicate release asset"));
    }

    let state = asset
        .get("state")
        .and_then(Value::as_str)
        .ok_or_else(|| TrustedReleaseError::new("Untrusted asset"))?;
    let size = asset
        .get("size")
        .and_then(Value::as_u64)
        .ok_or_else(|| TrustedReleaseError::new("Untrusted asset"))?;
    let digest = asset
        .get("digest")
        .and_then(Value::as_str)
        .ok_or_else(|| TrustedReleaseError::new("Untrusted asset"))?;
    let url = asset
        .get("browser_download_url")
        .and_then(Value::as_str)
        .ok_or_else(|| TrustedReleaseError::new("Untrusted asset"))?;

    let sha256 = digest
        .strip_prefix("sha256:")
        .ok_or_else(|| TrustedReleaseError::new("Untrusted asset"))?;
    let expected_url = format!(
        "https://github.com/{}/releases/download/v{version}/{expected_name}",
        product_links::REPOSITORY_SLUG
    );

    if state != "uploaded"
        || size == 0
        || size > limit
        || !is_lowercase_hex(sha256, 64)
        || url != expected_url
    {
        return Err(TrustedReleaseError::new("Untrusted asset"));
    }

    Ok(UpdateAsset {
        name: expected_name.to_owned(),
        url: url.to_owned(),
        size,
        sha256: sha256.to_owned(),
    })
}

/// Validates whether a download redirect URL targets an allowed GitHub release CDN host.
#[must_use]
pub fn allowed_download_redirect(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if rest.contains('#') {
        return false;
    }
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = match authority.split_once(':') {
        Some((h, "443")) => h,
        Some(_) => return false,
        None => authority,
    };
    matches!(
        host,
        "github.com" | "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
    )
}

/// Verifies provenance JSON bytes match the trusted release commit, version, and tag.
///
/// # Errors
/// Returns [`TrustedReleaseError`] if provenance JSON is oversized, malformed, dirty, or mismatched.
pub fn verify_provenance_bytes(
    bytes: &[u8],
    release: &TrustedUpdateRelease,
) -> Result<(), TrustedReleaseError> {
    if bytes.len() > usize::try_from(MAX_PROVENANCE_BYTES).unwrap_or(1_048_576) {
        return Err(TrustedReleaseError::new("Oversized provenance"));
    }
    let doc: Value = serde_json::from_slice(bytes)
        .map_err(|_| TrustedReleaseError::new("Invalid provenance"))?;
    let kind = doc
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| TrustedReleaseError::new("Invalid provenance"))?;
    let dirty = doc
        .get("workingTreeDirty")
        .and_then(Value::as_bool)
        .ok_or_else(|| TrustedReleaseError::new("Invalid provenance"))?;
    let version = doc
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| TrustedReleaseError::new("Invalid provenance"))?;
    let release_tag = doc
        .get("releaseTag")
        .and_then(Value::as_str)
        .ok_or_else(|| TrustedReleaseError::new("Invalid provenance"))?;
    let source_commit = doc
        .get("sourceCommit")
        .and_then(Value::as_str)
        .ok_or_else(|| TrustedReleaseError::new("Invalid provenance"))?;

    if kind != "release"
        || dirty
        || version != release.version
        || release_tag != format!("v{}", release.version)
        || source_commit != release.source_commit
    {
        return Err(TrustedReleaseError::new("Update source mismatch"));
    }
    Ok(())
}
