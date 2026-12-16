//! Music: a phone-shaped personal music player with an R2-backed library and a
//! complete local cache.
#![deny(unsafe_code)]

mod cache;
mod cloud;
mod i18n;
mod model;
mod now_playing;
mod scenes;
mod theme;
mod ui;
mod vault;
mod view;

// Android's Kotlin host loads this cdylib and calls `JNI_OnLoad`. `rune::android_main!` would
// export it, but the Keystore needs the app's `Application` too, so `android_jni` exports the
// entry point itself and hands Rune's host the same arguments.
#[cfg(target_os = "android")]
mod android_jni;

use rune::{App, AppSpec, Key, KeyEvent, Tx, WindowOptions};

use model::{Screen, State, PHONE_H, PHONE_W, TITLEBAR_H, WINDOW_H_MAX, WINDOW_H_MIN};

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    s.poll(clock, tx)
}

fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match &ev.key {
        Key::Escape => {
            if s.ui.delete_confirm.is_some() {
                s.ui.delete_confirm = None;
            } else if s.ui.lyrics_clear_confirm {
                s.ui.lyrics_clear_confirm = false;
            } else if s.ui.clear_cache_confirm {
                s.ui.clear_cache_confirm = false;
            } else if s.ui.remove_creds_confirm {
                s.ui.remove_creds_confirm = false;
            } else if s.playback.volume_popover {
                s.playback.volume_popover = false;
            } else if s.playback.sleep_sheet_open {
                s.playback.sleep_sheet_open = false;
            } else if s.list.reorder && s.screen == Screen::Music {
                s.toggle_reorder(tx);
            } else if s.screen != Screen::Music {
                s.back();
            } else if s.list.search_open {
                s.list.search_open = false;
                s.list.search = rune::TextEdit::new("");
            } else {
                return false;
            }
            true
        }
        Key::Text(text) if text == "/" && s.screen == Screen::Music && !s.list.reorder => {
            s.list.search_open = true;
            s.list.music_chrome.show();
            tx.focus("music/search-input", true);
            true
        }
        Key::Text(text) if text == " " && matches!(s.screen, Screen::Song | Screen::Lyrics) => {
            s.toggle_play(tx);
            true
        }
        Key::Left if matches!(s.screen, Screen::Song | Screen::Lyrics) => {
            s.prev_song(tx);
            true
        }
        Key::Right if matches!(s.screen, Screen::Song | Screen::Lyrics) => {
            s.next_song(tx);
            true
        }
        _ => false,
    }
}

pub fn start() {
    // The window, taskbar and Dock icon. Rune decodes the PNG and hands it to every window it
    // opens afterwards, so this has to happen before `run`. Mobile targets carry their own
    // launcher/bundle icons, so the bytes are desktop-only.
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    rune::set_app_icon(include_bytes!("../assets/app-icon-512.png"))
        .expect("the bundled app icon is a valid PNG");

    rune::set_app_id("music");
    let app = app();
    app.run();
}

fn app() -> App<State> {
    let spec = AppSpec::<State> {
        fonts: FONTS,
        scenes: scenes::SCENES,
        poll: Some(poll),
        on_key: Some(on_key),
        setup: Some(|s: &mut State, waker| {
            s.playback.image_cache = Some(rune::ImageCache::new(waker.clone()));
            s.playback.waker = Some(waker.clone());
            s.cloud.sync_latest.set_waker(waker.clone());
            s.cloud.upload_latest.set_waker(waker.clone());
            s.cloud.load_latest.set_waker(waker.clone());
            s.cloud.delete_latest.set_waker(waker.clone());
            s.cloud.edit_latest.set_waker(waker.clone());
            s.cloud.lyrics_latest.set_waker(waker.clone());
            s.cloud.prefetch_latest.set_waker(waker.clone());
            s.cloud.credential_latest.set_waker(waker.clone());
            s.cloud.order_latest.set_waker(waker);
        }),
        ..AppSpec::new(
            "Music",
            (PHONE_W, PHONE_H + TITLEBAR_H),
            State::new,
            view::view,
        )
    };

    let app = App::new(spec)
        .centered()
        .titlebar(rune::Titlebar::new(TITLEBAR_H))
        .on_close(|s: &mut State, _tx: &mut Tx| {
            s.stop_audio();
            // The store read outlives a closed window; nothing it brings back can land.
            s.cloud.credential_latest.cancel();
        })
        .window_options(
            WindowOptions::default()
                .resizable(true)
                .min_size((PHONE_W, WINDOW_H_MIN))
                .max_size((PHONE_W, WINDOW_H_MAX)),
        );

    let handle = app.handle();
    let remote_handle = handle.clone();
    crate::now_playing::set_remote_command_handler(Some(Box::new(move |command| {
        let handle = remote_handle.clone();
        handle.update(move |s, tx| s.handle_remote_command(command, tx));
    })));

    let app = app.on_ready(move |_window| {
        let handle = handle.clone();
        handle.update(|s, tx| {
            s.ui.ready = true;
            s.refresh_cache_stats();
            s.start_sync_if_configured(tx);
            tx.instant();
        });
    });
    app
}

/// Embedded UI fonts: three Inter faces plus the full Noto Sans CJK SC face, so Chinese
/// renders identically on Windows, macOS, Linux, iOS and Android.
const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/Inter-Regular.ttf"),
    include_bytes!("../assets/Inter-Medium.ttf"),
    include_bytes!("../assets/Inter-SemiBold.ttf"),
    include_bytes!("../assets/NotoSansCJKsc-Regular.otf"),
];

#[cfg(test)]
mod tests;
