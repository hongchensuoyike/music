//! Minimal Cloudflare R2 S3 client: SigV4, path-style requests and JSON manifests.
//!
//! Only the handful of operations this app needs are implemented: HEAD/PUT bucket,
//! GET/PUT/DELETE object and GET/PUT `library.json`. Requests carry a SHA-256 payload
//! hash and are signed with the R2 API token's access key pair.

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
            bucket: settings.bucket.clone(),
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
    pub created_bucket: bool,
    pub created_library: bool,
    pub library: Library,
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

    /// Ensures the project bucket exists and reads its `library.json` marker. When the
    /// marker is missing, the caller owns creating it (so a failed first upload/adoption
    /// leaves the bucket unmarked and the next attempt can retry).
    pub fn ensure_project(&self) -> Result<Project, R2Error> {
        let mut created_bucket = false;
        match self.head_bucket() {
            Ok(()) => {}
            Err(R2Error::NotFound) => {
                self.create_bucket()?;
                created_bucket = true;
            }
            Err(error) => return Err(error),
        }

        match self.get_library()? {
            Some(library) => Ok(Project {
                created_bucket,
                created_library: false,
                library,
            }),
            None => Ok(Project {
                created_bucket,
                created_library: true,
                library: Library::default(),
            }),
        }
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

    pub fn put_library(&self, library: &Library) -> Result<(), R2Error> {
        let bytes =
            serde_json::to_vec_pretty(library).map_err(|e| R2Error::BadResponse(e.to_string()))?;
        self.put_object("library.json", &bytes, "application/json")?;
        Ok(())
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

    pub fn put_object(&self, key: &str, bytes: &[u8], content_type: &str) -> Result<(), R2Error> {
        let response = self.send(
            Method::Put,
            Some(key),
            Some(bytes),
            Some(content_type),
            None,
            0,
        )?;
        match response.status {
            200..=299 => Ok(()),
            401 => Err(R2Error::Auth),
            403 => Err(R2Error::Forbidden),
            413 => Err(R2Error::TooLarge),
            other => Err(map_status(other, &response.body)),
        }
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

    fn send(
        &self,
        method: Method,
        key: Option<&str>,
        body: Option<&[u8]>,
        content_type: Option<&str>,
        _extra: Option<(&str, &str)>,
        read_limit: u64,
    ) -> Result<Response, R2Error> {
        let path = match key {
            Some(key) => format!("/{}/{}", self.config.bucket, encode_key(key)),
            None => format!("/{}", self.config.bucket),
        };
        let url = format!("{}://{}{}", self.config.scheme, self.config.host, path);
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
            "",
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
        })
    }
}

#[derive(Clone, Copy)]
enum Method {
    Get,
    Head,
    Put,
    Delete,
}

impl Method {
    fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }
}

struct Response {
    status: u16,
    body: Vec<u8>,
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

    /// Exercises the request/response flow (methods, path, body and manifest round trip)
    /// against a tiny in-process S3 shim. SigV4 itself is covered by the AWS vector above.
    #[test]
    fn round_trips_objects_against_a_local_s3_shim() {
        use std::collections::BTreeMap;
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let store: Arc<Mutex<BTreeMap<String, Vec<u8>>>> = Arc::new(Mutex::new(BTreeMap::new()));
        let shared = store.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 2048];
                loop {
                    let Ok(n) = stream.read(&mut chunk) else {
                        break;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let Some(head_end) = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
                else {
                    continue;
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
                let mut lines = head.lines();
                let mut parts = lines.next().unwrap_or("").split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");
                let mut length = 0usize;
                for line in lines {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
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
                let key = path.trim_start_matches('/').to_string();
                let (status, payload): (u16, Vec<u8>) = match method {
                    "HEAD" => {
                        if shared.lock().unwrap().contains_key(&key) {
                            (200, Vec::new())
                        } else {
                            (404, Vec::new())
                        }
                    }
                    "PUT" => {
                        shared.lock().unwrap().insert(key, body);
                        (200, Vec::new())
                    }
                    "GET" => match shared.lock().unwrap().get(&key).cloned() {
                        Some(bytes) => (200, bytes),
                        None => (404, Vec::new()),
                    },
                    "DELETE" => {
                        shared.lock().unwrap().remove(&key);
                        (204, Vec::new())
                    }
                    _ => (405, Vec::new()),
                };
                let reason = match status {
                    200 => "OK",
                    204 => "No Content",
                    404 => "Not Found",
                    _ => "Error",
                };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.write_all(&payload);
            }
        });

        let settings = crate::model::settings::Settings {
            account: format!("http://127.0.0.1:{port}"),
            access_key: "test-access".into(),
            secret_key: "test-secret".into(),
            bucket: "rune-music".into(),
            volume: 0.85,
            ..Default::default()
        };
        let client = R2Client::new(R2Config::from_settings(&settings).unwrap());
        let project = client.ensure_project().unwrap();
        assert!(project.created_bucket);
        assert!(project.created_library);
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
}
