//! Jobs that touch R2. Everything here runs off the UI thread and returns plain data;
//! `poll` is the only place that commits a result to `State`.

use std::path::PathBuf;

use crate::cache;
use crate::model::lyrics;
use crate::model::settings::Settings;
use crate::model::song::{Library, Song};
use crate::model::{LoadedSong, SyncReport};
use rune::{AudioClip, AudioClipPlayer, AudioTrim};
use sha2::Digest;

use r2::{R2Client, R2Config, R2Error};

pub mod r2;

mod delete;
mod edit;
mod load;
mod move_order;
mod prefetch;
mod sync;
mod upload;

pub use delete::{delete_song, DeleteJob};
pub use edit::{edit_lyrics, edit_song, EditJob, LyricsEditJob, LyricsSource};
pub use load::{load_song, LoadJob};
pub use move_order::{move_songs, MoveJob};
pub use prefetch::{prefetch_assets, PrefetchJob, Prefetched};
pub use sync::{sync_library, SyncJob};
pub use upload::{upload_song, UploadJob};

fn normalize(mut settings: Settings) -> Result<Settings, String> {
    settings.normalize();
    settings.validate().map_err(|e| e.to_string())?;
    Ok(settings)
}

fn err(error: R2Error) -> String {
    error.to_string()
}

fn hex_id(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(20);
    for byte in bytes.iter().take(10) {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn is_audio(ext: &str) -> bool {
    matches!(
        ext,
        "mp3" | "m4a" | "aac" | "flac" | "ogg" | "opus" | "wav" | "aiff" | "aif"
    )
}

fn audio_mime(ext: &str) -> &'static str {
    match ext {
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "aiff" | "aif" => "audio/aiff",
        _ => "application/octet-stream",
    }
}

fn image_mime(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "image/jpeg",
    }
}

#[cfg(test)]
mod tests;
