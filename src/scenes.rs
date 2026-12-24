//! Named headless states used by snapshots and tests.

use rune::{FileHandle, TextEdit};

use crate::model::{settings::Settings, ConnState, Screen, State, SyncState};

pub(crate) type Scene = (&'static str, fn(&mut State));

pub(crate) const SCENES: &[Scene] = &[
    ("music", scene_music),
    ("music-empty", scene_empty),
    ("music-search", scene_search),
    ("music-reorder", scene_reorder),
    ("music-search-lyrics", scene_search_lyrics),
    ("music-playing", scene_playing),
    ("music-volume", scene_music_volume),
    ("detail", scene_detail),
    ("detail-playing", scene_detail_playing),
    ("lyrics", scene_lyrics),
    ("lyrics-hold", scene_lyrics_hold),
    ("detail-sleep", scene_detail_sleep),
    ("detail-volume", scene_detail_volume),
    ("add", scene_add),
    ("edit", scene_edit),
    ("edit-lyrics", scene_edit_lyrics),
    ("settings", scene_settings),
    ("settings-connected", scene_settings_connected),
    ("settings-syncing", scene_settings_syncing),
    ("settings-error", scene_settings_error),
];

pub(crate) fn scene_music(s: &mut State) {
    *s = State::with_fixtures();
}

/// A silent local WAV for the snapshot scenes that need a live native player without
/// touching the library or the network. The file is written once per process and reused.
fn silent_player() -> Option<rune::Player> {
    static WAV: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    let path = WAV.get_or_init(|| {
        let path =
            std::env::temp_dir().join(format!("music-scene-silence-{}.wav", std::process::id()));
        let rate = 8_000u32;
        let data_len = rate * 2;
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.resize(44 + data_len as usize, 0);
        let _ = std::fs::write(&path, out);
        path
    });
    let player = rune::Player::audio(path.clone());
    player.set_volume(0.0);
    Some(player)
}

pub(crate) fn scene_empty(s: &mut State) {
    scene_music(s);
    s.list.songs.clear();
    s.list.selected = None;
}

/// The list in reorder mode: the header swaps its add and search controls for the hint and
/// the done button, and every row shows a grip in place of its duration.
pub(crate) fn scene_reorder(s: &mut State) {
    scene_music(s);
    s.list.reorder = true;
}

pub(crate) fn scene_search(s: &mut State) {
    scene_music(s);
    s.list.search_open = true;
    s.list.search = TextEdit::new("aurora");
}

/// A search that matched a lyric line rather than a title: the row shows the line.
pub(crate) fn scene_search_lyrics(s: &mut State) {
    scene_music(s);
    s.list.search_open = true;
    s.list.search = TextEdit::new("quiet harbour");
    let lines: Vec<String> = crate::model::lyrics::parse(crate::model::lyrics::FIXTURE)
        .lines
        .into_iter()
        .map(|line| line.text)
        .collect();
    s.list.index.set_lines("aurora", &lines);
    // Nothing to read from a fixture cache: keep these lines instead of letting the first
    // poll rebuild the index from an empty directory.
    s.list.index_dirty = false;
}

pub(crate) fn scene_playing(s: &mut State) {
    scene_music(s);
    if let Some(song) = s.list.songs.first() {
        s.list.selected = Some(song.id.clone());
        s.playback.playing_id = Some(song.id.clone());
        s.playback.duration_ms = song.duration_ms;
    }
    if let Some(player) = silent_player() {
        s.playback.player = Some(player);
    }
    s.playback.playing = false;
}

/// The list with the mini player's level card open above it, the way the speaker opens it.
pub(crate) fn scene_music_volume(s: &mut State) {
    scene_playing(s);
    s.settings.volume = 0.62;
    s.playback.volume_popover = true;
}

pub(crate) fn scene_detail(s: &mut State) {
    scene_music(s);
    s.screen = Screen::Song;
    if let Some(song) = s.list.songs.first() {
        s.list.selected = Some(song.id.clone());
        s.playback.playing_id = Some(song.id.clone());
        s.playback.duration_ms = song.duration_ms;
    }
    s.playback.position_ms = 16_000;
    s.playback.lyrics = crate::model::lyrics::parse(crate::model::lyrics::FIXTURE);
    s.playback.lyric_index = s.playback.lyrics.index_at(s.playback.position_ms);
}

/// The same page with the record turning: the arm is down on the groove, so a snapshot shows
/// the pose the arm spends most of its time in.
pub(crate) fn scene_detail_playing(s: &mut State) {
    scene_detail(s);
    s.playback.playing = true;
    if let Some(player) = silent_player() {
        // Playing for real, so the poll keeps the state and the arm comes down onto the
        // record; a silent clip keeps the snapshot quiet.
        player.play();
        s.playback.player = Some(player);
    }
    // The snapshot starts where the cue has already landed: the arm is on the groove.
    s.playback.cue_angle.set(0.0);
    s.playback.cue_from = 0.0;
    s.playback.cue_to = 0.0;
}

/// The full lyrics page, opened from the five-line preview on the song page.
pub(crate) fn scene_lyrics(s: &mut State) {
    scene_detail(s);
    s.screen = Screen::Lyrics;
}

/// The three-second hold after the user scrolls the lyrics: the countdown pill is visible and
/// playback does not re-centre the active line.
pub(crate) fn scene_lyrics_hold(s: &mut State) {
    scene_lyrics(s);
    s.playback.playing = true;
    s.playback.clock = 0.0;
    s.playback.lyric_hold_until = crate::model::LYRIC_HOLD_SECS;
    s.playback.lyric_hold_shown = 3;
}

pub(crate) fn scene_detail_sleep(s: &mut State) {
    scene_detail(s);
    s.settings.repeat = crate::model::settings::RepeatMode::One;
    s.playback.sleep.set(30, 0.0);
    s.playback.sleep.tick(30.0 * 60.0 - 95.0);
    s.playback.sleep_sheet_open = true;
}

/// The level card floating above the transport, opened from the speaker beside it.
pub(crate) fn scene_detail_volume(s: &mut State) {
    scene_detail(s);
    s.settings.volume = 0.62;
    s.playback.volume_popover = true;
}

pub(crate) fn scene_add(s: &mut State) {
    scene_music(s);
    s.screen = Screen::Add;
    s.drafts.add.audio = Some(FileHandle::from_bytes("Aurora.mp3", Vec::new()));
    s.drafts.add.cover = Some(FileHandle::from_bytes("aurora.jpg", Vec::new()));
    s.drafts.add.lyrics = Some(FileHandle::from_bytes("aurora.lrc", Vec::new()));
    s.drafts.add.title = TextEdit::new("Aurora");
    s.drafts.add.artist = TextEdit::new("Aria");
}

/// The song page's pencil: title, artist, cover and the way into the lyrics editor.
pub(crate) fn scene_edit(s: &mut State) {
    scene_detail(s);
    s.screen = Screen::Edit;
    if let Some(song) = s.list.songs.first() {
        s.drafts.edit = crate::model::EditDraft {
            song_id: song.id.clone(),
            title: TextEdit::new(song.title.clone()),
            artist: TextEdit::new(song.artist.clone()),
            cover: Some(FileHandle::from_bytes("aurora.jpg", Vec::new())),
            error: None,
            saving: false,
        };
    }
}

/// The lyrics editor, opened on the song page's lyrics.
pub(crate) fn scene_edit_lyrics(s: &mut State) {
    scene_detail(s);
    s.screen = Screen::EditLyrics;
    if let Some(song) = s.list.songs.first() {
        s.drafts.lyrics_edit = crate::model::LyricsDraft {
            song_id: song.id.clone(),
            text: TextEdit::new(
                crate::model::lyrics::FIXTURE
                    .replace("\n", "\n")
                    .to_string(),
            ),
            file: None,
            error: None,
            saving: false,
        };
    }
}

fn demo_settings() -> Settings {
    Settings {
        account: "demo-account".into(),
        access_key: "demo-access-key".into(),
        secret_key: "demo-secret".into(),
        volume: 0.85,
        ..Settings::default()
    }
}

pub(crate) fn scene_settings(s: &mut State) {
    scene_music(s);
    s.screen = Screen::Settings;
    s.refresh_cache_stats();
}

pub(crate) fn scene_settings_connected(s: &mut State) {
    scene_settings(s);
    s.settings = demo_settings();
    s.drafts.form = crate::model::SettingsForm::from_settings(&s.settings);
    s.cloud.conn = ConnState::Ready {
        created_bucket: false,
        created_library: false,
    };
    s.cloud.last_sync_ms = crate::model::now_ms() - 120_000;
    s.ui.cache_bytes = 84_000_000;
    s.ui.cache_files = 18;
    s.ui.cache_dirs = 6;
}

pub(crate) fn scene_settings_syncing(s: &mut State) {
    scene_settings_connected(s);
    s.cloud.sync = SyncState::Syncing;
    s.cloud.conn = ConnState::Checking;
    s.cloud.last_sync_ms = 0;
}

pub(crate) fn scene_settings_error(s: &mut State) {
    scene_settings_connected(s);
    s.cloud.sync = SyncState::Error;
    let timeout = crate::t!("error.timeout");
    s.cloud.conn = ConnState::Error(crate::tf!("r2.network", &[("error", &timeout)]));
}
