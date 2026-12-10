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
    pub now_ms: i64,
}

pub struct SyncJob {
    pub settings: Settings,
    pub local: Library,
    pub cache_root: PathBuf,
    pub library_path: PathBuf,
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
    client
        .put_object(&song.audio_key(), &audio, audio_mime(&ext))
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
    library.upsert(song.clone());
    client.put_library(&library).map_err(err)?;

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
    let project = client.ensure_project().map_err(err)?;
    let mut library = project.library;

    // A fresh marker with songs already on this device is a first connection, not an
    // empty account. Adopt what is actually cached and upload those assets too; writing
    // only the manifest would create entries whose objects do not exist in this bucket.
    let mut adopted = false;
    if project.created_library && !job.local.songs.is_empty() {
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
        client.put_library(&adopted_library).map_err(err)?;
        library = adopted_library;
        adopted = true;
    }
    if project.created_library && !adopted {
        // A brand-new marker with nothing cached to adopt: create the empty manifest now.
        client.put_library(&library).map_err(err)?;
    }

    // The manifest carries no cache flags (they are derived), so read the disk to mark
    // what this device already has. Assets are deliberately not fetched here: a song
    // downloads when it is opened for playback (`load_song`) and stays cached after
    // that. A refresh therefore costs one small `library.json` request, not a full copy
    // of the library.
    cache::scan_cache(&job.cache_root, &mut library.songs);
    let report = SyncReport {
        created_bucket: project.created_bucket,
        created_library: project.created_library,
        library,
    };
    cache::save_library(&job.library_path, &report.library)?;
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
            client.put_library(&project.library).map_err(err)?;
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
            "rune-music-upload-{}-{}",
            std::process::id(),
            crate::model::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = Settings {
            account: format!("http://127.0.0.1:{port}"),
            access_key: "access".into(),
            secret_key: "secret".into(),
            bucket: "rune-music".into(),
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
            now_ms: 42,
        };
        let song = upload_song(job).unwrap();
        assert_eq!(song.title, "Tone");
        assert_eq!(song.audio_ext, "wav");
        assert!(song.duration_ms >= 450 && song.duration_ms <= 550);
        assert_eq!(song.id.len(), 20);
        assert!(song.audio_path_in(&dir.join("cache")).is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A tiny in-memory S3 shim: HEAD always succeeds, PUT/GET/DELETE act on a map, and
    /// every GET key is logged so a test can prove what was (not) fetched.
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
                    let path = request
                        .next()
                        .unwrap_or("")
                        .split('?')
                        .next()
                        .unwrap_or("")
                        .to_string();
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
                    let (status, response_body) = match method {
                        "PUT" => {
                            shared_objects.lock().unwrap().insert(key, body);
                            ("200 OK", Vec::new())
                        }
                        "GET" => {
                            shared_gets.lock().unwrap().push(key.clone());
                            match shared_objects.lock().unwrap().get(&key) {
                                Some(bytes) => ("200 OK", bytes.clone()),
                                None => ("404 Not Found", Vec::new()),
                            }
                        }
                        "HEAD" => ("200 OK", Vec::new()),
                        "DELETE" => {
                            shared_objects.lock().unwrap().remove(&key);
                            ("204 No Content", Vec::new())
                        }
                        _ => ("405 Method Not Allowed", Vec::new()),
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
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
        shim.put(
            "rune-music/library.json",
            &serde_json::to_vec(&library).unwrap(),
        );
        shim.put(
            &format!("rune-music/{}", song.audio_key()),
            &wav_bytes(4_000),
        );

        let dir = std::env::temp_dir().join(format!(
            "rune-music-lazy-{}-{}",
            std::process::id(),
            crate::model::now_ms()
        ));
        let cache_root = dir.join("cache");
        let settings = Settings {
            account: shim.addr.clone(),
            access_key: "access".into(),
            secret_key: "secret".into(),
            bucket: "rune-music".into(),
            volume: 0.5,
            ..Default::default()
        };

        let report = sync_library(SyncJob {
            settings: settings.clone(),
            local: Library::default(),
            cache_root: cache_root.clone(),
            library_path: dir.join("library.json"),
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
            "rune-music-load-{}-{}",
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
}
