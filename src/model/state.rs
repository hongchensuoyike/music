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
    CUE_REST, CUE_SECS, LYRIC_GAP, LYRIC_HOLD_SECS, LYRIC_ROW_H, NOTICE_SECS, PLAYBACK_STALL_SECS,
    RECORD_TURN_SECS,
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
}

impl MusicChrome {
    fn new() -> Self {
        Self {
            mini_h: Live::new(MUSIC_MINI_H),
            opacity: Live::new(1.0),
            last_y: Live::new(0.0),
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
            return;
        }
        // At the top the mini player is always out; otherwise the direction of travel decides.
        // Two points of hysteresis keeps a resting hand's jitter from flicking it in and out
        // while a real reversal still turns it at once. At the end of the list a bounce can
        // report a small backward offset; only a real pull with room left brings it back.
        const TURN: f32 = 2.0;
        let at_end = y >= at.max[1] - 0.5;
        if y <= 0.5 || (y < previous - TURN && !at_end) {
            self.show();
        } else if y > previous + TURN {
            self.hide();
        }
    }

    /// The list's offset as the observer last read it, for the tests that drive a drag.
    #[cfg(test)]
    pub fn offset(&self) -> f32 {
        self.last_y.get()
    }
}

/// Watches whether the player's heard position keeps pace with the app clock.
///
/// Rune's `AudioClipPlayer` reports `is_playing()` from its own playback phase, which stays
/// `Playing` when iOS takes the audio session away for another app: the output queue simply
/// stops pulling buffers and the heard position freezes. A long-enough silence while the player
/// claims to be playing means the transport has to show the paused state.
#[derive(Clone, Copy, Debug)]
struct PlaybackWatch {
    /// Heard position at the last poll (ms); `u64::MAX` until the first poll after playback
    /// starts or resumes.
    position_ms: u64,
    /// App clock when the position last moved.
    moved_at: f64,
    /// App clock of the previous poll while the player was still playing.
    polled_at: f64,
}

impl Default for PlaybackWatch {
    fn default() -> Self {
        Self {
            position_ms: u64::MAX,
            moved_at: 0.0,
            polled_at: 0.0,
        }
    }
}

impl PlaybackWatch {
    /// Forgets the baseline so the next poll re-anchors it. Called when playback starts, pauses,
    /// seeks or changes song.
    fn reset(&mut self) {
        self.position_ms = u64::MAX;
        self.moved_at = 0.0;
        self.polled_at = 0.0;
    }

    /// Records one poll of a player that still claims to be playing and returns true when the
    /// position has not moved for [`PLAYBACK_STALL_SECS`], or when the clock jumped across a
    /// stretch the position did not cover (the app slept while the audio was taken away).
    fn stalled(&mut self, position_ms: u64, clock: f64) -> bool {
        if self.position_ms == u64::MAX {
            self.position_ms = position_ms;
            self.moved_at = clock;
            self.polled_at = clock;
            return false;
        }
        let elapsed = (clock - self.polled_at).max(0.0);
        let previous = self.position_ms;
        let advanced = position_ms.saturating_sub(previous);
        self.polled_at = clock;
        if position_ms != previous {
            self.position_ms = position_ms;
            self.moved_at = clock;
            // Seeking backwards is not a stall.
            if position_ms < previous {
                return false;
            }
        }
        let stall_ms = PLAYBACK_STALL_SECS * 1_000.0;
        let missed = elapsed * 1_000.0 - advanced as f64;
        (elapsed >= PLAYBACK_STALL_SECS && missed >= stall_ms)
            || clock - self.moved_at >= PLAYBACK_STALL_SECS
    }
}

pub struct State {
    pub screen: Screen,
    /// Set when another page hands the view back to the list. The list consumes it as it
    /// mounts and centres the song playing now, so a reader who comes back from the song page
    /// or the settings lands on the row the music is on instead of wherever the list was left.
    pub land_on_playing: bool,
    pub songs: Vec<Song>,
    pub selected: Option<String>,
    pub search: TextEdit,
    pub search_open: bool,
    /// The list in reorder mode: the rows become a `rune_kit::SortableList`, a drag changes the
    /// order, and the header swaps its add/search controls for the mode's hint and its done
    /// button. View-only, like the search box.
    pub reorder: bool,
    /// The sortable list's own state, driven by the kit's state machine. Reset whenever the mode
    /// opens or closes so a half-finished drag never leaks into the next one.
    pub sortable: rune_kit::SortableState,
    /// The music list's collapsing chrome: the bar above it and the mini player below it.
    pub music_chrome: MusicChrome,
    /// Folded lyrics of everything cached, so a query can reach the words and not just the
    /// title. Rebuilt from the cache whenever it changes; never persisted.
    pub index: SearchIndex,
    pub index_dirty: bool,
    /// The cover/lyrics prefetch round in flight, and the songs whose objects are missing from
    /// R2 (they are not asked for again this session).
    pub prefetch_active: bool,
    pub prefetch_failed_covers: std::collections::HashSet<String>,
    pub prefetch_failed_lyrics: std::collections::HashSet<String>,
    pub prefetch_latest: Latest<Result<cloud::Prefetched, String>>,
    pub add: AddDraft,
    pub edit: EditDraft,
    pub lyrics_edit: LyricsDraft,
    /// The page the lyrics editor was opened from. The lyrics page has its own pencil, so the
    /// editor's back arrow (and a save) returns to the lyrics when it came from there, and to
    /// the song's fields when it came from the edit page.
    pub lyrics_edit_back: Screen,
    /// The page the full lyrics were opened from: the song page's preview, or the list's mini
    /// player. The lyrics page's back arrow (and a rightward pull) returns there, so leaving
    /// the lyrics never makes a detour through a page the reader never opened.
    pub lyrics_back: Screen,
    pub settings: Settings,
    pub form: SettingsForm,
    pub settings_path: PathBuf,
    pub library_path: PathBuf,
    /// The bucket-side version of the manifest this device holds.
    pub etag_path: PathBuf,
    pub cache_root: PathBuf,

    pub sync: SyncState,
    pub conn: ConnState,
    pub sync_message: Option<String>,
    /// The app-clock deadline of the banner above the list. A failed round is a notice, so it
    /// clears itself instead of owning the page; `0.0` leaves a fixture's banner standing.
    pub sync_message_until: f64,
    pub last_sync_ms: i64,
    /// The launch read of the vault, or the one-time move of a plaintext pair out of
    /// `settings.json`. Blocking store work, so it runs off the frame's thread.
    pub credential_latest: Latest<CredentialEvent>,
    /// True while that answer is still on its way: the settings page shows the state instead
    /// of a form the user may not need, and no cloud round starts without the pair.
    pub credential_pending: bool,
    pub sync_latest: Latest<Result<SyncReport, String>>,
    pub upload_latest: Latest<Result<Song, String>>,
    /// Bytes of the running upload's audio object that are home, written by the worker and
    /// read by the add page; `upload_shown` remembers what the page last drew.
    pub upload_sent: Arc<AtomicU64>,
    pub upload_shown: u64,
    pub load_latest: Latest<Result<LoadedSong, String>>,
    pub delete_latest: Latest<Result<(), String>>,
    pub edit_latest: Latest<Result<Song, String>>,
    pub lyrics_latest: Latest<Result<Song, String>>,
    pub order_latest: Latest<Result<Library, String>>,

    /// Playback extras: the repeat mode lives in `settings`, the sleep timer only for this
    /// run, and `sleep_sheet_open` drives the duration sheet.
    pub sleep: SleepTimer,
    pub sleep_sheet_open: bool,
    /// Whether the level popover the transport's speaker opens is drawn. It is a floating
    /// layer, so it is not persisted and changes nothing about the transport's geometry.
    pub volume_popover: bool,

    pub player: Option<AudioClipPlayer>,
    pub playing_id: Option<String>,
    pub audio_loading: bool,
    pub audio_error: Option<String>,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub playing: bool,
    /// Guards the transport against a player whose audio the OS took away while it kept
    /// reporting `Playing` (an iOS audio-session interruption).
    playback_watch: PlaybackWatch,
    /// Encoded cover bytes last handed to the system Now Playing surface, keyed by song id and
    /// assets revision: seeking and pausing must not read the cover file again.
    now_playing_art: Option<(String, std::sync::Arc<[u8]>)>,
    pub lyrics: Lyrics,
    pub lyric_index: Option<usize>,
    /// After the user scrolls the lyrics, playback stops re-centring them for
    /// [`LYRIC_HOLD_SECS`]; this is the app-clock deadline. `clock` is the last poll's time,
    /// so the view can draw the remaining seconds without a second clock.
    pub lyric_hold_until: f64,
    pub lyric_hold_shown: u32,
    pub clock: f64,
    /// The record's angle in radians. The model advances it from the app clock while audio
    /// plays; the song page binds it live, so the disc turns without rebuilding the page.
    pub record_angle: Live<f32>,
    /// The app clock of the last turn step. Negative before the first poll.
    pub record_spun_at: f64,
    /// The tonearm's angle in radians, carried between its rest pose and the groove on the app
    /// clock like the disc's turn. The cue is a lever: it eases off and settles over a second
    /// and a half instead of snapping with the button.
    pub cue_angle: Live<f32>,
    /// Where the current cue swing started, where it is headed and when it started.
    pub cue_from: f32,
    pub cue_to: f32,
    pub cue_started_at: f64,
    /// The lyrics viewport's scroll offset and a counter of user-driven scrolls (wheel, touch
    /// pan, momentum). The view's scroll observer writes them; poll reads them.
    pub lyric_scroll_y: Live<f32>,
    pub lyric_scroll_events: Live<f32>,
    pub lyric_scroll_seen: f32,
    /// The lyrics viewport's height, reported by the viewport itself as it lays out and
    /// scrolls: the follower fits whole rows into it, so a window resize moves them.
    pub lyric_viewport: Live<f32>,
    /// Where each frame draws each lyric row, by line index. The follower reads their heights,
    /// since a line long enough to wrap takes two lines and moves where the runs end. A row the
    /// page has not drawn yet counts as one line.
    pub lyric_rects: Vec<Live<[f32; 4]>>,
    /// The gap between lyric rows, solved so a whole run of rows fills the viewport exactly.
    pub lyric_gap: f32,
    /// Blank space above and below the rows: a sheet too short to fill the page sits in the
    /// middle of it instead of against its top.
    pub lyric_pad: f32,
    /// The run, gap and pad last placed. The follower leaves the viewport where the reader put
    /// it until this changes.
    pub lyric_fit_applied: Option<(usize, f32, f32)>,
    pub cover_image: Option<Image>,
    /// The list's thumbnails by song id. The rows are redrawn every frame, so a cover cannot
    /// be read or decoded there: a batch in `poll` fills this, and a row without an entry
    /// draws the generated tile until it arrives.
    pub cover_thumbs: HashMap<String, CoverThumb>,
    /// Set by every cache scan: the rows may lack a thumbnail until the batch in `poll`
    /// has caught up. Cleared once nothing is left to decode.
    pub covers_stale: bool,
    pub image_cache: Option<ImageCache>,
    pub waker: Option<Waker>,

    pub toast: Option<String>,
    pub toast_until: f64,
    pub delete_confirm: Option<String>,
    pub clear_cache_confirm: bool,
    pub remove_creds_confirm: bool,
    /// The lyrics page's "delete the lyrics" confirmation.
    pub lyrics_clear_confirm: bool,
    pub cache_bytes: u64,
    pub cache_files: usize,
    pub cache_dirs: usize,
    pub mobile: bool,
    /// True when the window is a phone rather than a tablet or a desktop window: a mobile
    /// target whose window is narrower than `TABLET_MIN_W`. It picks the default top distance.
    pub phone_layout: bool,
    /// The window's height, reported by the root as it lays out. The song page sizes its lyric
    /// window from it; zero until the first layout, when the page assumes a full phone.
    pub window_h: f32,
    /// The platform chrome above the page (the desktop titlebar), taken off `window_h` before
    /// the page plans its rows.
    pub chrome_h: f32,
    pub ready: bool,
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
        state.etag_path = cache::library_etag_path();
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
        Self {
            screen: Screen::Music,
            land_on_playing: false,
            songs,
            selected: None,
            search: TextEdit::new(""),
            search_open: false,
            reorder: false,
            sortable: rune_kit::SortableState::new(),
            music_chrome: MusicChrome::new(),
            index: SearchIndex::default(),
            index_dirty: true,
            prefetch_active: false,
            prefetch_failed_covers: Default::default(),
            prefetch_failed_lyrics: Default::default(),
            prefetch_latest: Latest::default(),
            add: AddDraft::default(),
            edit: EditDraft::default(),
            lyrics_edit: LyricsDraft::default(),
            lyrics_edit_back: Screen::Edit,
            lyrics_back: Screen::Song,
            form: SettingsForm::from_settings(&settings),
            settings,
            settings_path,
            etag_path: library_path.with_file_name("library.etag"),
            library_path,
            cache_root,
            sync: SyncState::Idle,
            conn,
            sync_message: None,
            sync_message_until: 0.0,
            last_sync_ms: 0,
            credential_latest,
            credential_pending,
            sync_latest: Latest::default(),
            upload_latest: Latest::default(),
            upload_sent: Arc::new(AtomicU64::new(0)),
            upload_shown: 0,
            load_latest: Latest::default(),
            delete_latest: Latest::default(),
            edit_latest: Latest::default(),
            lyrics_latest: Latest::default(),
            order_latest: Latest::default(),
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
            playback_watch: PlaybackWatch::default(),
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
            cover_thumbs: HashMap::new(),
            covers_stale: true,
            image_cache: None,
            waker: None,
            toast: None,
            toast_until: 0.0,
            delete_confirm: None,
            clear_cache_confirm: false,
            remove_creds_confirm: false,
            lyrics_clear_confirm: false,
            cache_bytes: 0,
            cache_files: 0,
            cache_dirs: 0,
            mobile: cfg!(any(target_os = "android", target_os = "ios")),
            phone_layout: cfg!(any(target_os = "android", target_os = "ios")),
            window_h: 0.0,
            chrome_h: 0.0,
            ready: false,
        }
    }

    /// A deterministic state for snapshots and tests. It never reads the user's files.
    pub fn with_fixtures() -> Self {
        let mut state = Self::build(PathBuf::new(), PathBuf::new(), PathBuf::new(), false);
        state.image_cache = Some(ImageCache::new(std::sync::Arc::new(|| {}) as rune::Waker));
        state.songs = fixture_songs();
        state.selected = state.songs.first().map(|s| s.id.clone());
        state.duration_ms = state.songs.first().map_or(0, |s| s.duration_ms);
        state.lyrics = lyrics::parse(FIXTURE_LYRICS);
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
        state.image_cache = Some(ImageCache::new(std::sync::Arc::new(|| {}) as rune::Waker));
        state.songs = fixture_songs();
        state.selected = state.songs.first().map(|s| s.id.clone());
        state
    }

    #[cfg(test)]
    pub fn with_fixtures_at(
        settings_path: PathBuf,
        library_path: PathBuf,
        cache_root: PathBuf,
    ) -> Self {
        let mut state = Self::build(settings_path, library_path, cache_root, false);
        state.image_cache = Some(ImageCache::new(std::sync::Arc::new(|| {}) as rune::Waker));
        state.songs = fixture_songs();
        state.selected = state.songs.first().map(|s| s.id.clone());
        state.duration_ms = state.songs.first().map_or(0, |s| s.duration_ms);
        state.lyrics = lyrics::parse(FIXTURE_LYRICS);
        state
    }

    pub fn go(&mut self, screen: Screen) {
        self.volume_popover = false;
        // Reorder mode belongs to the list: leaving the page ends it, and the next visit
        // starts from a clean sortable state.
        if screen != Screen::Music && self.reorder {
            self.reorder = false;
            self.sortable = rune_kit::SortableState::new();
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
            self.music_chrome.show();
        }
        self.screen = screen;
    }

    /// The music tab. From another page it shows the list, landing on the playing row as every
    /// page switch does; tapped again with the list already up, it drops the list back to its
    /// start and brings the bars out on the way, so the tab is always a way home.
    pub fn go_music(&mut self, tx: &mut Tx) {
        if self.screen == Screen::Music {
            self.music_chrome.show();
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
        self.volume_popover = false;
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
        self.selected
            .as_deref()
            .and_then(|id| self.songs.iter().find(|s| s.id == id))
            .or_else(|| {
                self.playing_id
                    .as_deref()
                    .and_then(|id| self.songs.iter().find(|s| s.id == id))
            })
    }

    /// The list rows a query leaves: the song, and the lyric line that matched when the hit
    /// came from the lyrics rather than from the title, artist or album.
    pub fn visible_rows(&self) -> Vec<(&Song, Option<&LyricHit>)> {
        // The same folding the rows paint their hits with, so a hit the filter finds is a hit
        // the list marks.
        let query = search::fold(self.search.text.trim());
        if query.is_empty() {
            return self.songs.iter().map(|song| (song, None)).collect();
        }
        self.songs
            .iter()
            .filter_map(|song| {
                if search::fields_match(song, &query) {
                    return Some((song, None));
                }
                self.index
                    .lyric(&song.id, &query)
                    .map(|hit| (song, Some(hit)))
            })
            .collect()
    }

    /// The song indices of the rows the list is showing, in order. The list is virtualized, so
    /// its view captures this index list once and the mounted rows read their songs and lyric
    /// hits from it as they enter the window.
    pub fn visible_row_indices(&self) -> Vec<usize> {
        let query = search::fold(self.search.text.trim());
        if query.is_empty() {
            return (0..self.songs.len()).collect();
        }
        self.songs
            .iter()
            .enumerate()
            .filter_map(|(index, song)| {
                (search::fields_match(song, &query) || self.index.lyric(&song.id, &query).is_some())
                    .then_some(index)
            })
            .collect()
    }

    /// The lyric hit the row for song `song_index` shows under the current query, for a row
    /// built without rebuilding the whole visible list.
    pub fn lyric_hit_for(&self, song_index: usize) -> Option<&LyricHit> {
        let song = self.songs.get(song_index)?;
        let query = search::fold(self.search.text.trim());
        if query.is_empty() || search::fields_match(song, &query) {
            return None;
        }
        self.index.lyric(&song.id, &query)
    }

    pub fn open_song(&mut self, id: &str, tx: &mut Tx) {
        if self.current_song().is_some_and(|s| s.id == id) && self.player.is_some() {
            self.enter(Screen::Song);
            return;
        }
        let Some(song) = self.songs.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        self.stop_audio();
        self.enter(Screen::Song);
        self.selected = Some(song.id.clone());
        self.playing_id = Some(song.id.clone());
        self.audio_loading = true;
        self.audio_error = None;
        self.position_ms = 0;
        self.duration_ms = song.duration_ms;
        self.lyric_index = None;
        self.lyric_hold_until = 0.0;
        self.lyric_hold_shown = 0;
        // A new record starts with its label upright, then turns once the audio does.
        self.record_angle.snap(0.0);
        self.cover_image = None;
        // The label is a local file once the song is cached, so it is drawn now instead of
        // waiting for `load_song`: that job decodes the whole track first (and on a first
        // play downloads it), which is exactly the wait the artwork used to sit through.
        self.adopt_cover_image();
        // Lyrics are small and local; show them immediately instead of waiting for the
        // audio decode.
        self.adopt_lyrics(
            std::fs::read(song.lyrics_path_in(&self.cache_root))
                .ok()
                .map(|bytes| lyrics::parse(&String::from_utf8_lossy(&bytes)))
                .unwrap_or_default(),
        );

        let job = cloud::LoadJob {
            song: song.clone(),
            settings: self.settings.clone(),
            cache_root: self.cache_root.clone(),
            volume: self.settings.volume,
        };
        self.publish_now_playing();
        self.load_latest.request(job, cloud::load_song);
        tx.instant();
    }

    /// Takes a finished `load_song` answer. A success leaves the audio (and any lyrics or
    /// cover) on disk, so the cache facts are rescanned here: the list and the detail page say
    /// "cached" the moment the song starts, not after the next launch.
    pub(crate) fn finish_load(&mut self, result: Result<LoadedSong, String>) {
        self.audio_loading = false;
        match result {
            Ok(loaded) => {
                // Another app (or a call) may still hold the audio session. Claim it before the
                // player starts; a refusal leaves the song loaded and paused instead of
                // starting a queue that would go silent.
                let can_play = crate::ios_audio::ensure_active();
                self.duration_ms = loaded.duration_ms;
                self.position_ms = 0;
                self.playing = can_play;
                self.playback_watch.reset();
                self.lyric_index = None;
                self.lyric_hold_until = 0.0;
                self.lyric_hold_shown = 0;
                if let Some(bytes) = loaded.cover {
                    if let Some(cache) = &self.image_cache {
                        let bytes: std::sync::Arc<[u8]> = bytes.into();
                        self.cover_image = Some(cache.load(bytes));
                    }
                }
                if let Some(text) = loaded.lyrics {
                    self.adopt_lyrics(lyrics::parse(&text));
                }
                if let Some(waker) = &self.waker {
                    loaded.player.set_waker(waker.clone());
                }
                loaded.player.set_volume(self.settings.volume);
                loaded.player.set_muted(false);
                if can_play {
                    loaded.player.play();
                }
                self.player = Some(loaded.player);
                self.audio_error = None;
                self.refresh_cache_stats();
                // The audio may have brought the cover file home without bytes in the answer;
                // the label follows the cache rather than waiting for a relaunch.
                if self.cover_image.is_none() {
                    self.adopt_cover_image();
                }
            }
            Err(error) => {
                self.audio_error = Some(error);
                self.player = None;
                self.playing = false;
            }
        }
        self.publish_now_playing();
    }

    /// Decodes the cover this device has for the song on screen. An edit that replaced the
    /// cover writes the new file after the manifest succeeds, so the song page must read it
    /// again instead of keeping the label it drew a minute ago (or waiting for a relaunch).
    pub(crate) fn adopt_cover_image(&mut self) {
        let Some(path) = self
            .current_song()
            .and_then(|song| song.cover_path_in(&self.cache_root))
        else {
            self.cover_image = None;
            return;
        };
        let Some(cache) = &self.image_cache else {
            return;
        };
        match cache::read_file(&path, cache::MAX_COVER_BYTES) {
            Ok(bytes) => self.cover_image = Some(cache.load(bytes)),
            Err(_) => self.cover_image = None,
        }
    }

    /// The list's cover for one song, once its thumbnail has been decoded.
    pub fn cover_thumb(&self, id: &str) -> Option<&Image> {
        self.cover_thumbs.get(id).map(|thumb| &thumb.image)
    }

    /// Decodes the covers this device has cached for the list, a few a frame. Returns true
    /// when a batch landed, so `poll` asks for another frame until the list is complete: a
    /// launch never stalls behind a library of covers, and rows keep their generated tile
    /// until their own picture is ready.
    fn load_cover_thumbs(&mut self) -> bool {
        /// The largest a row's cover draws at (`(row_h - 20).clamp(32, 72)`), at 2x so it
        /// stays crisp on a high-DPI screen.
        const THUMB_PX: f32 = 144.0;
        const BATCH: usize = 6;
        // Nothing but a cache scan changes what the list should show, so a settled list
        // costs one bool per frame however many songs it holds.
        if !self.covers_stale {
            return false;
        }
        let Some(cache) = &self.image_cache else {
            return false;
        };
        // A song that lost its cover, or gained a new one, must not keep the old pixels.
        let songs = &self.songs;
        self.cover_thumbs.retain(|id, thumb| {
            songs
                .iter()
                .any(|song| &song.id == id && song.cached_cover && song.assets_rev == thumb.rev)
        });
        let pending: Vec<(String, u64, PathBuf)> = self
            .songs
            .iter()
            .filter(|song| song.cached_cover && !self.cover_thumbs.contains_key(&song.id))
            .filter_map(|song| {
                song.cover_path_in(&self.cache_root)
                    .map(|path| (song.id.clone(), song.assets_rev, path))
            })
            .take(BATCH)
            .collect();
        if pending.is_empty() {
            self.covers_stale = false;
            return false;
        }
        for (id, rev, path) in pending {
            if let Ok(bytes) = cache::read_file(&path, cache::MAX_COVER_BYTES) {
                let image = cache.load_scaled(bytes, THUMB_PX, 1.0);
                self.cover_thumbs.insert(id, CoverThumb { rev, image });
            }
        }
        true
    }

    pub fn toggle_play(&mut self, tx: &mut Tx) {
        if self.audio_loading {
            return;
        }
        let Some(player) = &self.player else {
            if let Some(id) = self.selected.clone() {
                self.open_song(&id, tx);
            }
            return;
        };
        if player.is_playing() {
            player.pause();
            self.playing = false;
            self.playback_watch.reset();
        } else if crate::ios_audio::ensure_active() {
            player.play();
            self.playing = true;
            self.playback_watch.reset();
            // Resuming follows the current line again, wherever the user left the lyrics.
            self.lyric_hold_until = 0.0;
        }
        if self.playing {
            self.follow_lyric(tx);
        }
        self.publish_now_playing();
        tx.instant();
    }

    /// Seeks to an absolute position without changing whether playback is running. Used by the
    /// system Now Playing scrubber, where scrubbing a paused song must leave it paused.
    pub fn seek_to_ms(&mut self, ms: u64, tx: &mut Tx) {
        let Some(player) = &self.player else {
            return;
        };
        let position = if self.duration_ms > 0 {
            ms.min(self.duration_ms)
        } else {
            ms
        };
        player.seek(std::time::Duration::from_millis(position));
        self.position_ms = position;
        self.playback_watch.reset();
        self.lyric_index = self.lyrics.index_at(position);
        self.lyric_hold_until = 0.0;
        self.follow_lyric(tx);
        self.publish_now_playing();
        tx.instant();
    }

    /// Routes a transport command from the system Now Playing UI or a headset into the player.
    pub fn handle_remote_command(&mut self, command: RemoteCommand, tx: &mut Tx) {
        match command {
            RemoteCommand::Play => {
                if self.audio_loading {
                    return;
                }
                if let Some(player) = &self.player {
                    if !player.is_playing() && crate::ios_audio::ensure_active() {
                        player.play();
                        self.playing = true;
                        self.playback_watch.reset();
                        self.lyric_hold_until = 0.0;
                        self.follow_lyric(tx);
                        self.publish_now_playing();
                    }
                } else if let Some(id) = self
                    .playing_id
                    .clone()
                    .or_else(|| self.selected.clone())
                    .or_else(|| self.songs.first().map(|song| song.id.clone()))
                {
                    self.open_song(&id, tx);
                }
            }
            RemoteCommand::Pause => {
                if let Some(player) = &self.player {
                    player.pause();
                }
                self.playback_watch.reset();
                if self.playing {
                    self.playing = false;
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

    /// Publishes the song and transport state to the system Now Playing surface. Called when a
    /// song opens, playback starts, pauses, seeks, or advances, never per animation frame.
    pub fn publish_now_playing(&mut self) {
        let active = self.player.is_some() || self.audio_loading;
        let Some(song) = self.current_song().filter(|_| active).cloned() else {
            self.now_playing_art = None;
            crate::now_playing::set_now_playing(None);
            return;
        };
        // A drag paints and publishes many times per second; the cover bytes are read once per
        // song/revision and reused, never from the frame loop.
        let key = format!("{}:{}", song.id, song.assets_rev);
        let artwork = match &self.now_playing_art {
            Some((cached, bytes)) if cached == &key => Some(bytes.clone()),
            _ => {
                let bytes = song
                    .cover_path_in(&self.cache_root)
                    .and_then(|path| std::fs::read(path).ok())
                    .map(std::sync::Arc::<[u8]>::from);
                self.now_playing_art = bytes.as_ref().map(|bytes| (key, bytes.clone()));
                bytes
            }
        };
        crate::now_playing::set_now_playing(Some(&NowPlayingInfo {
            title: song.title,
            artist: song.artist,
            album: song.album,
            duration_ms: self.duration_ms.max(song.duration_ms),
            elapsed_ms: self.position_ms,
            playing: self.playing && self.player.is_some(),
            artwork,
        }));
    }

    pub fn next_song(&mut self, tx: &mut Tx) {
        if let Some(next) = self.neighbour(1) {
            self.open_song(&next, tx);
        }
    }

    pub fn prev_song(&mut self, tx: &mut Tx) {
        if let Some(prev) = self.neighbour(-1) {
            self.open_song(&prev, tx);
        }
    }

    /// Taps the repeat control: list, then one, then off, saved with the other UI settings.
    pub fn cycle_repeat(&mut self, tx: &mut Tx) {
        self.settings.repeat = self.settings.repeat.next();
        self.persist_ui_settings();
        tx.instant();
    }

    /// Arms the sleep timer for `minutes` from now and closes the sheet.
    pub fn set_sleep(&mut self, minutes: u32, tx: &mut Tx) {
        self.sleep.set(minutes, tx.clock());
        self.sleep_sheet_open = false;
        tx.instant();
    }

    pub fn cancel_sleep(&mut self, tx: &mut Tx) {
        self.sleep.clear();
        self.sleep_sheet_open = false;
        tx.instant();
    }

    /// What happens when a song finishes: repeat one replays it, repeat all moves on with a
    /// wrap, and repeat off stops after the last song.
    fn advance_after_end(&mut self, tx: &mut Tx) {
        match self.settings.repeat {
            RepeatMode::One => {
                if let Some(player) = &self.player {
                    if crate::ios_audio::ensure_active() {
                        player.play();
                        self.playing = true;
                        self.playback_watch.reset();
                        self.position_ms = 0;
                        self.lyric_index = None;
                        self.lyric_hold_until = 0.0;
                        // The replay starts an animation-free pass; keep the 10 Hz progress poll
                        // alive without waiting for an audio event.
                        tx.wake_at(tx.clock() + 0.10);
                        tx.instant();
                    } else {
                        self.playing = false;
                    }
                } else {
                    self.playing = false;
                }
            }
            RepeatMode::All => {
                match self.neighbour(1) {
                    Some(next) => self.open_song(&next, tx),
                    // An empty library has nothing to repeat.
                    None => self.playing = false,
                }
            }
            RepeatMode::Off => {
                if let Some(next) = self.adjacent(1) {
                    self.open_song(&next, tx);
                } else {
                    self.playing = false;
                    self.position_ms = self.duration_ms;
                }
            }
        }
        self.publish_now_playing();
    }

    /// The song after this one inside the list, without wrapping.
    fn adjacent(&self, delta: i32) -> Option<String> {
        let current = self
            .playing_id
            .as_deref()
            .or(self.selected.as_deref())
            .and_then(|id| self.songs.iter().position(|s| s.id == id))?;
        let next = current as i64 + i64::from(delta);
        if next < 0 || next >= self.songs.len() as i64 {
            return None;
        }
        Some(self.songs[next as usize].id.clone())
    }

    /// Drops every write this device has in flight. A new credential or a cleared one
    /// makes those jobs' signatures meaningless, and their answers must not land.
    fn cancel_writes(&mut self) {
        self.upload_latest.cancel();
        self.edit_latest.cancel();
        self.lyrics_latest.cancel();
        self.order_latest.cancel();
        self.prefetch_latest.cancel();
        self.prefetch_active = false;
        self.prefetch_failed_covers.clear();
        self.prefetch_failed_lyrics.clear();
        self.add.uploading = false;
        self.edit.saving = false;
        self.lyrics_edit.saving = false;
    }

    /// Opens or closes reorder mode. The mode owns the list: the search box closes (its
    /// filtered order is not the list's) and the sortable list starts from a clean state.
    pub fn toggle_reorder(&mut self, tx: &mut Tx) {
        self.reorder = !self.reorder;
        self.sortable = rune_kit::SortableState::new();
        if self.reorder {
            self.music_chrome.show();
            self.search_open = false;
            self.search = TextEdit::new("");
            self.toast = None;
        }
        tx.instant();
    }

    /// A sortable row moved from `from` to `to`, both indices of the list as it was drawn
    /// (`to` is the post-removal slot, as `SortableMove` defines it). The whole list is numbered
    /// again, then written to R2 as one manifest update.
    pub fn move_song(&mut self, from: usize, to: usize, tx: &mut Tx) {
        // Only reorder mode reorders, and a filtered list is not the list.
        if !self.reorder || !self.search.text.trim().is_empty() {
            return;
        }
        if from >= self.songs.len() {
            return;
        }
        let to = to.min(self.songs.len() - 1);
        if from == to {
            return;
        }
        let song = self.songs.remove(from);
        self.songs.insert(to, song);
        for (index, song) in self.songs.iter_mut().enumerate() {
            song.position = Some(((index as i64) + 1) * super::song::POSITION_STEP);
        }
        self.save_library();
        self.index_dirty = true;
        self.toast = None;

        if self.settings.is_configured() {
            self.cancel_sync();
            let order = self
                .songs
                .iter()
                .map(|song| (song.id.clone(), song.position.unwrap_or(0)))
                .collect();
            let job = cloud::MoveJob {
                order,
                settings: self.settings.clone(),
                cache_root: self.cache_root.clone(),
                library_path: self.library_path.clone(),
                etag_path: self.etag_path.clone(),
            };
            self.order_latest.request(job, cloud::move_songs);
        }
        tx.instant();
    }

    /// Lifts one song to the top of the list, from the pin at a reorder row's end. It is the
    /// same write a drag makes — the whole list numbered again and one manifest update — so a
    /// pin and a drag can never disagree about who is first. The toast names what moved; a song
    /// already first stays put and still says so.
    pub fn pin_song(&mut self, id: &str, tx: &mut Tx) {
        // Only reorder mode reorders, and a filtered list is not the list.
        if !self.reorder || !self.search.text.trim().is_empty() {
            return;
        }
        let Some(from) = self.songs.iter().position(|song| song.id == id) else {
            return;
        };
        if from > 0 {
            self.move_song(from, 0, tx);
        }
        let title = self.songs[0].title.clone();
        self.toast = Some(crate::tf!("toast.pinned", &[("title", &title)]).into());
        self.toast_until = tx.clock() + 3.0;
        tx.instant();
    }

    /// Puts a written song back into the list, keeping the list's order.
    fn replace_song(&mut self, song: Song) {
        match self.songs.iter_mut().find(|s| s.id == song.id) {
            Some(slot) => *slot = song,
            None => self.songs.push(song),
        }
        super::song::sort_songs(&mut self.songs);
    }

    fn cancel_sync(&mut self) {
        self.sync_latest.cancel();
        if self.sync == SyncState::Syncing {
            self.sync = SyncState::Idle;
        }
        // A launch read that has not landed yet owns the state; cancelling a round must not
        // report the credential as missing while it is still on its way.
        if matches!(self.conn, ConnState::Checking) && !self.credential_pending {
            self.conn = if self.settings.is_configured() {
                ConnState::Configured
            } else {
                ConnState::Unset
            };
        }
    }

    fn neighbour(&self, delta: i32) -> Option<String> {
        if self.songs.is_empty() {
            return None;
        }
        let current = self
            .playing_id
            .as_deref()
            .or(self.selected.as_deref())
            .and_then(|id| self.songs.iter().position(|s| s.id == id));
        let index = current?;
        let len = self.songs.len() as i64;
        let next = (index as i64 + i64::from(delta)).rem_euclid(len);
        Some(self.songs[next as usize].id.clone())
    }

    /// Scrubs to `fraction` of the song. The player takes the seek at once (so a drag hears
    /// the new audio on its first Move), and the lyrics follow to the matching line.
    pub fn seek_fraction(&mut self, fraction: f32, tx: &mut Tx) {
        let Some(player) = &self.player else {
            return;
        };
        let fraction = fraction.clamp(0.0, 1.0);
        let position = std::time::Duration::from_millis(
            (self.duration_ms as f64 * f64::from(fraction)) as u64,
        );
        // Scrubbing is a play action: start a paused (or finished) song here too, once the
        // system lets the app have the audio session again.
        if !player.is_playing() && crate::ios_audio::ensure_active() {
            player.play();
            self.playing = true;
        }
        player.seek(position);
        self.position_ms = position.as_millis() as u64;
        self.playback_watch.reset();
        self.lyric_index = self.lyrics.index_at(self.position_ms);
        self.lyric_hold_until = 0.0;
        self.follow_lyric(tx);
        self.publish_now_playing();
        tx.instant();
    }

    /// Jumps to the timestamp of lyric line `index`, which is what a tap on that line means.
    pub fn seek_to_line(&mut self, index: usize, tx: &mut Tx) {
        let Some(line) = self.lyrics.lines.get(index) else {
            return;
        };
        let at_ms = line.at_ms;
        let Some(player) = &self.player else {
            return;
        };
        let at_ms = if self.duration_ms > 0 {
            at_ms.min(self.duration_ms)
        } else {
            at_ms
        };
        if !player.is_playing() && crate::ios_audio::ensure_active() {
            player.play();
            self.playing = true;
        }
        player.seek(std::time::Duration::from_millis(at_ms));
        self.position_ms = at_ms;
        self.playback_watch.reset();
        self.lyric_index = self.lyrics.index_at(at_ms).or(Some(index));
        self.lyric_hold_until = 0.0;
        self.follow_lyric(tx);
        self.publish_now_playing();
        tx.instant();
    }

    /// Places the active lyric line so every row in view is whole: the gap between rows is
    /// solved so an exact run of rows fills the viewport, and the run grows from the active
    /// line on its shorter side, so that line sits as near the middle as the list allows.
    /// Returns true when the solved gap or pad changed and the page has to be drawn again.
    pub(crate) fn follow_lyric(&mut self, tx: &mut Tx) -> bool {
        let count = self.lyrics.lines.len();
        let Some(active) = self.lyric_index.filter(|index| *index < count) else {
            self.lyric_fit_applied = None;
            return false;
        };
        let Some((first, _, gap, pad)) = self.lyric_fit() else {
            // The page has not drawn yet, so there is no run to solve for: centre the line the
            // plain way. Poll asks for the frame that brings the viewport's height, and places
            // the run once it has it.
            self.lyric_fit_applied = None;
            tx.scroll_center_in_instant("song/lyrics-body", format!("song/lyric/{active}"));
            return false;
        };
        self.lyric_fit_applied = Some((first, gap, pad));
        let changed = (gap - self.lyric_gap).abs() > 0.01 || (pad - self.lyric_pad).abs() > 0.01;
        self.lyric_gap = gap;
        self.lyric_pad = pad;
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

    /// The first and last row of the run, the gap that makes that run fill the viewport
    /// exactly, and the blank pad a sheet too short for the page takes above and below it.
    fn lyric_fit(&self) -> Option<(usize, usize, f32, f32)> {
        let count = self.lyrics.lines.len();
        let active = self.lyric_index.filter(|index| *index < count)?;
        let view_h = self.lyric_viewport.get();
        if view_h <= LYRIC_ROW_H {
            return None;
        }
        let height = |index: usize| {
            let h = self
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

    /// Adopts the current song's lyrics, forgetting where the last song's rows were drawn.
    fn adopt_lyrics(&mut self, lyrics: Lyrics) {
        self.lyrics = lyrics;
        self.lyric_rects.clear();
        self.lyric_gap = LYRIC_GAP;
        self.lyric_pad = 0.0;
        self.lyric_fit_applied = None;
    }

    /// Starts (or extends) the window in which manual scrolling keeps the lyrics still.
    pub fn note_lyric_scroll(&mut self) {
        if !self.playing {
            return;
        }
        self.lyric_hold_until = self.clock + LYRIC_HOLD_SECS;
        self.lyric_hold_shown = LYRIC_HOLD_SECS.ceil() as u32;
    }

    /// Whole seconds still left on the lyrics hold, for the countdown pill. Zero when idle.
    pub fn lyric_hold_remaining(&self) -> u32 {
        if self.lyric_hold_until <= self.clock {
            0
        } else {
            ((self.lyric_hold_until - self.clock).ceil() as u32).max(1)
        }
    }

    pub fn toggle_mute(&mut self, tx: &mut Tx) {
        if let Some(player) = &self.player {
            let muted = !player.muted();
            player.set_muted(muted);
            tx.instant();
        }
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
        if let Some(player) = &self.player {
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

    pub fn stop_audio(&mut self) {
        // A decode/download still in flight must not bring a player back after the user stopped
        // it (or after the cache was cleared).
        self.load_latest.cancel();
        if let Some(player) = &self.player {
            player.stop();
        }
        self.player = None;
        self.playing = false;
        self.playback_watch.reset();
        self.now_playing_art = None;
        self.audio_loading = false;
        self.cover_image = None;
        crate::now_playing::set_now_playing(None);
    }

    pub fn save_and_connect(&mut self, tx: &mut Tx) {
        let mut next = Settings {
            account: self.form.account.text.clone(),
            access_key: self.form.access.text.clone(),
            secret_key: self.form.secret.text.clone(),
            volume: self.settings.volume,
            ..self.settings.clone()
        };
        next.normalize();
        if let Err(error) = next.validate() {
            self.cancel_sync();
            self.conn = ConnState::Error(error.into());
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
            self.conn = ConnState::Error(crate::tf!("error.vault_save", &[("error", &error)]));
            tx.instant();
            return;
        }
        if let Err(error) = settings::save(&self.settings_path, &next) {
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
            self.conn = ConnState::Error(error);
            tx.instant();
            return;
        }
        self.settings = next;
        self.form = SettingsForm::from_settings(&self.settings);
        self.conn = ConnState::Checking;
        // A round that is already running was signed with the old credentials; its
        // answer must not overwrite the status of the new connection.
        self.sync_latest.cancel();
        self.cancel_writes();
        self.sync = SyncState::Idle;
        self.start_sync(tx);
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
            settings::default_top_pad(self.phone_layout, cfg!(target_os = "ios"))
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
        if self.phone_layout == phone {
            return false;
        }
        self.phone_layout = phone;
        true
    }

    /// Appearance and layout are not secrets and change without a cloud round, so they are
    /// written straight to `settings.json`; the credentials in the same file are unchanged.
    fn persist_ui_settings(&self) {
        let _ = settings::save(&self.settings_path, &self.settings);
    }

    /// Takes the pair the vault handed back, so every later job finds it on `settings`.
    fn adopt_credential(&mut self, credential: vault::Credential) {
        self.settings.access_key = credential.access_key;
        self.settings.secret_key = credential.secret_key;
        self.form = SettingsForm::from_settings(&self.settings);
    }

    /// Lands the launch read, or the one-time move of a plaintext pair out of the settings
    /// file. A credential that arrives turns into the launch's first round; a store that
    /// refuses is a state on the page and a notice over the list, and nothing is written.
    fn finish_credential(&mut self, event: CredentialEvent, tx: &mut Tx) {
        self.credential_pending = false;
        match event {
            CredentialEvent::Loaded(Ok(Some(credential))) => {
                self.adopt_credential(credential);
                // A file written by an older build may still hold the plaintext pair; this is
                // the write that drops it. The settings themselves are unchanged.
                let _ = settings::save(&self.settings_path, &self.settings);
                self.conn = ConnState::Configured;
                self.start_sync_if_configured(tx);
            }
            CredentialEvent::Loaded(Ok(None)) => {
                // The vault holds nothing for this device (it was cleared somewhere else):
                // keep the account on the page and ask for the keys again.
                self.conn = ConnState::Unset;
            }
            CredentialEvent::Loaded(Err(error)) => {
                let message = crate::tf!("error.vault_read", &[("error", &error)]);
                self.conn = ConnState::Error(message.clone());
                self.notice(message, tx.clock());
            }
            CredentialEvent::Migrated(Ok(())) => {
                let _ = settings::save(&self.settings_path, &self.settings);
                self.conn = ConnState::Configured;
                self.start_sync_if_configured(tx);
            }
            CredentialEvent::Migrated(Err(error)) => {
                // The plaintext pair stays in the file, so the next launch tries the move
                // again and no device loses its connection to a store that had a bad day.
                let message = crate::tf!("error.vault_save", &[("error", &error)]);
                self.conn = ConnState::Error(message.clone());
                self.notice(message, tx.clock());
            }
        }
    }

    pub fn clear_credentials(&mut self, tx: &mut Tx) {
        // Nothing is cleared until the vault has let go of the record: a pair the store still
        // holds would come back on the next launch while the page claimed it was gone.
        if let Err(error) = vault::remove() {
            let message = crate::tf!("error.vault_delete", &[("error", &error)]);
            self.conn = ConnState::Error(message.clone());
            self.notice(message, tx.clock());
            self.remove_creds_confirm = false;
            tx.instant();
            return;
        }
        self.sync_latest.cancel();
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
        self.form = SettingsForm::from_settings(&self.settings);
        let _ = settings::save(&self.settings_path, &self.settings);
        self.conn = ConnState::Unset;
        self.sync = SyncState::Idle;
        self.clear_notice();
        self.remove_creds_confirm = false;
        self.toast = Some(crate::t!("toast.creds_cleared").into());
        self.toast_until = tx.clock() + 3.0;
        tx.instant();
    }

    /// A failed round is a notice, not a state: the banner above the list clears itself after
    /// [`NOTICE_SECS`], while `conn` keeps the failure for the settings card.
    pub(crate) fn notice(&mut self, message: String, clock: f64) {
        self.sync_message = Some(message);
        self.sync_message_until = clock + NOTICE_SECS;
    }

    fn clear_notice(&mut self) {
        self.sync_message = None;
        self.sync_message_until = 0.0;
    }

    /// A tap on the banner hands the list its room back without waiting out the rest of the
    /// countdown. The view's exit transition takes it from there.
    pub fn dismiss_notice(&mut self, tx: &mut Tx) {
        if self.sync_message.is_none() {
            return;
        }
        self.clear_notice();
        // A commit no input in this window caused mounts and unmounts at once; the notice is
        // meant to fade out.
        tx.animated();
    }

    pub fn start_sync(&mut self, tx: &mut Tx) {
        if !self.settings.is_configured() {
            self.conn = ConnState::Unset;
            self.notice(crate::t!("error.need_creds").into(), tx.clock());
            tx.instant();
            return;
        }
        if self.sync == SyncState::Syncing {
            return;
        }
        self.sync = SyncState::Syncing;
        self.clear_notice();
        let job = cloud::SyncJob {
            settings: self.settings.clone(),
            local: Library {
                app: super::song::APP_TAG.into(),
                version: 1,
                songs: self.songs.clone(),
            },
            cache_root: self.cache_root.clone(),
            library_path: self.library_path.clone(),
            etag_path: self.etag_path.clone(),
        };
        self.sync_latest.request(job, cloud::sync_library);
        tx.instant();
    }

    pub fn start_sync_if_configured(&mut self, tx: &mut Tx) {
        if self.settings.is_configured() {
            self.start_sync(tx);
        }
    }

    pub fn refresh_cache_stats(&mut self) {
        let (bytes, files, dirs) = cache::cache_stats(&self.cache_root);
        self.cache_bytes = bytes;
        self.cache_files = files;
        self.cache_dirs = dirs;
        cache::scan_cache(&self.cache_root, &mut self.songs);
        // The cache is the index's only input, so every refresh makes it stale.
        self.index_dirty = true;
        // So is every thumbnail: `poll` decodes the ones this scan just described.
        self.covers_stale = true;
    }

    /// Starts a prefetch round when some song still lacks its cover or lyrics on this device:
    /// the list needs the covers before anything is played, and the song page needs the words.
    fn start_prefetch(&mut self) {
        if self.prefetch_active || !self.settings.is_configured() {
            return;
        }
        const BATCH: usize = 64;
        let pending: Vec<Song> = self
            .songs
            .iter()
            .filter(|song| {
                let cover = song.has_cover()
                    && !song.cached_cover
                    && !self.prefetch_failed_covers.contains(&song.id);
                let lyrics = song.has_lyrics()
                    && !song.cached_lyrics
                    && !self.prefetch_failed_lyrics.contains(&song.id);
                cover || lyrics
            })
            .take(BATCH)
            .cloned()
            .collect();
        if pending.is_empty() {
            return;
        }
        self.prefetch_active = true;
        let job = cloud::PrefetchJob {
            songs: pending,
            settings: self.settings.clone(),
            cache_root: self.cache_root.clone(),
            skip_covers: self.prefetch_failed_covers.clone(),
            skip_lyrics: self.prefetch_failed_lyrics.clone(),
        };
        self.prefetch_latest.request(job, cloud::prefetch_assets);
    }

    /// Takes a finished prefetch round: a cover that just landed refreshes the list's rows and,
    /// when the song on screen is the one that gained it, the record player's label too.
    pub(crate) fn finish_prefetch(&mut self, result: Result<cloud::Prefetched, String>) {
        self.prefetch_active = false;
        if let Ok(prefetched) = result {
            let fetched = prefetched.fetched;
            // A song whose object is missing from R2 is not asked for again this run.
            self.prefetch_failed_covers.extend(prefetched.failed_covers);
            self.prefetch_failed_lyrics.extend(prefetched.failed_lyrics);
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

    pub fn clear_cache(&mut self, tx: &mut Tx) {
        self.stop_audio();
        match cache::clear_cache(&self.cache_root) {
            Ok(()) => {
                for song in &mut self.songs {
                    song.cached_audio = false;
                    song.cached_cover = false;
                    song.cached_lyrics = false;
                }
                self.refresh_cache_stats();
                self.toast = Some(crate::t!("toast.cache_cleared").into());
                self.toast_until = tx.clock() + 3.0;
                tx.instant();
            }
            Err(error) => {
                self.toast = Some(error);
                self.toast_until = tx.clock() + 4.0;
                tx.instant();
            }
        }
    }

    pub fn begin_upload(&mut self) {
        self.add.error = None;
        // An upload reads the remote manifest and writes it back; a simultaneous sync
        // could replace this device's state with an older snapshot.
        self.cancel_sync();
        if self.add.audio.is_none() {
            self.add.error = Some(crate::t!("error.pick_audio").into());
            return;
        }
        if self.add.title.text.trim().is_empty() {
            self.add.error = Some(crate::t!("error.need_title").into());
            return;
        }
        if !self.settings.is_configured() {
            self.add.error = Some(crate::t!("error.need_r2").into());
            return;
        }
        self.add.uploading = true;
        self.upload_sent.store(0, Ordering::Relaxed);
        self.upload_shown = 0;
        let job = cloud::UploadJob {
            audio: self.add.audio.clone().expect("checked above"),
            cover: self.add.cover.clone(),
            lyrics: self.add.lyrics.clone(),
            title: self.add.title.text.clone(),
            artist: self.add.artist.text.clone(),
            settings: self.settings.clone(),
            cache_root: self.cache_root.clone(),
            library_path: self.library_path.clone(),
            etag_path: self.etag_path.clone(),
            now_ms: super::now_ms(),
            progress: self.upload_sent.clone(),
        };
        self.upload_latest.request(job, cloud::upload_song);
    }

    /// Opens the edit page for the song on screen, copying its fields into the draft.
    pub fn begin_edit(&mut self, tx: &mut Tx) {
        let Some(song) = self.current_song().cloned() else {
            return;
        };
        self.edit = EditDraft {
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

    /// Writes the edit to R2 first and lets the local copy follow: the cloud is the only
    /// source of truth, so nothing here can leave a locally-edited song that other devices
    /// never see.
    pub fn save_edit(&mut self) {
        if self.edit.saving {
            return;
        }
        self.edit.error = None;
        if self.edit.song_id.is_empty() {
            return;
        }
        if self.edit.title.text.trim().is_empty() {
            self.edit.error = Some(crate::t!("error.need_title").into());
            return;
        }
        if !self.settings.is_configured() {
            self.edit.error = Some(crate::t!("error.need_r2").into());
            return;
        }
        // A refresh in flight already holds the manifest this edit is about to replace.
        self.cancel_sync();
        self.edit.saving = true;
        let job = cloud::EditJob {
            song_id: self.edit.song_id.clone(),
            title: self.edit.title.text.clone(),
            artist: self.edit.artist.text.clone(),
            cover: self.edit.cover.clone(),
            settings: self.settings.clone(),
            cache_root: self.cache_root.clone(),
            library_path: self.library_path.clone(),
            etag_path: self.etag_path.clone(),
            now_ms: super::now_ms(),
        };
        self.edit_latest.request(job, cloud::edit_song);
    }

    /// Opens the lyrics editor with the lyrics this device already has, if any.
    pub fn begin_edit_lyrics(&mut self, tx: &mut Tx) {
        let Some(song) = self.current_song().cloned() else {
            return;
        };
        let text =
            std::fs::read_to_string(song.lyrics_path_in(&self.cache_root)).unwrap_or_default();
        self.lyrics_edit = LyricsDraft {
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

    pub fn save_edit_lyrics(&mut self) {
        if self.lyrics_edit.saving {
            return;
        }
        self.lyrics_edit.error = None;
        if self.lyrics_edit.song_id.is_empty() {
            return;
        }
        if !self.settings.is_configured() {
            self.lyrics_edit.error = Some(crate::t!("error.need_r2").into());
            return;
        }
        let source = match &self.lyrics_edit.file {
            Some(handle) => cloud::LyricsSource::File(handle.clone()),
            None => cloud::LyricsSource::Text(self.lyrics_edit.text.text.clone()),
        };
        self.cancel_sync();
        self.lyrics_edit.saving = true;
        let job = cloud::LyricsEditJob {
            song_id: self.lyrics_edit.song_id.clone(),
            source,
            settings: self.settings.clone(),
            cache_root: self.cache_root.clone(),
            library_path: self.library_path.clone(),
            etag_path: self.etag_path.clone(),
            now_ms: super::now_ms(),
        };
        self.lyrics_latest.request(job, cloud::edit_lyrics);
    }

    /// Removes the song's lyrics from R2, from its manifest entry and from this device.
    pub fn clear_lyrics(&mut self) {
        if self.lyrics_edit.saving || self.lyrics_edit.song_id.is_empty() {
            return;
        }
        if !self.settings.is_configured() {
            self.lyrics_edit.error = Some(crate::t!("error.need_r2").into());
            return;
        }
        self.cancel_sync();
        self.lyrics_edit.saving = true;
        let job = cloud::LyricsEditJob {
            song_id: self.lyrics_edit.song_id.clone(),
            source: cloud::LyricsSource::Clear,
            settings: self.settings.clone(),
            cache_root: self.cache_root.clone(),
            library_path: self.library_path.clone(),
            etag_path: self.etag_path.clone(),
            now_ms: super::now_ms(),
        };
        self.lyrics_latest.request(job, cloud::edit_lyrics);
    }

    pub fn request_delete(&mut self, id: &str) {
        self.delete_confirm = Some(id.to_string());
    }

    pub fn confirm_delete(&mut self, tx: &mut Tx) {
        let Some(id) = self.delete_confirm.take() else {
            return;
        };
        self.cancel_sync();
        let Some(song) = self.songs.iter().find(|s| s.id == id).cloned() else {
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
            cache_root: self.cache_root.clone(),
            etag_path: self.etag_path.clone(),
        };
        self.delete_latest.request(job, cloud::delete_song);
        tx.instant();
    }

    pub fn save_library(&self) {
        let library = Library {
            app: super::song::APP_TAG.into(),
            version: 1,
            songs: self.songs.clone(),
        };
        let _ = cache::save_library(&self.library_path, &library);
    }

    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        self.clock = clock;
        // Consume it even when not playing, so a stale interruption never pauses a later play.
        let interrupted = crate::ios_audio::take_interrupted();
        // Lock-screen and headset commands arrive through our own queue; Rune's background host
        // does not drain AppHandle updates while the screen is locked.
        for command in crate::ios_audio::take_remote_commands() {
            self.handle_remote_command(command, tx);
            changed = true;
        }

        // An upload lands part by part; while the add page waits it reads how far the round
        // has come, so poll on a slow tick and redraw when another part is home.
        // A song that is still downloading or decoding keeps a slow poll alive so the iOS
        // background driver can keep the app's execution window renewed while the screen is locked.
        if self.audio_loading {
            tx.wake_at(clock + 0.5);
        }

        if self.add.uploading && self.screen == Screen::Add {
            let sent = self.upload_sent.load(Ordering::Relaxed);
            if sent != self.upload_shown {
                self.upload_shown = sent;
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
        let scroll_events = self.lyric_scroll_events.get();
        if scroll_events != self.lyric_scroll_seen {
            self.lyric_scroll_seen = scroll_events;
            if self.playing {
                let was_holding = self.lyric_hold_until > clock;
                self.lyric_hold_until = clock + LYRIC_HOLD_SECS;
                let seconds = LYRIC_HOLD_SECS.ceil() as u32;
                // The pill only reads whole seconds: a scroll frame that renews the hold
                // without changing them needs no view run.
                if !was_holding || self.lyric_hold_shown != seconds {
                    self.lyric_hold_shown = seconds;
                    changed = true;
                }
            }
        }

        if self.index_dirty {
            self.index.rebuild(&self.songs, &self.cache_root);
            self.index_dirty = false;
            changed = true;
        }

        // The launch read is the one cloud step that happens before the user asks for
        // anything: its answer either opens the first round or sends the reader to the form.
        if let Some(event) = self.credential_latest.take() {
            changed = true;
            self.finish_credential(event, tx);
            tx.instant();
        }

        if let Some(result) = self.prefetch_latest.take() {
            changed = true;
            self.finish_prefetch(result);
        }

        if let Some(result) = self.sync_latest.take() {
            changed = true;
            match result {
                Ok(report) => {
                    let unchanged = report.unchanged;
                    self.songs = report.library.songs;
                    self.refresh_cache_stats();
                    // An unchanged round holds the bytes this device already wrote.
                    if !unchanged {
                        self.save_library();
                    }
                    self.sync = SyncState::Idle;
                    self.clear_notice();
                    self.conn = ConnState::Ready {
                        created_bucket: report.created_bucket,
                        created_library: report.created_library,
                    };
                    self.last_sync_ms = super::now_ms();
                    // A fresh manifest may name covers or lyrics that were missing before.
                    self.prefetch_failed_covers.clear();
                    self.prefetch_failed_lyrics.clear();
                    self.start_prefetch();
                    if let Some(id) = &self.playing_id {
                        if !self.songs.iter().any(|s| &s.id == id) {
                            self.stop_audio();
                            self.playing_id = None;
                        }
                    }
                }
                Err(error) => {
                    self.sync = SyncState::Error;
                    self.conn = ConnState::Error(error.clone());
                    self.notice(error, clock);
                }
            }
            tx.instant();
        }

        if let Some(result) = self.upload_latest.take() {
            changed = true;
            self.add.uploading = false;
            match result {
                Ok(song) => {
                    self.songs.retain(|s| s.id != song.id);
                    self.songs.push(song);
                    super::song::sort_songs(&mut self.songs);
                    self.refresh_cache_stats();
                    self.save_library();
                    self.add.reset();
                    self.enter(Screen::Music);
                    self.toast = Some(crate::t!("toast.uploaded").into());
                    self.toast_until = clock + 3.0;
                }
                Err(error) => self.add.error = Some(error),
            }
            tx.instant();
        }

        if let Some(result) = self.load_latest.take() {
            changed = true;
            self.finish_load(result);
            tx.instant();
        }

        if let Some(result) = self.edit_latest.take() {
            changed = true;
            self.edit.saving = false;
            match result {
                Ok(song) => {
                    self.replace_song(song);
                    self.refresh_cache_stats();
                    // The edit may have replaced the cover; the page shows it at once.
                    self.adopt_cover_image();
                    self.publish_now_playing();
                    self.edit.reset();
                    self.enter(Screen::Song);
                    self.toast = Some(crate::t!("toast.edited").into());
                    self.toast_until = clock + 3.0;
                }
                Err(error) => self.edit.error = Some(error),
            }
            tx.instant();
        }

        if let Some(result) = self.lyrics_latest.take() {
            changed = true;
            self.lyrics_edit.saving = false;
            match result {
                Ok(song) => {
                    let text = std::fs::read_to_string(song.lyrics_path_in(&self.cache_root))
                        .unwrap_or_default();
                    // The playing page shows these lyrics, so it takes the new text now.
                    if self.selected.as_deref() == Some(song.id.as_str()) {
                        self.adopt_lyrics(lyrics::parse(&text));
                    }
                    self.replace_song(song);
                    self.refresh_cache_stats();
                    let back = self.lyrics_edit_back;
                    self.lyrics_edit.reset();
                    // A save from the edit page lands on the song, where the cover and text it
                    // just wrote are visible; one from the lyrics page shows the new lyrics.
                    let target = if back == Screen::Edit {
                        Screen::Song
                    } else {
                        back
                    };
                    self.enter(target);
                    self.toast = Some(crate::t!("toast.lyrics_saved").into());
                    self.toast_until = clock + 3.0;
                }
                Err(error) => self.lyrics_edit.error = Some(error),
            }
            tx.instant();
        }

        if let Some(result) = self.order_latest.take() {
            changed = true;
            match result {
                Ok(library) => {
                    self.songs = library.songs;
                    self.refresh_cache_stats();
                }
                Err(error) => {
                    // The local order stands until the next refresh pulls the cloud's back.
                    self.toast = Some(error);
                    self.toast_until = clock + 4.0;
                }
            }
            tx.instant();
        }

        if let Some(result) = self.delete_latest.take() {
            changed = true;
            match result {
                Ok(()) => {
                    if let Some(id) = &self.playing_id {
                        if !self.songs.iter().any(|s| &s.id == id) {
                            self.stop_audio();
                            self.playing_id = None;
                        }
                    }
                    self.refresh_cache_stats();
                    self.save_library();
                    self.enter(Screen::Music);
                    self.toast = Some(crate::t!("toast.deleted").into());
                    self.toast_until = clock + 3.0;
                }
                Err(error) => {
                    self.toast = Some(error);
                    self.toast_until = clock + 4.0;
                }
            }
            tx.instant();
        }

        // Drain player events on every poll, not only while the transport is playing: an
        // `Ended` event left over from a pass that already finished must not advance a song the
        // user has just restarted.
        let events = self
            .player
            .as_ref()
            .map(|player| player.take_events())
            .unwrap_or_default();
        let ended = self.playing
            && events
                .iter()
                .any(|event| matches!(event, AudioEvent::Ended));

        // The output is terminal once the framework loses the device. Drop the dead player and
        // say why; the next play opens the song again and builds a fresh output.
        let lost = self
            .player
            .as_ref()
            .is_some_and(|player| matches!(player.state(), AudioOutputState::DeviceLost(_)));
        if lost {
            self.stop_audio();
            let message: String = crate::t!("error.audio_lost").into();
            self.audio_error = Some(message.clone());
            self.toast = Some(message);
            self.toast_until = clock + 4.0;
            changed = true;
        }

        if self.playing {
            let mut snapshot: Option<u64> = None;
            let mut still = false;
            if let Some(player) = &self.player {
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
            // iOS announces that another app, a call or Siri took the audio session while the
            // player still reports `Playing`: the sound is gone, so the transport shows paused.
            let interrupted = interrupted && still;
            if ended {
                self.advance_after_end(tx);
                changed = true;
            } else if interrupted {
                if let Some(player) = &self.player {
                    player.pause();
                }
                self.playing = false;
                self.playback_watch.reset();
                if let Some(position) = snapshot {
                    self.position_ms = position;
                }
                self.publish_now_playing();
                changed = true;
            } else if let Some(position) = snapshot {
                // Only the playback pages draw the progress and lyrics. While the list is up
                // the position and line still advance, but a new position must not rebuild and
                // lay out the list ten times a second beside the reader's scrolling.
                let playback_page = matches!(self.screen, Screen::Song | Screen::Lyrics);
                if position != self.position_ms {
                    self.position_ms = position;
                    changed |= playback_page;
                }
                let index = self.lyrics.index_at(position);
                if index != self.lyric_index {
                    self.lyric_index = index;
                    if playback_page {
                        // While the user is reading elsewhere the highlight still moves, but the
                        // viewport stays where they put it.
                        if self.lyric_hold_until <= clock {
                            self.follow_lyric(tx);
                        }
                        changed = true;
                    }
                }
                // The interruption notification can be missed while the app is suspended; a
                // player that still claims to be playing while the heard position has stopped
                // moving is the same interruption, so the watch catches it too.
                let stalled = still && self.playback_watch.stalled(position, clock);
                if stalled {
                    if let Some(player) = &self.player {
                        player.pause();
                    }
                    self.playing = false;
                    self.playback_watch.reset();
                    self.publish_now_playing();
                    changed = true;
                }
                if !stalled {
                    if still != self.playing {
                        self.playing = still;
                        self.playback_watch.reset();
                        self.publish_now_playing();
                        changed = true;
                    }
                    if still && playback_page {
                        tx.wake_at(clock + 0.10);
                    } else if still && self.playing {
                        // The list and the other pages do not draw the progress, but the watch
                        // still has to run so an interrupted mini player flips to paused.
                        tx.wake_at(clock + 0.50);
                    }
                }
            }
        }

        // The record turns with the audio. Integrating the app clock keeps the speed steady
        // and freezes the disc exactly where it is when playback pauses; the clamp skips the
        // gap after the machine wakes from sleep instead of snapping the label round.
        if self.playing && self.player.is_some() {
            if self.record_spun_at < 0.0 {
                self.record_spun_at = clock;
            }
            let step = (clock - self.record_spun_at).clamp(0.0, 0.25);
            self.record_spun_at = clock;
            if step > 0.0 {
                let turn = std::f32::consts::TAU / RECORD_TURN_SECS as f32;
                self.record_angle
                    .set((self.record_angle.get() + step as f32 * turn) % std::f32::consts::TAU);
            }
            // Only the song page draws the disc, so only it pays for display-rate frames.
            // A zero wake asks for the display's next frame instead of arming a timer: a
            // timer wake lands beside the display link's own frame and draws the disc
            // twice in a row (17 ms of turn, then 2 ms), which reads as a shaking label.
            if self.screen == Screen::Song {
                tx.wake_after(std::time::Duration::ZERO);
            }
        } else {
            self.record_spun_at = clock;
        }

        // The cue arm answers playback with its own pace. The rest pose is a few degrees off
        // the groove, and a lever carries the arm between them: it eases off its rest, moves
        // at nearly one pace and settles, all on the app clock, so the swing is the same at
        // any frame rate. A page that does not draw the arm lands the pose at once instead.
        let want = if self.playing && self.player.is_some() {
            0.0
        } else {
            CUE_REST
        };
        if self.screen != Screen::Song {
            self.cue_from = want;
            self.cue_to = want;
            self.cue_angle.set(want);
        } else {
            if self.cue_to != want {
                self.cue_from = self.cue_angle.get();
                self.cue_to = want;
                self.cue_started_at = clock;
            }
            if self.cue_angle.get() != want {
                let t = ((clock - self.cue_started_at) / CUE_SECS).clamp(0.0, 1.0) as f32;
                let carried = t * t * (3.0 - 2.0 * t);
                self.cue_angle
                    .set(self.cue_from + (want - self.cue_from) * carried);
                if t < 1.0 {
                    // Display-rate frames, exactly like the disc: the arm is a moving part,
                    // not a value that can be scheduled at 60 Hz beside the display link.
                    tx.wake_after(std::time::Duration::ZERO);
                }
            }
        }

        // A song's rows are drawn again for it, and each reports where it was drawn: the run
        // of whole rows is placed from those heights, so a different song starts over.
        let lines = self.lyrics.lines.len();
        if self.lyric_rects.len() != lines {
            self.lyric_rects = (0..lines).map(|_| Live::new([0.0; 4])).collect();
            self.lyric_fit_applied = None;
        }

        // A new active line, a resized viewport or a freshly drawn row moves the run that
        // fills the page: place it again, unless the reader has scrolled away from it.
        if self.screen == Screen::Lyrics
            && self.lyric_index.is_some()
            && self.lyric_hold_until <= clock
        {
            match self.lyric_fit() {
                // The page has not drawn yet, so its height is still unknown: ask for the frame
                // that reports it. Once it is known the run is placed once and stays.
                None => {
                    if self.lyric_viewport.get() <= 0.0 {
                        tx.request_poll();
                    }
                }
                Some((first, last, gap, pad)) => {
                    if !same_fit(Some((first, gap, pad)), self.lyric_fit_applied)
                        && self.follow_lyric(tx)
                    {
                        changed = true;
                    }
                    // A row the page has not drawn yet has no height to solve with: ask for the
                    // frame that draws it, so the run is solved from real heights rather than
                    // counting a wrapped line as one.
                    if (first..=last).any(|index| {
                        self.lyric_rects
                            .get(index)
                            .is_none_or(|rect| rect.get()[3] <= 0.0)
                    }) {
                        tx.request_poll();
                    }
                }
            }
        }

        if self.lyric_hold_until > 0.0 {
            let remaining = self.lyric_hold_remaining();
            if clock >= self.lyric_hold_until {
                self.lyric_hold_until = 0.0;
                self.lyric_hold_shown = 0;
                if self.playing {
                    self.follow_lyric(tx);
                }
                changed = true;
            } else {
                if remaining != self.lyric_hold_shown {
                    self.lyric_hold_shown = remaining;
                    changed = true;
                }
                // The pill counts whole seconds; wake often enough to catch each boundary.
                tx.wake_at(clock + 0.25);
            }
        }

        if self.sleep.active() {
            changed = true;
            if self.sleep.tick(clock) {
                if let Some(player) = &self.player {
                    player.pause();
                }
                self.playing = false;
                self.publish_now_playing();
                self.sleep.clear();
                self.sleep_sheet_open = false;
                tx.instant();
                changed = true;
            } else {
                // The header pill counts down in whole seconds, so the timer asks for a wake
                // once a second; nothing else in an idle app does.
                tx.wake_at(clock + 1.0);
            }
        }

        if self.toast_until > 0.0 && clock >= self.toast_until {
            self.toast = None;
            self.toast_until = 0.0;
            changed = true;
        } else if self.toast.is_some() && self.toast_until > clock {
            // A toast is the only timer that does not belong to playback or a worker.
            tx.wake_at(self.toast_until);
        }

        // The banner over the list is a notice too: it hands the room back once the reader has
        // had time to read it, and the failure stays in the settings card.
        if self.sync_message_until > 0.0 && clock >= self.sync_message_until {
            self.clear_notice();
            // A poll is not input: without this the banner would unmount in one frame
            // instead of fading out and closing its slot.
            tx.animated();
            changed = true;
        } else if self.sync_message.is_some() && self.sync_message_until > clock {
            tx.wake_at(self.sync_message_until);
        }

        self.sync_background_wanted();
        changed
    }

    /// Tells the iOS background driver whether playback or a song load still needs the app kept
    /// alive while the screen is locked.
    pub(crate) fn sync_background_wanted(&self) {
        crate::ios_audio::set_background_wanted(self.playing || self.audio_loading);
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
