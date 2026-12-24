//! `impl State` methods for playback.

use super::*;

/// iOS needs the playback audio session before the native player starts; elsewhere this is a
/// no-op. Kept beside the transport calls so every way into play takes the same path.
fn start_player(player: &Player) {
    crate::now_playing::ensure_playback_session();
    player.play();
}

impl State {
    /// Decodes the covers this device has cached for the list, a few a frame. Returns true
    /// when a batch landed, so `poll` asks for another frame until the list is complete: a
    /// launch never stalls behind a library of covers, and rows keep their generated tile
    /// until their own picture is ready.
    pub(super) fn load_cover_thumbs(&mut self) -> bool {
        /// The largest a row's cover draws at (`(row_h - 20).clamp(32, 72)`), at 2x so it
        /// stays crisp on a high-DPI screen.
        const THUMB_PX: f32 = 144.0;
        const BATCH: usize = 6;
        // Nothing but a cache scan changes what the list should show, so a settled list
        // costs one bool per frame however many songs it holds.
        if !self.list.covers_stale {
            return false;
        }
        let Some(cache) = &self.playback.image_cache else {
            return false;
        };
        // A song that lost its cover, or gained a new one, must not keep the old pixels.
        let songs = &self.list.songs;
        self.list.cover_thumbs.retain(|id, thumb| {
            songs
                .iter()
                .any(|song| &song.id == id && song.cached_cover && song.assets_rev == thumb.rev)
        });
        let pending: Vec<(String, u64, PathBuf)> = self
            .list
            .songs
            .iter()
            .filter(|song| song.cached_cover && !self.list.cover_thumbs.contains_key(&song.id))
            .filter_map(|song| {
                song.cover_path_in(&self.paths.cache_root)
                    .map(|path| (song.id.clone(), song.assets_rev, path))
            })
            .take(BATCH)
            .collect();
        if pending.is_empty() {
            self.list.covers_stale = false;
            return false;
        }
        for (id, rev, path) in pending {
            if let Ok(bytes) = cache::read_file(&path, cache::MAX_COVER_BYTES) {
                let image = cache.load_scaled(bytes, THUMB_PX, 1.0);
                self.list.cover_thumbs.insert(id, CoverThumb { rev, image });
            }
        }
        true
    }

    /// Routes a transport command from the system Now Playing UI or a headset into the player.
    pub fn handle_remote_command(&mut self, command: RemoteCommand, tx: &mut Tx) {
        match command {
            RemoteCommand::Play => {
                if self.playback.audio_loading {
                    return;
                }
                if let Some(player) = &self.playback.player {
                    if !player.is_playing() {
                        start_player(player);
                        self.playback.playing = player.is_playing();
                        self.playback.lyric_hold_until = 0.0;
                        if self.playback.playing {
                            self.follow_lyric(tx);
                            self.publish_now_playing();
                        }
                    }
                } else if let Some(id) = self
                    .playback
                    .playing_id
                    .clone()
                    .or_else(|| self.list.selected.clone())
                    .or_else(|| self.list.songs.first().map(|song| song.id.clone()))
                {
                    self.open_song(&id, tx);
                }
            }
            RemoteCommand::Pause => {
                if let Some(player) = &self.playback.player {
                    player.pause();
                }
                if self.playback.playing {
                    self.playback.playing = false;
                    self.publish_now_playing();
                }
            }
            RemoteCommand::TogglePlayPause => self.toggle_play(tx),
            RemoteCommand::NextTrack => self.next_song(tx),
            RemoteCommand::PreviousTrack => self.prev_song(tx),
            RemoteCommand::SeekMs(ms) => self.seek_to_ms(ms, tx),
        }
        tx.instant();
    }

    fn neighbour(&self, delta: i32) -> Option<String> {
        if self.list.songs.is_empty() {
            return None;
        }
        let current = self
            .playback
            .playing_id
            .as_deref()
            .or(self.list.selected.as_deref())
            .and_then(|id| self.list.songs.iter().position(|s| s.id == id));
        let index = current?;
        let len = self.list.songs.len() as i64;
        let next = (index as i64 + i64::from(delta)).rem_euclid(len);
        Some(self.list.songs[next as usize].id.clone())
    }

    /// Publishes the song and transport state to the system Now Playing surface. Called when a
    /// song opens, playback starts, pauses, seeks, or advances, never per animation frame.
    pub fn publish_now_playing(&mut self) {
        let active = self.playback.player.is_some() || self.playback.audio_loading;
        let Some(song) = self.current_song().filter(|_| active).cloned() else {
            self.playback.now_playing_art = None;
            crate::now_playing::set_now_playing(None);
            return;
        };
        // A drag paints and publishes many times per second; the cover bytes are read once per
        // song/revision and reused, never from the frame loop.
        let key = format!("{}:{}", song.id, song.assets_rev);
        let artwork = match &self.playback.now_playing_art {
            Some((cached, bytes)) if cached == &key => Some(bytes.clone()),
            _ => {
                let bytes = song
                    .cover_path_in(&self.paths.cache_root)
                    .and_then(|path| std::fs::read(path).ok())
                    .map(std::sync::Arc::<[u8]>::from);
                self.playback.now_playing_art = bytes.as_ref().map(|bytes| (key, bytes.clone()));
                bytes
            }
        };
        let queue_count = self.list.songs.len();
        let queue_index = self.list.songs.iter().position(|item| item.id == song.id);
        crate::now_playing::set_now_playing(Some(&NowPlayingInfo {
            title: song.title,
            artist: song.artist,
            album: song.album,
            duration_ms: self.playback.duration_ms.max(song.duration_ms),
            elapsed_ms: self.playback.position_ms,
            playing: self.playback.playing && self.playback.player.is_some(),
            queue_index: queue_index.map(|index| index as u32),
            queue_count: (queue_count > 0).then_some(queue_count as u32),
            artwork,
        }));
    }

    /// Sets the playback level, `0.0..=1.0`, which is also what the next song starts at. A
    /// drag calls this on every frame, so it touches the player and the in-memory settings
    /// only; [`commit_volume`](Self::commit_volume) writes the file once the finger lifts.
    /// Raising the level also lifts a mute, so the slider is the way out of one.
    pub fn set_volume(&mut self, volume: f32, tx: &mut Tx) {
        if !volume.is_finite() {
            return;
        }
        let volume = volume.clamp(0.0, 1.0);
        self.settings.volume = volume;
        if let Some(player) = &self.playback.player {
            player.set_volume(volume);
            if volume > 0.0 && player.muted() {
                player.set_muted(false);
            }
        }
        tx.instant();
    }

    /// Saves the level the slider just set: one write per gesture, not one per frame.
    pub fn commit_volume(&mut self) {
        self.persist_ui_settings();
    }

    /// Arms the sleep timer for `minutes` from now and closes the sheet.
    pub fn set_sleep(&mut self, minutes: u32, tx: &mut Tx) {
        self.playback.sleep.set(minutes, tx.clock());
        self.playback.sleep_sheet_open = false;
        tx.instant();
    }

    /// The list's cover for one song, once its thumbnail has been decoded.
    pub fn cover_thumb(&self, id: &str) -> Option<&Image> {
        self.list.cover_thumbs.get(id).map(|thumb| &thumb.image)
    }

    /// Decodes the cover this device has for the song on screen. An edit that replaced the
    /// cover writes the new file after the manifest succeeds, so the song page must read it
    /// again instead of keeping the label it drew a minute ago (or waiting for a relaunch).
    pub(crate) fn adopt_cover_image(&mut self) {
        let Some(path) = self
            .current_song()
            .and_then(|song| song.cover_path_in(&self.paths.cache_root))
        else {
            self.playback.cover_image = None;
            return;
        };
        let Some(cache) = &self.playback.image_cache else {
            return;
        };
        match cache::read_file(&path, cache::MAX_COVER_BYTES) {
            Ok(bytes) => self.playback.cover_image = Some(cache.load(bytes)),
            Err(_) => self.playback.cover_image = None,
        }
    }

    /// Takes a finished `load_song` answer. A success leaves the audio (and any lyrics or
    /// cover) on disk, so the cache facts are rescanned here: the list and the detail page say
    /// "cached" the moment the song starts, not after the next launch.
    pub(crate) fn finish_load(&mut self, result: Result<LoadedSong, String>) {
        self.playback.audio_loading = false;
        match result {
            Ok(loaded) => {
                self.playback.duration_ms = loaded.duration_ms;
                self.playback.position_ms = 0;
                self.playback.playing = true;
                self.playback.lyric_index = None;
                self.playback.lyric_hold_until = 0.0;
                self.playback.lyric_hold_shown = 0;
                if let Some(bytes) = loaded.cover {
                    if let Some(cache) = &self.playback.image_cache {
                        let bytes: std::sync::Arc<[u8]> = bytes.into();
                        self.playback.cover_image = Some(cache.load(bytes));
                    }
                }
                if let Some(text) = loaded.lyrics {
                    self.adopt_lyrics(lyrics::parse(&text));
                }
                if let Some(waker) = &self.playback.waker {
                    loaded.player.set_waker(waker.clone());
                }
                loaded.player.set_volume(self.settings.volume);
                loaded.player.set_muted(false);
                start_player(&loaded.player);
                self.playback.player = Some(loaded.player);
                self.playback.audio_error = None;
                self.refresh_cache_stats();
                // The audio may have brought the cover file home without bytes in the answer;
                // the label follows the cache rather than waiting for a relaunch.
                if self.playback.cover_image.is_none() {
                    self.adopt_cover_image();
                }
            }
            Err(error) => {
                self.playback.audio_error = Some(error);
                self.playback.player = None;
                self.playback.playing = false;
                // A damaged cache entry was dropped by the failed load; rescan so the row and
                // settings stop counting it until a later play fetches a working copy.
                self.refresh_cache_stats();
            }
        }
        self.publish_now_playing();
    }

    pub fn next_song(&mut self, tx: &mut Tx) {
        if let Some(next) = self.neighbour(1) {
            self.open_song(&next, tx);
        }
    }

    pub fn toggle_mute(&mut self, tx: &mut Tx) {
        if let Some(player) = &self.playback.player {
            let muted = !player.muted();
            player.set_muted(muted);
            tx.instant();
        }
    }

    pub fn toggle_play(&mut self, tx: &mut Tx) {
        if self.playback.audio_loading {
            return;
        }
        let Some(player) = &self.playback.player else {
            if let Some(id) = self.list.selected.clone() {
                self.open_song(&id, tx);
            }
            return;
        };
        if player.is_playing() {
            player.pause();
            self.playback.playing = false;
        } else {
            start_player(player);
            // A player held by an iOS interruption resumes asynchronously through a rebind and
            // reports `Resumed`; normal paused playback switches to playing at once.
            self.playback.playing = player.is_playing();
            // Resuming follows the current line again, wherever the user left the lyrics.
            self.playback.lyric_hold_until = 0.0;
        }
        if self.playback.playing {
            self.follow_lyric(tx);
        }
        self.publish_now_playing();
        tx.instant();
    }

    pub fn stop_audio(&mut self) {
        // A decode/download still in flight must not bring a player back after the user stopped
        // it (or after the cache was cleared).
        self.cloud.load_latest.cancel();
        if let Some(player) = &self.playback.player {
            player.pause();
        }
        self.playback.player = None;
        self.playback.playing = false;
        self.playback.now_playing_art = None;
        self.playback.audio_loading = false;
        self.playback.cover_image = None;
        crate::now_playing::set_now_playing(None);
    }

    /// What happens when a song finishes: repeat one replays it, repeat all moves on with a
    /// wrap, and repeat off stops after the last song.
    pub(super) fn advance_after_end(&mut self, tx: &mut Tx) {
        match self.settings.repeat {
            RepeatMode::One => {
                if let Some(player) = &self.playback.player {
                    start_player(player);
                    self.playback.playing = player.is_playing();
                    if self.playback.playing {
                        self.playback.position_ms = 0;
                        self.playback.lyric_index = None;
                        self.playback.lyric_hold_until = 0.0;
                        // The replay starts an animation-free pass; keep the 10 Hz progress poll
                        // alive without waiting for an audio event.
                        tx.wake_at(tx.clock() + 0.10);
                        tx.instant();
                    }
                } else {
                    self.playback.playing = false;
                }
            }
            RepeatMode::All => {
                match self.neighbour(1) {
                    Some(next) => self.open_song(&next, tx),
                    // An empty library has nothing to repeat.
                    None => self.playback.playing = false,
                }
            }
            RepeatMode::Off => {
                if let Some(next) = self.adjacent(1) {
                    self.open_song(&next, tx);
                } else {
                    self.playback.playing = false;
                    self.playback.position_ms = self.playback.duration_ms;
                }
            }
        }
        self.publish_now_playing();
    }

    /// The first and last row of the run, the gap that makes that run fill the viewport
    /// exactly, and the blank pad a sheet too short for the page takes above and below it.
    pub(super) fn lyric_fit(&self) -> Option<(usize, usize, f32, f32)> {
        let count = self.playback.lyrics.lines.len();
        let active = self.playback.lyric_index.filter(|index| *index < count)?;
        let view_h = self.playback.lyric_viewport.get();
        if view_h <= LYRIC_ROW_H {
            return None;
        }
        let height = |index: usize| {
            let h = self
                .playback
                .lyric_rects
                .get(index)
                .map_or(0.0, |rect| rect.get()[3]);
            if h > 0.0 {
                h
            } else {
                LYRIC_ROW_H
            }
        };
        let (mut first, mut last) = (active, active);
        // Grow the run a row at a time, always on its shorter side, while it still fits at the
        // design gap. A viewport with room for one row keeps that row alone.
        loop {
            let gaps = (last - first) as f32;
            let sum: f32 = (first..=last).map(height).sum();
            if sum + (gaps + 1.0) * LYRIC_GAP > view_h {
                break;
            }
            let above: f32 =
                (first..active).map(height).sum::<f32>() + (active - first) as f32 * LYRIC_GAP;
            let below: f32 =
                (active + 1..=last).map(height).sum::<f32>() + (last - active) as f32 * LYRIC_GAP;
            match (first > 0, last + 1 < count) {
                (true, true) if above <= below => first -= 1,
                (true, true) | (false, true) => last += 1,
                (true, false) => first -= 1,
                (false, false) => break,
            }
        }
        // A run of tall, wrapped rows can still overrun a short viewport: drop the taller end
        // until it fits with the rows almost touching.
        loop {
            let gaps = (last - first) as f32;
            let sum: f32 = (first..=last).map(height).sum();
            if gaps <= 0.0 || sum <= view_h {
                break;
            }
            let above: f32 = (first..active).map(height).sum();
            let below: f32 = (active + 1..=last).map(height).sum();
            if first < active && (last == active || above >= below) {
                first += 1;
            } else if last > active {
                last -= 1;
            } else {
                break;
            }
        }
        let gaps = (last - first) as f32;
        let sum: f32 = (first..=last).map(height).sum();
        // A sheet with room to spare keeps its designed spacing and sits in the middle of the
        // page rather than stretching its lines apart; anything longer fills the page.
        if first == 0 && last + 1 == count {
            let block = sum + gaps * LYRIC_GAP;
            if block <= view_h {
                return Some((first, last, LYRIC_GAP, (view_h - block) * 0.5));
            }
        }
        let gap = if gaps > 0.0 {
            ((view_h - sum) / gaps).max(0.0)
        } else {
            LYRIC_GAP
        };
        Some((first, last, gap, 0.0))
    }

    /// Starts (or extends) the window in which manual scrolling keeps the lyrics still.
    pub fn note_lyric_scroll(&mut self) {
        if !self.playback.playing {
            return;
        }
        self.playback.lyric_hold_until = self.playback.clock + LYRIC_HOLD_SECS;
        self.playback.lyric_hold_shown = LYRIC_HOLD_SECS.ceil() as u32;
    }

    /// Places the active lyric line so every row in view is whole: the gap between rows is
    /// solved so an exact run of rows fills the viewport, and the run grows from the active
    /// line on its shorter side, so that line sits as near the middle as the list allows.
    /// Returns true when the solved gap or pad changed and the page has to be drawn again.
    pub(crate) fn follow_lyric(&mut self, tx: &mut Tx) -> bool {
        let count = self.playback.lyrics.lines.len();
        let Some(active) = self.playback.lyric_index.filter(|index| *index < count) else {
            self.playback.lyric_fit_applied = None;
            return false;
        };
        let Some((first, _, gap, pad)) = self.lyric_fit() else {
            // The page has not drawn yet, so there is no run to solve for: centre the line the
            // plain way. Poll asks for the frame that brings the viewport's height, and places
            // the run once it has it.
            self.playback.lyric_fit_applied = None;
            tx.scroll_center_in_instant("song/lyrics-body", format!("song/lyric/{active}"));
            return false;
        };
        self.playback.lyric_fit_applied = Some((first, gap, pad));
        let changed = (gap - self.playback.lyric_gap).abs() > 0.01
            || (pad - self.playback.lyric_pad).abs() > 0.01;
        self.playback.lyric_gap = gap;
        self.playback.lyric_pad = pad;
        if pad > 0.0 {
            // A sheet shorter than the page sits in the middle of it: its own pads are the
            // only scroll there is.
            tx.scroll_to_instant("song/lyrics-body", 0.0, 0.0);
        } else {
            // The run's first row at the top of the viewport: the row above it is scrolled fully
            // out, and the gap was solved so the row after the run starts exactly at the end.
            tx.scroll_key_to(format!("song/lyric/{first}"), 0.0);
        }
        changed
    }

    pub fn cancel_sleep(&mut self, tx: &mut Tx) {
        self.playback.sleep.clear();
        self.playback.sleep_sheet_open = false;
        tx.instant();
    }

    /// Whole seconds still left on the lyrics hold, for the countdown pill. Zero when idle.
    pub fn lyric_hold_remaining(&self) -> u32 {
        if self.playback.lyric_hold_until <= self.playback.clock {
            0
        } else {
            ((self.playback.lyric_hold_until - self.playback.clock).ceil() as u32).max(1)
        }
    }

    /// Seeks to an absolute position without changing whether playback is running. Used by the
    /// system Now Playing scrubber, where scrubbing a paused song must leave it paused.
    pub fn seek_to_ms(&mut self, ms: u64, tx: &mut Tx) {
        let Some(player) = &self.playback.player else {
            return;
        };
        let position = if self.playback.duration_ms > 0 {
            ms.min(self.playback.duration_ms)
        } else {
            ms
        };
        player.seek(position as f64 / 1000.0);
        self.playback.position_ms = position;
        self.playback.lyric_index = self.playback.lyrics.index_at(position);
        self.playback.lyric_hold_until = 0.0;
        self.follow_lyric(tx);
        self.publish_now_playing();
        tx.instant();
    }

    pub fn prev_song(&mut self, tx: &mut Tx) {
        if let Some(prev) = self.neighbour(-1) {
            self.open_song(&prev, tx);
        }
    }

    /// The song after this one inside the list, without wrapping.
    fn adjacent(&self, delta: i32) -> Option<String> {
        let current = self
            .playback
            .playing_id
            .as_deref()
            .or(self.list.selected.as_deref())
            .and_then(|id| self.list.songs.iter().position(|s| s.id == id))?;
        let next = current as i64 + i64::from(delta);
        if next < 0 || next >= self.list.songs.len() as i64 {
            return None;
        }
        Some(self.list.songs[next as usize].id.clone())
    }

    /// Jumps to the timestamp of lyric line `index`, which is what a tap on that line means.
    pub fn seek_to_line(&mut self, index: usize, tx: &mut Tx) {
        let Some(line) = self.playback.lyrics.lines.get(index) else {
            return;
        };
        let at_ms = line.at_ms;
        let Some(player) = &self.playback.player else {
            return;
        };
        let at_ms = if self.playback.duration_ms > 0 {
            at_ms.min(self.playback.duration_ms)
        } else {
            at_ms
        };
        if !player.is_playing() {
            start_player(player);
            self.playback.playing = player.is_playing();
        }
        player.seek(at_ms as f64 / 1000.0);
        self.playback.position_ms = at_ms;
        self.playback.lyric_index = self.playback.lyrics.index_at(at_ms).or(Some(index));
        self.playback.lyric_hold_until = 0.0;
        self.follow_lyric(tx);
        self.publish_now_playing();
        tx.instant();
    }

    /// Adopts the current song's lyrics, forgetting where the last song's rows were drawn.
    pub(super) fn adopt_lyrics(&mut self, lyrics: Lyrics) {
        self.playback.lyrics = lyrics;
        self.playback.lyric_rects.clear();
        self.playback.lyric_gap = LYRIC_GAP;
        self.playback.lyric_pad = 0.0;
        self.playback.lyric_fit_applied = None;
    }

    /// Scrubs to `fraction` of the song. The player takes the seek at once (so a drag hears
    /// the new audio on its first Move), and the lyrics follow to the matching line.
    pub fn seek_fraction(&mut self, fraction: f32, tx: &mut Tx) {
        let Some(player) = &self.playback.player else {
            return;
        };
        let fraction = fraction.clamp(0.0, 1.0);
        let position_ms = (self.playback.duration_ms as f64 * f64::from(fraction)) as u64;
        // Scrubbing is a play action: start a paused (or finished) song here too.
        if !player.is_playing() {
            start_player(player);
            self.playback.playing = player.is_playing();
        }
        player.seek(position_ms as f64 / 1000.0);
        self.playback.position_ms = position_ms;
        self.playback.lyric_index = self.playback.lyrics.index_at(self.playback.position_ms);
        self.playback.lyric_hold_until = 0.0;
        self.follow_lyric(tx);
        self.publish_now_playing();
        tx.instant();
    }

    /// Taps the repeat control: list, then one, then off, saved with the other UI settings.
    pub fn cycle_repeat(&mut self, tx: &mut Tx) {
        self.settings.repeat = self.settings.repeat.next();
        self.persist_ui_settings();
        tx.instant();
    }
}
