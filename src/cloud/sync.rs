use super::*;

pub struct SyncJob {
    pub settings: Settings,
    pub local: Library,
    pub cache_root: PathBuf,
    pub library_path: PathBuf,
    pub etag_path: PathBuf,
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
