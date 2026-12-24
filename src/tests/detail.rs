use super::*;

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

/// The top bar carries the song's own name now that the block under the disc is gone, and a
/// long one is cut with an ellipsis inside the room the controls leave it. The buttons keep
/// their own width: a long title never squeezes them.
#[test]
fn a_long_title_ellipsizes_without_squeezing_the_header_buttons() {
    let (mut state, dir) = fixture();
    state.list.songs[0].title =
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.list.selected = state.list.songs.first().map(|song| song.id.clone());
    state.playback.playing_id = state.list.selected.clone();
    state.playback.lyric_index = Some(20);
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
        state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
        state.screen = Screen::Song;
        state.list.selected = state.list.songs.first().map(|song| song.id.clone());
        state.playback.lyric_index = Some(20);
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    state.screen = Screen::Song;
    state.list.selected = state.list.songs.first().map(|song| song.id.clone());
    state.playback.lyric_index = Some(20);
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

/// iOS parks the player when another app takes the audio session; when the reader comes back,
/// the transport must show the play button rather than the pause it left behind.
#[test]
fn a_system_interruption_reaches_the_transport_as_paused() {
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    r.state.playback.player.as_ref().expect("a player").play();
    r.state.playback.playing = true;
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
    r.state.playback.player.as_ref().expect("a player").pause();
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(!r.state.playback.playing);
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
    let player = state.playback.player.clone().expect("a player");
    player.play();
    state.playback.playing = true;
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
    let player = state.playback.player.clone().expect("a player");
    player.play();
    state.playback.playing = true;
    let mut tx = rune::Tx::default();
    state.handle_remote_command(crate::now_playing::RemoteCommand::Pause, &mut tx);
    assert!(
        !state.playback.playing,
        "the remote pause reached the transport"
    );
    assert!(!player.is_playing(), "the remote pause reached the player");
    let _ = std::fs::remove_dir_all(dir);
}

/// The steering-wheel / headset next and previous commands move through the same neighbour
/// logic the transport arrows use.
#[test]
fn remote_next_and_previous_switch_tracks() {
    let (state, dir) = fixture();
    let mut state = playable(state);
    let ids: Vec<String> = state
        .list
        .songs
        .iter()
        .map(|song| song.id.clone())
        .collect();
    assert!(ids.len() >= 3, "the fixture has several songs");
    let mut tx = rune::Tx::default();
    state.handle_remote_command(crate::now_playing::RemoteCommand::NextTrack, &mut tx);
    assert_eq!(state.playback.playing_id.as_deref(), Some(ids[1].as_str()));
    state.handle_remote_command(crate::now_playing::RemoteCommand::NextTrack, &mut tx);
    assert_eq!(state.playback.playing_id.as_deref(), Some(ids[2].as_str()));
    state.handle_remote_command(crate::now_playing::RemoteCommand::PreviousTrack, &mut tx);
    assert_eq!(state.playback.playing_id.as_deref(), Some(ids[1].as_str()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sleep_timer_sheet_arms_and_the_pill_counts_down() {
    let (state, dir) = fixture();
    let mut r = rt(state);
    tap(&mut r, "song/aurora");
    assert!(!r.state.playback.sleep.active());

    tap(&mut r, "song/sleep");
    assert!(r.find("sheet").is_some());
    assert!(r.find("sleep/off").is_some());
    assert!(r.find("sleep/15").is_some());
    assert!(r.find("sleep/90").is_some());

    tap(&mut r, "sleep/15");
    assert!(r.find("sheet").is_none());
    assert_eq!(r.state.playback.sleep.minutes, Some(15));
    let [_, _, w, _] = r.presented("song/sleep").unwrap().0;
    assert!(w > 38.0, "the armed pill widens to show the time ({w} pt)");

    // A second later the state has refreshed the remaining time; the pill is still there.
    r.state.poll(61.0, &mut rune::Tx::default());
    assert!(
        r.state.playback.sleep.remaining_ms < 15 * 60_000
            && r.state.playback.sleep.remaining_ms > 13 * 60_000,
        "the countdown refreshes: {} ms left",
        r.state.playback.sleep.remaining_ms
    );
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(r.find("song/sleep").is_some());

    // Past the deadline the timer clears itself and playback stays paused.
    r.state.poll(20.0 * 60.0, &mut rune::Tx::default());
    assert!(!r.state.playback.sleep.active());
    assert!(!r.state.playback.playing);
    assert_eq!(r.state.playback.sleep.remaining_ms, 0);

    tap(&mut r, "song/sleep");
    tap(&mut r, "sleep/30");
    assert_eq!(r.state.playback.sleep.minutes, Some(30));
    tap(&mut r, "song/sleep");
    tap(&mut r, "sleep/off");
    assert!(!r.state.playback.sleep.active());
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
        (r.state.playback.player.as_ref().expect("a player").volume() - r.state.settings.volume)
            .abs()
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
    r.state
        .playback
        .player
        .as_ref()
        .expect("a player")
        .set_muted(true);
    r.frame(1.0 / 60.0);

    tap(&mut r, "song/volume");
    assert!(
        r.find("volume/card").is_some(),
        "the speaker opens the card"
    );
    assert!(
        r.state.playback.player.as_ref().expect("a player").muted(),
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
        !r.state.playback.player.as_ref().expect("a player").muted(),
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
    state.playback.lyrics = model::lyrics::parse(&long_lyrics(40));
    let mut r = rt(playable(state));
    tap(&mut r, "song/lyrics-preview");
    assert!(r.find("screen/lyrics").is_some());

    // A tap on a visible line jumps playback to its timestamp.
    tap(&mut r, "song/lyric/2");
    assert_eq!(r.state.playback.position_ms, 2_000, "line 2 starts at 0:02");
    assert_eq!(r.state.playback.lyric_index, Some(2));
    assert!(
        r.state.playback.playing,
        "tapping a line starts playback from there"
    );

    // A seek to a line far below the fold brings that line to the middle of the viewport.
    r.update(|s, tx| s.seek_to_line(20, tx));
    r.frame(1.0 / 60.0);
    r.settle_all();
    assert!(
        (20_000..20_100).contains(&r.state.playback.position_ms),
        "line 20 starts at 0:20 (now {})",
        r.state.playback.position_ms
    );
    assert_eq!(r.state.playback.lyric_index, Some(20));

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

/// The turn is paced by the display, not by a timer beside it. A 60 Hz timer wake lands a few
/// milliseconds after the display link's own frame, so the disc is drawn twice per frame — 17 ms
/// of turn, then 2 ms — and the label visibly shakes. The poll asks for the next frame instead.
#[test]
fn the_playing_record_asks_for_the_next_display_frame() {
    let (state, dir) = fixture();
    let mut r = rt(playable(state));
    r.state.playback.player.as_ref().expect("a player").play();
    r.state.playback.playing = true;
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
    r.state.playback.player.as_ref().expect("a player").play();
    r.state.playback.playing = true;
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
    r.state.playback.player.as_ref().expect("a player").pause();
    r.state.playback.playing = false;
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
    state.playback.lyrics = model::lyrics::parse(&wrapped_lyrics(40));
    state.screen = Screen::Song;
    state.list.selected = state.list.songs.first().map(|song| song.id.clone());
    state.playback.playing_id = state.list.selected.clone();
    state.playback.duration_ms = 60_000;
    state.playback.position_ms = 20_000;
    state.playback.lyric_index = Some(20);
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
