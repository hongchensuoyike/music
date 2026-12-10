//! The full lyrics page: the header's down chevron returns to the song page, the list in the
//! middle scrolls and seeks, and the transport stays pinned to the bottom.

use super::*;
use rune::{col, text};
use rune_kit::Kit;

use crate::model::State;

pub fn lyrics(s: &State, t: &AppTheme, k: &Kit) -> El {
    let Some(song) = s.current_song() else {
        return screen(
            s,
            "lyrics",
            Some(header_leading(
                s,
                t,
                crate::t!("detail.lyrics_page"),
                None,
                Some(back_button(t)),
            )),
            body(vec![empty(
                t,
                icons::lyrics(24.0, t.faint),
                crate::t!("detail.empty_title"),
                crate::t!("detail.empty_message"),
            )]),
            None,
        );
    };

    screen(
        s,
        "lyrics",
        Some(header_leading(
            s,
            t,
            crate::t!("detail.lyrics_page"),
            None,
            Some(back_button(t)),
        )),
        col()
            .key("lyrics/page")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                col()
                    .key("lyrics/info")
                    .w_full()
                    .items_center()
                    .gap(metrics::n(1))
                    .pt(metrics::GAP)
                    .pb(metrics::GAP)
                    .px(metrics::PAD)
                    .child(
                        text(song.title.clone())
                            .font(LABEL)
                            .color(t.text)
                            .w_full()
                            .align(Align::Center)
                            .truncate(),
                    )
                    .child(
                        text(song.subtitle())
                            .font(TIME)
                            .color(t.muted)
                            .w_full()
                            .align(Align::Center)
                            .truncate(),
                    ),
            )
            .child(detail::lyrics_block(s, t)),
        Some(detail::controls(s, t, k)),
    )
}

fn back_button(t: &AppTheme) -> El {
    icon_button(
        t,
        icons::down(19.0, t.text),
        "lyrics/collapse",
        crate::t!("detail.back_to_song"),
        |s: &mut State| s.back(),
    )
}
