//! The per-frame poll: commits finished jobs, advances playback and drives timed UI.

use super::*;

impl State {
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        self.playback.clock = clock;
        let visible = tx.window_visible();

        // An upload lands part by part; while the add page waits it reads how far the round
        // has come, so poll on a slow tick and redraw when another part is home.
        // A song that is still downloading or decoding keeps a slow poll alive so Rune's iOS
        // background driver keeps the app's background task renewed while the screen is locked.
        if self.playback.audio_loading {
            tx.wake_at(clock + 0.5);
        }

        if self.drafts.add.uploading && self.screen == Screen::Add {
            let sent = self.cloud.upload_sent.load(Ordering::Relaxed);
            if sent != self.cloud.upload_shown {
                self.cloud.upload_shown = sent;
                changed = true;
            }
            tx.wake_after(std::time::Duration::from_millis(250));
        }

        // List covers decode a few a frame; every batch asks for the next one.
        if self.load_cover_thumbs() {
            changed = true;
            tx.instant();
        }

        // A wheel, touch pan or drag on the lyrics counts as reading: hold the auto-centring
        // for three seconds after the last one.
        let scroll_events = self.playback.lyric_scroll_events.get();
        if scroll_events != self.playback.lyric_scroll_seen {
            self.playback.lyric_scroll_seen = scroll_events;
            if self.playback.playing {
                let was_holding = self.playback.lyric_hold_until > clock;
                self.playback.lyric_hold_until = clock + LYRIC_HOLD_SECS;
                let seconds = LYRIC_HOLD_SECS.ceil() as u32;
                // The pill only reads whole seconds: a scroll frame that renews the hold
                // without changing them needs no view run.
                if !was_holding || self.playback.lyric_hold_shown != seconds {
                    self.playback.lyric_hold_shown = seconds;
                    changed = true;
                }
            }
        }

        if self.list.index_dirty {
            self.list
                .index
                .rebuild(&self.list.songs, &self.paths.cache_root);
            self.list.index_dirty = false;
            changed = true;
        }

        // The launch read is the one cloud step that happens before the user asks for
        // anything: its answer either opens the first round or sends the reader to the form.
        if let Some(event) = self.cloud.credential_latest.take() {
            changed = true;
            self.finish_credential(event, tx);
            tx.instant();
        }

        if let Some(result) = self.cloud.prefetch_latest.take() {
            changed = true;
            self.finish_prefetch(result);
        }

        if let Some(result) = self.cloud.sync_latest.take() {
            changed = true;
            match result {
                Ok(report) => {
                    let unchanged = report.unchanged;
                    self.list.songs = report.library.songs;
                    self.refresh_cache_stats();
                    // An unchanged round holds the bytes this device already wrote.
                    if !unchanged {
                        self.save_library();
                    }
                    self.cloud.sync = SyncState::Idle;
                    self.clear_notice();
                    self.cloud.conn = ConnState::Ready {
                        created_bucket: report.created_bucket,
                        created_library: report.created_library,
                    };
                    self.cloud.last_sync_ms = crate::model::now_ms();
                    // A fresh manifest may name covers or lyrics that were missing before.
                    self.cloud.prefetch_failed_covers.clear();
                    self.cloud.prefetch_failed_lyrics.clear();
                    self.start_prefetch();
                    if let Some(id) = &self.playback.playing_id {
                        if !self.list.songs.iter().any(|s| &s.id == id) {
                            self.stop_audio();
                            self.playback.playing_id = None;
                        }
                    }
                }
                Err(error) => {
                    self.cloud.sync = SyncState::Error;
                    self.cloud.conn = ConnState::Error(error.clone());
                    self.notice(error, clock);
                }
            }
            tx.instant();
        }

        if let Some(result) = self.cloud.upload_latest.take() {
            changed = true;
            self.drafts.add.uploading = false;
            match result {
                Ok(song) => {
                    self.list.songs.retain(|s| s.id != song.id);
                    self.list.songs.push(song);
                    crate::model::song::sort_songs(&mut self.list.songs);
                    self.refresh_cache_stats();
                    self.save_library();
                    self.drafts.add.reset();
                    self.enter(Screen::Music);
                    self.ui.toast = Some(crate::t!("toast.uploaded").into());
                    self.ui.toast_until = clock + 3.0;
                }
                Err(error) => self.drafts.add.error = Some(error),
            }
            tx.instant();
        }

        if let Some(result) = self.cloud.load_latest.take() {
            changed = true;
            self.finish_load(result);
            tx.instant();
        }

        if let Some(result) = self.cloud.edit_latest.take() {
            changed = true;
            self.drafts.edit.saving = false;
            match result {
                Ok(song) => {
                    self.replace_song(song);
                    self.refresh_cache_stats();
                    // The edit may have replaced the cover; the page shows it at once.
                    self.adopt_cover_image();
                    self.publish_now_playing();
                    self.drafts.edit.reset();
                    self.enter(Screen::Song);
                    self.ui.toast = Some(crate::t!("toast.edited").into());
                    self.ui.toast_until = clock + 3.0;
                }
                Err(error) => self.drafts.edit.error = Some(error),
            }
            tx.instant();
        }

        if let Some(result) = self.cloud.lyrics_latest.take() {
            changed = true;
            self.drafts.lyrics_edit.saving = false;
            match result {
                Ok(song) => {
                    let text = std::fs::read_to_string(song.lyrics_path_in(&self.paths.cache_root))
                        .unwrap_or_default();
                    // The playing page shows these lyrics, so it takes the new text now.
                    if self.list.selected.as_deref() == Some(song.id.as_str()) {
                        self.adopt_lyrics(lyrics::parse(&text));
                    }
                    self.replace_song(song);
                    self.refresh_cache_stats();
                    let back = self.lyrics_edit_back;
                    self.drafts.lyrics_edit.reset();
                    // A save from the edit page lands on the song, where the cover and text it
                    // just wrote are visible; one from the lyrics page shows the new lyrics.
                    let target = if back == Screen::Edit {
                        Screen::Song
                    } else {
                        back
                    };
                    self.enter(target);
                    self.ui.toast = Some(crate::t!("toast.lyrics_saved").into());
                    self.ui.toast_until = clock + 3.0;
                }
                Err(error) => self.drafts.lyrics_edit.error = Some(error),
            }
            tx.instant();
        }

        if let Some(result) = self.cloud.order_latest.take() {
            changed = true;
            match result {
                Ok(library) => {
                    self.list.songs = library.songs;
                    self.refresh_cache_stats();
                }
                Err(error) => {
                    // The local order stands until the next refresh pulls the cloud's back.
                    self.ui.toast = Some(error);
                    self.ui.toast_until = clock + 4.0;
                }
            }
            tx.instant();
        }

        if let Some(result) = self.cloud.delete_latest.take() {
            changed = true;
            match result {
                Ok(()) => {
                    if let Some(id) = &self.playback.playing_id {
                        if !self.list.songs.iter().any(|s| &s.id == id) {
                            self.stop_audio();
                            self.playback.playing_id = None;
                        }
                    }
                    self.refresh_cache_stats();
                    self.save_library();
                    self.enter(Screen::Music);
                    self.ui.toast = Some(crate::t!("toast.deleted").into());
                    self.ui.toast_until = clock + 3.0;
                }
                Err(error) => {
                    self.ui.toast = Some(error);
                    self.ui.toast_until = clock + 4.0;
                }
            }
            tx.instant();
        }

        // Drain player events on every poll, not only while the transport is playing: an
        // `Ended` event left over from a pass that already finished must not advance a song the
        // user has just restarted.
        let events = self
            .playback
            .player
            .as_ref()
            .map(|player| player.take_events())
            .unwrap_or_default();
        let ended_event = events
            .iter()
            .any(|event| matches!(event, AudioEvent::Ended));
        let interrupted_event = events
            .iter()
            .any(|event| matches!(event, AudioEvent::Interrupted));
        let resumed_event = events
            .iter()
            .any(|event| matches!(event, AudioEvent::Resumed));

        // The output is terminal once the framework loses the device. Drop the dead player and
        // say why; the next play opens the song again and builds a fresh output.
        let lost = self
            .playback
            .player
            .as_ref()
            .is_some_and(|player| matches!(player.state(), AudioOutputState::DeviceLost(_)));
        if lost {
            self.stop_audio();
            let message: String = crate::t!("error.audio_lost").into();
            self.playback.audio_error = Some(message.clone());
            self.ui.toast = Some(message);
            self.ui.toast_until = clock + 4.0;
            changed = true;
        }

        // iOS took the audio session for another app, a call or Siri: the framework suspended
        // the player into `Interrupted` and woke us through its waker. Show the paused transport
        // without calling `pause()` on the player, so an interruption the system clears with
        // ShouldResume comes back on its own (the matching `Resumed` event puts the transport
        // back into playing).
        if interrupted_event && !resumed_event && self.playback.playing {
            if let Some(player) = &self.playback.player {
                let rate = u64::from(player.sample_rate().max(1));
                self.playback.position_ms = player
                    .frame_position()
                    .saturating_mul(1_000)
                    .saturating_div(rate);
            }
            self.playback.playing = false;
            self.publish_now_playing();
            changed = true;
        }
        if resumed_event && !self.playback.playing && self.playback.player.is_some() {
            self.playback.playing = true;
            self.playback.lyric_hold_until = 0.0;
            self.follow_lyric(tx);
            self.publish_now_playing();
            changed = true;
        }

        if self.playback.playing {
            let mut snapshot: Option<u64> = None;
            let mut still = false;
            if let Some(player) = &self.playback.player {
                // The clip position, not position().duration(): that is time heard since open,
                // so it ignores a seek and every lyric after one would be wrong.
                let rate = u64::from(player.sample_rate().max(1));
                snapshot = Some(
                    player
                        .frame_position()
                        .saturating_mul(1_000)
                        .saturating_div(rate),
                );
                still = player.is_playing();
            }
            if ended_event {
                self.advance_after_end(tx);
                changed = true;
            } else if let Some(position) = snapshot {
                // Only the playback pages draw the progress and lyrics. While the list is up
                // the position and line still advance, but a new position must not rebuild and
                // lay out the list ten times a second beside the reader's scrolling.
                let playback_page = matches!(self.screen, Screen::Song | Screen::Lyrics);
                if position != self.playback.position_ms {
                    self.playback.position_ms = position;
                    changed |= playback_page;
                }
                let index = self.playback.lyrics.index_at(position);
                if index != self.playback.lyric_index {
                    self.playback.lyric_index = index;
                    if playback_page {
                        // While the user is reading elsewhere the highlight still moves, but the
                        // viewport stays where they put it.
                        if self.playback.lyric_hold_until <= clock {
                            self.follow_lyric(tx);
                        }
                        changed = true;
                    }
                }
                // The player stopped on its own (the framework paused it, or a test parked
                // it): turn the transport paused on the next poll.
                if still != self.playback.playing {
                    self.playback.playing = still;
                    self.publish_now_playing();
                    changed = true;
                }
                // Only the visible playback page needs progress frames; hidden or locked
                // screens are driven by audio events and timers instead of a periodic poll.
                if still && playback_page && visible {
                    tx.wake_at(clock + 0.10);
                }
            }
        }

        // The record turns with the audio. Integrating the app clock keeps the speed steady
        // and freezes the disc exactly where it is when playback pauses; the clamp skips the
        // gap after the machine wakes from sleep instead of snapping the label round.
        if self.playback.playing && self.playback.player.is_some() {
            if self.playback.record_spun_at < 0.0 {
                self.playback.record_spun_at = clock;
            }
            let step = (clock - self.playback.record_spun_at).clamp(0.0, 0.25);
            self.playback.record_spun_at = clock;
            if step > 0.0 {
                let turn = std::f32::consts::TAU / RECORD_TURN_SECS as f32;
                self.playback.record_angle.set(
                    (self.playback.record_angle.get() + step as f32 * turn) % std::f32::consts::TAU,
                );
            }
            // Only the song page draws the disc, so only it pays for display-rate frames.
            // A zero wake asks for the display's next frame instead of arming a timer: a
            // timer wake lands beside the display link's own frame and draws the disc
            // twice in a row (17 ms of turn, then 2 ms), which reads as a shaking label.
            if visible && self.screen == Screen::Song {
                tx.wake_after(std::time::Duration::ZERO);
            }
        } else {
            self.playback.record_spun_at = clock;
        }

        // The cue arm answers playback with its own pace. The rest pose is a few degrees off
        // the groove, and a lever carries the arm between them: it eases off its rest, moves
        // at nearly one pace and settles, all on the app clock, so the swing is the same at
        // any frame rate. A page that does not draw the arm lands the pose at once instead.
        let want = if self.playback.playing && self.playback.player.is_some() {
            0.0
        } else {
            CUE_REST
        };
        if self.screen != Screen::Song {
            self.playback.cue_from = want;
            self.playback.cue_to = want;
            self.playback.cue_angle.set(want);
        } else {
            if self.playback.cue_to != want {
                self.playback.cue_from = self.playback.cue_angle.get();
                self.playback.cue_to = want;
                self.playback.cue_started_at = clock;
            }
            if self.playback.cue_angle.get() != want {
                let t = ((clock - self.playback.cue_started_at) / CUE_SECS).clamp(0.0, 1.0) as f32;
                let carried = t * t * (3.0 - 2.0 * t);
                self.playback
                    .cue_angle
                    .set(self.playback.cue_from + (want - self.playback.cue_from) * carried);
                if t < 1.0 && visible {
                    // Display-rate frames, exactly like the disc: the arm is a moving part,
                    // not a value that can be scheduled at 60 Hz beside the display link.
                    tx.wake_after(std::time::Duration::ZERO);
                }
            }
        }

        // A song's rows are drawn again for it, and each reports where it was drawn: the run
        // of whole rows is placed from those heights, so a different song starts over.
        let lines = self.playback.lyrics.lines.len();
        if self.playback.lyric_rects.len() != lines {
            self.playback.lyric_rects = (0..lines).map(|_| Live::new([0.0; 4])).collect();
            self.playback.lyric_fit_applied = None;
        }

        // A new active line, a resized viewport or a freshly drawn row moves the run that
        // fills the page: place it again, unless the reader has scrolled away from it.
        if self.screen == Screen::Lyrics
            && self.playback.lyric_index.is_some()
            && self.playback.lyric_hold_until <= clock
        {
            match self.lyric_fit() {
                // The page has not drawn yet, so its height is still unknown: ask for the frame
                // that reports it. Once it is known the run is placed once and stays.
                None => {
                    if self.playback.lyric_viewport.get() <= 0.0 {
                        tx.request_poll();
                    }
                }
                Some((first, last, gap, pad)) => {
                    if !same_fit(Some((first, gap, pad)), self.playback.lyric_fit_applied)
                        && self.follow_lyric(tx)
                    {
                        changed = true;
                    }
                    // A row the page has not drawn yet has no height to solve with: ask for the
                    // frame that draws it, so the run is solved from real heights rather than
                    // counting a wrapped line as one.
                    if (first..=last).any(|index| {
                        self.playback
                            .lyric_rects
                            .get(index)
                            .is_none_or(|rect| rect.get()[3] <= 0.0)
                    }) {
                        tx.request_poll();
                    }
                }
            }
        }

        if self.playback.lyric_hold_until > 0.0 {
            let remaining = self.lyric_hold_remaining();
            if clock >= self.playback.lyric_hold_until {
                self.playback.lyric_hold_until = 0.0;
                self.playback.lyric_hold_shown = 0;
                if self.playback.playing {
                    self.follow_lyric(tx);
                }
                changed = true;
            } else {
                if remaining != self.playback.lyric_hold_shown {
                    self.playback.lyric_hold_shown = remaining;
                    changed = true;
                }
                // The pill counts whole seconds; wake often enough to catch each boundary.
                if visible {
                    tx.wake_at(clock + 0.25);
                }
            }
        }

        if self.playback.sleep.active() {
            changed = true;
            if self.playback.sleep.tick(clock) {
                if let Some(player) = &self.playback.player {
                    player.pause();
                }
                self.playback.playing = false;
                self.publish_now_playing();
                self.playback.sleep.clear();
                self.playback.sleep_sheet_open = false;
                tx.instant();
                changed = true;
            } else {
                // The header pill counts down in whole seconds, so the timer asks for a wake
                // once a second; nothing else in an idle app does.
                tx.wake_at(clock + 1.0);
            }
        }

        if self.ui.toast_until > 0.0 && clock >= self.ui.toast_until {
            self.ui.toast = None;
            self.ui.toast_until = 0.0;
            changed = true;
        } else if self.ui.toast.is_some() && self.ui.toast_until > clock {
            // A toast is the only timer that does not belong to playback or a worker.
            tx.wake_at(self.ui.toast_until);
        }

        // The banner over the list is a notice too: it hands the room back once the reader has
        // had time to read it, and the failure stays in the settings card.
        if self.cloud.sync_message_until > 0.0 && clock >= self.cloud.sync_message_until {
            self.clear_notice();
            // A poll is not input: without this the banner would unmount in one frame
            // instead of fading out and closing its slot.
            tx.animated();
            changed = true;
        } else if self.cloud.sync_message.is_some() && self.cloud.sync_message_until > clock {
            tx.wake_at(self.cloud.sync_message_until);
        }

        changed
    }
}
