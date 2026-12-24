use super::*;
use std::path::Path;

pub struct LoadJob {
    pub song: Song,
    pub settings: Settings,
    pub cache_root: PathBuf,
    pub volume: f32,
}

fn decode_file(path: &Path, ext: &str) -> Result<AudioClip, String> {
    let bytes = std::fs::read(path).map_err(|e| crate::tf!("error.play", &[("error", &e)]))?;
    super::decode_audio_bytes(bytes, Some(ext), AudioTrim::Auto)
        .map_err(|e| crate::tf!("error.play", &[("error", &e)]))
}

pub fn load_song(job: LoadJob) -> Result<LoadedSong, String> {
    let dir = job.song.dir_in(&job.cache_root);
    std::fs::create_dir_all(&dir).map_err(|e| crate::tf!("error.create_dir", &[("error", &e)]))?;
    let audio_path = job.song.audio_path_in(&job.cache_root);

    let client = if job.settings.is_configured() {
        Some(R2Client::new(
            R2Config::from_settings(&normalize(job.settings)?).map_err(err)?,
        ))
    } else {
        None
    };

    // A cached clip that no longer matches the manifest size or fails to decode is a damaged
    // cache entry (a half-written file, storage that truncated it); it is not playable, so drop
    // it and fetch the immutable object again. A healthy cache plays offline as before.
    let mut clip = None;
    let mut cached_error = None;
    if audio_path.is_file() {
        let size_matches = job.song.size_bytes == 0
            || std::fs::metadata(&audio_path).is_ok_and(|m| m.len() == job.song.size_bytes);
        if size_matches || client.is_none() {
            match decode_file(&audio_path, &job.song.audio_ext) {
                Ok(decoded) => clip = Some(decoded),
                Err(error) => cached_error = Some(error),
            }
        }
        if clip.is_none() {
            let _ = std::fs::remove_file(&audio_path);
        }
    }

    let clip = match clip {
        Some(clip) => clip,
        None => {
            let Some(client) = client.as_ref() else {
                return Err(
                    cached_error.unwrap_or_else(|| crate::t!("error.not_cached").to_string())
                );
            };
            let bytes = client
                .get_object(&job.song.audio_key(), cache::MAX_AUDIO_BYTES)
                .map_err(err)?
                .ok_or_else(|| crate::t!("error.no_remote_audio").to_string())?;
            cache::write_atomic(&audio_path, &bytes)?;
            match decode_file(&audio_path, &job.song.audio_ext) {
                Ok(decoded) => decoded,
                Err(error) => {
                    // A remote object the decoder rejects is not a cache entry this device can
                    // play; clearing it keeps the list from claiming the song is on disk.
                    let _ = std::fs::remove_file(&audio_path);
                    return Err(error);
                }
            }
        }
    };

    let marker = std::fs::read_to_string(job.song.assets_marker_in(&job.cache_root))
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok());
    let assets_stale = marker != Some(job.song.assets_rev);
    let mut assets_ok = true;

    if job.song.has_cover() && (!job.song.cached_cover || assets_stale) {
        if let (Some(client), Some(key), Some(path)) = (
            client.as_ref(),
            job.song.cover_key(),
            job.song.cover_path_in(&job.cache_root),
        ) {
            match client
                .get_object(&key, cache::MAX_COVER_BYTES)
                .map_err(err)?
            {
                Some(bytes) => cache::write_atomic(&path, &bytes)?,
                None => assets_ok = false,
            }
        } else {
            assets_ok = false;
        }
    }
    if job.song.has_lyrics() && (!job.song.cached_lyrics || assets_stale) {
        if let Some(client) = client.as_ref() {
            match client
                .get_object(&job.song.lyrics_key(), cache::MAX_LYRICS_BYTES)
                .map_err(err)?
            {
                Some(bytes) => {
                    cache::write_atomic(&job.song.lyrics_path_in(&job.cache_root), &bytes)?;
                }
                None => assets_ok = false,
            }
        } else {
            assets_ok = false;
        }
    }
    if assets_stale && assets_ok && client.is_some() {
        cache::write_atomic(
            &job.song.assets_marker_in(&job.cache_root),
            job.song.assets_rev.to_string().as_bytes(),
        )?;
    }

    let duration_ms = clip.duration().as_millis() as u64;
    let player = AudioClipPlayer::open(clip)
        .map_err(|e| crate::tf!("error.audio_output", &[("error", &e)]))?;
    player.set_volume(job.volume.clamp(0.0, 1.0));

    let cover = job
        .song
        .cover_path_in(&job.cache_root)
        .filter(|path| path.is_file())
        .and_then(|path| cache::read_file(&path, cache::MAX_COVER_BYTES).ok());
    let lyrics = if job.song.has_lyrics() {
        std::fs::read(job.song.lyrics_path_in(&job.cache_root))
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    } else {
        None
    };

    Ok(LoadedSong {
        player,
        duration_ms,
        cover,
        lyrics,
    })
}
