use std::sync::atomic::Ordering;

use super::*;
use rune::{row, text, FileDialogOptions, TextEdit, Tx};
use rune_kit::{Kit, TextInput};

use crate::cache;
use crate::model::{Screen, State};

pub fn add(s: &State, t: &AppTheme, k: &Kit, safe_bottom: f32) -> El {
    let mut items: Vec<El> = Vec::new();

    let audio_name = s.drafts.add.audio.as_ref().map(|h| h.name().to_string());
    let cover_name = s.drafts.add.cover.as_ref().map(|h| h.name().to_string());
    let lyrics_name = s.drafts.add.lyrics.as_ref().map(|h| h.name().to_string());

    items.push(
        card(t)
            .key("add/files")
            .child(pick_row(
                t,
                "add/pick-audio",
                icons::music(18.0, t.brand),
                crate::t!("add.audio"),
                audio_name,
                |_s: &mut State, tx: &mut Tx| {
                    let options = FileDialogOptions {
                        title: crate::t!("add.audio_title").into(),
                        ..Default::default()
                    }
                    .filter(
                        crate::t!("add.audio_filter"),
                        &["mp3", "m4a", "aac", "flac", "ogg", "opus", "wav", "aiff"],
                    );
                    tx.pick_file(options, |s: &mut State, result, tx| match result {
                        Ok(Some(handle)) => {
                            if s.drafts.add.title.text.trim().is_empty() {
                                s.drafts.add.title = TextEdit::new(cache::file_stem(handle.name()));
                            }
                            s.drafts.add.audio = Some(handle);
                            s.drafts.add.error = None;
                            tx.instant();
                        }
                        Ok(None) => {}
                        Err(_) => s.drafts.add.error = Some(crate::t!("add.picker_failed").into()),
                    });
                },
            ))
            .child(divider(t, k))
            .child(pick_row(
                t,
                "add/pick-cover",
                icons::image(18.0, t.text),
                crate::t!("add.cover"),
                cover_name,
                |_s: &mut State, tx: &mut Tx| {
                    let options = FileDialogOptions {
                        title: crate::t!("add.cover_title").into(),
                        ..Default::default()
                    }
                    .filter(
                        crate::t!("add.image_filter"),
                        &["png", "jpg", "jpeg", "webp", "gif"],
                    );
                    tx.pick_file(options, |s: &mut State, result, tx| match result {
                        Ok(Some(handle)) => {
                            s.drafts.add.cover = Some(handle);
                            tx.instant();
                        }
                        Ok(None) => {}
                        Err(_) => s.drafts.add.error = Some(crate::t!("add.picker_failed").into()),
                    });
                },
            ))
            .child(divider(t, k))
            .child(pick_row(
                t,
                "add/pick-lyrics",
                icons::lyrics(18.0, t.text),
                crate::t!("add.lyrics"),
                lyrics_name,
                |_s: &mut State, tx: &mut Tx| {
                    let options = FileDialogOptions {
                        title: crate::t!("add.lyrics_title").into(),
                        ..Default::default()
                    }
                    .filter(crate::t!("add.lyrics_filter"), &["lrc", "txt"]);
                    tx.pick_file(options, |s: &mut State, result, tx| match result {
                        Ok(Some(handle)) => {
                            s.drafts.add.lyrics = Some(handle);
                            tx.instant();
                        }
                        Ok(None) => {}
                        Err(_) => s.drafts.add.error = Some(crate::t!("add.picker_failed").into()),
                    });
                },
            )),
    );

    let mut details = card(t).key("add/details");
    details = details
        .child(field_label(t, crate::t!("add.title")))
        .child(
            TextInput::new(&s.drafts.add.title)
                .label(crate::t!("add.title"))
                .placeholder(crate::t!("add.title_placeholder"))
                .width(None)
                .height(metrics::FIELD_H)
                .on_edit(|s: &mut State| &mut s.drafts.add.title)
                .build(k)
                .key("add/title"),
        )
        .child(field_label(t, crate::t!("add.artist")))
        .child(
            TextInput::new(&s.drafts.add.artist)
                .label(crate::t!("add.artist"))
                .placeholder(crate::t!("add.artist_placeholder"))
                .width(None)
                .height(metrics::FIELD_H)
                .on_edit(|s: &mut State| &mut s.drafts.add.artist)
                .build(k)
                .key("add/artist"),
        );
    items.push(details);

    if let Some(error) = &s.drafts.add.error {
        items.push(error_notice(t, k, error.clone()).key("add/error"));
    }

    if !s.settings.is_configured() {
        items.push(notice(t, k, crate::t!("add.needs_r2")).key("add/no-r2"));
        items.push(secondary(
            t,
            crate::t!("add.open_settings"),
            "add/open-settings",
            true,
            |s: &mut State| s.go(Screen::Settings),
        ));
    } else {
        items.push(
            text(crate::t!("add.hint"))
                .font(CAPTION)
                .color(t.muted)
                .w_full()
                .wrap()
                .key("add/hint"),
        );
    }

    let ready = s.drafts.add.ready() && s.settings.is_configured() && !s.drafts.add.uploading;
    let label = if s.drafts.add.uploading {
        crate::t!("add.uploading")
    } else {
        crate::t!("add.upload")
    };
    let mut footer_items = vec![primary_on_surface(
        t,
        label,
        "add/upload",
        ready,
        |s: &mut State| {
            s.begin_upload();
        },
    )];
    if s.drafts.add.uploading {
        footer_items.insert(
            0,
            row()
                .w_full()
                .gap(metrics::GAP)
                .center_y()
                .child(rune_kit::Loader::new().size(16.0).color(t.brand).build(k))
                .child(text(upload_status(s)).font(CAPTION).color(t.brand)),
        );
    }
    let footer = col()
        .key("add/footer")
        .w_full()
        .gap(metrics::GAP)
        .px(metrics::PAD)
        .pt(metrics::GAP)
        .pb(metrics::GAP + safe_bottom)
        .fill(t.bg)
        .children(footer_items);

    screen(
        s,
        "add",
        Some(back_swipes(header(
            s,
            t,
            crate::t!("add.header"),
            None,
            true,
        ))),
        back_swipes(body(items)),
        Some(back_swipes(footer)),
    )
}

/// The spinner's line: how far the round has come once a part is home. Hashing and decoding
/// come first, before the first byte can be reported.
fn upload_status(s: &State) -> String {
    let total = s
        .drafts
        .add
        .audio
        .as_ref()
        .and_then(|handle| handle.size())
        .unwrap_or(0);
    let sent = s.cloud.upload_sent.load(Ordering::Relaxed).min(total);
    if total == 0 || sent == 0 {
        return crate::t!("add.busy").into();
    }
    let percent = sent * 100 / total;
    crate::tf!("add.progress", &[("pct", &percent)])
}
