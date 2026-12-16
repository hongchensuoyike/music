use super::*;

pub struct DeleteJob {
    pub song: Song,
    pub settings: Option<Settings>,
    pub cache_root: PathBuf,
    pub etag_path: PathBuf,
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
