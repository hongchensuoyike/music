use super::*;
use rune::{col, el, row, text, Drag, Phase, Tx};
use rune_kit::{Kit, Loader};

use crate::model::settings::RepeatMode;
use crate::model::{time_text, State};

const TRACK_W: f32 = 262.0;

pub fn detail(s: &State, t: &AppTheme, k: &Kit) -> El {
    let Some(song) = s.current_song() else {
        return screen(
            s,
            "detail",
            Some(header(s, t, crate::t!("detail.now_playing"), None, true)),
            body(vec![empty(
                t,
                icons::music(26.0, t.faint),
                crate::t!("detail.empty_title"),
                crate::t!("detail.empty_message"),
            )]),
            None,
        );
    };

    let trash = {
        let id = song.id.clone();
        icon_button(
            t,
            icons::trash(
                18.0,
                s.delete_confirm.as_deref().map_or(t.text, |_| t.danger),
            ),
            "song/delete",
            crate::t!("detail.delete"),
            move |s: &mut State| s.request_delete(&id),
        )
    };

    let top = top_block(s, t, k, song);
    let lyrics = lyrics_block(s, t);
    let controls = controls(s, t, k);
    screen(
        s,
        "detail",
        Some(header(
            s,
            t,
            crate::t!("detail.now_playing"),
            Some(
                row()
                    .gap(metrics::GAP)
                    .center_y()
                    .child(sleep_button(s, t))
                    .child(trash),
            ),
            true,
        )),
        col()
            .key("song/page")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(top)
            .child(lyrics),
        Some(controls),
    )
}

/// The header's sleep-timer control: a moon beside the remaining time once it is armed, and
/// a plain moon button before that. Tapping it opens the duration sheet.
fn sleep_button(s: &State, t: &AppTheme) -> El {
    let active = s.sleep.active();
    let remaining = time_text(s.sleep.remaining_ms);
    let label = if active {
        crate::tf!("detail.sleep_remaining", &[("time", &remaining)])
    } else {
        crate::t!("detail.sleep_timer").to_string()
    };
    let mut pill = row()
        .key("song/sleep")
        .role("button")
        .label(label)
        .focusable(true)
        .h(38.0)
        .min_w(38.0)
        .radius(19.0)
        .center()
        .gap(metrics::n(3))
        .px(metrics::n(5))
        .fill(if active { t.brand_soft } else { t.surface_2 })
        .border(1.0, if active { t.brand.alpha(0.35) } else { t.line })
        .hover(lighten(
            if active { t.brand_soft } else { t.surface_2 },
            t.dark,
        ))
        .press(t.line_strong)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(|s: &mut State| s.sleep_sheet_open = true)
        .child(icons::sleep(16.0, if active { t.brand } else { t.text }));
    if active {
        pill = pill.child(text(remaining).font(TIME).color(t.brand));
    }
    pill
}

/// The repeat control, right of the transport: list repeat, then single-song, then off. The
/// current mode is the one the next tap leaves, which is what the accessible label says.
fn repeat_button(s: &State, t: &AppTheme) -> El {
    let (glyph, label) = match s.settings.repeat {
        RepeatMode::All => (icons::repeat(21.0, t.brand), crate::t!("detail.repeat_all")),
        RepeatMode::One => (
            icons::repeat_one(21.0, t.brand),
            crate::t!("detail.repeat_one"),
        ),
        RepeatMode::Off => (icons::repeat(21.0, t.faint), crate::t!("detail.repeat_off")),
    };
    row()
        .key("song/repeat")
        .role("button")
        .label(label)
        .focusable(true)
        .size(40.0, 40.0)
        .radius(20.0)
        .center()
        .hover(t.surface_2)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(|s: &mut State, tx: &mut Tx| s.cycle_repeat(tx))
        .child(glyph)
}

fn top_block(s: &State, t: &AppTheme, k: &Kit, song: &crate::model::song::Song) -> El {
    let mut meta = row().gap(metrics::n(3)).center_y();
    meta = meta.child(
        text(if song.has_lyrics() {
            crate::tf!("detail.lyrics_lines", &[("count", &song.lyrics_lines)])
        } else {
            crate::t!("detail.no_lyrics").to_string()
        })
        .font(TIME)
        .color(t.muted),
    );
    meta = meta.child(el().size(3.0, 3.0).radius(2.0).fill(t.faint));
    meta = meta.child(text(song.duration_text()).font(TIME).color(t.muted));
    if song.cached_audio {
        meta = meta.child(el().size(3.0, 3.0).radius(2.0).fill(t.faint));
        meta = meta.child(text(crate::t!("detail.cached")).font(TIME).color(t.ok));
    }

    let mut info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(metrics::n(3))
        .child(
            text(song.title.clone())
                .font(rune::TextStyle::new(22.0, 650.0))
                .color(t.text)
                .w_full()
                .truncate(),
        )
        .child(
            text(song.subtitle())
                .font(BODY)
                .color(t.muted)
                .w_full()
                .truncate(),
        )
        .child(meta);

    if s.audio_loading {
        info = info.child(
            row()
                .gap(metrics::GAP)
                .center_y()
                .child(Loader::new().size(14.0).color(t.brand).build(k))
                .child(text(crate::t!("detail.caching")).font(TIME).color(t.brand)),
        );
    } else if let Some(error) = &s.audio_error {
        info = info.child(error_notice(t, error).key("song/audio-error"));
    } else if !song.cached_audio && s.player.is_none() {
        info = info.child(notice(t, crate::t!("detail.cloud_hint")).key("song/cloud-hint"));
    }

    col()
        .key("song/top")
        .w_full()
        .px(metrics::PAD)
        .pt(metrics::GAP)
        .pb(metrics::GAP)
        .gap(metrics::GAP)
        .child(
            row()
                .w_full()
                .gap(metrics::GAP)
                .child(cover_image(song, s.cover_image.as_ref(), 116.0, t))
                .child(info),
        )
}

fn lyrics_block(s: &State, t: &AppTheme) -> El {
    let mut children: Vec<El> = Vec::new();
    if s.lyrics.is_empty() {
        children.push(
            empty(
                t,
                icons::lyrics(24.0, t.faint),
                crate::t!("detail.lyrics_empty_title"),
                crate::t!("detail.lyrics_empty_message"),
            )
            .key("song/lyrics-empty"),
        );
    } else {
        children.push(el().key("song/lyrics-top").w_full().h(54.0).a11y_hidden());
        for (index, line) in s.lyrics.lines.iter().enumerate() {
            let active = s.lyric_index == Some(index);
            children.push(
                text(line.text.clone())
                    .key(format!("song/lyric/{index}"))
                    .font(rune::TextStyle::new(
                        if active { 18.0 } else { 15.5 },
                        if active { 620.0 } else { 450.0 },
                    ))
                    .color(if active {
                        t.brand
                    } else if s.lyrics.timed {
                        t.muted
                    } else {
                        t.text
                    })
                    .w_full()
                    .wrap()
                    .min_h(36.0)
                    .py(metrics::n(2))
                    .opacity(if active || !s.lyrics.timed { 1.0 } else { 0.72 }),
            );
        }
        children.push(
            el().key("song/lyrics-bottom")
                .w_full()
                .h(120.0)
                .a11y_hidden(),
        );
    }
    col()
        .key("song/lyrics-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(Default::default())
        .gap(metrics::n(2))
        .px(metrics::PAD)
        .child(col().w_full().children(children))
}

fn controls(s: &State, t: &AppTheme, k: &Kit) -> El {
    let duration = s.duration_ms.max(1) as f32;
    let fraction = (s.position_ms as f32 / duration).clamp(0.0, 1.0);
    let playing = s.playing && s.player.is_some();
    let loading = s.audio_loading;

    let track = row()
        .key("song/progress")
        .w_full()
        .h(22.0)
        .center_y()
        .on_drag(|s: &mut State, d: &mut Drag, _tx: &mut Tx| {
            if matches!(d.phase, Phase::Down | Phase::Move) {
                s.seek_fraction((d.x / TRACK_W).clamp(0.0, 1.0));
            }
        })
        .child(
            row()
                .w_full()
                .h(4.0)
                .radius(2.0)
                .fill(t.line_strong)
                .child(row().h_full().radius(2.0).fill(t.brand).w_frac(fraction)),
        );

    let mut play_child = if loading {
        Loader::new().size(22.0).color(t.on_brand).build(k)
    } else if playing {
        icons::pause(20.0, t.on_brand)
    } else {
        icons::play(20.0, t.on_brand)
    };
    if loading {
        play_child = play_child.opacity(0.9);
    }

    let play = row()
        .key("song/play")
        .role("button")
        .label(if playing {
            crate::t!("common.pause")
        } else {
            crate::t!("common.play")
        })
        .focusable(!loading)
        .size(58.0, 58.0)
        .radius(29.0)
        .center()
        .fill(if loading { t.surface_2 } else { t.brand })
        .hover(if loading {
            t.surface_2
        } else {
            lighten(t.brand, t.dark)
        })
        .press_scale(0.97)
        .on_press(|s: &mut State, tx: &mut Tx| s.toggle_play(tx))
        .child(play_child);

    let muted = s.player.as_ref().is_some_and(|p| p.muted());
    col()
        .key("song/controls")
        .w_full()
        .gap(metrics::GAP)
        .px(metrics::PAD)
        .pt(metrics::GAP)
        .pb(metrics::GAP)
        .fill(t.surface)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .child(
            row()
                .w_full()
                .gap(metrics::GAP)
                .center_y()
                .child(
                    text(time_text(s.position_ms))
                        .font(TIME)
                        .color(t.muted)
                        .w(38.0),
                )
                .child(col().grow(1.0).min_w(0.0).child(track))
                .child(
                    text(time_text(s.duration_ms))
                        .font(TIME)
                        .color(t.muted)
                        .w(38.0)
                        .align(rune::Align::End),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(metrics::GAP)
                .center_y()
                .child(
                    row()
                        .key("song/mute")
                        .role("button")
                        .label(if muted {
                            crate::t!("detail.unmute")
                        } else {
                            crate::t!("detail.mute")
                        })
                        .focusable(true)
                        .size(40.0, 40.0)
                        .radius(20.0)
                        .center()
                        .hover(t.surface_2)
                        .on_press(|s: &mut State, tx: &mut Tx| s.toggle_mute(tx))
                        .child(if muted {
                            icons::mute(18.0, t.faint)
                        } else {
                            icons::volume(18.0, t.muted)
                        }),
                )
                .child(el().grow(1.0))
                .child(
                    row()
                        .gap(metrics::GAP)
                        .center_y()
                        .child(
                            row()
                                .key("song/prev")
                                .role("button")
                                .label(crate::t!("detail.prev"))
                                .focusable(true)
                                .size(46.0, 46.0)
                                .radius(23.0)
                                .center()
                                .fill(t.surface_2)
                                .hover(t.line)
                                .on_press(|s: &mut State, tx: &mut Tx| s.prev_song(tx))
                                .child(icons::prev(18.0, t.text)),
                        )
                        .child(play)
                        .child(
                            row()
                                .key("song/next")
                                .role("button")
                                .label(crate::t!("detail.next"))
                                .focusable(true)
                                .size(46.0, 46.0)
                                .radius(23.0)
                                .center()
                                .fill(t.surface_2)
                                .hover(t.line)
                                .on_press(|s: &mut State, tx: &mut Tx| s.next_song(tx))
                                .child(icons::next(18.0, t.text)),
                        ),
                )
                .child(el().grow(1.0))
                .child(repeat_button(s, t)),
        )
}
