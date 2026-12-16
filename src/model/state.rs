use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use rune::{
    AudioClipPlayer, AudioEvent, AudioOutputState, Image, ImageCache, Latest, Live, TextEdit, Tx,
    Waker,
};

use super::lyrics::{self, Lyrics};
use super::search::{self, LyricHit, SearchIndex};
use super::settings::{self, Appearance, RepeatMode, Settings};
use super::song::{Library, Song};
use super::timer::SleepTimer;
use super::{
    CUE_REST, CUE_SECS, LYRIC_GAP, LYRIC_HOLD_SECS, LYRIC_ROW_H, NOTICE_SECS, RECORD_TURN_SECS,
};
use crate::cache;
use crate::cloud;
use crate::now_playing::{NowPlayingInfo, RemoteCommand};
use crate::vault;
// The music page's collapsible mini player is laid out there, but the observer needs its full
// height to bring it back after the user has tucked it away.
use crate::ui::music::MINI_H as MUSIC_MINI_H;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Music,
    Song,
    Lyrics,
    Add,
    Settings,
    /// One song's title, artist and cover.
    Edit,
    /// One song's lyrics text.
    EditLyrics,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncState {
    #[default]
    Idle,
    Syncing,
    Error,
}

#[derive(Clone, Debug, Default)]
pub enum ConnState {
    #[default]
    Unset,
    Configured,
    Checking,
    Ready {
        created_bucket: bool,
        created_library: bool,
    },
    Error(String),
}

/// What a credential-store worker brought back to `poll`.
pub enum CredentialEvent {
    /// The vault was read at launch. `None` means it holds nothing for this device.
    Loaded(Result<Option<vault::Credential>, String>),
    /// A plaintext pair an older build left in `settings.json` was moved into the vault.
    Migrated(Result<(), String>),
}

#[derive(Clone, Debug, Default)]
pub struct SyncReport {
    pub created_bucket: bool,
    pub created_library: bool,
    /// The bucket's manifest version matched this device's, so nothing was downloaded.
    pub unchanged: bool,
    pub library: Library,
}

pub struct LoadedSong {
    pub player: AudioClipPlayer,
    pub duration_ms: u64,
    pub cover: Option<Vec<u8>>,
    pub lyrics: Option<String>,
}

/// The edit page's fields, copied out of the song when the page opens.
#[derive(Default)]
pub struct EditDraft {
    pub song_id: String,
    pub title: TextEdit,
    pub artist: TextEdit,
    /// A newly picked cover; `None` keeps the current one.
    pub cover: Option<rune::FileHandle>,
    pub error: Option<String>,
    pub saving: bool,
}

impl EditDraft {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn ready(&self) -> bool {
        !self.song_id.is_empty() && !self.title.text.trim().is_empty() && !self.saving
    }
}

/// The lyrics editor's buffer.
#[derive(Default)]
pub struct LyricsDraft {
    pub song_id: String,
    pub text: TextEdit,
    /// A picked `.lrc` that replaces the buffer when the page saves.
    pub file: Option<rune::FileHandle>,
    pub error: Option<String>,
    pub saving: bool,
}

impl LyricsDraft {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Default)]
pub struct AddDraft {
    pub audio: Option<rune::FileHandle>,
    pub cover: Option<rune::FileHandle>,
    pub lyrics: Option<rune::FileHandle>,
    pub title: TextEdit,
    pub artist: TextEdit,
    pub error: Option<String>,
    pub uploading: bool,
}

impl AddDraft {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn ready(&self) -> bool {
        self.audio.is_some() && !self.title.text.trim().is_empty()
    }
}

pub struct SettingsForm {
    pub account: TextEdit,
    pub access: TextEdit,
    pub secret: TextEdit,
}

impl SettingsForm {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            account: TextEdit::new(s.account.clone()),
            access: TextEdit::new(s.access_key.clone()),
            secret: TextEdit::new(s.secret_key.clone()),
        }
    }
}

impl Default for SettingsForm {
    fn default() -> Self {
        Self::from_settings(&Settings::default())
    }
}

/// One song's decoded list thumbnail, tagged with the asset revision its pixels came
/// from: an edited cover keeps the file name, so the revision is what tells a fresh decode
/// of the new bytes from a cached one.
pub struct CoverThumb {
    pub rev: u64,
    pub image: Image,
}

/// The music list's collapsing chrome: the mini player below the rows tucks away while the
/// list is scrolled on and comes back when it is pulled back. The top bar never moves. The
/// view binds these values to the mini player's height and opacity with a spring and the list's
/// scroll observer writes them, so scrolling moves it without ever running the view.
#[derive(Clone)]
pub struct MusicChrome {
    /// The mini player's laid-out height: `MUSIC_MINI_H` while it is out, `0.0` once away.
    pub mini_h: Live<f32>,
    /// `1.0` while the mini player is out, `0.0` once it is away; it fades as it travels.
    pub opacity: Live<f32>,
    /// Where the list was in the last observer frame, so the observer can read a direction.
    last_y: Live<f32>,
    /// Travel accumulated in the current direction, so tiny trackpad deltas (iPhone Mirroring
    /// sends sub-point steps) still add up to the two-point hysteresis instead of resetting
    /// against each other every frame.
    travel: Live<f32>,
}

impl MusicChrome {
    fn new() -> Self {
        Self {
            mini_h: Live::new(MUSIC_MINI_H),
            opacity: Live::new(1.0),
            last_y: Live::new(0.0),
            travel: Live::new(0.0),
        }
    }

    /// Brings the mini player back. A pull back up the list asks for this, and so do the page's
    /// own actions that lead back to the list (opening the search box or reorder mode, landing).
    pub fn show(&self) {
        self.mini_h.set(MUSIC_MINI_H);
        self.opacity.set(1.0);
    }

    /// Tucks the mini player away while the reader moves on down the list.
    fn hide(&self) {
        self.mini_h.set(0.0);
        self.opacity.set(0.0);
    }

    /// The list body's `on_scroll_offset`: the mini player travels with the finger, the wheel
    /// and its momentum. A programmatic landing (the playing row centred on arrival, a glide
    /// back to the top) is someone else's motion, so it leaves the mini player as it finds it;
    /// a layout pass that reports the same offset changes nothing.
    pub fn follow(&self, at: rune::ScrollPos) {
        let y = at.offset[1];
        let previous = self.last_y.get();
        self.last_y.set(y);
        if !matches!(
            at.source,
            rune::ScrollSource::Direct | rune::ScrollSource::Momentum
        ) {
            self.travel.set(0.0);
            return;
        }
        let delta = y - previous;
        let mut travel = self.travel.get();
        if (delta > 0.0 && travel < 0.0) || (delta < 0.0 && travel > 0.0) {
            travel = 0.0;
        }
        travel += delta;
        // At the top the mini player is always out; otherwise the direction of travel decides.
        // Two points of hysteresis keeps a resting hand's jitter from flicking it in and out
        // while a real reversal still turns it at once. Accumulating the travel matters on a
        // trackpad that reports sub-point increments: each step is tiny, but the run adds up.
        // At the end of the list a bounce can report a small backward offset; only a real pull
        // with room left below it brings the mini player back.
        const TURN: f32 = 2.0;
        let at_end = y >= at.max[1] - 0.5;
        if y <= 0.5 || (travel < -TURN && !at_end) {
            self.travel.set(0.0);
            self.show();
        } else if travel > TURN {
            self.travel.set(0.0);
            self.hide();
        } else {
            self.travel.set(travel);
        }
    }

    /// The list's offset as the observer last read it, for the tests that drive a drag.
    #[cfg(test)]
    pub fn offset(&self) -> f32 {
        self.last_y.get()
    }
}

/// A two-finger trackpad scroll read as a page pull. Touch drags reach the page pulls through
/// the gesture arena; a trackpad reports the same two-finger movement as wheel deltas, so
/// these fields carry the travel of one gesture between events. View-only.
#[derive(Default)]
pub struct TrackpadSwipe {
    /// Accumulated horizontal travel in points, positive right.
    pub dx: f32,
    /// Accumulated downward travel in points, positive down.
    pub dy: f32,
    /// The axis the gesture decided on after its opening motion.
    pub axis: SwipeAxis,
    /// True between a phased gesture's start and end.
    pub phased: bool,
    /// This gesture already switched pages, so it cannot fire a second time.
    pub fired: bool,
    /// Clock time of the last delta, so a paused unphased wheel run starts over.
    pub at: f64,
    /// True once a gesture has latched onto a page it declines (a vertical scroll, or a
    /// downward pull on a page without one), so every later event stays with the scroll view.
    pub declined: bool,
    /// True while an unphased wheel run is still being accumulated; a pause resets it.
    pub active: bool,
}

/// The axis a trackpad page pull latched onto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwipeAxis {
    #[default]
    None,
    Horizontal,
    Vertical,
}

impl TrackpadSwipe {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

mod cloud_ops;
mod parts;
mod playback;
mod poll;
pub use parts::{CloudState, Drafts, LayoutState, ListState, Paths, PlaybackState, UiState};

pub struct State {
    pub screen: Screen,
    /// The travel of the current trackpad two-finger swipe, for the page pulls.
    pub trackpad: TrackpadSwipe,
    /// Set when another page hands the view back to the list. The list consumes it as it
    /// mounts and centres the song playing now, so a reader who comes back from the song page
    /// or the settings lands on the row the music is on instead of wherever the list was left.
    pub land_on_playing: bool,
    /// The page the lyrics editor was opened from. The lyrics page has its own pencil, so the
    /// editor's back arrow (and a save) returns to the lyrics when it came from there, and to
    /// the song's fields when it came from the edit page.
    pub lyrics_edit_back: Screen,
    /// The page the full lyrics were opened from: the song page's preview, or the list's mini
    /// player. The lyrics page's back arrow (and a rightward pull) returns there, so leaving
    /// the lyrics never makes a detour through a page the reader never opened.
    pub lyrics_back: Screen,
    pub settings: Settings,
    pub list: ListState,
    pub cloud: CloudState,
    pub playback: PlaybackState,
    pub drafts: Drafts,
    pub paths: Paths,
    pub ui: UiState,
    pub layout: LayoutState,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> Self {
        let mut state = Self::build(
            cache::settings_path(),
            cache::library_path(),
            cache::cache_root(),
            true,
        );
        state.paths.etag_path = cache::library_etag_path();
        state
    }

    fn build(
        settings_path: PathBuf,
        library_path: PathBuf,
        cache_root: PathBuf,
        load_disk: bool,
    ) -> Self {
        let settings = if load_disk {
            settings::load(&settings_path)
        } else {
            Settings::default()
        };
        // The saved choice wins; an empty one follows the OS so a first launch already
        // reads in the user's language.
        crate::i18n::set_locale(if settings.language.is_empty() {
            crate::i18n::system_locale()
        } else {
            crate::i18n::find_locale(&settings.language).unwrap_or(0)
        });
        let mut songs = if load_disk {
            cache::load_library(&library_path)
                .map(|library| library.songs)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        cache::scan_cache(&cache_root, &mut songs);
        // The credential is not in `settings.json`; it is in the platform vault, and reading it
        // blocks (a Keychain may even prompt). A device that has an account on file asks the
        // vault on a worker thread and starts its first round when the answer lands. A file
        // that still carries the plaintext pair is moved into the vault instead: nothing is
        // lost if that move fails, because the file keeps it until it succeeds.
        let credential_latest: Latest<CredentialEvent> = Latest::default();
        let mut credential_pending = false;
        if load_disk && !settings.account.trim().is_empty() {
            credential_pending = true;
            if settings.is_configured() {
                let credential = vault::Credential {
                    access_key: settings.access_key.trim().to_string(),
                    secret_key: settings.secret_key.trim().to_string(),
                };
                credential_latest.request((), move |_| {
                    CredentialEvent::Migrated(vault::save(&credential))
                });
            } else {
                credential_latest.request((), |_| CredentialEvent::Loaded(vault::load()));
            }
        }
        let conn = if credential_pending {
            ConnState::Checking
        } else if settings.is_configured() {
            // Only a build that never reads the vault (tests, snapshots) gets here with the
            // pair already in hand.
            ConnState::Configured
        } else {
            ConnState::Unset
        };
        let form = SettingsForm::from_settings(&settings);
        let etag_path = library_path.with_file_name("library.etag");
        Self {
            screen: Screen::Music,
            trackpad: TrackpadSwipe::default(),
            land_on_playing: false,
            settings: settings,
            lyrics_edit_back: Screen::Edit,
            lyrics_back: Screen::Song,
            list: ListState {
                songs: songs,
                selected: None,
                search: TextEdit::new(""),
                search_open: false,
                reorder: false,
                sortable: rune_kit::SortableState::new(),
                music_chrome: MusicChrome::new(),
                index: SearchIndex::default(),
                index_dirty: true,
                cover_thumbs: HashMap::new(),
                covers_stale: true,
            },
            cloud: CloudState {
                prefetch_active: false,
                prefetch_failed_covers: Default::default(),
                prefetch_failed_lyrics: Default::default(),
                prefetch_latest: Latest::default(),
                sync: SyncState::Idle,
                conn: conn,
                sync_message: None,
                sync_message_until: 0.0,
                last_sync_ms: 0,
                credential_latest: credential_latest,
                credential_pending: credential_pending,
                sync_latest: Latest::default(),
                upload_latest: Latest::default(),
                upload_sent: Arc::new(AtomicU64::new(0)),
                upload_shown: 0,
                load_latest: Latest::default(),
                delete_latest: Latest::default(),
                edit_latest: Latest::default(),
                lyrics_latest: Latest::default(),
                order_latest: Latest::default(),
            },
            playback: PlaybackState {
                sleep: SleepTimer::default(),
                sleep_sheet_open: false,
                volume_popover: false,
                player: None,
                playing_id: None,
                audio_loading: false,
                audio_error: None,
                position_ms: 0,
                duration_ms: 0,
                playing: false,
                now_playing_art: None,
                lyrics: Lyrics::default(),
                lyric_index: None,
                lyric_hold_until: 0.0,
                lyric_hold_shown: 0,
                clock: 0.0,
                record_angle: Live::new(0.0),
                record_spun_at: -1.0,
                cue_angle: Live::new(CUE_REST),
                cue_from: CUE_REST,
                cue_to: CUE_REST,
                cue_started_at: 0.0,
                lyric_scroll_y: Live::new(0.0),
                lyric_scroll_events: Live::new(0.0),
                lyric_scroll_seen: 0.0,
                lyric_viewport: Live::new(0.0),
                lyric_rects: Vec::new(),
                lyric_gap: LYRIC_GAP,
                lyric_pad: 0.0,
                lyric_fit_applied: None,
                cover_image: None,
                image_cache: None,
                waker: None,
            },
            drafts: Drafts {
                add: AddDraft::default(),
                edit: EditDraft::default(),
                lyrics_edit: LyricsDraft::default(),
                form: form,
            },
            paths: Paths {
                settings_path: settings_path,
                library_path: library_path,
                etag_path: etag_path,
                cache_root: cache_root,
            },
            ui: UiState {
                toast: None,
                toast_until: 0.0,
                delete_confirm: None,
                clear_cache_confirm: false,
                remove_creds_confirm: false,
                lyrics_clear_confirm: false,
                cache_bytes: 0,
                cache_files: 0,
                cache_dirs: 0,
                ready: false,
            },
            layout: LayoutState {
                mobile: cfg!(any(target_os = "android", target_os = "ios")),
                phone_layout: cfg!(any(target_os = "android", target_os = "ios")),
                window_h: 0.0,
                chrome_h: 0.0,
            },
        }
    }

    /// A deterministic state for snapshots and tests. It never reads the user's files.
    pub fn with_fixtures() -> Self {
        let mut state = Self::build(PathBuf::new(), PathBuf::new(), PathBuf::new(), false);
        state.playback.image_cache =
            Some(ImageCache::new(std::sync::Arc::new(|| {}) as rune::Waker));
        state.list.songs = fixture_songs();
        state.list.selected = state.list.songs.first().map(|s| s.id.clone());
        state.playback.duration_ms = state.list.songs.first().map_or(0, |s| s.duration_ms);
        state.playback.lyrics = lyrics::parse(FIXTURE_LYRICS);
        state.screen = Screen::Music;
        state
    }

    /// A state that reads the files under these paths the way a launch does, including the
    /// vault read, with the fixture songs on top. Tests drive the launch path with it.
    #[cfg(test)]
    pub fn with_disk_at(
        settings_path: PathBuf,
        library_path: PathBuf,
        cache_root: PathBuf,
    ) -> Self {
        let mut state = Self::build(settings_path, library_path, cache_root, true);
        state.playback.image_cache =
            Some(ImageCache::new(std::sync::Arc::new(|| {}) as rune::Waker));
        state.list.songs = fixture_songs();
        state.list.selected = state.list.songs.first().map(|s| s.id.clone());
        state
    }

    #[cfg(test)]
    pub fn with_fixtures_at(
        settings_path: PathBuf,
        library_path: PathBuf,
        cache_root: PathBuf,
    ) -> Self {
        let mut state = Self::build(settings_path, library_path, cache_root, false);
        state.playback.image_cache =
            Some(ImageCache::new(std::sync::Arc::new(|| {}) as rune::Waker));
        state.list.songs = fixture_songs();
        state.list.selected = state.list.songs.first().map(|s| s.id.clone());
        state.playback.duration_ms = state.list.songs.first().map_or(0, |s| s.duration_ms);
        state.playback.lyrics = lyrics::parse(FIXTURE_LYRICS);
        state
    }

    pub fn go(&mut self, screen: Screen) {
        self.playback.volume_popover = false;
        // Reorder mode belongs to the list: leaving the page ends it, and the next visit
        // starts from a clean sortable state.
        if screen != Screen::Music && self.list.reorder {
            self.list.reorder = false;
            self.list.sortable = rune_kit::SortableState::new();
        }
        self.enter(screen);
    }

    /// Shows `screen`. A page that hands the view back to the list marks it, so the list
    /// centres the song playing now as it mounts; every other switch leaves the list's own
    /// viewport alone.
    fn enter(&mut self, screen: Screen) {
        if screen == Screen::Music && self.screen != Screen::Music {
            self.land_on_playing = true;
            // The list is arriving as a page again, so its bar and mini player come with it
            // instead of staying where the reader's last scroll left them.
            self.list.music_chrome.show();
        }
        self.screen = screen;
    }

    /// The music tab. From another page it shows the list, landing on the playing row as every
    /// page switch does; tapped again with the list already up, it drops the list back to its
    /// start and brings the bars out on the way, so the tab is always a way home.
    pub fn go_music(&mut self, tx: &mut Tx) {
        if self.screen == Screen::Music {
            self.list.music_chrome.show();
            tx.scroll_to("body", 0.0, 0.0);
        } else {
            self.go(Screen::Music);
        }
    }

    /// Opens the full lyrics from the page that leads to them, remembering that page for the
    /// back arrow, and places the follower on the line playing now.
    pub fn open_lyrics(&mut self, back: Screen, tx: &mut Tx) {
        self.go(Screen::Lyrics);
        self.lyrics_back = back;
        self.follow_lyric(tx);
        tx.instant();
    }

    pub fn back(&mut self) {
        self.playback.volume_popover = false;
        let target = match self.screen {
            // The lyrics page returns to whichever page opened it: the song page's preview, or
            // the list when the mini player's 词 led there.
            Screen::Lyrics => self.lyrics_back,
            // The lyrics editor can be opened from the edit page or from the lyrics page, so
            // its back arrow returns to whichever one opened it.
            Screen::EditLyrics => self.lyrics_edit_back,
            // An edit is opened from the song page, so its back arrow returns there.
            Screen::Edit => Screen::Song,
            Screen::Song | Screen::Add | Screen::Settings => Screen::Music,
            Screen::Music => return,
        };
        self.enter(target);
    }

    pub fn current_song(&self) -> Option<&Song> {
        self.list
            .selected
            .as_deref()
            .and_then(|id| self.list.songs.iter().find(|s| s.id == id))
            .or_else(|| {
                self.playback
                    .playing_id
                    .as_deref()
                    .and_then(|id| self.list.songs.iter().find(|s| s.id == id))
            })
    }

    /// The list rows a query leaves: the song, and the lyric line that matched when the hit
    /// came from the lyrics rather than from the title, artist or album.
    pub fn visible_rows(&self) -> Vec<(&Song, Option<&LyricHit>)> {
        // The same folding the rows paint their hits with, so a hit the filter finds is a hit
        // the list marks.
        let query = search::fold(self.list.search.text.trim());
        if query.is_empty() {
            return self.list.songs.iter().map(|song| (song, None)).collect();
        }
        self.list
            .songs
            .iter()
            .filter_map(|song| {
                if search::fields_match(song, &query) {
                    return Some((song, None));
                }
                self.list
                    .index
                    .lyric(&song.id, &query)
                    .map(|hit| (song, Some(hit)))
            })
            .collect()
    }

    /// The song indices of the rows the list is showing, in order. The list is virtualized, so
    /// its view captures this index list once and the mounted rows read their songs and lyric
    /// hits from it as they enter the window.
    pub fn visible_row_indices(&self) -> Vec<usize> {
        let query = search::fold(self.list.search.text.trim());
        if query.is_empty() {
            return (0..self.list.songs.len()).collect();
        }
        self.list
            .songs
            .iter()
            .enumerate()
            .filter_map(|(index, song)| {
                (search::fields_match(song, &query)
                    || self.list.index.lyric(&song.id, &query).is_some())
                .then_some(index)
            })
            .collect()
    }

    /// The lyric hit the row for song `song_index` shows under the current query, for a row
    /// built without rebuilding the whole visible list.
    pub fn lyric_hit_for(&self, song_index: usize) -> Option<&LyricHit> {
        let song = self.list.songs.get(song_index)?;
        let query = search::fold(self.list.search.text.trim());
        if query.is_empty() || search::fields_match(song, &query) {
            return None;
        }
        self.list.index.lyric(&song.id, &query)
    }

    pub fn open_song(&mut self, id: &str, tx: &mut Tx) {
        if self.current_song().is_some_and(|s| s.id == id) && self.playback.player.is_some() {
            self.enter(Screen::Song);
            return;
        }
        let Some(song) = self.list.songs.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        self.stop_audio();
        self.enter(Screen::Song);
        self.list.selected = Some(song.id.clone());
        self.playback.playing_id = Some(song.id.clone());
        self.playback.audio_loading = true;
        self.playback.audio_error = None;
        self.playback.position_ms = 0;
        self.playback.duration_ms = song.duration_ms;
        self.playback.lyric_index = None;
        self.playback.lyric_hold_until = 0.0;
        self.playback.lyric_hold_shown = 0;
        // A new record starts with its label upright, then turns once the audio does.
        self.playback.record_angle.snap(0.0);
        self.playback.cover_image = None;
        // The label is a local file once the song is cached, so it is drawn now instead of
        // waiting for `load_song`: that job decodes the whole track first (and on a first
        // play downloads it), which is exactly the wait the artwork used to sit through.
        self.adopt_cover_image();
        // Lyrics are small and local; show them immediately instead of waiting for the
        // audio decode.
        self.adopt_lyrics(
            std::fs::read(song.lyrics_path_in(&self.paths.cache_root))
                .ok()
                .map(|bytes| lyrics::parse(&String::from_utf8_lossy(&bytes)))
                .unwrap_or_default(),
        );

        let job = cloud::LoadJob {
            song: song.clone(),
            settings: self.settings.clone(),
            cache_root: self.paths.cache_root.clone(),
            volume: self.settings.volume,
        };
        self.publish_now_playing();
        self.cloud.load_latest.request(job, cloud::load_song);
        tx.instant();
    }

    /// Opens or closes reorder mode. The mode owns the list: the search box closes (its
    /// filtered order is not the list's) and the sortable list starts from a clean state.
    pub fn toggle_reorder(&mut self, tx: &mut Tx) {
        self.list.reorder = !self.list.reorder;
        self.list.sortable = rune_kit::SortableState::new();
        if self.list.reorder {
            self.list.music_chrome.show();
            self.list.search_open = false;
            self.list.search = TextEdit::new("");
            self.ui.toast = None;
        }
        tx.instant();
    }

    /// A sortable row moved from `from` to `to`, both indices of the list as it was drawn
    /// (`to` is the post-removal slot, as `SortableMove` defines it). The whole list is numbered
    /// again, then written to R2 as one manifest update.
    pub fn move_song(&mut self, from: usize, to: usize, tx: &mut Tx) {
        // Only reorder mode reorders, and a filtered list is not the list.
        if !self.list.reorder || !self.list.search.text.trim().is_empty() {
            return;
        }
        if from >= self.list.songs.len() {
            return;
        }
        let to = to.min(self.list.songs.len() - 1);
        if from == to {
            return;
        }
        let song = self.list.songs.remove(from);
        self.list.songs.insert(to, song);
        for (index, song) in self.list.songs.iter_mut().enumerate() {
            song.position = Some(((index as i64) + 1) * super::song::POSITION_STEP);
        }
        self.save_library();
        self.list.index_dirty = true;
        self.ui.toast = None;

        if self.settings.is_configured() {
            self.cancel_sync();
            let order = self
                .list
                .songs
                .iter()
                .map(|song| (song.id.clone(), song.position.unwrap_or(0)))
                .collect();
            let job = cloud::MoveJob {
                order,
                settings: self.settings.clone(),
                cache_root: self.paths.cache_root.clone(),
                library_path: self.paths.library_path.clone(),
                etag_path: self.paths.etag_path.clone(),
            };
            self.cloud.order_latest.request(job, cloud::move_songs);
        }
        tx.instant();
    }

    /// Lifts one song to the top of the list, from the pin at a reorder row's end. It is the
    /// same write a drag makes — the whole list numbered again and one manifest update — so a
    /// pin and a drag can never disagree about who is first. The toast names what moved; a song
    /// already first stays put and still says so.
    pub fn pin_song(&mut self, id: &str, tx: &mut Tx) {
        // Only reorder mode reorders, and a filtered list is not the list.
        if !self.list.reorder || !self.list.search.text.trim().is_empty() {
            return;
        }
        let Some(from) = self.list.songs.iter().position(|song| song.id == id) else {
            return;
        };
        if from > 0 {
            self.move_song(from, 0, tx);
        }
        let title = self.list.songs[0].title.clone();
        self.ui.toast = Some(crate::tf!("toast.pinned", &[("title", &title)]).into());
        self.ui.toast_until = tx.clock() + 3.0;
        tx.instant();
    }

    /// Puts a written song back into the list, keeping the list's order.
    fn replace_song(&mut self, song: Song) {
        match self.list.songs.iter_mut().find(|s| s.id == song.id) {
            Some(slot) => *slot = song,
            None => self.list.songs.push(song),
        }
        super::song::sort_songs(&mut self.list.songs);
    }

    /// `system_dark` is what the platform reports; the user's choice may override it.
    pub fn is_dark(&self, system_dark: bool) -> bool {
        self.settings.appearance.dark(system_dark)
    }

    /// The segmented control's index: 0 follows the system, 1 is English, 2 is Chinese.
    pub fn locale_choice(&self) -> usize {
        if self.settings.language.is_empty() {
            0
        } else {
            crate::i18n::find_locale(&self.settings.language).map_or(0, |index| index + 1)
        }
    }

    pub fn set_locale_choice(&mut self, choice: usize) {
        match choice {
            0 => {
                self.settings.language.clear();
                crate::i18n::set_locale(crate::i18n::system_locale());
            }
            1 => {
                self.settings.language = "en".into();
                crate::i18n::set_locale(0);
            }
            _ => {
                self.settings.language = "zh-CN".into();
                crate::i18n::set_locale(1);
            }
        }
        self.persist_ui_settings();
    }

    pub fn set_appearance(&mut self, index: usize) {
        self.settings.appearance = Appearance::from_index(index);
        self.persist_ui_settings();
    }

    pub fn set_row_h(&mut self, px: i32) {
        self.settings.row_h = px.clamp(settings::ROW_H_MIN, settings::ROW_H_MAX);
        self.persist_ui_settings();
    }

    pub fn set_nav_h(&mut self, px: i32) {
        self.settings.nav_h = px.clamp(settings::NAV_H_MIN, settings::NAV_H_MAX);
        self.persist_ui_settings();
    }

    /// The effective top distance: the saved value, or the platform's default while the
    /// slider has never been touched (20 pt on Android phones, 50 pt on iPhones, 0 on a
    /// desktop window or tablet).
    pub fn top_pad(&self) -> i32 {
        self.settings.top_pad.unwrap_or_else(|| {
            settings::default_top_pad(self.layout.phone_layout, cfg!(target_os = "ios"))
        })
    }

    pub fn set_nav_content_y(&mut self, px: i32) {
        self.settings.nav_content_y =
            px.clamp(settings::NAV_CONTENT_Y_MIN, settings::NAV_CONTENT_Y_MAX);
        self.persist_ui_settings();
    }

    pub fn set_top_pad(&mut self, px: i32) {
        self.settings.top_pad = Some(px.clamp(settings::TOP_PAD_MIN, settings::TOP_PAD_MAX));
        self.persist_ui_settings();
    }

    /// Returns whether the form factor changed, so the caller can request one more layout.
    pub fn update_phone_layout(&mut self, phone: bool) -> bool {
        if self.layout.phone_layout == phone {
            return false;
        }
        self.layout.phone_layout = phone;
        true
    }

    /// Appearance and layout are not secrets and change without a cloud round, so they are
    /// written straight to `settings.json`; the credentials in the same file are unchanged.
    fn persist_ui_settings(&self) {
        let _ = settings::save(&self.paths.settings_path, &self.settings);
    }
}

/// Whether two solved runs place the same row with the same gap and pad, to a sub-pixel.
fn same_fit(a: Option<(usize, f32, f32)>, b: Option<(usize, f32, f32)>) -> bool {
    match (a, b) {
        (Some((first, gap, pad)), Some((other, other_gap, other_pad))) => {
            first == other && (gap - other_gap).abs() < 0.01 && (pad - other_pad).abs() < 0.01
        }
        (None, None) => true,
        _ => false,
    }
}

fn fixture_songs() -> Vec<Song> {
    let now = super::now_ms();
    let mut songs = vec![
        Song {
            id: "aurora".into(),
            title: "Aurora".into(),
            artist: "Aria".into(),
            album: "Night Drive".into(),
            duration_ms: 214_000,
            audio_ext: "mp3".into(),
            cover_ext: None,
            lyrics_lines: 3,
            size_bytes: 8_400_000,
            added_ms: now - 2_000_000,
            updated_ms: now - 2_000_000,
            assets_rev: 1,
            cached_audio: true,
            cached_cover: false,
            cached_lyrics: true,
            position: None,
        },
        Song {
            id: "harbor".into(),
            title: "Harbor Lights".into(),
            artist: "The Long Way".into(),
            album: "Tides".into(),
            duration_ms: 188_000,
            audio_ext: "flac".into(),
            cover_ext: None,
            lyrics_lines: 0,
            size_bytes: 28_100_000,
            added_ms: now - 3_000_000,
            updated_ms: now - 3_000_000,
            assets_rev: 1,
            cached_audio: true,
            cached_cover: false,
            cached_lyrics: false,
            position: None,
        },
        Song {
            id: "paper-moon".into(),
            title: "Paper Moon".into(),
            artist: "Yuki".into(),
            album: "Small Hours".into(),
            duration_ms: 242_000,
            audio_ext: "m4a".into(),
            cover_ext: None,
            lyrics_lines: 0,
            size_bytes: 6_200_000,
            added_ms: now - 4_000_000,
            updated_ms: now - 4_000_000,
            assets_rev: 1,
            cached_audio: false,
            cached_cover: false,
            cached_lyrics: false,
            position: None,
        },
    ];
    super::song::sort_songs(&mut songs);
    songs
}

const FIXTURE_LYRICS: &str = "\
[00:00.00]Aurora, a line of light\n\
[00:12.00]across the quiet harbour\n\
[00:27.00]we drive until the morning\n\
[00:42.00]and let the city sleep\n";
