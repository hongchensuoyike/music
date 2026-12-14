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

pub struct UploadJob {
    pub audio: rune::FileHandle,
    pub cover: Option<rune::FileHandle>,
    pub lyrics: Option<rune::FileHandle>,
    pub title: String,
    pub artist: String,
    pub settings: Settings,
    pub cache_root: PathBuf,
    pub library_path: PathBuf,
    pub etag_path: PathBuf,
    pub now_ms: i64,
    /// Bytes of the audio object that are home. The worker writes it as each part lands and
    /// the add page reads it, so a slow round says how far it has come.
    pub progress: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

pub struct SyncJob {
    pub settings: Settings,
    pub local: Library,
    pub cache_root: PathBuf,
    pub library_path: PathBuf,
    pub etag_path: PathBuf,
}

/// An in-place edit of one song's text fields and, optionally, its cover.
pub struct EditJob {
    pub song_id: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<rune::FileHandle>,
    pub settings: Settings,
    pub cache_root: PathBuf,
    pub library_path: PathBuf,
    pub etag_path: PathBuf,
    pub now_ms: i64,
}

/// Where the new lyrics text comes from: the editor, a picked file, or a delete.
pub enum LyricsSource {
    Text(String),
    File(rune::FileHandle),
    Clear,
}

/// Replaces (or clears) one song's lyrics.
pub struct LyricsEditJob {
    pub song_id: String,
    pub source: LyricsSource,
    pub settings: Settings,
    pub cache_root: PathBuf,
    pub library_path: PathBuf,
    pub etag_path: PathBuf,
    pub now_ms: i64,
}

/// A new manual order for the list: song id and the position it should take.
pub struct MoveJob {
    pub order: Vec<(String, i64)>,
    pub settings: Settings,
    pub cache_root: PathBuf,
    pub library_path: PathBuf,
    pub etag_path: PathBuf,
}

/// Rebuilds manifest entries from the objects that are actually in the bucket.
pub struct RecoverJob {
    pub settings: Settings,
    pub cache_root: PathBuf,
    pub library_path: PathBuf,
    pub etag_path: PathBuf,
    pub now_ms: i64,
}

pub struct Recovered {
    pub library: Library,
    pub added: usize,
}

/// Pulls the small per-song assets a list can show without playing it: a missing cover image
/// and lyrics. Audio still downloads on play; prefetch never fetches it.
pub struct PrefetchJob {
    pub songs: Vec<Song>,
    pub settings: Settings,
    pub cache_root: PathBuf,
    /// Objects the bucket already answered missing for this run, so a later round does not ask
    /// for them again.
    pub skip_covers: std::collections::HashSet<String>,
    pub skip_lyrics: std::collections::HashSet<String>,
}

pub struct Prefetched {
    pub fetched: usize,
    /// Songs whose cover object is gone from R2; the caller stops asking for them.
    pub failed_covers: Vec<String>,
    /// Songs whose lyrics object is gone from R2; the caller stops asking for them.
    pub failed_lyrics: Vec<String>,
}

pub struct LoadJob {
    pub song: Song,
    pub settings: Settings,
    pub cache_root: PathBuf,
    pub volume: f32,
}

pub struct DeleteJob {
    pub song: Song,
    pub settings: Option<Settings>,
    pub cache_root: PathBuf,
    pub etag_path: PathBuf,
}

pub fn upload_song(job: UploadJob) -> Result<Song, String> {
    let settings = normalize(job.settings)?;
    let client = R2Client::new(R2Config::from_settings(&settings).map_err(err)?);

    let audio = cache::read_handle(&job.audio, cache::MAX_AUDIO_BYTES)?;
    let ext = job
        .audio
        .extension()
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| is_audio(e))
        .ok_or_else(|| crate::t!("error.bad_audio_type").to_string())?;

    // Decoding once here gives the library a real duration and rejects files the player
    // could not open. The decoded clip is dropped; only the compressed file is cached.
    let clip = AudioClip::decode_with_hint(audio.clone(), Some(&ext), AudioTrim::Auto)
        .map_err(|e| crate::tf!("error.decode", &[("error", &e)]))?;
    let duration_ms = clip.duration().as_millis() as u64;
    drop(clip);

    let digest = sha2::Sha256::digest(&audio);
    let id = hex_id(&digest);
    let title = if job.title.trim().is_empty() {
        cache::file_stem(job.audio.name())
    } else {
        job.title.trim().to_string()
    };
    let artist = job.artist.trim().to_string();

    let mut song = Song {
        id: id.clone(),
        title,
        artist,
        album: String::new(),
        duration_ms,
        audio_ext: ext.clone(),
        cover_ext: None,
        lyrics_lines: 0,
        size_bytes: audio.len() as u64,
        added_ms: job.now_ms,
        updated_ms: job.now_ms,
        assets_rev: job.now_ms.max(1) as u64,
        ..Song::default()
    };

    let mut cover_bytes = None;
    if let Some(cover) = &job.cover {
        let bytes = cache::read_handle(cover, cache::MAX_COVER_BYTES)?;
        let cover_ext = cover
            .extension()
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif"))
            .ok_or_else(|| crate::t!("error.bad_cover_type").to_string())?;
        song.cover_ext = Some(cover_ext.clone());
        cover_bytes = Some((cover_ext, bytes));
    }

    let mut lyrics_text = None;
    if let Some(lyrics_file) = &job.lyrics {
        let bytes = cache::read_handle(lyrics_file, cache::MAX_LYRICS_BYTES)?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        song.lyrics_lines = lyrics::line_count(&text);
        lyrics_text = Some(bytes);
    }

    // Upload objects first, then the manifest. A failed upload never leaves a library
    // entry pointing at an object that is not there.
    let project = client.ensure_project().map_err(err)?;
    let home = job.progress.clone();
    client
        .put_object_reported(&song.audio_key(), &audio, audio_mime(&ext), &mut |sent| {
            home.store(sent, std::sync::atomic::Ordering::Relaxed)
        })
        .map_err(err)?;
    if let Some((cover_ext, bytes)) = &cover_bytes {
        let key = song
            .cover_key()
            .expect("cover_ext was set together with the bytes");
        client
            .put_object(&key, bytes, image_mime(cover_ext))
            .map_err(err)?;
    }
    if let Some(bytes) = &lyrics_text {
        client
            .put_object(&song.lyrics_key(), bytes, "text/plain; charset=utf-8")
            .map_err(err)?;
    }

    let mut library = project.library;
    // A numbered list would otherwise drop the new song at the bottom: place it above the
    // first entry. An unnumbered list keeps its newest-first order and needs no position.
    if let Some(lowest) = library.songs.iter().filter_map(|song| song.position).min() {
        song.position = Some(lowest - crate::model::song::POSITION_STEP);
    }
    library.upsert(song.clone());
    let version = client.put_library(&library).map_err(err)?;
    // The document and its version are written in one round: a refresh compares the token
    // and skips the download, so the pair must never disagree.
    cache::save_library(&job.library_path, &library)?;
    cache::save_etag(&job.etag_path, version.as_deref())?;

    // Cache only after the remote manifest is written: a failed upload leaves no orphan
    // half-song behind, and the next sync can still download this one from R2.
    let dir = song.dir_in(&job.cache_root);
    std::fs::create_dir_all(&dir).map_err(|e| crate::tf!("error.create_dir", &[("error", &e)]))?;
    cache::write_atomic(&song.audio_path_in(&job.cache_root), &audio)?;
    if let Some((cover_ext, bytes)) = &cover_bytes {
        cache::write_atomic(&dir.join(format!("cover.{cover_ext}")), bytes)?;
    }
    if let Some(bytes) = &lyrics_text {
        cache::write_atomic(&song.lyrics_path_in(&job.cache_root), bytes)?;
    }
    cache::write_atomic(
        &song.assets_marker_in(&job.cache_root),
        song.assets_rev.to_string().as_bytes(),
    )?;
    Ok(song)
}

pub fn sync_library(job: SyncJob) -> Result<SyncReport, String> {
    let settings = normalize(job.settings)?;
    let client = R2Client::new(R2Config::from_settings(&settings).map_err(err)?);
    let created_bucket = client.ensure_bucket().map_err(err)?;

    // The manifest's ETag is the library's version. Every write stores the token of the
    // bytes it wrote, so a refresh that changed nothing costs one HEAD and no download.
    let remote_version = client.library_version().map_err(err)?;
    let stored_version = cache::load_etag(&job.etag_path);
    if let (Some(remote), Some(stored)) = (remote_version.as_deref(), stored_version.as_deref()) {
        if remote == stored {
            // Nothing changed in the cloud: the device already holds these bytes.
            let mut library = job.local;
            cache::scan_cache(&job.cache_root, &mut library.songs);
            return Ok(SyncReport {
                created_bucket,
                created_library: false,
                unchanged: true,
                library,
            });
        }
    }

    // Either the versions differ or the HEAD could not name one (a missing marker, or a
    // server that answers HEAD without an ETag): read the manifest and learn both.
    let mut version = None;
    let (mut library, created_library) = match client.get_library_versioned().map_err(err)? {
        Some((library, etag)) => {
            version = etag;
            (library, false)
        }
        None => (Library::default(), true),
    };

    // A fresh marker with songs already on this device is a first connection, not an
    // empty account. Adopt what is actually cached and upload those assets too; writing
    // only the manifest would create entries whose objects do not exist in this bucket.
    let mut adopted = false;
    if created_library && !job.local.songs.is_empty() {
        let mut adopted_library = Library::default();
        for song in &job.local.songs {
            if !song.cached_audio {
                continue;
            }
            let audio =
                cache::read_file(&song.audio_path_in(&job.cache_root), cache::MAX_AUDIO_BYTES)?;
            client
                .put_object(&song.audio_key(), &audio, audio_mime(&song.audio_ext))
                .map_err(err)?;
            if let (Some(ext), Some(key), Some(path)) = (
                song.cover_ext.as_deref(),
                song.cover_key(),
                song.cover_path_in(&job.cache_root),
            ) {
                if path.is_file() {
                    let bytes = cache::read_file(&path, cache::MAX_COVER_BYTES)?;
                    client
                        .put_object(&key, &bytes, image_mime(ext))
                        .map_err(err)?;
                }
            }
            if song.has_lyrics() {
                let path = song.lyrics_path_in(&job.cache_root);
                if path.is_file() {
                    let bytes = cache::read_file(&path, cache::MAX_LYRICS_BYTES)?;
                    client
                        .put_object(&song.lyrics_key(), &bytes, "text/plain; charset=utf-8")
                        .map_err(err)?;
                }
            }
            adopted_library.songs.push(song.clone());
        }
        adopted_library.sort();
        version = client.put_library(&adopted_library).map_err(err)?;
        library = adopted_library;
        adopted = true;
    }
    if created_library && !adopted {
        // A brand-new marker with nothing cached to adopt: create the empty manifest now.
        version = client.put_library(&library).map_err(err)?;
    }

    // The manifest carries no cache flags (they are derived), so read the disk to mark
    // what this device already has. Assets are deliberately not fetched here: a song
    // downloads when it is opened for playback (`load_song`) and stays cached after
    // that. A refresh therefore costs one small `library.json` request, not a full copy
    // of the library.
    cache::scan_cache(&job.cache_root, &mut library.songs);
    let report = SyncReport {
        created_bucket,
        created_library,
        unchanged: false,
        library,
    };
    cache::save_library(&job.library_path, &report.library)?;
    cache::save_etag(&job.etag_path, version.as_deref())?;
    Ok(report)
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

    if !audio_path.is_file() {
        let client = client
            .as_ref()
            .ok_or_else(|| crate::t!("error.not_cached").to_string())?;
        let bytes = client
            .get_object(&job.song.audio_key(), cache::MAX_AUDIO_BYTES)
            .map_err(err)?
            .ok_or_else(|| crate::t!("error.no_remote_audio").to_string())?;
        cache::write_atomic(&audio_path, &bytes)?;
    }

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

    let clip = AudioClip::from_file_with_trim(&audio_path, AudioTrim::Auto)
        .map_err(|e| crate::tf!("error.play", &[("error", &e)]))?;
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

pub fn delete_song(job: DeleteJob) -> Result<(), String> {
    if let Some(settings) = &job.settings {
        if settings.is_configured() {
            let settings = normalize(settings.clone())?;
            let client = R2Client::new(R2Config::from_settings(&settings).map_err(err)?);
            let mut project = client.ensure_project().map_err(err)?;
            // Remove the manifest entry first: an unreferenced object is harmless,
            // while an entry pointing at a deleted object is a broken song.
            project.library.remove(&job.song.id);
            let version = client.put_library(&project.library).map_err(err)?;
            cache::save_etag(&job.etag_path, version.as_deref())?;
            client.delete_object(&job.song.audio_key()).map_err(err)?;
            if let Some(key) = job.song.cover_key() {
                client.delete_object(&key).map_err(err)?;
            }
            if job.song.has_lyrics() {
                client.delete_object(&job.song.lyrics_key()).map_err(err)?;
            }
        }
    }
    cache::remove_song_cache(&job.cache_root, &job.song);
    Ok(())
}

/// Rewrites one song's title, artist and (optionally) cover.
///
/// The manifest is read immediately before it is written, so an edit made here never writes
/// back a snapshot that is missing another device's songs: only this song's fields change.
/// Objects go first and the manifest last, the same order an upload uses.
pub fn edit_song(job: EditJob) -> Result<Song, String> {
    let settings = normalize(job.settings)?;
    let client = R2Client::new(R2Config::from_settings(&settings).map_err(err)?);

    let title = job.title.trim().to_string();
    if title.is_empty() {
        return Err(crate::t!("error.need_title").into());
    }
    let artist = job.artist.trim().to_string();

    let mut cover_bytes = None;
    if let Some(cover) = &job.cover {
        let bytes = cache::read_handle(cover, cache::MAX_COVER_BYTES)?;
        let ext = cover
            .extension()
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif"))
            .ok_or_else(|| crate::t!("error.bad_cover_type").to_string())?;
        cover_bytes = Some((ext, bytes));
    }

    let project = client.ensure_project().map_err(err)?;
    let mut library = project.library;
    let index = library
        .songs
        .iter()
        .position(|s| s.id == job.song_id)
        .ok_or_else(|| crate::t!("error.song_missing").to_string())?;

    if let Some((ext, bytes)) = &cover_bytes {
        let key = format!("songs/{}/cover.{ext}", job.song_id);
        client
            .put_object(&key, bytes, image_mime(ext))
            .map_err(err)?;
    }

    let previous_cover = library.songs[index].cover_ext.clone();
    let song = &mut library.songs[index];
    song.title = title;
    song.artist = artist;
    song.updated_ms = job.now_ms;
    if let Some((ext, _)) = &cover_bytes {
        song.cover_ext = Some(ext.clone());
        // A new cover is a new asset revision: other devices refresh what they cached.
        song.assets_rev = job.now_ms.max(1) as u64;
    }
    let song = song.clone();

    let version = client.put_library(&library).map_err(err)?;

    // The manifest no longer names the old object, so it can go now; a failure here only
    // leaves an unreferenced file behind.
    if let Some(previous) = previous_cover {
        if song.cover_ext.as_deref() != Some(previous.as_str()) {
            let _ = client.delete_object(&format!("songs/{}/cover.{previous}", job.song_id));
        }
    }

    // Local cache follows the cloud write.
    if let Some((ext, bytes)) = &cover_bytes {
        let dir = song.dir_in(&job.cache_root);
        std::fs::create_dir_all(&dir)
            .map_err(|e| crate::tf!("error.create_dir", &[("error", &e)]))?;
        cache::write_atomic(&dir.join(format!("cover.{ext}")), bytes)?;
        cache::write_atomic(
            &song.assets_marker_in(&job.cache_root),
            song.assets_rev.to_string().as_bytes(),
        )?;
    }
    cache::save_library(&job.library_path, &library)?;
    cache::save_etag(&job.etag_path, version.as_deref())?;
    Ok(song)
}

/// Replaces a song's lyrics. An empty text removes them from R2 and from the manifest.
pub fn edit_lyrics(job: LyricsEditJob) -> Result<Song, String> {
    let settings = normalize(job.settings)?;
    let client = R2Client::new(R2Config::from_settings(&settings).map_err(err)?);

    let (text, removing) = match job.source {
        LyricsSource::Text(text) => {
            let text = text.trim_end().to_string();
            let empty = text.trim().is_empty();
            (text, empty)
        }
        LyricsSource::File(handle) => {
            let bytes = cache::read_handle(&handle, cache::MAX_LYRICS_BYTES)?;
            (
                String::from_utf8_lossy(&bytes).trim_end().to_string(),
                false,
            )
        }
        LyricsSource::Clear => (String::new(), true),
    };
    if !removing && text.len() as u64 > cache::MAX_LYRICS_BYTES {
        return Err(crate::tf!(
            "error.over_limit",
            &[("max", &(cache::MAX_LYRICS_BYTES >> 20))]
        ));
    }

    let project = client.ensure_project().map_err(err)?;
    let mut library = project.library;
    let index = library
        .songs
        .iter()
        .position(|s| s.id == job.song_id)
        .ok_or_else(|| crate::t!("error.song_missing").to_string())?;

    // The lyrics object first, so a manifest that says "has lyrics" always names an object
    // that exists.
    let song = library.songs[index].clone();
    if removing {
        client.delete_object(&song.lyrics_key()).map_err(err)?;
    } else {
        client
            .put_object(
                &song.lyrics_key(),
                text.as_bytes(),
                "text/plain; charset=utf-8",
            )
            .map_err(err)?;
    }

    let song = &mut library.songs[index];
    song.lyrics_lines = if removing {
        0
    } else {
        lyrics::line_count(&text)
    };
    song.assets_rev = job.now_ms.max(1) as u64;
    song.updated_ms = job.now_ms;
    let song = song.clone();

    let version = client.put_library(&library).map_err(err)?;

    let dir = song.dir_in(&job.cache_root);
    std::fs::create_dir_all(&dir).map_err(|e| crate::tf!("error.create_dir", &[("error", &e)]))?;
    let path = song.lyrics_path_in(&job.cache_root);
    if removing {
        let _ = std::fs::remove_file(&path);
    } else {
        cache::write_atomic(&path, text.as_bytes())?;
    }
    cache::write_atomic(
        &song.assets_marker_in(&job.cache_root),
        song.assets_rev.to_string().as_bytes(),
    )?;
    cache::save_library(&job.library_path, &library)?;
    cache::save_etag(&job.etag_path, version.as_deref())?;
    Ok(song)
}

/// Writes a new list order. Only the songs this device knows are touched, so a song another
/// device added while the drag was in flight keeps its own place instead of disappearing.
pub fn move_songs(job: MoveJob) -> Result<Library, String> {
    let settings = normalize(job.settings)?;
    let client = R2Client::new(R2Config::from_settings(&settings).map_err(err)?);
    let project = client.ensure_project().map_err(err)?;
    let mut library = project.library;

    let mut changed = false;
    for (id, position) in &job.order {
        if let Some(song) = library.songs.iter_mut().find(|song| &song.id == id) {
            if song.position != Some(*position) {
                song.position = Some(*position);
                changed = true;
            }
        }
    }
    library.sort();
    if changed {
        let version = client.put_library(&library).map_err(err)?;
        cache::save_etag(&job.etag_path, version.as_deref())?;
    }

    cache::scan_cache(&job.cache_root, &mut library.songs);
    cache::save_library(&job.library_path, &library)?;
    Ok(library)
}

/// Downloads missing covers and lyrics, one object at a time, so the list can show every
/// song's own artwork without playing it first. Audio is never fetched here.
///
/// A missing object is reported per asset so a manifest entry pointing at an object the
/// bucket does not have cannot keep a prefetch round retrying forever.
pub fn prefetch_assets(job: PrefetchJob) -> Result<Prefetched, String> {
    let settings = normalize(job.settings)?;
    let client = R2Client::new(R2Config::from_settings(&settings).map_err(err)?);
    let mut fetched = 0;
    let mut failed_covers = Vec::new();
    let mut failed_lyrics = Vec::new();
    for song in &job.songs {
        let dir = song.dir_in(&job.cache_root);
        if song.has_cover() && !job.skip_covers.contains(&song.id) {
            if let Some(path) = song.cover_path_in(&job.cache_root) {
                if !path.is_file() {
                    match client.get_object(
                        &song.cover_key().expect("cover_ext was present"),
                        cache::MAX_COVER_BYTES,
                    ) {
                        Ok(Some(bytes)) => {
                            std::fs::create_dir_all(&dir)
                                .map_err(|e| crate::tf!("error.create_dir", &[("error", &e)]))?;
                            cache::write_atomic(&path, &bytes)?;
                            fetched += 1;
                        }
                        Ok(None) => failed_covers.push(song.id.clone()),
                        // A network or credential failure is not this song's fault: end the
                        // round and leave the rest for the next one.
                        Err(error) => return Err(err(error)),
                    }
                }
            }
        }
        if song.has_lyrics() && !job.skip_lyrics.contains(&song.id) {
            let path = song.lyrics_path_in(&job.cache_root);
            if !path.is_file() {
                match client.get_object(&song.lyrics_key(), cache::MAX_LYRICS_BYTES) {
                    Ok(Some(bytes)) => {
                        std::fs::create_dir_all(&dir)
                            .map_err(|e| crate::tf!("error.create_dir", &[("error", &e)]))?;
                        cache::write_atomic(&path, &bytes)?;
                        fetched += 1;
                    }
                    Ok(None) => failed_lyrics.push(song.id.clone()),
                    Err(error) => return Err(err(error)),
                }
            }
        }
    }
    Ok(Prefetched {
        fetched,
        failed_covers,
        failed_lyrics,
    })
}

/// Adds a manifest entry for every song object in the bucket that the manifest lost. The
/// title falls back to the object's id because the audio carries no metadata this app reads;
/// the recovered entry can then be renamed from the edit page.
pub fn recover_library(job: RecoverJob) -> Result<Recovered, String> {
    let settings = normalize(job.settings)?;
    let client = R2Client::new(R2Config::from_settings(&settings).map_err(err)?);
    let project = client.ensure_project().map_err(err)?;
    let mut library = project.library;

    let listed = client.list_objects("songs/").map_err(err)?;
    let mut recovered: std::collections::BTreeMap<String, Song> = Default::default();
    for item in &listed {
        let Some(rest) = item.key.strip_prefix("songs/") else {
            continue;
        };
        let Some((id, file)) = rest.split_once('/') else {
            continue;
        };
        if id.is_empty() || library.songs.iter().any(|s| s.id == id) {
            continue;
        }
        let entry = recovered.entry(id.to_string()).or_insert_with(|| Song {
            id: id.to_string(),
            title: id.to_string(),
            added_ms: job.now_ms,
            updated_ms: job.now_ms,
            assets_rev: 1,
            ..Song::default()
        });
        if let Some(ext) = file.strip_prefix("audio.") {
            entry.audio_ext = ext.to_string();
            entry.size_bytes = item.size;
        } else if let Some(ext) = file.strip_prefix("cover.") {
            entry.cover_ext = Some(ext.to_string());
        } else if file == "lyrics.lrc" {
            entry.lyrics_lines = 1;
        }
    }

    let mut added = 0;
    for (_id, mut song) in recovered {
        // Without audio there is no song; a stray cover alone is not recoverable.
        if song.audio_ext.is_empty() {
            continue;
        }
        // Read the lyrics object for its real line count: it is tiny and only happens for
        // songs the manifest lost.
        if song.lyrics_lines > 0 {
            if let Ok(Some(bytes)) = client.get_object(&song.lyrics_key(), cache::MAX_LYRICS_BYTES)
            {
                song.lyrics_lines = lyrics::line_count(&String::from_utf8_lossy(&bytes));
            }
        }
        library.songs.push(song);
        added += 1;
    }
    library.sort();
    let version = client.put_library(&library).map_err(err)?;

    cache::scan_cache(&job.cache_root, &mut library.songs);
    cache::save_library(&job.library_path, &library)?;
    cache::save_etag(&job.etag_path, version.as_deref())?;
    Ok(Recovered { library, added })
}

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
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn wav_bytes(frames: u32) -> Vec<u8> {
        let sample_rate = 8_000u32;
        let data_len = frames * 2;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend(std::iter::repeat_n(0u8, data_len as usize));
        out
    }

    /// Uploading a real (tiny) WAV exercises the file handle read, duration decode,
    /// content hash, cache writes and the signed PUTs against a local shim.
    #[test]
    fn uploads_a_wav_into_the_cache_and_the_shim() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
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
                let method = lines
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                let mut length = 0usize;
                for line in lines {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut have = buf.len() - head_end;
                while have < length {
                    let Ok(n) = stream.read(&mut chunk) else {
                        break;
                    };
                    if n == 0 {
                        break;
                    }
                    have += n;
                }
                let response = if method == "PUT" {
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                };
                let _ = stream.write_all(response.as_bytes());
            }
        });

        let dir = std::env::temp_dir().join(format!(
            "music-upload-{}-{}",
            std::process::id(),
            crate::model::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = Settings {
            account: format!("http://127.0.0.1:{port}"),
            access_key: "access".into(),
            secret_key: "secret".into(),
            volume: 0.85,
            ..Default::default()
        };
        let job = UploadJob {
            audio: rune::FileHandle::from_bytes("Tone.wav", wav_bytes(4_000)),
            cover: None,
            lyrics: None,
            title: "Tone".into(),
            artist: "Test".into(),
            settings,
            cache_root: dir.join("cache"),
            library_path: dir.join("library.json"),
            etag_path: dir.join("library.etag"),
            now_ms: 42,
            progress: Default::default(),
        };
        let song = upload_song(job).unwrap();
        assert_eq!(song.title, "Tone");
        assert_eq!(song.audio_ext, "wav");
        assert!(song.duration_ms >= 450 && song.duration_ms <= 550);
        assert_eq!(song.id.len(), 20);
        assert!(song.audio_path_in(&dir.join("cache")).is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The same content-addressed token R2 returns for a single-part upload.
    fn etag_of(bytes: &[u8]) -> String {
        use sha2::Digest;
        sha2::Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// A tiny in-memory S3 shim: PUT/GET/HEAD/DELETE and list act on a map, every object
    /// answers with its ETag, and every GET key is logged so a test can prove what was (not)
    /// fetched.
    struct Shim {
        addr: String,
        objects: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        gets: Arc<Mutex<Vec<String>>>,
    }

    impl Shim {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let objects = Arc::new(Mutex::new(HashMap::new()));
            let gets = Arc::new(Mutex::new(Vec::new()));
            let shared_objects = objects.clone();
            let shared_gets = gets.clone();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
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
                    let method = request.next().unwrap_or("");
                    let target = request.next().unwrap_or("").to_string();
                    let (path, query) = match target.split_once('?') {
                        Some((path, query)) => (path.to_string(), query.to_string()),
                        None => (target, String::new()),
                    };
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

                    let key = path.trim_start_matches('/').to_string();
                    let (status, response_body, etag) = match method {
                        "PUT" => {
                            shared_objects.lock().unwrap().insert(key, body.clone());
                            ("200 OK", Vec::new(), Some(etag_of(&body)))
                        }
                        "GET" if query.starts_with("list-type=2") => {
                            let prefix = query
                                .split('&')
                                .find_map(|part| part.strip_prefix("prefix="))
                                .map(|value| value.replace("%2F", "/"))
                                .unwrap_or_default();
                            let mut xml = String::from(
                                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult>\
                                 <IsTruncated>false</IsTruncated>",
                            );
                            let objects = shared_objects.lock().unwrap();
                            for (key, bytes) in objects.iter() {
                                if !key.starts_with(&format!("music/{prefix}")) {
                                    continue;
                                }
                                let key = key.trim_start_matches("music/");
                                xml.push_str(&format!(
                                    "<Contents><Key>{key}</Key><Size>{}</Size><ETag>\"{}\"</ETag></Contents>",
                                    bytes.len(),
                                    etag_of(bytes)
                                ));
                            }
                            xml.push_str("</ListBucketResult>");
                            ("200 OK", xml.into_bytes(), None)
                        }
                        "GET" => {
                            shared_gets.lock().unwrap().push(key.clone());
                            match shared_objects.lock().unwrap().get(&key) {
                                Some(bytes) => ("200 OK", bytes.clone(), Some(etag_of(bytes))),
                                None => ("404 Not Found", Vec::new(), None),
                            }
                        }
                        // The bucket itself exists as soon as the shim is listening.
                        "HEAD" if key == "music" => ("200 OK", Vec::new(), None),
                        "HEAD" => match shared_objects.lock().unwrap().get(&key) {
                            Some(bytes) => ("200 OK", Vec::new(), Some(etag_of(bytes))),
                            None => ("404 Not Found", Vec::new(), None),
                        },
                        "DELETE" => {
                            shared_objects.lock().unwrap().remove(&key);
                            ("204 No Content", Vec::new(), None)
                        }
                        _ => ("405 Method Not Allowed", Vec::new(), None),
                    };
                    let etag = match &etag {
                        Some(etag) => format!("ETag: \"{etag}\"\r\n"),
                        None => String::new(),
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{etag}Connection: close\r\n\r\n",
                        response_body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.write_all(&response_body);
                }
            });
            Self {
                addr: format!("http://127.0.0.1:{port}"),
                objects,
                gets,
            }
        }

        fn put(&self, key: &str, bytes: &[u8]) {
            self.objects
                .lock()
                .unwrap()
                .insert(key.to_string(), bytes.to_vec());
        }

        fn audio_gets(&self) -> usize {
            self.gets
                .lock()
                .unwrap()
                .iter()
                .filter(|key| key.ends_with("audio.wav"))
                .count()
        }
    }

    /// Refreshing the library reads only the manifest. The song's audio is fetched by
    /// `load_song` on first play, stays cached, and is never fetched twice.
    #[test]
    fn refresh_reads_the_manifest_and_play_downloads_the_audio_once() {
        let shim = Shim::start();
        let song = Song {
            id: "tone".into(),
            title: "Tone".into(),
            artist: "Test".into(),
            duration_ms: 500,
            audio_ext: "wav".into(),
            assets_rev: 7,
            ..Song::default()
        };
        let mut library = Library::default();
        library.songs.push(song.clone());
        shim.put("music/library.json", &serde_json::to_vec(&library).unwrap());
        shim.put(&format!("music/{}", song.audio_key()), &wav_bytes(4_000));

        let dir = std::env::temp_dir().join(format!(
            "music-lazy-{}-{}",
            std::process::id(),
            crate::model::now_ms()
        ));
        let cache_root = dir.join("cache");
        let settings = Settings {
            account: shim.addr.clone(),
            access_key: "access".into(),
            secret_key: "secret".into(),
            volume: 0.5,
            ..Default::default()
        };

        let report = sync_library(SyncJob {
            settings: settings.clone(),
            local: Library::default(),
            cache_root: cache_root.clone(),
            library_path: dir.join("library.json"),
            etag_path: dir.join("library.etag"),
        })
        .unwrap();

        assert_eq!(report.library.songs.len(), 1);
        assert!(!report.library.songs[0].cached_audio);
        assert!(!song.audio_path_in(&cache_root).is_file());
        assert_eq!(shim.audio_gets(), 0, "refresh must not download assets");

        rune_media::audio::set_headless_audio_for_thread(Some(true));
        let loaded = load_song(LoadJob {
            song: report.library.songs[0].clone(),
            settings: settings.clone(),
            cache_root: cache_root.clone(),
            volume: 0.5,
        })
        .unwrap();
        assert!(song.audio_path_in(&cache_root).is_file());
        assert!(loaded.duration_ms >= 450 && loaded.duration_ms <= 550);
        assert_eq!(shim.audio_gets(), 1);
        drop(loaded);

        // The cache is permanent: opening the song again downloads nothing.
        let loaded = load_song(LoadJob {
            song: report.library.songs[0].clone(),
            settings,
            cache_root: cache_root.clone(),
            volume: 0.5,
        })
        .unwrap();
        assert_eq!(shim.audio_gets(), 1, "cached audio was downloaded twice");
        drop(loaded);
        rune_media::audio::set_headless_audio_for_thread(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A committed WAV decodes into a clip and opens a headless (silent) player.
    #[test]
    fn loads_cached_audio_into_a_player() {
        let dir = std::env::temp_dir().join(format!(
            "music-load-{}-{}",
            std::process::id(),
            crate::model::now_ms()
        ));
        let song = Song {
            id: "tone".into(),
            title: "Tone".into(),
            audio_ext: "wav".into(),
            duration_ms: 500,
            cached_audio: true,
            ..Song::default()
        };
        let cache = dir.join("cache");
        let path = song.audio_path_in(&cache);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, wav_bytes(4_000)).unwrap();

        rune_media::audio::set_headless_audio_for_thread(Some(true));
        let loaded = load_song(LoadJob {
            song,
            settings: Settings::default(),
            cache_root: cache,
            volume: 0.5,
        })
        .unwrap();
        assert!(loaded.duration_ms >= 450 && loaded.duration_ms <= 550);
        assert!(loaded.cover.is_none());
        loaded.player.play();
        assert!(loaded.player.is_playing());
        loaded.player.pause();
        assert!(!loaded.player.is_playing());
        drop(loaded);
        rune_media::audio::set_headless_audio_for_thread(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A shim with one song in its manifest and a fresh working directory.
    fn edit_fixture(label: &str) -> (Shim, Song, Settings, PathBuf) {
        let shim = Shim::start();
        let song = Song {
            id: "tone".into(),
            title: "Old title".into(),
            artist: "Old artist".into(),
            duration_ms: 500,
            audio_ext: "wav".into(),
            assets_rev: 7,
            added_ms: 10,
            updated_ms: 10,
            ..Song::default()
        };
        let mut library = Library::default();
        library.songs.push(song.clone());
        shim.put("music/library.json", &serde_json::to_vec(&library).unwrap());
        shim.put("music/songs/tone/audio.wav", b"audio");
        let settings = Settings {
            account: shim.addr.clone(),
            access_key: "access".into(),
            secret_key: "secret".into(),
            volume: 0.5,
            ..Default::default()
        };
        let dir = std::env::temp_dir().join(format!(
            "music-edit-{label}-{}-{}",
            std::process::id(),
            crate::model::now_ms()
        ));
        (shim, song, settings, dir)
    }

    fn remote_library(shim: &Shim) -> Library {
        let bytes = shim
            .objects
            .lock()
            .unwrap()
            .get("music/library.json")
            .cloned()
            .expect("the manifest");
        serde_json::from_slice(&bytes).unwrap()
    }

    /// An edit rewrites one entry and moves the manifest version, so every other device sees
    /// a new token and pulls the change.
    #[test]
    fn editing_a_song_writes_the_manifest_and_records_its_version() {
        let (shim, song, settings, dir) = edit_fixture("song");
        let edited = edit_song(EditJob {
            song_id: song.id.clone(),
            title: "  New title  ".into(),
            artist: "New artist".into(),
            cover: None,
            settings,
            cache_root: dir.join("cache"),
            library_path: dir.join("library.json"),
            etag_path: dir.join("library.etag"),
            now_ms: 99,
        })
        .unwrap();

        assert_eq!(edited.title, "New title", "the title is trimmed");
        assert_eq!(edited.artist, "New artist");
        assert_eq!(edited.updated_ms, 99);
        assert_eq!(edited.assets_rev, 7, "text fields are not assets");

        let remote = remote_library(&shim);
        assert_eq!(remote.songs.len(), 1, "the audio stays, nothing is dropped");
        assert_eq!(remote.songs[0].title, "New title");

        let stored: Library =
            serde_json::from_slice(&std::fs::read(dir.join("library.json")).unwrap()).unwrap();
        assert_eq!(stored.songs[0].title, "New title");
        assert!(
            crate::cache::load_etag(&dir.join("library.etag")).is_some(),
            "the write records the version it created"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Lyrics go up before the manifest says they exist, and the local cache follows.
    #[test]
    fn editing_lyrics_uploads_the_file_and_counts_its_lines() {
        let (shim, song, settings, dir) = edit_fixture("lyrics");
        let edited = edit_lyrics(LyricsEditJob {
            song_id: song.id.clone(),
            source: LyricsSource::Text("[00:01.00]one\n[00:02.00]two\n".into()),
            settings,
            cache_root: dir.join("cache"),
            library_path: dir.join("library.json"),
            etag_path: dir.join("library.etag"),
            now_ms: 120,
        })
        .unwrap();

        assert_eq!(edited.lyrics_lines, 2);
        assert!(
            edited.assets_rev > 7,
            "lyrics are an asset: the revision moves"
        );
        let uploaded = shim
            .objects
            .lock()
            .unwrap()
            .get("music/songs/tone/lyrics.lrc")
            .cloned()
            .expect("the lyrics object");
        assert_eq!(
            String::from_utf8_lossy(&uploaded),
            "[00:01.00]one\n[00:02.00]two"
        );
        assert_eq!(remote_library(&shim).songs[0].lyrics_lines, 2);
        assert!(edited.lyrics_path_in(&dir.join("cache")).is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Recovering lists the bucket and rebuilds the entries the manifest lost, leaving the
    /// ones it already had alone.
    #[test]
    fn recovery_adds_the_songs_the_manifest_lost() {
        let (shim, song, settings, dir) = edit_fixture("recover");
        shim.put("music/songs/lost/audio.mp3", b"123456");
        shim.put("music/songs/lost/lyrics.lrc", b"[00:01.00]a\n[00:02.00]b\n");

        let recovered = recover_library(RecoverJob {
            settings,
            cache_root: dir.join("cache"),
            library_path: dir.join("library.json"),
            etag_path: dir.join("library.etag"),
            now_ms: 200,
        })
        .unwrap();

        assert_eq!(recovered.added, 1);
        let ids: Vec<&str> = recovered
            .library
            .songs
            .iter()
            .map(|song| song.id.as_str())
            .collect();
        assert!(ids.contains(&song.id.as_str()), "the known song stays");
        let lost = recovered
            .library
            .songs
            .iter()
            .find(|song| song.id == "lost")
            .expect("the recovered song");
        assert_eq!(lost.audio_ext, "mp3");
        assert_eq!(lost.size_bytes, 6);
        assert_eq!(
            lost.lyrics_lines, 2,
            "the lyrics are read for their real count"
        );
        assert_eq!(lost.title, "lost", "the id is the only name a bucket has");
        assert_eq!(remote_library(&shim).songs.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A prefetch round pulls a missing cover and its lyrics (never the audio), and reports a
    /// missing object per asset so a later round can skip it.
    #[test]
    fn prefetch_downloads_missing_covers_and_lyrics_without_audio() {
        let shim = Shim::start();
        let song = Song {
            id: "tone".into(),
            title: "Tone".into(),
            artist: "Test".into(),
            duration_ms: 500,
            audio_ext: "wav".into(),
            cover_ext: Some("png".into()),
            lyrics_lines: 1,
            assets_rev: 7,
            ..Song::default()
        };
        let gone = Song {
            id: "gone".into(),
            title: "Gone".into(),
            audio_ext: "wav".into(),
            cover_ext: Some("png".into()),
            lyrics_lines: 1,
            assets_rev: 7,
            ..Song::default()
        };
        shim.put("music/songs/tone/audio.wav", b"audio");
        shim.put("music/songs/tone/cover.png", b"cover");
        shim.put("music/songs/tone/lyrics.lrc", b"[00:01.00]one");
        let dir = std::env::temp_dir().join(format!(
            "music-prefetch-{}-{}",
            std::process::id(),
            crate::model::now_ms()
        ));
        let cache_root = dir.join("cache");
        let settings = Settings {
            account: shim.addr.clone(),
            access_key: "access".into(),
            secret_key: "secret".into(),
            ..Default::default()
        };

        let fetched = prefetch_assets(PrefetchJob {
            songs: vec![song.clone(), gone.clone()],
            settings: settings.clone(),
            cache_root: cache_root.clone(),
            skip_covers: Default::default(),
            skip_lyrics: Default::default(),
        })
        .unwrap();

        assert_eq!(fetched.fetched, 2, "the cover and the lyrics came home");
        assert_eq!(fetched.failed_covers, vec!["gone".to_string()]);
        assert_eq!(fetched.failed_lyrics, vec!["gone".to_string()]);
        assert_eq!(
            std::fs::read(song.cover_path_in(&cache_root).unwrap()).unwrap(),
            b"cover"
        );
        assert_eq!(
            std::fs::read(song.lyrics_path_in(&cache_root)).unwrap(),
            b"[00:01.00]one"
        );
        assert_eq!(shim.audio_gets(), 0, "prefetch must not download audio");

        // A later round skips the objects the bucket already answered missing for.
        let before = shim.gets.lock().unwrap().len();
        let skipped = prefetch_assets(PrefetchJob {
            songs: vec![gone],
            settings,
            cache_root,
            skip_covers: ["gone".to_string()].into_iter().collect(),
            skip_lyrics: ["gone".to_string()].into_iter().collect(),
        })
        .unwrap();
        assert_eq!(skipped.fetched, 0);
        assert_eq!(shim.gets.lock().unwrap().len(), before);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A drag writes the new positions to the manifest; the next refresh on another device
    /// therefore sees the same order.
    #[test]
    fn moving_songs_writes_the_new_order_to_the_manifest() {
        let (shim, song, settings, dir) = edit_fixture("move");
        let moved = move_songs(MoveJob {
            order: vec![(song.id.clone(), 4096)],
            settings,
            cache_root: dir.join("cache"),
            library_path: dir.join("library.json"),
            etag_path: dir.join("library.etag"),
        })
        .unwrap();

        assert_eq!(moved.songs[0].position, Some(4096));
        assert_eq!(remote_library(&shim).songs[0].position, Some(4096));
        assert!(dir.join("library.etag").is_file());
        let _ = std::fs::remove_dir_all(dir);
    }
}
