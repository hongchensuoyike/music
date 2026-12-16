//! Grouped state owned by `State`: each page or subsystem reads and writes its own slice.

use super::*;

/// List filtering, reorder mode, the list chrome and the decoded cover thumbnails.
pub struct ListState {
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
    /// The list's thumbnails by song id. The rows are redrawn every frame, so a cover cannot
    /// be read or decoded there: a batch in `poll` fills this, and a row without an entry
    /// draws the generated tile until it arrives.
    pub cover_thumbs: HashMap<String, CoverThumb>,
    /// Set by every cache scan: the rows may lack a thumbnail until the batch in `poll`
    /// has caught up. Cleared once nothing is left to decode.
    pub covers_stale: bool,
}

/// Cloud sync, credentials, background jobs and asset prefetch.
pub struct CloudState {
    /// The cover/lyrics prefetch round in flight, and the songs whose objects are missing from
    /// R2 (they are not asked for again this session).
    pub prefetch_active: bool,
    pub prefetch_failed_covers: std::collections::HashSet<String>,
    pub prefetch_failed_lyrics: std::collections::HashSet<String>,
    pub prefetch_latest: Latest<Result<cloud::Prefetched, String>>,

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
}

/// Playback, lyrics following and the record/transport animation values.
pub struct PlaybackState {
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
    /// Encoded cover bytes last handed to the system Now Playing surface, keyed by song id and
    /// assets revision: seeking and pausing must not read the cover file again.
    pub(super) now_playing_art: Option<(String, std::sync::Arc<[u8]>)>,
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
    pub image_cache: Option<ImageCache>,
    pub waker: Option<Waker>,
}

/// Per-page form buffers (add, edit, lyrics edit, settings connection form).
pub struct Drafts {
    pub add: AddDraft,
    pub edit: EditDraft,
    pub lyrics_edit: LyricsDraft,
    pub form: SettingsForm,
}

/// On-disk locations for settings, library manifest, ETag and media cache.
pub struct Paths {
    pub settings_path: PathBuf,
    pub library_path: PathBuf,
    /// The bucket-side version of the manifest this device holds.
    pub etag_path: PathBuf,
    pub cache_root: PathBuf,
}

/// Transient UI notices, confirmations, cache stats and readiness.
pub struct UiState {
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
    pub ready: bool,
}

/// Window and form-factor measurements reported by the platform and root.
pub struct LayoutState {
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
}
