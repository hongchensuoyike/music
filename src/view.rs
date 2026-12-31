//! Root view: one phone column, the current page, and every floating layer.

use rune::{col, row, text, Cx, El};

use crate::model::{Screen, State, PHONE_W, TABLET_MIN_W};
use crate::theme::{self, metrics, AppTheme};
use crate::ui;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.is_dark(cx.system_dark());
    // The bottom safe area (the home indicator on a phone) lifts the content of pinned
    // footers while their surfaces still paint to the window's bottom edge.
    let safe_bottom = cx.safe_area()[2].max(0.0);
    let t = theme::theme(dark);
    let k = theme::kit(dark);
    cx.caption_color(t.text);

    let screen = match s.screen {
        Screen::Music => ui::music::music(s, &t, &k),
        Screen::Song => ui::detail::detail(s, &t, &k, safe_bottom),
        Screen::Lyrics => ui::lyrics::lyrics(s, &t, &k, safe_bottom),
        Screen::Add => ui::add::add(s, &t, &k, safe_bottom),
        Screen::Settings => ui::settings::settings(s, &t, &k),
        Screen::Edit => ui::edit::edit(s, &t, &k, safe_bottom),
        Screen::EditLyrics => ui::edit::edit_lyrics(s, &t, &k, safe_bottom),
    };

    // The page plans the song page's lyric window from the window's height, so the root
    // reports every resize; the chrome above the page is not room for content.
    let chrome_h = cx.chrome_insets().height;
    let mut root = col()
        .key("phone")
        .w_full()
        .h_full()
        .fill(t.bg)
        .on_layout_tx(move |s: &mut State, [_, _, w, h], tx: &mut rune::Tx| {
            // A resize only needs a redraw when it changes how many lyric rows the song page
            // can hold; the height alone must not force an instant commit, or a transition
            // landing in the same frame would snap.
            if h > 0.0
                && ((s.layout.window_h - h).abs() > 0.5
                    || (s.layout.chrome_h - chrome_h).abs() > 0.5)
            {
                let was = crate::ui::detail::page_rows(s, safe_bottom);
                s.layout.window_h = h;
                s.layout.chrome_h = chrome_h;
                if crate::ui::detail::page_rows(s, safe_bottom) != was {
                    tx.instant();
                }
            }
            // A phone gets the 20 pt top default; a tablet keeps the desktop's zero.
            if w > 0.0 && h > 0.0 {
                let phone = s.layout.mobile && w.min(h) < TABLET_MIN_W;
                if s.update_phone_layout(phone) {
                    tx.instant();
                }
            }
            if cfg!(target_arch = "wasm32") || s.layout.mobile || h <= 0.0 {
                return;
            }
            if (w - PHONE_W).abs() > 0.5 {
                tx.resize_window_instant((PHONE_W, h));
            }
        });

    let insets = cx.chrome_insets();
    if insets.height > 0.0 {
        root = root.child(titlebar(&t, insets));
    }
    root = root.child(screen);
    let mut layers: Vec<El> = Vec::new();

    if let Some(id) = &s.ui.delete_confirm {
        let title = s
            .list
            .songs
            .iter()
            .find(|song| &song.id == id)
            .map(|song| song.title.clone())
            .unwrap_or_else(|| crate::t!("sheet.this_song").into());
        ui::sheet(
            &k,
            &t,
            &mut layers,
            crate::t!("sheet.delete_title"),
            crate::tf!("sheet.delete_message", &[("title", &title)]),
            vec![
                ui::danger_tx(&t, crate::t!("common.delete"), "delete/confirm", |s, tx| {
                    s.confirm_delete(tx);
                }),
                ui::secondary(&t, crate::t!("common.cancel"), "delete/cancel", true, |s| {
                    s.ui.delete_confirm = None;
                }),
            ],
            |s: &mut State| s.ui.delete_confirm = None,
        );
    }
    if s.ui.lyrics_clear_confirm {
        ui::sheet(
            &k,
            &t,
            &mut layers,
            crate::t!("edit.lyrics_empty_title"),
            crate::t!("edit.lyrics_empty_message"),
            vec![
                ui::danger(
                    &t,
                    crate::t!("common.delete"),
                    "lyrics-clear/confirm",
                    |s| {
                        s.ui.lyrics_clear_confirm = false;
                        s.clear_lyrics();
                    },
                ),
                ui::secondary(
                    &t,
                    crate::t!("common.cancel"),
                    "lyrics-clear/cancel",
                    true,
                    |s| {
                        s.ui.lyrics_clear_confirm = false;
                    },
                ),
            ],
            |s: &mut State| s.ui.lyrics_clear_confirm = false,
        );
    }
    if s.ui.clear_cache_confirm {
        ui::sheet(
            &k,
            &t,
            &mut layers,
            crate::t!("sheet.cache_title"),
            crate::t!("sheet.cache_message"),
            vec![
                ui::danger_tx(
                    &t,
                    crate::t!("sheet.cache_confirm"),
                    "cache/confirm",
                    |s, tx| {
                        s.ui.clear_cache_confirm = false;
                        s.clear_cache(tx);
                    },
                ),
                ui::secondary(&t, crate::t!("common.cancel"), "cache/cancel", true, |s| {
                    s.ui.clear_cache_confirm = false;
                }),
            ],
            |s: &mut State| s.ui.clear_cache_confirm = false,
        );
    }
    if s.ui.remove_creds_confirm {
        ui::sheet(
            &k,
            &t,
            &mut layers,
            crate::t!("sheet.creds_title"),
            crate::t!("sheet.creds_message"),
            vec![
                ui::danger_tx(
                    &t,
                    crate::t!("sheet.creds_confirm"),
                    "creds/confirm",
                    |s, tx| {
                        s.clear_credentials(tx);
                    },
                ),
                ui::secondary(&t, crate::t!("common.cancel"), "creds/cancel", true, |s| {
                    s.ui.remove_creds_confirm = false;
                }),
            ],
            |s: &mut State| s.ui.remove_creds_confirm = false,
        );
    }
    if s.playback.sleep_sheet_open {
        let message = if s.playback.sleep.active() {
            crate::tf!(
                "sheet.sleep_remaining",
                &[(
                    "time",
                    &crate::model::time_text(s.playback.sleep.remaining_ms)
                )]
            )
        } else {
            crate::t!("sheet.sleep_message").to_string()
        };
        let mut actions = vec![ui::option_row(
            &t,
            "sleep/off",
            crate::t!("sheet.sleep_off"),
            !s.playback.sleep.active(),
            |s: &mut State, tx: &mut rune::Tx| s.cancel_sleep(tx),
        )];
        actions.extend(crate::model::timer::SLEEP_CHOICES.iter().map(|&minutes| {
            ui::option_row(
                &t,
                &format!("sleep/{minutes}"),
                crate::tf!("sheet.sleep_minutes", &[("minutes", &minutes)]),
                s.playback.sleep.minutes == Some(minutes),
                move |s: &mut State, tx: &mut rune::Tx| s.set_sleep(minutes, tx),
            )
        }));
        ui::sheet(
            &k,
            &t,
            &mut layers,
            crate::t!("sheet.sleep_title"),
            message,
            actions,
            |s: &mut State| s.playback.sleep_sheet_open = false,
        );
    }
    root = root.children(layers);
    // The level card floats above whichever bar holds the speaker: the song page's transport,
    // or the list's mini player, which sits on top of the bottom navigation.
    let level_bottom = match s.screen {
        Screen::Song | Screen::Lyrics => Some(ui::detail::controls_h(safe_bottom) + metrics::GAP),
        Screen::Music if s.current_song().is_some() && s.playback.player.is_some() => {
            Some(ui::music::MINI_H + s.settings.nav_h as f32 + metrics::GAP)
        }
        _ => None,
    };
    if s.playback.volume_popover {
        if let Some(bottom) = level_bottom {
            root = root.child(ui::detail::volume_popover(s, &t, &k, bottom));
        }
    }
    if let Some(message) = &s.ui.toast {
        root = root.child(
            col()
                .key("toast-layer")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .justify_end()
                .items_center()
                .pb(metrics::n(56))
                .a11y_hidden()
                .child(ui::toast(&t, message)),
        );
    }
    root
}

fn titlebar(t: &AppTheme, insets: rune::ChromeInsets) -> El {
    row()
        .key("window/titlebar")
        .w_full()
        .h(insets.height)
        .fill(t.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.line)
        .pl(insets.leading.max(16.0))
        .pr(insets.trailing.max(16.0))
        .center_y()
        .window_drag()
        .child(
            text(crate::t!("app.name"))
                .key("window/titlebar/title")
                .font(ui::LABEL)
                .color(t.muted),
        )
}
