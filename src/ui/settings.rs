use super::*;
use rune::tok::motion;
use rune::{col, el, row, text, Align, Tx};
use rune_kit::{Kit, Loader, SegmentedControl, Slider, TextInput};

use crate::cache;
use crate::model::{settings as prefs, ConnState, State, SyncState};
use crate::ui::music::nav;

pub fn settings(s: &State, t: &AppTheme, k: &Kit) -> El {
    let mut items: Vec<El> = Vec::new();

    items.push(section(t, crate::t!("settings.interface")));
    items.push(
        card(t)
            .key("settings/language")
            .child(field_label(t, crate::t!("settings.language")))
            .child(
                SegmentedControl::new(
                    &[crate::t!("settings.language_system"), "English", "简体中文"],
                    Some(s.locale_choice()),
                )
                .label(crate::t!("settings.language"))
                .width(None)
                .on_pick(|s: &mut State, picked, _| s.set_locale_choice(picked))
                .build(k),
            ),
    );
    items.push(
        card(t)
            .key("settings/appearance")
            .child(field_label(t, crate::t!("settings.appearance")))
            .child(
                SegmentedControl::new(
                    &[
                        crate::t!("settings.appearance_system"),
                        crate::t!("settings.appearance_light"),
                        crate::t!("settings.appearance_dark"),
                    ],
                    Some(s.settings.appearance.index()),
                )
                .label(crate::t!("settings.appearance"))
                .width(None)
                .on_pick(|s: &mut State, picked, _| s.set_appearance(picked))
                .build(k),
            ),
    );
    items.push(
        card(t)
            .key("settings/layout")
            .child(field_label(t, crate::t!("settings.layout")))
            .children(layout_rows(s, t, k)),
    );

    items.push(section(t, crate::t!("settings.cloud")));
    items.push(status_card(s, t, k));
    // A saved credential collapses the form: the status card carries the whole story and
    // its delete button is the way back to typing one in. A failed round reopens the form
    // so a wrong key can be corrected in place instead of retyped from scratch. While the
    // launch read is still out, the page waits for it rather than drawing a form the pair may
    // make unnecessary.
    let configured = s.settings.is_configured();
    if (!configured && !s.credential_pending) || matches!(s.conn, ConnState::Error(_)) {
        items.push(cloud_form(s, t, k));
    }

    if configured {
        items.push(section(t, crate::t!("settings.library")));
        items.push(
            card(t)
                .key("settings/library")
                .child(
                    text(crate::t!("settings.recover_hint"))
                        .font(CAPTION)
                        .color(t.muted)
                        .w_full()
                        .wrap(),
                )
                .child(if s.recovering {
                    row()
                        .w_full()
                        .gap(metrics::GAP)
                        .center_y()
                        .child(rune_kit::Loader::new().size(16.0).color(t.brand).build(k))
                        .child(
                            text(crate::t!("settings.recovering"))
                                .font(CAPTION)
                                .color(t.brand),
                        )
                } else {
                    row()
                        .key("settings/recover")
                        .role("button")
                        .label(crate::t!("settings.recover"))
                        .focusable(true)
                        .w_full()
                        .h(46.0)
                        .radius(14.0)
                        .center()
                        .fill(t.surface_2)
                        .border(1.0, t.line_strong)
                        .hover(t.surface)
                        .motion(motion::SNAPPY)
                        .on_press(|s: &mut State, tx: &mut Tx| s.start_recover(tx))
                        .child(
                            text(crate::t!("settings.recover"))
                                .font(LABEL)
                                .color(t.text)
                                .truncate(),
                        )
                }),
        );
    }

    items.push(section(t, crate::t!("settings.cache")));
    items.push(
        card(t)
            .key("settings/cache")
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        text(cache::human_bytes(s.cache_bytes))
                            .font(rune::TextStyle::new(22.0, 620.0))
                            .color(t.text)
                            .grow(1.0),
                    )
                    .child(
                        text(crate::tf!(
                            "settings.cache_count",
                            &[("songs", &s.cache_dirs), ("files", &s.cache_files)]
                        ))
                        .font(CAPTION)
                        .color(t.muted),
                    ),
            )
            .child(
                text(crate::tf!(
                    "settings.lyrics_indexed",
                    &[("count", &s.index.songs)]
                ))
                .font(CAPTION)
                .color(t.muted)
                .w_full()
                .wrap(),
            )
            .child(
                text(crate::t!("settings.cache_hint"))
                    .font(CAPTION)
                    .color(t.muted)
                    .w_full()
                    .wrap(),
            )
            .child(secondary(
                t,
                crate::t!("settings.clear_cache"),
                "settings/clear-cache",
                s.cache_bytes > 0,
                |s: &mut State| s.clear_cache_confirm = true,
            )),
    );

    items.push(section(t, crate::t!("settings.about")));
    items.push(
        card(t)
            .key("settings/about")
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        text(crate::t!("app.name"))
                            .font(rune::TextStyle::new(17.0, 620.0))
                            .color(t.text)
                            .grow(1.0),
                    )
                    .child(text("0.1.0").font(TIME).color(t.faint)),
            )
            .child(
                text(crate::t!("settings.about_body"))
                    .font(CAPTION)
                    .color(t.muted)
                    .w_full()
                    .wrap(),
            ),
    );

    screen(s, "settings", None, body(items), Some(nav(s, t)))
}

/// The credential form. It is only on screen while there is nothing saved (or while a
/// saved credential fails), so the page shows one clear task at a time.
fn cloud_form(s: &State, t: &AppTheme, k: &Kit) -> El {
    card(t)
        .key("settings/cloud")
        .child(field_label(t, crate::t!("settings.account")))
        .child(
            TextInput::new(&s.form.account)
                .placeholder(crate::t!("settings.account"))
                .width(None)
                .height(metrics::FIELD_H)
                .on_edit(|s: &mut State| &mut s.form.account)
                .build(k)
                .key("settings/account"),
        )
        .child(field_label(t, crate::t!("settings.access")))
        .child(
            TextInput::new(&s.form.access)
                .placeholder(crate::t!("settings.access_placeholder"))
                .width(None)
                .height(metrics::FIELD_H)
                .on_edit(|s: &mut State| &mut s.form.access)
                .build(k)
                .key("settings/access"),
        )
        .child(field_label(t, crate::t!("settings.secret")))
        .child(
            TextInput::new(&s.form.secret)
                .placeholder(crate::t!("settings.secret_placeholder"))
                .width(None)
                .height(metrics::FIELD_H)
                .secure()
                .on_edit(|s: &mut State| &mut s.form.secret)
                .build(k)
                .key("settings/secret"),
        )
        .child(field_label(t, crate::t!("settings.bucket")))
        .child(
            TextInput::new(&s.form.bucket)
                .placeholder(prefs::DEFAULT_BUCKET)
                .width(None)
                .height(metrics::FIELD_H)
                .on_edit(|s: &mut State| &mut s.form.bucket)
                .build(k)
                .key("settings/bucket"),
        )
        .child(
            text(crate::t!("settings.creds_hint"))
                .font(CAPTION)
                .color(t.muted)
                .w_full()
                .wrap(),
        )
        .child(
            text(crate::t!("settings.bucket_hint"))
                .font(CAPTION)
                .color(t.muted)
                .w_full()
                .wrap(),
        )
        .child(primary_tx(
            t,
            crate::t!("settings.save"),
            "settings/save",
            true,
            |s: &mut State, tx: &mut Tx| {
                s.save_and_connect(tx);
            },
        ))
}

fn status_card(s: &State, t: &AppTheme, k: &Kit) -> El {
    let (color, label) = match &s.conn {
        ConnState::Unset => (t.faint, crate::t!("settings.unset").to_string()),
        ConnState::Configured => (t.warn, crate::t!("settings.configured").to_string()),
        ConnState::Checking if s.credential_pending => {
            (t.warn, crate::t!("settings.vault_loading").to_string())
        }
        ConnState::Checking => (t.warn, crate::t!("settings.checking").to_string()),
        ConnState::Ready {
            created_bucket,
            created_library,
        } => (
            t.ok,
            if *created_bucket {
                crate::tf!("settings.ready_created", &[("bucket", &s.settings.bucket)])
            } else if *created_library {
                crate::tf!("settings.ready_marked", &[("bucket", &s.settings.bucket)])
            } else {
                crate::tf!("settings.ready", &[("bucket", &s.settings.bucket)])
            },
        ),
        ConnState::Error(message) => (t.danger, message.clone()),
    };
    let mut status = row()
        .w_full()
        .gap(metrics::GAP)
        .center_y()
        .child(el().size(8.0, 8.0).radius(4.0).fill(color))
        .child(
            text(label)
                .font(LABEL)
                .color(if matches!(&s.conn, ConnState::Error(_)) {
                    t.danger
                } else {
                    t.text
                })
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        );
    // The one destructive action on this page lives with the state it destroys: a saved
    // credential shows a delete button instead of a form to retype it into.
    if s.settings.is_configured() {
        status = status.child(remove_button(t));
    }
    let mut card = card(t).key("settings/status").child(status);
    if s.sync == SyncState::Syncing {
        card = card.child(
            row()
                .gap(metrics::GAP)
                .center_y()
                .child(Loader::new().size(14.0).color(t.brand).build(k))
                .child(
                    text(crate::t!("settings.syncing_body"))
                        .font(CAPTION)
                        .color(t.brand),
                ),
        );
    }
    if s.last_sync_ms > 0 {
        card = card.child(
            text(crate::tf!(
                "settings.last_sync",
                &[("when", &relative_time(s.last_sync_ms))]
            ))
            .font(CAPTION)
            .color(t.muted),
        );
    }
    card
}

/// The status card's delete control: a trash glyph at 32 pt so it reads as one action
/// beside the connection state, not as a second line of status.
fn remove_button(t: &AppTheme) -> El {
    row()
        .key("settings/remove-creds")
        .role("button")
        .label(crate::t!("settings.clear_creds"))
        .focusable(true)
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .fill(t.danger_soft)
        .hover(t.danger.alpha(0.2))
        .press_scale(0.94)
        .motion(motion::SNAPPY)
        .on_press(|s: &mut State| s.remove_creds_confirm = true)
        .child(icons::trash(16.0, t.danger))
}

fn relative_time(ms: i64) -> String {
    let delta = crate::model::now_ms().saturating_sub(ms).max(0);
    if delta < 60_000 {
        crate::t!("settings.just_now").into()
    } else if delta < 3_600_000 {
        crate::tf!("settings.minutes_ago", &[("n", &(delta / 60_000))])
    } else if delta < 86_400_000 {
        crate::tf!("settings.hours_ago", &[("n", &(delta / 3_600_000))])
    } else {
        crate::tf!("settings.days_ago", &[("n", &(delta / 86_400_000))])
    }
}

fn layout_rows(s: &State, t: &AppTheme, k: &Kit) -> Vec<El> {
    vec![
        px_row(
            t,
            k,
            "settings/top-pad",
            crate::t!("settings.top_pad"),
            s.top_pad(),
            prefs::TOP_PAD_MIN,
            prefs::TOP_PAD_MAX,
            |s: &State| s.top_pad(),
            State::set_top_pad,
        ),
        divider(t),
        px_row(
            t,
            k,
            "settings/row-h",
            crate::t!("settings.row_h"),
            s.settings.row_h,
            prefs::ROW_H_MIN,
            prefs::ROW_H_MAX,
            |s: &State| s.settings.row_h,
            State::set_row_h,
        ),
        divider(t),
        px_row(
            t,
            k,
            "settings/nav-h",
            crate::t!("settings.nav_h"),
            s.settings.nav_h,
            prefs::NAV_H_MIN,
            prefs::NAV_H_MAX,
            |s: &State| s.settings.nav_h,
            State::set_nav_h,
        ),
        divider(t),
        px_row(
            t,
            k,
            "settings/nav-content-y",
            crate::t!("settings.nav_y"),
            s.settings.nav_content_y,
            prefs::NAV_CONTENT_Y_MIN,
            prefs::NAV_CONTENT_Y_MAX,
            |s: &State| s.settings.nav_content_y,
            State::set_nav_content_y,
        ),
    ]
}

/// One layout row: a label, steppers and a slider with a one-point step, plus the value.
#[allow(clippy::too_many_arguments)] // label, range, getter and setter for one row
fn px_row<G, F>(
    t: &AppTheme,
    k: &Kit,
    key: &str,
    label: &str,
    value: i32,
    min: i32,
    max: i32,
    get: G,
    set: F,
) -> El
where
    G: Fn(&State) -> i32 + Copy + 'static,
    F: Fn(&mut State, i32) + Clone + 'static,
{
    let dec = set.clone();
    let dec_get = get;
    let inc = set.clone();
    let inc_get = get;
    let change = set;
    col()
        .key(key)
        .w_full()
        .gap(metrics::GAP)
        .child(
            text(label.to_string())
                .font(BODY)
                .color(t.text)
                .w_full()
                .truncate(),
        )
        .child(
            row()
                .key(format!("{key}/controls"))
                .w_full()
                .gap(metrics::GAP)
                .center_y()
                .child(step_button(
                    t,
                    format!("{key}/minus"),
                    icons::minus(12.0, t.text),
                    format!("{label} −"),
                    move |s: &mut State| {
                        let next = (dec_get(s) - 1).clamp(min, max);
                        dec(s, next);
                    },
                ))
                .child(
                    col().grow(1.0).min_w(0.0).child(
                        Slider::new(format!("{key}/slider"), value as f32)
                            .range(min as f32..=max as f32)
                            .step(1.0)
                            .label(label.to_string())
                            .hide_label()
                            .value_text(format!("{value} pt"))
                            .fill()
                            .on_change(move |s: &mut State, next, _done| {
                                change(s, (next.round() as i32).clamp(min, max));
                            })
                            .build(k),
                    ),
                )
                .child(step_button(
                    t,
                    format!("{key}/plus"),
                    icons::plus(12.0, t.text),
                    format!("{label} +"),
                    move |s: &mut State| {
                        let next = (inc_get(s) + 1).clamp(min, max);
                        inc(s, next);
                    },
                ))
                .child(
                    text(format!("{value} pt"))
                        .key(format!("{key}/value"))
                        .font(CAPTION)
                        .color(t.muted)
                        .w(42.0)
                        .align(Align::End),
                ),
        )
}

fn step_button<F>(
    t: &AppTheme,
    key: impl Into<String>,
    glyph: El,
    label: impl Into<String>,
    on: F,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(28.0, 28.0)
        .radius(9.0)
        .center()
        .fill(t.surface_2)
        .border(1.0, t.line_strong)
        .hover(t.surface)
        .press(t.line)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(glyph)
}
