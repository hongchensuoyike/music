//! Shared drawing: pages, cards, fields, buttons, covers and overlays.
#![allow(dead_code)]

use rune::tok::motion;
use rune::{
    canvas_with, col, el, row, text, Align, ArenaOutput, Color, Drag, El, GesturePhase,
    PanRecognizer, Phase, RecognizerOutput, Shape, ShapeGradient, SurfaceFit, TextStyle, Tx,
    WheelEvent,
};
use rune_kit::{
    Callout, CalloutMetrics, CalloutVariant, Dialog, DialogMetrics, Divider, Field, Kit, TextInput,
};
use std::rc::Rc;

use crate::model::song::Song;
use crate::model::{hue_of, State, SwipeAxis};
use crate::theme::{metrics, AppTheme};

pub mod add;
pub mod detail;
pub mod edit;
pub mod icons;
pub mod lyrics;
pub mod music;
pub mod settings;

pub const TITLE: TextStyle = TextStyle::new(27.0, 650.0);
pub const HEADING: TextStyle = TextStyle::new(17.0, 600.0);
pub const BODY: TextStyle = TextStyle::new(14.0, 450.0);
pub const LABEL: TextStyle = TextStyle::new(13.0, 550.0);
pub const CAPTION: TextStyle = TextStyle::new(11.5, 450.0);
pub const MICRO: TextStyle = TextStyle::new(10.0, 600.0);
pub const TIME: TextStyle = TextStyle::new(11.0, 500.0).mono();

pub const BODY_GAP: f32 = metrics::PAD;

/// The top bar's height: one 38 pt control row under the page's 12 pt inset. The song page
/// takes it off the window when it plans its lyric window.
pub const HEADER_H: f32 = metrics::GAP + 38.0;

pub fn screen(
    s: &State,
    name: &'static str,
    header: Option<El>,
    body: El,
    footer: Option<El>,
) -> El {
    // The top distance is the user's setting, not the platform's safe area: the header and
    // the scrolling body start exactly that far from the window top (or from the desktop
    // titlebar). The footer stays pinned to the window's bottom edge, so a larger top gap
    // gives a shorter page rather than lifting the navigation bar.
    let mut content = col().w_full().grow(1.0).min_h(0.0).pt(s.top_pad() as f32);
    if let Some(header) = header {
        content = content.child(header);
    }
    content = content.child(body);

    let mut root = col()
        .key(format!("screen/{name}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(content);
    if let Some(footer) = footer {
        root = root.child(footer);
    }
    root
}
/// How far sideways (points, of the 390 pt phone) a drag must travel to count as a page pull.
pub const SWIPE_SIDE_PT: f32 = 64.0;

/// How far down the song page a finger must travel to collapse it.
pub const SWIPE_DOWN_PT: f32 = 88.0;

/// The direction of a finished page pull recognized by [`page_swipes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSwipe {
    Left,
    Right,
    Down,
}

/// Runs page pulls through the gesture arena rather than claiming the drag axis up front.
///
/// A sideways pull counts once it clears [`SWIPE_SIDE_PT`] and clearly dominates vertically;
/// when `down` is set, a downward pull counts once it clears [`SWIPE_DOWN_PT`]. Because each
/// recognizer decides only once the finger really travels that way, a vertical scroll (or a
/// downward pull) that starts with a small sideways drift keeps going instead of being taken
/// over as a dead horizontal drag. A control that drags for itself (the progress bar) sits
/// outside these regions and keeps its own gesture.
pub fn page_swipes<F>(root: El, down: bool, act: F) -> El
where
    F: Fn(&mut State, &mut Tx, PageSwipe) + 'static,
{
    let act = Rc::new(act);
    let arena_act = Rc::clone(&act);
    let root = root.on_gesture_arena(
        move |arena| {
            arena.add(PanRecognizer::horizontal().with_slop(SWIPE_SIDE_PT));
            if down {
                arena.add(PanRecognizer::vertical().with_slop(SWIPE_DOWN_PT));
            }
        },
        move |s: &mut State, out: ArenaOutput, tx: &mut Tx| {
            let RecognizerOutput::Pan {
                phase: GesturePhase::Ended,
                cancelled: false,
                total_dx,
                total_dy,
                ..
            } = out.output
            else {
                return;
            };
            let direction = if down && out.member.raw() == 1 {
                // The vertical recognizer subtracted its slop from Y on activation; add it
                // back so the dominance check matches the pull the finger actually made.
                let dy = total_dy.abs() + SWIPE_DOWN_PT;
                if total_dy <= 0.0 || dy <= total_dx.abs() {
                    return;
                }
                PageSwipe::Down
            } else {
                // Same for X on the horizontal recognizer.
                let dx = total_dx.abs() + SWIPE_SIDE_PT;
                if dx <= total_dy.abs() * 1.2 {
                    return;
                }
                if total_dx > 0.0 {
                    PageSwipe::Right
                } else {
                    PageSwipe::Left
                }
            };
            arena_act(s, tx, direction);
        },
    );
    // A trackpad two-finger swipe is a wheel gesture, not a touch drag: the same page pull
    // reads the wheel's horizontal (or downward) travel. Touch drags keep reaching the arena
    // above; wheel deltas that are mostly vertical decline and scroll as before.
    root.on_wheel(move |s: &mut State, ev: WheelEvent, tx: &mut Tx| {
        wheel_page_swipe(s, tx, ev, down, SWIPE_SIDE_PT, |s, tx, way| {
            act(s, tx, way);
        })
    })
}

/// A rightward pull across the page, or two fingers swiping right on a trackpad, is the same
/// trip as the header's back arrow. The form pages (add, edit, edit lyrics) use this while
/// leaving vertical scrolling and leftward drags to their content.
pub fn back_swipes(root: El) -> El {
    page_swipes(root, false, |s: &mut State, tx: &mut Tx, way| {
        if way == PageSwipe::Right {
            s.back();
            tx.instant();
        }
    })
}

/// Reads a trackpad two-finger scroll as a page pull. Horizontal travel past `side_pt` acts as
/// [`PageSwipe::Left`] or [`PageSwipe::Right`]; when `down` is set, downward vertical travel
/// past [`SWIPE_DOWN_PT`] acts as [`PageSwipe::Down`]. Any other vertical wheel declines
/// (`false`) so the page's scroll view keeps it. A phased gesture (macOS trackpad) picks its
/// axis once from its opening motion and fires at most once; an unphased wheel that pauses
/// starts a fresh run. Returns true when the event belonged to the pull.
pub fn wheel_page_swipe<F>(
    s: &mut State,
    tx: &mut Tx,
    ev: WheelEvent,
    down: bool,
    side_pt: f32,
    act: F,
) -> bool
where
    F: FnOnce(&mut State, &mut Tx, PageSwipe),
{
    // A coast after the fingers lift is momentum, not a second pull; touchscreen pans already
    // arrive through the gesture arena.
    if ev.momentum || ev.touch {
        return false;
    }
    let now = ev.time.filter(|t| t.is_finite()).unwrap_or(0.0);
    let mut fire: Option<PageSwipe> = None;
    let mut claimed = false;
    let phase = ev.phase;
    {
        let swipe = &mut s.trackpad;
        match phase {
            GesturePhase::Began => {
                swipe.reset();
                swipe.phased = true;
                swipe.active = true;
                swipe.at = now;
            }
            GesturePhase::Moved if !swipe.phased => {
                // An unphased wheel (a mouse wheel, or a host that sends no phases) is one
                // short run: a pause starts a fresh axis and travel.
                if !swipe.active || (now - swipe.at).abs() > 0.25 {
                    swipe.reset();
                    swipe.active = true;
                }
                swipe.at = now;
            }
            GesturePhase::Moved => swipe.at = now,
            GesturePhase::Ended => {
                if !swipe.phased && !swipe.active {
                    swipe.reset();
                    swipe.active = true;
                }
                swipe.at = now;
            }
        }
        let (dx, dy) = (ev.dx, ev.dy);
        if dx == 0.0 && dy == 0.0 {
            claimed = !swipe.declined
                && (swipe.axis == SwipeAxis::Horizontal
                    || (down && swipe.axis == SwipeAxis::Vertical));
        } else if !swipe.declined {
            if swipe.axis == SwipeAxis::None {
                if dx.abs() > dy.abs() {
                    swipe.axis = SwipeAxis::Horizontal;
                } else if down && dy > 0.0 {
                    swipe.axis = SwipeAxis::Vertical;
                } else {
                    // Mostly vertical up (or down on a page with no downward pull): leave the
                    // entire gesture to the scroll view, including any later reversal.
                    swipe.axis = SwipeAxis::Vertical;
                    swipe.declined = true;
                }
            }
            if !swipe.declined {
                match swipe.axis {
                    SwipeAxis::Horizontal => {
                        claimed = true;
                        if !swipe.fired {
                            swipe.dx += dx;
                            if swipe.dx.abs() >= side_pt {
                                fire = Some(if swipe.dx > 0.0 {
                                    PageSwipe::Right
                                } else {
                                    PageSwipe::Left
                                });
                                swipe.fired = true;
                                swipe.dx = 0.0;
                            }
                        }
                    }
                    SwipeAxis::Vertical => {
                        claimed = true;
                        if !swipe.fired {
                            swipe.dy += dy;
                            if swipe.dy >= SWIPE_DOWN_PT {
                                fire = Some(PageSwipe::Down);
                                swipe.fired = true;
                                swipe.dy = 0.0;
                            }
                        }
                    }
                    SwipeAxis::None => {}
                }
            }
        }
    }
    let ended = (phase == GesturePhase::Ended).then(|| {
        let swipe = &mut s.trackpad;
        let was = claimed
            && (swipe.axis == SwipeAxis::Horizontal || (down && swipe.axis == SwipeAxis::Vertical));
        swipe.reset();
        was
    });
    if let Some(way) = fire {
        act(s, tx, way);
    }
    ended.unwrap_or(claimed)
}

pub fn body(children: impl IntoIterator<Item = El>) -> El {
    body_insets(children, metrics::PAD, 0.0)
}

/// [`body`] with its own vertical insets. The music list adds the mini player's height at the
/// bottom: the bar floats over the last strip of the list (so it can tuck away without
/// resizing the viewport and jerking the rows), and this padding keeps the last row clear of it.
pub fn body_insets(children: impl IntoIterator<Item = El>, top: f32, bottom: f32) -> El {
    let mut children: Vec<El> = children.into_iter().collect();
    children.push(
        el().key("body/bottom-space")
            .w_full()
            .h(BODY_GAP)
            .a11y_hidden(),
    );
    col()
        .key("body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(Default::default())
        .gap(BODY_GAP)
        .px(metrics::PAD)
        .pt(top)
        .pb(bottom)
        .children(children)
}

/// A page without a fixed header (Settings): its body carries the top inset as its first
/// scrollable row and reaches the window's top edge, so scrolling glides sections through the
/// transparent top band instead of clipping them below a solid strip. On desktop the inset is
/// zero and the first section lands exactly where [`body`] puts it.
pub fn screen_under_status(name: &'static str, t: &AppTheme, body: El, footer: Option<El>) -> El {
    let mut root = col()
        .key(format!("screen/{name}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.bg)
        .child(body);
    if let Some(footer) = footer {
        root = root.child(footer);
    }
    root
}

/// The scroll body of a page with no fixed header: the viewport reaches the window top, the
/// top distance lives inside the scroll content as a spacer, and the edge fades content only
/// while it is hidden under the top band.
pub fn status_body(s: &State, children: impl IntoIterator<Item = El>) -> El {
    let inset = s.top_pad() as f32;
    let mut children: Vec<El> = children.into_iter().collect();
    children.insert(
        0,
        el().key("body/status-space")
            .w_full()
            .h((inset + metrics::PAD - BODY_GAP).max(0.0))
            .a11y_hidden(),
    );
    let mut body = body_insets(children, 0.0, 0.0);
    // On a phone (or a desktop page with a non-zero top distance) the content glides under
    // the top band at full strength until the fade catches it; at rest nothing is hidden so
    // no fade is drawn.
    if s.layout.mobile || inset > 0.0 {
        body = body.scroll_edge_fade(inset.max(20.0));
    }
    body
}

pub fn header(
    s: &State,
    t: &AppTheme,
    title: impl Into<String>,
    trailing: Option<El>,
    back: bool,
) -> El {
    let leading = back.then(|| {
        icon_button(
            t,
            icons::back(18.0, t.text),
            "header/back",
            crate::t!("common.back"),
            |s: &mut State| s.back(),
        )
    });
    header_leading(s, t, title, trailing, leading)
}

/// A header with a caller-drawn leading control: a back arrow on the add page, the back
/// arrow that leaves a playback page, or none at all.
pub fn header_leading(
    s: &State,
    t: &AppTheme,
    title: impl Into<String>,
    trailing: Option<El>,
    leading: Option<El>,
) -> El {
    let mut content = row()
        .key("header/content")
        .w_full()
        .h(38.0)
        .center_y()
        .gap(metrics::GAP)
        .px(metrics::PAD);
    if let Some(leading) = leading {
        content = content.child(leading);
    }
    let title = title.into();
    if title.is_empty() {
        content = content.child(el().grow(1.0));
    } else {
        content = content.child(
            text(title)
                // The page's name in the top bar. A long one ends in an ellipsis inside the
                // space the trailing buttons leave it, so it never squeezes them.
                .key("header/title")
                .font(HEADING)
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    }
    if let Some(trailing) = trailing {
        content = content.child(trailing);
    }
    let _ = s;
    // Same rhythm as the music bar: one icon-button row, 12 pt from the top, with the page's
    // own 12 pt inset below it.
    row()
        .key("header")
        .w_full()
        .h(HEADER_H)
        .items_end()
        .child(content)
}

pub fn icon_button<F>(t: &AppTheme, icon: El, key: &str, label: impl Into<String>, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    row()
        .key(key)
        .role("button")
        .label(label.into())
        .focusable(true)
        .size(38.0, 38.0)
        .radius(19.0)
        .center()
        .fill(t.surface_2)
        .border(1.0, t.line)
        .hover(lighten(t.surface_2, t.dark))
        .press(t.line_strong)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(icon)
}

/// The same round control as [`icon_button`], for actions that need a `Tx` to repaint.
pub fn icon_button_tx<F>(t: &AppTheme, icon: El, key: &str, label: impl Into<String>, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    row()
        .key(key)
        .role("button")
        .label(label.into())
        .focusable(true)
        .size(38.0, 38.0)
        .radius(19.0)
        .center()
        .fill(t.surface_2)
        .border(1.0, t.line)
        .hover(lighten(t.surface_2, t.dark))
        .press(t.line_strong)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(icon)
}

pub fn card(t: &AppTheme) -> El {
    col()
        .w_full()
        .gap(metrics::GAP)
        .padding(metrics::CARD_PAD)
        .radius(metrics::CARD_RADIUS)
        .fill(t.surface)
        .border(1.0, t.line)
}

/// A section label. It carries no padding of its own: the page body's gap already spaces it
/// from the card above and below, so the page keeps a single rhythm.
pub fn section(t: &AppTheme, label: impl Into<String>) -> El {
    text(label.into()).font(MICRO).color(t.faint).w_full()
}

pub fn divider(t: &AppTheme, k: &Kit) -> El {
    Divider::horizontal().build(k).fill(t.line)
}

pub fn field_label(t: &AppTheme, label: impl Into<String>) -> El {
    text(label.into()).font(LABEL).color(t.muted).w_full()
}

pub fn input<S, F>(
    k: &Kit,
    key: &str,
    edit: &rune::TextEdit,
    field: F,
    placeholder: &str,
    secure: bool,
) -> El
where
    S: 'static,
    F: for<'a> Fn(&'a mut S) -> &'a mut rune::TextEdit + Clone + 'static,
{
    let mut input = TextInput::new(edit)
        .placeholder(placeholder)
        .width(None)
        .height(metrics::FIELD_H)
        .on_edit(field);
    if secure {
        input = input.secure();
    }
    input.build(k).key(key)
}

pub fn labelled(k: &Kit, label: impl Into<String>, control: El) -> El {
    Field::new().label(label).control(control).build(k)
}

pub fn primary<F>(t: &AppTheme, label: impl Into<String>, key: &str, enabled: bool, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    let label = label.into();
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .w_full()
        .h(50.0)
        .radius(15.0)
        .center()
        .motion(motion::SNAPPY)
        .child(
            text(label)
                .font(LABEL)
                .color(if enabled { t.on_brand } else { t.faint })
                .truncate(),
        );
    if enabled {
        base.fill(t.brand)
            .hover(lighten(t.brand, t.dark))
            .press_scale(0.985)
            .on_press(on)
    } else {
        base.fill(t.surface_2).border(1.0, t.line)
    }
}

/// A primary action drawn on the page's surface instead of a filled brand pill: a white
/// button with green ink in the light theme (the elevated surface with brand ink in the dark
/// one), so it sits calmly on the page's own background.
pub fn primary_on_surface<F>(
    t: &AppTheme,
    label: impl Into<String>,
    key: &str,
    enabled: bool,
    on: F,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    let label = label.into();
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .w_full()
        .h(50.0)
        .radius(15.0)
        .center()
        .motion(motion::SNAPPY)
        .child(
            text(label)
                .font(LABEL)
                .color(if enabled { t.brand } else { t.faint })
                .truncate(),
        )
        .fill(t.surface)
        .border(1.0, t.line);
    if enabled {
        base.hover(t.surface_2)
            .press(t.line)
            .press_scale(0.985)
            .on_press(on)
    } else {
        base.opacity(0.7)
    }
}

pub fn secondary<F>(t: &AppTheme, label: impl Into<String>, key: &str, enabled: bool, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    let label = label.into();
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .w_full()
        .h(46.0)
        .radius(14.0)
        .center()
        .fill(t.surface)
        .border(1.0, t.line_strong)
        .motion(motion::SNAPPY)
        .child(
            text(label)
                .font(LABEL)
                .color(if enabled { t.text } else { t.faint })
                .truncate(),
        );
    if enabled {
        base.hover(t.surface_2).press(t.line).on_press(on)
    } else {
        base.opacity(0.6)
    }
}

pub fn primary_tx<F>(t: &AppTheme, label: impl Into<String>, key: &str, enabled: bool, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    let label = label.into();
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .w_full()
        .h(50.0)
        .radius(15.0)
        .center()
        .motion(motion::SNAPPY)
        .child(
            text(label)
                .font(LABEL)
                .color(if enabled { t.on_brand } else { t.faint })
                .truncate(),
        );
    if enabled {
        base.fill(t.brand)
            .hover(lighten(t.brand, t.dark))
            .press_scale(0.985)
            .on_press(on)
    } else {
        base.fill(t.surface_2).border(1.0, t.line)
    }
}

pub fn danger<F>(t: &AppTheme, label: impl Into<String>, key: &str, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    let label = label.into();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .w_full()
        .h(46.0)
        .radius(14.0)
        .center()
        .fill(t.danger_soft)
        .hover(t.danger.alpha(0.2))
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(text(label).font(LABEL).color(t.danger).truncate())
}

pub fn danger_tx<F>(t: &AppTheme, label: impl Into<String>, key: &str, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    let label = label.into();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .w_full()
        .h(46.0)
        .radius(14.0)
        .center()
        .fill(t.danger_soft)
        .hover(t.danger.alpha(0.2))
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(text(label).font(LABEL).color(t.danger).truncate())
}
pub fn nav_row<F>(
    t: &AppTheme,
    key: &str,
    title: impl Into<String>,
    value: Option<String>,
    on: F,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    let title = title.into();
    let mut right = row().gap(metrics::GAP).center_y();
    if let Some(value) = value {
        right = right.child(
            text(value)
                .font(CAPTION)
                .color(t.muted)
                .max_w(150.0)
                .truncate(),
        );
    }
    right = right.child(icons::chevron(14.0, t.faint));
    row()
        .key(key)
        .role("button")
        .label(title.clone())
        .focusable(true)
        .w_full()
        .min_h(46.0)
        .gap(metrics::GAP)
        .center_y()
        .radius(10.0)
        .px(metrics::GAP)
        .hover(t.surface_2)
        .press(t.line)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(text(title).font(BODY).color(t.text).grow(1.0).truncate())
        .child(right)
}

pub fn pick_row(
    t: &AppTheme,
    key: &str,
    icon: El,
    title: &str,
    value: Option<String>,
    on: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    let mut value_row = row().gap(metrics::GAP).center_y();
    value_row = value_row.child(
        text(value.unwrap_or_else(|| crate::t!("common.not_chosen").to_string()))
            .font(CAPTION)
            .color(t.muted)
            .max_w(170.0)
            .truncate(),
    );
    value_row = value_row.child(icons::chevron(14.0, t.faint));
    row()
        .key(key)
        .role("button")
        .label(title.to_string())
        .focusable(true)
        .w_full()
        .min_h(52.0)
        .gap(metrics::GAP)
        .center_y()
        .radius(12.0)
        .child(
            el().size(36.0, 36.0)
                .radius(11.0)
                .center()
                .fill(t.surface_2)
                .child(icon),
        )
        .child(
            text(title.to_string())
                .font(BODY)
                .color(t.text)
                .grow(1.0)
                .truncate(),
        )
        .child(value_row)
        .hover(t.surface_2)
        .motion(motion::SNAPPY)
        .on_press(on)
}

/// One row of a choice sheet. The current option is branded and carries a check; the
/// caller passes the press handler because most choices need a `Tx` to repaint.
pub fn option_row<F>(t: &AppTheme, key: &str, label: impl Into<String>, selected: bool, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    let label = label.into();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .w_full()
        .min_h(44.0)
        .gap(metrics::GAP)
        .center_y()
        .radius(12.0)
        .px(metrics::GAP)
        .fill(if selected { t.brand_soft } else { t.surface_2 })
        .border(
            1.0,
            if selected {
                t.brand.alpha(0.35)
            } else {
                t.line
            },
        )
        .hover(lighten(
            if selected { t.brand_soft } else { t.surface_2 },
            t.dark,
        ))
        .press(t.line)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(
            text(label)
                .font(BODY)
                .color(if selected { t.brand } else { t.text })
                .grow(1.0),
        )
        .child(if selected {
            icons::check(16.0, t.brand)
        } else {
            el().size(16.0, 16.0).a11y_hidden()
        })
}

/// A compact warning banner built on the kit's Callout, reskinned to the app's caption and
/// 12 pt insets.
pub fn notice(t: &AppTheme, k: &Kit, message: impl Into<String>) -> El {
    let mut kit = callout_kit(t, k);
    kit.c.warning.bg = t.warn_soft;
    Callout::new()
        .variant(CalloutVariant::Warning)
        .hide_icon()
        .description(message)
        .description_font(CAPTION)
        .description_color(t.text)
        .wrap_anywhere()
        .build(&kit)
}

/// The error form of the same banner.
pub fn error_notice(t: &AppTheme, k: &Kit, message: impl Into<String>) -> El {
    let mut kit = callout_kit(t, k);
    kit.c.danger.bg = t.danger_soft;
    Callout::new()
        .variant(CalloutVariant::Danger)
        .hide_icon()
        .description(message)
        .description_font(CAPTION)
        .description_color(t.danger)
        .wrap_anywhere()
        .build(&kit)
}

/// Callout metrics for the compact in-page notices: one 12 pt inset and no border or icon gap.
fn callout_kit(t: &AppTheme, k: &Kit) -> Kit {
    let mut kit = k.clone();
    kit.c.warning.bg = t.warn_soft;
    kit.c.danger.bg = t.danger_soft;
    kit.metrics.callout = Some(CalloutMetrics {
        padding_x: metrics::GAP,
        padding_y: metrics::GAP,
        gap: 0.0,
        radius: 12.0,
        border_width: 0.0,
        neutral_fill: None,
        neutral_border: None,
    });
    kit
}

pub fn empty(t: &AppTheme, glyph: El, title: impl Into<String>, message: impl Into<String>) -> El {
    col()
        .w_full()
        .gap(metrics::GAP)
        .padding(metrics::GAP)
        .items_center()
        .child(
            el().size(64.0, 64.0)
                .radius(32.0)
                .center()
                .fill(t.surface_2)
                .child(glyph),
        )
        .child(
            text(title.into())
                .font(HEADING)
                .color(t.text)
                .align(Align::Center),
        )
        .child(
            text(message.into())
                .font(BODY)
                .color(t.muted)
                .w_full()
                .wrap()
                .align(Align::Center),
        )
}

pub fn toast(t: &AppTheme, message: &str) -> El {
    row()
        .key("toast")
        .role("status")
        .label(message.to_string())
        .h(40.0)
        .max_w(340.0)
        .px(metrics::GAP)
        .radius(20.0)
        .center()
        .fill(if t.dark { t.surface_2 } else { t.surface })
        .border(1.0, t.line_strong)
        .shadow(6.0, 18.0, t.shadow)
        .child(
            text(message.to_string())
                .font(CAPTION)
                .color(t.text)
                .truncate(),
        )
}

/// A centred confirmation or choice sheet. The card keeps the app's own chrome; the kit's
/// `Dialog` owns the modal layer around it: scrim and outside-click dismissal, focus trap,
/// Escape, and accessible dialog naming.
pub fn sheet(
    k: &Kit,
    t: &AppTheme,
    layer: &mut Vec<El>,
    title: impl Into<String>,
    message: impl Into<String>,
    actions: Vec<El>,
    on_dismiss: impl Fn(&mut State) + Clone + 'static,
) {
    let title = title.into();
    let message = message.into();
    let panel = col()
        .key("sheet/panel")
        .w_full()
        .gap(metrics::GAP)
        .padding(metrics::GAP)
        .radius(24.0)
        .fill(t.surface)
        .border(1.0, t.line)
        .shadow(-8.0, 40.0, t.shadow)
        .on_press(|_: &mut State| {})
        .child(
            text(title.clone())
                .font(HEADING)
                .color(t.text)
                .w_full()
                .wrap(),
        )
        .child(
            text(message.clone())
                .font(BODY)
                .color(t.muted)
                .w_full()
                .wrap(),
        )
        .children(actions);
    let mut kit = k.clone();
    kit.metrics.dialog = Some(DialogMetrics {
        radius: 0.0,
        padding: 0.0,
        title: None,
        fill: Some(Color::TRANSPARENT),
        border_width: 0.0,
        border_color: None,
        close_button_size: None,
    });
    kit.elevation.overlay.clear();
    kit.c.scrim = Color::BLACK.alpha(0.48);
    Dialog::new("sheet", title.clone())
        .open(true)
        .content_key("sheet")
        .header(false)
        .close_button(false)
        .body_padded(false)
        .width(330.0)
        .fit()
        .click_outside(true)
        .description(message)
        .child(panel)
        .on_close(move |s: &mut State| on_dismiss(s))
        .build(&kit, layer);
}

pub fn lighten(color: Color, dark: bool) -> Color {
    if dark {
        color.mix(Color::WHITE, 0.06)
    } else {
        color.mix(Color::BLACK, 0.04)
    }
}

/// The two gradient stops of a generated cover tile. A small curated set instead of a raw
/// hue: every cover reads as a deliberate piece of artwork rather than muddy HSL.
pub fn cover_colors(song: &Song, dark: bool) -> (Color, Color) {
    const COVERS: [(u32, u32); 8] = [
        (0x4BD68C, 0x0C8358),
        (0x2DD4BF, 0x115E59),
        (0x84CC16, 0x3F6212),
        (0x34D399, 0x065F46),
        (0x22D3EE, 0x155E75),
        (0xA3E635, 0x4D7C0F),
        (0x14B8A6, 0x134E4A),
        (0x65A30D, 0x365314),
    ];
    let pair = COVERS[(hue_of(&song.id) as usize) % COVERS.len()];
    let mut c1 = rgb(pair.0);
    let mut c2 = rgb(pair.1);
    if !dark {
        c1 = c1.mix(Color::WHITE, 0.18);
        c2 = c2.mix(Color::WHITE, 0.10);
    }
    (c1, c2)
}

/// The first letter of a song's title, used as the mark on a generated cover.
pub fn cover_initial(song: &Song) -> String {
    song.title
        .chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "♪".into())
}

/// A generated gradient cover tile with the song's initial. A row draws this until the
/// song's own cover has decoded, and a song whose cover is not on this device keeps it.
pub fn cover_tile(song: &Song, size: f32, t: &AppTheme) -> El {
    let (c1, c2) = cover_colors(song, t.dark);
    let initial = cover_initial(song);
    canvas_with(move |_, _| {
        Shape::new().rounded_rect_gradient(
            [0.0, 0.0, size, size],
            size * 0.22,
            ShapeGradient::vertical(c1, c2),
        )
    })
    .size(size, size)
    .center()
    .clip_rounded(size * 0.22)
    .child(
        text(initial)
            .font(TextStyle::new(size * 0.34, 700.0))
            .color(if t.dark {
                Color::WHITE.alpha(0.92)
            } else {
                Color::BLACK.alpha(0.62)
            }),
    )
}

fn rgb(v: u32) -> Color {
    Color {
        r: ((v >> 16) & 0xff) as f32 / 255.0,
        g: ((v >> 8) & 0xff) as f32 / 255.0,
        b: (v & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

/// The song's own cover, or the generated tile when this device does not have it. The tile
/// also stays underneath a cover that is still decoding, so the cell reads as artwork from
/// the first frame instead of as an empty square.
pub fn cover_image(song: &Song, image: Option<&rune::Image>, size: f32, t: &AppTheme) -> El {
    let Some(image) = image else {
        return cover_tile(song, size, t);
    };
    el().w(size)
        .h(size)
        .radius(size * 0.22)
        .clip_rounded(size * 0.22)
        .fill(t.surface_2)
        .role("img")
        .label(crate::tf!("common.cover_of", &[("title", &song.title)]))
        .child(cover_tile(song, size, t))
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .pixels_fit(image.pixels(), SurfaceFit::Fill),
        )
}
