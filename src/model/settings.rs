//! Non-secret UI settings plus the R2 credential. The credential file is written with
//! owner-only permissions on Unix; on Windows it lives in the user's app-data directory.

use std::path::Path;

use serde::{Deserialize, Serialize};

pub const DEFAULT_BUCKET: &str = "rune-music";
pub const DEFAULT_VOLUME: f32 = 0.85;

fn default_bucket() -> String {
    DEFAULT_BUCKET.into()
}

fn default_volume() -> f32 {
    DEFAULT_VOLUME
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    /// Account ID (`abc123…`) or a full S3 endpoint
    /// (`https://abc123.r2.cloudflarestorage.com`), whichever the user pastes.
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub access_key: String,
    #[serde(default)]
    pub secret_key: String,
    #[serde(default = "default_bucket")]
    pub bucket: String,
    #[serde(default = "default_volume")]
    pub volume: f32,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("account", &self.account)
            .field("access_key", &"<redacted>")
            .field("secret_key", &"<redacted>")
            .field("bucket", &self.bucket)
            .field("volume", &self.volume)
            .finish()
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            account: String::new(),
            access_key: String::new(),
            secret_key: String::new(),
            bucket: default_bucket(),
            volume: default_volume(),
        }
    }
}

impl Settings {
    pub fn normalize(&mut self) {
        self.account = self.account.trim().trim_end_matches('/').to_string();
        self.access_key = self.access_key.trim().to_string();
        self.secret_key = self.secret_key.trim().to_string();
        self.bucket = self.bucket.trim().to_ascii_lowercase();
        if self.bucket.is_empty() {
            self.bucket = default_bucket();
        }
        self.volume = if self.volume.is_finite() {
            self.volume.clamp(0.0, 1.0)
        } else {
            DEFAULT_VOLUME
        };
    }

    pub fn is_configured(&self) -> bool {
        !self.account.is_empty()
            && !self.access_key.is_empty()
            && !self.secret_key.is_empty()
            && self.bucket_error().is_none()
    }

    /// `http` only when the user pasted an explicit `http://` endpoint (a local S3
    /// shim or a self-hosted gateway); R2 always uses `https`.
    pub fn scheme(&self) -> &'static str {
        if self
            .account
            .trim()
            .to_ascii_lowercase()
            .starts_with("http://")
        {
            "http"
        } else {
            "https"
        }
    }

    /// The host part of the S3 endpoint. A pasted URL and a bare account ID both work.
    pub fn host(&self) -> String {
        let raw = self.account.trim().trim_end_matches('/');
        let without_scheme = raw
            .strip_prefix("https://")
            .or_else(|| raw.strip_prefix("http://"))
            .unwrap_or(raw);
        let host = without_scheme.split('/').next().unwrap_or("").trim();
        if host.is_empty() {
            String::new()
        } else if host.contains('.') {
            host.to_string()
        } else {
            format!("{host}.r2.cloudflarestorage.com")
        }
    }

    pub fn bucket_error(&self) -> Option<&'static str> {
        let b = self.bucket.trim();
        if b.len() < 3 || b.len() > 63 {
            return Some("存储桶名称需为 3–63 个字符");
        }
        if b.starts_with('-') || b.ends_with('-') {
            return Some("存储桶名称不能以 - 开头或结尾");
        }
        if !b
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        {
            return Some("存储桶名称只能包含小写字母、数字和 -");
        }
        None
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.account.trim().is_empty() {
            return Err("请填写账户 ID 或 S3 Endpoint");
        }
        if self.access_key.trim().is_empty() {
            return Err("请填写 Access Key ID");
        }
        if self.secret_key.trim().is_empty() {
            return Err("请填写 Secret Access Key");
        }
        if let Some(error) = self.bucket_error() {
            return Err(error);
        }
        Ok(())
    }
}

pub fn load(path: &Path) -> Settings {
    let Ok(bytes) = std::fs::read(path) else {
        return Settings::default();
    };
    let mut settings: Settings = serde_json::from_slice(&bytes).unwrap_or_default();
    settings.normalize();
    settings
}

/// Write-then-rename so a crash cannot leave half a credential file behind.
pub fn save(path: &Path, settings: &Settings) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| "没有配置目录".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("无法创建配置目录：{e}"))?;
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, &bytes).map_err(|e| format!("无法写入设置：{e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(windows)]
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    let result = std::fs::rename(&tmp, path).map_err(|e| format!("无法保存设置：{e}"));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_accepts_id_or_url() {
        let mut s = Settings {
            account: "abc123".into(),
            ..Default::default()
        };
        assert_eq!(s.host(), "abc123.r2.cloudflarestorage.com");
        s.account = "https://abc123.r2.cloudflarestorage.com/".into();
        assert_eq!(s.host(), "abc123.r2.cloudflarestorage.com");
    }

    #[test]
    fn bucket_names_are_checked() {
        let mut s = Settings::default();
        assert!(s.bucket_error().is_none());
        s.bucket = "Bad Name".into();
        assert!(s.bucket_error().is_some());
        s.bucket = "ab".into();
        assert!(s.bucket_error().is_some());
    }
}
