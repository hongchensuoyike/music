use super::*;

/// A new manual order for the list: song id and the position it should take.
pub struct MoveJob {
    pub order: Vec<(String, i64)>,
    pub settings: Settings,
    pub cache_root: PathBuf,
    pub library_path: PathBuf,
    pub etag_path: PathBuf,
}

/// Pulls the small per-song assets a list can show without playing it: a missing cover image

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
