use super::*;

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
