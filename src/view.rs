//! Root view: one phone column, the current page, and every floating layer.

use rune::{col, row, text, Cx, El};

use crate::model::{Screen, State, PHONE_W, TABLET_MIN_W};
use crate::theme::{self, metrics, AppTheme};
use crate::ui;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.is_dark(cx.system_dark());
    let t = theme::theme(dark);
    let k = theme::kit(dark);
    cx.caption_color(t.text);

    let screen = match s.screen {
        Screen::Music => ui::music::music(s, &t, &k),
        Screen::Song => ui::detail::detail(s, &t, &k),
        Screen::Add => ui::add::add(s, &t, &k),
        Screen::Settings => ui::settings::settings(s, &t, &k),
    };

    let mut root = col()
        .key("phone")
        .w_full()
        .h_full()
        .fill(t.bg)
        .on_layout_tx(|s: &mut State, [_, _, w, h], tx: &mut rune::Tx| {
            // A phone gets the 20 pt top default; a tablet keeps the desktop's zero.
            if w > 0.0 && h > 0.0 {
                let phone = s.mobile && w.min(h) < TABLET_MIN_W;
                if s.update_phone_layout(phone) {
                    tx.instant();
                }
            }
            if cfg!(target_arch = "wasm32") || s.mobile || h <= 0.0 {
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

    if let Some(id) = &s.delete_confirm {
        let title = s
            .songs
            .iter()
            .find(|song| &song.id == id)
            .map(|song| song.title.clone())
            .unwrap_or_else(|| "这首歌".into());
        root = root.child(ui::sheet(
            &t,
            "删除歌曲",
            format!("将从 R2 和本机缓存中删除《{title}》。此操作不可撤销。"),
            vec![
                ui::danger_tx(&t, "删除", "delete/confirm", |s, tx| {
                    s.confirm_delete(tx);
                }),
                ui::secondary(&t, "取消", "delete/cancel", true, |s| {
                    s.delete_confirm = None;
                }),
            ],
            |s: &mut State| s.delete_confirm = None,
        ));
    }
    if s.clear_cache_confirm {
        root = root.child(ui::sheet(
            &t,
            "清空本地缓存",
            "会删除本机保存的音频、歌词和封面；歌曲列表与 R2 文件保留，下次播放时再下载。",
            vec![
                ui::danger_tx(&t, "清空缓存", "cache/confirm", |s, tx| {
                    s.clear_cache_confirm = false;
                    s.clear_cache(tx);
                }),
                ui::secondary(&t, "取消", "cache/cancel", true, |s| {
                    s.clear_cache_confirm = false;
                }),
            ],
            |s: &mut State| s.clear_cache_confirm = false,
        ));
    }
    if s.remove_creds_confirm {
        root = root.child(ui::sheet(
            &t,
            "清除 R2 凭据",
            "只删除这台设备保存的 Access Key。R2 上的歌曲和本机缓存不会被删除。",
            vec![
                ui::danger_tx(&t, "清除凭据", "creds/confirm", |s, tx| {
                    s.clear_credentials(tx);
                }),
                ui::secondary(&t, "取消", "creds/cancel", true, |s| {
                    s.remove_creds_confirm = false;
                }),
            ],
            |s: &mut State| s.remove_creds_confirm = false,
        ));
    }
    if let Some(message) = &s.toast {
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
            text("Rune Music")
                .key("window/titlebar/title")
                .font(ui::LABEL)
                .color(t.muted),
        )
}
