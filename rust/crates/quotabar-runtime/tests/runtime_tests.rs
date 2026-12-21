//! Integration tests for `quotabar-runtime`: JSON-RPC protocol, fake `codex app-server`
//! subprocess lifecycle/backoff, and restricted synchronous HTTPS security policy.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use quotabar_model::{TimeZoneOffset, TokenUsageAvailability};
use quotabar_policy::{BankFieldState, BarkResponse, UpdateAsset};
use quotabar_runtime::{
    AppServerClient, AppServerConfig, AppServerProtocol, HttpError, HttpSecurityPolicy, LineBuffer,
    MAX_LINE_BYTES, RestrictedHttpClient, RuntimeEvent,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn find_python() -> Option<PathBuf> {
    for candidate in ["python3", "python"] {
        if let Ok(output) = std::process::Command::new(candidate)
            .arg("--version")
            .output()
            && output.status.success()
        {
            return Some(PathBuf::from(candidate));
        }
    }
    None
}

fn temp_dir(label: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "quotabar-runtime-{label}-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn spawn_one_shot_http_server(
    raw_responses: Vec<Vec<u8>>,
    delay_before_reply: Duration,
) -> (String, Arc<AtomicUsize>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);

    let handle = thread::spawn(move || {
        for response in raw_responses {
            if let Ok((mut stream, _)) = listener.accept() {
                hits_clone.fetch_add(1, Ordering::AcqRel);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                // Drain HTTP request headers
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                let mut content_len = 0_usize;
                while let Ok(n) = reader.read_line(&mut line) {
                    if n == 0 || line == "\r\n" || line == "\n" {
                        break;
                    }
                    if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        content_len = rest.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                if content_len > 0 {
                    let mut body = vec![0_u8; content_len];
                    let _ = reader.read_exact(&mut body);
                }
                if !delay_before_reply.is_zero() {
                    thread::sleep(delay_before_reply);
                }
                let _ = stream.write_all(&response);
                let _ = stream.flush();
            }
        }
    });

    (format!("http://127.0.0.1:{}", addr.port()), hits, handle)
}

#[test]
fn protocol_handshake_coalescing_notifications_and_auth_transitions() {
    let mut proto = AppServerProtocol::new(TimeZoneOffset::UTC);
    let now = 1_785_628_000_000_i64;

    let init_out = proto.begin_session(now);
    assert_eq!(init_out.outgoing_lines.len(), 1);
    let init_req: Value = serde_json::from_str(&init_out.outgoing_lines[0]).unwrap();
    assert_eq!(init_req["method"], "initialize");
    assert_eq!(init_req["id"], 1);

    // Deferred account read before initialize finishes
    let deferred = proto.read_account(now, true).unwrap();
    assert_eq!(deferred.outgoing_lines.len(), 0);

    // Handshake completion triggers initialized + rateLimits + tokenUsage + deferred account/read
    let ready = proto.handle_line(r#"{"id":1,"result":{"serverInfo":{"name":"codex"}}}"#, now);
    assert!(proto.is_initialized());
    assert_eq!(ready.outgoing_lines.len(), 4);
    let methods: Vec<String> = ready
        .outgoing_lines
        .iter()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["method"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        methods,
        vec![
            "initialized",
            "account/rateLimits/read",
            "account/usage/read",
            "account/read",
        ]
    );

    // Malformed line is ignored cleanly
    let malformed = proto.handle_line("{not valid json", now);
    assert_eq!(malformed.events.len(), 0);

    // Notification during pending read does not revert on late response and queues follow-up
    let notif = proto.handle_line(
        r#"{"method":"account/rateLimits/updated","params":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":31,"resetsAt":1785628824}}}}"#,
        now,
    );
    assert_eq!(notif.outgoing_lines.len(), 0);
    assert!(matches!(
        &notif.events[0],
        RuntimeEvent::Quota { snapshot } if snapshot.primary.remaining_percent == 69
    ));

    let late_read = proto.handle_line(
        r#"{"id":2,"result":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":24,"resetsAt":1785628824},"planType":"plus"},"rateLimitResetCredits":{"availableCount":1,"credits":[]}}}"#,
        now,
    );
    assert_eq!(late_read.outgoing_lines.len(), 1);
    assert!(matches!(
        &late_read.events[0],
        RuntimeEvent::QuotaRead {
            bank_field_state: BankFieldState::Value,
            ..
        }
    ));
    assert!(matches!(
        &late_read.events[1],
        RuntimeEvent::Quota { snapshot }
            if snapshot.primary.remaining_percent == 69
                && snapshot.plan_type.as_deref() == Some("plus")
                && snapshot.bank.as_ref().map(|b| b.available_count) == Some(1)
    ));

    // Unsupported token usage RPC error emits Failure + TokenUsage(Unsupported)
    let token_err = proto.handle_line(
        r#"{"id":3,"error":{"code":-32601,"message":"Method not found"}}"#,
        now,
    );
    assert!(matches!(
        &token_err.events[0],
        RuntimeEvent::Failure { method, .. } if method == "account/usage/read"
    ));
    assert!(matches!(
        &token_err.events[1],
        RuntimeEvent::TokenUsage { snapshot } if snapshot.availability == TokenUsageAvailability::Unsupported
    ));

    // Account identity decoding
    let account_resp = proto.handle_line(
        r#"{"id":4,"result":{"account":{"displayName":"Jace","email":"jace@example.com"}}}"#,
        now,
    );
    assert!(matches!(
        &account_resp.events[0],
        RuntimeEvent::Identity { identity }
            if identity.preferred_name() == Some("Jace")
                && identity.email.as_deref() == Some("jace@example.com")
    ));

    // Login clears account data, validates HTTPS URL, and login completion lifts suppression
    let login_out = proto.login(now).unwrap();
    assert!(matches!(login_out.events[0], RuntimeEvent::AccountCleared));
    assert_eq!(login_out.outgoing_lines.len(), 1);
    let login_id_req: Value = serde_json::from_str(&login_out.outgoing_lines[0]).unwrap();
    let login_req_id = login_id_req["id"].as_u64().unwrap();
    let login_resp = proto.handle_line(
        &format!(
            r#"{{"id":{login_req_id},"result":{{"type":"chatgpt","loginId":"login-1","authUrl":"https://auth.openai.com/test"}}}}"#
        ),
        now,
    );
    assert!(matches!(
        &login_resp.events[0],
        RuntimeEvent::LoginUrl { url } if url == "https://auth.openai.com/test"
    ));

    // Late notification while suppressed is dropped
    let suppressed = proto.handle_line(
        r#"{"method":"account/rateLimits/updated","params":{"rateLimits":{"primary":{"usedPercent":10,"resetsAt":1785628824}}}}"#,
        now,
    );
    assert_eq!(suppressed.events.len(), 0);

    // Login completion lifts suppression and triggers refresh + readAccount
    let done = proto.handle_line(
        r#"{"method":"account/login/completed","params":{"success":true}}"#,
        now,
    );
    assert!(matches!(
        done.events[0],
        RuntimeEvent::LoginCompleted { success: true }
    ));
    assert_eq!(done.outgoing_lines.len(), 3);
}

#[test]
fn protocol_expiry_triggers_restart_on_initialize_timeout() {
    let mut proto = AppServerProtocol::new(TimeZoneOffset::UTC);
    let _ = proto.begin_session(1_000);
    let expired = proto.expire_requests(21_000);
    assert!(expired.should_restart);
    assert!(matches!(
        &expired.events[0],
        RuntimeEvent::Failure { method, message }
            if method == "initialize" && message == "Request timeout"
    ));
}

#[test]
fn line_buffer_splits_crlf_and_rejects_oversized_lines() {
    let mut buf = LineBuffer::new();
    assert_eq!(
        buf.append(b"{\"a\":1}\r\n\n{\"b\":").unwrap(),
        vec![r#"{"a":1}"#]
    );
    assert_eq!(buf.append(b"2}\n").unwrap(), vec![r#"{"b":2}"#]);

    let chunk = [b'x'; 8192];
    for _ in 0..MAX_LINE_BYTES / chunk.len() {
        assert_eq!(buf.append(&chunk).unwrap(), Vec::<String>::new());
    }
    assert!(buf.append(&chunk).is_err());
}

#[test]
fn fake_codex_app_server_stdio_handshake_notifications_and_clean_stop() {
    let Some(python) = find_python() else {
        return;
    };
    let dir = temp_dir("fake-codex");
    let script = dir.join("fake_codex.py");
    std::fs::write(
        &script,
        r#"
import json, sys

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        print(json.dumps({"id": req_id, "result": {"serverInfo": {"name": "fake-codex"}}}), flush=True)
    elif method == "account/rateLimits/read":
        print(json.dumps({
            "id": req_id,
            "result": {
                "rateLimits": {
                    "limitId": "codex",
                    "primary": {"usedPercent": 22, "windowDurationMins": 300, "resetsAt": 1785628824},
                    "planType": "pro"
                },
                "rateLimitResetCredits": {"availableCount": 2, "credits": []}
            }
        }), flush=True)
        print(json.dumps({
            "method": "account/rateLimits/updated",
            "params": {
                "rateLimits": {
                    "limitId": "codex",
                    "primary": {"usedPercent": 25, "resetsAt": 1785628824}
                }
            }
        }), flush=True)
    elif method == "account/usage/read":
        print(json.dumps({
            "id": req_id,
            "result": {
                "summary": {"lifetimeTokens": 999},
                "dailyUsageBuckets": [{"startDate": "2026-08-14", "tokens": 123}]
            }
        }), flush=True)
    elif method == "account/read":
        print(json.dumps({
            "id": req_id,
            "result": {"account": {"displayName": "Fake User", "email": "fake@example.com"}}
        }), flush=True)
"#,
    )
    .unwrap();

    let mut cfg = AppServerConfig::new(&python);
    cfg.arguments = vec!["-u".to_owned(), script.to_string_lossy().into_owned()];
    cfg.restart_delays_ms = vec![50];
    cfg.shutdown_grace_ms = 500;

    let (client, rx) = AppServerClient::new(cfg, None);
    client.start().unwrap();
    client.read_account().unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut saw_quota_read = false;
    let mut saw_updated_quota = false;
    let mut saw_tokens = false;
    let mut saw_identity = false;

    while Instant::now() < deadline
        && !(saw_quota_read && saw_updated_quota && saw_tokens && saw_identity)
    {
        if let Ok(event) = rx.recv_timeout(Duration::from_millis(100)) {
            match event {
                RuntimeEvent::QuotaRead {
                    bank_field_state: BankFieldState::Value,
                    ..
                } => saw_quota_read = true,
                RuntimeEvent::Quota { snapshot } if snapshot.primary.remaining_percent == 75 => {
                    saw_updated_quota = true;
                }
                RuntimeEvent::TokenUsage { snapshot }
                    if snapshot.availability == TokenUsageAvailability::Available =>
                {
                    saw_tokens = true;
                }
                RuntimeEvent::Identity { identity }
                    if identity.preferred_name() == Some("Fake User") =>
                {
                    saw_identity = true;
                }
                _ => {}
            }
        }
    }

    assert!(saw_quota_read, "expected QuotaRead from fake codex");
    assert!(saw_updated_quota, "expected updated Quota notification");
    assert!(saw_tokens, "expected TokenUsage response");
    assert!(saw_identity, "expected AccountIdentity response");

    client.stop();
    assert!(!client.is_running());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn successful_handshake_restores_restart_budget() {
    let Some(python) = find_python() else {
        return;
    };
    let dir = temp_dir("fake-recovery");
    let mut cfg = AppServerConfig::new(&python);
    cfg.working_directory = Some(dir.clone());
    cfg.arguments = vec!["-u".to_owned(), "-c".to_owned(), r#"
import json, pathlib, sys
counter = pathlib.Path("runs.txt")
count = int(counter.read_text()) + 1 if counter.exists() else 1
counter.write_text(str(count))
if count >= 2:
    initialize = json.loads(sys.stdin.readline())
    print(json.dumps({"id": initialize["id"], "result": {"serverInfo": {"name": "fake"}}}), flush=True)
    sys.stdin.readline()
"#.to_owned()];
    cfg.restart_delays_ms = vec![25];
    let (client, _events) = AppServerClient::new(cfg, None);
    client.start().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let reached_fourth_start = loop {
        if std::fs::read_to_string(dir.join("runs.txt"))
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .is_some_and(|count| count >= 4)
        {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
        thread::sleep(Duration::from_millis(20));
    };
    client.stop();
    let _ = std::fs::remove_dir_all(dir);
    assert!(
        reached_fourth_start,
        "handshake did not restore restart budget"
    );
}

#[test]
fn fake_codex_crash_triggers_bounded_backoff_restart() {
    let Some(python) = find_python() else {
        return;
    };
    let dir = temp_dir("fake-crash");
    let script = dir.join("crash_once.py");
    let counter_file = dir.join("runs.txt");
    std::fs::write(
        &script,
        format!(
            r"
import pathlib, sys
p = pathlib.Path({:?})
count = int(p.read_text()) if p.exists() else 0
p.write_text(str(count + 1))
sys.exit(1)
",
            counter_file.to_string_lossy()
        ),
    )
    .unwrap();

    let mut cfg = AppServerConfig::new(&python);
    cfg.arguments = vec!["-u".to_owned(), script.to_string_lossy().into_owned()];
    cfg.restart_delays_ms = vec![30, 30];

    let (client, _rx) = AppServerClient::new(cfg, None);
    client.start().unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if client.restart_attempt_count() == 2 {
            let runs: usize = std::fs::read_to_string(&counter_file)
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(0);
            if runs >= 3 {
                break;
            }
        }
        thread::sleep(Duration::from_millis(25));
    }

    // Brief settle to ensure restarts remain bounded at 2 (initial + 2 restarts = 3 runs)
    thread::sleep(Duration::from_millis(120));
    assert_eq!(client.restart_attempt_count(), 2);
    let runs: usize = std::fs::read_to_string(&counter_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(runs, 3);

    client.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restricted_http_rejects_redirects_and_never_retries() {
    for status in [301, 302, 307, 308] {
        let resp = format!(
            "HTTP/1.1 {status} Redirect\r\nLocation: http://127.0.0.1:9/evil\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let (base, hits, server) =
            spawn_one_shot_http_server(vec![resp.into_bytes()], Duration::ZERO);
        let client = RestrictedHttpClient::with_insecure_loopback();
        let err = client
            .get(
                &format!("{base}/feed"),
                &[],
                HttpSecurityPolicy::update_feed(),
                true,
            )
            .unwrap_err();
        assert!(matches!(
            err,
            HttpError::RedirectRejected { status: s, .. } if s == status
        ));
        assert_eq!(hits.load(Ordering::Acquire), 1);
        let _ = server.join();
    }

    // 503 is returned as-is with exact 1 request (zero automatic retries)
    let resp =
        b"HTTP/1.1 503 Unavailable\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy".to_vec();
    let (base, hits, server) = spawn_one_shot_http_server(vec![resp], Duration::ZERO);
    let client = RestrictedHttpClient::with_insecure_loopback();
    let res = client
        .get(
            &format!("{base}/status"),
            &[],
            HttpSecurityPolicy::update_feed(),
            true,
        )
        .unwrap();
    assert_eq!(res.status, 503);
    assert_eq!(hits.load(Ordering::Acquire), 1);
    let _ = server.join();
}

#[test]
fn restricted_http_rejects_oversized_content_length_and_streaming_body() {
    let client = RestrictedHttpClient::with_insecure_loopback();
    let policy = HttpSecurityPolicy {
        connect_timeout: Duration::from_secs(2),
        read_timeout: Duration::from_secs(2),
        total_timeout: Duration::from_secs(5),
        max_response_bytes: 32,
        allow_insecure_loopback: true,
    };

    // Case 1: Content-Length header exceeds limit
    let body = vec![b'a'; 64];
    let mut raw = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    raw.extend_from_slice(&body);
    let (base, _, server) = spawn_one_shot_http_server(vec![raw], Duration::ZERO);
    let err = client
        .get(&format!("{base}/big"), &[], policy, true)
        .unwrap_err();
    assert!(matches!(err, HttpError::ResponseTooLarge { limit: 32 }));
    let _ = server.join();

    // Case 2: No Content-Length header (connection-delimited stream exceeds limit)
    let mut raw_stream = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
    raw_stream.extend_from_slice(&[b'b'; 128]);
    let (base, _, server) = spawn_one_shot_http_server(vec![raw_stream], Duration::ZERO);
    let err = client
        .get(&format!("{base}/stream"), &[], policy, true)
        .unwrap_err();
    assert!(matches!(err, HttpError::ResponseTooLarge { limit: 32 }));
    let _ = server.join();
}

#[test]
fn restricted_http_enforces_read_timeout_and_https_only_default() {
    // Default client rejects plain http://
    let prod_client = RestrictedHttpClient::new();
    let err = prod_client
        .get(
            "http://127.0.0.1:8080/updates.json",
            &[],
            HttpSecurityPolicy::update_feed(),
            true,
        )
        .unwrap_err();
    assert!(matches!(err, HttpError::InvalidUrl(_)));

    // Stalled server triggers explicit Timeout
    let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_vec();
    let (base, hits, server) = spawn_one_shot_http_server(vec![resp], Duration::from_millis(600));
    let client = RestrictedHttpClient::with_insecure_loopback();
    let fast_timeout = HttpSecurityPolicy {
        connect_timeout: Duration::from_millis(200),
        read_timeout: Duration::from_millis(150),
        total_timeout: Duration::from_millis(250),
        max_response_bytes: 1024,
        allow_insecure_loopback: true,
    };
    let err = client
        .get(&format!("{base}/slow"), &[], fast_timeout, true)
        .unwrap_err();
    assert!(matches!(err, HttpError::Timeout(_)), "got {err:?}");
    assert_eq!(hits.load(Ordering::Acquire), 1);
    let _ = server.join();
}

#[test]
fn bark_push_and_update_feed_enforce_security_contracts() {
    let client = RestrictedHttpClient::with_insecure_loopback();

    // Oversized request payload (>3000B) is rejected locally without touching the network
    assert_eq!(
        client.send_bark_push("http://127.0.0.1:1/push", &vec![b'x'; 3001]),
        BarkResponse::Rejected
    );

    // Bark accepted vs business error vs redirect
    let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\n{\"code\":200}"
        .to_vec();
    let bad_biz =
        b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\n{\"code\":400}"
            .to_vec();
    let redirect = b"HTTP/1.1 302 Found\r\nLocation: https://evil.example/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
    let (base, hits, server) =
        spawn_one_shot_http_server(vec![ok, bad_biz, redirect], Duration::ZERO);
    assert_eq!(
        client.send_bark_push(&format!("{base}/push"), br#"{"device_key":"k"}"#),
        BarkResponse::Accepted
    );
    assert_eq!(
        client.send_bark_push(&format!("{base}/push"), br#"{"device_key":"k"}"#),
        BarkResponse::Rejected
    );
    assert_eq!(
        client.send_bark_push(&format!("{base}/push"), br#"{"device_key":"k"}"#),
        BarkResponse::Rejected
    );
    assert_eq!(hits.load(Ordering::Acquire), 3);
    let _ = server.join();

    // UpdateFeed 200 + ETag -> 304 cached reuse
    let feed_json = br#"{"schemaVersion":1,"stable":{"macos-arm64":{"version":"2.0.0","minOS":"14.0","releaseNotesURL":"https://github.com/JaceHwang/QuotaBar/releases/tag/v2.0.0"}}}"#;
    let r200 = [
        format!(
            "HTTP/1.1 200 OK\r\nETag: \"v2\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            feed_json.len()
        )
        .into_bytes(),
        feed_json.to_vec(),
    ]
    .concat();
    let r304 = b"HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n".to_vec();
    let (base, _, server) = spawn_one_shot_http_server(vec![r200, r304], Duration::ZERO);

    let first = client
        .fetch_update_feed(
            &format!("{base}/updates.json"),
            None,
            None,
            "macos-arm64",
            "1.7.0",
            "15.0.0",
            false,
        )
        .unwrap();
    assert_eq!(first.status, 200);
    assert_eq!(first.etag.as_deref(), Some("\"v2\""));
    assert_eq!(
        first.selection.release.as_ref().map(|r| r.version.as_str()),
        Some("2.0.0")
    );

    let second = client
        .fetch_update_feed(
            &format!("{base}/updates.json"),
            first.etag.as_deref(),
            Some(&first.raw_body),
            "macos-arm64",
            "1.7.0",
            "15.0.0",
            false,
        )
        .unwrap();
    assert_eq!(second.status, 304);
    assert_eq!(
        second
            .selection
            .release
            .as_ref()
            .map(|r| r.version.as_str()),
        Some("2.0.0")
    );
    let _ = server.join();
}

#[test]
fn download_asset_supports_range_resume_416_fallback_and_cancel() {
    let dir = temp_dir("download");
    let full_body = vec![7_u8; 131_072];
    let prefix = &full_body[..65_536];
    let remainder = &full_body[65_536..];
    let digest = sha256_hex(&full_body);

    // 206 partial resume
    let mut r206 = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 65536-131071/131072\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        remainder.len()
    )
    .into_bytes();
    r206.extend_from_slice(remainder);
    let (base, _, server) = spawn_one_shot_http_server(vec![r206], Duration::ZERO);

    let dest = dir.join("test.dmg");
    std::fs::write(&dest, prefix).unwrap();
    let asset = UpdateAsset {
        name: "test.dmg".to_owned(),
        url: format!("{base}/test.dmg"),
        size: full_body.len() as u64,
        sha256: digest.clone(),
    };
    let client = RestrictedHttpClient::with_insecure_loopback();
    let mut progress_points = Vec::new();
    client
        .download_asset(&asset, &dest, None, &mut |n| progress_points.push(n))
        .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), full_body);
    assert_eq!(
        progress_points.last().copied(),
        Some(full_body.len() as u64)
    );
    let _ = server.join();

    // 416 fallback restarts cleanly from 0
    let r416 =
        b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec();
    let mut r200 = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        full_body.len()
    )
    .into_bytes();
    r200.extend_from_slice(&full_body);
    let (base, _, server) = spawn_one_shot_http_server(vec![r416, r200], Duration::ZERO);
    let dest2 = dir.join("fallback.dmg");
    std::fs::write(&dest2, vec![1_u8; 4096]).unwrap();
    let asset2 = UpdateAsset {
        name: "fallback.dmg".to_owned(),
        url: format!("{base}/fallback.dmg"),
        size: full_body.len() as u64,
        sha256: digest,
    };
    client
        .download_asset(&asset2, &dest2, None, &mut |_| {})
        .unwrap();
    assert_eq!(std::fs::read(&dest2).unwrap(), full_body);
    let _ = server.join();

    // Pre-cancelled flag aborts immediately
    let cancel = AtomicBool::new(true);
    let err = client
        .download_asset(
            &asset2,
            &dir.join("cancelled.dmg"),
            Some(&cancel),
            &mut |_| {},
        )
        .unwrap_err();
    assert!(matches!(err, HttpError::Cancelled));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unresponsive_fake_codex_child_is_terminated_cleanly_on_stop() {
    let Some(python) = find_python() else {
        return;
    };
    let dir = temp_dir("fake-hang");
    let script = dir.join("hang.py");
    let pid_file = dir.join("child.pid");
    std::fs::write(
        &script,
        format!(
            r"
import os, pathlib, signal, time
pathlib.Path({:?}).write_text(str(os.getpid()))
while True:
    time.sleep(0.2)
",
            pid_file.to_string_lossy()
        ),
    )
    .unwrap();

    let mut cfg = AppServerConfig::new(&python);
    cfg.arguments = vec!["-u".to_owned(), script.to_string_lossy().into_owned()];
    cfg.restart_delays_ms = vec![];
    cfg.shutdown_grace_ms = 100;

    let (client, _rx) = AppServerClient::new(cfg, None);
    client.start().unwrap();

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && !pid_file.exists() {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(pid_file.exists(), "child process never wrote its PID");

    let stop_started = Instant::now();
    client.stop();
    assert!(!client.is_running());
    assert!(
        stop_started.elapsed() < Duration::from_secs(4),
        "stop took too long to terminate unresponsive child"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn download_asset_rejects_bad_range_gzip_encoding_and_bad_digest() {
    let dir = temp_dir("download-guards");
    let full_body = vec![9_u8; 65_536];
    let prefix = &full_body[..32_768];
    let digest = sha256_hex(&full_body);
    let client = RestrictedHttpClient::with_insecure_loopback();

    // Bad Content-Range leaves prefix untouched
    let mut bad_range = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-65535/65536\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        prefix.len()
    )
    .into_bytes();
    bad_range.extend_from_slice(prefix);
    let (base, _, server) = spawn_one_shot_http_server(vec![bad_range], Duration::ZERO);
    let dest = dir.join("bad-range.dmg");
    std::fs::write(&dest, prefix).unwrap();
    let asset = UpdateAsset {
        name: "bad-range.dmg".to_owned(),
        url: format!("{base}/bad-range.dmg"),
        size: full_body.len() as u64,
        sha256: digest.clone(),
    };
    let err = client
        .download_asset(&asset, &dest, None, &mut |_| {})
        .unwrap_err();
    assert!(matches!(err, HttpError::BadResponse { status: 206, .. }));
    assert_eq!(std::fs::read(&dest).unwrap(), prefix);
    let _ = server.join();

    // Non-identity Content-Encoding rejected
    let mut gzip_resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        full_body.len()
    )
    .into_bytes();
    gzip_resp.extend_from_slice(&full_body);
    let (base, _, server) = spawn_one_shot_http_server(vec![gzip_resp], Duration::ZERO);
    let dest2 = dir.join("gzip.dmg");
    let asset2 = UpdateAsset {
        name: "gzip.dmg".to_owned(),
        url: format!("{base}/gzip.dmg"),
        size: full_body.len() as u64,
        sha256: digest,
    };
    let err = client
        .download_asset(&asset2, &dest2, None, &mut |_| {})
        .unwrap_err();
    assert!(matches!(err, HttpError::BadResponse { status: 200, .. }));
    let _ = server.join();

    // SHA-256 mismatch removes corrupt file
    let mut bad_digest_resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        full_body.len()
    )
    .into_bytes();
    bad_digest_resp.extend_from_slice(&full_body);
    let (base, _, server) = spawn_one_shot_http_server(vec![bad_digest_resp], Duration::ZERO);
    let dest3 = dir.join("bad-sha.dmg");
    let asset3 = UpdateAsset {
        name: "bad-sha.dmg".to_owned(),
        url: format!("{base}/bad-sha.dmg"),
        size: full_body.len() as u64,
        sha256: "0".repeat(64),
    };
    let err = client
        .download_asset(&asset3, &dest3, None, &mut |_| {})
        .unwrap_err();
    assert!(matches!(err, HttpError::Release(_)));
    assert!(!dest3.exists(), "corrupt download must be deleted");
    let _ = server.join();

    let _ = std::fs::remove_dir_all(&dir);
}
