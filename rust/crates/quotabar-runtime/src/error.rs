//! Error types for `quotabar-runtime`.

use std::fmt;
use std::io;

use quotabar_policy::{TrustedReleaseError, UpdateFeedError};
use quotabar_store::StoreError;

/// Errors produced by the stdio JSON-RPC runtime client and protocol engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeError {
    /// Underlying child process or stdio transport is not currently available.
    TransportUnavailable,
    /// Client session has not completed the `initialize` handshake yet.
    NotInitialized,
    /// Protocol or remote-account operation was rejected in the current state.
    RemoteError(String),
    /// Line sent over stdio contains embedded CR/LF or exceeds safety bounds.
    InvalidLine,
    /// Transport has already been started.
    AlreadyStarted,
    /// Underlying operating system I/O failure.
    Io(String),
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TransportUnavailable => f.write_str("Runtime transport unavailable"),
            Self::NotInitialized => f.write_str("Runtime session not initialized"),
            Self::RemoteError(msg) => write!(f, "Runtime remote error: {msg}"),
            Self::InvalidLine => f.write_str("Invalid JSON-RPC transport line"),
            Self::AlreadyStarted => f.write_str("Runtime transport already started"),
            Self::Io(msg) => write!(f, "Runtime I/O error: {msg}"),
        }
    }
}

impl std::error::Error for RuntimeError {}

impl From<io::Error> for RuntimeError {
    fn from(err: io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

/// Errors produced by the restricted synchronous HTTPS adapter and network clients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// URL failed scheme, host, userinfo, or allowlist validation.
    InvalidUrl(String),
    /// Server returned an HTTP redirect (`3xx`) which is forbidden on this endpoint.
    RedirectRejected {
        /// HTTP status code (e.g., `301`, `302`, `307`, `308`).
        status: u16,
        /// Optional `Location` header returned by the server.
        location: Option<String>,
    },
    /// Server exceeded the maximum permitted validated redirect hops.
    TooManyRedirects,
    /// Response exceeded the configured byte ceiling.
    ResponseTooLarge {
        /// Maximum allowed bytes.
        limit: u64,
    },
    /// Request exceeded the configured connect, read, or total timeout.
    Timeout(String),
    /// Unexpected HTTP status code or invalid response headers (`Content-Range`, `Content-Encoding`).
    BadResponse {
        /// HTTP status code if available.
        status: u16,
        /// Human-readable reason.
        message: String,
    },
    /// Request was cancelled by the caller.
    Cancelled,
    /// Network transport or TLS error.
    Transport(String),
    /// Local filesystem I/O error during download streaming.
    Io(String),
    /// Update feed parsing or version selection error.
    Feed(String),
    /// Trusted release parsing or provenance verification error.
    Release(String),
    /// Local store or cache error.
    Store(String),
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl(msg) => write!(f, "Invalid URL: {msg}"),
            Self::RedirectRejected { status, location } => match location {
                Some(loc) => write!(f, "HTTP redirect {status} rejected (location: {loc})"),
                None => write!(f, "HTTP redirect {status} rejected"),
            },
            Self::TooManyRedirects => f.write_str("Exceeded maximum allowed redirect hops"),
            Self::ResponseTooLarge { limit } => {
                write!(f, "Response body exceeded {limit} byte limit")
            }
            Self::Timeout(msg) => write!(f, "HTTP request timed out: {msg}"),
            Self::BadResponse { status, message } => {
                write!(f, "Unexpected HTTP response ({status}): {message}")
            }
            Self::Cancelled => f.write_str("HTTP operation cancelled"),
            Self::Transport(msg) => write!(f, "HTTP transport error: {msg}"),
            Self::Io(msg) => write!(f, "HTTP local I/O error: {msg}"),
            Self::Feed(msg) => write!(f, "Update feed error: {msg}"),
            Self::Release(msg) => write!(f, "Trusted release error: {msg}"),
            Self::Store(msg) => write!(f, "Update store error: {msg}"),
        }
    }
}

impl std::error::Error for HttpError {}

impl From<io::Error> for HttpError {
    fn from(err: io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl From<UpdateFeedError> for HttpError {
    fn from(err: UpdateFeedError) -> Self {
        Self::Feed(err.to_string())
    }
}

impl From<TrustedReleaseError> for HttpError {
    fn from(err: TrustedReleaseError) -> Self {
        Self::Release(err.to_string())
    }
}

impl From<StoreError> for HttpError {
    fn from(err: StoreError) -> Self {
        Self::Store(err.to_string())
    }
}
