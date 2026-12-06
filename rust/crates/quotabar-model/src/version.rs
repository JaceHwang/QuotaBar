//! Product version parsing, official links, and provenance-backed product identity.

use std::cmp::Ordering;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Official product links shared by macOS and Windows interfaces.
pub mod product_links {
    /// Official `QuotaBar` product website URL.
    pub const OFFICIAL_WEBSITE: &str = "https://jacehwang.github.io/QuotaBar/";

    /// Display host/path label for the official website link.
    pub const OFFICIAL_WEBSITE_DISPLAY: &str = "jacehwang.github.io/QuotaBar";

    /// Official GitHub repository URL.
    pub const REPOSITORY: &str = "https://github.com/JaceHwang/QuotaBar";

    /// Display host/path label for the GitHub repository link.
    pub const REPOSITORY_DISPLAY: &str = "github.com/JaceHwang/QuotaBar";

    /// Official GitHub Issues URL.
    pub const ISSUES: &str = "https://github.com/JaceHwang/QuotaBar/issues";

    /// Official GitHub repository slug (`owner/name`).
    pub const REPOSITORY_SLUG: &str = "JaceHwang/QuotaBar";

    /// Official `updates.json` feed endpoint.
    pub const UPDATE_FEED_ENDPOINT: &str = "https://jacehwang.github.io/QuotaBar/updates.json";

    /// Tibo's X profile link displayed in the quota detail card.
    pub const TIBO_PROFILE_URL: &str = "https://x.com/thsottiaux";
}

/// Error returned when parsing a product version or resolving product identity fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductVersionError {
    message: &'static str,
}

impl ProductVersionError {
    const fn new(message: &'static str) -> Self {
        Self { message }
    }
}

impl fmt::Display for ProductVersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message)
    }
}

impl std::error::Error for ProductVersionError {}

/// Restricted version identity for stable (`X.Y.Z`) and beta (`X.Y.Z-beta.N`) product releases.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProductVersion {
    /// Major version component (`0..=65534`).
    pub major: u16,
    /// Minor version component (`0..=65534`).
    pub minor: u16,
    /// Patch version component (`0..=65534`).
    pub patch: u16,
    /// Optional positive beta number (`1..=i32::MAX`).
    pub beta: Option<u32>,
}

impl ProductVersion {
    /// Maximum numeric component allowed for Windows version fields.
    const MAX_NUMERIC_PART: u32 = 65_534;
    /// Maximum beta number allowed (`i32::MAX`).
    const MAX_BETA_PART: u32 = 2_147_483_647;

    /// Returns true if this version is a beta prerelease.
    #[must_use]
    pub const fn is_beta(&self) -> bool {
        self.beta.is_some()
    }

    /// Returns the `major.minor.patch` numeric version string.
    #[must_use]
    pub fn numeric_version(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }

    /// Parses a restricted product version (`X.Y.Z` or `X.Y.Z-beta.N`).
    ///
    /// # Errors
    /// Returns [`ProductVersionError`] when `value` violates syntax or range constraints.
    pub fn parse(value: &str) -> Result<Self, ProductVersionError> {
        if value.is_empty() || value.len() > 128 {
            return Err(ProductVersionError::new("Invalid product version"));
        }
        let (numeric, beta) = match value.split_once("-beta.") {
            Some((left, right)) => {
                if !is_positive_canonical_uint(right) {
                    return Err(ProductVersionError::new("Invalid product version"));
                }
                let parsed = parse_bounded_u32(right, Self::MAX_BETA_PART)?;
                (left, Some(parsed))
            }
            None => (value, None),
        };
        let mut parts = numeric.split('.');
        let major = parse_component(parts.next())?;
        let minor = parse_component(parts.next())?;
        let patch = parse_component(parts.next())?;
        if parts.next().is_some() {
            return Err(ProductVersionError::new("Invalid product version"));
        }
        Ok(Self {
            major,
            minor,
            patch,
            beta,
        })
    }
}

impl fmt::Display for ProductVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.beta {
            Some(beta) => write!(
                f,
                "{}.{}.{}-beta.{beta}",
                self.major, self.minor, self.patch
            ),
            None => write!(f, "{}.{}.{}", self.major, self.minor, self.patch),
        }
    }
}

impl Ord for ProductVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.patch.cmp(&other.patch))
            .then_with(|| match (self.beta, other.beta) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(left), Some(right)) => left.cmp(&right),
            })
    }
}

impl PartialOrd for ProductVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn is_canonical_uint(text: &str) -> bool {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    text == "0" || !text.starts_with('0')
}

fn is_positive_canonical_uint(text: &str) -> bool {
    is_canonical_uint(text) && text != "0"
}

fn parse_bounded_u32(text: &str, max: u32) -> Result<u32, ProductVersionError> {
    let value = text
        .parse::<u32>()
        .map_err(|_| ProductVersionError::new("Invalid product version"))?;
    if value > max {
        return Err(ProductVersionError::new("Invalid product version"));
    }
    Ok(value)
}

fn parse_component(part: Option<&str>) -> Result<u16, ProductVersionError> {
    let text = part.ok_or_else(|| ProductVersionError::new("Invalid product version"))?;
    if !is_canonical_uint(text) {
        return Err(ProductVersionError::new("Invalid product version"));
    }
    let value = parse_bounded_u32(text, ProductVersion::MAX_NUMERIC_PART)?;
    u16::try_from(value).map_err(|_| ProductVersionError::new("Invalid product version"))
}

/// Returns true if `value` is exactly `len` lowercase hexadecimal ASCII characters.
#[must_use]
pub fn is_lowercase_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Returns true if `value` is a valid GUID in `N` (32 hex) or `D` (`8-4-4-4-12`) form.
#[must_use]
pub fn is_valid_guid(value: &str) -> bool {
    let trimmed = if (value.starts_with('{') && value.ends_with('}'))
        || (value.starts_with('(') && value.ends_with(')'))
    {
        &value[1..value.len() - 1]
    } else {
        value
    };
    if trimmed.len() == 32 {
        return trimmed.bytes().all(|b| b.is_ascii_hexdigit());
    }
    if trimmed.len() == 36 {
        let bytes = trimmed.as_bytes();
        for (idx, &b) in bytes.iter().enumerate() {
            let is_dash = matches!(idx, 8 | 13 | 18 | 23);
            if is_dash {
                if b != b'-' {
                    return false;
                }
            } else if !b.is_ascii_hexdigit() {
                return false;
            }
        }
        return true;
    }
    false
}

/// Resolved product identity validated against release or development provenance metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductIdentity {
    /// Full version string (e.g. `1.7.0` or `1.7.1-beta.2`).
    pub version: String,
    /// True when resolved from a local development candidate provenance file.
    pub development: bool,
}

#[derive(Deserialize)]
struct ProvenanceProof {
    kind: String,
    version: Option<String>,
    #[serde(rename = "releaseTag")]
    release_tag: Option<String>,
    #[serde(rename = "workingTreeDirty")]
    working_tree_dirty: Option<bool>,
    #[serde(rename = "sourceCommit")]
    source_commit: Option<String>,
}

impl ProductIdentity {
    /// Maximum allowed provenance metadata size (1 MiB).
    pub const MAX_PROVENANCE_BYTES: usize = 1_048_576;

    /// Resolves and validates product identity from bundle/assembly numeric version,
    /// optional full version, and raw provenance JSON bytes.
    ///
    /// # Errors
    /// Returns [`ProductVersionError`] if provenance is oversized, malformed, or inconsistent.
    pub fn resolve(
        numeric: &str,
        full: Option<&str>,
        provenance: &[u8],
    ) -> Result<Self, ProductVersionError> {
        if provenance.len() > Self::MAX_PROVENANCE_BYTES {
            return Err(ProductVersionError::new("Oversized provenance"));
        }
        let base = ProductVersion::parse(numeric)?;
        if base.is_beta() {
            return Err(ProductVersionError::new("Numeric version cannot be beta"));
        }
        let proof: ProvenanceProof = serde_json::from_slice(provenance)
            .map_err(|_| ProductVersionError::new("Invalid provenance JSON"))?;
        let version = full.unwrap_or(numeric);
        let parsed = ProductVersion::parse(version)?;
        if parsed.numeric_version() != numeric {
            return Err(ProductVersionError::new("Version numeric mismatch"));
        }

        match proof.kind.as_str() {
            "release" => {
                let commit = proof
                    .source_commit
                    .as_deref()
                    .ok_or_else(|| ProductVersionError::new("Missing source commit"))?;
                if proof.working_tree_dirty != Some(false)
                    || proof.version.as_deref() != Some(version)
                    || proof.release_tag.as_deref() != Some(&format!("v{version}"))
                    || !is_lowercase_hex(commit, 40)
                    || (full.is_none() && parsed.is_beta())
                {
                    return Err(ProductVersionError::new("Invalid release provenance"));
                }
                Ok(Self {
                    version: version.to_owned(),
                    development: false,
                })
            }
            "local-development-candidate" => {
                if proof.release_tag.is_some()
                    || (full.is_none() && proof.version.is_none())
                    || (proof.version.is_some() && proof.version.as_deref() != Some(version))
                    || (parsed.is_beta()
                        && !(full.is_some() && proof.version.as_deref() == Some(version)))
                {
                    return Err(ProductVersionError::new("Invalid development provenance"));
                }
                Ok(Self {
                    version: version.to_owned(),
                    development: true,
                })
            }
            _ => Err(ProductVersionError::new("Unknown provenance kind")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ProductIdentity, ProductVersion, product_links};

    #[test]
    fn official_links_match_contract() {
        assert_eq!(
            product_links::OFFICIAL_WEBSITE,
            "https://jacehwang.github.io/QuotaBar/"
        );
        assert_eq!(
            product_links::OFFICIAL_WEBSITE_DISPLAY,
            "jacehwang.github.io/QuotaBar"
        );
        assert_eq!(
            product_links::REPOSITORY,
            "https://github.com/JaceHwang/QuotaBar"
        );
        assert_eq!(
            product_links::ISSUES,
            "https://github.com/JaceHwang/QuotaBar/issues"
        );
    }

    #[test]
    fn product_version_orders_beta_before_stable() {
        let beta1 = ProductVersion::parse("1.7.1-beta.1").ok();
        let beta2 = ProductVersion::parse("1.7.1-beta.2").ok();
        let stable = ProductVersion::parse("1.7.1").ok();
        assert!(beta1 < beta2);
        assert!(beta2 < stable);
        assert!(ProductVersion::parse("1.7.1-beta.0").is_err());
        assert!(ProductVersion::parse("01.7.1").is_err());
    }

    #[test]
    fn product_identity_resolves_release_and_dev_provenance() {
        let release = br#"{"kind":"release","version":"1.7.0","releaseTag":"v1.7.0","workingTreeDirty":false,"sourceCommit":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#;
        let id = ProductIdentity::resolve("1.7.0", Some("1.7.0"), release);
        assert_eq!(
            id.ok(),
            Some(ProductIdentity {
                version: "1.7.0".to_owned(),
                development: false,
            })
        );

        let dev = br#"{"kind":"local-development-candidate","version":"1.7.1-beta.2"}"#;
        let dev_id = ProductIdentity::resolve("1.7.1", Some("1.7.1-beta.2"), dev);
        assert_eq!(
            dev_id.ok(),
            Some(ProductIdentity {
                version: "1.7.1-beta.2".to_owned(),
                development: true,
            })
        );
    }
}
