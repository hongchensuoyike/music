//! Minimal Cloudflare R2 S3 client: SigV4, path-style requests and JSON manifests.
//!
//! Only the handful of operations this app needs are implemented: HEAD/PUT bucket,
//! HEAD/GET/PUT/DELETE object, multipart upload, LIST and GET/PUT `library.json`. Requests
//! carry a SHA-256 payload hash and are signed with the R2 API token's access key pair.
//!
//! Every request here is idempotent, so a connection the route drops is tried again with the
//! same bytes and a fresh signature; a body past a few megabytes goes up in parts, so a reset
//! costs one part instead of the whole recording.
//!
//! Every response's `ETag` is kept: it is the version token a device compares against the
//! one it stored when it last wrote or read the manifest, so a refresh that changes nothing
//! costs one HEAD and no download.

use std::io::Read;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

use crate::cache;
use crate::model::settings::Settings;
use crate::model::song::Library;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const READ_TIMEOUT: Duration = Duration::from_secs(45);
const JSON_LIMIT: u64 = 16 << 20;
/// A route that resets a request, or a 5xx, gets another attempt: the request is idempotent,
/// and each attempt is signed again so a slow round never outlives its signature.
const ATTEMPTS: u32 = 3;
const RETRY_BACKOFF: Duration = Duration::from_millis(600);
/// A long body is what a resetting route damages, so anything past this size goes up in
/// parts. S3 and R2 require every part but the last to be at least 5 MiB.
const PART_BYTES: usize = 8 << 20;
const MULTIPART_ABOVE: usize = 16 << 20;

#[derive(Clone)]
pub struct R2Config {
    pub scheme: String,
    pub host: String,
    pub access_key: String,
    pub secret_key: String,
    pub bucket: String,
}

impl std::fmt::Debug for R2Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("R2Config")
            .field("scheme", &self.scheme)
            .field("host", &self.host)
            .field("access_key", &"<redacted>")
            .field("secret_key", &"<redacted>")
            .field("bucket", &self.bucket)
            .finish()
    }
}

impl R2Config {
    pub fn from_settings(settings: &Settings) -> Result<Self, R2Error> {
        settings.validate().map_err(|e| R2Error::Config(e.into()))?;
        let host = settings.host();
        if host.is_empty() {
            return Err(R2Error::Config(crate::t!("r2.empty_account").into()));
        }
        Ok(Self {
            scheme: settings.scheme().to_string(),
            host,
            access_key: settings.access_key.clone(),
            secret_key: settings.secret_key.clone(),
            bucket: crate::model::settings::BUCKET.to_string(),
        })
    }
}

#[derive(Clone, Debug)]
pub enum R2Error {
    Config(String),
    Network(String),
    Auth,
    Forbidden,
    CreateDenied,
    NotFound,
    Conflict,
    RateLimited,
    Server(u16),
    TooLarge,
    BadResponse(String),
}

impl std::fmt::Display for R2Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(m) => write!(f, "{m}"),
            Self::Network(m) => f.write_str(&crate::tf!("r2.network", &[("error", m)])),
            Self::Auth => f.write_str(crate::t!("r2.auth")),
            Self::Forbidden => f.write_str(crate::t!("r2.forbidden")),
            Self::CreateDenied => f.write_str(crate::t!("r2.create_denied")),
            Self::NotFound => f.write_str(crate::t!("r2.not_found")),
            Self::Conflict => f.write_str(crate::t!("r2.conflict")),
            Self::RateLimited => f.write_str(crate::t!("r2.rate")),
            Self::Server(code) => f.write_str(&crate::tf!("r2.server", &[("code", code)])),
            Self::TooLarge => f.write_str(crate::t!("r2.too_large")),
            Self::BadResponse(m) => f.write_str(&crate::tf!("r2.bad_response", &[("error", m)])),
        }
    }
}

impl std::error::Error for R2Error {}

pub struct R2Client {
    config: R2Config,
    agent: ureq::Agent,
}

#[derive(Debug)]
pub struct Project {
    pub library: Library,
}

/// One entry of an S3 `ListObjectsV2` answer.
#[derive(Clone, Debug)]
pub struct Listed {
    pub key: String,
    pub size: u64,
    /// Read for the per-asset refresh that compares a listed version against the one it
    /// cached; `recover_library` only needs the keys.
    #[allow(dead_code)]
    pub etag: Option<String>,
}

fn build_agent() -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(READ_TIMEOUT)
        .timeout_write(READ_TIMEOUT);
    // A TUN-mode VPN needs nothing, but many China setups expose an HTTP proxy. Honour
    // the conventional variables so a system that only sets one still reaches R2.
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(value) = std::env::var(key) {
            if let Ok(proxy) = ureq::Proxy::new(&value) {
                builder = builder.proxy(proxy);
                break;
            }
        }
    }
    builder.build()
}

impl R2Client {
    pub fn new(config: R2Config) -> Self {
        let agent = build_agent();
        Self { config, agent }
    }

    /// Creates the project bucket when it does not exist. Returns whether it was created.
    pub fn ensure_bucket(&self) -> Result<bool, R2Error> {
        match self.head_bucket() {
            Ok(()) => Ok(false),
            Err(R2Error::NotFound) => {
                self.create_bucket()?;
                Ok(true)
            }
            Err(error) => Err(error),
        }
    }

    /// Ensures the project bucket exists and reads its `library.json` marker. When the
    /// marker is missing, the caller owns creating it (so a failed first upload/adoption
    /// leaves the bucket unmarked and the next attempt can retry).
    pub fn ensure_project(&self) -> Result<Project, R2Error> {
        self.ensure_bucket()?;
        let library = self.get_library()?.unwrap_or_default();
        Ok(Project { library })
    }

    pub fn head_bucket(&self) -> Result<(), R2Error> {
        let response = self.send(Method::Head, None, None, None, None, 0)?;
        match response.status {
            200..=299 => Ok(()),
            404 => Err(R2Error::NotFound),
            401 => Err(R2Error::Auth),
            403 => Err(R2Error::Forbidden),
            other => Err(map_status(other, &response.body)),
        }
    }

    fn create_bucket(&self) -> Result<(), R2Error> {
        let response = self.send(Method::Put, None, Some(&[]), None, None, 0)?;
        match response.status {
            200..=299 | 409 => Ok(()),
            401 => Err(R2Error::Auth),
            403 => Err(R2Error::CreateDenied),
            other => Err(map_status(other, &response.body)),
        }
    }

    pub fn get_library(&self) -> Result<Option<Library>, R2Error> {
        match self.get_object("library.json", JSON_LIMIT)? {
            None => Ok(None),
            Some(bytes) => cache::parse_library(&bytes)
                .map(Some)
                .map_err(R2Error::BadResponse),
        }
    }

    /// The manifest and the version token of the bytes that were read. Reading both from one
    /// response keeps the stored token and the stored document from ever disagreeing.
    pub fn get_library_versioned(&self) -> Result<Option<(Library, Option<String>)>, R2Error> {
        let response = self.send(
            Method::Get,
            Some("library.json"),
            None,
            None,
            None,
            JSON_LIMIT,
        )?;
        match response.status {
            200..=299 => cache::parse_library(&response.body)
                .map(|library| Some((library, response.etag)))
                .map_err(R2Error::BadResponse),
            404 => Ok(None),
            401 => Err(R2Error::Auth),
            403 => Err(R2Error::Forbidden),
            416 => Err(R2Error::TooLarge),
            other => Err(map_status(other, &response.body)),
        }
    }

    /// The manifest's version token without downloading it. `None` means no manifest yet.
    pub fn library_version(&self) -> Result<Option<String>, R2Error> {
        self.head_object("library.json")
    }

    /// Writes the manifest and returns the version token the bucket now reports for it, so
    /// the caller can store it and skip the next refresh's download.
    pub fn put_library(&self, library: &Library) -> Result<Option<String>, R2Error> {
        let bytes =
            serde_json::to_vec_pretty(library).map_err(|e| R2Error::BadResponse(e.to_string()))?;
        self.put_object("library.json", &bytes, "application/json")
    }

    pub fn get_object(&self, key: &str, max: u64) -> Result<Option<Vec<u8>>, R2Error> {
        let response = self.send(Method::Get, Some(key), None, None, None, max)?;
        match response.status {
            200..=299 => Ok(Some(response.body)),
            404 => Ok(None),
            401 => Err(R2Error::Auth),
            403 => Err(R2Error::Forbidden),
            416 => Err(R2Error::TooLarge),
            other => Err(map_status(other, &response.body)),
        }
    }

    /// An object's version token, or `None` when it does not exist.
    pub fn head_object(&self, key: &str) -> Result<Option<String>, R2Error> {
        let response = self.send(Method::Head, Some(key), None, None, None, 0)?;
        match response.status {
            200..=299 => Ok(response.etag),
            404 => Ok(None),
            401 => Err(R2Error::Auth),
            403 => Err(R2Error::Forbidden),
            other => Err(map_status(other, &response.body)),
        }
    }

    /// Writes an object and returns the ETag R2 assigned to it. A body past the multipart
    /// threshold goes up in parts; its composite ETag is not a value this app reads back.
    pub fn put_object(
        &self,
        key: &str,
        bytes: &[u8],
        content_type: &str,
    ) -> Result<Option<String>, R2Error> {
        self.put_object_reported(key, bytes, content_type, &mut |_| {})
    }

    /// The same write, calling `sent` with the number of bytes home after each part, so a
    /// page can show how far a slow upload has come.
    pub fn put_object_reported(
        &self,
        key: &str,
        bytes: &[u8],
        content_type: &str,
        sent: &mut dyn FnMut(u64),
    ) -> Result<Option<String>, R2Error> {
        if bytes.len() <= MULTIPART_ABOVE {
            let etag = self.put_whole(key, bytes, content_type)?;
            sent(bytes.len() as u64);
            return Ok(etag);
        }
        self.put_in_parts(key, bytes, content_type, sent)
    }

    fn put_whole(
        &self,
        key: &str,
        bytes: &[u8],
        content_type: &str,
    ) -> Result<Option<String>, R2Error> {
        let response = self.send(
            Method::Put,
            Some(key),
            Some(bytes),
            Some(content_type),
            None,
            0,
        )?;
        match response.status {
            200..=299 => Ok(response.etag),
            401 => Err(R2Error::Auth),
            403 => Err(R2Error::Forbidden),
            413 => Err(R2Error::TooLarge),
            other => Err(map_status(other, &response.body)),
        }
    }

    /// S3 multipart upload: open a session, send the body part by part, then close it. A part
    /// that fails abandons the session, so a half-written object never appears in the bucket.
    fn put_in_parts(
        &self,
        key: &str,
        bytes: &[u8],
        content_type: &str,
        sent: &mut dyn FnMut(u64),
    ) -> Result<Option<String>, R2Error> {
        let opened = self.send(
            Method::Post,
            Some(key),
            Some(&[]),
            Some(content_type),
            Some("uploads="),
            JSON_LIMIT,
        )?;
        if !(200..=299).contains(&opened.status) {
            return Err(map_status(opened.status, &opened.body));
        }
        let opened_body = String::from_utf8_lossy(&opened.body).into_owned();
        let upload_id = xml_field(&opened_body, "UploadId")
            .ok_or_else(|| R2Error::BadResponse("multipart upload id missing".into()))?;

        match self.send_parts(key, bytes, &upload_id, sent) {
            Ok(etags) => self.close_parts(key, &upload_id, &etags),
            Err(error) => {
                self.abandon_parts(key, &upload_id);
                Err(error)
            }
        }
    }

    fn send_parts(
        &self,
        key: &str,
        bytes: &[u8],
        upload_id: &str,
        sent: &mut dyn FnMut(u64),
    ) -> Result<Vec<String>, R2Error> {
        let mut etags = Vec::new();
        let mut offset = 0;
        let mut number = 1;
        while offset < bytes.len() {
            let end = (offset + PART_BYTES).min(bytes.len());
            let query = format!("partNumber={number}&uploadId={}", encode_query(upload_id));
            let response = self.send(
                Method::Put,
                Some(key),
                Some(&bytes[offset..end]),
                None,
                Some(&query),
                0,
            )?;
            match response.status {
                200..=299 => {}
                401 => return Err(R2Error::Auth),
                403 => return Err(R2Error::Forbidden),
                other => return Err(map_status(other, &response.body)),
            }
            let etag = response
                .etag
                .ok_or_else(|| R2Error::BadResponse("multipart part etag missing".into()))?;
            etags.push(etag);
            offset = end;
            number += 1;
            sent(offset as u64);
        }
        Ok(etags)
    }

    fn close_parts(
        &self,
        key: &str,
        upload_id: &str,
        etags: &[String],
    ) -> Result<Option<String>, R2Error> {
        let mut xml = String::from("<CompleteMultipartUpload>");
        for (index, etag) in etags.iter().enumerate() {
            xml.push_str(&format!(
                "<Part><PartNumber>{}</PartNumber><ETag>\"{etag}\"</ETag></Part>",
                index + 1
            ));
        }
        xml.push_str("</CompleteMultipartUpload>");
        let query = format!("uploadId={}", encode_query(upload_id));
        let response = self.send(
            Method::Post,
            Some(key),
            Some(xml.as_bytes()),
            Some("application/xml"),
            Some(&query),
            JSON_LIMIT,
        )?;
        let body = String::from_utf8_lossy(&response.body).into_owned();
        // S3 answers 200 and puts the failure in the body; the object is not there.
        if body.contains("<Error>") {
            return Err(map_status(200, &response.body));
        }
        match response.status {
            200..=299 => Ok(xml_field(&body, "ETag")),
            401 => Err(R2Error::Auth),
            403 => Err(R2Error::Forbidden),
            other => Err(map_status(other, &response.body)),
        }
    }

    /// Best effort: the parts of an abandoned session are invisible and expire on their own,
    /// so a failed abort never becomes the error the user sees.
    fn abandon_parts(&self, key: &str, upload_id: &str) {
        let query = format!("uploadId={}", encode_query(upload_id));
        let _ = self.send(Method::Delete, Some(key), None, None, Some(&query), 0);
    }

    /// Lists every object under `prefix`, following `continuation-token` pages.
    pub fn list_objects(&self, prefix: &str) -> Result<Vec<Listed>, R2Error> {
        const MAX_PAGES: usize = 64;
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..MAX_PAGES {
            // SigV4 canonicalises the query with its parameters sorted by name.
            let mut params = vec![
                ("list-type", "2".to_string()),
                ("prefix", prefix.to_string()),
            ];
            if let Some(token) = &token {
                params.push(("continuation-token", token.clone()));
            }
            params.sort_by(|a, b| a.0.cmp(b.0));
            let query = params
                .iter()
                .map(|(name, value)| format!("{name}={}", encode_query(value)))
                .collect::<Vec<_>>()
                .join("&");
            let response = self.send(Method::Get, None, None, None, Some(&query), JSON_LIMIT)?;
            match response.status {
                200..=299 => {}
                401 => return Err(R2Error::Auth),
                403 => return Err(R2Error::Forbidden),
                other => return Err(map_status(other, &response.body)),
            }
            let body = String::from_utf8_lossy(&response.body).into_owned();
            for block in body.split("<Contents>").skip(1) {
                let Some(key) = xml_field(block, "Key") else {
                    continue;
                };
                out.push(Listed {
                    key,
                    size: xml_field(block, "Size")
                        .and_then(|size| size.parse().ok())
                        .unwrap_or(0),
                    etag: xml_field(block, "ETag").map(|etag| etag.trim_matches('"').to_string()),
                });
            }
            match xml_field(&body, "NextContinuationToken") {
                Some(next) if xml_field(&body, "IsTruncated").as_deref() == Some("true") => {
                    token = Some(next)
                }
                _ => break,
            }
        }
        Ok(out)
    }

    pub fn delete_object(&self, key: &str) -> Result<(), R2Error> {
        let response = self.send(Method::Delete, Some(key), None, None, None, 0)?;
        match response.status {
            200..=299 | 404 => Ok(()),
            401 => Err(R2Error::Auth),
            403 => Err(R2Error::Forbidden),
            other => Err(map_status(other, &response.body)),
        }
    }

    /// Sends a request, trying again when the network drops it or the bucket answers 5xx.
    /// Every request this client makes is idempotent, so the retry re-sends the same bytes.
    fn send(
        &self,
        method: Method,
        key: Option<&str>,
        body: Option<&[u8]>,
        content_type: Option<&str>,
        query: Option<&str>,
        read_limit: u64,
    ) -> Result<Response, R2Error> {
        let mut attempt = 1;
        loop {
            let result = self.send_once(method, key, body, content_type, query, read_limit);
            let retry = match &result {
                Err(R2Error::Network(_)) => true,
                Ok(response) => retryable(response.status),
                Err(_) => false,
            };
            if !retry || attempt >= ATTEMPTS {
                return result;
            }
            // Each attempt is signed inside `send_once`, so a long round never reuses a
            // timestamp that has gone stale.
            std::thread::sleep(RETRY_BACKOFF * attempt);
            attempt += 1;
        }
    }

    fn send_once(
        &self,
        method: Method,
        key: Option<&str>,
        body: Option<&[u8]>,
        content_type: Option<&str>,
        query: Option<&str>,
        read_limit: u64,
    ) -> Result<Response, R2Error> {
        let path = match key {
            Some(key) => format!("/{}/{}", self.config.bucket, encode_key(key)),
            None => format!("/{}", self.config.bucket),
        };
        let query = query.unwrap_or("");
        let url = if query.is_empty() {
            format!("{}://{}{}", self.config.scheme, self.config.host, path)
        } else {
            format!(
                "{}://{}{}?{query}",
                self.config.scheme, self.config.host, path
            )
        };
        let payload = body.unwrap_or(&[]);
        let payload_hash = hex(&Sha256::digest(payload));
        let (amz_date, date) = amz_timestamp(&utc_now());
        let headers: Vec<(&str, String)> = {
            let mut headers = vec![
                ("host", self.config.host.clone()),
                ("x-amz-content-sha256", payload_hash.clone()),
                ("x-amz-date", amz_date.clone()),
            ];
            if let Some(content_type) = content_type {
                headers.push(("content-type", content_type.to_string()));
            }
            headers.sort_by(|a, b| a.0.cmp(b.0));
            headers
        };

        let authorization = authorization(
            method.as_str(),
            &path,
            query,
            &headers,
            &payload_hash,
            &self.config.access_key,
            &self.config.secret_key,
            &amz_date,
            &date,
            "auto",
            "s3",
        );

        let mut request = self.agent.request(method.as_str(), &url);
        for (name, value) in &headers {
            if *name != "host" {
                request = request.set(name, value);
            }
        }
        request = request.set("authorization", &authorization);

        let result = match body {
            Some(bytes) => request.send_bytes(bytes),
            None => request.call(),
        };

        let (status, response) = match result {
            Ok(response) => (response.status(), response),
            Err(ureq::Error::Status(status, response)) => (status, response),
            Err(error) => return Err(R2Error::Network(error.to_string())),
        };

        // The version token has to be read before the body is consumed.
        let etag = response
            .header("etag")
            .map(|etag| etag.trim().trim_matches('"').to_string());

        let mut bytes = Vec::new();
        if read_limit > 0 {
            let limit = read_limit;
            response
                .into_reader()
                .take(limit + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| R2Error::Network(e.to_string()))?;
            if bytes.len() as u64 > limit {
                return Err(R2Error::TooLarge);
            }
        }
        Ok(Response {
            status,
            body: bytes,
            etag,
        })
    }
}

#[derive(Clone, Copy)]
enum Method {
    Get,
    Head,
    Put,
    Post,
    Delete,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Put => "PUT",
            Self::Post => "POST",
            Self::Delete => "DELETE",
        }
    }
}

/// A server-side hiccup is worth another attempt; a 4xx (a wrong key, a missing bucket) is not.
fn retryable(status: u16) -> bool {
    matches!(status, 429 | 500..=599)
}

struct Response {
    status: u16,
    body: Vec<u8>,
    etag: Option<String>,
}

/// The text between `<tag>` and `</tag>`, with the five XML entities S3 escapes.
fn xml_field(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = block.find(&open)? + open.len();
    let end = start + block[start..].find(&close)?;
    let raw = block[start..end].trim();
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        let tail = &rest[index..];
        let (decoded, len) = if tail.starts_with("&amp;") {
            ('&', 5)
        } else if tail.starts_with("&lt;") {
            ('<', 4)
        } else if tail.starts_with("&gt;") {
            ('>', 4)
        } else if tail.starts_with("&quot;") {
            ('"', 6)
        } else if tail.starts_with("&apos;") {
            ('\'', 6)
        } else {
            ('&', 1)
        };
        out.push(decoded);
        rest = &tail[len..];
    }
    out.push_str(rest);
    Some(out)
}

fn map_status(status: u16, body: &[u8]) -> R2Error {
    let detail = String::from_utf8_lossy(body);
    let detail = detail.trim();
    let detail = if detail.len() > 160 {
        format!("{}…", &detail[..160])
    } else {
        detail.to_string()
    };
    match status {
        401 => R2Error::Auth,
        403 => R2Error::Forbidden,
        404 => R2Error::NotFound,
        409 => R2Error::Conflict,
        429 => R2Error::RateLimited,
        500..=599 => R2Error::Server(status),
        _ => R2Error::BadResponse(format!("HTTP {status} {detail}")),
    }
}

#[allow(clippy::too_many_arguments)]
fn authorization(
    method: &str,
    path: &str,
    query: &str,
    headers: &[(&str, String)],
    payload_hash: &str,
    access_key: &str,
    secret: &str,
    amz_date: &str,
    date: &str,
    region: &str,
    service: &str,
) -> String {
    let mut headers: Vec<(String, String)> = headers
        .iter()
        .map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    headers.sort_by(|a, b| a.0.cmp(&b.0));

    let mut canonical_headers = String::new();
    for (name, value) in &headers {
        canonical_headers.push_str(name);
        canonical_headers.push(':');
        canonical_headers.push_str(value);
        canonical_headers.push('\n');
    }
    let signed_headers = headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(";");

    let canonical_request =
        format!("{method}\n{path}\n{query}\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
    let scope = format!("{date}/{region}/{service}/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        hex(&Sha256::digest(canonical_request.as_bytes()))
    );
    let key = signing_key(secret, date, region, service);
    let signature = hex(&hmac(&key, string_to_sign.as_bytes()));
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{scope}, SignedHeaders={signed_headers}, Signature={signature}"
    )
}

fn signing_key(secret: &str, date: &str, region: &str, service: &str) -> Vec<u8> {
    let k_date = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes());
    let k_region = hmac(&k_date, region.as_bytes());
    let k_service = hmac(&k_region, service.as_bytes());
    hmac(&k_service, b"aws4_request")
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Percent-encodes each path segment (RFC 3986 unreserved characters stay as they are).
fn encode_key(key: &str) -> String {
    key.split('/')
        .map(encode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// Percent-encodes a query value. Same rule as a path segment: everything outside the
/// unreserved set is escaped, including `/` and the `+`/`=` of a continuation token.
fn encode_query(value: &str) -> String {
    encode_segment(value)
}

fn encode_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// SigV4 timestamps use the ISO 8601 basic format: no separators inside the time part.
/// `20261210T182345Z` parses; `20261210T18:23:45Z` makes R2 answer
/// `400 InvalidArgument: Date provided in 'x-amz-date' header didn't parse successfully`,
/// which then reads like a credential or bucket problem to the user.
fn amz_timestamp(now: &Utc) -> (String, String) {
    let amz_date = format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    );
    let date = format!("{:04}{:02}{:02}", now.year, now.month, now.day);
    (amz_date, date)
}

struct Utc {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
}

fn utc_now() -> Utc {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    utc_from_unix(secs)
}

fn utc_from_unix(secs: i64) -> Utc {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil-from-days, valid for every date this app will see.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    Utc {
        year,
        month,
        day,
        hour,
        minute,
        second,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_encode_only_what_must_be() {
        assert_eq!(encode_key("songs/abc/audio.mp3"), "songs/abc/audio.mp3");
        assert_eq!(encode_key("a b/中文"), "a%20b/%E4%B8%AD%E6%96%87");
    }

    #[test]
    fn signature_is_deterministic() {
        let key = signing_key("secret", "20260101", "auto", "s3");
        assert_eq!(key.len(), 32);
        assert_eq!(key, signing_key("secret", "20260101", "auto", "s3"));
        assert_ne!(key, signing_key("secret", "20260102", "auto", "s3"));
    }

    /// AWS S3 documentation's GET-object example. If this matches, the canonical
    /// request, string-to-sign and key derivation are all byte-exact.
    #[test]
    fn matches_the_aws_sigv4_worked_example() {
        let payload = hex(&Sha256::digest(b""));
        let headers = vec![
            ("host", "examplebucket.s3.amazonaws.com".to_string()),
            ("range", "bytes=0-9".to_string()),
            ("x-amz-content-sha256", payload.clone()),
            ("x-amz-date", "20130524T000000Z".to_string()),
        ];
        let auth = authorization(
            "GET",
            "/test.txt",
            "",
            &headers,
            &payload,
            "AKIAIOSFODNN7EXAMPLE",
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            "20130524T000000Z",
            "20130524",
            "us-east-1",
            "s3",
        );
        assert_eq!(
            auth,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    /// A tiny in-process S3 shim: HEAD, GET, PUT, DELETE, ListObjectsV2 and a multipart
    /// session act on a map, and every object answers with the same content-addressed ETag
    /// R2 would give it. A bucket that does not exist yet answers 404 until its own PUT
    /// creates it. `failures` drops that many connections first, the way a route that
    /// resets an upload does.
    struct Shim {
        addr: String,
        objects: std::sync::Arc<std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>>,
        failures: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        /// Whether the bucket itself exists; an R2 account starts with none, so a shim
        /// can start empty and let the first connection create it.
        bucket: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    fn etag_of(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    impl Shim {
        fn start() -> Self {
            Self::start_with_bucket(true)
        }

        /// A shim on an account that has no bucket yet.
        fn start_without_bucket() -> Self {
            Self::start_with_bucket(false)
        }

        fn start_with_bucket(bucket: bool) -> Self {
            use std::io::{Read, Write};
            use std::net::TcpListener;
            use std::sync::atomic::AtomicBool;
            use std::sync::Arc;
            use std::sync::Mutex;

            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let objects: Arc<Mutex<std::collections::BTreeMap<String, Vec<u8>>>> =
                Arc::new(Mutex::new(Default::default()));
            let shared = objects.clone();
            // Parts of an open multipart session, by upload id and part number.
            let sessions: Arc<Mutex<std::collections::BTreeMap<String, Vec<(usize, Vec<u8>)>>>> =
                Arc::new(Mutex::new(Default::default()));
            let open = sessions.clone();
            let failures = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let dropped = failures.clone();
            let bucket_exists = Arc::new(AtomicBool::new(bucket));
            let bucket_flag = bucket_exists.clone();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    if dropped.load(std::sync::atomic::Ordering::Relaxed) > 0 {
                        dropped.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                        // Close without an answer: the client sees the connection go away.
                        continue;
                    }
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let mut head_end = None;
                    while let Ok(n) = stream.read(&mut chunk) {
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(index) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            head_end = Some(index + 4);
                            break;
                        }
                    }
                    let Some(head_end) = head_end else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
                    let mut lines = head.lines();
                    let mut request = lines.next().unwrap_or("").split_whitespace();
                    let method = request.next().unwrap_or("").to_string();
                    let target = request.next().unwrap_or("").to_string();
                    let mut length = 0usize;
                    for line in lines {
                        if let Some(value) =
                            line.to_ascii_lowercase().strip_prefix("content-length:")
                        {
                            length = value.trim().parse().unwrap_or(0);
                        }
                    }
                    let mut body = buf[head_end..].to_vec();
                    while body.len() < length {
                        let Ok(n) = stream.read(&mut chunk) else {
                            break;
                        };
                        if n == 0 {
                            break;
                        }
                        body.extend_from_slice(&chunk[..n]);
                    }
                    body.truncate(length);

                    let (path, query) = match target.split_once('?') {
                        Some((path, query)) => (path.to_string(), query.to_string()),
                        None => (target.clone(), String::new()),
                    };
                    let key = path
                        .trim_start_matches('/')
                        .strip_prefix("music/")
                        .unwrap_or("")
                        .to_string();
                    if key.is_empty() && !bucket_flag.load(std::sync::atomic::Ordering::Relaxed) {
                        // No bucket yet: HEAD answers 404, its PUT creates it, anything else
                        // (an object, a list) has nowhere to land.
                        let created = method == "PUT" && query.is_empty();
                        if created {
                            bucket_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        let status = if created { "200 OK" } else { "404 Not Found" };
                        let response = format!(
                            "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = stream.write_all(response.as_bytes());
                        continue;
                    }
                    let (status, payload, response_etag) = match method.as_str() {
                        "POST" if query.starts_with("uploads") => {
                            let id = format!("upload-{}", open.lock().unwrap().len() + 1);
                            open.lock().unwrap().insert(id.clone(), Vec::new());
                            let xml = format!(
                                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
                                 <InitiateMultipartUploadResult><UploadId>{id}</UploadId>\
                                 </InitiateMultipartUploadResult>"
                            );
                            ("200 OK".to_string(), xml.into_bytes(), None)
                        }
                        "POST" if query.starts_with("uploadId=") => {
                            let id = decode_query(query.trim_start_matches("uploadId="));
                            let mut parts = open.lock().unwrap().remove(&id).unwrap_or_default();
                            parts.sort_by_key(|(number, _)| *number);
                            let joined: Vec<u8> =
                                parts.into_iter().flat_map(|(_, bytes)| bytes).collect();
                            shared.lock().unwrap().insert(key.clone(), joined);
                            let xml = String::from(
                                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
                                 <CompleteMultipartUploadResult><ETag>\"done-1\"</ETag>\
                                 </CompleteMultipartUploadResult>",
                            );
                            ("200 OK".to_string(), xml.into_bytes(), None)
                        }
                        "PUT" if query.contains("uploadId=") => {
                            let mut number = 1usize;
                            let mut id = String::new();
                            for param in query.split('&') {
                                if let Some(value) = param.strip_prefix("partNumber=") {
                                    number = value.parse().unwrap_or(1);
                                }
                                if let Some(value) = param.strip_prefix("uploadId=") {
                                    id = decode_query(value);
                                }
                            }
                            open.lock()
                                .unwrap()
                                .entry(id)
                                .or_default()
                                .push((number, body.clone()));
                            ("200 OK".to_string(), Vec::new(), Some(etag_of(&body)))
                        }
                        "PUT" => {
                            shared.lock().unwrap().insert(key.clone(), body.clone());
                            ("200 OK".to_string(), Vec::new(), Some(etag_of(&body)))
                        }
                        "GET" if query.starts_with("list-type=2") => {
                            let prefix = query
                                .split('&')
                                .find_map(|part| part.strip_prefix("prefix="))
                                .map(decode_query)
                                .unwrap_or_default();
                            let mut xml = String::from(
                                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult>\
                                 <IsTruncated>false</IsTruncated>",
                            );
                            let objects = shared.lock().unwrap();
                            for (key, bytes) in objects.iter() {
                                if !key.starts_with(&prefix) {
                                    continue;
                                }
                                xml.push_str(&format!(
                                    "<Contents><Key>{key}</Key><Size>{}</Size><ETag>\"{}\"</ETag></Contents>",
                                    bytes.len(),
                                    etag_of(bytes)
                                ));
                            }
                            xml.push_str("</ListBucketResult>");
                            ("200 OK".to_string(), xml.into_bytes(), None)
                        }
                        "GET" => match shared.lock().unwrap().get(&key) {
                            Some(bytes) => {
                                ("200 OK".to_string(), bytes.clone(), Some(etag_of(bytes)))
                            }
                            None => ("404 Not Found".to_string(), Vec::new(), None),
                        },
                        "HEAD" => {
                            // The bucket itself (an empty key) always exists.
                            if key.is_empty() {
                                ("200 OK".to_string(), Vec::new(), None)
                            } else {
                                match shared.lock().unwrap().get(&key) {
                                    Some(bytes) => {
                                        ("200 OK".to_string(), Vec::new(), Some(etag_of(bytes)))
                                    }
                                    None => ("404 Not Found".to_string(), Vec::new(), None),
                                }
                            }
                        }
                        "DELETE" if query.starts_with("uploadId=") => {
                            let id = decode_query(query.trim_start_matches("uploadId="));
                            open.lock().unwrap().remove(&id);
                            ("204 No Content".to_string(), Vec::new(), None)
                        }
                        "DELETE" => {
                            shared.lock().unwrap().remove(&key);
                            ("204 No Content".to_string(), Vec::new(), None)
                        }
                        _ => ("405 Method Not Allowed".to_string(), Vec::new(), None),
                    };
                    let etag = match &response_etag {
                        Some(etag) => format!("ETag: \"{etag}\"\r\n"),
                        None => String::new(),
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{etag}Connection: close\r\n\r\n",
                        payload.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.write_all(&payload);
                }
            });
            Self {
                addr: format!("http://127.0.0.1:{port}"),
                objects,
                failures,
                bucket: bucket_exists,
            }
        }

        fn settings(&self) -> crate::model::settings::Settings {
            crate::model::settings::Settings {
                account: self.addr.clone(),
                access_key: "test-access".into(),
                secret_key: "test-secret".into(),
                volume: 0.85,
                ..Default::default()
            }
        }

        fn client(&self) -> R2Client {
            R2Client::new(R2Config::from_settings(&self.settings()).unwrap())
        }

        /// Seeds an object the way a previous device would have left it.
        fn put(&self, key: &str, bytes: &[u8]) {
            let key = key.strip_prefix("music/").unwrap_or(key).to_string();
            self.objects.lock().unwrap().insert(key, bytes.to_vec());
        }
    }

    fn decode_query(value: &str) -> String {
        let mut out = String::new();
        let bytes = value.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("00");
                if let Ok(byte) = u8::from_str_radix(hex, 16) {
                    out.push(byte as char);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i] as char);
            i += 1;
        }
        out
    }

    /// Exercises the request/response flow (methods, path, body and manifest round trip)
    /// against the shim. SigV4 itself is covered by the AWS vector above.
    #[test]
    fn round_trips_objects_against_a_local_s3_shim() {
        let shim = Shim::start();
        let client = shim.client();
        let project = client.ensure_project().unwrap();
        assert!(project.library.songs.is_empty());

        client
            .put_object("songs/demo/audio.mp3", b"hello r2", "audio/mpeg")
            .unwrap();
        assert_eq!(
            client
                .get_object("songs/demo/audio.mp3", 1024)
                .unwrap()
                .unwrap(),
            b"hello r2"
        );

        let mut library = Library::default();
        library.songs.push(crate::model::song::Song {
            id: "demo".into(),
            title: "Demo".into(),
            audio_ext: "mp3".into(),
            ..Default::default()
        });
        client.put_library(&library).unwrap();
        let fetched = client.get_library().unwrap().unwrap();
        assert_eq!(fetched.songs.len(), 1);
        assert_eq!(fetched.songs[0].title, "Demo");

        client.delete_object("songs/demo/audio.mp3").unwrap();
        assert!(client
            .get_object("songs/demo/audio.mp3", 1024)
            .unwrap()
            .is_none());
    }

    /// The manifest's ETag is the sync version: a HEAD that matches the stored token skips
    /// the download, and any write hands back a different token.
    #[test]
    fn the_manifest_etag_changes_only_when_it_is_rewritten() {
        let shim = Shim::start();
        let client = shim.client();
        assert!(client.library_version().unwrap().is_none());

        let library = Library::default();
        let written = client.put_library(&library).unwrap();
        assert!(written.is_some(), "a PUT reports the version it created");
        let version = client.library_version().unwrap();
        assert_eq!(version, written);

        let (read, read_version) = client.get_library_versioned().unwrap().unwrap();
        assert!(read.songs.is_empty());
        assert_eq!(read_version, version);

        let mut changed = library.clone();
        changed.songs.push(crate::model::song::Song {
            id: "second".into(),
            title: "Second".into(),
            audio_ext: "mp3".into(),
            ..Default::default()
        });
        client.put_library(&changed).unwrap();
        assert_ne!(
            client.library_version().unwrap(),
            version,
            "rewritten bytes must be visible as a new version"
        );
    }

    #[test]
    fn lists_every_object_under_a_prefix() {
        let shim = Shim::start();
        let client = shim.client();
        shim.put("music/songs/one/audio.mp3", b"1234");
        shim.put("music/songs/two/audio.flac", b"12");
        shim.put("music/other/audio.mp3", b"1");

        let listed = client.list_objects("songs/").unwrap();
        let keys: Vec<&str> = listed.iter().map(|item| item.key.as_str()).collect();
        assert_eq!(keys, ["songs/one/audio.mp3", "songs/two/audio.flac"]);
        assert_eq!(listed[0].size, 4);
        assert!(listed[0].etag.is_some());
    }

    /// A body past the multipart threshold goes up in parts: the object is assembled from
    /// them, and a caller reading progress sees each part land.
    #[test]
    fn uploads_a_large_body_in_parts() {
        let shim = Shim::start();
        let client = shim.client();
        let size = MULTIPART_ABOVE + PART_BYTES / 2;
        let bytes: Vec<u8> = (0..size).map(|index| (index % 251) as u8).collect();
        let mut reported = Vec::new();
        client
            .put_object_reported("songs/big/audio.mp3", &bytes, "audio/mpeg", &mut |sent| {
                reported.push(sent)
            })
            .unwrap();

        assert_eq!(
            shim.objects.lock().unwrap().get("songs/big/audio.mp3"),
            Some(&bytes)
        );
        assert_eq!(
            reported,
            [PART_BYTES as u64, 2 * PART_BYTES as u64, size as u64]
        );
    }

    /// A connection the route drops is tried again instead of failing the round: the request
    /// is idempotent, and the add page never sees a reset the second attempt would have fixed.
    #[test]
    fn retries_a_dropped_connection() {
        let shim = Shim::start();
        let client = shim.client();
        shim.failures.store(2, std::sync::atomic::Ordering::Relaxed);
        client.head_bucket().unwrap();
        assert_eq!(shim.failures.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    /// R2 rejects a timestamp with colons (`400 InvalidArgument`), so the header format
    /// itself is pinned here: compact AWS date, and no separators inside the time.
    #[test]
    fn amz_timestamps_are_compact() {
        let (amz_date, date) = amz_timestamp(&utc_from_unix(0));
        assert_eq!(
            (amz_date.as_str(), date.as_str()),
            ("19700101T000000Z", "19700101")
        );
        let (amz_date, date) = amz_timestamp(&utc_from_unix(1_796_926_934));
        assert_eq!(
            (amz_date.as_str(), date.as_str()),
            ("20261210T182214Z", "20261210")
        );
        assert!(!amz_date.contains(':'));
    }

    #[test]
    fn unix_epoch_is_1970() {
        let utc = utc_from_unix(0);
        assert_eq!(
            (utc.year, utc.month, utc.day, utc.hour, utc.minute, utc.second),
            (1970, 1, 1, 0, 0, 0)
        );
    }

    /// The bucket is the app's own, so a first connection may meet an account that has none.
    /// The round creates it, and a later round leaves an existing one alone.
    #[test]
    fn a_missing_bucket_is_created_on_the_first_connection() {
        let shim = Shim::start_without_bucket();
        let client = shim.client();
        assert!(
            matches!(client.head_bucket(), Err(R2Error::NotFound)),
            "an empty account has no bucket to read"
        );
        assert!(
            client.ensure_bucket().unwrap(),
            "the first round creates it"
        );
        assert!(
            !client.ensure_bucket().unwrap(),
            "a bucket that exists is left alone"
        );
        // And the rest of the first connection lands in the bucket it just created.
        let project = client.ensure_project().unwrap();
        assert!(project.library.songs.is_empty());
        client.put_library(&project.library).unwrap();
        assert!(shim.objects.lock().unwrap().contains_key("library.json"));
    }
}
