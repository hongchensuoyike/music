use super::*;
use rune::{col, el, row, text, Drag, Phase, TextEdit, Transition, Tx};
use rune_kit::{Kit, TextInput};

use crate::model::{Screen, State};

/// The side of a control on the music bar. The search box matches the buttons beside it, so
/// the bar reads as one line of equal-height controls.
const BAR_BTN: f32 = 34.0;

/// A right-to-left pull across this far opens the search box: the bar itself is the target,
/// not the 34 pt button.
const SWIPE_LEFT_PT: f32 = 48.0;

/// How far the box travels as it slides out of the search button.
const SEARCH_SLIDE_PT: f32 = 96.0;

pub fn music(s: &State, t: &AppTheme, k: &Kit) -> El {
    let search = ui_icon(
        t,
        icons::search(16.5, if s.search_open { t.brand } else { t.text }),
        "music/search",
        crate::t!("music.search"),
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
        icons::plus(16.5, t.text),
        "music/add",
        crate::t!("music.add"),
        |s: &mut State, _tx: &mut Tx| {
            s.add.reset();
            s.go(Screen::Add);
        },
        false,
    );

    // The bar's own height is the 12 pt rhythm plus one icon button: the buttons keep 12 pt to
    // the window top, and the page body's 12 pt top inset spaces them from the first block.
    //
    // Opening the search box clears the bar for it: the add button hides and the box takes its
    // row, leaving only the box and the search button, which now closes it. A right-to-left
    // pull anywhere on the bar does the same, so the button never has to be hit exactly.
    let mut header = row()
        .key("music/header")
        .w_full()
        .h(metrics::GAP + BAR_BTN)
        .px(metrics::PAD)
        .gap(metrics::GAP)
        .items_end()
        // The box travels in from under the search button, so it must not paint past the bar
        // while it moves. Only the horizontal overflow is cut: the buttons' focus rings still
        // draw below the bar's bottom edge.
        .clip_x()
        .claims_drag_axis(true)
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
            if s.search_open
                || !matches!(d.phase, Phase::Up)
                || d.cancelled()
                || d.dx > -SWIPE_LEFT_PT
                || d.dx.abs() <= d.dy.abs()
            {
                return;
            }
            // The box slides in on its transition, even if this gesture's commit would land
            // the rest at once, as a drag's does.
            tx.animated();
            s.search_open = true;
            tx.focus("music/search-input", true);
        });
    if s.search_open {
        header = header.child(search_box(s, t, k));
    } else {
        header = header.child(add).child(el().grow(1.0));
    }
    header = header.child(search);

    let mut blocks: Vec<El> = Vec::new();

    if !s.settings.is_configured() {
        blocks.push(
            row()
                .key("music/connect")
                .role("button")
                .label(crate::t!("music.connect"))
                .focusable(true)
                .w_full()
                .gap(metrics::GAP)
                .padding(metrics::GAP)
                .radius(14.0)
                .fill(t.brand_soft)
                .border(1.0, t.brand.alpha(0.35))
                .center_y()
                .on_press(|s: &mut State| s.go(Screen::Settings))
                .child(icons::cloud(18.0, t.brand))
                .child(
                    text(crate::t!("music.connect_hint"))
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
                .gap(metrics::GAP)
                .padding(metrics::GAP)
                .radius(14.0)
                .fill(t.danger_soft)
                .center_y()
                .child(icons::cloud(18.0, t.danger))
                .child(
                    text(crate::tf!("music.sync_failed", &[("error", error)]))
                        .font(CAPTION)
                        .color(t.danger)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap_anywhere(),
                ),
        );
    }

    let visible = s.visible_rows();
    if visible.is_empty() {
        blocks.push(if s.search.text.trim().is_empty() {
            empty(
                t,
                icons::music(26.0, t.faint),
                crate::t!("music.empty_title"),
                crate::t!("music.empty_message"),
            )
            .key("music/empty")
        } else {
            empty(
                t,
                icons::search(24.0, t.faint),
                crate::t!("music.no_match_title"),
                crate::t!("music.no_match_message"),
            )
            .key("music/no-matches")
        });
    } else {
        blocks.push(
            col()
                .key("music/list")
                .w_full()
                .gap(metrics::n(4))
                .children(
                    visible.into_iter().map(|(song, lyric)| {
                        song_row(s, t, song, lyric.map(|hit| hit.text.as_str()))
                    }),
                ),
        );
    }

    let mut footer = col().key("music/footer").w_full();
    if let Some(song) = s.current_song().filter(|_| s.player.is_some()) {
        footer = footer.child(mini_player(s, t, song));
    }
    footer = footer.child(nav(s, t));

    screen(s, "music", Some(header), body(blocks), Some(footer))
}

/// The search box that slides out of the search button into the bar. It fills the row the
/// add button leaves and keeps the button beside it: while searching the bar holds nothing
/// else.
fn search_box(s: &State, t: &AppTheme, k: &Kit) -> El {
    let clear = row()
        .key("music/search-clear")
        .role("button")
        .label(crate::t!("music.search_clear"))
        .focusable(true)
        .size(28.0, 28.0)
        .center()
        .radius(14.0)
        .hover(t.surface_2)
        .on_press(|s: &mut State| s.search = TextEdit::new(""))
        .child(icons::x(13.0, t.muted));
    let mut field = TextInput::new(&s.search)
        .placeholder(crate::t!("music.search_placeholder"))
        .width(None)
        .height(BAR_BTN)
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
    col()
        .key("music/search-box")
        .grow(1.0)
        .min_w(0.0)
        // The entrance and exit travel along X only, right to left out of the button.
        .transition(Transition::offset(SEARCH_SLIDE_PT, 0.0))
        .child(field.build(k).key("music/search-input"))
}

/// One list row. `lyric` is the line that matched the query when the hit came from the
/// lyrics: the row then shows those words instead of the artist, so the reason for the match
/// is on screen.
fn song_row(s: &State, t: &AppTheme, song: &crate::model::song::Song, lyric: Option<&str>) -> El {
    let playing = s.playing_id.as_deref() == Some(song.id.as_str()) && s.player.is_some();
    // The cover follows the row: the row's padding (10 pt on each side) leaves the rest for
    // the artwork. At the default 72 pt row that is the familiar 52 pt tile. Both text
    // columns span exactly that tile: the title and the duration start on its top edge, the
    // artist and the local/cloud state end on its bottom edge, so the row reads as artwork
    // with two lines framing it rather than a table of centred cells.
    let row_h = s.settings.row_h as f32;
    let cover = (row_h - 20.0).clamp(32.0, 72.0);
    let id = song.id.clone();
    let drag_id = song.id.clone();
    let index = s
        .songs
        .iter()
        .position(|candidate| candidate.id == song.id)
        .unwrap_or(0);
    let key = |part: &str| format!("song/{}/{part}", song.id);
    // The query the list was filtered with: a row paints the words it matched, so the reason
    // for its place in the list is on screen.
    let query = s.search.text.trim();
    let label = match lyric {
        Some(line) => crate::tf!(
            "music.row_label_lyric",
            &[("title", &song.title), ("line", &line.to_string())]
        ),
        None => crate::tf!(
            "music.row_label",
            &[("title", &song.title), ("artist", &song.subtitle())]
        ),
    };
    row()
        .key(format!("song/{}", song.id))
        .role("button")
        .label(label)
        .focusable(true)
        .w_full()
        .min_h(row_h)
        .items_end()
        .gap(metrics::n(5))
        .padding(metrics::n(5))
        .radius(16.0)
        .fill(t.surface)
        .border(1.0, if playing { t.brand.alpha(0.35) } else { t.line })
        .hover(t.surface_2)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_song(&id, tx))
        // A row is both a drag source and a drop target: dropping it on another row moves it
        // there. A filtered list has hits but no order, so its rows do not drag.
        .on_drag_payload(move |s: &State| {
            if s.search.text.trim().is_empty() {
                Some(rune::DragPayload::new(drag_id.clone()))
            } else {
                None
            }
        })
        .drag_preview_label(song.title.clone())
        .accepts_payload(|_s: &State, payload: &rune::DragPayload| payload.is::<String>())
        .on_payload_drop_as::<State, String>(
            move |s: &mut State, dragged: &String, point: rune::PointerEvent, tx: &mut Tx| {
                // The lower half of a row means "below it", so a drag can land anywhere.
                s.drop_song(dragged, index, point.y > point.h * 0.5, tx);
            },
        )
        .child(cover_image(song, s.cover_thumb(&song.id), cover, t).key(key("cover")))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .min_h(cover)
                .justify_between()
                .child(marked(
                    text(song.title.clone())
                        .key(key("title"))
                        .font(HEADING)
                        .color(if playing { t.brand } else { t.text })
                        .truncate(),
                    &song.title,
                    query,
                    t,
                    &key("hit/title"),
                ))
                .child(match lyric {
                    Some(line) => row()
                        .key(key("lyric"))
                        .gap(metrics::n(4))
                        .center_y()
                        .w_full()
                        .min_w(0.0)
                        .child(icons::lyrics(11.0, t.faint))
                        .child(marked(
                            text(line.to_string())
                                .font(CAPTION)
                                .color(t.muted)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                            line,
                            query,
                            t,
                            &key("hit/lyric"),
                        )),
                    None => {
                        let subtitle = song.subtitle();
                        marked(
                            text(subtitle.clone())
                                .key(key("artist"))
                                .font(CAPTION)
                                .color(t.muted)
                                .truncate(),
                            &subtitle,
                            query,
                            t,
                            &key("hit/subtitle"),
                        )
                    }
                }),
        )
        .child(
            col()
                .items_end()
                .min_h(cover)
                .justify_between()
                .child(
                    text(song.duration_text())
                        .key(key("time"))
                        .font(TIME)
                        .color(t.muted),
                )
                .child(availability(song, t).key(key("state"))),
        )
}

/// Paints the words of `text` that `query` matched in the theme's `mark` orange, so every row of
/// a filtered list shows why it is there. Ink only, no fill: the row keeps reading as one line of
/// text, with the matching words lit rather than boxed. A `TextHighlight` only paints, so the
/// text is shaped once and a title still truncates where it did. Each mark is keyed
/// `<row>/hit/<field>/<n>` so a test can read where the match was drawn.
fn marked(el: El, text: &str, query: &str, t: &AppTheme, key: &str) -> El {
    if query.is_empty() {
        return el;
    }
    el.text_highlights(
        crate::model::search::marks(text, query)
            .into_iter()
            .enumerate()
            .map(|(index, range)| {
                rune::TextHighlight::new(range, Color::TRANSPARENT)
                    .color(t.mark)
                    .key(format!("{key}/{index}"))
            }),
    )
}

fn availability(song: &crate::model::song::Song, t: &AppTheme) -> El {
    if song.cached_audio {
        row()
            .gap(metrics::n(2))
            .center_y()
            .child(el().size(5.0, 5.0).radius(3.0).fill(t.ok))
            .child(text(crate::t!("music.row_cached")).font(TIME).color(t.ok))
    } else {
        row()
            .gap(metrics::n(2))
            .center_y()
            .child(icons::cloud(12.0, t.faint))
            .child(text(crate::t!("music.row_cloud")).font(TIME).color(t.faint))
    }
}

fn mini_player(s: &State, t: &AppTheme, song: &crate::model::song::Song) -> El {
    let id = song.id.clone();
    let playing = s.playing;
    row()
        .key("music/mini")
        .role("button")
        .label(crate::tf!("music.mini_playing", &[("title", &song.title)]))
        .focusable(true)
        .w_full()
        .h(58.0)
        .px(metrics::PAD)
        .gap(metrics::GAP)
        .center_y()
        .fill(t.surface_2)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_song(&id, tx))
        .child(cover_image(song, s.cover_thumb(&song.id), 38.0, t))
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
                .label(if playing {
                    crate::t!("common.pause")
                } else {
                    crate::t!("common.play")
                })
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
    let music_on = s.screen == Screen::Music;
    let settings_on = s.screen == Screen::Settings;
    row()
        .key("bottom-nav")
        .w_full()
        .h(s.settings.nav_h as f32)
        .fill(t.surface)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .child(
            row()
                .key("bottom-nav/content")
                .w_full()
                .h_full()
                .px(metrics::PAD)
                .gap(metrics::GAP)
                .center_y()
                .offset(0.0, s.settings.nav_content_y as f32)
                // Icon-only tabs: the music tab wears the app's own badge, dimmed when it is
                // not current.
                .child(nav_item(
                    "nav/music",
                    crate::t!("nav.music"),
                    icons::app_icon(
                        27.0,
                        if music_on { t.logo_bg } else { t.faint },
                        if music_on { t.logo_fg } else { t.surface },
                    ),
                    |s: &mut State| s.go(Screen::Music),
                ))
                .child(nav_item(
                    "nav/settings",
                    crate::t!("nav.settings"),
                    icons::sliders(26.0, if settings_on { t.brand } else { t.muted }),
                    |s: &mut State| s.go(Screen::Settings),
                )),
        )
}

fn nav_item<F>(key: &str, label: &str, icon: El, on: F) -> El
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
        .radius(14.0)
        .on_press(on)
        .child(icon)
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
        .size(BAR_BTN, BAR_BTN)
        .radius(BAR_BTN / 2.0)
        .center()
        .fill(if active { t.brand_soft } else { t.surface })
        .border(1.0, if active { t.brand.alpha(0.35) } else { t.line })
        .hover(t.surface_2)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(on)
        .child(icon)
}
