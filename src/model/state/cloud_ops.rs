//! `impl State` methods for cloud.

use super::*;

impl State {
    /// Lands the launch read, or the one-time move of a plaintext pair out of the settings
    /// file. A credential that arrives turns into the launch's first round; a store that
    /// refuses is a state on the page and a notice over the list, and nothing is written.
    pub(super) fn finish_credential(&mut self, event: CredentialEvent, tx: &mut Tx) {
        self.cloud.credential_pending = false;
        match event {
            CredentialEvent::Loaded(Ok(Some(credential))) => {
                self.adopt_credential(credential);
                // A file written by an older build may still hold the plaintext pair; this is
                // the write that drops it. The settings themselves are unchanged.
                let _ = settings::save(&self.paths.settings_path, &self.settings);
                self.cloud.conn = ConnState::Configured;
                self.start_sync_if_configured(tx);
            }
            CredentialEvent::Loaded(Ok(None)) => {
                // The vault holds nothing for this device (it was cleared somewhere else):
                // keep the account on the page and ask for the keys again.
                self.cloud.conn = ConnState::Unset;
            }
            CredentialEvent::Loaded(Err(error)) => {
                let message = crate::tf!("error.vault_read", &[("error", &error)]);
                self.cloud.conn = ConnState::Error(message.clone());
                self.notice(message, tx.clock());
            }
            CredentialEvent::Migrated(Ok(())) => {
                let _ = settings::save(&self.paths.settings_path, &self.settings);
                self.cloud.conn = ConnState::Configured;
                self.start_sync_if_configured(tx);
            }
            CredentialEvent::Migrated(Err(error)) => {
                // The plaintext pair stays in the file, so the next launch tries the move
                // again and no device loses its connection to a store that had a bad day.
                let message = crate::tf!("error.vault_save", &[("error", &error)]);
                self.cloud.conn = ConnState::Error(message.clone());
                self.notice(message, tx.clock());
            }
        }
    }

    pub fn save_edit_lyrics(&mut self) {
        if self.drafts.lyrics_edit.saving {
            return;
        }
        self.drafts.lyrics_edit.error = None;
        if self.drafts.lyrics_edit.song_id.is_empty() {
            return;
        }
        if !self.settings.is_configured() {
            self.drafts.lyrics_edit.error = Some(crate::t!("error.need_r2").into());
            return;
        }
        let source = match &self.drafts.lyrics_edit.file {
            Some(handle) => cloud::LyricsSource::File(handle.clone()),
            None => cloud::LyricsSource::Text(self.drafts.lyrics_edit.text.text.clone()),
        };
        self.cancel_sync();
        self.drafts.lyrics_edit.saving = true;
        let job = cloud::LyricsEditJob {
            song_id: self.drafts.lyrics_edit.song_id.clone(),
            source,
            settings: self.settings.clone(),
            cache_root: self.paths.cache_root.clone(),
            library_path: self.paths.library_path.clone(),
            etag_path: self.paths.etag_path.clone(),
            now_ms: crate::model::now_ms(),
        };
        self.cloud.lyrics_latest.request(job, cloud::edit_lyrics);
    }

    /// Opens the edit page for the song on screen, copying its fields into the draft.
    pub fn begin_edit(&mut self, tx: &mut Tx) {
        let Some(song) = self.current_song().cloned() else {
            return;
        };
        self.drafts.edit = EditDraft {
            song_id: song.id.clone(),
            title: TextEdit::new(song.title),
            artist: TextEdit::new(song.artist),
            cover: None,
            error: None,
            saving: false,
        };
        self.enter(Screen::Edit);
        tx.instant();
    }

    pub fn start_sync_if_configured(&mut self, tx: &mut Tx) {
        if self.settings.is_configured() {
            self.start_sync(tx);
        }
    }

    /// A failed round is a notice, not a state: the banner above the list clears itself after
    /// [`NOTICE_SECS`], while `conn` keeps the failure for the settings card.
    pub(crate) fn notice(&mut self, message: String, clock: f64) {
        self.cloud.sync_message = Some(message);
        self.cloud.sync_message_until = clock + NOTICE_SECS;
    }

    pub fn refresh_cache_stats(&mut self) {
        let (bytes, files, dirs) = cache::cache_stats(&self.paths.cache_root);
        self.ui.cache_bytes = bytes;
        self.ui.cache_files = files;
        self.ui.cache_dirs = dirs;
        cache::scan_cache(&self.paths.cache_root, &mut self.list.songs);
        // The cache is the index's only input, so every refresh makes it stale.
        self.list.index_dirty = true;
        // So is every thumbnail: `poll` decodes the ones this scan just described.
        self.list.covers_stale = true;
    }

    /// Takes a finished prefetch round: a cover that just landed refreshes the list's rows and,
    /// when the song on screen is the one that gained it, the record player's label too.
    pub(crate) fn finish_prefetch(&mut self, result: Result<cloud::Prefetched, String>) {
        self.cloud.prefetch_active = false;
        if let Ok(prefetched) = result {
            let fetched = prefetched.fetched;
            // A song whose object is missing from R2 is not asked for again this run.
            self.cloud
                .prefetch_failed_covers
                .extend(prefetched.failed_covers);
            self.cloud
                .prefetch_failed_lyrics
                .extend(prefetched.failed_lyrics);
            self.refresh_cache_stats();
            self.adopt_cover_image();
            self.publish_now_playing();
            // Only another round when this one brought something home; otherwise the
            // remaining entries are the ones the bucket does not have.
            if fetched > 0 {
                self.start_prefetch();
            }
        }
    }

    pub(super) fn cancel_sync(&mut self) {
        self.cloud.sync_latest.cancel();
        if self.cloud.sync == SyncState::Syncing {
            self.cloud.sync = SyncState::Idle;
        }
        // A launch read that has not landed yet owns the state; cancelling a round must not
        // report the credential as missing while it is still on its way.
        if matches!(self.cloud.conn, ConnState::Checking) && !self.cloud.credential_pending {
            self.cloud.conn = if self.settings.is_configured() {
                ConnState::Configured
            } else {
                ConnState::Unset
            };
        }
    }

    pub fn save_and_connect(&mut self, tx: &mut Tx) {
        let mut next = Settings {
            account: self.drafts.form.account.text.clone(),
            access_key: self.drafts.form.access.text.clone(),
            secret_key: self.drafts.form.secret.text.clone(),
            volume: self.settings.volume,
            ..self.settings.clone()
        };
        next.normalize();
        if let Err(error) = next.validate() {
            self.cancel_sync();
            self.cloud.conn = ConnState::Error(error.into());
            tx.instant();
            return;
        }
        // The pair goes to the vault first: a store that refuses leaves the page exactly as
        // typed, and no file is rewritten on the strength of a credential that was not saved.
        // Writing an unchanged pair again is harmless, and it repairs a migration that failed
        // on an earlier launch.
        let credential = vault::Credential {
            access_key: next.access_key.clone(),
            secret_key: next.secret_key.clone(),
        };
        if let Err(error) = vault::save(&credential) {
            self.cancel_sync();
            self.cloud.conn =
                ConnState::Error(crate::tf!("error.vault_save", &[("error", &error)]));
            tx.instant();
            return;
        }
        if let Err(error) = settings::save(&self.paths.settings_path, &next) {
            // The store took the new pair and the file did not take the new account. Put the
            // store back where the page still is, so the two never disagree about who signs in.
            if self.settings.is_configured() {
                let _ = vault::save(&vault::Credential {
                    access_key: self.settings.access_key.clone(),
                    secret_key: self.settings.secret_key.clone(),
                });
            } else {
                let _ = vault::remove();
            }
            self.cancel_sync();
            self.cloud.conn = ConnState::Error(error);
            tx.instant();
            return;
        }
        self.settings = next;
        self.drafts.form = SettingsForm::from_settings(&self.settings);
        self.cloud.conn = ConnState::Checking;
        // A round that is already running was signed with the old credentials; its
        // answer must not overwrite the status of the new connection.
        self.cloud.sync_latest.cancel();
        self.cancel_writes();
        self.cloud.sync = SyncState::Idle;
        self.start_sync(tx);
    }

    pub fn save_library(&self) {
        let library = Library {
            app: crate::model::song::APP_TAG.into(),
            version: 1,
            songs: self.list.songs.clone(),
        };
        let _ = cache::save_library(&self.paths.library_path, &library);
    }

    /// Opens the lyrics editor with the lyrics this device already has, if any.
    pub fn begin_edit_lyrics(&mut self, tx: &mut Tx) {
        let Some(song) = self.current_song().cloned() else {
            return;
        };
        let text = std::fs::read_to_string(song.lyrics_path_in(&self.paths.cache_root))
            .unwrap_or_default();
        self.drafts.lyrics_edit = LyricsDraft {
            song_id: song.id.clone(),
            text: TextEdit::new(text),
            file: None,
            error: None,
            saving: false,
        };
        self.lyrics_edit_back = self.screen;
        self.enter(Screen::EditLyrics);
        tx.instant();
    }

    pub fn begin_upload(&mut self) {
        self.drafts.add.error = None;
        // An upload reads the remote manifest and writes it back; a simultaneous sync
        // could replace this device's state with an older snapshot.
        self.cancel_sync();
        if self.drafts.add.audio.is_none() {
            self.drafts.add.error = Some(crate::t!("error.pick_audio").into());
            return;
        }
        if self.drafts.add.title.text.trim().is_empty() {
            self.drafts.add.error = Some(crate::t!("error.need_title").into());
            return;
        }
        if !self.settings.is_configured() {
            self.drafts.add.error = Some(crate::t!("error.need_r2").into());
            return;
        }
        self.drafts.add.uploading = true;
        self.cloud.upload_sent.store(0, Ordering::Relaxed);
        self.cloud.upload_shown = 0;
        let job = cloud::UploadJob {
            audio: self.drafts.add.audio.clone().expect("checked above"),
            cover: self.drafts.add.cover.clone(),
            lyrics: self.drafts.add.lyrics.clone(),
            title: self.drafts.add.title.text.clone(),
            artist: self.drafts.add.artist.text.clone(),
            settings: self.settings.clone(),
            cache_root: self.paths.cache_root.clone(),
            library_path: self.paths.library_path.clone(),
            etag_path: self.paths.etag_path.clone(),
            now_ms: crate::model::now_ms(),
            progress: self.cloud.upload_sent.clone(),
        };
        self.cloud.upload_latest.request(job, cloud::upload_song);
    }

    /// Drops every write this device has in flight. A new credential or a cleared one
    /// makes those jobs' signatures meaningless, and their answers must not land.
    fn cancel_writes(&mut self) {
        self.cloud.upload_latest.cancel();
        self.cloud.edit_latest.cancel();
        self.cloud.lyrics_latest.cancel();
        self.cloud.order_latest.cancel();
        self.cloud.prefetch_latest.cancel();
        self.cloud.prefetch_active = false;
        self.cloud.prefetch_failed_covers.clear();
        self.cloud.prefetch_failed_lyrics.clear();
        self.drafts.add.uploading = false;
        self.drafts.edit.saving = false;
        self.drafts.lyrics_edit.saving = false;
    }

    pub fn clear_cache(&mut self, tx: &mut Tx) {
        self.stop_audio();
        match cache::clear_cache(&self.paths.cache_root) {
            Ok(()) => {
                for song in &mut self.list.songs {
                    song.cached_audio = false;
                    song.cached_cover = false;
                    song.cached_lyrics = false;
                }
                self.refresh_cache_stats();
                self.ui.toast = Some(crate::t!("toast.cache_cleared").into());
                self.ui.toast_until = tx.clock() + 3.0;
                tx.instant();
            }
            Err(error) => {
                self.ui.toast = Some(error);
                self.ui.toast_until = tx.clock() + 4.0;
                tx.instant();
            }
        }
    }

    /// A tap on the banner hands the list its room back without waiting out the rest of the
    /// countdown. The view's exit transition takes it from there.
    pub fn dismiss_notice(&mut self, tx: &mut Tx) {
        if self.cloud.sync_message.is_none() {
            return;
        }
        self.clear_notice();
        // A commit no input in this window caused mounts and unmounts at once; the notice is
        // meant to fade out.
        tx.animated();
    }

    pub fn confirm_delete(&mut self, tx: &mut Tx) {
        let Some(id) = self.ui.delete_confirm.take() else {
            return;
        };
        self.cancel_sync();
        let Some(song) = self.list.songs.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        let settings = if self.settings.is_configured() {
            Some(self.settings.clone())
        } else {
            None
        };
        let job = cloud::DeleteJob {
            song,
            settings,
            cache_root: self.paths.cache_root.clone(),
            etag_path: self.paths.etag_path.clone(),
        };
        self.cloud.delete_latest.request(job, cloud::delete_song);
        tx.instant();
    }

    /// Starts a prefetch round when some song still lacks its cover or lyrics on this device:
    /// the list needs the covers before anything is played, and the song page needs the words.
    pub(super) fn start_prefetch(&mut self) {
        if self.cloud.prefetch_active || !self.settings.is_configured() {
            return;
        }
        const BATCH: usize = 64;
        let pending: Vec<Song> = self
            .list
            .songs
            .iter()
            .filter(|song| {
                let cover = song.has_cover()
                    && !song.cached_cover
                    && !self.cloud.prefetch_failed_covers.contains(&song.id);
                let lyrics = song.has_lyrics()
                    && !song.cached_lyrics
                    && !self.cloud.prefetch_failed_lyrics.contains(&song.id);
                cover || lyrics
            })
            .take(BATCH)
            .cloned()
            .collect();
        if pending.is_empty() {
            return;
        }
        self.cloud.prefetch_active = true;
        let job = cloud::PrefetchJob {
            songs: pending,
            settings: self.settings.clone(),
            cache_root: self.paths.cache_root.clone(),
            skip_covers: self.cloud.prefetch_failed_covers.clone(),
            skip_lyrics: self.cloud.prefetch_failed_lyrics.clone(),
        };
        self.cloud
            .prefetch_latest
            .request(job, cloud::prefetch_assets);
    }

    pub fn clear_credentials(&mut self, tx: &mut Tx) {
        // Nothing is cleared until the vault has let go of the record: a pair the store still
        // holds would come back on the next launch while the page claimed it was gone.
        if let Err(error) = vault::remove() {
            let message = crate::tf!("error.vault_delete", &[("error", &error)]);
            self.cloud.conn = ConnState::Error(message.clone());
            self.notice(message, tx.clock());
            self.ui.remove_creds_confirm = false;
            tx.instant();
            return;
        }
        self.cloud.sync_latest.cancel();
        self.cancel_writes();
        // Clearing the cloud credential is not a reset of the interface: keep the look and
        // the layout the user picked.
        self.settings = Settings {
            appearance: self.settings.appearance,
            language: self.settings.language.clone(),
            row_h: self.settings.row_h,
            nav_h: self.settings.nav_h,
            nav_content_y: self.settings.nav_content_y,
            top_pad: self.settings.top_pad,
            repeat: self.settings.repeat,
            ..Settings::default()
        };
        self.drafts.form = SettingsForm::from_settings(&self.settings);
        let _ = settings::save(&self.paths.settings_path, &self.settings);
        self.cloud.conn = ConnState::Unset;
        self.cloud.sync = SyncState::Idle;
        self.clear_notice();
        self.ui.remove_creds_confirm = false;
        self.ui.toast = Some(crate::t!("toast.creds_cleared").into());
        self.ui.toast_until = tx.clock() + 3.0;
        tx.instant();
    }

    pub(super) fn clear_notice(&mut self) {
        self.cloud.sync_message = None;
        self.cloud.sync_message_until = 0.0;
    }

    pub fn start_sync(&mut self, tx: &mut Tx) {
        if !self.settings.is_configured() {
            self.cloud.conn = ConnState::Unset;
            self.notice(crate::t!("error.need_creds").into(), tx.clock());
            tx.instant();
            return;
        }
        if self.cloud.sync == SyncState::Syncing {
            return;
        }
        self.cloud.sync = SyncState::Syncing;
        self.clear_notice();
        let job = cloud::SyncJob {
            settings: self.settings.clone(),
            local: Library {
                app: crate::model::song::APP_TAG.into(),
                version: 1,
                songs: self.list.songs.clone(),
            },
            cache_root: self.paths.cache_root.clone(),
            library_path: self.paths.library_path.clone(),
            etag_path: self.paths.etag_path.clone(),
        };
        self.cloud.sync_latest.request(job, cloud::sync_library);
        tx.instant();
    }

    /// Removes the song's lyrics from R2, from its manifest entry and from this device.
    pub fn clear_lyrics(&mut self) {
        if self.drafts.lyrics_edit.saving || self.drafts.lyrics_edit.song_id.is_empty() {
            return;
        }
        if !self.settings.is_configured() {
            self.drafts.lyrics_edit.error = Some(crate::t!("error.need_r2").into());
            return;
        }
        self.cancel_sync();
        self.drafts.lyrics_edit.saving = true;
        let job = cloud::LyricsEditJob {
            song_id: self.drafts.lyrics_edit.song_id.clone(),
            source: cloud::LyricsSource::Clear,
            settings: self.settings.clone(),
            cache_root: self.paths.cache_root.clone(),
            library_path: self.paths.library_path.clone(),
            etag_path: self.paths.etag_path.clone(),
            now_ms: crate::model::now_ms(),
        };
        self.cloud.lyrics_latest.request(job, cloud::edit_lyrics);
    }

    /// Takes the pair the vault handed back, so every later job finds it on `settings`.
    fn adopt_credential(&mut self, credential: vault::Credential) {
        self.settings.access_key = credential.access_key;
        self.settings.secret_key = credential.secret_key;
        self.drafts.form = SettingsForm::from_settings(&self.settings);
    }

    pub fn request_delete(&mut self, id: &str) {
        self.ui.delete_confirm = Some(id.to_string());
    }

    /// Writes the edit to R2 first and lets the local copy follow: the cloud is the only
    /// source of truth, so nothing here can leave a locally-edited song that other devices
    /// never see.
    pub fn save_edit(&mut self) {
        if self.drafts.edit.saving {
            return;
        }
        self.drafts.edit.error = None;
        if self.drafts.edit.song_id.is_empty() {
            return;
        }
        if self.drafts.edit.title.text.trim().is_empty() {
            self.drafts.edit.error = Some(crate::t!("error.need_title").into());
            return;
        }
        if !self.settings.is_configured() {
            self.drafts.edit.error = Some(crate::t!("error.need_r2").into());
            return;
        }
        // A refresh in flight already holds the manifest this edit is about to replace.
        self.cancel_sync();
        self.drafts.edit.saving = true;
        let job = cloud::EditJob {
            song_id: self.drafts.edit.song_id.clone(),
            title: self.drafts.edit.title.text.clone(),
            artist: self.drafts.edit.artist.text.clone(),
            cover: self.drafts.edit.cover.clone(),
            settings: self.settings.clone(),
            cache_root: self.paths.cache_root.clone(),
            library_path: self.paths.library_path.clone(),
            etag_path: self.paths.etag_path.clone(),
            now_ms: crate::model::now_ms(),
        };
        self.cloud.edit_latest.request(job, cloud::edit_song);
    }
}
