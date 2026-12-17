use super::*;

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
        assert_eq!(r.state.list.selected.as_deref(), Some("aurora"));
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
        r.state.list.search_open,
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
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
    state.playback.playing = true;
    state.playback.duration_ms = 900_000;
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.playback.lyric_index = Some(0);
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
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
    // A row still below the fixed header after the first pull carries the second one.
    let [x, y, w, h] = r.presented("song/track-04").unwrap().0;
    let (px, py) = (x + w * 0.5, y + h * 0.5);
    let before = r.presented("song/track-04").unwrap().0[1];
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
    let after = r.presented("song/track-04").unwrap().0[1];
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
        r.state.list.search_open,
        "the bar's left pull opens the search box"
    );
    assert!(
        r.find("screen/music").is_some(),
        "and stays on the list instead of opening the song page"
    );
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.list.selected = state.list.songs.first().map(|song| song.id.clone());
    state.playback.playing_id = state.list.selected.clone();
    state.playback.duration_ms = 60_000;
    state.playback.position_ms = 20_000;
    state.playback.lyric_index = Some(20);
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.list.selected = state.list.songs.first().map(|song| song.id.clone());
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

#[test]
fn swiping_left_on_the_song_page_opens_the_lyrics_page() {
    let (mut state, dir) = fixture();
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(state);
    tap(&mut r, "song/aurora");

    let [x, y, w, h] = r.presented("song/play").unwrap().0;
    swipe_left(&mut r, (x + w / 2.0, y + h / 2.0));

    assert!(
        r.find("screen/lyrics").is_some(),
        "a right-to-left swipe that starts on a control opens the lyrics page"
    );
    assert!(
        !r.state.playback.playing,
        "the drag opened the lyrics instead of pressing the control"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_short_left_pull_does_not_open_the_lyrics_page() {
    let (mut state, dir) = fixture();
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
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
        r.state.playback.position_ms < 30_000,
        "the leftward drag seeks to the finger (position {} ms)",
        r.state.playback.position_ms
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn swiping_left_on_the_lyrics_page_returns_to_the_song_page() {
    let (mut state, dir) = fixture();
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.list.selected = state.list.songs.first().map(|song| song.id.clone());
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.list.selected = state.list.songs.first().map(|song| song.id.clone());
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
