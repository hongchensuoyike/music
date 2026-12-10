//! One track's metadata and the library file that lists them.
//!
//! The library is a single JSON document. Audio, cover and lyrics stay as files next to it,
//! both in R2 and in the local cache; a database would add a schema, a driver and a file
//! format without buying anything at this app's scale.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const APP_TAG: &str = "rune-music";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Song {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub audio_ext: String,
    #[serde(default)]
    pub cover_ext: Option<String>,
    #[serde(default)]
    pub lyrics_lines: u32,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub added_ms: i64,
    #[serde(default)]
    pub updated_ms: i64,
    /// Bumped whenever the per-song assets (cover/lyrics) change, so other devices
    /// know to refresh a cache they already have.
    #[serde(default)]
    pub assets_rev: u64,

    /// These three are derived from the cache directory on every launch, so they are
    /// never written to `library.json`.
    #[serde(skip)]
    pub cached_audio: bool,
    #[serde(skip)]
    pub cached_cover: bool,
    #[serde(skip)]
    pub cached_lyrics: bool,
}

impl Song {
    pub fn has_cover(&self) -> bool {
        self.cover_ext.as_deref().is_some_and(|e| !e.is_empty())
    }

    pub fn has_lyrics(&self) -> bool {
        self.lyrics_lines > 0
    }

    /// The track and its artist on one line, for the pages that name the song in a single
    /// header row instead of a title/artist pair.
    pub fn credit(&self) -> String {
        match (self.title.trim(), self.artist.trim()) {
            ("", artist) => artist.to_string(),
            (title, "") => title.to_string(),
            (title, artist) => format!("{title} · {artist}"),
        }
    }

    pub fn subtitle(&self) -> String {
        match (self.artist.trim(), self.album.trim()) {
            ("", "") => crate::t!("song.unknown_artist").into(),
            ("", album) => album.into(),
            (artist, "") => artist.into(),
            (artist, album) => format!("{artist} · {album}"),
        }
    }

    pub fn duration_text(&self) -> String {
        if self.duration_ms == 0 {
            "--:--".into()
        } else {
            super::time_text(self.duration_ms)
        }
    }

    /// Where the three local assets live for this song.
    pub fn dir_in(&self, cache_root: &Path) -> PathBuf {
        cache_root.join(&self.id)
    }

    pub fn audio_path_in(&self, cache_root: &Path) -> PathBuf {
        self.dir_in(cache_root)
            .join(format!("audio.{}", self.audio_ext))
    }

    pub fn cover_path_in(&self, cache_root: &Path) -> Option<PathBuf> {
        self.cover_ext
            .as_deref()
            .filter(|e| !e.is_empty())
            .map(|ext| self.dir_in(cache_root).join(format!("cover.{ext}")))
    }

    pub fn lyrics_path_in(&self, cache_root: &Path) -> PathBuf {
        self.dir_in(cache_root).join("lyrics.lrc")
    }

    pub fn assets_marker_in(&self, cache_root: &Path) -> PathBuf {
        self.dir_in(cache_root).join("assets.rev")
    }

    /// Object keys inside the project bucket.
    pub fn audio_key(&self) -> String {
        format!("songs/{}/audio.{}", self.id, self.audio_ext)
    }

    pub fn cover_key(&self) -> Option<String> {
        self.cover_ext
            .as_deref()
            .filter(|e| !e.is_empty())
            .map(|ext| format!("songs/{}/cover.{ext}", self.id))
    }

    pub fn lyrics_key(&self) -> String {
        format!("songs/{}/lyrics.lrc", self.id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Library {
    #[serde(default = "app_tag")]
    pub app: String,
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default)]
    pub songs: Vec<Song>,
}

fn app_tag() -> String {
    APP_TAG.into()
}

const fn version() -> u32 {
    1
}

impl Default for Library {
    fn default() -> Self {
        Self {
            app: APP_TAG.into(),
            version: 1,
            songs: Vec::new(),
        }
    }
}

impl Library {
    pub fn sort(&mut self) {
        self.songs.sort_by(|a, b| {
            b.added_ms
                .cmp(&a.added_ms)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.songs.len();
        self.songs.retain(|s| s.id != id);
        self.songs.len() != before
    }

    pub fn upsert(&mut self, song: Song) {
        self.songs.retain(|s| s.id != song.id);
        self.songs.push(song);
        self.sort();
    }
}
