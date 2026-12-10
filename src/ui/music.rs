use super::*;
use rune::{col, el, row, text, TextEdit, Tx};
use rune_kit::{Kit, TextInput};

use crate::model::{Screen, State};

pub fn music(s: &State, t: &AppTheme, k: &Kit) -> El {
    let cached = s.songs.iter().filter(|song| song.cached_audio).count();
    let summary = if s.songs.is_empty() {
        "把歌放进自己的云仓库".to_string()
    } else {
        format!("{} 首歌曲 · {} 已缓存", s.songs.len(), cached)
    };

    let search = ui_icon(
        t,
        icons::search(18.0, if s.search_open { t.brand } else { t.text }),
        "music/search",
        "搜索",
        |s: &mut State, tx: &mut Tx| {
            s.search_open = !s.search_open;
            if s.search_open {
                tx.focus("music/search-input", true);
            } else {
                s.search = TextEdit::new("");
            }
        },
        s.search_open,
    );
    let add = ui_icon(
        t,
        icons::plus(18.0, t.text),
        "music/add",
        "添加音乐",
        |s: &mut State, _tx: &mut Tx| {
            s.add.reset();
            s.go(Screen::Add);
        },
        false,
    );

    let header = row()
        .key("music/header")
        .w_full()
        .h(76.0)
        .px(metrics::PAD)
        .gap(metrics::n(4))
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(metrics::n(1))
                .child(text("音乐").font(TITLE).color(t.text))
                .child(text(summary).font(CAPTION).color(t.muted).truncate()),
        )
        .child(search)
        .child(add);

    let mut blocks: Vec<El> = Vec::new();
    if s.search_open {
        let clear = row()
            .key("music/search-clear")
            .role("button")
            .label("清除搜索")
            .focusable(true)
            .size(28.0, 28.0)
            .center()
            .radius(14.0)
            .hover(t.surface_2)
            .on_press(|s: &mut State| s.search = TextEdit::new(""))
            .child(icons::x(13.0, t.muted));
        let mut field = TextInput::new(&s.search)
            .placeholder("搜索歌曲或艺术家")
            .width(None)
            .height(44.0)
            .leading_icon(k.glyph.search)
            .on_edit(|s: &mut State| &mut s.search)
            .on_key(|s: &mut State, ev: &rune::KeyEvent, tx: &mut Tx| {
                if ev.key == rune::Key::Escape {
                    if s.search.text.is_empty() {
                        s.search_open = false;
                    } else {
                        s.search = TextEdit::new("");
                    }
                    tx.blur();
                    true
                } else {
                    false
                }
            });
        if !s.search.text.is_empty() {
            field = field.trailing(clear);
        }
        blocks.push(
            row()
                .key("music/search-row")
                .w_full()
                .px(metrics::PAD)
                .pb(metrics::n(2))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(field.build(k).key("music/search-input")),
                ),
        );
    }

    if !s.settings.is_configured() {
        blocks.push(
            row()
                .key("music/connect")
                .role("button")
                .label("连接 Cloudflare R2")
                .focusable(true)
                .w_full()
                .gap(metrics::n(4))
                .padding(metrics::n(6))
                .radius(14.0)
                .fill(t.brand_soft)
                .border(1.0, t.brand.alpha(0.35))
                .center_y()
                .on_press(|s: &mut State| s.go(Screen::Settings))
                .child(icons::cloud(18.0, t.brand))
                .child(
                    text("尚未连接 R2，点此填写凭据")
                        .font(CAPTION)
                        .color(t.brand)
                        .grow(1.0)
                        .truncate(),
                )
                .child(icons::chevron(13.0, t.brand)),
        );
    } else if let Some(error) = &s.sync_message {
        blocks.push(
            row()
                .key("music/sync-error")
                .w_full()
                .gap(metrics::n(4))
                .padding(metrics::n(6))
                .radius(14.0)
                .fill(t.danger_soft)
                .center_y()
                .child(icons::cloud(18.0, t.danger))
                .child(
                    text(format!("同步失败：{error}"))
                        .font(CAPTION)
                        .color(t.danger)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                ),
        );
    }

    let visible = s.visible_songs();
    if visible.is_empty() {
        blocks.push(if s.search.text.trim().is_empty() {
            empty(
                t,
                icons::music(26.0, t.faint),
                "还没有歌曲",
                "点右上角的 + 选择音频、歌词和封面，上传到自己的 R2 仓库。",
            )
            .key("music/empty")
        } else {
            empty(
                t,
                icons::search(24.0, t.faint),
                "没有找到",
                "换一个歌名或艺术家试试。",
            )
            .key("music/no-matches")
        });
    } else {
        blocks.push(
            col()
                .key("music/list")
                .w_full()
                .gap(metrics::n(4))
                .children(visible.into_iter().map(|song| song_row(s, t, song))),
        );
    }

    let mut footer = col().key("music/footer").w_full();
    if let Some(song) = s.current_song().filter(|_| s.player.is_some()) {
        footer = footer.child(mini_player(s, t, song));
    }
    footer = footer.child(nav(s, t));

    screen("music", Some(header), body(blocks), Some(footer))
}

fn song_row(s: &State, t: &AppTheme, song: &crate::model::song::Song) -> El {
    let playing = s.playing_id.as_deref() == Some(song.id.as_str()) && s.player.is_some();
    // The cover follows the row: the row's padding (10 pt on each side) leaves the rest for
    // the artwork. At the default 72 pt row that is the familiar 52 pt tile.
    let row_h = s.settings.row_h as f32;
    let cover = (row_h - 20.0).clamp(32.0, 72.0);
    let id = song.id.clone();
    let label = format!("{}，{}", song.title, song.subtitle());
    row()
        .key(format!("song/{}", song.id))
        .role("button")
        .label(label)
        .focusable(true)
        .w_full()
        .min_h(row_h)
        .gap(metrics::n(5))
        .padding(metrics::n(5))
        .radius(16.0)
        .fill(t.surface)
        .border(1.0, if playing { t.brand.alpha(0.35) } else { t.line })
        .hover(t.surface_2)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_song(&id, tx))
        .child(cover_tile(song, cover, t))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(metrics::n(1))
                .child(
                    text(song.title.clone())
                        .font(HEADING)
                        .color(if playing { t.brand } else { t.text })
                        .truncate(),
                )
                .child(
                    text(song.subtitle())
                        .font(CAPTION)
                        .color(t.muted)
                        .truncate(),
                ),
        )
        .child(
            col()
                .items_end()
                .gap(metrics::n(1))
                .child(text(song.duration_text()).font(TIME).color(t.muted))
                .child(availability(song, t)),
        )
}

fn availability(song: &crate::model::song::Song, t: &AppTheme) -> El {
    if song.cached_audio {
        row()
            .gap(metrics::n(2))
            .center_y()
            .child(el().size(5.0, 5.0).radius(3.0).fill(t.ok))
            .child(text("本地").font(TIME).color(t.ok))
    } else {
        row()
            .gap(metrics::n(2))
            .center_y()
            .child(icons::cloud(12.0, t.faint))
            .child(text("云端").font(TIME).color(t.faint))
    }
}

fn mini_player(s: &State, t: &AppTheme, song: &crate::model::song::Song) -> El {
    let id = song.id.clone();
    let playing = s.playing;
    row()
        .key("music/mini")
        .role("button")
        .label(format!("正在播放 {}", song.title))
        .focusable(true)
        .w_full()
        .h(58.0)
        .px(metrics::PAD)
        .gap(metrics::n(4))
        .center_y()
        .fill(t.surface_2)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_song(&id, tx))
        .child(cover_tile(song, 38.0, t))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(metrics::n(1))
                .child(
                    text(song.title.clone())
                        .font(LABEL)
                        .color(t.text)
                        .truncate(),
                )
                .child(text(song.subtitle()).font(TIME).color(t.muted).truncate()),
        )
        .child(
            row()
                .key("music/mini/play")
                .role("button")
                .label(if playing { "暂停" } else { "播放" })
                .focusable(true)
                .size(38.0, 38.0)
                .radius(19.0)
                .center()
                .hover(t.surface)
                .on_press(|s: &mut State, tx: &mut Tx| s.toggle_play(tx))
                .child(if playing {
                    icons::pause(16.0, t.brand)
                } else {
                    icons::play(16.0, t.brand)
                }),
        )
}

pub fn nav(s: &State, t: &AppTheme) -> El {
    row()
        .key("bottom-nav")
        .w_full()
        .h(s.settings.nav_h as f32)
        .px(metrics::PAD)
        .gap(metrics::n(4))
        .center_y()
        .fill(t.surface)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .child(nav_item(
            t,
            "nav/music",
            "音乐",
            icons::music(
                22.0,
                if s.screen == Screen::Music {
                    t.brand
                } else {
                    t.muted
                },
            ),
            s.screen == Screen::Music,
            |s: &mut State| s.go(Screen::Music),
        ))
        .child(nav_item(
            t,
            "nav/settings",
            "设置",
            icons::sliders(
                21.0,
                if s.screen == Screen::Settings {
                    t.brand
                } else {
                    t.muted
                },
            ),
            s.screen == Screen::Settings,
            |s: &mut State| s.go(Screen::Settings),
        ))
}

fn nav_item<F>(t: &AppTheme, key: &str, label: &str, icon: El, active: bool, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    col()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .grow(1.0)
        .h_full()
        .center()
        .gap(metrics::n(1))
        .radius(14.0)
        .fill(if active { t.brand_soft } else { t.surface })
        .on_press(on)
        .child(icon)
        .child(
            text(label.to_string())
                .font(TIME)
                .color(if active { t.brand } else { t.muted }),
        )
}

fn ui_icon<F>(t: &AppTheme, icon: El, key: &str, label: &str, on: F, active: bool) -> El
where
    F: Fn(&mut State, &mut Tx) + 'static,
{
    row()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .size(40.0, 40.0)
        .radius(20.0)
        .center()
        .fill(if active { t.brand_soft } else { t.surface })
        .border(1.0, if active { t.brand.alpha(0.35) } else { t.line })
        .hover(t.surface_2)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(on)
        .child(icon)
}
