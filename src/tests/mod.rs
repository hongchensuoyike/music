//! Runtime tests: input -> state -> presented geometry, without a window.
//!
//! The shared harness lives here; each page's tests sit in its own submodule.

use super::*;
use rune::{Env, Runtime};
use std::path::PathBuf;

mod detail;
mod gestures;
mod list;
mod lyrics;
mod search;
mod settings;

fn rt(state: State) -> Runtime<State> {
    rt_sized(state, PHONE_W, PHONE_H + TITLEBAR_H)
}

fn rt_sized(state: State, w: f32, h: f32) -> Runtime<State> {
    let mut rt = Runtime::new(
        state,
        view::view,
        (w, h),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    rt.frame(0.0);
    rt.settle_all();
    rt
}

fn fixture() -> (State, PathBuf) {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "music-test-{}-{}-{n}",
        std::process::id(),
        model::now_ms()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let state = State::with_fixtures_at(
        dir.join("settings.json"),
        dir.join("library.json"),
        dir.join("cache"),
    );
    // State::build follows the system language; every test pins Chinese so the presented
    // text never depends on the machine the suite runs on.
    crate::i18n::set_locale(1);
    (state, dir)
}

/// A silent two-minute WAV, so a test can hold a native player without decoding anything.
fn silent_player() -> rune::Player {
    static WAV: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let path = WAV.get_or_init(|| {
        let path =
            std::env::temp_dir().join(format!("music-test-silence-{}.wav", std::process::id()));
        let rate = 8_000u32;
        let data_len = rate * 2 * 120;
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
        std::fs::write(&path, out).expect("write the silent test WAV");
        path
    });
    let player = rune::Player::audio(path.clone());
    player.set_volume(0.0);
    player
}

/// A detail page with a real (silent) player, so seeking has somewhere to land.
fn playable(mut state: State) -> State {
    let player = silent_player();
    state.screen = Screen::Song;
    state.playback.playing_id = state.list.songs.first().map(|s| s.id.clone());
    state.list.selected = state.playback.playing_id.clone();
    state.playback.duration_ms = 60_000;
    state.playback.player = Some(player);
    state
}

fn wrapped_lyrics(lines: usize) -> String {
    (0..lines)
        .map(|i| {
            if i % 7 == 3 {
                format!("[00:{:02}.00]{}", i, "这是一句长到要换行的歌词".repeat(5))
            } else {
                format!("[00:{:02}.00]Line {i}", i)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn long_lyrics(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("[00:{:02}.00]Line {i}", i))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text a keyed text element shows, as the accessibility tree sees it.
fn text_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    rt.settle_all();
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

/// A library longer than the page, one song loaded and playing near its top.
fn crowded_playing() -> (State, PathBuf, String) {
    let (mut state, dir) = fixture();
    let template = state.list.songs[0].clone();
    let now = model::now_ms();
    state.list.songs = (0..14)
        .map(|i| model::song::Song {
            id: format!("track-{i:02}"),
            title: format!("Track {i:02}"),
            // Newest first, so track-00 heads the list and track-03 sits near its top.
            added_ms: now - i * 1_000,
            ..template.clone()
        })
        .collect();
    let playing = "track-06".to_string();
    state.list.selected = Some(playing.clone());
    state.playback.playing_id = Some(playing.clone());
    state.playback.player = Some(silent_player());
    state.screen = Screen::Music;
    (state, dir, playing)
}

/// A `ScrollPos` reader for the chrome tests: the list's own offset and what moved it, on a
/// list long enough that the offset is nowhere near its end.
fn amount(y: f32, source: rune::ScrollSource) -> rune::ScrollPos {
    let mut at = rune::ScrollPos::default();
    at.offset = [0.0, y];
    at.max = [0.0, 10_000.0];
    at.source = source;
    at
}

/// [`amount`] on a list whose end is `max` points in.
fn with_max(y: f32, max: f32, source: rune::ScrollSource) -> rune::ScrollPos {
    let mut at = amount(y, source);
    at.max = [0.0, max];
    at
}

/// [`amount`] at the list's very end, where a collapse's own clamp moves the offset backwards.
fn at_end(y: f32, source: rune::ScrollSource) -> rune::ScrollPos {
    with_max(y, y, source)
}

/// One phased two-finger trackpad event at `at`, followed by a frame.
fn trackpad_step(
    r: &mut Runtime<State>,
    at: (f32, f32),
    phase: rune::GesturePhase,
    dx: f32,
    dy: f32,
) {
    let (px, py) = at;
    r.wheel_event(
        rune::WheelEvent::new(dx, dy)
            .at(px, py)
            .phase(phase)
            .precise(true),
    );
    r.frame(1.0 / 60.0);
}

/// Sends one phased two-finger trackpad scroll: Began, two Moved deltas, then Ended. The deltas
/// are split like AppKit's streaming trackpad reports, not one jump.
fn trackpad_scroll(r: &mut Runtime<State>, at: (f32, f32), dx: f32, dy: f32) {
    // Clear the framework's 50 ms post-lift window so this is a new finger gesture, not the
    // prior gesture's momentum.
    r.frame(0.1);
    trackpad_step(r, at, rune::GesturePhase::Began, 0.0, 0.0);
    trackpad_step(r, at, rune::GesturePhase::Moved, dx * 0.4, dy * 0.4);
    trackpad_step(r, at, rune::GesturePhase::Moved, dx * 0.6, dy * 0.6);
    trackpad_step(r, at, rune::GesturePhase::Ended, 0.0, 0.0);
    r.settle_all();
}

/// The opposite pull: the song page travels right like a page leaving the stack, which is
/// the same trip its back arrow makes.
fn swipe_right(r: &mut Runtime<State>, at: (f32, f32)) {
    let (px, py) = at;
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 40.0, py, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 170.0, py, 0.04);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px + 170.0, py, 0.06);
    r.frame(1.0 / 60.0);
    r.settle_all();
}

/// The other sideways pull on the lyrics page: a right-to-left swipe also leaves, back to
/// whichever page opened the lyrics.
fn swipe_left(r: &mut Runtime<State>, at: (f32, f32)) {
    let (px, py) = at;
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px - 40.0, py, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px - 170.0, py, 0.04);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px - 170.0, py, 0.06);
    r.frame(1.0 / 60.0);
    r.settle_all();
}

/// A connected library whose round came back with an error, kept in the connection state the
/// way poll records it when the result lands.
fn failed_round(state: State) -> State {
    let mut state = state;
    state.settings.account = "abc123".into();
    state.settings.access_key = "access".into();
    state.settings.secret_key = "secret".into();
    state.cloud.conn = model::ConnState::Error("网络连接失败".to_string());
    state
}
