//! Storage error types with Windows Win32/HRESULT `ERROR_INVALID_HANDLE` (`0x80070006`) detection.

use std::fmt;
use std::io;

/// Windows `ERROR_ACCESS_DENIED` Win32 code.
pub const WIN32_ERROR_ACCESS_DENIED: i32 = 5;

/// Windows `ERROR_INVALID_HANDLE` Win32 code.
pub const WIN32_ERROR_INVALID_HANDLE: i32 = 6;

/// Windows `ERROR_SHARING_VIOLATION` Win32 code.
pub const WIN32_ERROR_SHARING_VIOLATION: i32 = 32;

/// Windows HRESULT for `ERROR_ACCESS_DENIED` (`0x80070005`).
#[allow(clippy::cast_possible_wrap)]
pub const HRESULT_ACCESS_DENIED: i32 = 0x8007_0005_u32 as i32;

/// Windows HRESULT for `ERROR_INVALID_HANDLE` (`0x80070006`).
#[allow(clippy::cast_possible_wrap)]
pub const HRESULT_INVALID_HANDLE: i32 = 0x8007_0006_u32 as i32;

/// Windows HRESULT for `ERROR_SHARING_VIOLATION` (`0x80070020`).
#[allow(clippy::cast_possible_wrap)]
pub const HRESULT_SHARING_VIOLATION: i32 = 0x8007_0020_u32 as i32;

/// Default generic I/O HRESULT.
#[allow(clippy::cast_possible_wrap)]
pub const HRESULT_IO_DEFAULT: i32 = 0x8013_1620_u32 as i32;

/// Result alias used throughout `quotabar-store`.
pub type StoreResult<T> = Result<T, StoreError>;

/// Error returned by persistence, locking, and cache operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError {
    message: String,
    hresult: i32,
    os_error: Option<i32>,
}

impl StoreError {
    /// Creates an I/O-class storage error with default HRESULT.
    #[must_use]
    pub fn io(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            hresult: HRESULT_IO_DEFAULT,
            os_error: None,
        }
    }

    /// Creates a validation/format error.
    #[must_use]
    pub fn format(message: impl Into<String>) -> Self {
        Self::io(message)
    }

    /// Creates a storage error carrying an explicit Windows HRESULT (e.g. `0x80070006`).
    #[must_use]
    pub fn with_hresult(message: impl Into<String>, hresult: i32) -> Self {
        Self {
            message: message.into(),
            hresult,
            os_error: win32_from_hresult(hresult),
        }
    }

    /// Creates a storage error carrying a Windows Win32 error code (e.g. `6` for `ERROR_INVALID_HANDLE`).
    #[must_use]
    pub fn with_win32_error(message: impl Into<String>, win32_code: i32) -> Self {
        Self {
            message: message.into(),
            hresult: hresult_from_win32(win32_code),
            os_error: Some(win32_code),
        }
    }

    /// Human-readable error message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Windows-compatible HRESULT value.
    #[must_use]
    pub const fn hresult(&self) -> i32 {
        self.hresult
    }

    /// Underlying raw OS error code if available.
    #[must_use]
    pub const fn os_error(&self) -> Option<i32> {
        self.os_error
    }

    /// Returns true when this error represents Windows `ERROR_INVALID_HANDLE` (`0x80070006` / code `6`).
    #[must_use]
    pub const fn is_invalid_handle(&self) -> bool {
        self.hresult == HRESULT_INVALID_HANDLE
            || (self.hresult & 0xffff) == WIN32_ERROR_INVALID_HANDLE
            || matches!(self.os_error, Some(WIN32_ERROR_INVALID_HANDLE))
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(err: io::Error) -> Self {
        let os_error = err.raw_os_error();
        let hresult = if cfg!(windows) {
            os_error.map_or(HRESULT_IO_DEFAULT, hresult_from_win32)
        } else {
            HRESULT_IO_DEFAULT
        };
        Self {
            message: err.to_string(),
            hresult,
            os_error,
        }
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(err: serde_json::Error) -> Self {
        Self::format(err.to_string())
    }
}

/// Converts a Win32 error code into its `FACILITY_WIN32` HRESULT (`0x80070000 | code`).
#[must_use]
#[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
pub const fn hresult_from_win32(code: i32) -> i32 {
    if code <= 0 {
        code
    } else {
        (0x8007_0000_u32 | ((code as u32) & 0xffff)) as i32
    }
}

/// Extracts a Win32 error code from a `FACILITY_WIN32` HRESULT if applicable.
#[must_use]
#[allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
pub const fn win32_from_hresult(hr: i32) -> Option<i32> {
    let raw = hr as u32;
    if (raw & 0xffff_0000) == 0x8007_0000 {
        Some((raw & 0xffff) as i32)
    } else {
        None
    }
}
