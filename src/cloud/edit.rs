use super::*;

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
