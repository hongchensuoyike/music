use super::*;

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

/// The music page carries no error or prompt banner above the list: even an unconfigured app
/// and a failed round keep the rows at the body's top.
#[test]
fn the_music_page_shows_no_banner_above_the_list() {
    let (state, dir) = fixture();
    let r = rt(state);
    assert!(r.find("music/connect").is_none(), "no connect prompt");
    let [_, list_y, _, _] = r.presented("music/list").expect("the list").0;
    let [_, body_y, _, _] = r.presented("body").expect("the body").0;
    assert!(
        (list_y - body_y).abs() < 0.5,
        "the rows start at the body's top ({list_y} vs {body_y})"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A failed round is reported only on the settings card: the list stays clean and the error
/// state is waiting when the reader opens Settings.
#[test]
fn a_failed_round_shows_only_on_the_settings_page() {
    let (state, dir) = fixture();
    let mut r = rt(failed_round(state));
    assert!(
        r.find("music/sync-error").is_none(),
        "no error banner over the music list"
    );
    assert!(r.find("song/aurora").is_some(), "the list is still drawn");
    assert!(matches!(
        &r.state.cloud.conn,
        model::ConnState::Error(message) if message == "网络连接失败"
    ));

    tap(&mut r, "nav/settings");
    assert!(r.find("screen/settings").is_some());
    assert_eq!(
        text_of(&r, "settings/status-text").as_deref(),
        Some("网络连接失败"),
        "the settings card reports the failure"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A long English error, including an unbroken URL, wraps inside the settings status card
/// instead of running past its right edge.
#[test]
fn settings_status_error_wraps_long_english_text_inside_the_card() {
    let (mut state, dir) = fixture();
    state.screen = Screen::Settings;
    state.settings.account = "abc123".into();
    state.cloud.conn = model::ConnState::Error(
        "Network error: https://c3dde46650d0df0e3832b5cf280f031d.r2.cloudflarestorage.com/music: Connection Failed: tls connection init failed: unexpected end of file. Reaching R2 usually needs a working proxy or VPN."
            .to_string(),
    );
    let r = rt_sized(state, PHONE_W, 1_600.0);
    let [card_x, _, card_w, _] = r.presented("settings/status").expect("status card").0;
    let [text_x, _, text_w, text_h] = r
        .presented("settings/status-text")
        .expect("status error text")
        .0;
    assert!(
        text_x >= card_x && text_x + text_w <= card_x + card_w + 0.5,
        "the error text stays inside the card: text {text_x}..{} vs card {card_x}..{}",
        text_x + text_w,
        card_x + card_w
    );
    assert!(
        text_h > 40.0,
        "the long error wraps over several lines (height {text_h} pt)"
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
    state.drafts.form = model::SettingsForm::from_settings(&state.settings);
    state.cloud.conn = model::ConnState::Ready {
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
    assert!(matches!(r.state.cloud.conn, model::ConnState::Unset));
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
    state.cloud.conn = model::ConnState::Checking;
    state.cloud.credential_pending = true;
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
    assert!(
        state.cloud.credential_pending,
        "the launch asks the store first"
    );
    assert!(matches!(state.cloud.conn, model::ConnState::Checking));
    // Hold the cloud round so the frames below read the move, not a network attempt.
    state.cloud.sync = model::SyncState::Syncing;
    state.screen = Screen::Settings;
    let mut r = rt(state);

    // The store runs off the frame's thread; the answer lands through the app's poll.
    for _ in 0..200 {
        if !r.state.cloud.credential_pending {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
        r.frame(1.0 / 60.0);
    }
    assert!(!r.state.cloud.credential_pending, "the store answered");
    assert_eq!(
        crate::vault::load().unwrap(),
        Some(crate::vault::Credential {
            access_key: "access".into(),
            secret_key: "secret".into(),
        })
    );
    assert!(r.state.settings.is_configured());
    assert!(matches!(r.state.cloud.conn, model::ConnState::Configured));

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
    state.drafts.form.account = rune::TextEdit::new("abc123");
    state.drafts.form.access = rune::TextEdit::new("access");
    state.drafts.form.secret = rune::TextEdit::new("secret");
    // A tall enough window to hold the whole settings page, so the save button is on screen.
    let mut r = rt_sized(state, PHONE_W, 2_400.0);

    tap(&mut r, "settings/save");
    assert!(
        !matches!(r.state.cloud.conn, model::ConnState::Unset),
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
    state.layout.mobile = true;
    state.layout.phone_layout = true;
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

    // Stop the fling the vertical swipe started; on a coasting list the first touch catches
    // the scroll instead of reaching the slider.
    r.touch(9, rune::TouchPhase::Started, 10.0, 200.0, 0.2);
    r.touch(9, rune::TouchPhase::Ended, 10.0, 200.0, 0.22);
    for _ in 0..6 {
        r.frame(1.0 / 60.0);
    }

    // A sideways drag on the same slider still changes the setting.
    let [x, y, w, h] = r
        .presented("settings/row-h/slider")
        .expect("the row-height slider")
        .0;
    let hx = x + w * 0.85;
    let hy = y + h * 0.5;
    r.touch(2, rune::TouchPhase::Started, hx, hy, 0.3);
    r.frame(1.0 / 60.0);
    r.touch(2, rune::TouchPhase::Moved, hx - w * 0.55, hy + 1.0, 0.32);
    r.frame(1.0 / 60.0);
    r.touch(2, rune::TouchPhase::Ended, hx - w * 0.55, hy + 1.0, 0.34);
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
    // The credentials store is process-wide; clear_credentials below touches it.
    let _vault = crate::vault::lock();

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
    state.layout.mobile = true;
    state.layout.phone_layout = true;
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
    state.layout.mobile = true;
    state.layout.phone_layout = true;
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
    state.layout.mobile = true;
    state.layout.phone_layout = true;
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
    r.state.playback.player.as_ref().expect("a player").play();
    r.state.playback.playing = true;
    r.frame(1.0 / 60.0);

    let [x, y, w, h] = r.presented("song/progress").expect("a progress track").0;
    assert!(
        r.find("song/progress/control-field").is_none(),
        "the scrubber stays a bare track without a visible label"
    );
    let mid = y + h / 2.0;
    r.state.playback.position_ms = 0;
    r.frame(1.0 / 60.0);
    let [thumb_x, _, thumb_w, _] = r
        .presented("song/progress/control/knob")
        .expect("a scrub thumb")
        .0;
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
        r.state.playback.position_ms < 1_000,
        "a press near the start lands at {} ms",
        r.state.playback.position_ms
    );

    r.pointer_move(x + w - 1.0, mid);
    r.frame(1.0 / 60.0);
    r.pointer_up(x + w - 1.0, mid);
    r.frame(1.0 / 60.0);
    assert!(
        r.state.playback.position_ms >= 59_000,
        "dragging to the right edge lands at {} ms of {}",
        r.state.playback.position_ms,
        r.state.playback.duration_ms
    );

    // The played position stays at the dragged point (the old poll read stream time and
    // snapped it back to the start).
    for _ in 0..10 {
        r.frame(1.0 / 60.0);
    }
    assert!(
        r.state.playback.position_ms >= 59_000,
        "playback continues from the dragged point, not {} ms",
        r.state.playback.position_ms
    );
    let _ = std::fs::remove_dir_all(dir);
}
