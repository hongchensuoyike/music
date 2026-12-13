//! Local app data and the on-disk cache.
//!
//! Layout under the app directory:
//!   settings.json      R2 credentials + volume
//!   library.json       the song list (metadata only)
//!   library.etag       the version token of the manifest bytes held in library.json
//!   cache/<id>/audio.* one decoded-by-the-player file per song
//!   cache/<id>/cover.*
//!   cache/<id>/lyrics.lrc
//!
//! Audio, cover and lyrics are always cached in full: a cold play never needs the network.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::model::song::{Library, Song, APP_TAG};

pub const MAX_AUDIO_BYTES: u64 = 300 << 20;
pub const MAX_COVER_BYTES: u64 = 24 << 20;
pub const MAX_LYRICS_BYTES: u64 = 4 << 20;

#[cfg(target_os = "android")]
pub fn app_dir() -> PathBuf {
    let package = std::fs::read("/proc/self/cmdline")
        .ok()
        .and_then(|raw| {
            raw.split(|b| *b == 0)
                .next()
                .map(|name| String::from_utf8_lossy(name).into_owned())
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "music".to_string());
    let dir = PathBuf::from(format!("/data/user/0/{package}/files/Music"));
    if std::fs::create_dir_all(&dir).is_ok() {
        return dir;
    }
    std::env::temp_dir().join("Music")
}

#[cfg(not(target_os = "android"))]
pub fn app_dir() -> PathBuf {
    let base = dirs::data_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("Music");
    adopt_previous_dir(&base.join("Rune Music"), &dir);
    dir
}

/// The app wrote under "Rune Music" before it was simply Music. Adopt that folder once, before
/// anything creates the new one, so a rename never costs a device its settings, library or
/// cache. A move that fails (a locked file, a read-only profile) leaves the old folder in place
/// and is retried on the next start; nothing is ever deleted.
#[cfg(not(target_os = "android"))]
fn adopt_previous_dir(previous: &Path, dir: &Path) {
    if dir.exists() || !previous.is_dir() {
        return;
    }
    let _ = std::fs::rename(previous, dir);
}

pub fn settings_path() -> PathBuf {
    app_dir().join("settings.json")
}

pub fn library_path() -> PathBuf {
    app_dir().join("library.json")
}

pub fn cache_root() -> PathBuf {
    app_dir().join("cache")
}

/// The bucket-side version of the manifest this device holds. It sits next to
/// `library.json` and is written in the same round, so a refresh compares it by HEAD.
pub fn library_etag_path() -> PathBuf {
    app_dir().join("library.etag")
}

pub fn load_etag(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

pub fn save_etag(path: &Path, etag: Option<&str>) -> Result<(), String> {
    match etag.map(str::trim).filter(|etag| !etag.is_empty()) {
        Some(etag) => write_atomic(path, etag.as_bytes()),
        None => {
            let _ = std::fs::remove_file(path);
            Ok(())
        }
    }
}

/// Reads a picker handle on a worker thread, refusing paths larger than `max`.
pub fn read_handle(handle: &rune::FileHandle, max: u64) -> Result<Vec<u8>, String> {
    if let Some(size) = handle.size() {
        if size > max {
            return Err(crate::tf!(
                "error.file_too_large",
                &[("size", &(size / (1 << 20))), ("max", &(max / (1 << 20))),]
            ));
        }
    }
    let reader = handle
        .reader()
        .map_err(|e| crate::tf!("error.read_file", &[("error", &e)]))?;
    read_capped(reader, max)
}

pub fn read_file(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| {
        crate::tf!(
            "error.read_path",
            &[("path", &path.display()), ("error", &e)]
        )
    })?;
    read_capped(file, max)
}

fn read_capped(mut reader: impl Read, max: u64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    reader
        .by_ref()
        .take(max + 1)
        .read_to_end(&mut out)
        .map_err(|e| crate::tf!("error.read_failed", &[("error", &e)]))?;
    if out.len() as u64 > max {
        return Err(crate::tf!("error.over_limit", &[("max", &(max >> 20))]));
    }
    Ok(out)
}

/// Write-then-rename for a cache asset or JSON document.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);

    let parent = path
        .parent()
        .ok_or_else(|| crate::t!("error.no_parent").to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| crate::tf!("error.create_dir", &[("error", &e)]))?;
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!(
        "{}.{}.{n}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("part"),
        std::process::id()
    ));
    let mut file = std::fs::File::create(&tmp)
        .map_err(|e| crate::tf!("error.write_cache", &[("error", &e)]))?;
    file.write_all(bytes)
        .map_err(|e| crate::tf!("error.write_cache", &[("error", &e)]))?;
    drop(file);
    #[cfg(windows)]
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    let result =
        std::fs::rename(&tmp, path).map_err(|e| crate::tf!("error.save_cache", &[("error", &e)]));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub fn load_library(path: &Path) -> Result<Library, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    parse_library(&bytes)
}

pub fn parse_library(bytes: &[u8]) -> Result<Library, String> {
    let mut library: Library = serde_json::from_slice(bytes)
        .map_err(|e| crate::tf!("error.library_format", &[("error", &e)]))?;
    if !library.app.is_empty() && library.app != APP_TAG {
        return Err(crate::t!("error.foreign_bucket").into());
    }
    library.app = APP_TAG.into();
    library.sort();
    Ok(library)
}

pub fn save_library(path: &Path, library: &Library) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(library).map_err(|e| e.to_string())?;
    write_atomic(path, &bytes)
}

/// Marks each song with what actually exists in the cache. Orphaned directories are left
/// alone: a bad remote manifest must never wipe a working offline library. `clear cache`
/// removes everything, and deleting a song removes its own directory.
pub fn scan_cache(root: &Path, songs: &mut [Song]) {
    for song in songs.iter_mut() {
        song.cached_audio = song.audio_path_in(root).is_file();
        song.cached_cover = song.cover_path_in(root).is_some_and(|path| path.is_file());
        song.cached_lyrics = song.lyrics_path_in(root).is_file();
    }
}

/// Recursively counts the cache: total bytes and the number of song directories.
pub fn cache_stats(root: &Path) -> (u64, usize, usize) {
    fn walk(path: &Path, bytes: &mut u64, files: &mut usize) {
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => walk(&path, bytes, files),
                Ok(_) => {
                    if let Ok(meta) = entry.metadata() {
                        *bytes = bytes.saturating_add(meta.len());
                        *files += 1;
                    }
                }
                Err(_) => {}
            }
        }
    }
    let mut bytes = 0u64;
    let mut files = 0usize;
    walk(root, &mut bytes, &mut files);
    let dirs = std::fs::read_dir(root)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|k| k.is_dir()))
                .count()
        })
        .unwrap_or(0);
    (bytes, files, dirs)
}

pub fn human_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{} KB", (b / 1024.0).round().max(0.0) as u64)
    }
}

pub fn remove_song_cache(root: &Path, song: &Song) {
    let _ = std::fs::remove_dir_all(song.dir_in(root));
}

pub fn clear_cache(root: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(root) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(crate::tf!("error.clear_cache", &[("error", &e)])),
    }
}

/// A file stem suitable as a default title ("01 - Song.mp3" -> "01 - Song").
pub fn file_stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string())
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("music-cache-{label}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_renamed_app_adopts_its_previous_folder_once() {
        let root = temp_root("adopt");
        let previous = root.join("Rune Music");
        let dir = root.join("Music");
        std::fs::create_dir_all(previous.join("cache")).unwrap();
        std::fs::write(previous.join("library.json"), b"{}").unwrap();

        adopt_previous_dir(&previous, &dir);
        assert!(
            dir.join("library.json").is_file(),
            "the library moved with the folder"
        );
        assert!(!previous.exists());

        // A later start keeps whatever the renamed app has written since.
        std::fs::write(dir.join("library.json"), b"{\"kept\":true}").unwrap();
        adopt_previous_dir(&previous, &dir);
        assert_eq!(
            std::fs::read_to_string(dir.join("library.json")).unwrap(),
            "{\"kept\":true}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
