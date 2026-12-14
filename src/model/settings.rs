//! The app's settings file: layout, playback and appearance, plus the R2 account.
//!
//! The bucket is not a setting: it is `BUCKET`, the app's own store.
//!
//! The access key and the secret are **not** in it. They live in the operating system's vault
//! (`crate::vault`), and the two fields here are read-only remnants: a file written by an older
//! build carried them in the clear, and the first launch moves that pair into the vault.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The bucket this app reads and writes. It is part of the app, not a field the user fills in:
/// the settings page asks for the account and its API token only. A bucket that is missing is
/// created on the first connection and initialised with this app's manifest marker.
pub const BUCKET: &str = "music";
pub const DEFAULT_VOLUME: f32 = 0.85;

/// Song rows and the bottom navigation are the two pieces of the phone layout that a user
/// actually wants to tune. Both are plain points, saved with the rest of the settings.
pub const ROW_H_MIN: i32 = 56;
pub const ROW_H_MAX: i32 = 104;
pub const DEFAULT_ROW_H: i32 = 60;
pub const NAV_H_MIN: i32 = 50;
pub const NAV_H_MAX: i32 = 84;
pub const DEFAULT_NAV_H: i32 = 65;
/// The distance from the window top (or the desktop titlebar's bottom edge) to the page
/// content. The platform safe area is deliberately not added on top: this value is the one
/// and only control, so what the slider says is exactly where the content starts.
///
/// `None` means "use the platform's default": 20 pt on an Android phone, 50 pt on an iPhone
/// (its status bar and Dynamic Island need the extra room), 0 on a desktop window or a tablet.
/// Touching the slider stores an explicit value and stops following the form factor.
pub const TOP_PAD_MIN: i32 = 0;
pub const TOP_PAD_MAX: i32 = 200;
pub const DEFAULT_TOP_PAD_PHONE: i32 = 20;
pub const DEFAULT_TOP_PAD_IOS: i32 = 50;

/// The top distance a device starts with before the slider is touched.
pub fn default_top_pad(phone: bool, ios: bool) -> i32 {
    if !phone {
        0
    } else if ios {
        DEFAULT_TOP_PAD_IOS
    } else {
        DEFAULT_TOP_PAD_PHONE
    }
}
/// Vertical shift of the bottom bar's icons; positive moves them down.
pub const NAV_CONTENT_Y_MIN: i32 = -16;
pub const NAV_CONTENT_Y_MAX: i32 = 16;

/// The appearance choice. Serialized as `"system"` / `"light"` / `"dark"`, so the file stays
/// readable and a value can be edited by hand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// How playback continues when a song ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    /// After the last song, play the first one again.
    #[default]
    All,
    /// Replay the song that just ended.
    One,
    /// Play the library in order and stop after the last song.
    Off,
}

impl RepeatMode {
    /// The mode the control switches to when tapped: list, then one, then off.
    pub fn next(self) -> Self {
        match self {
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
            RepeatMode::Off => RepeatMode::All,
        }
    }
}

impl Appearance {
    pub fn index(self) -> usize {
        match self {
            Appearance::System => 0,
            Appearance::Light => 1,
            Appearance::Dark => 2,
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Appearance::Light,
            2 => Appearance::Dark,
            _ => Appearance::System,
        }
    }

    pub fn dark(self, system_dark: bool) -> bool {
        match self {
            Appearance::System => system_dark,
            Appearance::Light => false,
            Appearance::Dark => true,
        }
    }
}

fn default_row_h() -> i32 {
    DEFAULT_ROW_H
}

fn default_nav_h() -> i32 {
    DEFAULT_NAV_H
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
    /// The R2 access key id and secret access key, as typed on the settings page.
    ///
    /// They are read from this file but never written to it: `crate::vault` keeps the pair in
    /// the operating system's vault. The fields stay on `Settings` so a sync, upload or edit job
    /// carries the pair to its worker without touching the store again, and so a file written by
    /// an older build still opens — the plaintext pair it holds is moved into the vault on the
    /// first launch and the file is rewritten without it.
    #[serde(default, skip_serializing)]
    pub access_key: String,
    #[serde(default, skip_serializing)]
    pub secret_key: String,
    /// The chosen UI language: empty means "follow the system", otherwise a BCP 47 tag
    /// such as `en` or `zh-CN`.
    #[serde(default)]
    pub language: String,
    #[serde(default = "default_volume")]
    pub volume: f32,
    /// The playback repeat mode; the library plays in order by default.
    #[serde(default)]
    pub repeat: RepeatMode,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default = "default_row_h")]
    pub row_h: i32,
    #[serde(default = "default_nav_h")]
    pub nav_h: i32,
    #[serde(default)]
    pub nav_content_y: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_pad: Option<i32>,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("account", &self.account)
            .field("access_key", &"<redacted>")
            .field("secret_key", &"<redacted>")
            .field("language", &self.language)
            .field("volume", &self.volume)
            .field("repeat", &self.repeat)
            .field("appearance", &self.appearance)
            .field("row_h", &self.row_h)
            .field("nav_h", &self.nav_h)
            .field("nav_content_y", &self.nav_content_y)
            .field("top_pad", &self.top_pad)
            .finish()
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            account: String::new(),
            access_key: String::new(),
            secret_key: String::new(),
            language: String::new(),
            volume: default_volume(),
            repeat: RepeatMode::default(),
            appearance: Appearance::System,
            row_h: default_row_h(),
            nav_h: default_nav_h(),
            nav_content_y: 0,
            top_pad: None,
        }
    }
}

impl Settings {
    pub fn normalize(&mut self) {
        self.account = self.account.trim().trim_end_matches('/').to_string();
        self.access_key = self.access_key.trim().to_string();
        self.secret_key = self.secret_key.trim().to_string();
        self.language = self.language.trim().to_string();
        self.volume = if self.volume.is_finite() {
            self.volume.clamp(0.0, 1.0)
        } else {
            DEFAULT_VOLUME
        };
        self.row_h = self.row_h.clamp(ROW_H_MIN, ROW_H_MAX);
        self.nav_h = self.nav_h.clamp(NAV_H_MIN, NAV_H_MAX);
        self.nav_content_y = self
            .nav_content_y
            .clamp(NAV_CONTENT_Y_MIN, NAV_CONTENT_Y_MAX);
        if let Some(px) = &mut self.top_pad {
            *px = (*px).clamp(TOP_PAD_MIN, TOP_PAD_MAX);
        }
    }

    pub fn is_configured(&self) -> bool {
        !self.account.is_empty() && !self.access_key.is_empty() && !self.secret_key.is_empty()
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

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.account.trim().is_empty() {
            return Err(crate::t!("error.need_account"));
        }
        if self.access_key.trim().is_empty() {
            return Err(crate::t!("error.need_access"));
        }
        if self.secret_key.trim().is_empty() {
            return Err(crate::t!("error.need_secret"));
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

/// Write-then-rename so a crash cannot leave half a settings file behind. The write never
/// includes the credential: `access_key` and `secret_key` are skip-serialized.
pub fn save(path: &Path, settings: &Settings) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| crate::t!("error.no_config_dir").to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| crate::tf!("error.create_config_dir", &[("error", &e)]))?;
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, &bytes)
        .map_err(|e| crate::tf!("error.write_settings", &[("error", &e)]))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(windows)]
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    let result = std::fs::rename(&tmp, path)
        .map_err(|e| crate::tf!("error.save_settings", &[("error", &e)]));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_file_never_carries_the_r2_pair() {
        let mut s = Settings {
            account: "abc123".into(),
            access_key: "access".into(),
            secret_key: "secret".into(),
            ..Settings::default()
        };
        s.normalize();
        let file = serde_json::to_string(&s).unwrap();
        assert!(
            !file.contains("access_key") && !file.contains("secret_key"),
            "the pair belongs to the vault, not the file: {file}"
        );
        assert!(
            file.contains("abc123"),
            "the account is not a secret: {file}"
        );
        // A file an older build wrote still opens with its pair, so a launch moves it into the
        // vault instead of making the user type it again.
        let legacy = r#"{"account":"abc123","access_key":"access","secret_key":"secret"}"#;
        let loaded: Settings = serde_json::from_str(legacy).unwrap();
        assert_eq!(loaded.account, "abc123");
        assert_eq!(loaded.access_key, "access");
        assert_eq!(loaded.secret_key, "secret");
    }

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
    fn appearance_maps_indexes_and_follows_the_system() {
        assert_eq!(Appearance::from_index(0), Appearance::System);
        assert_eq!(Appearance::from_index(1), Appearance::Light);
        assert_eq!(Appearance::from_index(2), Appearance::Dark);
        assert_eq!(Appearance::from_index(99), Appearance::System);
        for (choice, index) in [
            (Appearance::System, 0),
            (Appearance::Light, 1),
            (Appearance::Dark, 2),
        ] {
            assert_eq!(choice.index(), index);
        }
        assert!(Appearance::System.dark(true));
        assert!(!Appearance::System.dark(false));
        assert!(Appearance::Dark.dark(false));
        assert!(!Appearance::Light.dark(true));
    }

    #[test]
    fn layout_values_are_clamped_on_load() {
        let mut s = Settings::default();
        assert_eq!((s.row_h, s.nav_h), (DEFAULT_ROW_H, DEFAULT_NAV_H));
        assert!(s.top_pad.is_none());
        assert_eq!(s.nav_content_y, 0);
        s.row_h = 10;
        s.nav_h = 1_000;
        s.nav_content_y = 1_000;
        s.top_pad = Some(1_000);
        s.normalize();
        assert_eq!(s.row_h, ROW_H_MIN);
        assert_eq!(s.nav_h, NAV_H_MAX);
        assert_eq!(s.nav_content_y, NAV_CONTENT_Y_MAX);
        assert_eq!(s.top_pad, Some(TOP_PAD_MAX));
    }

    #[test]
    fn repeat_mode_cycles_and_reads_old_settings_as_repeat_all() {
        assert_eq!(RepeatMode::default(), RepeatMode::All);
        assert_eq!(RepeatMode::All.next(), RepeatMode::One);
        assert_eq!(RepeatMode::One.next(), RepeatMode::Off);
        assert_eq!(RepeatMode::Off.next(), RepeatMode::All);

        // A file an older build wrote still opened a bucket by name; the name is the app's
        // now, so that field is simply ignored.
        let legacy: Settings = serde_json::from_str(r#"{"bucket":"rune-music"}"#).unwrap();
        assert_eq!(legacy.repeat, RepeatMode::All);
        let json = serde_json::to_string(&Settings::default()).unwrap();
        assert!(json.contains(r#""repeat":"all""#), "{json}");
        assert!(
            !json.contains("bucket"),
            "the bucket is not a setting: {json}"
        );
    }

    #[test]
    fn the_bucket_is_the_apps_own() {
        assert_eq!(BUCKET, "music");
        // A pasted bucket never reaches a saved file: the field is gone, not just hidden.
        let loaded: Settings =
            serde_json::from_str(r#"{"account":"abc123","bucket":"someone-else"}"#).unwrap();
        let json = serde_json::to_string(&loaded).unwrap();
        assert!(!json.contains("someone-else"), "{json}");
    }
}
