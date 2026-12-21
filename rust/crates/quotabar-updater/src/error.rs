//! Error types and failure metadata for transactional updates and installation.

use std::fmt;
use std::io;

/// Windows `ERROR_ACCESS_DENIED` Win32 code.
pub const WIN32_ERROR_ACCESS_DENIED: i32 = 5;

/// Windows `ERROR_INVALID_HANDLE` Win32 code.
pub const WIN32_ERROR_INVALID_HANDLE: i32 = 6;

/// Windows `ERROR_SHARING_VIOLATION` Win32 code.
pub const WIN32_ERROR_SHARING_VIOLATION: i32 = 32;

/// Windows `ERROR_LOCK_VIOLATION` Win32 code.
pub const WIN32_ERROR_LOCK_VIOLATION: i32 = 33;

/// Windows `ERROR_PARTIAL_COPY` Win32 code.
pub const WIN32_ERROR_PARTIAL_COPY: i32 = 299;

/// Windows HRESULT corresponding to `ERROR_ACCESS_DENIED` (`0x80070005`).
#[allow(clippy::cast_possible_wrap)]
pub const HRESULT_ACCESS_DENIED: i32 = 0x8007_0005_u32 as i32;

/// Windows HRESULT corresponding to `ERROR_INVALID_HANDLE` (`0x80070006`).
#[allow(clippy::cast_possible_wrap)]
pub const HRESULT_INVALID_HANDLE: i32 = 0x8007_0006_u32 as i32;

/// Windows HRESULT corresponding to `ERROR_SHARING_VIOLATION` (`0x80070020`).
#[allow(clippy::cast_possible_wrap)]
pub const HRESULT_SHARING_VIOLATION: i32 = 0x8007_0020_u32 as i32;

/// Windows HRESULT corresponding to `ERROR_LOCK_VIOLATION` (`0x80070021`).
#[allow(clippy::cast_possible_wrap)]
pub const HRESULT_LOCK_VIOLATION: i32 = 0x8007_0021_u32 as i32;

/// Default generic .NET `IOException` HRESULT (`0x80131620`).
#[allow(clippy::cast_possible_wrap)]
pub const HRESULT_IO_DEFAULT: i32 = 0x8013_1620_u32 as i32;

/// Diagnostic metadata attached to directory move failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveFailureContext {
    /// Source path of the failing directory move.
    pub source: String,
    /// Destination path of the failing directory move.
    pub destination: String,
    /// Number of attempts executed before failing.
    pub attempts: u32,
}

/// Error returned by updater validation, staging, and transactional install operations.
#[derive(Debug)]
pub struct UpdaterError {
    message: String,
    hresult: i32,
    os_error: Option<i32>,
    move_context: Option<MoveFailureContext>,
}

impl UpdaterError {
    /// Creates an IO-class updater error with the default HRESULT.
    #[must_use]
    pub fn io(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            hresult: HRESULT_IO_DEFAULT,
            os_error: None,
            move_context: None,
        }
    }

    /// Creates a format/validation updater error.
    #[must_use]
    pub fn format(message: impl Into<String>) -> Self {
        Self::io(message)
    }

    /// Creates an updater error carrying a specific Windows Win32 error code.
    #[must_use]
    pub fn with_win32_error(message: impl Into<String>, win32_code: i32) -> Self {
        Self {
            message: message.into(),
            hresult: hresult_from_win32(win32_code),
            os_error: Some(win32_code),
            move_context: None,
        }
    }

    /// Creates an updater error carrying an explicit HRESULT.
    #[must_use]
    pub fn with_hresult(message: impl Into<String>, hresult: i32) -> Self {
        let os_error = win32_from_hresult(hresult);
        Self {
            message: message.into(),
            hresult,
            os_error,
            move_context: None,
        }
    }

    /// Attaches directory-move diagnostic metadata to this error.
    #[must_use]
    pub fn with_move_context(mut self, context: MoveFailureContext) -> Self {
        self.move_context = Some(context);
        self
    }

    /// Returns the human-readable error message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Returns the Windows HRESULT recorded in `failure.json`.
    #[must_use]
    pub const fn hresult(&self) -> i32 {
        self.hresult
    }

    /// Returns the underlying OS error code when available.
    #[must_use]
    pub const fn os_error(&self) -> Option<i32> {
        self.os_error
    }

    /// Returns true if this error represents Windows `ERROR_INVALID_HANDLE`.
    #[must_use]
    pub const fn is_invalid_handle(&self) -> bool {
        self.hresult == HRESULT_INVALID_HANDLE
            || matches!(self.os_error, Some(WIN32_ERROR_INVALID_HANDLE))
    }

    /// Returns true if this error represents Windows sharing, lock, or transient
    /// process-teardown access-denied contention during directory rename.
    #[must_use]
    pub const fn is_sharing_or_lock_violation(&self) -> bool {
        self.hresult == HRESULT_SHARING_VIOLATION
            || self.hresult == HRESULT_LOCK_VIOLATION
            || self.hresult == HRESULT_ACCESS_DENIED
            || matches!(
                self.os_error,
                Some(
                    WIN32_ERROR_SHARING_VIOLATION
                        | WIN32_ERROR_LOCK_VIOLATION
                        | WIN32_ERROR_ACCESS_DENIED
                )
            )
    }

    /// Returns attached directory-move diagnostic metadata if present.
    #[must_use]
    pub const fn move_context(&self) -> Option<&MoveFailureContext> {
        self.move_context.as_ref()
    }
}

impl fmt::Display for UpdaterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for UpdaterError {}

impl From<io::Error> for UpdaterError {
    fn from(value: io::Error) -> Self {
        let os_error = value.raw_os_error();
        let hresult = match os_error {
            #[cfg(windows)]
            Some(code) if code > 0 => hresult_from_win32(code),
            _ => HRESULT_IO_DEFAULT,
        };
        Self {
            message: value.to_string(),
            hresult,
            os_error,
            move_context: None,
        }
    }
}

impl From<serde_json::Error> for UpdaterError {
    fn from(value: serde_json::Error) -> Self {
        Self::io(format!("Invalid JSON: {value}"))
    }
}

impl From<quotabar_model::ProductVersionError> for UpdaterError {
    fn from(value: quotabar_model::ProductVersionError) -> Self {
        Self::format(value.to_string())
    }
}

impl From<quotabar_model::TimestampParseError> for UpdaterError {
    fn from(value: quotabar_model::TimestampParseError) -> Self {
        Self::format(value.to_string())
    }
}

impl From<quotabar_policy::TrustedReleaseError> for UpdaterError {
    fn from(value: quotabar_policy::TrustedReleaseError) -> Self {
        Self::format(value.to_string())
    }
}

impl From<quotabar_store::StoreError> for UpdaterError {
    fn from(value: quotabar_store::StoreError) -> Self {
        Self::io(value.to_string())
    }
}

/// Converts a positive Win32 error code into its standard `0x8007xxxx` HRESULT.
#[must_use]
#[allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
pub const fn hresult_from_win32(code: i32) -> i32 {
    if code <= 0 {
        return code;
    }
    (0x8007_0000_u32 | ((code as u32) & 0x0000_FFFF)) as i32
}

/// Extracts the Win32 error code from an `0x8007xxxx` HRESULT.
#[must_use]
#[allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
pub const fn win32_from_hresult(hresult: i32) -> Option<i32> {
    let raw = hresult as u32;
    if (raw & 0xFFFF_0000) == 0x8007_0000 {
        Some((raw & 0x0000_FFFF) as i32)
    } else {
        None
    }
}

/// Result alias for updater operations.
pub type UpdaterResult<T> = Result<T, UpdaterError>;
