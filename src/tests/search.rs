use super::*;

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
    assert!(!r.state.list.search_open, "a downward pull is not a search");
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
    assert!(r.state.list.search_open, "a left swipe opens the box");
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
    assert!(state.list.songs.iter().all(|song| song.position.is_none()));

    // Only reorder mode may change the order.
    state.move_song(2, 0, &mut tx);
    assert_eq!(
        state
            .list
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["aurora", "harbor", "paper-moon"],
        "a move outside reorder mode changes nothing"
    );

    state.list.reorder = true;
    state.move_song(2, 0, &mut tx);
    assert_eq!(
        state
            .list
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["paper-moon", "aurora", "harbor"]
    );
    assert_eq!(
        state
            .list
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
            .list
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
    state.list.search = rune::TextEdit::new("a");
    state.move_song(2, 0, &mut tx);
    assert_eq!(
        state
            .list
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["aurora", "harbor", "paper-moon"]
    );
    let _ = std::fs::remove_dir_all(dir);
}
