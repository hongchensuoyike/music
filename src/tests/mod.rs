//! Runtime tests: input -> state -> presented geometry, without a window.

use super::*;
use rune::{Env, Runtime};
use std::path::PathBuf;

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

/// A silent two-minute clip, so a test can hold a player without decoding anything.
fn silent_player() -> rune::AudioClipPlayer {
    let clip = rune::AudioClip::from_pcm_f32(8_000, 1, vec![0.0; 8_000 * 120])
        .expect("a two-minute silent clip");
    let player = rune::AudioClipPlayer::open_silent(clip).expect("a silent player");
    player.set_volume(0.0);
    player
}

/// A detail page with a real (silent) player, so seeking has somewhere to land.
fn playable(mut state: State) -> State {
    let player = silent_player();
    state.screen = Screen::Song;
    state.playing_id = state.songs.first().map(|s| s.id.clone());
    state.selected = state.playing_id.clone();
    state.duration_ms = 60_000;
    state.player = Some(player);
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

#[test]
fn music_lists_songs_and_opens_the_detail_page() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    assert!(r.find("screen/music").is_some());
    assert!(r.find("song/aurora").is_some());
    assert!(r.find("song/harbor").is_some());

    tap(&mut r, "song/aurora");
    assert!(r.find("screen/detail").is_some());
    assert!(r.find("song/record").is_some());
    assert_eq!(
        text_of(&r, "header/title").as_deref(),
        Some("Aurora"),
        "the top bar names the song instead of the page"
    );
    assert!(r.find("song/lyrics-preview").is_some());
    assert!(r.find("song/controls").is_some());

    let [_, _, _, h] = r.presented("song/controls").unwrap().0;
    let y = r.presented("song/controls").unwrap().0[1];
    assert!(
        y + h <= PHONE_H + TITLEBAR_H,
        "playback bar runs off the window"
    );

    tap(&mut r, "song/back");
    assert!(r.find("screen/music").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// A library longer than the page, one song loaded and playing near its top.
fn crowded_playing() -> (State, PathBuf, String) {
    let (mut state, dir) = fixture();
    let template = state.songs[0].clone();
    let now = model::now_ms();
    state.songs = (0..14)
        .map(|i| model::song::Song {
            id: format!("track-{i:02}"),
            title: format!("Track {i:02}"),
            // Newest first, so track-00 heads the list and track-03 sits near its top.
            added_ms: now - i * 1_000,
            ..template.clone()
        })
        .collect();
    let playing = "track-06".to_string();
    state.selected = Some(playing.clone());
    state.playing_id = Some(playing.clone());
    state.player = Some(silent_player());
    state.screen = Screen::Music;
    (state, dir, playing)
}

/// Another page hands the list back on the song playing now: the row is centred in the page
/// instead of the viewport staying wherever it was left. Sorting the list is not a page
/// switch, so leaving reorder mode keeps the reader's place.
#[test]
fn coming_back_to_the_list_centres_the_playing_song() {
    let (state, dir, playing) = crowded_playing();
    let mut r = rt(state);
    let row = format!("song/{playing}");
    // How far the playing row's middle sits from the middle of the page, in points.
    let off_centre = |r: &Runtime<State>| {
        let middle = |key: &str| {
            let [_, y, _, h] = r
                .presented(key)
                .unwrap_or_else(|| panic!("no element {key}"))
                .0;
            y + h / 2.0
        };
        (middle(&row) - middle("body")).abs()
    };

    // The first frame leaves the list at its top, exactly as it was left.
    let start = off_centre(&r);
    assert!(
        start > 30.0,
        "the list opens at its top, not on the playing row ({start} pt off centre)"
    );

    // Settings and back: the page arrives on the playing row.
    tap(&mut r, "nav/settings");
    assert!(r.find("screen/settings").is_some());
    tap(&mut r, "nav/music");
    assert!(r.find("screen/music").is_some());
    let landed = off_centre(&r);
    assert!(
        landed < 2.0,
        "the playing row is centred when the list comes back ({landed} pt off centre)"
    );

    // The song page's back arrow is the same hand-back: the row that was playing comes to the
    // middle of the page it returns to, instead of the list opening where it was left.
    tap(&mut r, &row);
    assert!(r.find("screen/detail").is_some());
    tap(&mut r, "song/back");
    assert!(r.find("screen/music").is_some());
    let from_song = off_centre(&r);
    assert!(
        from_song < 2.0,
        "the song page's back arrow centres the row it played ({from_song} pt off centre)"
    );

    // Reorder mode is the same page, so ending it puts no request on the list.
    r.update(|_, tx| tx.scroll_to_instant("body", 0.0, 0.0));
    r.frame(1.0);
    r.settle_all();
    assert!(off_centre(&r) > 30.0, "the viewport sits at the top again");
    tap(&mut r, "music/reorder");
    tap(&mut r, "music/reorder");
    let after_sort = off_centre(&r);
    assert!(
        after_sort > 30.0,
        "leaving reorder keeps the viewport ({after_sort} pt off centre)"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A library longer than a few screens is windowed: only the rows around the viewport are
/// mounted, scrolling reaches the far end, and a page landing still centres the playing row
/// even though that row was never built until the landing mounted it.
#[test]
fn a_long_library_is_windowed_and_lands_on_the_playing_row() {
    let (mut state, dir) = fixture();
    let template = state.songs[0].clone();
    let now = model::now_ms();
    state.songs = (0..120)
        .map(|i| model::song::Song {
            id: format!("track-{i:03}"),
            title: format!("Track {i:03}"),
            added_ms: now - i * 1_000,
            ..template.clone()
        })
        .collect();
    let playing = "track-090".to_string();
    state.selected = Some(playing.clone());
    state.playing_id = Some(playing.clone());
    state.player = Some(silent_player());
    state.screen = Screen::Music;
    let mut r = rt(state);
    assert!(
        r.stats.layout_nodes < 900,
        "a 120-song list mounts only its window ({} nodes)",
        r.stats.layout_nodes
    );
    assert!(
        r.find("song/track-090").is_none(),
        "the far playing row is outside the first window"
    );

    tap(&mut r, "nav/settings");
    tap(&mut r, "nav/music");
    assert!(r.find("screen/music").is_some());
    let middle = |r: &Runtime<State>, key: &str| {
        let [_, y, _, h] = r
            .presented(key)
            .unwrap_or_else(|| panic!("no element {key}"))
            .0;
        y + h / 2.0
    };
    assert!(
        (middle(&r, "song/track-090") - middle(&r, "body")).abs() < 3.0,
        "the playing row is centred when the virtual list lands on it"
    );
    assert!(
        r.stats.layout_nodes < 900,
        "landing on the far row keeps the window bounded ({} nodes)",
        r.stats.layout_nodes
    );

    r.update(|_, tx| tx.scroll_to_instant("body", 0.0, 20_000.0));
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(
        r.find("song/track-119").is_some(),
        "the last row mounts when the list reaches its end"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The end of the list is where a collapsing bar could shake it: the bar's own height is
/// room to scroll, so at the end the offset clamps backwards under the reader's finger, and
/// the mini player floats over the rows so tucking it away never resizes the viewport. The
/// rows must hold their place (and the bars must not flick back in) as the list lands.
#[test]
fn the_rows_hold_their_place_when_the_list_hits_its_end() {
    let (state, dir, _playing) = crowded_playing();
    let mut r = rt(state);
    let hand = |r: &mut Runtime<State>, target: f32| {
        r.update(move |_, tx| {
            tx.scroll_to_with_hand("body", 0.0, target, rune::Spring::new(0.2, 0.0))
        });
    };

    // Down to the end: the bars are away by the time the list lands.
    hand(&mut r, 6000.0);
    for _ in 0..150 {
        r.frame(1.0 / 60.0);
    }
    assert_eq!(r.state.music_chrome.bar_h.get(), 0.0, "the bar is away");
    assert_eq!(
        r.state.music_chrome.mini_h.get(),
        0.0,
        "the mini player is away"
    );
    let [_, _, _, after_h] = r.presented("music/header").unwrap().0;
    assert!(after_h < 0.5, "the top bar is tucked away ({after_h} pt)");

    // Pull back up a strip: the bars come home.
    let up = r.state.music_chrome.offset() - 80.0;
    hand(&mut r, up);
    for _ in 0..150 {
        r.frame(1.0 / 60.0);
    }
    let [_, _, _, bar_h] = r.presented("music/header").unwrap().0;
    assert!((bar_h - 58.0).abs() < 0.5, "the bar is back ({bar_h} pt)");
    let [_, _, _, mini_h] = r.presented("music/mini").unwrap().0;
    assert!(
        (mini_h - 58.0).abs() < 0.5,
        "the mini player is back ({mini_h} pt)"
    );

    // Down again into the last strip of the list: the bars tuck away, and no frame may carry
    // a row back up the page.
    hand(&mut r, 6000.0);
    let mut previous = r.presented("song/track-13").unwrap().0[1];
    let mut back = Vec::new();
    for frame in 0..180 {
        r.frame(1.0 / 60.0);
        let y = r.presented("song/track-13").unwrap().0[1];
        if y > previous + 0.2 {
            back.push(format!("frame {frame}: {previous:.1} -> {y:.1}"));
        }
        previous = y;
    }
    assert!(
        back.is_empty(),
        "the rows travel back up as the bars tuck away: {back:?}"
    );
    assert_eq!(
        r.state.music_chrome.bar_h.get(),
        0.0,
        "the end of the list keeps the bar away instead of flicking it back in"
    );
    assert_eq!(
        r.state.music_chrome.mini_h.get(),
        0.0,
        "the mini player stays away too"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The bar and the mini player are the list's collapsed chrome: the reader scrolling on down
/// tucks both away so the rows own the page, and pulling back up brings them home. A
/// programmatic landing (the playing row centred on arrival) never moves them, and a landing
/// keeps the navigation on the window's bottom edge.
#[test]
fn the_bars_tuck_away_while_the_list_moves_on() {
    let (state, dir, _playing) = crowded_playing();
    let mut r = rt(state);
    let [_, bar_y, _, bar_h] = r.presented("music/header").unwrap().0;
    assert!((bar_h - 58.0).abs() < 0.5, "the bar is {bar_h} pt");
    // The bar carries the page's 12 pt inset below the controls, so the body starts under
    // the bar and its first block has no second top inset of its own.
    let [_, body_y, _, _] = r.presented("body").unwrap().0;
    assert!(
        (body_y - (bar_y + bar_h)).abs() < 0.5,
        "the body starts under the bar ({body_y} pt)"
    );
    let [_, block_y, _, _] = r.presented("music/connect").unwrap().0;
    assert!(
        (block_y - body_y).abs() < 0.5,
        "the first block starts at the body's top ({block_y} pt)"
    );
    let [_, nav_y, _, nav_h] = r.presented("bottom-nav").unwrap().0;

    // Rolling on down the list: the bar and the mini player leave, and the navigation stays.
    r.update(|_, tx| tx.scroll_to_instant("body", 0.0, 160.0));
    r.frame(1.0 / 60.0);
    // The instant scroll above already told the observer where the list is; a pull further on
    // is the reader's own motion and tucks the bars away.
    r.state
        .music_chrome
        .follow(amount(220.0, rune::ScrollSource::Direct));
    for _ in 0..40 {
        r.frame(1.0 / 60.0);
    }
    let [_, _, _, bar_h] = r.presented("music/header").unwrap().0;
    assert!(bar_h < 0.5, "the bar is tucked away ({bar_h} pt)");
    let [_, _, _, mini_h] = r.presented("music/mini").unwrap().0;
    assert!(mini_h < 0.5, "the mini player is tucked away ({mini_h} pt)");
    let [_, now_y, _, now_h] = r.presented("bottom-nav").unwrap().0;
    assert!(
        ((now_y + now_h) - (nav_y + nav_h)).abs() < 0.5,
        "the navigation keeps the window's bottom edge"
    );

    // Pulling back up the list brings them home.
    r.update(|_, tx| tx.scroll_to_instant("body", 0.0, 80.0));
    r.frame(1.0 / 60.0);
    r.state
        .music_chrome
        .follow(amount(40.0, rune::ScrollSource::Momentum));
    for _ in 0..40 {
        r.frame(1.0 / 60.0);
    }
    let [_, _, _, now_bar_h] = r.presented("music/header").unwrap().0;
    assert!(
        (now_bar_h - 58.0).abs() < 0.5,
        "the top bar is back ({now_bar_h} pt)"
    );
    let [_, _, _, mini_h] = r.presented("music/mini").unwrap().0;
    assert!(
        (mini_h - 58.0).abs() < 0.5,
        "the mini player is back ({mini_h} pt)"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The direction the observer reports is what moves the bars: programmatic motion (the
/// playing row centred on arrival, a glide) and a layout pass leave them as they are, while
/// any pull back up, and the very top, brings them out.
#[test]
fn the_scroll_direction_decides_when_the_bars_are_out() {
    let (state, dir) = fixture();
    let chrome = state.music_chrome.clone();
    assert_eq!(chrome.bar_h.get(), 58.0, "the list opens with its bar out");
    assert_eq!(
        chrome.mini_h.get(),
        58.0,
        "the list opens with its mini player out"
    );

    chrome.follow(amount(60.0, rune::ScrollSource::Direct));
    assert_eq!(chrome.bar_h.get(), 0.0, "scrolling on hides the bar");
    assert_eq!(chrome.mini_h.get(), 0.0, "and the mini player with it");
    assert_eq!(chrome.opacity.get(), 0.0, "and fades them out");

    // A page landing centres the playing row; that is not the reader's own motion.
    chrome.follow(amount(400.0, rune::ScrollSource::Programmatic));
    assert_eq!(chrome.bar_h.get(), 0.0, "a programmatic landing leaves it");
    assert_eq!(chrome.mini_h.get(), 0.0, "and the mini player too");

    chrome.follow(amount(399.0, rune::ScrollSource::None));
    assert_eq!(chrome.bar_h.get(), 0.0, "a layout pass leaves it too");

    chrome.follow(amount(360.0, rune::ScrollSource::Momentum));
    assert_eq!(chrome.bar_h.get(), 58.0, "pulling back brings the bar in");
    assert_eq!(chrome.mini_h.get(), 58.0, "and the mini player with it");

    chrome.follow(amount(600.0, rune::ScrollSource::Direct));
    assert_eq!(chrome.bar_h.get(), 0.0, "and moving on hides it again");
    chrome.follow(amount(0.0, rune::ScrollSource::Direct));
    assert_eq!(chrome.bar_h.get(), 58.0, "the top always shows the bar");
    assert_eq!(chrome.mini_h.get(), 58.0, "and the mini player with it");

    // A bounce at the end of the list reports a small backward offset; that is not a pull
    // back up and must not bring the bars out and in again.
    chrome.follow(at_end(371.0, rune::ScrollSource::Direct));
    assert_eq!(
        chrome.bar_h.get(),
        0.0,
        "the end of the list keeps the bar away"
    );
    chrome.follow(at_end(368.0, rune::ScrollSource::Direct));
    assert_eq!(
        chrome.bar_h.get(),
        0.0,
        "a bounce at the end is not a pull back"
    );
    // Pulling up from the end is, though.
    chrome.follow(with_max(360.0, 371.0, rune::ScrollSource::Direct));
    assert_eq!(
        chrome.bar_h.get(),
        58.0,
        "pulling up at the end brings the bar in"
    );
    assert_eq!(chrome.mini_h.get(), 58.0, "and the mini player with it");
    let _ = std::fs::remove_dir_all(dir);
}

/// A trackpad can report sub-point steps (iPhone Mirroring streams many tiny continuous
/// deltas), so the two-point turn has to accumulate across frames instead of comparing each
/// frame to the last one. Tiny steps downward tuck both bars away; tiny steps back up bring
/// both home.
#[test]
fn trackpad_micro_steps_tuck_and_restore_the_bars() {
    let (state, dir) = fixture();
    let chrome = state.music_chrome.clone();
    chrome.follow(amount(100.0, rune::ScrollSource::Programmatic));
    for i in 1..=8 {
        chrome.follow(amount(100.0 + i as f32 * 0.5, rune::ScrollSource::Direct));
    }
    assert_eq!(
        chrome.bar_h.get(),
        0.0,
        "small downward steps add up and tuck the bar away"
    );
    assert_eq!(chrome.mini_h.get(), 0.0, "and the mini player with it");
    for i in 1..=8 {
        chrome.follow(amount(104.0 - i as f32 * 0.5, rune::ScrollSource::Direct));
    }
    assert_eq!(
        chrome.bar_h.get(),
        58.0,
        "small upward steps add up and bring the bar home"
    );
    assert_eq!(chrome.mini_h.get(), 58.0, "and the mini player with it");
    let _ = std::fs::remove_dir_all(dir);
}

/// The music tab is a way home: tapped while the list is already up, it drops the viewport
/// straight back to the first row instead of doing nothing.
#[test]
fn the_music_tab_returns_the_list_to_its_start() {
    let (state, dir, _playing) = crowded_playing();
    let mut r = rt(state);
    r.update(|_, tx| tx.scroll_to_instant("body", 0.0, 240.0));
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(
        r.state.music_chrome.offset() > 200.0,
        "the list is scrolled ({})",
        r.state.music_chrome.offset()
    );

    tap(&mut r, "nav/music");
    // The tab glides rather than jumps, so let the glide land.
    for _ in 0..90 {
        r.frame(1.0 / 60.0);
    }
    assert!(
        r.state.music_chrome.offset() < 0.5,
        "the tab returns the list to its start ({})",
        r.state.music_chrome.offset()
    );
    let _ = std::fs::remove_dir_all(dir);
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

/// The mini player's trailing controls are the speaker, the lyrics word and play: the word
/// jumps straight to the lyrics page, the bar itself opens the song page (no second page
/// word), and the play target keeps its full 38 pt circle instead of shrinking to its glyph.
#[test]
fn the_mini_player_opens_lyrics_and_the_song_page() {
    let (state, dir) = fixture();
    let mut state = playable(state);
    state.screen = Screen::Music;
    let mut r = rt(state);

    // Left to right on the bar's trailing edge: lyrics word, play.
    let [lx, _, lw, _] = r.presented("music/mini/lyrics").unwrap().0;
    let [px, _, pw, ph] = r.presented("music/mini/play").unwrap().0;
    assert!(lx + lw <= px + 0.5, "the lyrics word sits left of play");
    assert!(
        (pw - 38.0).abs() < 0.5 && (ph - 38.0).abs() < 0.5,
        "the play target keeps its 38 pt circle ({pw} × {ph} pt)"
    );
    assert!(
        r.find("music/mini/song").is_none(),
        "the bar carries no second page word"
    );

    tap(&mut r, "music/mini");
    assert!(
        r.find("screen/detail").is_some(),
        "the bar opens the song page"
    );
    tap(&mut r, "song/back");
    assert!(r.find("screen/music").is_some());

    tap(&mut r, "music/mini/lyrics");
    assert!(
        r.find("screen/lyrics").is_some(),
        "词 opens the lyrics page"
    );

    // The lyrics the bar opened come back to the bar: the reader never stood on the song
    // page, so its back arrow does not make that detour.
    tap(&mut r, "lyrics/back");
    assert!(
        r.find("screen/music").is_some(),
        "back from the bar's lyrics returns to the list"
    );
    assert!(
        r.find("screen/detail").is_none(),
        "no detour through the song"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Either sideways pull across the list opens the song in hand, the way the mini player's
/// tap does; with nothing playing there is no page to go to, so the pull does nothing.
#[test]
fn sideways_swipes_on_the_list_open_the_song_playing() {
    for swipe in [
        swipe_left as fn(&mut Runtime<State>, (f32, f32)),
        swipe_right,
    ] {
        let (state, dir) = fixture();
        let mut state = playable(state);
        state.screen = Screen::Music;
        let mut r = rt(state);
        // The pull lands on another row: the row's tap must not fire, so the page opens on
        // the song in hand rather than on the row under the finger.
        let [x, y, w, h] = r.presented("song/harbor").unwrap().0;
        swipe(&mut r, (x + w / 2.0, y + h / 2.0));
        assert!(
            r.find("screen/detail").is_some(),
            "a sideways pull on the list opens the song playing now"
        );
        assert!(r.find("screen/music").is_none());
        assert_eq!(r.state.selected.as_deref(), Some("aurora"));
        assert_eq!(
            text_of(&r, "header/title").as_deref(),
            Some("Aurora"),
            "the page shows the song in hand, not the row the drag started on"
        );
        assert!(r.find("song/record").is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    for swipe in [
        swipe_left as fn(&mut Runtime<State>, (f32, f32)),
        swipe_right,
    ] {
        let (state, dir) = fixture();
        let mut r = rt(state);
        let [x, y, w, h] = r.presented("song/aurora").unwrap().0;
        swipe(&mut r, (x + w / 2.0, y + h / 2.0));
        assert!(
            r.find("screen/music").is_some(),
            "a sideways pull with nothing playing keeps the list"
        );
        assert!(r.find("screen/detail").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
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

/// Two fingers sideways on a trackpad report a horizontal wheel gesture, not a touch drag:
/// the list turns it into the same trip as a finger pull, while a vertical scroll still pans
/// the list and a short sideways pull does nothing.
#[test]
fn trackpad_sideways_swipes_on_the_list_open_the_song_playing() {
    for dx in [-140.0f32, 140.0] {
        let (state, dir) = fixture();
        let mut state = playable(state);
        state.screen = Screen::Music;
        let mut r = rt(state);
        let [x, y, w, h] = r.presented("song/harbor").unwrap().0;
        trackpad_scroll(&mut r, (x + w / 2.0, y + h / 2.0), dx, 0.0);
        assert!(
            r.find("screen/detail").is_some(),
            "a trackpad sideways swipe across the list opens the song playing ({dx})"
        );
        assert_eq!(r.state.selected.as_deref(), Some("aurora"));
        let _ = std::fs::remove_dir_all(dir);
    }

    let (state, dir, playing) = crowded_playing();
    let mut r = rt(state);
    let row = format!("song/{playing}");
    let [x, y, w, h] = r.presented("song/track-02").unwrap().0;
    let at = (x + w * 0.5, y + h * 0.5);
    let before = r.presented("song/track-02").unwrap().0[1];
    trackpad_scroll(&mut r, at, 0.0, -120.0);
    assert!(
        r.find("screen/music").is_some(),
        "a vertical trackpad scroll stays on the list"
    );
    let after = r.presented("song/track-02").unwrap().0[1];
    assert!(
        after < before - 20.0,
        "a vertical trackpad scroll still pans the list ({before} -> {after})"
    );

    // A short sideways swipe stays on the list; the gesture is not a tap either.
    let at = (at.0, at.1);
    trackpad_scroll(&mut r, at, -40.0, 0.0);
    assert!(r.find("screen/music").is_some());
    assert!(
        r.find("screen/detail").is_none(),
        "a short pull of {row} keeps the list"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The bar's own trackpad pull: two fingers right-to-left across the bar open the search box
/// the same way the finger swipe does.
#[test]
fn trackpad_left_swipe_on_the_music_bar_opens_the_search_box() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    let [x, y, w, h] = r.presented("music/add").unwrap().0;
    trackpad_scroll(&mut r, (x + w / 2.0, y + h / 2.0), -90.0, 0.0);
    assert!(
        r.state.search_open,
        "a trackpad left swipe on the bar opens search"
    );
    assert!(r.find("music/search-input").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// The song and lyrics pages answer trackpad two-finger swipes like the touch pulls: left on
/// the song page opens lyrics, right leaves it and closes lyrics, and down collapses the song
/// page.
#[test]
fn trackpad_swipes_on_the_song_and_lyrics_pages_match_the_touch_pulls() {
    // Song page: a trackpad swipe left opens the full lyrics page.
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    let [x, y, w, h] = r.presented("song/record-area").unwrap().0;
    trackpad_scroll(&mut r, (x + w / 2.0, y + h / 2.0), -140.0, 0.0);
    assert!(
        r.find("screen/lyrics").is_some(),
        "a trackpad swipe left opens lyrics"
    );
    assert!(r.find("screen/detail").is_none());

    // Lyrics page: either sideways swipe returns to the page that opened it.
    let [lx, ly, lw, lh] = r.presented("song/lyrics-body").unwrap().0;
    trackpad_scroll(&mut r, (lx + lw * 0.2, ly + lh / 2.0), 140.0, 0.0);
    assert!(
        r.find("screen/detail").is_some(),
        "a trackpad swipe right closes lyrics"
    );
    assert!(r.find("screen/lyrics").is_none());

    let [x, y, w, h] = r.presented("song/record-area").unwrap().0;
    trackpad_scroll(&mut r, (x + w / 2.0, y + h / 2.0), -140.0, 0.0);
    let [lx, ly, lw, lh] = r.presented("song/lyrics-body").unwrap().0;
    trackpad_scroll(&mut r, (lx + lw * 0.8, ly + lh / 2.0), -140.0, 0.0);
    assert!(
        r.find("screen/detail").is_some(),
        "a trackpad swipe left closes lyrics"
    );

    // Song page: a downward trackpad swipe folds it back into the list.
    let [x, y, w, h] = r.presented("song/record-area").unwrap().0;
    trackpad_scroll(&mut r, (x + w / 2.0, y + h / 2.0), 0.0, 120.0);
    assert!(
        r.find("screen/music").is_some(),
        "a trackpad swipe down collapses the song page"
    );
    assert!(r.find("screen/detail").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// A phased trackpad gesture fires its page pull once and stays quiet for the rest of the
/// gesture and its momentum coast. A vertical gesture starting upward is left wholly to the
/// scroll view, even if a later event in the same gesture drifts downward.
#[test]
fn a_trackpad_pull_fires_once_and_a_vertical_gesture_stays_with_the_scroll_view() {
    // Song page: keep moving left after the threshold opens lyrics; the same gesture must not
    // fire a second time on the new page. Momentum right after the lift is ignored too.
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    let [x, y, w, h] = r.presented("song/record-area").unwrap().0;
    let at = (x + w / 2.0, y + h / 2.0);
    r.frame(0.1);
    trackpad_step(&mut r, at, rune::GesturePhase::Began, 0.0, 0.0);
    trackpad_step(&mut r, at, rune::GesturePhase::Moved, -40.0, 0.0);
    trackpad_step(&mut r, at, rune::GesturePhase::Moved, -40.0, 0.0);
    assert!(
        r.find("screen/lyrics").is_some(),
        "the horizontal pull opened lyrics"
    );
    trackpad_step(&mut r, at, rune::GesturePhase::Moved, -40.0, 0.0);
    assert!(
        r.find("screen/lyrics").is_some(),
        "the rest of the same gesture does not close lyrics again"
    );
    trackpad_step(&mut r, at, rune::GesturePhase::Ended, 0.0, 0.0);
    r.wheel_event(
        rune::WheelEvent::new(120.0, 0.0)
            .at(at.0, at.1)
            .phase(rune::GesturePhase::Moved)
            .precise(true)
            .momentum(true),
    );
    r.frame(1.0 / 60.0);
    assert!(
        r.find("screen/lyrics").is_some(),
        "post-lift momentum does not fire a second pull"
    );
    let _ = std::fs::remove_dir_all(dir);

    // Lyrics page: an upward scroll picks the vertical axis and declines; a small downward
    // drift inside the same gesture must not turn it into the down-to-close pull.
    let (mut state, dir) = fixture();
    state.screen = Screen::Lyrics;
    state.playing = true;
    state.duration_ms = 900_000;
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.lyric_index = Some(0);
    let mut r = rt(state);
    let before = r.presented("song/lyric/0").unwrap().0[1];
    let [x, y, w, h] = r.presented("song/lyrics-body").unwrap().0;
    let at = (x + w / 2.0, y + h * 0.7);
    r.frame(0.1);
    trackpad_step(&mut r, at, rune::GesturePhase::Began, 0.0, 0.0);
    trackpad_step(&mut r, at, rune::GesturePhase::Moved, 0.0, -40.0);
    trackpad_step(&mut r, at, rune::GesturePhase::Moved, 0.0, 5.0);
    trackpad_step(&mut r, at, rune::GesturePhase::Moved, 0.0, -40.0);
    trackpad_step(&mut r, at, rune::GesturePhase::Ended, 0.0, 0.0);
    r.settle_all();
    assert!(r.find("screen/lyrics").is_some(), "the page stays open");
    let after = r.presented("song/lyric/0").unwrap().0[1];
    assert!(
        after < before - 20.0,
        "the vertical trackpad gesture still scrolls the lyrics ({before} -> {after})"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// An unphased trackpad/host wheel accumulates one short run, fires once, and starts over
/// only after a pause longer than the reset interval.
#[test]
fn an_unphased_wheel_run_accumulates_fires_once_and_resets_after_a_pause() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    let [x, y, w, h] = r.presented("song/record-area").unwrap().0;
    let at = (x + w / 2.0, y + h / 2.0);
    let send = |r: &mut Runtime<State>, dx: f32| {
        r.wheel_event(rune::WheelEvent::new(dx, 0.0).at(at.0, at.1).precise(true));
        r.frame(1.0 / 60.0);
    };
    send(&mut r, -20.0);
    send(&mut r, -20.0);
    send(&mut r, -20.0);
    assert!(
        r.find("screen/detail").is_some(),
        "60 pt of unphased travel is still short of the 64 pt pull"
    );
    r.frame(0.3);
    send(&mut r, -40.0);
    assert!(
        r.find("screen/detail").is_some(),
        "a pause resets the accumulated travel"
    );
    send(&mut r, -30.0);
    assert!(
        r.find("screen/lyrics").is_some(),
        "a fresh run past the threshold opens lyrics"
    );
    send(&mut r, -40.0);
    assert!(
        r.find("screen/lyrics").is_some(),
        "the rest of the run does not fire a second time"
    );
    r.frame(0.3);
    send(&mut r, -40.0);
    send(&mut r, -30.0);
    assert!(
        r.find("screen/detail").is_some(),
        "after a pause a new unphased run can pull again"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The form pages (add, edit, edit lyrics) leave by a rightward pull, just like their back
/// arrow: the same touch pull and trackpad two-finger swipe both work, and the lyrics editor
/// remembers the page that opened it.
#[test]
fn rightward_swipes_return_from_add_edit_and_edit_lyrics() {
    for trackpad in [false, true] {
        let (state, dir) = fixture();
        let mut r = rt(state);
        tap(&mut r, "music/add");
        assert!(r.find("screen/add").is_some());
        let [x, y, w, h] = r.presented("add/details").unwrap().0;
        let at = (x + w * 0.5, y + h * 0.5);
        if trackpad {
            trackpad_scroll(&mut r, at, 140.0, 0.0);
        } else {
            swipe_right(&mut r, at);
        }
        assert!(r.find("screen/music").is_some(), "add returns to the list");
        assert!(r.find("screen/add").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    for trackpad in [false, true] {
        let (state, dir) = fixture();
        let mut r = rt(state);
        tap(&mut r, "song/aurora");
        tap(&mut r, "song/edit");
        assert!(r.find("screen/edit").is_some());
        let [x, y, w, h] = r.presented("edit/details").unwrap().0;
        let at = (x + w * 0.5, y + h * 0.5);
        if trackpad {
            trackpad_scroll(&mut r, at, 140.0, 0.0);
        } else {
            swipe_right(&mut r, at);
        }
        assert!(
            r.find("screen/detail").is_some(),
            "edit returns to the song page"
        );
        assert!(r.find("screen/edit").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    for trackpad in [false, true] {
        let (state, dir) = fixture();
        let mut r = rt(state);
        tap(&mut r, "song/aurora");
        tap(&mut r, "song/edit");
        tap(&mut r, "edit/lyrics");
        assert!(r.find("screen/edit-lyrics").is_some());
        let [x, y, w, h] = r.presented("edit-lyrics/card").unwrap().0;
        let at = (x + w * 0.5, y + h * 0.5);
        if trackpad {
            trackpad_scroll(&mut r, at, 140.0, 0.0);
        } else {
            swipe_right(&mut r, at);
        }
        assert!(
            r.find("screen/edit").is_some(),
            "edit lyrics returns to the page that opened it"
        );
        assert!(r.find("screen/edit-lyrics").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    // Opened from the lyrics page's pencil, the lyrics editor goes back to the lyrics page.
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    tap(&mut r, "song/lyrics-preview");
    tap(&mut r, "lyrics/edit");
    assert!(r.find("screen/edit-lyrics").is_some());
    let [x, y, w, h] = r.presented("edit-lyrics/card").unwrap().0;
    swipe_right(&mut r, (x + w * 0.5, y + h * 0.5));
    assert!(
        r.find("screen/lyrics").is_some(),
        "the lyrics editor returns to the lyrics page"
    );
    let _ = std::fs::remove_dir_all(dir);

    // A short rightward pull is not a back gesture.
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "music/add");
    let [x, y, w, h] = r.presented("add/details").unwrap().0;
    let (px, py) = (x + w * 0.5, y + h * 0.5);
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 35.0, py, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px + 35.0, py, 0.04);
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(
        r.find("screen/add").is_some(),
        "a short pull keeps the add page"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A vertical pull on a row with a song in hand still pans the list instead of opening the
/// song page, and a sideways pull short of the threshold leaves the list alone.
#[test]
fn a_vertical_pull_or_short_sideways_pull_keeps_the_list_playing() {
    let (state, dir, playing) = crowded_playing();
    let mut r = rt(state);
    let row = format!("song/{playing}");
    let before = r.presented("song/track-02").unwrap().0[1];
    let [x, y, w, h] = r.presented("song/track-02").unwrap().0;
    let (px, py) = (x + w * 0.5, y + h * 0.5);
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px, py - 40.0, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px, py - 120.0, 0.04);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px, py - 120.0, 0.06);
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(r.find("screen/music").is_some());
    assert!(r.find("screen/detail").is_none());
    let after = r.presented("song/track-02").unwrap().0[1];
    assert!(
        after < before - 20.0,
        "the vertical pull pans the list ({before} -> {after})"
    );

    // A left-thumb vertical pull starts slightly sideways before it climbs: the horizontal
    // lead at the touch slop must not turn the scroll into a sideways drag (the list has to
    // keep panning while the finger climbs).
    let [x, y, w, h] = r.presented("song/track-02").unwrap().0;
    let (px, py) = (x + w * 0.5, y + h * 0.5);
    let before = r.presented("song/track-02").unwrap().0[1];
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 10.0, py - 4.0, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 4.0, py - 50.0, 0.04);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 2.0, py - 130.0, 0.06);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px + 2.0, py - 130.0, 0.08);
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(r.find("screen/music").is_some());
    assert!(r.find("screen/detail").is_none());
    let after = r.presented("song/track-02").unwrap().0[1];
    assert!(
        after < before - 20.0,
        "a slightly diagonal vertical pull still pans the list ({before} -> {after})"
    );

    // Short sideways pull (under the 64 pt swipe threshold) does nothing.
    let [x, y, w, h] = r.presented(&row).unwrap().0;
    let (px, py) = (x + w * 0.5, y + h * 0.5);
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px - 32.0, py, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px - 32.0, py, 0.04);
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(r.find("screen/music").is_some());
    assert!(
        r.find("screen/detail").is_none(),
        "a pull short of the swipe threshold keeps the list"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The bar keeps its own right-to-left pull even with a song in hand: the search box opens
/// instead of the list leaving for the song page.
#[test]
fn the_music_bar_still_opens_search_when_a_song_is_playing() {
    let (state, dir) = fixture();
    let mut state = playable(state);
    state.screen = Screen::Music;
    let mut r = rt(state);
    let [x, y, w, h] = r.presented("music/add").unwrap().0;
    swipe_left(&mut r, (x + w / 2.0, y + h / 2.0));
    assert!(
        r.state.search_open,
        "the bar's left pull opens the search box"
    );
    assert!(
        r.find("screen/music").is_some(),
        "and stays on the list instead of opening the song page"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The list's speaker opens the same level card the song page's transport carries, and the
/// card floats above the mini player and the bottom navigation instead of over either.
#[test]
fn the_mini_player_opens_the_level_card_above_itself() {
    let (state, dir) = fixture();
    let mut state = playable(state);
    state.screen = Screen::Music;
    state.settings.volume = 0.2;
    let mut r = rt(state);

    // The speaker leads the trailing group, left of the two page words.
    let [vx, _, vw, _] = r.presented("music/mini/volume").expect("a speaker").0;
    let [lx, _, _, _] = r.presented("music/mini/lyrics").expect("a lyrics word").0;
    assert!(vx + vw <= lx + 0.5, "the speaker sits left of 词");

    tap(&mut r, "music/mini/volume");
    assert!(
        r.find("volume/card").is_some(),
        "the speaker opens the level card"
    );
    let [_, card_y, _, card_h] = r.presented("volume/card").expect("a level card").0;
    let [_, mini_y, _, _] = r.presented("music/mini").expect("a mini player").0;
    let [_, nav_y, _, _] = r.presented("bottom-nav").expect("the navigation").0;
    assert!(
        card_y + card_h <= mini_y + 0.5,
        "the card clears the mini player"
    );
    assert!(
        card_y + card_h <= nav_y + 0.5,
        "the card clears the navigation under it"
    );

    // The slider is the list's volume too: the level is settings.volume.
    let [sx, sy, sw, sh] = r.presented("volume/slider").expect("a level bar").0;
    let (px, py) = (sx + sw * 0.7, sy + sh / 2.0);
    r.pointer_move(px, py);
    r.pointer_down(px, py);
    r.frame(1.0 / 60.0);
    r.pointer_up(px, py);
    r.frame(1.0 / 60.0);
    assert!(
        r.state.settings.volume > 0.5,
        "the list's card sets the level ({} pt)",
        r.state.settings.volume
    );

    r.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(r.find("volume/card").is_none(), "Escape closes the card");
    assert!(r.find("screen/music").is_some(), "the list stays");
    let _ = std::fs::remove_dir_all(dir);
}

/// The row's two text lines frame the artwork: the song title and the duration start at the
/// cover's top edge, the artist and the local/cloud state end on its bottom edge, so both
/// side columns read as header/subtitle pairs instead of centred cells beside a picture.
#[test]
fn the_song_row_frames_the_cover_with_its_two_lines() {
    let (state, dir) = fixture();
    let r = rt(state);
    let [_, cover_y, _, cover_h] = r.presented("song/aurora/cover").unwrap().0;
    let top = cover_y;
    let bottom = cover_y + cover_h;
    for key in ["song/aurora/title", "song/aurora/time"] {
        let [_, y, _, _] = r
            .presented(key)
            .unwrap_or_else(|| panic!("no element {key}"))
            .0;
        assert!(
            (y - top).abs() < 0.5,
            "{key} starts at {y} pt, the cover at {top} pt"
        );
    }
    for key in ["song/aurora/artist", "song/aurora/state"] {
        let [_, y, _, h] = r
            .presented(key)
            .unwrap_or_else(|| panic!("no element {key}"))
            .0;
        assert!(
            (y + h - bottom).abs() < 0.5,
            "{key} ends at {} pt, the cover at {bottom} pt",
            y + h
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The cover an edit (or an upload) wrote to this device's cache is what the list and the
/// song page show: the row decodes a thumbnail without a relaunch, and the page that was
/// looking at the generated label adopts the file the moment the edit lands.
#[test]
fn a_cached_cover_reaches_the_row_and_the_song_page() {
    const PNG: &[u8] = include_bytes!("../../assets/app-icon-512.png");
    let (mut state, dir) = fixture();
    let root = dir.join("cache");
    let song = state.songs[0].clone();
    std::fs::create_dir_all(song.dir_in(&root)).unwrap();
    std::fs::write(song.dir_in(&root).join("cover.png"), PNG).unwrap();
    state.songs[0].cover_ext = Some("png".into());
    state.refresh_cache_stats();
    assert!(state.songs[0].cached_cover, "the cache scan finds the file");

    let mut r = rt(state);
    let thumb = r
        .state
        .cover_thumb(&song.id)
        .expect("the poll batch decodes the row's cover")
        .id();
    assert_eq!(
        thumb,
        r.state.cover_thumb(&song.id).expect("one handle").id(),
        "the row reuses the decoded cover instead of asking for it again"
    );
    // The tile is the same cell it always was: the picture replaces its contents, not its box.
    let [_, y, w, h] = r.presented(&format!("song/{}/cover", song.id)).unwrap().0;
    assert!(w > 0.0 && (w - h).abs() < 0.5, "the cover stays square");
    assert!(y > 0.0, "the cover sits inside the row");

    // The detail page was showing the generated label; the edit's file replaces it at once.
    r.state.adopt_cover_image();
    assert!(
        r.state.cover_image.is_some(),
        "the song page reads the cover the edit just wrote"
    );

    // Opening the song does not wait for `load_song`'s audio decode to draw the label.
    r.state.cover_image = None;
    tap(&mut r, &format!("song/{}", song.id));
    assert!(
        r.state.cover_image.is_some(),
        "the label is there the moment the song page opens"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A new cover keeps the file name, so the row must decode the new bytes rather than keep the
/// pixels of the old revision, and losing the cover must give the row its generated tile back.
#[test]
fn a_replaced_cover_is_decoded_again_and_a_lost_one_goes_back_to_the_tile() {
    const PNG: &[u8] = include_bytes!("../../assets/app-icon-512.png");
    let (mut state, dir) = fixture();
    let root = dir.join("cache");
    let song = state.songs[0].clone();
    let path = song.dir_in(&root).join("cover.png");
    std::fs::create_dir_all(song.dir_in(&root)).unwrap();
    std::fs::write(&path, PNG).unwrap();
    state.songs[0].cover_ext = Some("png".into());
    state.refresh_cache_stats();
    let mut r = rt(state);
    let first = r.state.cover_thumb(&song.id).expect("first cover").id();

    // The edit wrote a new picture over the same name and bumped the asset revision.
    let mut next = PNG.to_vec();
    next.extend_from_slice(b"revision 2");
    std::fs::write(&path, &next).unwrap();
    r.state.songs[0].assets_rev += 1;
    r.frame(1.0);
    let second = r.state.cover_thumb(&song.id).expect("second cover").id();
    assert_ne!(first, second, "the new bytes decode to a new image");

    // Clearing the cache leaves the song without a cover, so the row draws its tile again.
    std::fs::remove_file(&path).unwrap();
    r.state.refresh_cache_stats();
    r.frame(2.0);
    assert!(
        r.state.cover_thumb(&song.id).is_none(),
        "a cover that left the cache leaves the row"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A finished load leaves the audio on disk, so the cache facts must flip here: the list
/// said "cloud" until the next launch even when the song had just been downloaded.
#[test]
fn a_finished_load_marks_the_song_cached_at_once() {
    let (mut state, dir) = fixture();
    let song = state
        .songs
        .iter()
        .find(|s| s.id == "paper-moon")
        .cloned()
        .unwrap();
    assert!(!song.cached_audio);
    let audio = song.audio_path_in(&dir.join("cache"));
    std::fs::create_dir_all(audio.parent().unwrap()).unwrap();
    std::fs::write(&audio, b"audio").unwrap();

    let clip = rune::AudioClip::from_pcm_f32(8_000, 1, vec![0.0; 8_000]).unwrap();
    let player = rune::AudioClipPlayer::open_silent(clip).unwrap();
    state.selected = Some(song.id.clone());
    state.playing_id = Some(song.id.clone());
    state.finish_load(Ok(model::LoadedSong {
        player,
        duration_ms: 1_000,
        cover: None,
        lyrics: None,
    }));

    let song = state.songs.iter().find(|s| s.id == "paper-moon").unwrap();
    assert!(
        song.cached_audio,
        "a loaded song is cached without a restart"
    );
    assert_eq!(state.cache_dirs, 1);
    assert_eq!(state.cache_files, 1);
    assert!(state.player.is_some());
    state.stop_audio();
    let _ = std::fs::remove_dir_all(dir);
}

/// Opening a song that is already on this device decodes it; nothing is downloading, and a
/// decode is quick enough that the page stays quiet instead of naming a cache that never sticks.
#[test]
fn opening_a_cached_song_shows_no_notice() {
    let (state, dir) = fixture();
    let mut s = playable(state);
    let selected = s.selected.clone().expect("the page has a song");
    assert!(
        s.songs
            .iter()
            .find(|song| song.id == selected)
            .is_some_and(|song| song.cached_audio),
        "the fixture's first song is on this device"
    );
    s.audio_loading = true;
    let r = rt(s);
    assert!(r.find("song/notice").is_none());
    assert!(r.find("song/caching").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// The fixture's `paper-moon` is not cached, so its opening really does download.
#[test]
fn opening_an_uncached_song_says_it_is_downloading() {
    let (state, dir) = fixture();
    let mut s = playable(state);
    s.audio_loading = true;
    s.selected = Some("paper-moon".into());
    s.playing_id = s.selected.clone();
    let r = rt(s);
    assert!(r.find("song/caching").is_some());
    assert!(r.find("song/decoding").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_record_sits_between_the_header_and_the_song_text() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");

    let [record_x, record_y, record_w, record_h] = r.presented("song/record").unwrap().0;
    assert!(
        (record_w - record_h).abs() < 0.5,
        "the disc is round: {record_w} x {record_h}"
    );
    assert!(record_w > 140.0, "the disc is drawn at {record_w} pt");
    let header_y = r.presented("header").unwrap().0[1];
    assert!(record_y > header_y, "the disc is below the top bar");

    let [cover_x, cover_y, cover_w, cover_h] = r.presented("song/record/cover").unwrap().0;
    assert!(
        cover_x >= record_x && cover_x + cover_w <= record_x + record_w,
        "the cover stays inside the disc horizontally"
    );
    assert!(
        (cover_w - cover_h).abs() < 0.5,
        "the label is square: {cover_w} x {cover_h}"
    );
    assert!(
        cover_y > record_y && cover_y + cover_h < record_y + record_h,
        "the cover sits inside the disc"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The top bar carries the song's own name now that the block under the disc is gone, and a
/// long one is cut with an ellipsis inside the room the controls leave it. The buttons keep
/// their own width: a long title never squeezes them.
#[test]
fn a_long_title_ellipsizes_without_squeezing_the_header_buttons() {
    let (mut state, dir) = fixture();
    state.songs[0].title =
        "Aurora, a line of light across the quiet harbour at the edge of the morning".into();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");

    let [title_x, _, title_w, _] = r.presented("header/title").unwrap().0;
    let [sleep_x, _, sleep_w, _] = r.presented("song/sleep").unwrap().0;
    assert!(
        title_x + title_w <= sleep_x,
        "the title ends at {} pt, but the sleep button starts at {sleep_x} pt",
        title_x + title_w
    );
    assert!(
        (sleep_w - 38.0).abs() < 0.5,
        "the sleep button is {sleep_w} pt wide"
    );
    assert!(
        text_of(&r, "header/title").is_some_and(|text| text.starts_with("Aurora, a line")),
        "the top bar shows the song's own name"
    );
    for key in ["song/edit", "song/delete"] {
        assert!(r.find(key).is_some(), "{key} stays in the top bar");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_lyric_preview_opens_the_lyrics_page_and_its_down_button_returns() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.selected = state.songs.first().map(|song| song.id.clone());
    state.playing_id = state.selected.clone();
    state.lyric_index = Some(20);
    let mut r = rt(state);

    // The run is as long as the page holds, the current line in the middle of it: this window
    // fits fourteen rows around line 20.
    for index in 13..=26 {
        let key = format!("song/preview/{index}");
        assert!(
            r.find(&key).is_some(),
            "line {index} should be in the preview"
        );
    }
    assert!(
        r.find("song/preview/12").is_none(),
        "no line before the run"
    );
    assert!(r.find("song/preview/27").is_none(), "no line after the run");

    // The preview is bare text: it keeps the 12 pt page inset on both sides instead of
    // running off the right edge as a full-width card would with margins.
    let [x, _, w, _] = r.presented("song/lyrics-preview").unwrap().0;
    assert!((x - 12.0).abs() < 0.5, "preview starts at {x} pt");
    assert!(
        (x + w - (PHONE_W - 12.0)).abs() < 0.5,
        "preview ends at {} pt in a {PHONE_W} pt window",
        x + w
    );

    tap(&mut r, "song/lyrics-preview");
    assert!(r.find("screen/lyrics").is_some());
    assert!(r.find("song/lyrics-body").is_some());
    assert!(r.find("song/controls").is_some());

    tap(&mut r, "lyrics/back");
    assert!(r.find("screen/detail").is_some());
    assert!(r.find("song/lyrics-body").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// The page's rhythm: the air above the disc, the air between the disc and the lyrics and the
/// air under the lyrics are one number, whatever height the window is.
#[test]
fn the_disc_and_the_lyrics_keep_one_gap() {
    for height in [PHONE_H + TITLEBAR_H, 700.0, WINDOW_H_MIN] {
        let (mut state, dir) = fixture();
        state.lyrics = model::lyrics::parse(&long_lyrics(40));
        state.screen = Screen::Song;
        state.selected = state.songs.first().map(|song| song.id.clone());
        state.lyric_index = Some(20);
        let mut r = rt_sized(state, PHONE_W, height);
        for _ in 0..3 {
            r.frame(1.0 / 60.0);
        }
        r.settle_all();

        let [_, header_y, _, header_h] = r.presented("header").unwrap().0;
        let [_, record_y, _, record_h] = r.presented("song/record").unwrap().0;
        let [_, preview_y, _, preview_h] = r.presented("song/lyrics-preview").unwrap().0;
        let [_, controls_y, _, _] = r.presented("song/controls").unwrap().0;
        let above = record_y - (header_y + header_h);
        let between = preview_y - (record_y + record_h);
        let below = controls_y - (preview_y + preview_h);
        assert!(
            (above - between).abs() < 0.75,
            "in a {height} pt window the gap above the disc ({above}) and the gap under it ({between}) drift apart"
        );
        assert!(
            (between - below).abs() < 0.75,
            "in a {height} pt window the gap under the disc ({between}) and the gap under the lyrics ({below}) drift apart"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The playback bar, the add-music footer and the editors' pinned action bars still paint their
/// surfaces to the window's bottom edge, but carry their controls a 12 pt rhythm plus the phone's
/// bottom safe area above it so a home indicator never covers the transport, upload or save
/// button.
#[test]
fn pinned_footers_clear_the_bottom_safe_area() {
    const SAFE_BOTTOM: f32 = 34.0;
    let gap = crate::theme::metrics::GAP;
    let window_bottom = PHONE_H + TITLEBAR_H;
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    r.set_safe_area([59.0, 0.0, SAFE_BOTTOM, 0.0]);
    r.frame(1.0 / 60.0);
    r.settle_all();

    let rect = |r: &Runtime<State>, key: &str| {
        r.presented(key)
            .unwrap_or_else(|| panic!("no element {key}"))
            .0
    };
    let footer_bottom = |r: &Runtime<State>, key: &str| {
        let [_, y, _, h] = rect(r, key);
        y + h
    };
    let clear_of_bottom = |r: &Runtime<State>, key: &str| {
        let [_, y, _, h] = rect(r, key);
        window_bottom - (y + h)
    };

    // The song page: the bar reaches the screen edge, its transport sits above the safe area,
    // and the level card floats above the taller bar.
    let [_, _, _, controls_h] = rect(&r, "song/controls");
    assert!(
        (controls_h - (crate::ui::detail::CONTROLS_H + SAFE_BOTTOM)).abs() < 0.5,
        "the playback bar is {controls_h} pt tall"
    );
    assert!(
        (footer_bottom(&r, "song/controls") - window_bottom).abs() < 0.5,
        "the bar's surface still reaches the window's bottom edge"
    );
    assert!(
        (clear_of_bottom(&r, "song/play") - (gap + SAFE_BOTTOM)).abs() < 0.5,
        "the transport is {} pt from the bottom",
        clear_of_bottom(&r, "song/play")
    );
    tap(&mut r, "song/volume");
    let [_, card_y, _, card_h] = rect(&r, "volume/card");
    let [_, controls_y, _, _] = rect(&r, "song/controls");
    assert!(
        card_y + card_h <= controls_y - gap + 0.5,
        "the level card floats above the full bar"
    );
    tap(&mut r, "volume/layer");

    // Edit song: the save button keeps the same bottom clearance.
    tap(&mut r, "song/edit");
    assert!(r.find("screen/edit").is_some());
    assert!(
        (footer_bottom(&r, "edit/footer") - window_bottom).abs() < 0.5,
        "the editor's footer reaches the window's bottom edge"
    );
    assert!(
        (clear_of_bottom(&r, "edit/save") - (gap + SAFE_BOTTOM)).abs() < 0.5,
        "save is {} pt from the bottom",
        clear_of_bottom(&r, "edit/save")
    );

    // Edit lyrics: its action row gets the same safe area.
    tap(&mut r, "edit/lyrics");
    assert!(r.find("screen/edit-lyrics").is_some());
    assert!(
        (footer_bottom(&r, "edit/footer") - window_bottom).abs() < 0.5,
        "the lyrics editor's footer reaches the window's bottom edge"
    );
    assert!(
        (clear_of_bottom(&r, "edit-lyrics/save") - (gap + SAFE_BOTTOM)).abs() < 0.5,
        "the lyrics save is {} pt from the bottom",
        clear_of_bottom(&r, "edit-lyrics/save")
    );

    // The full lyrics page shares the playback bar, so it carries the same safe area.
    tap(&mut r, "header/back");
    tap(&mut r, "header/back");
    tap(&mut r, "song/lyrics-preview");
    assert!(r.find("screen/lyrics").is_some());
    assert!(
        (footer_bottom(&r, "song/controls") - window_bottom).abs() < 0.5,
        "the lyrics page's transport reaches the window's bottom edge"
    );
    assert!(
        (clear_of_bottom(&r, "song/play") - (gap + SAFE_BOTTOM)).abs() < 0.5,
        "the lyrics page's transport clears the safe area"
    );

    // Add music: its upload footer keeps the same clearance too.
    tap(&mut r, "lyrics/back");
    tap(&mut r, "song/back");
    tap(&mut r, "music/add");
    assert!(r.find("screen/add").is_some());
    assert!(
        (footer_bottom(&r, "add/footer") - window_bottom).abs() < 0.5,
        "the add page's footer reaches the window's bottom edge"
    );
    assert!(
        (clear_of_bottom(&r, "add/upload") - (gap + SAFE_BOTTOM)).abs() < 0.5,
        "upload is {} pt from the bottom",
        clear_of_bottom(&r, "add/upload")
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A window dragged down to its shortest stays honest: the preview gives rows back so the
/// disc and the transport keep their place instead of running off the page.
#[test]
fn the_preview_gives_rows_back_on_the_shortest_window() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.selected = state.songs.first().map(|song| song.id.clone());
    state.lyric_index = Some(20);
    let mut r = rt_sized(state, PHONE_W, WINDOW_H_MIN);
    for _ in 0..3 {
        r.frame(1.0 / 60.0);
    }
    r.settle_all();

    let [_, record_y, _, record_h] = r.presented("song/record").unwrap().0;
    let [_, preview_y, _, preview_h] = r.presented("song/lyrics-preview").unwrap().0;
    let [_, controls_y, _, controls_h] = r.presented("song/controls").unwrap().0;
    assert!(record_h >= 100.0, "the disc keeps its room: {record_h} pt");
    assert!(
        preview_y >= record_y + record_h - 0.5,
        "the preview starts under the disc"
    );
    assert!(
        preview_y + preview_h <= controls_y + 0.5,
        "the preview stays above the transport"
    );
    assert!(
        controls_y + controls_h <= WINDOW_H_MIN + 0.5,
        "the transport stays in the window"
    );
    // A shorter run, still around the current line.
    assert!(
        r.find("song/preview/20").is_some(),
        "the current line shows"
    );
    assert!(
        r.find("song/preview/14").is_none(),
        "the full run did not fit"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn swiping_down_on_the_song_page_returns_to_the_list() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    let [x, y, w, h] = r.presented("song/record").unwrap().0;
    let px = x + w / 2.0;
    let py = y + h / 2.0;

    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px, py + 60.0, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px, py + 160.0, 0.04);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px, py + 160.0, 0.06);
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert!(
        r.find("screen/music").is_some(),
        "a downward swipe collapses the page"
    );
    assert!(r.find("screen/detail").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// A downward pull that starts with a little sideways lead (a thumb rolling into the drag)
/// still collapses the song page instead of being taken for a sideways pull.
#[test]
fn a_slightly_diagonal_downward_swipe_collapses_the_song_page() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    let [x, y, w, h] = r.presented("song/record").unwrap().0;
    let px = x + w / 2.0;
    let py = y + h / 2.0;

    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 10.0, py + 4.0, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 4.0, py + 50.0, 0.04);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 2.0, py + 130.0, 0.06);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px + 2.0, py + 130.0, 0.08);
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert!(
        r.find("screen/music").is_some(),
        "a slightly diagonal downward pull collapses the page"
    );
    assert!(r.find("screen/detail").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_lyrics_page_opens_centred_on_the_current_line() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.selected = state.songs.first().map(|song| song.id.clone());
    state.playing_id = state.selected.clone();
    state.duration_ms = 60_000;
    state.position_ms = 20_000;
    state.lyric_index = Some(20);
    let mut r = rt(state);

    tap(&mut r, "song/lyrics-preview");
    assert!(r.find("screen/lyrics").is_some());
    let [_, vy, _, vh] = r.presented("song/lyrics-body").unwrap().0;
    let [_, ly, _, lh] = r.presented("song/lyric/20").expect("line 20 is there").0;
    assert!(
        (ly + lh / 2.0 - (vy + vh / 2.0)).abs() < 10.0,
        "the current line should open in the middle: line {}, view {}",
        ly + lh / 2.0,
        vy + vh / 2.0
    );
    let _ = std::fs::remove_dir_all(dir);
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

#[test]
fn swiping_right_on_the_song_page_returns_to_the_list() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    assert!(r.find("screen/detail").is_some());

    let [x, y, w, h] = r.presented("song/record-area").unwrap().0;
    swipe_right(&mut r, (x + w / 2.0, y + h / 2.0));

    assert!(
        r.find("screen/music").is_some(),
        "a rightward swipe leaves the song page"
    );
    assert!(r.find("screen/detail").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn swiping_right_on_the_lyrics_page_returns_to_the_song_page() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.selected = state.songs.first().map(|song| song.id.clone());
    let mut r = rt(state);
    tap(&mut r, "song/lyrics-preview");
    assert!(r.find("screen/lyrics").is_some());

    // The pull starts on a lyric line, the page's densest target: the page's own vertical
    // pan must give way to the sideways travel.
    let [lx, ly, _, lh] = r.presented("song/lyric/1").unwrap().0;
    swipe_right(&mut r, (lx + 30.0, ly + lh / 2.0));

    assert!(
        r.find("screen/detail").is_some(),
        "a rightward swipe closes the lyrics page"
    );
    assert!(r.find("screen/lyrics").is_none());
    let _ = std::fs::remove_dir_all(dir);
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

#[test]
fn swiping_left_on_the_song_page_opens_the_lyrics_page() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    assert!(r.find("screen/detail").is_some());

    let [x, y, w, h] = r.presented("song/record-area").unwrap().0;
    swipe_left(&mut r, (x + w / 2.0, y + h / 2.0));

    assert!(
        r.find("screen/lyrics").is_some(),
        "a right-to-left swipe opens the lyrics page"
    );
    assert!(r.find("screen/detail").is_none());
    tap(&mut r, "lyrics/back");
    assert!(
        r.find("screen/detail").is_some(),
        "the lyrics back arrow returns to the song page"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn swiping_left_from_a_control_on_the_song_page_opens_the_lyrics_page() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(state);
    tap(&mut r, "song/aurora");

    let [x, y, w, h] = r.presented("song/play").unwrap().0;
    swipe_left(&mut r, (x + w / 2.0, y + h / 2.0));

    assert!(
        r.find("screen/lyrics").is_some(),
        "a right-to-left swipe that starts on a control opens the lyrics page"
    );
    assert!(
        !r.state.playing,
        "the drag opened the lyrics instead of pressing the control"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_short_left_pull_does_not_open_the_lyrics_page() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(state);
    tap(&mut r, "song/aurora");

    let [x, y, w, h] = r.presented("song/record").unwrap().0;
    let (px, py) = (x + w / 2.0, y + h / 2.0);
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px - 40.0, py, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px - 40.0, py, 0.04);
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert!(
        r.find("screen/detail").is_some(),
        "a pull short of the swipe threshold keeps the song page"
    );
    assert!(r.find("screen/lyrics").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dragging_left_on_the_progress_bar_seeks_without_opening_lyrics() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(playable(state));
    let [x, y, w, h] = r.presented("song/progress").unwrap().0;
    let mid = y + h / 2.0;

    r.pointer_move(x + w * 0.8, mid);
    r.pointer_down(x + w * 0.8, mid);
    r.frame(1.0 / 60.0);
    r.pointer_move(x + w * 0.4, mid);
    r.frame(1.0 / 60.0);
    r.pointer_up(x + w * 0.4, mid);
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert!(
        r.find("screen/detail").is_some(),
        "the progress bar keeps a drag that starts on it"
    );
    assert!(r.find("screen/lyrics").is_none());
    assert!(
        r.state.position_ms < 30_000,
        "the leftward drag seeks to the finger (position {} ms)",
        r.state.position_ms
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn swiping_left_on_the_lyrics_page_returns_to_the_song_page() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.selected = state.songs.first().map(|song| song.id.clone());
    let mut r = rt(state);
    tap(&mut r, "song/lyrics-preview");
    assert!(r.find("screen/lyrics").is_some());

    let [lx, ly, _, lh] = r.presented("song/lyric/1").unwrap().0;
    swipe_left(&mut r, (lx + 240.0, ly + lh / 2.0));

    assert!(
        r.find("screen/detail").is_some(),
        "a right-to-left swipe closes the lyrics page"
    );
    assert!(r.find("screen/lyrics").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dragging_right_with_the_mouse_closes_the_lyrics_page() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.selected = state.songs.first().map(|song| song.id.clone());
    let mut r = rt(state);
    tap(&mut r, "song/lyrics-preview");

    let [lx, ly, _, lh] = r.presented("song/lyric/2").unwrap().0;
    let (px, py) = (lx + 30.0, ly + lh / 2.0);
    r.pointer_move(px, py);
    r.pointer_down(px, py);
    r.frame(1.0 / 60.0);
    r.pointer_move(px + 150.0, py);
    r.frame(1.0 / 60.0);
    r.pointer_up(px + 150.0, py);
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert!(
        r.find("screen/detail").is_some(),
        "a mouse drag right closes the lyrics page"
    );
    assert!(r.find("screen/lyrics").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_short_sideways_pull_does_not_leave_the_song_page() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");

    let [x, y, w, h] = r.presented("song/record").unwrap().0;
    let (px, py) = (x + w / 2.0, y + h / 2.0);
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 40.0, py, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px + 40.0, py, 0.04);
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert!(
        r.find("screen/detail").is_some(),
        "a pull short of the swipe threshold keeps the page"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dragging_down_with_the_mouse_collapses_the_song_page() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    let [x, y, w, h] = r.presented("song/record-area").unwrap().0;
    let px = x + w / 2.0;
    let py = y + h / 2.0;

    r.pointer_move(px, py);
    r.pointer_down(px, py);
    r.frame(1.0 / 60.0);
    r.pointer_move(px, py + 50.0);
    r.frame(1.0 / 60.0);
    r.pointer_move(px, py + 140.0);
    r.frame(1.0 / 60.0);
    r.pointer_up(px, py + 140.0);
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert!(
        r.find("screen/music").is_some(),
        "a drag down collapses the page"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn repeat_mode_cycles_from_the_transport_and_persists() {
    use model::settings::RepeatMode;

    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    assert_eq!(r.state.settings.repeat, RepeatMode::All);
    assert!(r.find("song/repeat").is_some());

    tap(&mut r, "song/repeat");
    assert_eq!(r.state.settings.repeat, RepeatMode::One);
    let saved: model::settings::Settings =
        serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved.repeat, RepeatMode::One);

    tap(&mut r, "song/repeat");
    assert_eq!(r.state.settings.repeat, RepeatMode::Off);
    tap(&mut r, "song/repeat");
    assert_eq!(r.state.settings.repeat, RepeatMode::All);
    let _ = std::fs::remove_dir_all(dir);
}

/// iOS parks the player when another app takes the audio session; when the reader comes back,
/// the transport must show the play button rather than the pause it left behind.
#[test]
fn a_system_interruption_reaches_the_transport_as_paused() {
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    r.state.player.as_ref().expect("a player").play();
    r.state.playing = true;
    r.frame(1.0 / 60.0);
    let label = |r: &Runtime<State>| {
        r.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("song/play"))
            .and_then(|e| e.label)
    };
    assert_eq!(label(&r).as_deref(), Some("暂停"));

    // The audio sink parked the output (the app never called pause); the next poll adopts the
    // player's state, so the button flips to play.
    r.state.player.as_ref().expect("a player").pause();
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(!r.state.playing);
    assert_eq!(label(&r).as_deref(), Some("播放"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Progress and lyrics only change what is drawn on the playback pages. With the list up and
/// a song running, poll asks for no periodic wake: audio events and timers wake the app.
#[test]
fn playback_on_the_list_does_not_poll_while_the_audio_runs() {
    let (state, dir) = fixture();
    let mut state = playable(state);
    state.screen = Screen::Music;
    let player = state.player.clone().expect("a player");
    player.play();
    state.playing = true;
    let mut r = rt(state);
    r.frame(1.0 / 60.0);
    assert_eq!(
        r.next_wake(),
        None,
        "a playing list waits for audio events instead of polling"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Lock-screen and headset commands route into the same transport methods the UI uses.
#[test]
fn a_remote_pause_reaches_the_transport() {
    let (state, dir) = fixture();
    let mut state = playable(state);
    let player = state.player.clone().expect("a player");
    player.play();
    state.playing = true;
    let mut tx = rune::Tx::default();
    state.handle_remote_command(crate::now_playing::RemoteCommand::Pause, &mut tx);
    assert!(!state.playing, "the remote pause reached the transport");
    assert!(!player.is_playing(), "the remote pause reached the player");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sleep_timer_sheet_arms_and_the_pill_counts_down() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    assert!(!r.state.sleep.active());

    tap(&mut r, "song/sleep");
    assert!(r.find("sheet").is_some());
    assert!(r.find("sleep/off").is_some());
    assert!(r.find("sleep/15").is_some());
    assert!(r.find("sleep/90").is_some());

    tap(&mut r, "sleep/15");
    assert!(r.find("sheet").is_none());
    assert_eq!(r.state.sleep.minutes, Some(15));
    let [_, _, w, _] = r.presented("song/sleep").unwrap().0;
    assert!(w > 38.0, "the armed pill widens to show the time ({w} pt)");

    // A second later the state has refreshed the remaining time; the pill is still there.
    r.state.poll(61.0, &mut rune::Tx::default());
    assert!(
        r.state.sleep.remaining_ms < 15 * 60_000 && r.state.sleep.remaining_ms > 13 * 60_000,
        "the countdown refreshes: {} ms left",
        r.state.sleep.remaining_ms
    );
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(r.find("song/sleep").is_some());

    // Past the deadline the timer clears itself and playback stays paused.
    r.state.poll(20.0 * 60.0, &mut rune::Tx::default());
    assert!(!r.state.sleep.active());
    assert!(!r.state.playing);
    assert_eq!(r.state.sleep.remaining_ms, 0);

    tap(&mut r, "song/sleep");
    tap(&mut r, "sleep/30");
    assert_eq!(r.state.sleep.minutes, Some(30));
    tap(&mut r, "song/sleep");
    tap(&mut r, "sleep/off");
    assert!(!r.state.sleep.active());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sleep_sheet_fits_the_shortest_window() {
    let (state, dir) = fixture();
    // 480 pt is the shortest the desktop window can be dragged; the six options plus the
    // title and message still have to fit without clipping.
    let mut r = rt_sized(state, PHONE_W, WINDOW_H_MIN);
    tap(&mut r, "song/aurora");
    tap(&mut r, "song/sleep");
    let [_, y, _, h] = r.presented("sheet/panel").unwrap().0;
    assert!(y >= 0.0, "sheet starts at {y} pt");
    assert!(
        y + h <= WINDOW_H_MIN + 0.5,
        "sheet ends at {} pt in a {WINDOW_H_MIN} pt window",
        y + h
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn search_filters_and_clears() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "music/search");
    r.paste("harbor");
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert!(r.find("song/harbor").is_some());
    assert!(r.find("song/aurora").is_none());

    tap(&mut r, "music/search-clear");
    assert!(r.find("song/aurora").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// The box lives in the music bar: opening it clears the bar of the add button, leaving only
/// the box and the search button, and closing it puts the add button back.
#[test]
fn search_takes_over_the_music_bar() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    assert!(r.find("music/add").is_some());
    assert!(r.find("music/search-input").is_none());

    tap(&mut r, "music/search");
    // The box slides in from the search button: land the entrance before reading its place.
    r.settle_all();
    r.frame(1.0 / 60.0);
    assert!(
        r.find("music/add").is_none(),
        "the bar keeps only the box and its search button"
    );
    assert!(
        r.find("music/search-row").is_none(),
        "the box is in the bar, not in a block below it"
    );
    let [bx, by, bw, bh] = r.presented("music/search-box").unwrap().0;
    let [sx, sy, _, sh] = r.presented("music/search").unwrap().0;
    assert!(
        (by + bh / 2.0 - (sy + sh / 2.0)).abs() < 0.5,
        "the box and the button share one row"
    );
    assert!(
        (sx - (bx + bw + crate::theme::metrics::GAP)).abs() < 0.5,
        "the box ends one gap left of the button: box {bx}..{}, button {sx}",
        bx + bw
    );

    tap(&mut r, "music/search");
    assert!(r.find("music/search-input").is_none());
    assert!(
        r.find("music/add").is_some(),
        "closing the box brings the add button back"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The box enters from the search button's side and travels right to left into its row.
#[test]
fn the_search_box_slides_in_from_the_search_button() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    let [sx, sy, sw, sh] = r.presented("music/search").unwrap().0;
    let (px, py) = (sx + sw / 2.0, sy + sh / 2.0);
    r.pointer_down(px, py);
    r.pointer_up(px, py);
    r.frame(1.0 / 60.0);

    let [entering, ..] = r.presented("music/search-box").expect("the box is open").0;
    r.settle_all();
    r.frame(1.0 / 60.0);
    let [settled, _, settled_w, _] = r.presented("music/search-box").unwrap().0;
    assert!(
        entering > settled + 8.0,
        "the box enters from the right: {entering} then {settled}"
    );
    assert!(
        (sx - (settled + settled_w + crate::theme::metrics::GAP)).abs() < 0.5,
        "and lands one gap left of the button"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A right-to-left pull across the bar slides the box out, so the 34 pt button is not the only
/// way in; a pull down the bar is not a search gesture.
#[test]
fn swiping_left_across_the_music_bar_opens_the_search_box() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    let [x, y, w, h] = r.presented("music/add").unwrap().0;
    let (px, py) = (x + w / 2.0, y + h / 2.0);

    // Down the bar first: that opens nothing.
    r.pointer_move(px, py);
    r.pointer_down(px, py);
    r.frame(1.0 / 60.0);
    r.pointer_move(px, py + 80.0);
    r.frame(1.0 / 60.0);
    r.pointer_up(px, py + 80.0);
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(!r.state.search_open, "a downward pull is not a search");
    assert!(r.find("music/add").is_some());

    // Then right to left across it.
    r.pointer_move(px, py);
    r.pointer_down(px, py);
    r.frame(1.0 / 60.0);
    r.pointer_move(px - 50.0, py + 1.0);
    r.frame(1.0 / 60.0);
    r.pointer_move(px - 130.0, py + 1.0);
    r.frame(1.0 / 60.0);
    r.pointer_up(px - 130.0, py + 1.0);
    r.frame(1.0 / 60.0);
    let [entering, ..] = r
        .presented("music/search-box")
        .expect("the swipe opens the box")
        .0;
    r.settle_all();
    r.frame(1.0 / 60.0);
    let [settled, ..] = r.presented("music/search-box").unwrap().0;
    assert!(r.state.search_open, "a left swipe opens the box");
    assert!(
        entering > settled + 8.0,
        "and the box slides in from the button: {entering} then {settled}"
    );
    assert!(r.find("music/search-input").is_some());
    assert!(r.find("music/add").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bottom_navigation_switches_pages() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "nav/settings");
    assert!(r.find("screen/settings").is_some());
    assert!(r.find("settings/account").is_some());
    assert!(r.find("settings/save").is_some());

    tap(&mut r, "nav/music");
    assert!(r.find("screen/music").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn settings_refreshes_the_library_without_a_manual_sync_button() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Settings;
    let r = rt(state);
    assert!(r.find("settings/status").is_some());
    assert!(
        r.find("settings/sync").is_none(),
        "the library refreshes on launch; settings must not ask for a manual sync"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A connected library whose round came back with an error, the notice armed at `clock` the way
/// poll arms it when the result lands.
fn failed_round(state: State, clock: f64) -> State {
    let mut state = state;
    state.settings.account = "abc123".into();
    state.settings.access_key = "access".into();
    state.settings.secret_key = "secret".into();
    state.conn = model::ConnState::Error("网络连接失败".to_string());
    state.notice("网络连接失败".to_string(), clock);
    state
}

/// A failed round is a notice, not a state: it holds while it is read, then fades out and closes
/// its slot so the rows take the room back, without a refresh having run.
#[test]
fn a_failed_rounds_banner_clears_itself() {
    let (state, dir) = fixture();
    let mut r = rt(failed_round(state, 100.0));

    let pushed = r
        .presented("song/aurora")
        .expect("the list is drawn under the banner")
        .0[1];
    r.frame(108.9);
    assert!(
        r.find("music/sync-error").is_some(),
        "the notice holds while it is read"
    );
    assert!(r.state.sync_message.is_some());
    assert_eq!(
        r.presented("song/aurora").unwrap().0[1],
        pushed,
        "nothing moves while the banner is up"
    );

    // The countdown ends: the model drops the notice at once, and the page lets it leave on a
    // fade while its slot closes, so the rows travel up instead of jumping.
    r.frame(0.13);
    assert!(
        r.state.sync_message.is_none(),
        "the banner must clear itself"
    );
    assert_eq!(r.state.sync_message_until, 0.0);
    let (_, fading) = r
        .presented("music/sync-error")
        .expect("it leaves on a fade, not a cut");
    assert!(fading > 0.0 && fading < 1.0, "part-way out: {fading}");
    let leaving = r.presented("song/aurora").unwrap().0[1];
    assert!(leaving < pushed, "the rows follow it up");

    // A spring's worth of frames later it is gone and the slot has closed under the rows.
    r.frame(0.4);
    assert!(r.find("music/sync-error").is_none(), "then it is gone");
    let settled = r.presented("song/aurora").unwrap().0[1];
    assert!(settled < leaving, "the slot closes all the way");
    assert!(settled < pushed, "and the rows have their room back");
    // The failure itself is not forgotten: the settings card still reports it in red.
    assert!(matches!(
        &r.state.conn,
        model::ConnState::Error(message) if message == "网络连接失败"
    ));
    let _ = std::fs::remove_dir_all(dir);
}

/// A tap on the notice closes it without waiting out the rest of the countdown.
#[test]
fn tapping_the_failed_rounds_banner_closes_it() {
    let (state, dir) = fixture();
    let mut r = rt(failed_round(state, 100.0));
    let pushed = r.presented("song/aurora").unwrap().0[1];

    tap(&mut r, "music/sync-error");
    assert!(
        r.state.sync_message.is_none(),
        "a tap closes the notice at once"
    );
    r.frame(0.4);
    assert!(r.find("music/sync-error").is_none());
    assert!(
        r.presented("song/aurora").unwrap().0[1] < pushed,
        "the rows take the room back"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_connected_cloud_hides_the_form_behind_one_delete_button() {
    // The store is process-wide, as the platform's is; this test owns it while it runs.
    let _vault = crate::vault::lock();
    crate::vault::forget();
    crate::vault::save(&crate::vault::Credential {
        access_key: "access".into(),
        secret_key: "secret".into(),
    })
    .unwrap();
    let (mut state, dir) = fixture();
    state.settings.account = "abc123".into();
    state.settings.access_key = "access".into();
    state.settings.secret_key = "secret".into();
    state.form = model::SettingsForm::from_settings(&state.settings);
    state.conn = model::ConnState::Ready {
        created_bucket: false,
        created_library: false,
    };
    state.screen = Screen::Settings;
    let mut r = rt(state);

    // Configured: the fields are gone and the page keeps only the status and its arrow out.
    assert!(
        r.find("settings/account").is_none(),
        "the form stays folded"
    );
    assert!(r.find("settings/access").is_none());
    assert!(r.find("settings/save").is_none());
    let [card_x, _, card_w, _] = r.presented("settings/status").unwrap().0;
    let [btn_x, _, _, _] = r
        .presented("settings/remove-creds")
        .expect("a delete button beside the state")
        .0;
    assert!(
        btn_x > card_x + card_w * 0.5,
        "the delete button is on the right of the status card"
    );

    // One tap asks, the second drops the credential and the form comes back.
    tap(&mut r, "settings/remove-creds");
    assert!(r.find("creds/confirm").is_some());
    tap(&mut r, "creds/confirm");
    assert!(matches!(r.state.conn, model::ConnState::Unset));
    assert!(r.find("settings/account").is_some(), "the form returns");
    assert!(r.find("settings/remove-creds").is_none());
    let saved: model::settings::Settings =
        serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap();
    assert!(saved.account.is_empty() && saved.secret_key.is_empty());
    // The pair is gone from the vault too, not just from the page: a record the store still
    // held would come back on the next launch.
    assert_eq!(crate::vault::load().unwrap(), None);
    let _ = std::fs::remove_dir_all(dir);
}

/// The vault is the only place the pair is kept, so the page waits for its answer instead of
/// drawing a form a saved credential makes unnecessary.
#[test]
fn the_settings_page_waits_for_the_saved_credential() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Settings;
    state.settings.account = "abc123".into();
    state.conn = model::ConnState::Checking;
    state.credential_pending = true;
    let r = rt(state);

    assert!(
        r.find("settings/status").is_some(),
        "the state is what the page shows while the store is read"
    );
    assert!(
        r.find("settings/access").is_none(),
        "no form while the pair may still arrive"
    );
    assert!(r.find("settings/save").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// A settings file an older build wrote carries the R2 pair in the clear. The first launch
/// moves it into the vault, rewrites the file without it and connects as before.
#[test]
fn a_plaintext_credential_moves_into_the_vault_on_the_first_launch() {
    let _vault = crate::vault::lock();
    crate::vault::forget();
    let (_, dir) = fixture();
    let settings_path = dir.join("settings.json");
    std::fs::write(
        &settings_path,
        r#"{"account":"abc123","bucket":"rune-music","access_key":"access","secret_key":"secret"}"#,
    )
    .unwrap();

    let mut state = State::with_disk_at(
        settings_path.clone(),
        dir.join("library.json"),
        dir.join("cache"),
    );
    assert!(state.credential_pending, "the launch asks the store first");
    assert!(matches!(state.conn, model::ConnState::Checking));
    // Hold the cloud round so the frames below read the move, not a network attempt.
    state.sync = model::SyncState::Syncing;
    state.screen = Screen::Settings;
    let mut r = rt(state);

    // The store runs off the frame's thread; the answer lands through the app's poll.
    for _ in 0..200 {
        if !r.state.credential_pending {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
        r.frame(1.0 / 60.0);
    }
    assert!(!r.state.credential_pending, "the store answered");
    assert_eq!(
        crate::vault::load().unwrap(),
        Some(crate::vault::Credential {
            access_key: "access".into(),
            secret_key: "secret".into(),
        })
    );
    assert!(r.state.settings.is_configured());
    assert!(matches!(r.state.conn, model::ConnState::Configured));

    // The file keeps the account and drops the pair.
    let saved = std::fs::read_to_string(&settings_path).unwrap();
    assert!(saved.contains("abc123"), "the account stays: {saved}");
    assert!(
        !saved.contains("secret_key") && !saved.contains("access_key"),
        "the plaintext pair left the file: {saved}"
    );
    // And the page is the one a saved credential draws: the state card, no form.
    assert!(r.find("settings/access").is_none());
    assert!(r.find("settings/status").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// Saving the form puts the pair in the vault and only the non-secret half in the file.
#[test]
fn saving_the_form_keeps_the_pair_in_the_vault() {
    let _vault = crate::vault::lock();
    crate::vault::forget();
    let (mut state, dir) = fixture();
    state.screen = Screen::Settings;
    state.form.account = rune::TextEdit::new("abc123");
    state.form.access = rune::TextEdit::new("access");
    state.form.secret = rune::TextEdit::new("secret");
    // A tall enough window to hold the whole settings page, so the save button is on screen.
    let mut r = rt_sized(state, PHONE_W, 2_400.0);

    tap(&mut r, "settings/save");
    assert!(
        !matches!(r.state.conn, model::ConnState::Unset),
        "the tap must reach Save and connect"
    );

    assert_eq!(
        crate::vault::load().unwrap(),
        Some(crate::vault::Credential {
            access_key: "access".into(),
            secret_key: "secret".into(),
        })
    );
    assert!(r.state.settings.is_configured());
    let file = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    assert!(
        !file.contains("access_key") && !file.contains("secret_key"),
        "the secret never reaches the file: {file}"
    );
    assert!(file.contains("abc123"), "the account is kept: {file}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn add_page_opens_with_a_file_picker() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "music/add");
    assert!(r.find("screen/add").is_some());
    assert!(r.find("add/pick-audio").is_some());
    assert!(r.find("add/pick-cover").is_some());
    assert!(r.find("add/pick-lyrics").is_some());
    assert!(r.find("add/title").is_some());
    assert!(r.find("add/upload").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn delete_asks_for_confirmation_and_cancel_keeps_the_song() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    tap(&mut r, "song/delete");
    assert!(r.find("sheet").is_some());
    assert!(r.find("delete/confirm").is_some());
    tap(&mut r, "delete/cancel");
    assert!(r.find("sheet").is_none());
    assert!(r.find("screen/detail").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bottom_navigation_reaches_the_phone_edge() {
    let (state, dir) = fixture();
    let r = rt(state);
    let [_, y, w, h] = r.presented("bottom-nav").unwrap().0;
    assert_eq!(w, PHONE_W);
    assert!(y + h <= PHONE_H + TITLEBAR_H + 0.5, "nav is clipped");
    assert!(y > 0.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn navigation_tabs_are_icon_only_and_fill_the_bar() {
    let (state, dir) = fixture();
    let r = rt(state);
    let [_, _, _, nav_h] = r.presented("bottom-nav").unwrap().0;
    let [mx, _, mw, mh] = r.presented("nav/music").unwrap().0;
    let [sx, _, sw, sh] = r.presented("nav/settings").unwrap().0;
    assert!(
        (mh - nav_h).abs() < 0.5,
        "music tab is {mh} pt in a {nav_h} pt bar"
    );
    assert!(
        (sh - nav_h).abs() < 0.5,
        "settings tab is {sh} pt in a {nav_h} pt bar"
    );
    assert!((mw - sw).abs() < 0.5, "tabs do not split the bar");
    assert!(sx >= mx + mw, "settings tab overlaps the music tab");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn interface_layout_changes_row_and_navigation_geometry() {
    let (mut state, dir) = fixture();
    state.set_row_h(96);
    state.set_nav_h(80);
    state.set_nav_content_y(8);
    state.set_top_pad(24);
    let mut r = rt(state);

    // Headless runs have no desktop titlebar, so the extra top gap is the whole offset.
    let [_, header_y, _, _] = r.presented("music/header").unwrap().0;
    assert!(
        (header_y - 24.0).abs() < 0.5,
        "header starts at {header_y} pt"
    );
    let [_, nav_y, _, nav_h] = r.presented("bottom-nav").unwrap().0;
    assert!((nav_h - 80.0).abs() < 0.5, "nav is {nav_h} pt");
    assert!(
        (nav_y + nav_h - (PHONE_H + TITLEBAR_H)).abs() < 0.5,
        "top spacing must not lift the nav off the window edge"
    );
    let [_, bar_y, _, _] = r.presented("bottom-nav").unwrap().0;
    let [_, item_y, _, _] = r.presented("nav/music").unwrap().0;
    assert!(
        (item_y - bar_y - 8.0).abs() < 0.5,
        "nav content sits at {} in a bar at {bar_y}",
        item_y - bar_y
    );
    tap(&mut r, "nav/music");
    let [_, _, _, row_h] = r.presented("song/aurora").unwrap().0;
    assert!(row_h >= 96.0, "row is {row_h} pt");

    let saved: model::settings::Settings =
        serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved.row_h, 96);
    assert_eq!(saved.nav_h, 80);
    assert_eq!(saved.nav_content_y, 8);
    assert_eq!(saved.top_pad, Some(24));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn interface_controls_step_and_persist_the_layout() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Settings;
    let mut r = rt(state);
    assert!(r.find("settings/appearance").is_some());
    assert!(r.find("settings/top-pad/slider").is_some());
    assert!(r.find("settings/row-h/slider").is_some());
    assert!(r.find("settings/nav-content-y/slider").is_some());

    tap(&mut r, "settings/row-h/plus");
    assert_eq!(r.state.settings.row_h, model::settings::DEFAULT_ROW_H + 1);
    let saved: model::settings::Settings =
        serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved.row_h, model::settings::DEFAULT_ROW_H + 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// On a phone a vertical swipe that starts on an interface slider belongs to the page's
/// scroll: the slider must neither take the gesture nor flash, save or keep a value.
#[test]
fn vertical_scroll_from_an_interface_slider_scrolls_without_touching_the_setting() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Settings;
    state.mobile = true;
    state.phone_layout = true;
    let row_h = state.settings.row_h;
    let nav_h = state.settings.nav_h;
    let mut r = rt(state);

    let [x, y, w, h] = r
        .presented("settings/row-h/slider")
        .expect("the row-height slider")
        .0;
    let before = r.presented("settings/row-h").expect("the row-height row").0[1];
    let px = x + w * 0.8;
    let py = y + h * 0.5;

    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    assert_eq!(
        r.state.settings.row_h, row_h,
        "touching the slider on the way into a scroll must not change it"
    );
    r.touch(1, rune::TouchPhase::Moved, px + 1.0, py - 40.0, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 1.0, py - 100.0, 0.04);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px + 1.0, py - 100.0, 0.06);
    for _ in 0..6 {
        r.frame(1.0 / 60.0);
    }

    assert_eq!(
        r.state.settings.row_h, row_h,
        "vertical scroll must leave row height alone"
    );
    assert_eq!(
        r.state.settings.nav_h, nav_h,
        "vertical scroll must leave bar height alone"
    );
    assert!(
        r.state.settings.top_pad.is_none(),
        "scrolling over a slider must not store the top distance"
    );
    let after = r.presented("settings/row-h").expect("the row-height row").0[1];
    assert!(
        after < before - 20.0,
        "vertical swipe over a slider must scroll the settings page ({before} -> {after})"
    );
    if let Ok(bytes) = std::fs::read(dir.join("settings.json")) {
        let saved: model::settings::Settings = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            saved.row_h, row_h,
            "the scroll must not persist a slider change"
        );
    }

    // A sideways drag on the same slider still changes the setting.
    let [x, y, w, h] = r
        .presented("settings/row-h/slider")
        .expect("the row-height slider")
        .0;
    let hx = x + w * 0.85;
    let hy = y + h * 0.5;
    r.touch(2, rune::TouchPhase::Started, hx, hy, 0.2);
    r.frame(1.0 / 60.0);
    r.touch(2, rune::TouchPhase::Moved, hx - w * 0.55, hy + 1.0, 0.22);
    r.frame(1.0 / 60.0);
    r.touch(2, rune::TouchPhase::Ended, hx - w * 0.55, hy + 1.0, 0.24);
    for _ in 0..4 {
        r.frame(1.0 / 60.0);
    }
    assert_ne!(
        r.state.settings.row_h, row_h,
        "a horizontal drag on the slider still adjusts the setting"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn language_choice_switches_and_persists() {
    let (mut state, dir) = fixture();
    // "Follow system" is the stored empty tag; the explicit choices map to the control.
    assert_eq!(state.locale_choice(), 0);
    assert_eq!(state.settings.language, "");

    state.set_locale_choice(2);
    assert_eq!(state.locale_choice(), 2);
    assert_eq!(state.settings.language, "zh-CN");
    assert_eq!(crate::i18n::locale(), 1);
    let saved: model::settings::Settings =
        serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved.language, "zh-CN");

    state.set_locale_choice(1);
    assert_eq!(state.settings.language, "en");
    assert_eq!(state.locale_choice(), 1);

    state.set_locale_choice(0);
    assert_eq!(state.settings.language, "");
    crate::i18n::set_locale(1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn appearance_choice_overrides_the_system_theme() {
    use model::settings::Appearance;

    let (mut state, dir) = fixture();
    state.set_appearance(Appearance::Dark.index());
    assert!(state.is_dark(false));
    state.set_appearance(Appearance::Light.index());
    assert!(!state.is_dark(true));
    state.set_row_h(80);
    state.set_nav_h(70);
    state.set_top_pad(12);
    state.settings.repeat = model::settings::RepeatMode::One;

    // Removing the R2 credential must not reset the interface or the playback mode.
    let mut rt_state = rt(state);
    rt_state.state.clear_credentials(&mut rune::Tx::default());
    assert_eq!(rt_state.state.settings.appearance, Appearance::Light);
    assert_eq!(rt_state.state.settings.row_h, 80);
    assert_eq!(rt_state.state.settings.nav_h, 70);
    assert_eq!(rt_state.state.settings.top_pad, Some(12));
    assert_eq!(
        rt_state.state.settings.repeat,
        model::settings::RepeatMode::One
    );

    let saved: model::settings::Settings =
        serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved.appearance, Appearance::Light);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn interface_defaults_follow_the_form_factor() {
    let (mut state, dir) = fixture();
    // A desktop window is a PC: nothing above the page, 65 pt bottom bar.
    assert_eq!(state.top_pad(), 0);
    assert_eq!(state.settings.nav_h, model::settings::DEFAULT_NAV_H);
    assert_eq!(model::settings::DEFAULT_NAV_H, 65);

    // A phone starts with 20 pt above the page.
    assert!(state.update_phone_layout(true));
    assert_eq!(state.top_pad(), 20);

    // A tablet keeps the desktop's zero.
    assert!(state.update_phone_layout(false));
    assert_eq!(state.top_pad(), 0);

    // Once the slider is touched, its value wins on every form factor.
    state.set_top_pad(12);
    state.update_phone_layout(true);
    assert_eq!(state.top_pad(), 12);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ios_phones_start_with_the_fifty_point_top_default() {
    use model::settings::default_top_pad;
    assert_eq!(default_top_pad(true, true), 50);
    assert_eq!(default_top_pad(true, false), 20);
    assert_eq!(default_top_pad(false, true), 0);
    assert_eq!(default_top_pad(false, false), 0);
}

#[test]
fn a_phone_starts_with_the_twenty_point_top_default() {
    let (mut state, dir) = fixture();
    state.mobile = true;
    state.phone_layout = true;
    let r = rt(state);
    let [_, y, _, _] = r.presented("music/header").unwrap().0;
    assert!((y - 20.0).abs() < 0.5, "phone header starts at {y} pt");
    let _ = std::fs::remove_dir_all(dir);
}

/// On a phone the list keeps its top bar and page-coloured block fixed under the status
/// band: the body starts below it and scrolling never carries rows into the top band.
#[test]
fn phone_music_list_keeps_its_top_bar_fixed() {
    let (mut state, dir, _playing) = crowded_playing();
    state.mobile = true;
    state.phone_layout = true;
    let mut r = rt(state);
    let top = r.state.top_pad() as f32;
    assert!(top > 0.0, "a phone has a top distance");
    let [_, bar_y, _, bar_h] = r.presented("music/header").unwrap().0;
    assert!((bar_y - top).abs() < 0.5, "the bar starts at {bar_y} pt");
    let [_, body_y, _, _] = r.presented("body").unwrap().0;
    assert!(
        (body_y - (bar_y + bar_h)).abs() < 0.5,
        "the body starts under the fixed bar ({body_y} pt)"
    );
    let rest = r.presented("song/track-00").unwrap().0[1];

    r.update(|_, tx| tx.scroll_to_instant("body", 0.0, 160.0));
    r.frame(1.0 / 60.0);
    r.settle_all();
    let [_, now_bar_y, _, now_bar_h] = r.presented("music/header").unwrap().0;
    assert!(
        (now_bar_y - bar_y).abs() < 0.5 && (now_bar_h - bar_h).abs() < 0.5,
        "the top bar and its block stay fixed ({now_bar_y}, {now_bar_h} pt)"
    );
    let [_, now_body_y, _, _] = r.presented("body").unwrap().0;
    assert!(
        (now_body_y - body_y).abs() < 0.5,
        "the body stays under the fixed bar ({now_body_y} pt)"
    );
    let scrolled = r.presented("song/track-00").unwrap().0[1];
    assert!(
        (rest - scrolled - 160.0).abs() < 1.0,
        "the list itself scrolls ({rest} -> {scrolled})"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Settings has no fixed bar, so on a phone the top distance is not a solid band above the
/// viewport: the first card scrolls through it under a transparent top and fades at the edge.
#[test]
fn phone_settings_scrolls_through_the_transparent_top_band() {
    let (mut state, dir) = fixture();
    state.mobile = true;
    state.phone_layout = true;
    state.screen = Screen::Settings;
    let mut r = rt(state);
    let top = r.state.top_pad() as f32;
    assert!(top > 0.0, "a phone has a top distance");
    let [_, body_y, _, _] = r.presented("body").unwrap().0;
    assert!(
        body_y.abs() < 0.5,
        "the settings viewport reaches the window top ({body_y} pt)"
    );
    let rest = r.presented("settings/language").unwrap().0[1];
    r.update(|_, tx| tx.scroll_to_instant("body", 0.0, rest + 40.0));
    r.frame(1.0 / 60.0);
    r.settle_all();
    let scrolled = r.presented("settings/language").unwrap().0[1];
    assert!(
        scrolled < top,
        "the first card slides under the top band ({scrolled} vs {top})"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn keyboard_shortcuts_open_search_and_go_back() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    r.key(rune::KeyEvent {
        key: rune::Key::Text("/".into()),
        mods: Default::default(),
    });
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(r.find("music/search-input").is_some());
    r.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(r.find("music/search-input").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn progress_bar_scrubs_from_the_first_point_to_the_last() {
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    r.state.player.as_ref().expect("a player").play();
    r.state.playing = true;
    r.frame(1.0 / 60.0);

    let [x, y, w, h] = r.presented("song/progress").expect("a progress track").0;
    let mid = y + h / 2.0;
    r.state.position_ms = 0;
    r.frame(1.0 / 60.0);
    let [thumb_x, _, thumb_w, _] = r.presented("song/progress-thumb").expect("a scrub thumb").0;
    assert!(
        thumb_x >= x - 5.5 && thumb_x + thumb_w <= x + w + 5.5,
        "the thumb stays on the bar at 0: thumb {thumb_x}..{} vs bar {x}..{}",
        thumb_x + thumb_w,
        x + w
    );
    r.pointer_move(x + 2.0, mid);
    r.pointer_down(x + 2.0, mid);
    r.frame(1.0 / 60.0);
    assert!(
        r.state.position_ms < 1_000,
        "a press near the start lands at {} ms",
        r.state.position_ms
    );

    r.pointer_move(x + w - 1.0, mid);
    r.frame(1.0 / 60.0);
    r.pointer_up(x + w - 1.0, mid);
    r.frame(1.0 / 60.0);
    assert!(
        r.state.position_ms >= 59_000,
        "dragging to the right edge lands at {} ms of {}",
        r.state.position_ms,
        r.state.duration_ms
    );

    // The played position stays at the dragged point (the old poll read stream time and
    // snapped it back to the start).
    for _ in 0..10 {
        r.frame(1.0 / 60.0);
    }
    assert!(
        r.state.position_ms >= 59_000,
        "playback continues from the dragged point, not {} ms",
        r.state.position_ms
    );
    let _ = std::fs::remove_dir_all(dir);
}
/// The speaker beside the transport opens the level card instead of moving the transport: the
/// card floats over the page, its bar sets `settings.volume`, and the file is written once,
/// when the finger lifts, so the level survives a relaunch.
#[test]
fn the_speaker_opens_a_level_card_that_sets_and_saves_the_volume() {
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    assert!(r.find("volume/card").is_none(), "the card starts closed");

    tap(&mut r, "song/volume");
    assert!(
        r.find("volume/card").is_some(),
        "the speaker opens the card"
    );

    // The card is a floating layer above the transport: it never covers the transport, and
    // opening it does not move the page.
    let [_, card_y, _, card_h] = r.presented("volume/card").unwrap().0;
    let [_, bar_y, _, _] = r.presented("song/controls").unwrap().0;
    assert!(
        card_y + card_h <= bar_y + 0.5,
        "the card ends at {} pt, the transport starts at {bar_y} pt",
        card_y + card_h
    );

    // A press at 40% of the bar is 40% of the level, and the player hears it.
    let [x, y, w, h] = r.presented("volume/slider").expect("a level bar").0;
    let mid = y + h / 2.0;
    r.pointer_move(x + w * 0.4, mid);
    r.pointer_down(x + w * 0.4, mid);
    r.frame(1.0 / 60.0);
    assert!(
        (r.state.settings.volume - 0.4).abs() < 0.02,
        "a press at 40% sets {}",
        r.state.settings.volume
    );
    assert!(
        (r.state.player.as_ref().expect("a player").volume() - r.state.settings.volume).abs()
            < 0.02,
        "the player plays at the level the bar shows"
    );
    r.pointer_up(x + w * 0.4, mid);
    r.frame(1.0 / 60.0);
    r.settle_all();
    let saved = model::settings::load(&dir.join("settings.json"));
    assert!(
        (saved.volume - 0.4).abs() < 0.02,
        "settings.json keeps {}, not {}",
        saved.volume,
        r.state.settings.volume
    );

    // The level bar takes the next song's load too, not just the player that is open.
    tap(&mut r, "volume/layer");
    assert!(
        r.find("volume/card").is_none(),
        "a press outside closes the card"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The card closes with Escape as well, and the level bar lifts a mute: dragging it is how a
/// muted player comes back.
#[test]
fn the_level_card_closes_on_escape_and_dragging_it_lifts_a_mute() {
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    r.state.player.as_ref().expect("a player").set_muted(true);
    r.frame(1.0 / 60.0);

    tap(&mut r, "song/volume");
    assert!(
        r.find("volume/card").is_some(),
        "the speaker opens the card"
    );
    assert!(
        r.state.player.as_ref().expect("a player").muted(),
        "the card opens without changing the mute"
    );

    let [x, y, w, h] = r.presented("volume/slider").expect("a level bar").0;
    let mid = y + h / 2.0;
    r.pointer_move(x + w * 0.6, mid);
    r.pointer_down(x + w * 0.6, mid);
    r.frame(1.0 / 60.0);
    r.pointer_up(x + w * 0.6, mid);
    r.frame(1.0 / 60.0);
    assert!(
        !r.state.player.as_ref().expect("a player").muted(),
        "raising the level lifts the mute"
    );
    assert!(r.state.settings.volume > 0.5, "the level moved up");

    r.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(
        r.find("volume/card").is_none(),
        "Escape closes the card, not the page"
    );
    assert!(r.find("screen/detail").is_some(), "the song page stays");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tapping_a_lyric_line_seeks_there_and_centres_it() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(playable(state));
    tap(&mut r, "song/lyrics-preview");
    assert!(r.find("screen/lyrics").is_some());

    // A tap on a visible line jumps playback to its timestamp.
    tap(&mut r, "song/lyric/2");
    assert_eq!(r.state.position_ms, 2_000, "line 2 starts at 0:02");
    assert_eq!(r.state.lyric_index, Some(2));
    assert!(r.state.playing, "tapping a line starts playback from there");

    // A seek to a line far below the fold brings that line to the middle of the viewport.
    r.update(|s, tx| s.seek_to_line(20, tx));
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert_eq!(r.state.position_ms, 20_000, "line 20 starts at 0:20");
    assert_eq!(r.state.lyric_index, Some(20));

    let [_, vy, _, vh] = r.presented("song/lyrics-body").unwrap().0;
    let [_, ly, _, lh] = r.presented("song/lyric/20").unwrap().0;
    let line_centre = ly + lh / 2.0;
    let view_centre = vy + vh / 2.0;
    assert!(
        (line_centre - view_centre).abs() < 10.0,
        "the tapped line should be centred: line {line_centre}, view {view_centre}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dragging_the_lyrics_with_the_mouse_scrolls_without_seeking() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Lyrics;
    state.playing = true;
    state.duration_ms = 900_000;
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.lyric_index = Some(0);
    let mut r = rt(state);

    let [_, _, _, _] = r.presented("song/lyrics-body").unwrap().0;
    let [lx, ly, _, lh] = r.presented("song/lyric/4").unwrap().0;
    let start_y = ly + lh / 2.0;
    let before = r.presented("song/lyric/0").unwrap().0[1];

    r.pointer_move(lx + 30.0, start_y);
    r.pointer_down(lx + 30.0, start_y);
    r.frame(1.0 / 60.0);
    for k in 1..=6 {
        r.pointer_move(lx + 30.0, start_y - 40.0 * k as f32);
        r.frame(1.0 / 60.0);
    }
    r.pointer_up(lx + 30.0, start_y - 240.0);
    r.frame(1.0 / 60.0);

    let after = r.presented("song/lyric/0").unwrap().0[1];
    assert!(
        after < before - 100.0,
        "dragging up scrolls the lyrics: {before} -> {after}"
    );
    assert_eq!(
        r.state.position_ms, 0,
        "a drag must not seek to the line it started on"
    );
    assert!(
        r.state.lyric_hold_until > 0.0,
        "a manual drag starts the follow hold"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn scrolling_the_lyrics_pauses_the_follow_for_three_seconds() {
    let (mut state, dir) = fixture();
    state.playing = true;
    state.lyric_index = Some(0);
    let mut tx = rune::Tx::default();

    state.lyric_scroll_events.set(1.0);
    state.poll(10.0, &mut tx);
    assert_eq!(state.lyric_hold_until, 10.0 + model::LYRIC_HOLD_SECS);
    assert_eq!(state.lyric_hold_remaining(), 3);

    state.poll(12.5, &mut tx);
    assert!(state.lyric_hold_until > 0.0, "still within the hold");
    assert_eq!(state.lyric_hold_remaining(), 1);

    state.poll(13.1, &mut tx);
    assert_eq!(state.lyric_hold_until, 0.0, "the hold expires after 3 s");
    assert_eq!(state.lyric_hold_remaining(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_wheel_scroll_starts_the_lyrics_hold_and_shows_the_pill() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Lyrics;
    state.playing = true;
    state.duration_ms = 900_000;
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.lyric_index = Some(0);
    let mut r = rt(state);

    let [x, y, w, h] = r.presented("song/lyrics-body").unwrap().0;
    r.wheel(x + w / 2.0, y + h / 2.0, -120.0);
    for _ in 0..12 {
        r.frame(1.0 / 60.0);
    }
    assert!(
        r.state.lyric_hold_until > 0.0,
        "a user wheel must start the hold"
    );
    assert!(
        r.find("song/lyrics-hold").is_some(),
        "the countdown pill appears while the hold runs"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn swiping_the_lyrics_with_a_finger_starts_the_hold() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Lyrics;
    state.playing = true;
    state.duration_ms = 900_000;
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.lyric_index = Some(0);
    let mut r = rt(state);

    let [x, y, w, h] = r.presented("song/lyrics-body").unwrap().0;
    let px = x + w / 2.0;
    let py = y + h * 0.7;
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px, py - 150.0, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px, py - 150.0, 0.04);
    for _ in 0..10 {
        r.frame(1.0 / 60.0);
    }

    assert!(
        r.state.lyric_hold_until > 0.0,
        "a finger pan must start the hold"
    );
    assert_eq!(
        r.state.position_ms, 0,
        "a swipe must not seek to the line it started on"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A left thumb scrolling the lyrics page starts a little sideways before it climbs; that
/// sideways lead must not stop the list from scrolling or close the page.
#[test]
fn a_slightly_diagonal_vertical_pull_scrolls_the_lyrics_page() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Lyrics;
    state.playing = true;
    state.duration_ms = 900_000;
    state.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.lyric_index = Some(0);
    let mut r = rt(state);

    let before = r.presented("song/lyric/0").unwrap().0[1];
    let [x, y, w, h] = r.presented("song/lyrics-body").unwrap().0;
    let px = x + w / 2.0;
    let py = y + h * 0.7;
    r.touch(1, rune::TouchPhase::Started, px, py, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 10.0, py - 4.0, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 4.0, py - 50.0, 0.04);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, px + 2.0, py - 130.0, 0.06);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, px + 2.0, py - 130.0, 0.08);
    for _ in 0..10 {
        r.frame(1.0 / 60.0);
    }

    assert!(r.find("screen/lyrics").is_some(), "the page stays open");
    let after = r.presented("song/lyric/0").unwrap().0[1];
    assert!(
        after < before - 20.0,
        "a slightly diagonal vertical pull scrolls the lyrics ({before} -> {after})"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_lyrics_follow_again_when_the_three_seconds_are_up() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(45));
    let mut r = rt(playable(state));
    tap(&mut r, "song/lyrics-preview");
    r.state.playing = true;
    r.state.player.as_ref().expect("a player").play();
    r.frame(1.0 / 60.0);

    let [x, y, w, h] = r.presented("song/lyrics-body").unwrap().0;
    r.wheel(x + w / 2.0, y + h / 2.0, -120.0);
    for _ in 0..8 {
        r.frame(1.0 / 60.0);
    }
    assert!(r.state.lyric_hold_until > 0.0, "the wheel started the hold");

    // Playback jumps to the middle of the song while the user is reading; the highlight
    // moves but the viewport must stay put.
    r.state
        .player
        .as_ref()
        .expect("a player")
        .seek(std::time::Duration::from_millis(20_000));
    for _ in 0..6 {
        r.frame(1.0 / 60.0);
    }
    assert_eq!(r.state.lyric_index, Some(20));
    let [_, vy, _, vh] = r.presented("song/lyrics-body").unwrap().0;
    let view_centre = vy + vh / 2.0;
    let [_, ly, _, lh] = r.presented("song/lyric/20").unwrap().0;
    assert!(
        (ly + lh / 2.0 - view_centre).abs() > 100.0,
        "the viewport must not jump during the hold"
    );

    // Past the hold, the current line comes back to the middle and the pill disappears.
    r.frame(3.2);
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert_eq!(r.state.lyric_hold_until, 0.0);
    assert!(r.find("song/lyrics-hold").is_none());
    let index = r.state.lyric_index.expect("a current line");
    let [_, vy, _, vh] = r.presented("song/lyrics-body").unwrap().0;
    let [_, ly, _, lh] = r.presented(&format!("song/lyric/{index}")).unwrap().0;
    assert!(
        (ly + lh / 2.0 - (vy + vh / 2.0)).abs() < 10.0,
        "line {index} should be centred after the hold"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The record turns with the audio: the angle comes off the app clock, the song page's disc
/// presents it, and a pause leaves the label exactly where it stopped.
#[test]
fn the_record_turns_while_playing_and_holds_its_place_when_paused() {
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    let mut tx = rune::Tx::default();
    r.state.player.as_ref().expect("a player").play();
    r.state.playing = true;

    r.state.poll(0.0, &mut tx);
    r.frame(0.0);
    let turn = |r: &Runtime<State>| {
        r.presented_pose("song/record/spin")
            .expect("the spinning disc")
            .rotation()
    };
    let start = turn(&r);
    assert!(start.abs() < 1e-5, "a new record starts upright");

    // A quarter of a second later the label has turned by the slow, steady rate.
    r.state.poll(0.25, &mut tx);
    r.frame(0.0);
    let quarter = std::f32::consts::TAU / model::RECORD_TURN_SECS as f32 * 0.25;
    assert!(
        (turn(&r) - start - quarter).abs() < 1e-3,
        "the disc should turn {quarter} rad in 0.25 s, presented {}",
        turn(&r)
    );

    // Pausing freezes the angle; the next polls must not move the label.
    r.state.playing = false;
    r.state.poll(0.30, &mut tx);
    r.frame(0.0);
    let held = turn(&r);
    r.state.poll(0.90, &mut tx);
    r.frame(0.0);
    assert!(
        (turn(&r) - held).abs() < 1e-6,
        "a paused record must stay at {held} rad, presented {}",
        turn(&r)
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The turn is paced by the display, not by a timer beside it. A 60 Hz timer wake lands a few
/// milliseconds after the display link's own frame, so the disc is drawn twice per frame — 17 ms
/// of turn, then 2 ms — and the label visibly shakes. The poll asks for the next frame instead.
#[test]
fn the_playing_record_asks_for_the_next_display_frame() {
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    r.state.player.as_ref().expect("a player").play();
    r.state.playing = true;
    r.frame(1.0 / 60.0);
    assert_eq!(
        r.next_wake(),
        Some(std::time::Duration::ZERO),
        "the spinning disc asks for the display's next frame, not a timed wake"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The arm is a cue arm, not a gate. Its whole travel is a few degrees, and playing lowers the
/// stylus onto the last groove: just inside the cover's edge, where a record ends. Paused, that
/// same few degrees lift it and it hangs down the record's right side, clear of the artwork.
#[test]
fn the_tonearm_cues_onto_the_cover_edge() {
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    // Read the authored arm angle directly: the poll would stop a headless silent player and
    // re-park the arm before the cue lands.
    r.poll = None;
    let arm = |r: &Runtime<State>| {
        r.presented_pose("song/record/arm")
            .expect("the tonearm")
            .rotation()
    };
    let parked = arm(&r);
    let rest = crate::model::CUE_REST;
    assert!(
        (parked - rest).abs() < 1e-3,
        "a paused record lifts the arm ({parked} rad, want {rest})"
    );
    // A cue lever moves the arm a hand's width, not half a right angle: the stylus travels a
    // tenth of the disc instead of a quarter, so it reads as a mechanism rather than a switch.
    assert!(
        rest.abs() > 0.15 && rest.abs() < 0.4,
        "the rest pose turns the arm by {} rad",
        rest
    );
    // Playing, the stylus sits on the groove just inside the label's edge, not in the middle
    // of the cover.
    let radius = crate::ui::detail::stylus_radius();
    let label = crate::ui::detail::LABEL_DIAMETER * 0.5;
    assert!(
        radius < label && radius > label - 0.06,
        "the stylus lands at {radius} of the disc, want just inside the cover's edge at {label}"
    );

    // A cue lever is carried, not snapped: half a second into playback the arm has only eased
    // off its rest pose, and the swing takes a second and a half to carry it onto the groove.
    // A spring would be most of the way there by now.
    let mut tx = rune::Tx::default();
    r.state.player.as_ref().expect("a player").play();
    r.state.playing = true;
    r.state.poll(0.0, &mut tx);
    r.frame(0.0);
    r.state.poll(0.5, &mut tx);
    r.frame(0.0);
    let early = arm(&r);
    assert!(
        early > parked * 0.9 && early < parked * 0.6,
        "the cue is carried, not snapped: {early} rad half a second in"
    );

    r.state.poll(1.6, &mut tx);
    r.frame(0.0);
    assert!(
        arm(&r).abs() < 1e-3,
        "playing lowers the stylus onto the record ({})",
        arm(&r)
    );

    // Pausing lifts it over the same slow swing and leaves it at rest.
    r.state.playing = false;
    r.state.poll(2.0, &mut tx);
    r.frame(0.0);
    r.state.poll(2.5, &mut tx);
    r.frame(0.0);
    let lifting = arm(&r);
    assert!(
        lifting > parked * 0.6 && lifting < -0.02,
        "the arm lifts slowly off the record ({lifting} rad)"
    );
    r.state.poll(3.6, &mut tx);
    r.frame(0.0);
    assert!(
        (arm(&r) - parked).abs() < 1e-3,
        "pausing lifts the arm back to its rest pose ({})",
        arm(&r)
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The label is the disc's innermost circle, not a stamp floating in the middle: its diameter
/// is exactly the first groove's diameter and it sits on the disc's centre. It is clipped round
/// too, so none of the square artwork's corners show outside the circle.
#[test]
fn the_label_fills_the_innermost_groove() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");

    let [disc_x, disc_y, disc_w, disc_h] = r.presented("song/record").unwrap().0;
    let [label_x, label_y, label_w, label_h] = r.presented("song/record/cover").unwrap().0;
    let want = disc_w.min(disc_h) * crate::ui::detail::LABEL_DIAMETER;
    assert!(
        (label_w - want).abs() < 0.5 && (label_h - want).abs() < 0.5,
        "the label is {label_w} x {label_h} pt in a {disc_w} pt disc, want {want} pt"
    );
    assert!(
        ((label_x + label_w / 2.0) - (disc_x + disc_w / 2.0)).abs() < 0.5
            && ((label_y + label_h / 2.0) - (disc_y + disc_h / 2.0)).abs() < 0.5,
        "the label is centred on the disc"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A line long enough to wrap takes two lines. The page still shows whole rows: the run is
/// solved from the rows' real heights, so the first row starts at the viewport's top and the
/// row after the run starts exactly at its end.
#[test]
fn the_lyrics_show_whole_rows_whatever_their_heights() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&wrapped_lyrics(40));
    state.screen = Screen::Song;
    state.selected = state.songs.first().map(|song| song.id.clone());
    state.playing_id = state.selected.clone();
    state.duration_ms = 60_000;
    state.position_ms = 20_000;
    state.lyric_index = Some(20);
    let mut r = rt(state);

    tap(&mut r, "song/lyrics-preview");
    assert!(r.find("screen/lyrics").is_some());
    // The page solves its run from the rows' heights, which it hears after it first draws.
    for _ in 0..8 {
        r.frame(1.0 / 60.0);
    }

    let [_, vy, _, vh] = r
        .presented("song/lyrics-body")
        .expect("the lyrics viewport")
        .0;
    let bottom = vy + vh;
    // Every row the viewport shows, as its top and height, in page order.
    let mut shown: Vec<(f32, f32)> = Vec::new();
    for index in 0..40 {
        let Some(([_, y, _, h], _)) = r.presented(&format!("song/lyric/{index}")) else {
            continue;
        };
        let whole = y >= vy - 0.5 && y + h <= bottom + 0.5;
        let outside = y + h <= vy + 0.5 || y >= bottom - 0.5;
        assert!(
            whole || outside,
            "line {index} is cut at an edge: {y}..{}",
            y + h
        );
        if whole {
            shown.push((y, h));
        }
    }
    assert!(shown.len() > 3, "a page of lyrics, not {}", shown.len());
    let (first, _) = shown[0];
    let (last, last_h) = *shown.last().unwrap();
    assert!(
        (first - vy).abs() < 0.5,
        "the run starts at {first}, viewport {vy}"
    );
    assert!(
        (last + last_h - bottom).abs() < 0.5,
        "the run ends at {}, viewport {bottom}",
        last + last_h
    );
    // Every gap is the same: the solved gap stretches between all of them.
    let gap = shown[1].0 - (shown[0].0 + shown[0].1);
    for pair in shown.windows(2) {
        let this = pair[1].0 - (pair[0].0 + pair[0].1);
        assert!((this - gap).abs() < 0.01, "gaps differ: {gap} and {this}");
    }
    // The active line stays in the middle of the page.
    let [_, ay, _, ah] = r.presented("song/lyric/20").expect("the active line").0;
    assert!(
        (ay + ah / 2.0 - (vy + vh / 2.0)).abs() < 20.0,
        "the active line sits at {}, not the middle",
        ay + ah / 2.0
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A song with only a few lines has nothing to fill the page with: it keeps its own spacing
/// and sits in the middle, with as much room above as below.
#[test]
fn a_short_lyric_sheet_sits_in_the_middle_of_the_page() {
    let (mut state, dir) = fixture();
    state.lyrics = model::lyrics::parse(&long_lyrics(3));
    state.screen = Screen::Song;
    state.selected = state.songs.first().map(|song| song.id.clone());
    state.playing_id = state.selected.clone();
    state.duration_ms = 60_000;
    state.position_ms = 1_000;
    state.lyric_index = Some(1);
    let mut r = rt(state);

    tap(&mut r, "song/lyrics-preview");
    for _ in 0..8 {
        r.frame(1.0 / 60.0);
    }

    let [_, vy, _, vh] = r
        .presented("song/lyrics-body")
        .expect("the lyrics viewport")
        .0;
    let [_, first_y, _, _] = r.presented("song/lyric/0").expect("the first line").0;
    let [_, last_y, _, last_h] = r.presented("song/lyric/2").expect("the last line").0;
    let above = first_y - vy;
    let below = vy + vh - (last_y + last_h);
    assert!(above > 24.0, "the sheet leaves {above} pt above it");
    assert!(
        (above - below).abs() < 1.0,
        "{above} pt above the sheet, {below} below"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The song page's pencil opens an edit page seeded from the song, and its lyrics row opens
/// the lyrics editor on the lyrics this device already has.
#[test]
fn the_pencil_edits_the_song_and_then_its_lyrics() {
    let (state, dir) = fixture();
    std::fs::create_dir_all(dir.join("cache/aurora")).unwrap();
    std::fs::write(dir.join("cache/aurora/lyrics.lrc"), model::lyrics::FIXTURE).unwrap();
    let mut r = rt(state);

    tap(&mut r, "song/aurora");
    assert!(r.find("song/edit").is_some(), "the header carries a pencil");
    tap(&mut r, "song/edit");
    assert!(r.find("screen/edit").is_some());
    assert_eq!(r.state.edit.title.text, "Aurora");
    assert_eq!(r.state.edit.artist.text, "Aria");

    tap(&mut r, "edit/lyrics");
    assert!(r.find("screen/edit-lyrics").is_some());
    assert!(
        r.state
            .lyrics_edit
            .text
            .text
            .contains("across the quiet harbour"),
        "the editor opens on the cached lyrics"
    );

    // Without a credential the save is refused and the page says why instead of closing.
    tap(&mut r, "edit-lyrics/save");
    assert!(r.state.lyrics_edit.error.is_some());
    assert!(r.find("screen/edit-lyrics").is_some());

    // Back goes to the song's fields, then to the song the edit came from.
    tap(&mut r, "header/back");
    assert!(r.find("screen/edit").is_some());
    tap(&mut r, "header/back");
    assert!(r.find("screen/detail").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// The lyrics page's own pencil opens the editor on the lyrics, and its back arrow returns
/// to the lyrics page instead of dropping through to the song's fields.
#[test]
fn the_lyrics_page_pencil_comes_back_to_the_lyrics() {
    let (state, dir) = fixture();
    std::fs::create_dir_all(dir.join("cache/aurora")).unwrap();
    std::fs::write(dir.join("cache/aurora/lyrics.lrc"), model::lyrics::FIXTURE).unwrap();
    let mut r = rt(state);

    tap(&mut r, "song/aurora");
    tap(&mut r, "song/lyrics-preview");
    assert!(r.find("screen/lyrics").is_some());

    tap(&mut r, "lyrics/edit");
    assert!(r.find("screen/edit-lyrics").is_some());

    // Back returns to the lyrics page it was opened from.
    tap(&mut r, "header/back");
    assert!(r.find("screen/lyrics").is_some());

    // And the lyrics page's back arrow still returns to the song.
    tap(&mut r, "lyrics/back");
    assert!(r.find("screen/detail").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// Deleting the lyrics asks first: the sheet is the only thing that can remove them, and a
/// cancel leaves the song's lyrics exactly where they were.
#[test]
fn clearing_the_lyrics_asks_before_it_writes() {
    let (state, dir) = fixture();
    std::fs::create_dir_all(dir.join("cache/aurora")).unwrap();
    std::fs::write(dir.join("cache/aurora/lyrics.lrc"), model::lyrics::FIXTURE).unwrap();
    let mut r = rt(state);

    tap(&mut r, "song/aurora");
    tap(&mut r, "song/edit");
    tap(&mut r, "edit/lyrics");
    assert!(r.find("edit-lyrics/clear").is_some());

    tap(&mut r, "edit-lyrics/clear");
    assert!(r.state.lyrics_clear_confirm);
    tap(&mut r, "lyrics-clear/cancel");
    assert!(!r.state.lyrics_clear_confirm);
    assert!(
        r.state.lyrics_edit.text.text.contains("[00:12.00]"),
        "a cancelled delete keeps the buffer"
    );
    assert!(r
        .state
        .songs
        .iter()
        .find(|song| song.id == "aurora")
        .is_some_and(|song| song.has_lyrics()));
    let _ = std::fs::remove_dir_all(dir);
}

/// The lyrics page's footer is one row: the delete on the left, the save on the right, both
/// the same height. With nothing to clear the save takes the whole row instead of leaving a
/// hole beside it.
#[test]
fn the_lyrics_footer_holds_its_actions_on_one_row() {
    let (state, dir) = fixture();
    std::fs::create_dir_all(dir.join("cache/aurora")).unwrap();
    std::fs::write(dir.join("cache/aurora/lyrics.lrc"), model::lyrics::FIXTURE).unwrap();
    let mut r = rt(state);

    tap(&mut r, "song/aurora");
    tap(&mut r, "song/edit");
    tap(&mut r, "edit/lyrics");

    let [fx, _, fw, _] = r
        .presented("edit-lyrics/actions")
        .expect("the action row")
        .0;
    let [cx, cy, cw, ch] = r.presented("edit-lyrics/clear").expect("the delete").0;
    let [sx, sy, sw, sh] = r.presented("edit-lyrics/save").expect("the save").0;
    assert!(
        (cy - sy).abs() < 0.5 && (ch - sh).abs() < 0.5,
        "clear {cy}/{ch} and save {sy}/{sh} share one row and one height"
    );
    assert!(
        sx > cx + cw,
        "the save starts at {sx}, right of the delete ending at {}",
        cx + cw
    );
    assert!(
        cx - fx < 0.5 && fx + fw - (sx + sw) < 0.5,
        "the pair spans the row ({cx}..{} of {fx}..{})",
        sx + sw,
        fx + fw
    );
    assert!(
        (sx - (cx + cw) - crate::theme::metrics::GAP).abs() < 0.5,
        "one 12 pt gap between them"
    );

    // A song without lyrics offers only the save, and it spans the row.
    tap(&mut r, "header/back");
    tap(&mut r, "header/back");
    tap(&mut r, "song/back");
    tap(&mut r, "song/harbor");
    tap(&mut r, "song/edit");
    tap(&mut r, "edit/lyrics");
    assert!(r.find("edit-lyrics/clear").is_none());
    let [fx, _, fw, _] = r
        .presented("edit-lyrics/actions")
        .expect("the action row")
        .0;
    let [sx, _, sw, _] = r.presented("edit-lyrics/save").expect("the save").0;
    assert!(
        sx - fx < 0.5 && fx + fw - (sx + sw) < 0.5,
        "the lone save fills the row ({sx}..{}) instead of half of it",
        sx + sw
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A query reaches the words of a song, not just its title: the row then shows the matched
/// lyric line instead of the artist.
#[test]
fn search_reaches_the_lyrics_and_shows_the_line() {
    let (state, dir) = fixture();
    std::fs::create_dir_all(dir.join("cache/aurora")).unwrap();
    std::fs::write(dir.join("cache/aurora/lyrics.lrc"), model::lyrics::FIXTURE).unwrap();
    let mut r = rt(state);

    tap(&mut r, "music/search");
    r.paste("quiet harbour");
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert!(
        r.find("song/aurora").is_some(),
        "a lyric line finds its song"
    );
    assert!(r.find("song/harbor").is_none());
    assert!(
        r.find("song/aurora/lyric").is_some(),
        "the row shows the line that matched"
    );
    assert!(
        r.find("song/aurora/hit/lyric/0").is_some(),
        "and paints the words of that line"
    );
    assert!(r.find("song/aurora/artist").is_none());

    // The title still matches on the same index.
    tap(&mut r, "music/search-clear");
    r.paste("harbor lights");
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(r.find("song/harbor").is_some());
    assert!(
        r.find("song/harbor/lyric").is_none(),
        "harbor has no lyrics"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The row paints the words the query matched: the title carries a mark over exactly the hit,
/// and an unfiltered list marks nothing.
#[test]
fn search_marks_the_words_that_matched() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    assert!(
        r.find("song/harbor/hit/title/0").is_none(),
        "an unfiltered list marks nothing"
    );

    tap(&mut r, "music/search");
    r.paste("harbor");
    r.frame(1.0 / 60.0);
    r.settle_all();

    let [tx, ty, tw, th] = r.presented("song/harbor/title").expect("the title").0;
    let (mark_x, mark_y) = r
        .find("song/harbor/hit/title/0")
        .expect("the matched word is marked");
    assert!(
        mark_x > tx && mark_x < tx + tw && mark_y > ty && mark_y < ty + th,
        "the mark sits on the title ({mark_x}, {mark_y}) not in {tx}..{} x {ty}..{}",
        tx + tw,
        ty + th
    );
    assert!(
        r.find("song/harbor/hit/title/1").is_none(),
        "the title holds one hit"
    );

    // The album is the subtitle's second half, so a hit there marks that line instead.
    tap(&mut r, "music/search-clear");
    r.paste("tides");
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(
        r.find("song/harbor/hit/subtitle/0").is_some(),
        "the album hit is marked on the subtitle"
    );
    assert!(
        r.find("song/harbor/hit/title/0").is_none(),
        "a title without the query keeps no mark"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A move commits the kit's post-removal slot, renumbers the whole list, and writes the new
/// order to the local library so a restart keeps it.
#[test]
fn moving_a_row_moves_it_and_renumbers_the_list() {
    let (mut state, dir) = fixture();
    let mut tx = rune::Tx::default();
    // The fixture lists aurora, harbor, paper-moon, newest first and unnumbered.
    assert!(state.songs.iter().all(|song| song.position.is_none()));

    // Only reorder mode may change the order.
    state.move_song(2, 0, &mut tx);
    assert_eq!(
        state
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["aurora", "harbor", "paper-moon"],
        "a move outside reorder mode changes nothing"
    );

    state.reorder = true;
    state.move_song(2, 0, &mut tx);
    assert_eq!(
        state
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["paper-moon", "aurora", "harbor"]
    );
    assert_eq!(
        state
            .songs
            .iter()
            .map(|s| s.position.expect("a moved list is numbered"))
            .collect::<Vec<_>>(),
        [1024, 2048, 3072]
    );

    // `to` is the post-removal slot: index 2 of three rows appends.
    state.move_song(0, 2, &mut tx);
    assert_eq!(
        state
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["aurora", "harbor", "paper-moon"]
    );

    let saved: model::song::Library =
        serde_json::from_slice(&std::fs::read(dir.join("library.json")).unwrap()).unwrap();
    assert_eq!(
        saved
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["aurora", "harbor", "paper-moon"]
    );

    // A filter is not the list: nothing moves while a query is on.
    state.search = rune::TextEdit::new("a");
    state.move_song(2, 0, &mut tx);
    assert_eq!(
        state
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["aurora", "harbor", "paper-moon"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The reorder button is the only way in: it swaps the header's add and search controls for
/// the hint and a done button, and the rows stop opening songs while the mode is on.
#[test]
fn the_reorder_button_opens_the_drag_mode() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    assert!(r.find("music/reorder").is_some());
    assert!(r.find("music/add").is_some());

    tap(&mut r, "music/reorder");
    assert!(r.state.reorder, "the button turns the mode on");
    // The bar does not change: the same add, sort and search buttons stay in place, and only
    // the sort button carries the mode's highlight.
    assert!(
        r.find("music/add").is_some() && r.find("music/search").is_some(),
        "the bar keeps its controls"
    );
    assert!(
        r.find("music/reorder-hint").is_none(),
        "no hint replaces the bar"
    );
    // The rows keep their keys, and tapping one does not open it.
    tap(&mut r, "song/aurora");
    assert!(
        r.find("screen/music").is_some(),
        "a row in reorder mode does not open a song"
    );

    // Escape is the other way out.
    r.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(!r.state.reorder, "Escape leaves the mode");
    assert!(r.find("music/add").is_some(), "and the bar comes back");

    tap(&mut r, "music/reorder");
    tap(&mut r, "music/reorder");
    assert!(!r.state.reorder, "the same button leaves the mode");
    assert!(r.find("music/add").is_some() && r.find("music/search").is_some());
    tap(&mut r, "song/aurora");
    assert!(
        r.find("screen/detail").is_some(),
        "leaving the mode gives the row back its tap"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// One song has no order to change, so the way in stays out of the bar until a second song
/// arrives.
#[test]
fn a_single_song_library_hides_the_reorder_button() {
    let (mut state, dir) = fixture();
    state.songs.truncate(1);
    state.selected = None;
    let r = rt(state);
    assert!(
        r.find("music/reorder").is_none(),
        "a one-song list offers no reordering"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Search would filter the list the mode is reordering, so the search button leaves the mode
/// before it opens the box; the order it saved stays.
#[test]
fn opening_search_leaves_reorder_mode() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "music/reorder");
    assert!(r.state.reorder);

    tap(&mut r, "music/search");
    assert!(!r.state.reorder, "search closes the mode first");
    assert!(r.state.search_open);
    assert!(r.find("music/search-input").is_some(), "and opens the box");
    let _ = std::fs::remove_dir_all(dir);
}

/// The gesture itself: in reorder mode a press moves past the kit's slop and a release above
/// the target row's midpoint commits the new slot.
#[test]
fn dragging_a_row_in_reorder_mode_reorders_the_list() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "music/reorder");

    let (from_x, from_y) = r.find("song/paper-moon").expect("the last row");
    let (to_x, to_y) = r.find("song/aurora").expect("the first row");
    r.pointer_down(from_x, from_y);
    // Two moves: the first crosses the kit's 4 pt slop, the second lands above the target's
    // midpoint, which is the slot before it.
    r.pointer_move(from_x, from_y - 24.0);
    r.pointer_move(to_x, to_y - 24.0);
    r.frame(1.0 / 60.0);
    r.pointer_up(to_x, to_y - 24.0);
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert_eq!(
        r.state
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["paper-moon", "aurora", "harbor"],
        "a drop above the target's midpoint places the song first"
    );
    assert!(
        r.find("screen/music").is_some(),
        "a drag never opens a song"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The pin at a reorder row's end lifts that song to the top: the same whole-list renumber
/// and manifest write a drag makes, with the mode left open and a toast naming what moved.
#[test]
fn the_pin_at_a_reorder_row_moves_the_song_to_the_top() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    assert!(
        r.find("song/paper-moon/pin").is_none(),
        "the pin belongs to reorder mode"
    );

    tap(&mut r, "music/reorder");
    assert!(
        r.find("song/paper-moon/pin").is_some(),
        "every row carries the pin while the order changes"
    );

    tap(&mut r, "song/paper-moon/pin");
    assert_eq!(
        r.state
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["paper-moon", "aurora", "harbor"],
        "the pinned song comes first"
    );
    assert_eq!(
        r.state.songs.iter().map(|s| s.position).collect::<Vec<_>>(),
        [Some(1024), Some(2048), Some(3072)],
        "a pin numbers the whole list like a drag"
    );
    assert!(r.state.reorder, "the mode stays open for the next pin");
    assert!(r.find("screen/music").is_some(), "a pin never opens a song");
    assert!(
        r.state
            .toast
            .as_deref()
            .is_some_and(|toast| toast.contains("Paper Moon")),
        "the toast names the song that moved: {:?}",
        r.state.toast
    );

    // Pinning the song already first changes nothing and still confirms.
    tap(&mut r, "song/paper-moon/pin");
    assert_eq!(
        r.state
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["paper-moon", "aurora", "harbor"]
    );

    let saved: model::song::Library =
        serde_json::from_slice(&std::fs::read(dir.join("library.json")).unwrap()).unwrap();
    assert_eq!(
        saved
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["paper-moon", "aurora", "harbor"],
        "the pinned order is written to the library"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The phone gesture: the kit's sortable item owns the press, so a finger starts moving the
/// row as soon as it clears the slop instead of panning the page.
#[test]
fn a_finger_drags_a_row_in_reorder_mode() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "music/reorder");

    let (from_x, from_y) = r.find("song/paper-moon").expect("the last row");
    let (_, to_y) = r.find("song/aurora").expect("the first row");
    r.touch(1, rune::TouchPhase::Started, from_x, from_y, 0.0);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, from_x, from_y - 30.0, 0.02);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Moved, from_x, to_y - 24.0, 0.04);
    r.frame(1.0 / 60.0);
    r.touch(1, rune::TouchPhase::Ended, from_x, to_y - 24.0, 0.06);
    r.frame(1.0 / 60.0);
    r.settle_all();

    assert_eq!(
        r.state
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["paper-moon", "aurora", "harbor"],
        "a finger lifts the row and drops it first"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A cover the background prefetch brought home refreshes both the row that was showing the
/// generated tile and the song page that was open with the drawn label, without a relaunch.
/// The audio is still not cached: only the list's artwork was prefetched.
#[test]
fn a_prefetched_cover_reaches_the_row_and_the_record_player() {
    const PNG: &[u8] = include_bytes!("../../assets/app-icon-512.png");
    let (mut state, dir) = fixture();
    let root = dir.join("cache");
    let idx = state
        .songs
        .iter()
        .position(|s| s.id == "paper-moon")
        .unwrap();
    state.songs[idx].cover_ext = Some("png".into());
    let song = state.songs[idx].clone();
    state.screen = Screen::Song;
    state.selected = Some(song.id.clone());
    state.playing_id = Some(song.id.clone());
    let mut r = rt(state);
    assert!(r.state.cover_image.is_none(), "the label starts empty");
    assert!(r.state.cover_thumb(&song.id).is_none());

    // The prefetch worker writes the cover to the cache and reports the round home.
    std::fs::create_dir_all(song.dir_in(&root)).unwrap();
    std::fs::write(song.cover_path_in(&root).unwrap(), PNG).unwrap();
    r.state.finish_prefetch(Ok(cloud::Prefetched {
        fetched: 1,
        failed_covers: Vec::new(),
        failed_lyrics: Vec::new(),
    }));
    assert!(
        r.state.cover_image.is_some(),
        "the open song page adopts the cover the round wrote"
    );
    assert!(
        !r.state.songs[idx].cached_audio,
        "prefetching artwork never claims the audio is cached"
    );
    r.frame(0.1);
    r.settle_all();
    r.frame(0.2);
    r.settle_all();
    assert!(
        r.state.cover_thumb(&song.id).is_some(),
        "the poll batch decodes the new cover for the list"
    );

    r.state.back();
    r.frame(0.3);
    r.settle_all();
    let el = r
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("song/paper-moon/cover"))
        .expect("the row's cover cell");
    assert_eq!(el.role, "img", "the row draws the song's own cover");
    let _ = std::fs::remove_dir_all(dir);
}
