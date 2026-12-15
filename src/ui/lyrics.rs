//! The full lyrics page: the header's back arrow returns to the page that opened it (the song
//! page's preview, or the list when the mini player's 词 did) and the track's name and artist
//! sit beside it on one line, the list in the middle scrolls and seeks, and the transport stays
//! pinned to the bottom.

use super::*;
use rune::col;
use rune_kit::Kit;

use crate::model::{Screen, State};

pub fn lyrics(s: &State, t: &AppTheme, k: &Kit, safe_bottom: f32) -> El {
    let Some(song) = s.current_song() else {
        return page_swipes(
            screen(
                s,
                "lyrics",
                Some(header_leading(
                    s,
                    t,
                    crate::t!("detail.lyrics_page"),
                    None,
                    Some(back_button(s, t)),
                )),
                body(vec![empty(
                    t,
                    icons::lyrics(24.0, t.faint),
                    crate::t!("detail.empty_title"),
                    crate::t!("detail.empty_message"),
                )]),
                None,
            ),
            false,
            lyrics_swipe,
        );
    };

    // The header names the track and the artist on one line, in the slot the page title used
    // to hold; the list below owns the rest of the page. A sideways pull in either direction —
    // right to left or left to right — is the same trip as the header's back arrow: back to
    // the page this one was opened from. The lyrics body and the header/transport run through
    // the gesture arena, so the list's own vertical scroll survives a sideways thumb drift;
    // the progress row stays outside them and keeps its scrub drag.
    let header = page_swipes(
        header_leading(
            s,
            t,
            song.credit(),
            Some(icon_button_tx(
                t,
                icons::pencil(18.0, t.text),
                "lyrics/edit",
                crate::t!("detail.edit_lyrics"),
                |s: &mut State, tx: &mut rune::Tx| s.begin_edit_lyrics(tx),
            )),
            Some(back_button(s, t)),
        ),
        false,
        lyrics_swipe,
    );
    let page = page_swipes(
        col()
            .key("lyrics/page")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(detail::lyrics_block(s, t)),
        false,
        lyrics_swipe,
    );
    let controls = detail::controls(s, t, k, safe_bottom, |transport| {
        page_swipes(transport, false, lyrics_swipe)
    });
    screen(s, "lyrics", Some(header), page, Some(controls))
}

/// Both sideways pulls close the lyrics page, back to the page that opened it.
fn lyrics_swipe(s: &mut State, _tx: &mut Tx, _way: PageSwipe) {
    s.back();
}

/// The page's back arrow: it names the page it returns to, which is the song page unless the
/// list's mini player opened the lyrics.
fn back_button(s: &State, t: &AppTheme) -> El {
    let label = if s.lyrics_back == Screen::Music {
        crate::t!("detail.back_to_list")
    } else {
        crate::t!("detail.back_to_song")
    };
    icon_button(
        t,
        icons::back(18.0, t.text),
        "lyrics/back",
        label,
        |s: &mut State| s.back(),
    )
}
