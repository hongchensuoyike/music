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

/// Decodes an audio clip, working around rune-audio's handling of MP3s whose trailing 128-byte
/// ID3v1 tag starts inside the last MPEG frame. Rune strips the tag blindly and then reports the
/// shortened frame as `UnexpectedEof` ("unexpected end of audio data"), even though the full
/// frame is present in the file. Retrying with 128 zero bytes after the original hides the tag
/// from the stripper; the decoder stops at the end of the last frame and ignores the trailing
/// bytes. Normal files keep the ordinary decode path and error message.
pub(super) fn decode_audio_bytes(
    bytes: Vec<u8>,
    ext: Option<&str>,
    trim: AudioTrim,
) -> Result<AudioClip, rune::AudioClipError> {
    let mp3 = ext.is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
    let trailing_id3v1 =
        mp3 && bytes.len() >= 128 && &bytes[bytes.len() - 128..bytes.len() - 125] == b"TAG";
    if trailing_id3v1 {
        match AudioClip::decode_with_hint(bytes.clone(), ext, trim) {
            Ok(clip) => return Ok(clip),
            Err(original_error) => {
                let mut padded = bytes;
                padded.extend_from_slice(&[0u8; 128]);
                if let Ok(clip) = AudioClip::decode_with_hint(padded, Some("mp3"), trim) {
                    return Ok(clip);
                }
                return Err(original_error);
            }
        }
    }
    AudioClip::decode_with_hint(bytes, ext, trim)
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
