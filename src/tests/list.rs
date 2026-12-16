use super::*;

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
    let template = state.list.songs[0].clone();
    let now = model::now_ms();
    state.list.songs = (0..120)
        .map(|i| model::song::Song {
            id: format!("track-{i:03}"),
            title: format!("Track {i:03}"),
            added_ms: now - i * 1_000,
            ..template.clone()
        })
        .collect();
    let playing = "track-090".to_string();
    state.list.selected = Some(playing.clone());
    state.playback.playing_id = Some(playing.clone());
    state.playback.player = Some(silent_player());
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

/// The top bar is fixed at the top and the mini player floats over the rows: tucking the mini
/// player away at the end of the list must never resize the viewport or move the rows.
#[test]
fn the_rows_hold_their_place_when_the_list_hits_its_end() {
    let (state, dir, _playing) = crowded_playing();
    let mut r = rt(state);
    let [_, header_y, _, header_h] = r.presented("music/header").unwrap().0;
    let hand = |r: &mut Runtime<State>, target: f32| {
        r.update(move |_, tx| {
            tx.scroll_to_with_hand("body", 0.0, target, rune::Spring::new(0.2, 0.0))
        });
    };

    // Down to the end: the mini player is away by the time the list lands, and the top bar
    // stays exactly where it was.
    hand(&mut r, 6000.0);
    for _ in 0..150 {
        r.frame(1.0 / 60.0);
    }
    assert_eq!(
        r.state.list.music_chrome.mini_h.get(),
        0.0,
        "the mini player is away"
    );
    let [_, after_y, _, after_h] = r.presented("music/header").unwrap().0;
    assert!(
        (after_y - header_y).abs() < 0.5 && (after_h - header_h).abs() < 0.5,
        "the top bar stays fixed"
    );

    // Pull back up a strip: the mini player comes home.
    let up = r.state.list.music_chrome.offset() - 80.0;
    hand(&mut r, up);
    for _ in 0..150 {
        r.frame(1.0 / 60.0);
    }
    let [_, _, _, mini_h] = r.presented("music/mini").unwrap().0;
    assert!(
        (mini_h - 58.0).abs() < 0.5,
        "the mini player is back ({mini_h} pt)"
    );

    // Down again into the last strip of the list: the mini player tucks away, and no frame
    // may carry a row back up the page.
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
        "the rows travel back up as the mini player tucks away: {back:?}"
    );
    assert_eq!(
        r.state.list.music_chrome.mini_h.get(),
        0.0,
        "the end of the list keeps the mini player away instead of flicking it back in"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The top bar and its page-coloured block stay fixed at the top while the list scrolls; only
/// the mini player below the rows tucks away and comes back on a pull up. A programmatic
/// landing never moves it, and the navigation stays on the window's bottom edge.
#[test]
fn the_mini_player_tucks_away_while_the_header_stays_fixed() {
    let (state, dir, _playing) = crowded_playing();
    let mut r = rt(state);
    let [_, bar_y, _, bar_h] = r.presented("music/header").unwrap().0;
    assert!((bar_h - 58.0).abs() < 0.5, "the bar is {bar_h} pt");
    // The bar keeps its block above the body, so the first block starts right under it with
    // no second top inset.
    let [_, body_y, _, _] = r.presented("body").unwrap().0;
    assert!(
        (body_y - (bar_y + bar_h)).abs() < 0.5,
        "the body starts under the fixed bar ({body_y} pt)"
    );
    let [_, block_y, _, _] = r.presented("music/connect").unwrap().0;
    assert!(
        (block_y - body_y).abs() < 0.5,
        "the first block starts at the body's top ({block_y} pt)"
    );
    let [_, nav_y, _, nav_h] = r.presented("bottom-nav").unwrap().0;

    // Rolling on down the list: the mini player leaves, the top bar and navigation stay.
    r.update(|_, tx| tx.scroll_to_instant("body", 0.0, 160.0));
    r.frame(1.0 / 60.0);
    // The instant scroll above already told the observer where the list is; a pull further on
    // is the reader's own motion and tucks the mini player away.
    r.state
        .list
        .music_chrome
        .follow(amount(220.0, rune::ScrollSource::Direct));
    for _ in 0..40 {
        r.frame(1.0 / 60.0);
    }
    let [_, now_bar_y, _, now_bar_h] = r.presented("music/header").unwrap().0;
    assert!(
        (now_bar_y - bar_y).abs() < 0.5 && (now_bar_h - bar_h).abs() < 0.5,
        "the top bar stays fixed ({now_bar_y}, {now_bar_h} pt)"
    );
    let [_, now_body_y, _, _] = r.presented("body").unwrap().0;
    assert!(
        (now_body_y - body_y).abs() < 0.5,
        "the body stays under the fixed bar ({now_body_y} pt)"
    );
    let [_, _, _, mini_h] = r.presented("music/mini").unwrap().0;
    assert!(mini_h < 0.5, "the mini player is tucked away ({mini_h} pt)");
    let [_, now_y, _, now_h] = r.presented("bottom-nav").unwrap().0;
    assert!(
        ((now_y + now_h) - (nav_y + nav_h)).abs() < 0.5,
        "the navigation keeps the window's bottom edge"
    );

    // Pulling back up the list brings the mini player home.
    r.update(|_, tx| tx.scroll_to_instant("body", 0.0, 80.0));
    r.frame(1.0 / 60.0);
    r.state
        .list
        .music_chrome
        .follow(amount(40.0, rune::ScrollSource::Momentum));
    for _ in 0..40 {
        r.frame(1.0 / 60.0);
    }
    let [_, _, _, now_bar_h] = r.presented("music/header").unwrap().0;
    assert!(
        (now_bar_h - 58.0).abs() < 0.5,
        "the top bar is still {now_bar_h} pt"
    );
    let [_, _, _, mini_h] = r.presented("music/mini").unwrap().0;
    assert!(
        (mini_h - 58.0).abs() < 0.5,
        "the mini player is back ({mini_h} pt)"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The direction the observer reports is what moves the mini player: programmatic motion (the
/// playing row centred on arrival, a glide) and a layout pass leave it as it is, while any
/// pull back up, and the very top, brings it out.
#[test]
fn the_scroll_direction_decides_when_the_mini_player_is_out() {
    let (state, dir) = fixture();
    let chrome = state.list.music_chrome.clone();
    assert_eq!(
        chrome.mini_h.get(),
        58.0,
        "the list opens with its mini player out"
    );

    chrome.follow(amount(60.0, rune::ScrollSource::Direct));
    assert_eq!(
        chrome.mini_h.get(),
        0.0,
        "scrolling on hides the mini player"
    );
    assert_eq!(chrome.opacity.get(), 0.0, "and fades it out");

    // A page landing centres the playing row; that is not the reader's own motion.
    chrome.follow(amount(400.0, rune::ScrollSource::Programmatic));
    assert_eq!(chrome.mini_h.get(), 0.0, "a programmatic landing leaves it");

    chrome.follow(amount(399.0, rune::ScrollSource::None));
    assert_eq!(chrome.mini_h.get(), 0.0, "a layout pass leaves it too");

    chrome.follow(amount(360.0, rune::ScrollSource::Momentum));
    assert_eq!(
        chrome.mini_h.get(),
        58.0,
        "pulling back brings the mini player in"
    );

    chrome.follow(amount(600.0, rune::ScrollSource::Direct));
    assert_eq!(chrome.mini_h.get(), 0.0, "and moving on hides it again");
    chrome.follow(amount(0.0, rune::ScrollSource::Direct));
    assert_eq!(
        chrome.mini_h.get(),
        58.0,
        "the top always shows the mini player"
    );

    // A bounce at the end of the list reports a small backward offset; that is not a pull
    // back up and must not bring the mini player out and in again.
    chrome.follow(at_end(371.0, rune::ScrollSource::Direct));
    assert_eq!(
        chrome.mini_h.get(),
        0.0,
        "the end of the list keeps the mini player away"
    );
    chrome.follow(at_end(368.0, rune::ScrollSource::Direct));
    assert_eq!(
        chrome.mini_h.get(),
        0.0,
        "a bounce at the end is not a pull back"
    );
    // Pulling up from the end is, though.
    chrome.follow(with_max(360.0, 371.0, rune::ScrollSource::Direct));
    assert_eq!(
        chrome.mini_h.get(),
        58.0,
        "pulling up at the end brings it in"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A trackpad can report sub-point steps (iPhone Mirroring streams many tiny continuous
/// deltas), so the two-point turn has to accumulate across frames instead of comparing each
/// frame to the last one. Tiny steps downward tuck the mini player away; tiny steps back up
/// bring it home.
#[test]
fn trackpad_micro_steps_tuck_and_restore_the_mini_player() {
    let (state, dir) = fixture();
    let chrome = state.list.music_chrome.clone();
    chrome.follow(amount(100.0, rune::ScrollSource::Programmatic));
    for i in 1..=8 {
        chrome.follow(amount(100.0 + i as f32 * 0.5, rune::ScrollSource::Direct));
    }
    assert_eq!(
        chrome.mini_h.get(),
        0.0,
        "small downward steps add up and tuck the mini player away"
    );
    for i in 1..=8 {
        chrome.follow(amount(104.0 - i as f32 * 0.5, rune::ScrollSource::Direct));
    }
    assert_eq!(
        chrome.mini_h.get(),
        58.0,
        "small upward steps add up and bring the mini player home"
    );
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
        r.state.list.music_chrome.offset() > 200.0,
        "the list is scrolled ({})",
        r.state.list.music_chrome.offset()
    );

    tap(&mut r, "nav/music");
    // The tab glides rather than jumps, so let the glide land.
    for _ in 0..90 {
        r.frame(1.0 / 60.0);
    }
    assert!(
        r.state.list.music_chrome.offset() < 0.5,
        "the tab returns the list to its start ({})",
        r.state.list.music_chrome.offset()
    );
    let _ = std::fs::remove_dir_all(dir);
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
        assert_eq!(r.state.list.selected.as_deref(), Some("aurora"));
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

/// The cover an edit (or an upload) wrote to this device's cache is what the list and the
/// song page show: the row decodes a thumbnail without a relaunch, and the page that was
/// looking at the generated label adopts the file the moment the edit lands.
#[test]
fn a_cached_cover_reaches_the_row_and_the_song_page() {
    const PNG: &[u8] = include_bytes!("../../assets/app-icon-512.png");
    let (mut state, dir) = fixture();
    let root = dir.join("cache");
    let song = state.list.songs[0].clone();
    std::fs::create_dir_all(song.dir_in(&root)).unwrap();
    std::fs::write(song.dir_in(&root).join("cover.png"), PNG).unwrap();
    state.list.songs[0].cover_ext = Some("png".into());
    state.refresh_cache_stats();
    assert!(
        state.list.songs[0].cached_cover,
        "the cache scan finds the file"
    );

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
        r.state.playback.cover_image.is_some(),
        "the song page reads the cover the edit just wrote"
    );

    // Opening the song does not wait for `load_song`'s audio decode to draw the label.
    r.state.playback.cover_image = None;
    tap(&mut r, &format!("song/{}", song.id));
    assert!(
        r.state.playback.cover_image.is_some(),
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
    let song = state.list.songs[0].clone();
    let path = song.dir_in(&root).join("cover.png");
    std::fs::create_dir_all(song.dir_in(&root)).unwrap();
    std::fs::write(&path, PNG).unwrap();
    state.list.songs[0].cover_ext = Some("png".into());
    state.refresh_cache_stats();
    let mut r = rt(state);
    let first = r.state.cover_thumb(&song.id).expect("first cover").id();

    // The edit wrote a new picture over the same name and bumped the asset revision.
    let mut next = PNG.to_vec();
    next.extend_from_slice(b"revision 2");
    std::fs::write(&path, &next).unwrap();
    r.state.list.songs[0].assets_rev += 1;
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
        .list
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
    state.list.selected = Some(song.id.clone());
    state.playback.playing_id = Some(song.id.clone());
    state.finish_load(Ok(model::LoadedSong {
        player,
        duration_ms: 1_000,
        cover: None,
        lyrics: None,
    }));

    let song = state
        .list
        .songs
        .iter()
        .find(|s| s.id == "paper-moon")
        .unwrap();
    assert!(
        song.cached_audio,
        "a loaded song is cached without a restart"
    );
    assert_eq!(state.ui.cache_dirs, 1);
    assert_eq!(state.ui.cache_files, 1);
    assert!(state.playback.player.is_some());
    state.stop_audio();
    let _ = std::fs::remove_dir_all(dir);
}

/// Opening a song that is already on this device decodes it; nothing is downloading, and a
/// decode is quick enough that the page stays quiet instead of naming a cache that never sticks.
#[test]
fn opening_a_cached_song_shows_no_notice() {
    let (state, dir) = fixture();
    let mut s = playable(state);
    let selected = s.list.selected.clone().expect("the page has a song");
    assert!(
        s.list
            .songs
            .iter()
            .find(|song| song.id == selected)
            .is_some_and(|song| song.cached_audio),
        "the fixture's first song is on this device"
    );
    s.playback.audio_loading = true;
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
    s.playback.audio_loading = true;
    s.list.selected = Some("paper-moon".into());
    s.playback.playing_id = s.list.selected.clone();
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

/// The reorder button is the only way in: it swaps the header's add and search controls for
/// the hint and a done button, and the rows stop opening songs while the mode is on.
#[test]
fn the_reorder_button_opens_the_drag_mode() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    assert!(r.find("music/reorder").is_some());
    assert!(r.find("music/add").is_some());

    tap(&mut r, "music/reorder");
    assert!(r.state.list.reorder, "the button turns the mode on");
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
    assert!(!r.state.list.reorder, "Escape leaves the mode");
    assert!(r.find("music/add").is_some(), "and the bar comes back");

    tap(&mut r, "music/reorder");
    tap(&mut r, "music/reorder");
    assert!(!r.state.list.reorder, "the same button leaves the mode");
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
    state.list.songs.truncate(1);
    state.list.selected = None;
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
    assert!(r.state.list.reorder);

    tap(&mut r, "music/search");
    assert!(!r.state.list.reorder, "search closes the mode first");
    assert!(r.state.list.search_open);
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
            .list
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
            .list
            .songs
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["paper-moon", "aurora", "harbor"],
        "the pinned song comes first"
    );
    assert_eq!(
        r.state
            .list
            .songs
            .iter()
            .map(|s| s.position)
            .collect::<Vec<_>>(),
        [Some(1024), Some(2048), Some(3072)],
        "a pin numbers the whole list like a drag"
    );
    assert!(r.state.list.reorder, "the mode stays open for the next pin");
    assert!(r.find("screen/music").is_some(), "a pin never opens a song");
    assert!(
        r.state
            .ui
            .toast
            .as_deref()
            .is_some_and(|toast| toast.contains("Paper Moon")),
        "the toast names the song that moved: {:?}",
        r.state.ui.toast
    );

    // Pinning the song already first changes nothing and still confirms.
    tap(&mut r, "song/paper-moon/pin");
    assert_eq!(
        r.state
            .list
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
            .list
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
        .list
        .songs
        .iter()
        .position(|s| s.id == "paper-moon")
        .unwrap();
    state.list.songs[idx].cover_ext = Some("png".into());
    let song = state.list.songs[idx].clone();
    state.screen = Screen::Song;
    state.list.selected = Some(song.id.clone());
    state.playback.playing_id = Some(song.id.clone());
    let mut r = rt(state);
    assert!(
        r.state.playback.cover_image.is_none(),
        "the label starts empty"
    );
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
        r.state.playback.cover_image.is_some(),
        "the open song page adopts the cover the round wrote"
    );
    assert!(
        !r.state.list.songs[idx].cached_audio,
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
