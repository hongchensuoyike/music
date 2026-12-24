use super::*;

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

        rune_media_av::audio::set_headless_audio_for_thread(Some(true));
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
        rune_media_av::audio::set_headless_audio_for_thread(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A cached clip that was truncated (or otherwise damaged) on disk must not stay a
    /// permanent playback failure: the immutable audio object is fetched again and replaces it.
    #[test]
    fn damaged_cached_audio_is_fetched_again_from_r2() {
        let shim = Shim::start();
        let full = wav_bytes(4_000);
        let song = Song {
            id: "tone".into(),
            title: "Tone".into(),
            artist: "Test".into(),
            duration_ms: 500,
            audio_ext: "wav".into(),
            size_bytes: full.len() as u64,
            assets_rev: 7,
            ..Song::default()
        };
        let mut library = Library::default();
        library.songs.push(song.clone());
        shim.put("music/library.json", &serde_json::to_vec(&library).unwrap());
        shim.put(&format!("music/{}", song.audio_key()), &full);

        let dir = std::env::temp_dir().join(format!(
            "music-damaged-{}-{}",
            std::process::id(),
            crate::model::now_ms()
        ));
        let cache_root = dir.join("cache");
        let path = song.audio_path_in(&cache_root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut truncated = full.clone();
        truncated.truncate(truncated.len() / 2);
        std::fs::write(&path, &truncated).unwrap();

        let settings = Settings {
            account: shim.addr.clone(),
            access_key: "access".into(),
            secret_key: "secret".into(),
            volume: 0.5,
            ..Default::default()
        };

        rune_media_av::audio::set_headless_audio_for_thread(Some(true));
        let loaded = load_song(LoadJob {
            song: song.clone(),
            settings,
            cache_root: cache_root.clone(),
            volume: 0.5,
        })
        .unwrap();
        assert!(loaded.duration_ms >= 450 && loaded.duration_ms <= 550);
        assert_eq!(shim.audio_gets(), 1, "the damaged cache was replaced");
        assert_eq!(std::fs::read(&path).unwrap(), full);
        drop(loaded);
        rune_media_av::audio::set_headless_audio_for_thread(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A same-size-but-corrupt cached file is still retried from R2 (decode catches what the
    /// size check cannot), and a remote object the decoder rejects is removed instead of left
    /// behind as a cached file.
    #[test]
    fn a_corrupt_remote_clip_is_not_left_in_the_cache() {
        let shim = Shim::start();
        let broken = b"not an audio file".to_vec();
        let song = Song {
            id: "tone".into(),
            title: "Tone".into(),
            audio_ext: "wav".into(),
            size_bytes: broken.len() as u64,
            ..Song::default()
        };
        shim.put(&format!("music/{}", song.audio_key()), &broken);
        let dir = std::env::temp_dir().join(format!(
            "music-broken-{}-{}",
            std::process::id(),
            crate::model::now_ms()
        ));
        let cache_root = dir.join("cache");
        let path = song.audio_path_in(&cache_root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &broken).unwrap();
        let settings = Settings {
            account: shim.addr.clone(),
            access_key: "access".into(),
            secret_key: "secret".into(),
            volume: 0.5,
            ..Default::default()
        };

        rune_media_av::audio::set_headless_audio_for_thread(Some(true));
        let result = load_song(LoadJob {
            song,
            settings,
            cache_root: cache_root.clone(),
            volume: 0.5,
        });
        assert!(result.is_err(), "an undecodable clip cannot play");
        assert_eq!(
            shim.audio_gets(),
            1,
            "the damaged cached copy was fetched again"
        );
        assert!(
            !path.exists(),
            "the broken file is not kept as a cached song"
        );
        rune_media_av::audio::set_headless_audio_for_thread(None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Tiny generated libmp3lame MP3 (56 kbps Info frame + four 32 kbps mono frames).
    const TINY_MP3: &[u8] = &[
        255, 251, 64, 192, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 73, 110, 102, 111, 0,
        0, 0, 15, 0, 0, 0, 4, 0, 0, 2, 88, 0, 122, 122, 122, 122, 122, 122, 122, 122, 122, 122,
        122, 122, 122, 122, 122, 122, 122, 122, 122, 122, 122, 122, 122, 122, 166, 166, 166, 166,
        166, 166, 166, 166, 166, 166, 166, 166, 166, 166, 166, 166, 166, 166, 166, 166, 166, 166,
        166, 166, 166, 211, 211, 211, 211, 211, 211, 211, 211, 211, 211, 211, 211, 211, 211, 211,
        211, 211, 211, 211, 211, 211, 211, 211, 211, 211, 255, 255, 255, 255, 255, 255, 255, 255,
        255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0,
        0, 0, 76, 97, 118, 99, 54, 51, 46, 49, 46, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 36, 5, 106,
        0, 0, 0, 0, 0, 0, 2, 88, 3, 128, 61, 106, 0, 0, 0, 0, 0, 255, 251, 16, 196, 0, 0, 4, 116,
        19, 85, 84, 144, 128, 48, 166, 9, 175, 55, 26, 32, 2, 0, 1, 173, 57, 64, 0, 1, 89, 58, 61,
        80, 80, 8, 6, 9, 1, 240, 124, 31, 7, 202, 2, 0, 128, 97, 16, 124, 31, 212, 8, 59, 19, 135,
        248, 131, 112, 4, 147, 246, 192, 96, 56, 28, 14, 0, 0, 0, 0, 0, 40, 137, 42, 153, 20, 100,
        8, 233, 2, 72, 22, 163, 247, 133, 1, 240, 19, 27, 240, 34, 148, 47, 168, 26, 18, 252, 36,
        13, 42, 10, 0, 24, 48, 0, 255, 251, 18, 196, 2, 131, 197, 88, 29, 32, 29, 224, 0, 40, 155,
        3, 227, 65, 175, 104, 76, 204, 9, 0, 188, 64, 4, 134, 0, 224, 120, 103, 238, 246, 166, 99,
        3, 150, 97, 196, 17, 38, 12, 0, 126, 96, 66, 6, 6, 5, 32, 76, 96, 94, 3, 197, 154, 180,
        149, 135, 152, 32, 134, 100, 249, 196, 180, 97, 126, 40, 166, 171, 212, 162, 106, 126, 40,
        166, 24, 64, 204, 115, 222, 153, 244, 166, 104, 241, 155, 142, 98, 66, 184, 148, 224, 155,
        190, 154, 48, 39, 0, 243, 0, 16, 1, 255, 251, 16, 196, 3, 128, 5, 100, 33, 28, 21, 224, 0,
        40, 151, 7, 43, 3, 48, 80, 0, 48, 6, 6, 67, 10, 128, 208, 49, 60, 38, 3, 63, 74, 68, 52,
        233, 2, 144, 104, 23, 144, 128, 3, 21, 34, 0, 113, 144, 63, 3, 0, 138, 107, 195, 247, 196,
        92, 33, 227, 75, 45, 52, 203, 250, 153, 158, 137, 47, 195, 197, 174, 253, 236, 233, 173,
        96, 138, 134, 226, 224, 53, 62, 92, 78, 185, 220, 249, 150, 125, 199, 8, 127, 115, 219, 0,
        0, 0, 14, 36, 162, 108, 0, 37, 255, 251, 18, 196, 4, 131, 195, 160, 1, 27, 188, 49, 128,
        32, 0, 0, 52, 128, 0, 0, 4, 5, 78, 136, 143, 113, 21, 235, 203, 30, 163, 172, 234, 58, 195,
        95, 167, 233, 254, 119, 149, 76, 65, 77, 69, 51, 46, 49, 48, 48, 85, 85, 85, 85, 85, 85,
        85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85,
        85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85, 85,
        85, 85, 85,
    ];

    /// A file whose 128-byte ID3v1 tag starts inside the last MPEG frame (some taggers write
    /// TAG over trailing padding) must still play. Rune strips the tag blindly and rejects the
    /// shortened frame; the app retries with zero padding so the full frame survives.
    #[test]
    fn mp3_with_id3v1_overlapping_the_last_frame_still_decodes() {
        let mut malformed = TINY_MP3[..TINY_MP3.len() - 40].to_vec();
        malformed.extend_from_slice(b"TAG");
        malformed.extend_from_slice(&[0u8; 125]);
        assert!(
            AudioClip::decode_with_hint(malformed.clone(), Some("mp3"), AudioTrim::Auto).is_err(),
            "the plain decoder rejects this tag layout"
        );
        let clip = decode_audio_bytes(malformed, Some("mp3"), AudioTrim::Auto)
            .expect("the app workaround decodes the complete last frame");
        assert!(clip.duration().as_millis() > 50);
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

        rune_media_av::audio::set_headless_audio_for_thread(Some(true));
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
        rune_media_av::audio::set_headless_audio_for_thread(None);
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
