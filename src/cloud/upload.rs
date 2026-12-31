use super::*;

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
