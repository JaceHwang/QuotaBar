//! Restricted synchronous HTTPS adapter and high-level network clients.
//!
//! Enforces `QuotaBar`'s strict network security invariants:
//! - No automatic HTTP redirects (`max_redirects = 0`).
//! - Hard response body byte ceiling enforced both on `Content-Length` and while streaming.
//! - Explicit connect, read, and total timeouts.
//! - Zero automatic retries.
//! - HTTPS-only by default (loopback HTTP allowed only when explicitly opted in for local tests).
//! - Lightweight synchronous TLS via OS-native trust stores (`Security.framework` / `SChannel`),
//!   with zero `tokio` runtime dependencies.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use quotabar_model::product_links::REPOSITORY_SLUG;
use quotabar_policy::{
    BarkResponse, MAX_PROVENANCE_BYTES, MAX_RELEASE_JSON_BYTES, MAX_TAG_JSON_BYTES,
    TrustedUpdateRelease, UpdateAsset, UpdateFeed, UpdateFeedSelection, allowed_download_redirect,
    verify_provenance_bytes,
};
use quotabar_store::{
    DownloadTransport, StoreError, StoreResult, is_link_or_reparse_point, verify_file_asset,
};
use serde_json::Value;
use ureq::Agent;
use ureq::config::Config;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::error::HttpError;

/// Default maximum response size for `UpdateFeed` JSON (`256 KiB`).
pub const MAX_UPDATE_FEED_BYTES: u64 = 262_144;

/// Default maximum response size for Bark push responses (`64 KiB`).
pub const MAX_BARK_RESPONSE_BYTES: u64 = 65_536;

/// Default maximum payload size for Bark POST requests (`3,000` bytes).
pub const MAX_BARK_REQUEST_BYTES: usize = 3_000;

/// Maximum validated redirect hops allowed for GitHub release CDN downloads.
pub const MAX_DOWNLOAD_REDIRECTS: usize = 10;

/// Explicit security and timeout policy applied to a single HTTP request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpSecurityPolicy {
    /// TCP/TLS connect timeout.
    pub connect_timeout: Duration,
    /// Per-read / response-header timeout.
    pub read_timeout: Duration,
    /// Hard total wall-clock timeout for the entire request.
    pub total_timeout: Duration,
    /// Maximum response body size in bytes.
    pub max_response_bytes: u64,
    /// Allows `http://` strictly for loopback hosts (`127.0.0.1`, `[::1]`, `localhost`) in tests.
    pub allow_insecure_loopback: bool,
}

impl HttpSecurityPolicy {
    /// Default policy for fetching `updates.json` (`15s` connect/read, `20s` total, `256 KiB`).
    #[must_use]
    pub const fn update_feed() -> Self {
        Self {
            connect_timeout: Duration::from_secs(15),
            read_timeout: Duration::from_secs(15),
            total_timeout: Duration::from_secs(20),
            max_response_bytes: MAX_UPDATE_FEED_BYTES,
            allow_insecure_loopback: false,
        }
    }

    /// Default policy for Bark push delivery (`10s` connect/read/total, `64 KiB`).
    #[must_use]
    pub const fn bark_push() -> Self {
        Self {
            connect_timeout: Duration::from_secs(10),
            read_timeout: Duration::from_secs(10),
            total_timeout: Duration::from_secs(10),
            max_response_bytes: MAX_BARK_RESPONSE_BYTES,
            allow_insecure_loopback: false,
        }
    }

    /// Default policy for GitHub release metadata (`30s` connect/read, `60s` total).
    #[must_use]
    pub const fn release_metadata(max_response_bytes: u64) -> Self {
        Self {
            connect_timeout: Duration::from_secs(30),
            read_timeout: Duration::from_secs(30),
            total_timeout: Duration::from_secs(60),
            max_response_bytes,
            allow_insecure_loopback: false,
        }
    }

    /// Default policy for streaming release asset downloads (`30s` connect/read, `900s` total).
    #[must_use]
    pub const fn release_download(max_response_bytes: u64) -> Self {
        Self {
            connect_timeout: Duration::from_secs(30),
            read_timeout: Duration::from_secs(30),
            total_timeout: Duration::from_mins(15),
            max_response_bytes,
            allow_insecure_loopback: false,
        }
    }
}

/// Completed buffered HTTP response from [`RestrictedHttpClient`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// Lowercased response header map.
    pub headers: BTreeMap<String, String>,
    /// Bounded response body bytes.
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// Looks up a response header case-insensitively.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

/// One-shot cancellation state for an interruptible download.
#[derive(Debug, Default)]
pub struct DownloadCancellation {
    cancelled: AtomicBool,
    agent: Mutex<Option<Agent>>,
}

impl DownloadCancellation {
    /// Signals cancellation and shuts down connections to wake blocked reads.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(agent) = self
            .agent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            agent.shutdown();
        }
    }
}

/// Restricted synchronous HTTPS client that never auto-redirects or auto-retries.
#[derive(Debug, Default, Clone)]
pub struct RestrictedHttpClient {
    allow_insecure_loopback: bool,
}

impl RestrictedHttpClient {
    /// Creates a production HTTPS-only client.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            allow_insecure_loopback: false,
        }
    }

    /// Creates a client permitting loopback `http://127.0.0.1` / `http://[::1]` for local tests.
    #[must_use]
    pub const fn with_insecure_loopback() -> Self {
        Self {
            allow_insecure_loopback: true,
        }
    }

    /// Executes a single HTTP `GET` request with zero automatic redirects and zero retries.
    ///
    /// # Errors
    /// Returns [`HttpError`] on URL policy violation, timeout, redirect (if `reject_redirects`),
    /// response size overflow, or transport failure.
    pub fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        policy: HttpSecurityPolicy,
        reject_redirects: bool,
    ) -> Result<HttpResponse, HttpError> {
        let effective = self.effective_policy(policy);
        validate_url(url, effective.allow_insecure_loopback)?;
        let agent = build_agent(effective);
        let mut req = agent.get(url);
        for &(key, value) in headers {
            req = req.header(key, value);
        }
        let response = req.call().map_err(map_ureq_error)?;
        read_buffered_response(response, effective.max_response_bytes, reject_redirects)
    }

    /// Executes a single HTTP `POST` request with zero automatic redirects and zero retries.
    ///
    /// # Errors
    /// Returns [`HttpError`] on URL policy violation, timeout, redirect, size overflow, or transport failure.
    pub fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        policy: HttpSecurityPolicy,
        reject_redirects: bool,
    ) -> Result<HttpResponse, HttpError> {
        let effective = self.effective_policy(policy);
        validate_url(url, effective.allow_insecure_loopback)?;
        let agent = build_agent(effective);
        let mut req = agent.post(url);
        for &(key, value) in headers {
            req = req.header(key, value);
        }
        let response = req.send(body).map_err(map_ureq_error)?;
        read_buffered_response(response, effective.max_response_bytes, reject_redirects)
    }

    /// Fetches and selects updates from `endpoint` (`updates.json`) with ETag/304 support.
    ///
    /// # Errors
    /// Returns [`HttpError`] on redirect, non-200/304 status, oversized payload, timeout, or invalid feed.
    #[allow(clippy::too_many_arguments)]
    pub fn fetch_update_feed(
        &self,
        endpoint: &str,
        etag: Option<&str>,
        cached_body: Option<&[u8]>,
        platform: &str,
        current_version: &str,
        os_version: &str,
        allow_beta: bool,
    ) -> Result<UpdateFeedFetchResult, HttpError> {
        let mut headers: Vec<(&str, &str)> = vec![("User-Agent", "QuotaBar")];
        if let Some(tag) = etag {
            headers.push(("If-None-Match", tag));
        }
        let response = self.get(endpoint, &headers, HttpSecurityPolicy::update_feed(), true)?;
        let (body, new_etag) = if response.status == 304 {
            let Some(cached) = cached_body else {
                return Err(HttpError::BadResponse {
                    status: 304,
                    message: "Received 304 without cached feed body".to_owned(),
                });
            };
            (cached.to_vec(), etag.map(str::to_owned))
        } else if response.status == 200 {
            let next_etag = response.header("etag").map(str::to_owned);
            (response.body, next_etag)
        } else {
            return Err(HttpError::BadResponse {
                status: response.status,
                message: "Unexpected update feed status".to_owned(),
            });
        };

        let selection =
            UpdateFeed::select(&body, platform, current_version, os_version, allow_beta)?;
        Ok(UpdateFeedFetchResult {
            status: response.status,
            etag: new_etag,
            raw_body: body,
            selection,
        })
    }

    /// Sends a Bark JSON payload (`<= 3000` bytes) and classifies the result.
    ///
    /// Never follows redirects, enforces the `64 KiB` response cap and `10s` timeout.
    #[must_use]
    pub fn send_bark_push(&self, endpoint: &str, payload: &[u8]) -> BarkResponse {
        if payload.len() > MAX_BARK_REQUEST_BYTES {
            return BarkResponse::Rejected;
        }
        let headers = [("Content-Type", "application/json")];
        match self.post(
            endpoint,
            &headers,
            payload,
            HttpSecurityPolicy::bark_push(),
            true,
        ) {
            Ok(resp) => BarkResponse::classify(resp.status, &resp.body),
            Err(
                HttpError::RedirectRejected { .. }
                | HttpError::ResponseTooLarge { .. }
                | HttpError::InvalidUrl(_),
            ) => BarkResponse::Rejected,
            Err(_) => BarkResponse::Unknown,
        }
    }

    /// Fetches GitHub API metadata for a trusted release or tag without following redirects.
    ///
    /// # Errors
    /// Returns [`HttpError`] if the URL is outside the trusted GitHub repository API, redirected,
    /// non-200, oversized, or unreachable.
    pub fn fetch_release_metadata(&self, url: &str, limit: u64) -> Result<Vec<u8>, HttpError> {
        if !self.allow_insecure_loopback {
            validate_github_api_url(url)?;
        }
        let headers = [
            ("User-Agent", "QuotaBar"),
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ];
        let resp = self.get(
            url,
            &headers,
            HttpSecurityPolicy::release_metadata(limit),
            true,
        )?;
        if resp.status != 200 {
            return Err(HttpError::BadResponse {
                status: resp.status,
                message: "Unexpected GitHub metadata status".to_owned(),
            });
        }
        Ok(resp.body)
    }

    /// Resolves a trusted release from GitHub release + tag APIs (following up to 2 annotated tag hops).
    ///
    /// # Errors
    /// Returns [`HttpError`] if metadata fetch or [`TrustedUpdateRelease::parse`] fails.
    pub fn resolve_trusted_release(
        &self,
        version: &str,
        platform: &str,
        current_version: &str,
        allow_beta: bool,
    ) -> Result<TrustedUpdateRelease, HttpError> {
        let release_url =
            format!("https://api.github.com/repos/{REPOSITORY_SLUG}/releases/tags/v{version}");
        let release_bytes = self.fetch_release_metadata(
            &release_url,
            u64::try_from(MAX_RELEASE_JSON_BYTES).unwrap_or(2 * 1024 * 1024),
        )?;
        let tag_url =
            format!("https://api.github.com/repos/{REPOSITORY_SLUG}/git/ref/tags/v{version}");
        let tag_limit = u64::try_from(MAX_TAG_JSON_BYTES).unwrap_or(1024 * 1024);
        let mut tag_bytes = self.fetch_release_metadata(&tag_url, tag_limit)?;
        for _ in 0..2 {
            let value: Value = serde_json::from_slice(&tag_bytes)
                .map_err(|err| HttpError::Release(err.to_string()))?;
            let obj = value.get("object").and_then(Value::as_object);
            let obj_type = obj.and_then(|o| o.get("type")).and_then(Value::as_str);
            if obj_type == Some("commit") {
                break;
            }
            let sha = obj.and_then(|o| o.get("sha")).and_then(Value::as_str);
            if obj_type != Some("tag")
                || sha.is_none_or(|s| !quotabar_model::is_lowercase_hex(s, 40))
            {
                return Err(HttpError::Release("Invalid Git tag reference".to_owned()));
            }
            let Some(sha) = sha else {
                return Err(HttpError::Release("Missing Git tag SHA".to_owned()));
            };
            let next_url = format!("https://api.github.com/repos/{REPOSITORY_SLUG}/git/tags/{sha}");
            tag_bytes = self.fetch_release_metadata(&next_url, tag_limit)?;
        }
        let release_str =
            String::from_utf8(release_bytes).map_err(|err| HttpError::Release(err.to_string()))?;
        let tag_str =
            String::from_utf8(tag_bytes).map_err(|err| HttpError::Release(err.to_string()))?;
        let release = TrustedUpdateRelease::parse(
            &release_str,
            &tag_str,
            version,
            platform,
            current_version,
            allow_beta,
        )?;
        Ok(release)
    }

    /// Downloads `asset` into `destination` with validated redirects, `Range` resume,
    /// `416` fallback, streaming byte limit, cancellation, and SHA-256 verification.
    ///
    /// # Errors
    /// Returns [`HttpError`] on URL/redirect/range/encoding/digest violations, cancellation, or I/O error.
    pub fn download_asset(
        &self,
        asset: &UpdateAsset,
        destination: &Path,
        cancel_flag: Option<&AtomicBool>,
        on_progress: &mut dyn FnMut(u64),
    ) -> Result<(), HttpError> {
        let agent =
            build_agent(self.effective_policy(HttpSecurityPolicy::release_download(asset.size)));
        self.download_asset_with_agent(asset, destination, cancel_flag, on_progress, &agent)
    }

    /// Downloads using a dedicated HTTP agent that cancellation can shut down.
    ///
    /// # Errors
    /// Returns download validation, transport, or cancellation errors.
    pub fn download_asset_interruptible(
        &self,
        asset: &UpdateAsset,
        destination: &Path,
        cancellation: &DownloadCancellation,
        on_progress: &mut dyn FnMut(u64),
    ) -> Result<(), HttpError> {
        let agent =
            build_agent(self.effective_policy(HttpSecurityPolicy::release_download(asset.size)));
        {
            let mut active = cancellation
                .agent
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            check_cancelled(Some(&cancellation.cancelled))?;
            if active.is_some() {
                return Err(HttpError::Transport(
                    "Download handle is already in use".to_owned(),
                ));
            }
            *active = Some(agent.clone());
        }
        let result = self.download_asset_with_agent(
            asset,
            destination,
            Some(&cancellation.cancelled),
            on_progress,
            &agent,
        );
        cancellation
            .agent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        check_cancelled(Some(&cancellation.cancelled))?;
        result
    }

    #[allow(clippy::too_many_lines)]
    fn download_asset_with_agent(
        &self,
        asset: &UpdateAsset,
        destination: &Path,
        cancel_flag: Option<&AtomicBool>,
        on_progress: &mut dyn FnMut(u64),
        agent: &Agent,
    ) -> Result<(), HttpError> {
        if !self.allow_insecure_loopback {
            validate_release_asset_url(&asset.url)?;
        }
        check_cancelled(cancel_flag)?;
        if is_link_or_reparse_point(destination)? {
            return Err(HttpError::Io(
                "Refusing to write to symbolic link".to_owned(),
            ));
        }

        let mut offset = match fs::metadata(destination) {
            Ok(meta) => meta.len(),
            Err(_) => 0,
        };
        if offset > asset.size {
            offset = 0;
        }
        if offset == asset.size {
            if verify_file_asset(destination, asset).is_ok() {
                on_progress(offset);
                return Ok(());
            }
            let _ = fs::remove_file(destination);
            offset = 0;
        }

        for attempt in 0..=1_u8 {
            check_cancelled(cancel_flag)?;
            let range_header = (offset > 0).then(|| format!("bytes={offset}-"));
            let response = self.open_validated_download_stream(
                &asset.url,
                range_header.as_deref(),
                agent,
                cancel_flag,
            )?;

            let status = response.status().as_u16();
            if status == 416 && offset > 0 && attempt == 0 {
                offset = 0;
                continue;
            }

            let encoding = response
                .headers()
                .get("content-encoding")
                .and_then(|v| v.to_str().ok())
                .map_or_else(|| "identity".to_owned(), str::to_ascii_lowercase);
            if encoding != "identity" {
                return Err(HttpError::BadResponse {
                    status,
                    message: format!("Unsupported Content-Encoding: {encoding}"),
                });
            }

            if status == 206 {
                let expected_range = format!(
                    "bytes {}-{}/{}",
                    offset,
                    asset.size.saturating_sub(1),
                    asset.size
                );
                let actual_range = response
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_ascii_lowercase);
                if offset == 0 || actual_range.as_deref() != Some(expected_range.as_str()) {
                    return Err(HttpError::BadResponse {
                        status,
                        message: "Content-Range mismatch on partial response".to_owned(),
                    });
                }
            } else if status == 200 {
                offset = 0;
            } else {
                return Err(HttpError::BadResponse {
                    status,
                    message: "Unexpected download status".to_owned(),
                });
            }

            let remaining = asset.size.saturating_sub(offset);
            if let Some(content_len) = parse_content_length(&response)
                && content_len > remaining
            {
                return Err(HttpError::ResponseTooLarge { limit: asset.size });
            }

            if is_link_or_reparse_point(destination)? {
                return Err(HttpError::Io(
                    "Refusing to write to symbolic link".to_owned(),
                ));
            }

            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(offset == 0)
                .open(destination)?;
            if offset > 0 {
                let end = file.seek(SeekFrom::End(0))?;
                if end != offset {
                    return Err(HttpError::Io(
                        "Resumed file length changed unexpectedly".to_owned(),
                    ));
                }
            }

            let mut reader = response.into_body().into_reader();
            let mut buf = vec![0_u8; 65_536];
            let mut received = offset;
            on_progress(received);
            loop {
                check_cancelled(cancel_flag)?;
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                let next_received = received.saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
                if next_received > asset.size {
                    return Err(HttpError::ResponseTooLarge { limit: asset.size });
                }
                file.write_all(&buf[..n])?;
                received = next_received;
                on_progress(received);
            }
            file.flush()?;
            drop(file);

            if received != asset.size {
                return Err(HttpError::Transport(
                    "Download truncated before expected size".to_owned(),
                ));
            }
            check_cancelled(cancel_flag)?;
            if verify_file_asset(destination, asset).is_err() {
                let _ = fs::remove_file(destination);
                return Err(HttpError::Release(
                    "Downloaded asset failed SHA-256 verification".to_owned(),
                ));
            }
            on_progress(received);
            return Ok(());
        }

        Err(HttpError::BadResponse {
            status: 416,
            message: "Download failed after 416 reset".to_owned(),
        })
    }

    /// Verifies a downloaded provenance file against `release` and the 1 MiB cap.
    ///
    /// # Errors
    /// Returns [`HttpError`] if the file is too large or fails provenance validation.
    pub fn verify_provenance_file(
        path: &Path,
        release: &TrustedUpdateRelease,
    ) -> Result<(), HttpError> {
        let len = fs::metadata(path)?.len();
        if len > MAX_PROVENANCE_BYTES {
            return Err(HttpError::ResponseTooLarge {
                limit: MAX_PROVENANCE_BYTES,
            });
        }
        let bytes = fs::read(path)?;
        verify_provenance_bytes(&bytes, release)?;
        Ok(())
    }

    fn open_validated_download_stream(
        &self,
        initial_url: &str,
        range_header: Option<&str>,
        agent: &Agent,
        cancel_flag: Option<&AtomicBool>,
    ) -> Result<ureq::http::Response<ureq::Body>, HttpError> {
        let mut current_url = initial_url.to_owned();

        for hop in 0..=MAX_DOWNLOAD_REDIRECTS {
            check_cancelled(cancel_flag)?;
            validate_url(&current_url, self.allow_insecure_loopback)?;
            let mut req = agent
                .get(&current_url)
                .header("User-Agent", "QuotaBar")
                .header("Accept-Encoding", "identity");
            if let Some(range) = range_header {
                req = req.header("Range", range);
            }
            let response = req.call().map_err(map_ureq_error)?;
            let status = response.status().as_u16();
            if is_redirect_status(status) {
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                if hop == MAX_DOWNLOAD_REDIRECTS {
                    return Err(HttpError::TooManyRedirects);
                }
                let Some(next) = location else {
                    return Err(HttpError::RedirectRejected {
                        status,
                        location: None,
                    });
                };
                if !self.allow_insecure_loopback && !allowed_download_redirect(&next) {
                    return Err(HttpError::RedirectRejected {
                        status,
                        location: Some(next),
                    });
                }
                if self.allow_insecure_loopback
                    && !is_loopback_http_url(&next)
                    && !allowed_download_redirect(&next)
                {
                    return Err(HttpError::RedirectRejected {
                        status,
                        location: Some(next),
                    });
                }
                current_url = next;
                continue;
            }
            return Ok(response);
        }

        Err(HttpError::TooManyRedirects)
    }

    const fn effective_policy(&self, mut policy: HttpSecurityPolicy) -> HttpSecurityPolicy {
        if self.allow_insecure_loopback {
            policy.allow_insecure_loopback = true;
        }
        policy
    }
}

/// Result of fetching and parsing `updates.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateFeedFetchResult {
    /// HTTP status code (`200` or `304`).
    pub status: u16,
    /// Optional `ETag` header returned by the server.
    pub etag: Option<String>,
    /// Raw JSON body (either newly fetched or reused from cache on `304`).
    pub raw_body: Vec<u8>,
    /// Selected release and beta-channel diagnostics.
    pub selection: UpdateFeedSelection,
}

/// Adapter bridging [`RestrictedHttpClient`] to [`quotabar_store::DownloadTransport`].
pub struct RestrictedUpdateTransport {
    client: RestrictedHttpClient,
    cancel_flag: Option<Arc<AtomicBool>>,
}

impl RestrictedUpdateTransport {
    /// Creates a new transport backed by `client`.
    #[must_use]
    pub const fn new(client: RestrictedHttpClient, cancel_flag: Option<Arc<AtomicBool>>) -> Self {
        Self {
            client,
            cancel_flag,
        }
    }
}

impl DownloadTransport for RestrictedUpdateTransport {
    fn download(
        &mut self,
        asset: &UpdateAsset,
        destination: &Path,
        on_progress: &mut dyn FnMut(u64),
    ) -> StoreResult<()> {
        self.client
            .download_asset(asset, destination, self.cancel_flag.as_deref(), on_progress)
            .map_err(|err| StoreError::io(err.to_string()))
    }
}

fn build_agent(policy: HttpSecurityPolicy) -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let config = Config::builder()
        .tls_config(tls)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(policy.connect_timeout))
        .timeout_recv_response(Some(policy.read_timeout))
        .timeout_recv_body(Some(policy.read_timeout))
        .timeout_global(Some(policy.total_timeout))
        .build();
    Agent::new_with_config(config)
}

fn read_buffered_response(
    response: ureq::http::Response<ureq::Body>,
    max_bytes: u64,
    reject_redirects: bool,
) -> Result<HttpResponse, HttpError> {
    let status = response.status().as_u16();
    let mut headers = BTreeMap::new();
    for (name, value) in response.headers() {
        if let Ok(text) = value.to_str() {
            headers.insert(name.as_str().to_ascii_lowercase(), text.to_owned());
        }
    }

    if reject_redirects && is_redirect_status(status) {
        return Err(HttpError::RedirectRejected {
            status,
            location: headers.get("location").cloned(),
        });
    }

    if let Some(content_len) = parse_content_length(&response)
        && content_len > max_bytes
    {
        return Err(HttpError::ResponseTooLarge { limit: max_bytes });
    }

    let mut body = Vec::new();
    let mut reader = response.into_body().into_reader();
    let mut chunk = [0_u8; 16_384];
    loop {
        let n = reader.read(&mut chunk).map_err(|err| {
            if err.kind() == std::io::ErrorKind::TimedOut
                || err.kind() == std::io::ErrorKind::WouldBlock
            {
                HttpError::Timeout(err.to_string())
            } else {
                HttpError::Transport(err.to_string())
            }
        })?;
        if n == 0 {
            break;
        }
        let next_len = u64::try_from(body.len().saturating_add(n)).unwrap_or(u64::MAX);
        if next_len > max_bytes {
            return Err(HttpError::ResponseTooLarge { limit: max_bytes });
        }
        body.extend_from_slice(&chunk[..n]);
    }

    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn parse_content_length(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

const fn is_redirect_status(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn validate_url(url: &str, allow_insecure_loopback: bool) -> Result<(), HttpError> {
    if let Some(rest) = url.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return Err(HttpError::InvalidUrl(
                "URL must contain a valid host without credentials".to_owned(),
            ));
        }
        return Ok(());
    }
    if allow_insecure_loopback && is_loopback_http_url(url) {
        return Ok(());
    }
    Err(HttpError::InvalidUrl(
        "Only HTTPS URLs are permitted".to_owned(),
    ))
}

fn is_loopback_http_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    authority == "127.0.0.1"
        || authority.starts_with("127.0.0.1:")
        || authority == "[::1]"
        || authority.starts_with("[::1]:")
        || authority == "localhost"
        || authority.starts_with("localhost:")
}

fn validate_github_api_url(url: &str) -> Result<(), HttpError> {
    let expected_prefix = format!("https://api.github.com/repos/{REPOSITORY_SLUG}/");
    if !url.starts_with(&expected_prefix)
        || url.contains('?')
        || url.contains('#')
        || url.contains('@')
    {
        return Err(HttpError::InvalidUrl(
            "Metadata URL must target the trusted GitHub repository API".to_owned(),
        ));
    }
    Ok(())
}

fn validate_release_asset_url(url: &str) -> Result<(), HttpError> {
    let expected_prefix = format!("https://github.com/{REPOSITORY_SLUG}/releases/download/");
    if !url.starts_with(&expected_prefix)
        || url.contains('?')
        || url.contains('#')
        || !allowed_download_redirect(url)
    {
        return Err(HttpError::InvalidUrl(
            "Asset URL must target trusted GitHub release downloads".to_owned(),
        ));
    }
    Ok(())
}

fn check_cancelled(cancel_flag: Option<&AtomicBool>) -> Result<(), HttpError> {
    if cancel_flag.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        return Err(HttpError::Cancelled);
    }
    Ok(())
}

fn map_ureq_error(err: ureq::Error) -> HttpError {
    match err {
        ureq::Error::Timeout(kind) => HttpError::Timeout(format!("{kind:?}")),
        ureq::Error::Io(io_err)
            if io_err.kind() == std::io::ErrorKind::TimedOut
                || io_err.kind() == std::io::ErrorKind::WouldBlock =>
        {
            HttpError::Timeout(io_err.to_string())
        }
        other => HttpError::Transport(other.to_string()),
    }
}
