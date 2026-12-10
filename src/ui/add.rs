use super::*;
use rune::{row, text, FileDialogOptions, TextEdit, Tx};
use rune_kit::{Kit, TextInput};

use crate::cache;
use crate::model::{Screen, State};

pub fn add(s: &State, t: &AppTheme, k: &Kit) -> El {
    let mut items: Vec<El> = Vec::new();

    let audio_name = s.add.audio.as_ref().map(|h| h.name().to_string());
    let cover_name = s.add.cover.as_ref().map(|h| h.name().to_string());
    let lyrics_name = s.add.lyrics.as_ref().map(|h| h.name().to_string());

    items.push(
        card(t)
            .key("add/files")
            .child(pick_row(
                t,
                "add/pick-audio",
                icons::music(18.0, t.brand),
                "音频文件",
                audio_name,
                |_s: &mut State, tx: &mut Tx| {
                    let options = FileDialogOptions {
                        title: "选择音频".into(),
                        ..Default::default()
                    }
                    .filter(
                        "音频",
                        &["mp3", "m4a", "aac", "flac", "ogg", "opus", "wav", "aiff"],
                    );
                    tx.pick_file(options, |s: &mut State, result, tx| match result {
                        Ok(Some(handle)) => {
                            if s.add.title.text.trim().is_empty() {
                                s.add.title = TextEdit::new(cache::file_stem(handle.name()));
                            }
                            s.add.audio = Some(handle);
                            s.add.error = None;
                            tx.instant();
                        }
                        Ok(None) => {}
                        Err(_) => s.add.error = Some("无法打开文件选择器".into()),
                    });
                },
            ))
            .child(divider(t))
            .child(pick_row(
                t,
                "add/pick-cover",
                icons::image(18.0, t.text),
                "封面图片（可选）",
                cover_name,
                |_s: &mut State, tx: &mut Tx| {
                    let options = FileDialogOptions {
                        title: "选择封面".into(),
                        ..Default::default()
                    }
                    .filter("图片", &["png", "jpg", "jpeg", "webp", "gif"]);
                    tx.pick_file(options, |s: &mut State, result, tx| match result {
                        Ok(Some(handle)) => {
                            s.add.cover = Some(handle);
                            tx.instant();
                        }
                        Ok(None) => {}
                        Err(_) => s.add.error = Some("无法打开文件选择器".into()),
                    });
                },
            ))
            .child(divider(t))
            .child(pick_row(
                t,
                "add/pick-lyrics",
                icons::lyrics(18.0, t.text),
                "歌词 .lrc（可选）",
                lyrics_name,
                |_s: &mut State, tx: &mut Tx| {
                    let options = FileDialogOptions {
                        title: "选择歌词".into(),
                        ..Default::default()
                    }
                    .filter("歌词", &["lrc", "txt"]);
                    tx.pick_file(options, |s: &mut State, result, tx| match result {
                        Ok(Some(handle)) => {
                            s.add.lyrics = Some(handle);
                            tx.instant();
                        }
                        Ok(None) => {}
                        Err(_) => s.add.error = Some("无法打开文件选择器".into()),
                    });
                },
            )),
    );

    let mut details = card(t).key("add/details");
    details = details
        .child(field_label(t, "歌曲名"))
        .child(
            TextInput::new(&s.add.title)
                .placeholder("例如：Aurora")
                .width(None)
                .height(metrics::FIELD_H)
                .on_edit(|s: &mut State| &mut s.add.title)
                .build(k)
                .key("add/title"),
        )
        .child(field_label(t, "艺术家（可选）"))
        .child(
            TextInput::new(&s.add.artist)
                .placeholder("未知艺术家")
                .width(None)
                .height(metrics::FIELD_H)
                .on_edit(|s: &mut State| &mut s.add.artist)
                .build(k)
                .key("add/artist"),
        );
    items.push(details);

    if let Some(error) = &s.add.error {
        items.push(error_notice(t, error.clone()).key("add/error"));
    }

    if !s.settings.is_configured() {
        items.push(
            notice(
                t,
                "上传需要先连接 Cloudflare R2。音频、歌词和封面都会存进去，并在本机保留一份。",
            )
            .key("add/no-r2"),
        );
        items.push(secondary(
            t,
            "去设置填写凭据",
            "add/open-settings",
            true,
            |s: &mut State| s.go(Screen::Settings),
        ));
    } else {
        items.push(
            text("音频会先写入本机缓存，再上传到 R2；上传完成后即可离线播放。")
                .font(CAPTION)
                .color(t.muted)
                .w_full()
                .wrap()
                .key("add/hint"),
        );
    }

    let ready = s.add.ready() && s.settings.is_configured() && !s.add.uploading;
    let label = if s.add.uploading {
        "正在上传…"
    } else {
        "上传到 R2"
    };
    let mut footer_items = vec![primary(t, label, "add/upload", ready, |s: &mut State| {
        s.begin_upload();
    })];
    if s.add.uploading {
        footer_items.insert(
            0,
            row()
                .w_full()
                .gap(metrics::n(4))
                .center_y()
                .child(rune_kit::Loader::new().size(16.0).color(t.brand).build(k))
                .child(
                    text("正在计算哈希、解码并上传…")
                        .font(CAPTION)
                        .color(t.brand),
                ),
        );
    }
    let footer = col()
        .key("add/footer")
        .w_full()
        .gap(metrics::n(3))
        .px(metrics::PAD)
        .pt(metrics::n(4))
        .pb(metrics::n(6))
        .fill(t.surface)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .children(footer_items);

    screen(
        s,
        "add",
        Some(header(s, t, "添加音乐", None, true)),
        body(items),
        Some(footer),
    )
}
