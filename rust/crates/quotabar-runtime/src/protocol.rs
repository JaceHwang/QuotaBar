//! Transport-agnostic stdio JSON-RPC protocol state machine for `codex app-server`.
//!
//! Strictly zero-I/O and zero-`unsafe`: manages request sequencing, line framing,
//! in-flight coalescing, notification enrichment, login/logout suppression,
//! request expiry, and payload decoding via `quotabar-model` and `quotabar-policy`.

use std::collections::BTreeMap;

use quotabar_model::{
    AccountIdentity, AccountIdentityDecoder, AllowanceSnapshot, RateLimitDecoder, TimeZoneOffset,
    TokenUsageAvailability, TokenUsageDecoder, TokenUsageDecodingError, TokenUsageSnapshot,
    UtcTimestamp,
};
use quotabar_policy::{BankFieldState, QuotaObservation};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::RuntimeError;

/// Maximum permitted length in bytes of a single JSON-RPC line received from stdout (2 MiB).
pub const MAX_LINE_BYTES: usize = 2 * 1024 * 1024;

/// Monotonic JSON-RPC request ID generator starting at `1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonRpcSequencer {
    next_id: u64,
}

impl Default for JsonRpcSequencer {
    fn default() -> Self {
        Self::new()
    }
}

impl JsonRpcSequencer {
    /// Creates a new sequencer starting at request ID `1`.
    #[must_use]
    pub const fn new() -> Self {
        Self { next_id: 1 }
    }

    /// Returns the next monotonic request ID.
    #[must_use]
    pub const fn next_request_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }
}

/// Incremental byte buffer that splits UTF-8 newline-delimited JSON-RPC messages.
#[derive(Debug, Default, Clone)]
pub struct LineBuffer {
    storage: Vec<u8>,
}

impl LineBuffer {
    /// Creates an empty line buffer.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            storage: Vec::new(),
        }
    }

    /// Appends raw bytes and returns every complete non-empty UTF-8 line.
    ///
    /// Trailing `\r` before `\n` is stripped; empty lines and invalid UTF-8 lines are skipped.
    ///
    /// # Errors
    /// Returns [`RuntimeError::InvalidLine`] if the buffered line exceeds [`MAX_LINE_BYTES`].
    pub fn append(&mut self, data: &[u8]) -> Result<Vec<String>, RuntimeError> {
        if self.storage.len().saturating_add(data.len()) > MAX_LINE_BYTES {
            // Check whether complete lines exist before declaring an oversized single line.
            if !data.contains(&b'\n') {
                self.storage.clear();
                return Err(RuntimeError::InvalidLine);
            }
        }
        self.storage.extend_from_slice(data);
        let mut lines = Vec::new();
        while let Some(pos) = self.storage.iter().position(|&b| b == b'\n') {
            if pos > MAX_LINE_BYTES {
                self.storage.drain(..=pos);
                return Err(RuntimeError::InvalidLine);
            }
            let mut line_bytes: Vec<u8> = self.storage.drain(..=pos).collect();
            // Remove '\n'
            line_bytes.pop();
            if line_bytes.last() == Some(&b'\r') {
                line_bytes.pop();
            }
            if let Ok(line) = String::from_utf8(line_bytes)
                && !line.is_empty()
            {
                lines.push(line);
            }
        }
        if self.storage.len() > MAX_LINE_BYTES {
            self.storage.clear();
            return Err(RuntimeError::InvalidLine);
        }
        Ok(lines)
    }
}

/// Ordered events emitted by the `codex app-server` protocol state machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RuntimeEvent {
    /// A JSON-RPC request failed, timed out, or the transport exited unexpectedly.
    Failure {
        /// JSON-RPC method associated with the failure.
        method: String,
        /// Human-readable error message.
        message: String,
    },
    /// Official browser sign-in URL returned by `account/login/start`.
    LoginUrl {
        /// Validated HTTPS sign-in URL.
        url: String,
    },
    /// Browser login flow completed or was cancelled.
    LoginCompleted {
        /// `true` if authentication succeeded.
        success: bool,
    },
    /// Active account has been logged out.
    LoggedOut,
    /// Account-scoped pending requests and cached snapshot have been cleared.
    AccountCleared,
    /// Enriched quota snapshot from a full read or incremental update notification.
    Quota {
        /// Decoded and merged allowance snapshot.
        snapshot: AllowanceSnapshot,
    },
    /// Raw full-read quota observation carrying the raw `rateLimitResetCredits` field state.
    QuotaRead {
        /// Raw decoded allowance snapshot.
        snapshot: AllowanceSnapshot,
        /// Presence state of `rateLimitResetCredits`.
        bank_field_state: BankFieldState,
    },
    /// Daily token usage snapshot (available, unavailable, or unsupported).
    TokenUsage {
        /// Decoded token usage snapshot.
        snapshot: TokenUsageSnapshot,
    },
    /// Decoded account profile identity.
    Identity {
        /// Account display name, email, and optional avatar URL.
        identity: AccountIdentity,
    },
}

/// Deterministic output produced by a single step of [`AppServerProtocol`].
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolOutput {
    /// JSON-RPC lines to write to the child process stdin (without trailing `\n`).
    pub outgoing_lines: Vec<String>,
    /// Ordered runtime events to deliver to observers.
    pub events: Vec<RuntimeEvent>,
    /// Signals that the transport should be restarted (e.g. `initialize` timed out).
    pub should_restart: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingMethod {
    Initialize,
    ReadRateLimits,
    ReadTokenUsage,
    ReadAccount,
    Login,
    Logout,
    CancelLogin,
}

impl PendingMethod {
    const fn method_name(self) -> &'static str {
        match self {
            Self::Initialize => "initialize",
            Self::ReadRateLimits => "account/rateLimits/read",
            Self::ReadTokenUsage => "account/usage/read",
            Self::ReadAccount => "account/read",
            Self::Login => "account/login/start",
            Self::Logout => "account/logout",
            Self::CancelLogin => "account/login/cancel",
        }
    }

    const fn is_account_scoped(self) -> bool {
        matches!(
            self,
            Self::ReadRateLimits | Self::ReadTokenUsage | Self::ReadAccount
        )
    }
}

/// Deterministic `codex app-server` JSON-RPC protocol state machine.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct AppServerProtocol {
    sequencer: JsonRpcSequencer,
    pending: BTreeMap<u64, PendingMethod>,
    sent_at_ms: BTreeMap<u64, i64>,
    initialized: bool,
    last_snapshot: Option<AllowanceSnapshot>,
    rate_limit_read_needed_after_pending: bool,
    token_usage_read_needed_after_pending: bool,
    account_read_needed_after_initialization: bool,
    login_id: Option<String>,
    suppress_account_data: bool,
    tz: TimeZoneOffset,
}

impl Default for AppServerProtocol {
    fn default() -> Self {
        Self::new(TimeZoneOffset::UTC)
    }
}

impl AppServerProtocol {
    /// Creates a fresh protocol state machine using `tz` for token-usage day normalization.
    #[must_use]
    pub const fn new(tz: TimeZoneOffset) -> Self {
        Self {
            sequencer: JsonRpcSequencer::new(),
            pending: BTreeMap::new(),
            sent_at_ms: BTreeMap::new(),
            initialized: false,
            last_snapshot: None,
            rate_limit_read_needed_after_pending: false,
            token_usage_read_needed_after_pending: false,
            account_read_needed_after_initialization: false,
            login_id: None,
            suppress_account_data: false,
            tz,
        }
    }

    /// Updates the timezone offset used for daily token-usage bucket decoding.
    pub const fn set_timezone_offset(&mut self, tz: TimeZoneOffset) {
        self.tz = tz;
    }

    /// Returns whether the `initialize` handshake has completed for the active session.
    #[must_use]
    pub const fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Begins a new transport session and emits the `initialize` JSON-RPC request.
    #[must_use]
    pub fn begin_session(&mut self, now_ms: i64) -> ProtocolOutput {
        self.initialized = false;
        self.pending.clear();
        self.sent_at_ms.clear();
        self.last_snapshot = None;
        self.rate_limit_read_needed_after_pending = false;
        self.token_usage_read_needed_after_pending = false;

        let mut out = ProtocolOutput::default();
        let params = json!({
            "capabilities": {
                "experimentalApi": true,
                "requestAttestation": false
            },
            "clientInfo": {
                "name": "codex-usage-sidebar",
                "title": "Codex Usage Sidebar",
                "version": "1.0.0"
            }
        });
        self.enqueue_request(PendingMethod::Initialize, Some(params), now_ms, &mut out);
        out
    }

    /// Resets session state when the underlying transport stops or fails.
    pub fn reset_on_stop(&mut self) {
        self.initialized = false;
        self.pending.clear();
        self.sent_at_ms.clear();
        self.last_snapshot = None;
        self.rate_limit_read_needed_after_pending = false;
        self.token_usage_read_needed_after_pending = false;
        self.account_read_needed_after_initialization = false;
    }

    /// Handles an unexpected transport exit, clearing pending requests and emitting failure.
    #[must_use]
    pub fn on_transport_exit(&mut self) -> ProtocolOutput {
        self.initialized = false;
        self.pending.clear();
        self.sent_at_ms.clear();
        self.rate_limit_read_needed_after_pending = false;
        self.token_usage_read_needed_after_pending = false;
        ProtocolOutput {
            outgoing_lines: Vec::new(),
            events: vec![RuntimeEvent::Failure {
                method: "initialize".to_owned(),
                message: "Runtime exited".to_owned(),
            }],
            should_restart: true,
        }
    }

    /// Issues coalesced `account/rateLimits/read` and `account/usage/read` requests.
    ///
    /// # Errors
    /// Returns [`RuntimeError::RemoteError`] while account data is suppressed, or
    /// [`RuntimeError::NotInitialized`] before the handshake finishes.
    pub fn refresh(&mut self, now_ms: i64) -> Result<ProtocolOutput, RuntimeError> {
        if self.suppress_account_data {
            return Err(RuntimeError::RemoteError(
                "Account data suppressed during auth transition".to_owned(),
            ));
        }
        if !self.initialized {
            return Err(RuntimeError::NotInitialized);
        }
        let mut out = ProtocolOutput::default();
        if !self.has_pending_method(PendingMethod::ReadRateLimits) {
            self.enqueue_request(PendingMethod::ReadRateLimits, None, now_ms, &mut out);
        }
        if self.has_pending_method(PendingMethod::ReadTokenUsage) {
            self.token_usage_read_needed_after_pending = true;
        } else {
            self.enqueue_request(PendingMethod::ReadTokenUsage, None, now_ms, &mut out);
        }
        Ok(out)
    }

    /// Requests `account/read`, deferring until after `initialize` if handshake is in progress.
    ///
    /// # Errors
    /// Returns [`RuntimeError::NotInitialized`] when `transport_active` is `false`.
    pub fn read_account(
        &mut self,
        now_ms: i64,
        transport_active: bool,
    ) -> Result<ProtocolOutput, RuntimeError> {
        if !transport_active {
            return Err(RuntimeError::NotInitialized);
        }
        let mut out = ProtocolOutput::default();
        if !self.initialized {
            self.account_read_needed_after_initialization = true;
            return Ok(out);
        }
        self.enqueue_request(
            PendingMethod::ReadAccount,
            Some(json!({})),
            now_ms,
            &mut out,
        );
        Ok(out)
    }

    /// Clears account state and starts official `ChatGPT` browser login.
    ///
    /// # Errors
    /// Returns [`RuntimeError::NotInitialized`] before handshake completes.
    pub fn login(&mut self, now_ms: i64) -> Result<ProtocolOutput, RuntimeError> {
        if !self.initialized {
            return Err(RuntimeError::NotInitialized);
        }
        let mut out = ProtocolOutput::default();
        self.clear_account_requests(&mut out);
        self.enqueue_request(
            PendingMethod::Login,
            Some(json!({ "type": "chatgpt" })),
            now_ms,
            &mut out,
        );
        Ok(out)
    }

    /// Cancels an active login request if a `login_id` was previously returned.
    #[must_use]
    pub fn cancel_login(&mut self, now_ms: i64) -> ProtocolOutput {
        let mut out = ProtocolOutput::default();
        if let Some(login_id) = self.login_id.take() {
            self.enqueue_request(
                PendingMethod::CancelLogin,
                Some(json!({ "loginId": login_id })),
                now_ms,
                &mut out,
            );
        }
        out
    }

    /// Clears account state and sends `account/logout`.
    #[must_use]
    pub fn logout(&mut self, now_ms: i64) -> ProtocolOutput {
        let mut out = ProtocolOutput::default();
        self.clear_account_requests(&mut out);
        self.enqueue_request(PendingMethod::Logout, None, now_ms, &mut out);
        out
    }

    /// Expires all pending requests sent strictly before `cutoff_ms`.
    #[must_use]
    pub fn expire_requests(&mut self, cutoff_ms: i64) -> ProtocolOutput {
        let mut out = ProtocolOutput::default();
        let expired_ids: Vec<u64> = self
            .sent_at_ms
            .iter()
            .filter_map(|(&id, &sent)| (sent < cutoff_ms).then_some(id))
            .collect();
        for id in expired_ids {
            self.sent_at_ms.remove(&id);
            let Some(method) = self.pending.remove(&id) else {
                continue;
            };
            out.events.push(RuntimeEvent::Failure {
                method: method.method_name().to_owned(),
                message: "Request timeout".to_owned(),
            });
            if method == PendingMethod::Initialize {
                out.should_restart = true;
                return out;
            }
        }
        out
    }

    /// Processes a single newline-delimited JSON-RPC line from stdout.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn handle_line(&mut self, line: &str, now_ms: i64) -> ProtocolOutput {
        let mut out = ProtocolOutput::default();
        let Ok(Value::Object(object)) = serde_json::from_str::<Value>(line) else {
            return out;
        };

        if let Some(method) = object.get("method").and_then(Value::as_str) {
            self.handle_notification(method, &object, line.as_bytes(), now_ms, &mut out);
            return out;
        }

        let Some(id) = object.get("id").and_then(Value::as_u64) else {
            return out;
        };
        let Some(method) = self.pending.remove(&id) else {
            return out;
        };
        self.sent_at_ms.remove(&id);

        if let Some(error_val) = object.get("error").filter(|v| !v.is_null()) {
            let message = error_val
                .as_object()
                .and_then(|err| err.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("Request failed")
                .to_owned();
            out.events.push(RuntimeEvent::Failure {
                method: method.method_name().to_owned(),
                message,
            });
            match method {
                PendingMethod::ReadRateLimits => {
                    self.send_deferred_rate_limit_read_if_needed(now_ms, &mut out);
                }
                PendingMethod::ReadTokenUsage => {
                    self.emit_unavailable_token_usage(line.as_bytes(), now_ms, &mut out);
                    self.send_deferred_token_usage_read_if_needed(now_ms, &mut out);
                }
                PendingMethod::ReadAccount
                | PendingMethod::Initialize
                | PendingMethod::Login
                | PendingMethod::Logout
                | PendingMethod::CancelLogin => {}
            }
            return out;
        }

        let received_at = UtcTimestamp::from_millis(now_ms);
        match method {
            PendingMethod::Initialize => {
                self.initialized = true;
                out.outgoing_lines
                    .push(json!({ "method": "initialized" }).to_string());
                self.enqueue_request(PendingMethod::ReadRateLimits, None, now_ms, &mut out);
                self.enqueue_request(PendingMethod::ReadTokenUsage, None, now_ms, &mut out);
                self.send_deferred_account_read_if_needed(now_ms, &mut out);
            }
            PendingMethod::ReadRateLimits => {
                if let Ok(raw) =
                    QuotaObservation::decode(line.as_bytes(), "transport", 0, received_at)
                {
                    out.events.push(RuntimeEvent::QuotaRead {
                        snapshot: raw.quota,
                        bank_field_state: raw.bank_field_state,
                    });
                }
                if let Ok(snapshot) =
                    RateLimitDecoder::decode_response(line.as_bytes(), received_at)
                {
                    let value = if self.rate_limit_read_needed_after_pending {
                        self.last_snapshot.as_ref().map_or_else(
                            || snapshot.clone(),
                            |last| last.merging_supplementary(Some(&snapshot)),
                        )
                    } else {
                        snapshot
                    };
                    self.last_snapshot = Some(value.clone());
                    out.events.push(RuntimeEvent::Quota { snapshot: value });
                } else {
                    out.events.push(RuntimeEvent::Failure {
                        method: "account/rateLimits/read".to_owned(),
                        message: "Unsupported quota response".to_owned(),
                    });
                }
                self.send_deferred_rate_limit_read_if_needed(now_ms, &mut out);
            }
            PendingMethod::ReadTokenUsage => {
                match TokenUsageDecoder::decode_response(line.as_bytes(), received_at, self.tz) {
                    Ok(usage) => {
                        out.events
                            .push(RuntimeEvent::TokenUsage { snapshot: usage });
                    }
                    Err(_) => {
                        self.emit_unavailable_token_usage(line.as_bytes(), now_ms, &mut out);
                    }
                }
                self.send_deferred_token_usage_read_if_needed(now_ms, &mut out);
            }
            PendingMethod::ReadAccount => {
                if let Ok(identity) = AccountIdentityDecoder::decode_response(line.as_bytes()) {
                    out.events.push(RuntimeEvent::Identity { identity });
                }
            }
            PendingMethod::Login => {
                let result = object.get("result").and_then(Value::as_object);
                self.login_id = result
                    .and_then(|r| r.get("loginId"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if let Some(auth_url) = result
                    .and_then(|r| r.get("authUrl"))
                    .and_then(Value::as_str)
                    && is_valid_https_url(auth_url)
                {
                    out.events.push(RuntimeEvent::LoginUrl {
                        url: auth_url.to_owned(),
                    });
                }
            }
            PendingMethod::Logout => {
                self.last_snapshot = None;
                out.events.push(RuntimeEvent::LoggedOut);
            }
            PendingMethod::CancelLogin => {
                out.events
                    .push(RuntimeEvent::LoginCompleted { success: false });
            }
        }

        out
    }

    fn handle_notification(
        &mut self,
        method: &str,
        object: &Map<String, Value>,
        raw_bytes: &[u8],
        now_ms: i64,
        out: &mut ProtocolOutput,
    ) {
        match method {
            "account/rateLimits/updated" => {
                if self.suppress_account_data {
                    return;
                }
                let received_at = UtcTimestamp::from_millis(now_ms);
                if let Ok(snapshot) = RateLimitDecoder::decode_notification(raw_bytes, received_at)
                {
                    let enriched = snapshot.merging_supplementary(self.last_snapshot.as_ref());
                    self.last_snapshot = Some(enriched.clone());
                    out.events.push(RuntimeEvent::Quota { snapshot: enriched });
                }
                if self.initialized {
                    if self.has_pending_method(PendingMethod::ReadRateLimits) {
                        self.rate_limit_read_needed_after_pending = true;
                    } else {
                        self.enqueue_request(PendingMethod::ReadRateLimits, None, now_ms, out);
                    }
                }
            }
            "account/login/completed" => {
                let success = object
                    .get("params")
                    .and_then(Value::as_object)
                    .and_then(|p| p.get("success"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.login_id = None;
                if success {
                    self.suppress_account_data = false;
                }
                out.events.push(RuntimeEvent::LoginCompleted { success });
                if success && self.initialized {
                    if let Ok(refresh_out) = self.refresh(now_ms) {
                        out.outgoing_lines.extend(refresh_out.outgoing_lines);
                        out.events.extend(refresh_out.events);
                    }
                    if let Ok(account_out) = self.read_account(now_ms, true) {
                        out.outgoing_lines.extend(account_out.outgoing_lines);
                        out.events.extend(account_out.events);
                    }
                }
            }
            "account/updated" => {
                let auth_mode = object
                    .get("params")
                    .and_then(Value::as_object)
                    .and_then(|p| p.get("authMode"));
                match auth_mode {
                    Some(Value::Null) => {
                        if self.login_id.is_some() {
                            self.last_snapshot = None;
                            self.suppress_account_data = true;
                            out.events.push(RuntimeEvent::AccountCleared);
                        } else {
                            self.clear_account_requests(out);
                            out.events.push(RuntimeEvent::LoggedOut);
                        }
                    }
                    Some(_) => {
                        if !self.suppress_account_data && self.initialized {
                            self.clear_account_requests(out);
                            self.suppress_account_data = false;
                            if let Ok(refresh_out) = self.refresh(now_ms) {
                                out.outgoing_lines.extend(refresh_out.outgoing_lines);
                                out.events.extend(refresh_out.events);
                            }
                            if let Ok(account_out) = self.read_account(now_ms, true) {
                                out.outgoing_lines.extend(account_out.outgoing_lines);
                                out.events.extend(account_out.events);
                            }
                        }
                    }
                    None => {
                        if !self.suppress_account_data
                            && self.initialized
                            && let Ok(account_out) = self.read_account(now_ms, true)
                        {
                            out.outgoing_lines.extend(account_out.outgoing_lines);
                            out.events.extend(account_out.events);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn clear_account_requests(&mut self, out: &mut ProtocolOutput) {
        self.suppress_account_data = true;
        self.last_snapshot = None;
        let to_remove: Vec<u64> = self
            .pending
            .iter()
            .filter_map(|(&id, &method)| method.is_account_scoped().then_some(id))
            .collect();
        for id in to_remove {
            self.pending.remove(&id);
            self.sent_at_ms.remove(&id);
        }
        self.rate_limit_read_needed_after_pending = false;
        self.token_usage_read_needed_after_pending = false;
        out.events.push(RuntimeEvent::AccountCleared);
    }

    fn enqueue_request(
        &mut self,
        method: PendingMethod,
        params: Option<Value>,
        now_ms: i64,
        out: &mut ProtocolOutput,
    ) {
        let id = self.sequencer.next_request_id();
        self.pending.insert(id, method);
        self.sent_at_ms.insert(id, now_ms);
        let payload = match params {
            Some(p) => json!({ "id": id, "method": method.method_name(), "params": p }),
            None => json!({ "id": id, "method": method.method_name() }),
        };
        out.outgoing_lines.push(payload.to_string());
    }

    fn send_deferred_rate_limit_read_if_needed(&mut self, now_ms: i64, out: &mut ProtocolOutput) {
        if self.initialized && self.rate_limit_read_needed_after_pending {
            self.rate_limit_read_needed_after_pending = false;
            self.enqueue_request(PendingMethod::ReadRateLimits, None, now_ms, out);
        }
    }

    fn send_deferred_token_usage_read_if_needed(&mut self, now_ms: i64, out: &mut ProtocolOutput) {
        if self.initialized && self.token_usage_read_needed_after_pending {
            self.token_usage_read_needed_after_pending = false;
            self.enqueue_request(PendingMethod::ReadTokenUsage, None, now_ms, out);
        }
    }

    fn send_deferred_account_read_if_needed(&mut self, now_ms: i64, out: &mut ProtocolOutput) {
        if self.initialized && self.account_read_needed_after_initialization {
            self.account_read_needed_after_initialization = false;
            self.enqueue_request(PendingMethod::ReadAccount, Some(json!({})), now_ms, out);
        }
    }

    fn emit_unavailable_token_usage(
        &self,
        raw_bytes: &[u8],
        now_ms: i64,
        out: &mut ProtocolOutput,
    ) {
        let received_at = UtcTimestamp::from_millis(now_ms);
        let availability = match TokenUsageDecoder::decode_response(raw_bytes, received_at, self.tz)
        {
            Err(TokenUsageDecodingError::Unsupported) => TokenUsageAvailability::Unsupported,
            _ => TokenUsageAvailability::Unavailable,
        };
        out.events.push(RuntimeEvent::TokenUsage {
            snapshot: TokenUsageSnapshot {
                received_at,
                daily_buckets: Vec::new(),
                summary: None,
                availability,
            },
        });
    }

    fn has_pending_method(&self, target: PendingMethod) -> bool {
        self.pending.values().any(|&m| m == target)
    }
}

fn is_valid_https_url(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix("https://") else {
        return false;
    };
    let host_part = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host_part.is_empty() && !host_part.contains('@')
}
