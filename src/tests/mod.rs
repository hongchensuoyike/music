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
        "rune-music-test-{}-{}-{n}",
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
    assert!(r.find("song/top").is_some());
    assert!(r.find("song/lyrics-body").is_some());
    assert!(r.find("song/controls").is_some());

    let [_, _, _, h] = r.presented("song/controls").unwrap().0;
    let y = r.presented("song/controls").unwrap().0[1];
    assert!(
        y + h <= PHONE_H + TITLEBAR_H,
        "playback bar runs off the window"
    );

    tap(&mut r, "header/back");
    assert!(r.find("screen/music").is_some());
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

#[test]
fn a_connected_cloud_hides_the_form_behind_one_delete_button() {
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
fn a_phone_starts_with_the_twenty_point_top_default() {
    let (mut state, dir) = fixture();
    state.mobile = true;
    state.phone_layout = true;
    let r = rt(state);
    let [_, y, _, _] = r.presented("music/header").unwrap().0;
    assert!((y - 20.0).abs() < 0.5, "phone header starts at {y} pt");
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
