use super::*;

#[test]
fn dragging_the_lyrics_with_the_mouse_scrolls_without_seeking() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Lyrics;
    state.playback.playing = true;
    state.playback.duration_ms = 900_000;
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.playback.lyric_index = Some(0);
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
        r.state.playback.position_ms, 0,
        "a drag must not seek to the line it started on"
    );
    assert!(
        r.state.playback.lyric_hold_until > 0.0,
        "a manual drag starts the follow hold"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn scrolling_the_lyrics_pauses_the_follow_for_three_seconds() {
    let (mut state, dir) = fixture();
    state.playback.playing = true;
    state.playback.lyric_index = Some(0);
    let mut tx = rune::Tx::default();

    state.playback.lyric_scroll_events.set(1.0);
    state.poll(10.0, &mut tx);
    assert_eq!(
        state.playback.lyric_hold_until,
        10.0 + model::LYRIC_HOLD_SECS
    );
    assert_eq!(state.lyric_hold_remaining(), 3);

    state.poll(12.5, &mut tx);
    assert!(
        state.playback.lyric_hold_until > 0.0,
        "still within the hold"
    );
    assert_eq!(state.lyric_hold_remaining(), 1);

    state.poll(13.1, &mut tx);
    assert_eq!(
        state.playback.lyric_hold_until, 0.0,
        "the hold expires after 3 s"
    );
    assert_eq!(state.lyric_hold_remaining(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_wheel_scroll_starts_the_lyrics_hold_and_shows_the_pill() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Lyrics;
    state.playback.playing = true;
    state.playback.duration_ms = 900_000;
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.playback.lyric_index = Some(0);
    let mut r = rt(state);

    let [x, y, w, h] = r.presented("song/lyrics-body").unwrap().0;
    r.wheel(x + w / 2.0, y + h / 2.0, -120.0);
    for _ in 0..12 {
        r.frame(1.0 / 60.0);
    }
    assert!(
        r.state.playback.lyric_hold_until > 0.0,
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
    state.playback.playing = true;
    state.playback.duration_ms = 900_000;
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.playback.lyric_index = Some(0);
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
        r.state.playback.lyric_hold_until > 0.0,
        "a finger pan must start the hold"
    );
    assert_eq!(
        r.state.playback.position_ms, 0,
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
    state.playback.playing = true;
    state.playback.duration_ms = 900_000;
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.playback.lyric_index = Some(0);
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(45));
    let mut r = rt(playable(state));
    tap(&mut r, "song/lyrics-preview");
    r.state.playback.playing = true;
    r.state.playback.player.as_ref().expect("a player").play();
    r.frame(1.0 / 60.0);

    let [x, y, w, h] = r.presented("song/lyrics-body").unwrap().0;
    r.wheel(x + w / 2.0, y + h / 2.0, -120.0);
    for _ in 0..8 {
        r.frame(1.0 / 60.0);
    }
    assert!(
        r.state.playback.lyric_hold_until > 0.0,
        "the wheel started the hold"
    );

    // Playback jumps to the middle of the song while the user is reading; the highlight
    // moves but the viewport must stay put.
    r.state
        .playback
        .player
        .as_ref()
        .expect("a player")
        .seek(20.0);
    for _ in 0..6 {
        r.frame(1.0 / 60.0);
    }
    assert_eq!(r.state.playback.lyric_index, Some(20));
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
    assert_eq!(r.state.playback.lyric_hold_until, 0.0);
    assert!(r.find("song/lyrics-hold").is_none());
    let index = r.state.playback.lyric_index.expect("a current line");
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
    r.state.playback.player.as_ref().expect("a player").play();
    r.state.playback.playing = true;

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
    r.state.playback.player.as_ref().expect("a player").pause();
    r.state.playback.playing = false;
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

/// A song with only a few lines has nothing to fill the page with: it keeps its own spacing
/// and sits in the middle, with as much room above as below.
#[test]
fn a_short_lyric_sheet_sits_in_the_middle_of_the_page() {
    let (mut state, dir) = fixture();
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(3));
    state.screen = Screen::Song;
    state.list.selected = state.list.songs.first().map(|song| song.id.clone());
    state.playback.playing_id = state.list.selected.clone();
    state.playback.duration_ms = 60_000;
    state.playback.position_ms = 1_000;
    state.playback.lyric_index = Some(1);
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
    assert_eq!(r.state.drafts.edit.title.text, "Aurora");
    assert_eq!(r.state.drafts.edit.artist.text, "Aria");

    tap(&mut r, "edit/lyrics");
    assert!(r.find("screen/edit-lyrics").is_some());
    assert!(
        r.state
            .drafts
            .lyrics_edit
            .text
            .text
            .contains("across the quiet harbour"),
        "the editor opens on the cached lyrics"
    );

    // Without a credential the save is refused and the page says why instead of closing.
    tap(&mut r, "edit-lyrics/save");
    assert!(r.state.drafts.lyrics_edit.error.is_some());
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
    assert!(r.state.ui.lyrics_clear_confirm);
    tap(&mut r, "lyrics-clear/cancel");
    assert!(!r.state.ui.lyrics_clear_confirm);
    assert!(
        r.state.drafts.lyrics_edit.text.text.contains("[00:12.00]"),
        "a cancelled delete keeps the buffer"
    );
    assert!(r
        .state
        .list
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
