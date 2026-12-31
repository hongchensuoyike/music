//! Editing one song: its text fields and cover on one page, its lyrics on another.
//!
//! Every save is written to R2 first and to this device only after that succeeds, so the
//! cloud stays the single source of truth: a failed save leaves the local copy exactly as it
//! was, and the next launch pulls the truth back.

use super::*;
use rune::{row, text, FileDialogOptions, Tx};
use rune_kit::{Kit, TextArea, TextInput};

use crate::model::State;

pub fn edit(s: &State, t: &AppTheme, k: &Kit, safe_bottom: f32) -> El {
    let mut items: Vec<El> = Vec::new();
    let cover_name = s.drafts.edit.cover.as_ref().map(|h| h.name().to_string());

    items.push(
        card(t)
            .key("edit/details")
            .child(pick_row(
                t,
                "edit/pick-cover",
                icons::image(18.0, t.text),
                crate::t!("edit.cover"),
                Some(cover_name.unwrap_or_else(|| crate::t!("edit.cover_keep").to_string())),
                |_s: &mut State, tx: &mut Tx| {
                    let options = FileDialogOptions {
                        title: crate::t!("edit.cover_change").into(),
                        ..Default::default()
                    }
                    .filter(
                        crate::t!("add.image_filter"),
                        &["png", "jpg", "jpeg", "webp", "gif"],
                    );
                    tx.pick_file(options, |s: &mut State, result, tx| match result {
                        Ok(Some(handle)) => {
                            s.drafts.edit.cover = Some(handle);
                            s.drafts.edit.error = None;
                            tx.instant();
                        }
                        Ok(None) => {}
                        Err(_) => s.drafts.edit.error = Some(crate::t!("add.picker_failed").into()),
                    });
                },
            ))
            .child(divider(t, k))
            .child(field_label(t, crate::t!("edit.title")))
            .child(
                TextInput::new(&s.drafts.edit.title)
                    .label(crate::t!("edit.title"))
                    .placeholder(crate::t!("add.title_placeholder"))
                    .width(None)
                    .height(metrics::FIELD_H)
                    .on_edit(|s: &mut State| &mut s.drafts.edit.title)
                    .build(k)
                    .key("edit/title"),
            )
            .child(field_label(t, crate::t!("edit.artist")))
            .child(
                TextInput::new(&s.drafts.edit.artist)
                    .label(crate::t!("edit.artist"))
                    .placeholder(crate::t!("add.artist_placeholder"))
                    .width(None)
                    .height(metrics::FIELD_H)
                    .on_edit(|s: &mut State| &mut s.drafts.edit.artist)
                    .build(k)
                    .key("edit/artist"),
            ),
    );

    // Same card as the fields above; the row brings its own 12 pt inset, so the card adds
    // none of its own.
    items.push(
        card(t)
            .key("edit/lyrics-card")
            .padding(0.0)
            .child(lyrics_row(s, t)),
    );
    items.push(
        text(crate::t!("edit.audio_locked"))
            .font(CAPTION)
            .color(t.muted)
            .w_full()
            .wrap()
            .key("edit/audio-locked"),
    );

    if !s.settings.is_configured() {
        items.push(notice(t, k, crate::t!("edit.needs_r2")).key("edit/no-r2"));
    }

    if let Some(error) = &s.drafts.edit.error {
        items.push(error_notice(t, k, error.clone()).key("edit/error"));
    }

    let ready = s.drafts.edit.ready() && s.settings.is_configured();
    let label = if s.drafts.edit.saving {
        crate::t!("edit.saving")
    } else {
        crate::t!("edit.save")
    };
    let mut footer_items = vec![primary(t, label, "edit/save", ready, |s: &mut State| {
        s.save_edit();
    })];
    if s.drafts.edit.saving {
        footer_items.insert(0, busy(t, k, crate::t!("edit.saving")));
    }

    screen(
        s,
        "edit",
        Some(back_swipes(header(
            s,
            t,
            crate::t!("edit.header"),
            None,
            true,
        ))),
        back_swipes(body(items)),
        Some(back_swipes(footer(t, footer_items, safe_bottom))),
    )
}

pub fn edit_lyrics(s: &State, t: &AppTheme, k: &Kit, safe_bottom: f32) -> El {
    let mut items: Vec<El> = Vec::new();
    let file_name = s
        .drafts
        .lyrics_edit
        .file
        .as_ref()
        .map(|handle| handle.name().to_string());

    items.push(
        card(t)
            .key("edit-lyrics/card")
            .child(field_label(t, crate::t!("edit.lyrics")))
            .child(
                TextArea::new(&s.drafts.lyrics_edit.text)
                    .label(crate::t!("edit.lyrics"))
                    .placeholder(crate::t!("edit.lyrics_placeholder"))
                    .width(None)
                    .rows(14)
                    .on_edit(|s: &mut State| &mut s.drafts.lyrics_edit.text)
                    .build(k)
                    .key("edit-lyrics/text"),
            )
            .child(pick_row(
                t,
                "edit-lyrics/pick",
                icons::folder(18.0, t.text),
                crate::t!("edit.lyrics_import"),
                file_name,
                |_s: &mut State, tx: &mut Tx| {
                    let options = FileDialogOptions {
                        title: crate::t!("add.lyrics_title").into(),
                        ..Default::default()
                    }
                    .filter(crate::t!("add.lyrics_filter"), &["lrc", "txt"]);
                    tx.pick_file(options, |s: &mut State, result, tx| match result {
                        Ok(Some(handle)) => {
                            s.drafts.lyrics_edit.file = Some(handle);
                            s.drafts.lyrics_edit.error = None;
                            tx.instant();
                        }
                        Ok(None) => {}
                        Err(_) => {
                            s.drafts.lyrics_edit.error = Some(crate::t!("add.picker_failed").into())
                        }
                    });
                },
            )),
    );

    items.push(
        text(crate::t!("edit.lyrics_hint"))
            .font(CAPTION)
            .color(t.muted)
            .w_full()
            .wrap()
            .key("edit-lyrics/hint"),
    );

    if !s.settings.is_configured() {
        items.push(notice(t, k, crate::t!("edit.needs_r2")).key("edit-lyrics/no-r2"));
    }

    if let Some(error) = &s.drafts.lyrics_edit.error {
        items.push(error_notice(t, k, error.clone()).key("edit-lyrics/error"));
    }

    // One row of actions: the delete on the left, the save on the right, and the save alone
    // (full width) when there is nothing to clear. While a save is in flight its slot holds
    // the status line and the save waits disabled in place.
    let saving = s.drafts.lyrics_edit.saving;
    let save = primary(
        t,
        crate::t!("edit.save"),
        "edit-lyrics/save",
        !saving,
        |s: &mut State| {
            s.save_edit_lyrics();
        },
    );
    let mut actions = row().key("edit-lyrics/actions").w_full().gap(metrics::GAP);
    if saving {
        actions = actions
            .child(action_slot(busy(t, k, crate::t!("edit.saving"))))
            .child(action_slot(save));
    } else if s.current_song().is_some_and(|song| song.has_lyrics()) {
        actions = actions
            .child(action_slot(
                danger(
                    t,
                    crate::t!("edit.lyrics_clear"),
                    "edit-lyrics/clear",
                    |s| {
                        s.ui.lyrics_clear_confirm = true;
                    },
                )
                .h(50.0),
            ))
            .child(action_slot(save));
    } else {
        actions = actions.child(save);
    }

    let footer_items = vec![actions];

    screen(
        s,
        "edit-lyrics",
        Some(back_swipes(header(
            s,
            t,
            crate::t!("edit.lyrics_header"),
            None,
            true,
        ))),
        back_swipes(body(items)),
        Some(back_swipes(footer(t, footer_items, safe_bottom))),
    )
}

fn lyrics_row(s: &State, t: &AppTheme) -> El {
    let count = s.current_song().map_or(0, |song| song.lyrics_lines);
    let value = if count == 0 {
        crate::t!("edit.lyrics_none").to_string()
    } else {
        crate::tf!("edit.lyrics_count", &[("count", &count)])
    };
    row()
        .key("edit/lyrics")
        .role("button")
        .label(crate::t!("edit.lyrics"))
        .focusable(true)
        .w_full()
        .min_h(52.0)
        .gap(metrics::GAP)
        .center_y()
        .radius(12.0)
        .px(metrics::GAP)
        .hover(t.surface_2)
        .press(t.line)
        .motion(motion::SNAPPY)
        .on_press(|s: &mut State, tx: &mut Tx| s.begin_edit_lyrics(tx))
        .child(
            el().size(36.0, 36.0)
                .radius(11.0)
                .center()
                .fill(t.surface_2)
                .child(icons::lyrics(18.0, t.brand)),
        )
        .child(
            text(crate::t!("edit.lyrics"))
                .font(BODY)
                .color(t.text)
                .grow(1.0),
        )
        .child(text(value).font(CAPTION).color(t.muted))
        .child(icons::chevron(14.0, t.faint))
}

/// One cell of a footer row: the row splits the width between its cells, and the button inside
/// fills the cell it was given.
fn action_slot(button: El) -> El {
    col().grow(1.0).min_w(0.0).justify_center().child(button)
}

fn busy(t: &AppTheme, k: &Kit, label: &'static str) -> El {
    row()
        .w_full()
        .gap(metrics::GAP)
        .center_y()
        .child(rune_kit::Loader::new().size(16.0).color(t.brand).build(k))
        .child(text(label).font(CAPTION).color(t.brand))
}

/// The pinned action bar. Its surface reaches the window's bottom edge while the actions
/// sit one 12 pt rhythm plus the platform's bottom safe area above it, clear of a home
/// indicator.
fn footer(t: &AppTheme, items: Vec<El>, safe_bottom: f32) -> El {
    col()
        .key("edit/footer")
        .w_full()
        .gap(metrics::GAP)
        .px(metrics::PAD)
        .pt(metrics::GAP)
        .pb(metrics::GAP + safe_bottom)
        .fill(t.surface)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .children(items)
}
