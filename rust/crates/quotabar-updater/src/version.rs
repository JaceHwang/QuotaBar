//! Product version parsing, hex/GUID validation, and RFC 3339 UTC timestamps.

use std::cmp::Ordering;
use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{UpdaterError, UpdaterResult};

/// Restricted version identity for stable and beta product updates.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// Returns [`UpdaterError`] when `value` violates syntax or range constraints.
    pub fn parse(value: &str) -> UpdaterResult<Self> {
        if value.is_empty() || value.len() > 128 {
            return Err(UpdaterError::format("Invalid product version"));
        }
        let (numeric, beta) = match value.split_once("-beta.") {
            Some((left, right)) => {
                if !is_positive_canonical_uint(right) {
                    return Err(UpdaterError::format("Invalid product version"));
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
            return Err(UpdaterError::format("Invalid product version"));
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

fn parse_bounded_u32(text: &str, max: u32) -> UpdaterResult<u32> {
    let value = text
        .parse::<u32>()
        .map_err(|_| UpdaterError::format("Invalid product version"))?;
    if value > max {
        return Err(UpdaterError::format("Invalid product version"));
    }
    Ok(value)
}

fn parse_component(part: Option<&str>) -> UpdaterResult<u16> {
    let text = part.ok_or_else(|| UpdaterError::format("Invalid product version"))?;
    if !is_canonical_uint(text) {
        return Err(UpdaterError::format("Invalid product version"));
    }
    let value = parse_bounded_u32(text, ProductVersion::MAX_NUMERIC_PART)?;
    u16::try_from(value).map_err(|_| UpdaterError::format("Invalid product version"))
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
    let trimmed = if value.starts_with('{') && value.ends_with('}')
        || value.starts_with('(') && value.ends_with(')')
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

/// Generates a unique 32-character lowercase hex identifier for staging/backup paths.
#[must_use]
pub fn new_unique_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u128, |d| d.as_nanos());
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u128(nanos);
    h1.write_u64(seq);
    h1.write_u32(std::process::id());
    let part1 = h1.finish();

    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(part1);
    h2.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let part2 = h2.finish();

    format!("{part1:016x}{part2:016x}")
}

/// UTC instant represented as whole seconds and sub-second nanoseconds since Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct UtcTimestamp {
    /// Whole seconds since `1970-01-01T00:00:00Z`.
    pub secs: i64,
    /// Nanoseconds within the second (`0..1_000_000_000`).
    pub nanos: u32,
}

impl UtcTimestamp {
    /// Returns the current system UTC timestamp.
    #[must_use]
    pub fn now() -> Self {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(duration) => Self {
                secs: i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
                nanos: duration.subsec_nanos(),
            },
            Err(err) => {
                let d = err.duration();
                let secs = i64::try_from(d.as_secs()).unwrap_or(0);
                if d.subsec_nanos() == 0 {
                    Self {
                        secs: -secs,
                        nanos: 0,
                    }
                } else {
                    Self {
                        secs: -secs - 1,
                        nanos: 1_000_000_000 - d.subsec_nanos(),
                    }
                }
            }
        }
    }

    /// Creates a timestamp from whole Unix epoch seconds.
    #[must_use]
    pub const fn from_secs(secs: i64) -> Self {
        Self { secs, nanos: 0 }
    }

    /// Returns the signed difference `self - other` in nanoseconds (saturating).
    #[must_use]
    pub fn diff_nanos(self, other: Self) -> i128 {
        let s = i128::from(self.secs) - i128::from(other.secs);
        let n = i128::from(self.nanos) - i128::from(other.nanos);
        s.saturating_mul(1_000_000_000).saturating_add(n)
    }

    /// Parses an ISO 8601 / RFC 3339 timestamp with `Z` or `±HH:MM` offset.
    ///
    /// # Errors
    /// Returns [`UpdaterError`] when `input` is malformed or has an invalid calendar date/time.
    pub fn parse_rfc3339(input: &str) -> UpdaterResult<Self> {
        let bytes = input.as_bytes();
        if bytes.len() < 20
            || bytes[4] != b'-'
            || bytes[7] != b'-'
            || !matches!(bytes[10], b'T' | b't')
            || bytes[13] != b':'
            || bytes[16] != b':'
        {
            return Err(UpdaterError::format("Invalid RFC3339 timestamp"));
        }
        let year = parse_digits_i64(&input[0..4])?;
        let month = parse_digits_u32(&input[5..7])?;
        let day = parse_digits_u32(&input[8..10])?;
        let hour = parse_digits_u32(&input[11..13])?;
        let minute = parse_digits_u32(&input[14..16])?;
        let second = parse_digits_u32(&input[17..19])?;

        if !(1..=12).contains(&month)
            || day == 0
            || day > days_in_month(year, month)
            || hour > 23
            || minute > 59
            || second > 59
        {
            return Err(UpdaterError::format("Invalid RFC3339 date or time"));
        }

        let mut rest = &input[19..];
        let mut nanos = 0_u32;
        if let Some(after_dot) = rest.strip_prefix('.') {
            let frac_len = after_dot.bytes().take_while(u8::is_ascii_digit).count();
            if frac_len == 0 {
                return Err(UpdaterError::format("Invalid RFC3339 fractional seconds"));
            }
            let frac_str = &after_dot[..frac_len];
            let mut scale = 100_000_000_u32;
            for b in frac_str.bytes().take(9) {
                nanos += u32::from(b - b'0') * scale;
                scale /= 10;
            }
            rest = &after_dot[frac_len..];
        }

        let offset_secs: i64 = if rest == "Z" || rest == "z" {
            0
        } else if rest.len() == 6
            && matches!(rest.as_bytes()[0], b'+' | b'-')
            && rest.as_bytes()[3] == b':'
        {
            let sign = if rest.as_bytes()[0] == b'+' {
                1_i64
            } else {
                -1_i64
            };
            let off_h = parse_digits_u32(&rest[1..3])?;
            let off_m = parse_digits_u32(&rest[4..6])?;
            if off_h > 23 || off_m > 59 {
                return Err(UpdaterError::format("Invalid RFC3339 timezone offset"));
            }
            sign * (i64::from(off_h) * 3600 + i64::from(off_m) * 60)
        } else {
            return Err(UpdaterError::format("Invalid RFC3339 timezone"));
        };

        let days = days_from_civil(year, month, day);
        let secs = days
            .checked_mul(86_400)
            .and_then(|d| {
                d.checked_add(i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second))
            })
            .and_then(|s| s.checked_sub(offset_secs))
            .ok_or_else(|| UpdaterError::format("Timestamp out of range"))?;

        Ok(Self { secs, nanos })
    }

    /// Formats this timestamp as an RFC 3339 UTC string (`YYYY-MM-DDTHH:MM:SSZ`).
    #[must_use]
    pub fn to_rfc3339(self) -> String {
        let days = self.secs.div_euclid(86_400);
        let rem = self.secs.rem_euclid(86_400);
        let hour = rem / 3600;
        let minute = (rem % 3600) / 60;
        let second = rem % 60;
        let (year, month, day) = civil_from_days(days);
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
    }
}

fn parse_digits_u32(slice: &str) -> UpdaterResult<u32> {
    if !slice.bytes().all(|b| b.is_ascii_digit()) {
        return Err(UpdaterError::format("Invalid RFC3339 digits"));
    }
    slice
        .parse::<u32>()
        .map_err(|_| UpdaterError::format("Invalid RFC3339 digits"))
}

fn parse_digits_i64(slice: &str) -> UpdaterResult<i64> {
    if !slice.bytes().all(|b| b.is_ascii_digit()) {
        return Err(UpdaterError::format("Invalid RFC3339 year"));
    }
    slice
        .parse::<i64>()
        .map_err(|_| UpdaterError::format("Invalid RFC3339 year"))
}

const fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

const fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Howard Hinnant's civil-to-days algorithm relative to 1970-01-01.
const fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let m = month as i64;
    let d = day as i64;
    let y = if m <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Howard Hinnant's days-to-civil algorithm relative to 1970-01-01.
const fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (year, m as u32, d as u32)
}
