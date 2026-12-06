//! Deterministic UTC timestamps, civil calendar math, and cross-platform serde helpers.
//!
//! Zero I/O: callers supply timestamps explicitly rather than reading system clocks.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Seconds between Unix epoch (`1970-01-01T00:00:00Z`) and Apple Reference Date (`2001-01-01T00:00:00Z`).
pub const APPLE_REFERENCE_EPOCH_SECS: i64 = 978_307_200;

/// Maximum valid millisecond timestamp accepted by `MessageCenter` (`9999-12-31T23:59:59.999Z`).
pub const MAX_VALID_TIMESTAMP_MILLIS: i64 = 253_402_300_799_999;

/// Fixed UTC offset in seconds (e.g. `+28_800` for `UTC+08:00`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TimeZoneOffset {
    offset_secs: i32,
}

impl TimeZoneOffset {
    /// Coordinated Universal Time (`UTC+00:00`).
    pub const UTC: Self = Self { offset_secs: 0 };

    /// Creates a fixed timezone offset in seconds east of UTC.
    #[must_use]
    pub const fn from_offset_secs(offset_secs: i32) -> Self {
        Self { offset_secs }
    }

    /// Creates a fixed timezone offset from whole hours east of UTC.
    #[must_use]
    pub const fn from_hours(hours: i32) -> Self {
        Self {
            offset_secs: hours * 3_600,
        }
    }

    /// Returns the offset in seconds east of UTC.
    #[must_use]
    pub const fn offset_secs(self) -> i32 {
        self.offset_secs
    }
}

/// Calendar date and time components in a specific timezone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CivilDateTime {
    /// Proleptic Gregorian year.
    pub year: i64,
    /// Month (`1..=12`).
    pub month: u32,
    /// Day of month (`1..=31`).
    pub day: u32,
    /// Hour (`0..=23`).
    pub hour: u32,
    /// Minute (`0..=59`).
    pub minute: u32,
    /// Second (`0..=59`).
    pub second: u32,
}

impl CivilDateTime {
    /// Returns the day of week where `0 = Sunday, 1 = Monday, ..., 6 = Saturday`.
    #[must_use]
    pub const fn weekday_sun0(self) -> u32 {
        let days = days_from_civil(self.year, self.month, self.day);
        // 1970-01-01 was Thursday (4).
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            (days + 4).rem_euclid(7) as u32
        }
    }
}

/// UTC instant represented as whole seconds and sub-second nanoseconds since Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct UtcTimestamp {
    /// Whole seconds since `1970-01-01T00:00:00Z`.
    pub secs: i64,
    /// Nanoseconds within the second (`0..1_000_000_000`).
    pub nanos: u32,
}

/// Error returned when parsing a timestamp or calendar date fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimestampParseError {
    message: &'static str,
}

impl TimestampParseError {
    const fn new(message: &'static str) -> Self {
        Self { message }
    }
}

impl fmt::Display for TimestampParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message)
    }
}

impl std::error::Error for TimestampParseError {}

impl UtcTimestamp {
    /// Sentinel value representing a distant past timestamp (`i64::MIN / 2` seconds).
    pub const DISTANT_PAST: Self = Self {
        secs: -62_135_596_800,
        nanos: 0,
    };

    /// Unix epoch (`1970-01-01T00:00:00Z`).
    pub const UNIX_EPOCH: Self = Self { secs: 0, nanos: 0 };

    /// Creates a timestamp from whole Unix epoch seconds.
    #[must_use]
    pub const fn from_secs(secs: i64) -> Self {
        Self { secs, nanos: 0 }
    }

    /// Creates a timestamp from Unix epoch seconds and sub-second nanoseconds.
    #[must_use]
    pub const fn from_secs_nanos(secs: i64, nanos: u32) -> Self {
        Self {
            secs,
            nanos: nanos % 1_000_000_000,
        }
    }

    /// Creates a timestamp from Unix epoch milliseconds.
    #[must_use]
    pub const fn from_millis(millis: i64) -> Self {
        let secs = millis.div_euclid(1_000);
        let rem = millis.rem_euclid(1_000);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Self {
            secs,
            nanos: (rem as u32) * 1_000_000,
        }
    }

    /// Creates a timestamp from finite floating-point Unix epoch seconds.
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn from_secs_f64(seconds: f64) -> Option<Self> {
        if !seconds.is_finite() {
            return None;
        }
        let floored = seconds.floor();
        if floored < -9.0e18 || floored > 9.0e18 {
            return None;
        }
        let secs = floored as i64;
        let frac = (seconds - floored).clamp(0.0, 0.999_999_999);
        let nanos = (frac * 1_000_000_000.0).round() as u32;
        if nanos >= 1_000_000_000 {
            Some(Self {
                secs: secs.saturating_add(1),
                nanos: 0,
            })
        } else {
            Some(Self { secs, nanos })
        }
    }

    /// Creates a timestamp from Swift/Foundation reference date seconds (since 2001-01-01T00:00:00Z).
    #[must_use]
    pub fn from_apple_reference_secs(seconds: f64) -> Option<Self> {
        if !seconds.is_finite() {
            return None;
        }
        #[allow(clippy::cast_precision_loss)]
        Self::from_secs_f64(seconds + APPLE_REFERENCE_EPOCH_SECS as f64)
    }

    /// Returns this timestamp as floating-point Unix epoch seconds.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn as_secs_f64(self) -> f64 {
        (self.secs as f64) + f64::from(self.nanos) / 1_000_000_000.0
    }

    /// Returns this timestamp as whole Unix epoch milliseconds (truncated toward negative infinity).
    #[must_use]
    pub const fn as_millis(self) -> i64 {
        self.secs
            .saturating_mul(1_000)
            .saturating_add((self.nanos / 1_000_000) as i64)
    }

    /// Adds signed whole seconds to this timestamp.
    #[must_use]
    pub const fn add_secs(self, delta: i64) -> Self {
        Self {
            secs: self.secs.saturating_add(delta),
            nanos: self.nanos,
        }
    }

    /// Adds finite floating-point seconds to this timestamp.
    #[must_use]
    pub fn add_secs_f64(self, delta: f64) -> Self {
        Self::from_secs_f64(self.as_secs_f64() + delta).unwrap_or(self)
    }

    /// Returns the signed difference `self - other` in seconds as `f64`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn seconds_since(self, other: Self) -> f64 {
        let sec_diff = i128::from(self.secs) - i128::from(other.secs);
        let nano_diff = i128::from(self.nanos) - i128::from(other.nanos);
        (sec_diff as f64) + (nano_diff as f64) / 1_000_000_000.0
    }

    /// Returns the signed difference `self - other` in nanoseconds (saturating).
    #[must_use]
    pub const fn diff_nanos(self, other: Self) -> i128 {
        let s = (self.secs as i128) - (other.secs as i128);
        let n = (self.nanos as i128) - (other.nanos as i128);
        s.saturating_mul(1_000_000_000).saturating_add(n)
    }

    /// Converts this timestamp into civil date/time components in `tz`.
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub const fn to_civil(self, tz: TimeZoneOffset) -> CivilDateTime {
        let shifted = self.secs.saturating_add(tz.offset_secs as i64);
        let days = shifted.div_euclid(86_400);
        let rem = shifted.rem_euclid(86_400);
        let hour = (rem / 3_600) as u32;
        let minute = ((rem % 3_600) / 60) as u32;
        let second = (rem % 60) as u32;
        let (year, month, day) = civil_from_days(days);
        CivilDateTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
        }
    }

    /// Returns the timestamp corresponding to midnight (`00:00:00`) of the local day in `tz`.
    #[must_use]
    pub const fn start_of_day(self, tz: TimeZoneOffset) -> Self {
        let shifted = self.secs.saturating_add(tz.offset_secs as i64);
        let days = shifted.div_euclid(86_400);
        let midnight_shifted = days.saturating_mul(86_400);
        Self {
            secs: midnight_shifted.saturating_sub(tz.offset_secs as i64),
            nanos: 0,
        }
    }

    /// Adds whole calendar days (`delta_days * 86_400` seconds).
    #[must_use]
    pub const fn add_days(self, delta_days: i64) -> Self {
        self.add_secs(delta_days.saturating_mul(86_400))
    }

    /// Parses a strict `YYYY-MM-DD` date string into midnight in `tz`.
    ///
    /// # Errors
    /// Returns [`TimestampParseError`] if `input` is not a valid strict `YYYY-MM-DD` calendar date.
    pub fn parse_ymd(input: &str, tz: TimeZoneOffset) -> Result<Self, TimestampParseError> {
        let bytes = input.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return Err(TimestampParseError::new("Invalid YYYY-MM-DD date"));
        }
        let year = parse_digits_i64(&input[0..4])?;
        let month = parse_digits_u32(&input[5..7])?;
        let day = parse_digits_u32(&input[8..10])?;
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return Err(TimestampParseError::new("Invalid calendar date"));
        }
        let days = days_from_civil(year, month, day);
        let secs = days
            .checked_mul(86_400)
            .and_then(|s| s.checked_sub(i64::from(tz.offset_secs)))
            .ok_or_else(|| TimestampParseError::new("Date out of range"))?;
        Ok(Self { secs, nanos: 0 })
    }

    /// Parses an ISO 8601 / RFC 3339 timestamp with `Z` or `±HH:MM` offset.
    ///
    /// # Errors
    /// Returns [`TimestampParseError`] when `input` is malformed or has an invalid date/time.
    pub fn parse_rfc3339(input: &str) -> Result<Self, TimestampParseError> {
        let bytes = input.as_bytes();
        if bytes.len() < 20
            || bytes[4] != b'-'
            || bytes[7] != b'-'
            || !matches!(bytes[10], b'T' | b't')
            || bytes[13] != b':'
            || bytes[16] != b':'
        {
            return Err(TimestampParseError::new("Invalid RFC3339 timestamp"));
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
            return Err(TimestampParseError::new("Invalid RFC3339 date or time"));
        }

        let mut rest = &input[19..];
        let mut nanos = 0_u32;
        if let Some(after_dot) = rest.strip_prefix('.') {
            let frac_len = after_dot.bytes().take_while(u8::is_ascii_digit).count();
            if frac_len == 0 {
                return Err(TimestampParseError::new(
                    "Invalid RFC3339 fractional seconds",
                ));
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
                return Err(TimestampParseError::new("Invalid RFC3339 timezone offset"));
            }
            sign * (i64::from(off_h) * 3_600 + i64::from(off_m) * 60)
        } else {
            return Err(TimestampParseError::new("Invalid RFC3339 timezone"));
        };

        let days = days_from_civil(year, month, day);
        let secs = days
            .checked_mul(86_400)
            .and_then(|d| {
                d.checked_add(i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second))
            })
            .and_then(|s| s.checked_sub(offset_secs))
            .ok_or_else(|| TimestampParseError::new("Timestamp out of range"))?;

        Ok(Self { secs, nanos })
    }

    /// Formats this timestamp as an RFC 3339 UTC string (`YYYY-MM-DDTHH:MM:SSZ` or fractional).
    #[must_use]
    pub fn to_rfc3339(self) -> String {
        let c = self.to_civil(TimeZoneOffset::UTC);
        if self.nanos == 0 {
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                c.year, c.month, c.day, c.hour, c.minute, c.second
            )
        } else {
            let mut frac = format!("{:09}", self.nanos);
            while frac.ends_with('0') {
                frac.pop();
            }
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{frac}Z",
                c.year, c.month, c.day, c.hour, c.minute, c.second
            )
        }
    }
}

impl fmt::Display for UtcTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_rfc3339())
    }
}

impl Serialize for UtcTimestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_rfc3339())
    }
}

/// Deserializes a [`UtcTimestamp`] from either an RFC 3339 string (C# / Rust format)
/// or an Apple Reference Date floating-point number (legacy macOS Swift `JSONEncoder` format).
impl<'de> Deserialize<'de> for UtcTimestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl serde::de::Visitor<'_> for Visitor {
            type Value = UtcTimestamp;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an RFC 3339 timestamp string or Swift reference-date number")
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                UtcTimestamp::parse_rfc3339(value).map_err(E::custom)
            }

            fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
                Ok(UtcTimestamp::from_secs(
                    value.saturating_add(APPLE_REFERENCE_EPOCH_SECS),
                ))
            }

            fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Self::Value, E> {
                let signed = i64::try_from(value).map_err(E::custom)?;
                Ok(UtcTimestamp::from_secs(
                    signed.saturating_add(APPLE_REFERENCE_EPOCH_SECS),
                ))
            }

            fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Self::Value, E> {
                UtcTimestamp::from_apple_reference_secs(value)
                    .ok_or_else(|| E::custom("non-finite timestamp"))
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

fn parse_digits_u32(slice: &str) -> Result<u32, TimestampParseError> {
    if !slice.bytes().all(|b| b.is_ascii_digit()) {
        return Err(TimestampParseError::new("Invalid timestamp digits"));
    }
    slice
        .parse::<u32>()
        .map_err(|_| TimestampParseError::new("Invalid timestamp digits"))
}

fn parse_digits_i64(slice: &str) -> Result<i64, TimestampParseError> {
    if !slice.bytes().all(|b| b.is_ascii_digit()) {
        return Err(TimestampParseError::new("Invalid timestamp year"));
    }
    slice
        .parse::<i64>()
        .map_err(|_| TimestampParseError::new("Invalid timestamp year"))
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
pub(crate) const fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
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
pub(crate) const fn civil_from_days(z: i64) -> (i64, u32, u32) {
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

#[cfg(test)]
mod tests {
    use super::{APPLE_REFERENCE_EPOCH_SECS, TimeZoneOffset, UtcTimestamp};

    #[test]
    fn rfc3339_round_trip_and_apple_reference_compat() {
        let ts = UtcTimestamp::parse_rfc3339("2026-12-06T08:30:45Z").ok();
        assert!(ts.is_some());
        let ts = ts.unwrap_or_default();
        assert_eq!(ts.to_rfc3339(), "2026-12-06T08:30:45Z");

        let with_offset = UtcTimestamp::parse_rfc3339("2026-12-06T16:30:45+08:00").ok();
        assert_eq!(with_offset, Some(ts));

        // Legacy Swift JSONEncoder serializes Apple Reference Date seconds.
        let apple_secs = ts.secs - APPLE_REFERENCE_EPOCH_SECS;
        let decoded: Result<UtcTimestamp, _> = serde_json::from_str(&format!("{apple_secs}"));
        assert_eq!(decoded.ok(), Some(ts));

        let civil = ts.to_civil(TimeZoneOffset::from_hours(8));
        assert_eq!(
            (
                civil.year,
                civil.month,
                civil.day,
                civil.hour,
                civil.minute,
                civil.second
            ),
            (2026, 12, 6, 16, 30, 45)
        );
        // 2026-12-06 is Sunday (0).
        assert_eq!(civil.weekday_sun0(), 0);
    }
}
