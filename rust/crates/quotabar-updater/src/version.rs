//! Product version parsing, hex/GUID validation, and RFC 3339 UTC timestamps
//! re-exported from `quotabar-model`, plus OS clock and unique ID helpers.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::{SystemTime, UNIX_EPOCH};

pub use quotabar_model::{ProductVersion, UtcTimestamp, is_lowercase_hex, is_valid_guid};

/// Returns the current system UTC timestamp.
#[must_use]
pub fn now_utc() -> UtcTimestamp {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => UtcTimestamp {
            secs: i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
            nanos: duration.subsec_nanos(),
        },
        Err(err) => {
            let d = err.duration();
            let secs = i64::try_from(d.as_secs()).unwrap_or(0);
            if d.subsec_nanos() == 0 {
                UtcTimestamp {
                    secs: -secs,
                    nanos: 0,
                }
            } else {
                UtcTimestamp {
                    secs: -secs - 1,
                    nanos: 1_000_000_000 - d.subsec_nanos(),
                }
            }
        }
    }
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
