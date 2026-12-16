use super::*;
use rune::{
    col, el, row, text, Drag, FillRule, LineCap, Phase, ScrollPos, ScrollSource, Shape, Tx,
};
use rune_kit::{Kit, Loader};

use crate::model::settings::RepeatMode;
use crate::model::{time_text, Screen, State, PHONE_H, PHONE_W, TITLEBAR_H};

/// The vinyl disc's largest diameter. It gives way on a short window: the record area is the
/// one grown block on the page, so everything under it keeps its place.
const RECORD_MAX: f32 = 268.0;
/// Where the tonearm is drawn: the bearing at the upper right, just outside the disc's rim,
/// the tube running down and in, and the head shell angling onto the cover's edge. The arm's
/// own direction is what the rest pose turns, so redrawing it here keeps the two poses a
/// cue's swing apart.
const ARM_PIVOT: [f32; 2] = [0.885, 0.115];
/// The joint between the tube and the head shell: a real shell is offset inward from the
/// tube, which is why the stylus sits square on the groove instead of trailing behind it.
const ARM_ELBOW: [f32; 2] = [0.779, 0.326];
/// The stylus on the record: just inside the label's edge, a hair in from the cover, so the
/// arm only ever moves the few degrees a cue arm really does.
const ARM_STYLUS: [f32; 2] = [0.732, 0.366];
/// The label's circle as a fraction of the disc's width: the innermost groove is its edge, so
/// a cover fills it exactly instead of floating as a stamp in the middle of the record.
pub(crate) const LABEL_DIAMETER: f32 = 0.59;
/// The fewest lyric rows the preview keeps while the disc still fits at its largest: a short
/// window shows a usable glimpse of the words instead of a single line.
const PREVIEW_MIN_ROWS: usize = 5;
/// One preview row: its text height and the column's tight gap under it.
const PREVIEW_ROW_H: f32 = 26.0;
const PREVIEW_ROW_GAP: f32 = metrics::n(1);
/// The disc's floor when the window is short: rows are given back before the disc drops below
/// this, and the disc then shrinks to the room left.
const RECORD_MIN_H: f32 = 160.0;
/// The smallest gap the page will draw between the three blocks before it starts giving rows
/// back and then shrinking the disc.
const PAGE_GAP_MIN: f32 = metrics::GAP;
/// What the status line needs when the song is downloading, decoding or unplayable.
const NOTICE_H: f32 = 30.0;

pub fn detail(s: &State, t: &AppTheme, k: &Kit, safe_bottom: f32) -> El {
    let Some(song) = s.current_song() else {
        return screen(
            s,
            "detail",
            Some(header_leading(
                s,
                t,
                crate::t!("detail.now_playing"),
                None,
                Some(back_button(t, |s| s.back())),
            )),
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
                s.ui.delete_confirm.as_deref().map_or(t.text, |_| t.danger),
            ),
            "song/delete",
            crate::t!("detail.delete"),
            move |s: &mut State| s.request_delete(&id),
        )
    };

    // One rhythm for the whole page: the gap above the disc, the gap between the disc and the
    // lyrics and the gap under the lyrics are the same number, solved from the window's height.
    // The disc is sized by that solve too, and the lyric run is as long as the gaps allow.
    let notice = playback_notice(s, t, k, song);
    let plan = page_plan(s, notice.is_some(), safe_bottom);
    let page = col()
        .key("song/page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(spacer(plan.gap))
        .child(record_area(s, t, song, plan.record))
        .child(match notice {
            // The status line lives inside the middle gap, so it never moves the rhythm.
            Some(notice) => col()
                .key("song/notice-slot")
                .w_full()
                .h(plan.gap)
                .justify_center()
                .child(notice)
                .into(),
            None => spacer(plan.gap),
        })
        .child(lyric_preview(s, t, plan.rows))
        .child(spacer(plan.gap));

    // A pull down folds the page into the list, a pull right leaves it the way its back
    // arrow does, and a pull left opens the full lyrics page the way the preview does. The
    // page's regions run these through the gesture arena, so a pull that starts with a little
    // sideways drift still answers in the direction it really travels; the progress bar sits
    // outside them and keeps its own scrub drag.
    let header = header_leading(
        s,
        t,
        song.title.clone(),
        Some(
            row()
                .gap(metrics::GAP)
                .center_y()
                .child(sleep_button(s, t))
                .child(edit_button(t))
                .child(trash),
        ),
        Some(back_button(t, |s| s.back())),
    );
    let header = page_swipes(header, true, song_swipe);
    let page = page_swipes(page, true, song_swipe);
    screen(
        s,
        "detail",
        Some(header),
        page,
        Some(controls(s, t, k, safe_bottom, |transport| {
            page_swipes(transport, true, song_swipe)
        })),
    )
}

/// The song page's three pulls: down folds it into the list, right leaves the way the back
/// arrow does, and left opens the full lyrics page the way the preview does.
fn song_swipe(s: &mut State, tx: &mut Tx, way: PageSwipe) {
    match way {
        PageSwipe::Right | PageSwipe::Down => {
            s.back();
            tx.instant();
        }
        PageSwipe::Left => s.open_lyrics(Screen::Song, tx),
    }
}

/// The header's pencil: opens the page that edits this song's text and cover.
fn edit_button(t: &AppTheme) -> El {
    icon_button_tx(
        t,
        icons::pencil(18.0, t.text),
        "song/edit",
        crate::t!("detail.edit"),
        |s: &mut State, tx: &mut rune::Tx| s.begin_edit(tx),
    )
}

/// The back arrow that leaves a playback page: the list is always underneath it.
pub(crate) fn back_button<F>(t: &AppTheme, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    icon_button(
        t,
        icons::back(18.0, t.text),
        "song/back",
        crate::t!("detail.collapse"),
        on,
    )
}

/// The header's sleep-timer control: a moon beside the remaining time once it is armed, and
/// a plain moon button before that. Tapping it opens the duration sheet.
fn sleep_button(s: &State, t: &AppTheme) -> El {
    let active = s.playback.sleep.active();
    let remaining = time_text(s.playback.sleep.remaining_ms);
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
        .on_press(|s: &mut State| s.playback.sleep_sheet_open = true)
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

/// The record player: a dark vinyl disc with the cover in its label area and a tonearm resting
/// on the groove while the song plays. The disc grows into whatever room the page leaves it.
/// The vinyl and its label turn together, so they share one layer and the tonearm lies over
/// them as a sibling.
fn record_area(s: &State, t: &AppTheme, song: &crate::model::song::Song, height: f32) -> El {
    let theme = *t;
    let disc = el()
        .key("song/record")
        .aspect_fit(1.0)
        .max_h(RECORD_MAX)
        .max_w(PHONE_W - 2.0 * metrics::PAD)
        // An unfilled disc: it only carries the circular shadow; the vinyl and label are
        // the turning layer inside.
        .radius(RECORD_MAX * 0.5)
        .shadow(10.0, 30.0, t.shadow)
        .center()
        .child(
            el().key("song/record/spin")
                .w_full()
                .h_full()
                .shape_with(move |[w, h], _| vinyl(w, h, theme))
                // Bound live: the model advances the angle while audio plays, and the disc
                // turns at display rate without rebuilding the page.
                .live_rotation(&s.playback.record_angle)
                .center()
                .child(record_cover(song, s.playback.cover_image.as_ref(), t)),
        )
        .child(
            el().key("song/record/arm")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .origin(ARM_PIVOT[0], ARM_PIVOT[1])
                // Bound live: the model carries the cue between its rest pose and the
                // groove on the app clock, at a lever's pace, without rebuilding the page.
                .live_rotation(&s.playback.cue_angle)
                .shape_with(move |[w, h], _| tonearm(w, h, theme)),
        );

    row()
        .key("song/record-area")
        .w_full()
        .h(height)
        .px(metrics::PAD)
        .center()
        .child(disc)
}

/// How far the stylus sits from the disc's centre, as a fraction of its width. The test that
/// the needle lands on the cover's edge reads this, so the numbers stay in one place.
pub(crate) fn stylus_radius() -> f32 {
    let dx = ARM_STYLUS[0] - 0.5;
    let dy = ARM_STYLUS[1] - 0.5;
    (dx * dx + dy * dy).sqrt()
}

/// The cover fills the disc's innermost circle like the label of a record: the square artwork
/// is clipped round at exactly that groove's diameter, so no corner of it floats outside the
/// circle. Without a cover the same circle carries a drawn label instead — the song's own
/// gradient, a lit surface and a cassette — so the empty case still reads as artwork rather
/// than a placeholder letter.
fn record_cover(song: &crate::model::song::Song, image: Option<&rune::Image>, t: &AppTheme) -> El {
    let label = crate::tf!("common.cover_of", &[("title", &song.title)]);
    match image {
        Some(image) => el()
            .key("song/record/cover")
            .w_frac(LABEL_DIAMETER)
            .h_frac(LABEL_DIAMETER)
            // A radius past half the edge clamps to it: the label is a circle, and the
            // square artwork behind it is scaled to the circle's diameter.
            .radius(999.0)
            .clip_rounded(999.0)
            .fill(t.surface_2)
            .role("img")
            .label(label)
            .child(
                el().w_full()
                    .h_full()
                    .pixels_fit(image.pixels(), SurfaceFit::Fill),
            ),
        None => {
            let (c1, c2) = cover_colors(song, t.dark);
            let ink = if t.dark {
                Color::WHITE.alpha(0.95)
            } else {
                Color::BLACK.alpha(0.62)
            };
            let ring = if t.dark { Color::WHITE } else { Color::BLACK };
            canvas_with(move |[w, h], _| label_background(w, h, c1, c2, ring))
                .key("song/record/cover")
                .w_frac(LABEL_DIAMETER)
                .h_frac(LABEL_DIAMETER)
                .radius(999.0)
                .clip_rounded(999.0)
                .center()
                .role("img")
                .label(label)
                .child(
                    canvas_with(move |_, _| cassette(ink))
                        .w_frac(0.72)
                        .h_frac(0.72),
                )
        }
    }
}

/// The default label's ground: the song's curated gradient, a diagonal light and two fine
/// grooves, all inside the tile's rounded square.
fn label_background(w: f32, h: f32, c1: Color, c2: Color, ring: Color) -> Shape {
    let size = w.min(h);
    let radius = size * 0.12;
    let rect = [0.0, 0.0, w, h];
    let mut shape = Shape::new()
        .rounded_rect_gradient(rect, radius, ShapeGradient::vertical(c1, c2))
        .rounded_rect_gradient(
            rect,
            radius,
            ShapeGradient::linear(
                [0.0, 0.0],
                [w, h],
                [
                    (0.0, Color::WHITE.alpha(0.10)),
                    (1.0, Color::WHITE.alpha(0.0)),
                ],
            ),
        );
    for at in [0.43, 0.35] {
        shape = shape.stroke(
            circle(w * 0.5, h * 0.5, size * at, 96),
            0.8,
            ring.alpha(0.09),
        );
    }
    shape
}

/// The mark on a default label, drawn on a 24 pt grid. One even-odd silhouette: the body is
/// solid, and the window, reels, hubs, tape slot and corner screws are punched out so the
/// label's gradient shows through them.
const CASSETTE: &str = "M4.6 6.2 H19.4 A2.4 2.4 0 0 1 21.8 8.6 V15.4 A2.4 2.4 0 0 1 19.4 17.8 H4.6 A2.4 2.4 0 0 1 2.2 15.4 V8.6 A2.4 2.4 0 0 1 4.6 6.2 Z M7.6 9.2 H16.4 A1.2 1.2 0 0 1 17.6 10.4 V13.3 A1.2 1.2 0 0 1 16.4 14.5 H7.6 A1.2 1.2 0 0 1 6.4 13.3 V10.4 A1.2 1.2 0 0 1 7.6 9.2 Z M9.8 10.4 A1.45 1.45 0 1 1 9.8 13.3 A1.45 1.45 0 1 1 9.8 10.4 Z M14.2 10.4 A1.45 1.45 0 1 1 14.2 13.3 A1.45 1.45 0 1 1 14.2 10.4 Z M9.8 11.35 A0.5 0.5 0 1 1 9.8 12.35 A0.5 0.5 0 1 1 9.8 11.35 Z M14.2 11.35 A0.5 0.5 0 1 1 14.2 12.35 A0.5 0.5 0 1 1 14.2 11.35 Z M8.9 15.9 H15.1 V16.4 H8.9 Z M4.5 15.76 A0.34 0.34 0 1 1 4.5 16.44 A0.34 0.34 0 1 1 4.5 15.76 Z M19.5 15.76 A0.34 0.34 0 1 1 19.5 16.44 A0.34 0.34 0 1 1 19.5 15.76 Z";

fn cassette(ink: Color) -> Shape {
    Shape::new()
        .view_box(24.0, 24.0)
        .fill_svg_with(CASSETTE, FillRule::EvenOdd, ink)
}

/// The vinyl itself: a radial-gradient disc, concentric grooves and a lit rim.
fn vinyl(w: f32, h: f32, t: AppTheme) -> Shape {
    let r = w.min(h) * 0.5;
    let (cx, cy) = (w * 0.5, h * 0.5);
    let mut shape = Shape::new().rounded_rect_gradient(
        [0.0, 0.0, w, h],
        r,
        ShapeGradient::radial(
            [cx, cy],
            r,
            [
                (0.0, t.vinyl_light),
                (0.42, t.vinyl),
                (0.86, t.vinyl_edge),
                (1.0, t.vinyl_edge),
            ],
        ),
    );
    // Grooves: rings just outside the label, spaced so they read at a glance. The first one
    // is the label's edge, which a cover or the drawn cassette fills exactly.
    const GROOVE_GAP: f32 = 0.045;
    for step in 0..7 {
        let radius = r * (LABEL_DIAMETER + step as f32 * GROOVE_GAP);
        shape = shape.stroke(circle(cx, cy, radius, 96), 1.0, t.vinyl_groove);
    }
    // The lit rim and a soft sheen on the upper left.
    shape = shape.stroke(circle(cx, cy, r - 0.8, 128), 1.6, t.metal.alpha(0.35));
    shape = shape.stroke(circle(cx, cy, r - 2.6, 128), 1.0, t.vinyl_groove);
    shape = shape.stroke(
        arc(cx, cy, r * 0.93, -2.55, -1.95, 40),
        r * 0.022,
        t.vinyl_groove,
    );
    shape = shape.stroke(
        arc(cx, cy, r * 0.7, -2.5, -2.0, 30),
        r * 0.014,
        t.vinyl_groove,
    );
    shape
}

/// A turntable tonearm: the chrome bearing with its counterweight behind it, the slim tube,
/// and the offset head shell carrying the cartridge, the finger lift and the stylus at its
/// tip. Everything is drawn on the playing pose; the rest pose is that whole arm turned a
/// cue's swing about the pivot.
fn tonearm(w: f32, h: f32, t: AppTheme) -> Shape {
    let f = w.min(h);
    let p = [w * ARM_PIVOT[0], h * ARM_PIVOT[1]];
    let e = [w * ARM_ELBOW[0], h * ARM_ELBOW[1]];
    let s = [w * ARM_STYLUS[0], h * ARM_STYLUS[1]];
    let add = |a: [f32; 2], b: [f32; 2]| [a[0] + b[0], a[1] + b[1]];
    let mul = |a: [f32; 2], k: f32| [a[0] * k, a[1] * k];
    let unit = |a: [f32; 2]| {
        let len = (a[0] * a[0] + a[1] * a[1]).sqrt().max(1e-6);
        [a[0] / len, a[1] / len]
    };
    let tube = unit([e[0] - p[0], e[1] - p[1]]);
    let shell = unit([s[0] - e[0], s[1] - e[1]]);
    // The tube's lit upper-left side and its shaded underside, which is what makes a round
    // bar read as chrome rather than as a flat stroke.
    let lit = [-tube[1], tube[0]];
    let shade = [tube[1], -tube[0]];
    let back = [-tube[0], -tube[1]];
    // A point on the head shell: `along` of its length from the joint, `off` to the lit side.
    let on_shell = |along: f32, off: f32| add(add(e, mul(shell, f * along)), mul(lit, f * off));

    // The counterweight: a dark machined cylinder on the tube's own axis behind the bearing,
    // with the slim stub that carries it. Seen from above a cylinder is a rectangle, and the
    // shading across its width is what rounds it.
    let on_weight = |along: f32, off: f32| add(add(p, mul(back, f * along)), mul(lit, f * off));

    let mut shape = Shape::new()
        .line(
            p,
            add(p, mul(back, f * 0.076)),
            f * 0.011,
            LineCap::Round,
            t.metal.alpha(0.85),
        )
        .fill_gradient(
            // A cylinder with its edges chamfered a hair, so the weight reads as machined
            // rather than as a box.
            vec![
                on_weight(0.074, 0.022),
                on_weight(0.110, 0.022),
                on_weight(0.116, 0.016),
                on_weight(0.116, -0.016),
                on_weight(0.110, -0.022),
                on_weight(0.074, -0.022),
                on_weight(0.068, -0.016),
                on_weight(0.068, 0.016),
            ],
            ShapeGradient::linear(
                on_weight(0.092, 0.030),
                on_weight(0.092, -0.030),
                [
                    (0.0, t.metal.alpha(0.85)),
                    (0.30, t.metal.alpha(0.42)),
                    (1.0, t.metal.alpha(0.20)),
                ],
            ),
        )
        // The lit rim, the shaded rim and the machined face at its outer end.
        .line(
            on_weight(0.068, 0.022),
            on_weight(0.116, 0.022),
            f * 0.004,
            LineCap::Round,
            t.metal_hi.alpha(0.5),
        )
        .line(
            on_weight(0.068, -0.022),
            on_weight(0.116, -0.022),
            f * 0.004,
            LineCap::Round,
            Color::BLACK.alpha(0.35),
        )
        .line(
            on_weight(0.106, 0.020),
            on_weight(0.106, -0.020),
            f * 0.003,
            LineCap::Round,
            t.metal_hi.alpha(0.30),
        )
        // The tube, and the thin lit edge that gives it a round face.
        .line(p, e, f * 0.014, LineCap::Round, t.metal)
        .line(
            add(p, mul(lit, f * 0.004)),
            add(e, mul(lit, f * 0.004)),
            f * 0.004,
            LineCap::Round,
            t.metal_hi,
        )
        .line(
            add(p, mul(shade, f * 0.004)),
            add(e, mul(shade, f * 0.004)),
            f * 0.004,
            LineCap::Round,
            Color::BLACK.alpha(0.22),
        )
        // The head shell: a narrow joint widening to a chrome face, so it reads as a shell
        // rather than as a knob on the end of the arm.
        .fill_gradient(
            vec![
                on_shell(0.0, 0.010),
                on_shell(0.0617, 0.020),
                on_shell(0.0617, -0.020),
                on_shell(0.0, -0.010),
            ],
            ShapeGradient::linear(
                on_shell(0.0, 0.026),
                on_shell(0.0617, -0.026),
                [
                    (0.0, t.metal_hi.alpha(0.72)),
                    (0.42, t.metal),
                    (1.0, t.metal.alpha(0.45)),
                ],
            ),
        )
        // The black cartridge showing along the shell's outer edge, and the stylus standing
        // just past the front corner, a hair off the shell so it reads as touching the record.
        .line(
            on_shell(0.026, -0.013),
            on_shell(0.058, -0.013),
            f * 0.013,
            LineCap::Round,
            t.vinyl_edge.alpha(0.85),
        )
        .line(
            on_shell(0.058, -0.003),
            s,
            f * 0.006,
            LineCap::Round,
            t.metal_hi,
        )
        // The finger lift, a small tab off the shell's outer front corner.
        .line(
            on_shell(0.047, 0.014),
            on_shell(0.060, 0.033),
            f * 0.007,
            LineCap::Round,
            t.metal,
        )
        // The bolt through the shell into the cartridge.
        .fill(
            circle(
                on_shell(0.010, 0.0)[0],
                on_shell(0.010, 0.0)[1],
                f * 0.005,
                16,
            ),
            t.metal_hi,
        );

    // The bearing: a soft plate over the vinyl, the polished housing standing on it and the
    // spindle pin at its centre.
    shape = shape
        .fill_gradient(
            circle(p[0], p[1], f * 0.052, 48),
            ShapeGradient::radial(
                p,
                f * 0.052,
                [
                    (0.0, t.metal.alpha(0.34)),
                    (0.7, t.metal.alpha(0.18)),
                    (1.0, t.metal.alpha(0.0)),
                ],
            ),
        )
        .fill_gradient(
            circle(p[0], p[1], f * 0.036, 40),
            ShapeGradient::vertical(t.metal_hi.alpha(0.7), t.metal),
        )
        .stroke(
            circle(p[0], p[1], f * 0.036, 40),
            1.0,
            t.vinyl_edge.alpha(0.45),
        )
        .fill_gradient(
            circle(p[0], p[1], f * 0.019, 32),
            ShapeGradient::vertical(t.metal, t.metal.alpha(0.5)),
        )
        .stroke(
            circle(p[0], p[1], f * 0.019, 32),
            1.0,
            t.vinyl_edge.alpha(0.3),
        )
        .fill(circle(p[0], p[1], f * 0.006, 16), t.metal_hi);
    shape
}

fn circle(cx: f32, cy: f32, r: f32, steps: usize) -> Vec<[f32; 2]> {
    (0..steps)
        .map(|i| {
            let a = i as f32 / steps as f32 * std::f32::consts::TAU;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32, steps: usize) -> Vec<[f32; 2]> {
    (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

/// What the page says between the disc and the lyrics while the song is not ready to play:
/// the download in flight, why playback failed, or that the audio still lives in the bucket.
/// The title and artist are in the header now, so nothing else is drawn here and an idle,
/// cached song leaves no gap at all.
fn playback_notice(
    s: &State,
    t: &AppTheme,
    k: &Kit,
    song: &crate::model::song::Song,
) -> Option<El> {
    let mut notice = row()
        .key("song/notice")
        .w_full()
        .justify_center()
        .gap(metrics::n(4))
        .center_y()
        .px(metrics::PAD);

    if s.playback.audio_loading && !song.cached_audio {
        // Only a song that is not on this device is downloading; a cached one just decodes,
        // which is quick enough that the page says nothing about it.
        notice = notice
            .key("song/caching")
            .child(Loader::new().size(14.0).color(t.brand).build(k))
            .child(text(crate::t!("detail.caching")).font(TIME).color(t.brand));
    } else if let Some(error) = &s.playback.audio_error {
        notice = notice.child(error_notice(t, error).key("song/audio-error"));
    } else if !song.cached_audio && s.playback.player.is_none() {
        notice = notice.child(icons::cloud(14.0, t.faint)).child(
            text(crate::t!("detail.cloud_hint"))
                .font(TIME)
                .color(t.faint)
                .truncate(),
        );
    } else {
        return None;
    }

    Some(notice)
}

/// The song page's vertical plan: one gap for the whole rhythm, the disc that fills what the
/// gaps leave, and the lyric run the rest of the page can hold.
pub(crate) struct PagePlan {
    pub rows: usize,
    pub gap: f32,
    pub record: f32,
}

/// The height of a run of lyric rows.
fn lines_h(rows: usize) -> f32 {
    rows as f32 * PREVIEW_ROW_H + rows.saturating_sub(1) as f32 * PREVIEW_ROW_GAP
}

/// Whether the page has something to say under the disc.
fn notice_shown(s: &State, song: &crate::model::song::Song) -> bool {
    s.playback.audio_error.is_some()
        || (!song.cached_audio && (s.playback.audio_loading || s.playback.player.is_none()))
}

/// Solve the page's rhythm from the window's height.
///
/// The page is the window minus the platform chrome, the user's top distance, the top bar and
/// the transport. What is left is three equal gaps, the disc and the lyric run. The run is the
/// longest that still leaves `RECORD_MIN_H` for the disc; the disc then grows into whatever the
/// gaps leave, up to `RECORD_MAX`; and when even one row and the smallest gaps cannot fit, the
/// disc goes to zero rather than pushing the transport off the page.
fn page_plan(s: &State, notice: bool, safe_bottom: f32) -> PagePlan {
    let window = if s.layout.window_h > 0.0 {
        s.layout.window_h
    } else {
        PHONE_H + TITLEBAR_H
    };
    let page = window - s.layout.chrome_h - s.top_pad() as f32 - HEADER_H - controls_h(safe_bottom);
    // Rows are read off the height, not capped: a tall desktop window shows as much of the song
    // as the disc leaves it. The run is the longest that still fits with the disc at `RECORD_MAX`
    // and the gaps at `PAGE_GAP_MIN`; twice that room, never fewer than `PREVIEW_MIN_ROWS`, and
    // never more than the disc giving way to `RECORD_MIN_H` would allow.
    let pitch = PREVIEW_ROW_H + PREVIEW_ROW_GAP;
    let rows_of = |room: f32| (((room + PREVIEW_ROW_GAP) / pitch).floor()).max(0.0) as usize;
    let with_full_disc = rows_of(page - RECORD_MAX - 3.0 * PAGE_GAP_MIN);
    let with_small_disc = rows_of(page - RECORD_MIN_H - 3.0 * PAGE_GAP_MIN).max(1);
    let rows = with_full_disc
        .max(PREVIEW_MIN_ROWS)
        .min(with_small_disc)
        .max(1);
    let lines = lines_h(rows);
    // The middle gap also holds the status line, so it is at least as tall as that line; the
    // disc gives up the difference, and all three gaps stay equal.
    let mut gap = ((page - lines - RECORD_MAX) / 3.0).max(PAGE_GAP_MIN);
    if notice {
        gap = gap.max(NOTICE_H);
    }
    let record = (page - lines - 3.0 * gap).clamp(0.0, RECORD_MAX);
    PagePlan { rows, gap, record }
}

/// The lyric rows the song page would draw in the window it has now. The root compares this on
/// every resize, so a shorter window re-plans its run instead of squeezing the disc away.
pub(crate) fn page_rows(s: &State, safe_bottom: f32) -> usize {
    match s.current_song() {
        Some(song) => page_plan(s, notice_shown(s, song), safe_bottom).rows,
        None => 0,
    }
}

/// An empty band of the page: one of the three gaps.
fn spacer(height: f32) -> El {
    el().w_full().h(height).a11y_hidden()
}

/// The lyric preview: the current line in the middle of a run as long as the page holds. The
/// whole block is the way into the lyrics page, where the full list scrolls and seeks. `rows`
/// comes from the page plan, so the block is exactly as tall as the rhythm expects.
fn lyric_preview(s: &State, t: &AppTheme, rows: usize) -> El {
    let mut lines: Vec<El> = Vec::new();
    if s.playback.lyrics.lines.is_empty() {
        lines.push(
            row()
                .w_full()
                .h(lines_h(rows))
                .gap(metrics::GAP)
                .center()
                .child(icons::lyrics(22.0, t.faint))
                .child(
                    text(crate::t!("detail.lyrics_empty_title"))
                        .font(BODY)
                        .color(t.muted),
                ),
        );
    } else {
        let total = s.playback.lyrics.lines.len();
        let current = s.playback.lyric_index.unwrap_or(0).min(total - 1);
        let start = current
            .saturating_sub(rows / 2)
            .min(total.saturating_sub(rows));
        for index in start..(start + rows).min(total) {
            let active = index == current;
            lines.push(
                row()
                    .key(format!("song/preview/{index}"))
                    .w_full()
                    .h(PREVIEW_ROW_H)
                    .center()
                    .child(
                        text(s.playback.lyrics.lines[index].text.clone())
                            .font(TextStyle::new(
                                if active { 16.5 } else { 14.5 },
                                if active { 600.0 } else { 450.0 },
                            ))
                            .color(if active { t.brand } else { t.muted })
                            .w_full()
                            .align(Align::Center)
                            .truncate(),
                    ),
            );
        }
    }

    // Bare lines, not a card: the 12 pt page inset on both sides is the only chrome, and the
    // page plan owns the air above and below, so the strip adds none of its own.
    col()
        .key("song/lyrics-preview")
        .role("button")
        .label(crate::t!("detail.lyrics_open"))
        .focusable(true)
        .gap(PREVIEW_ROW_GAP)
        .mx(metrics::PAD)
        .on_press(|s: &mut State, tx: &mut Tx| s.open_lyrics(Screen::Song, tx))
        .children(lines)
}

/// The full, scrolling lyrics. It keeps the viewport's key so seeking and the follow-hold
/// work exactly as they did when this list lived on the song page.
pub(crate) fn lyrics_block(s: &State, t: &AppTheme) -> El {
    let mut children: Vec<El> = Vec::new();
    if s.playback.lyrics.is_empty() {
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
        // No blank run above or below the rows: the follower places a whole run against the
        // viewport's edges, so the list starts on its first row and ends on its last.
        for (index, line) in s.playback.lyrics.lines.iter().enumerate() {
            let active = s.playback.lyric_index == Some(index);
            let mut row_line = row()
                .key(format!("song/lyric/{index}"))
                .w_full()
                .min_h(crate::model::LYRIC_ROW_H)
                .gap(0.0)
                .px(metrics::n(4))
                .py(metrics::n(2))
                .radius(10.0)
                .center_y();
            // The follower needs every row's real height, since a line long enough to wrap
            // takes two lines and moves where a run of whole rows ends.
            if let Some(rect) = s.playback.lyric_rects.get(index) {
                row_line = row_line.drawn_rect_into(rect);
            }
            if s.playback.lyrics.timed {
                // A timed line is a seek target: tapping it plays from its timestamp.
                row_line = row_line
                    .role("button")
                    .label(crate::tf!(
                        "detail.lyric_jump",
                        &[("time", &time_text(line.at_ms))]
                    ))
                    .hover(t.surface_2)
                    .press(t.line)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.seek_to_line(index, tx));
            }
            children.push(
                row_line.child(
                    text(line.text.clone())
                        .font(TextStyle::new(
                            if active { 18.0 } else { 15.5 },
                            if active { 620.0 } else { 450.0 },
                        ))
                        .color(if active {
                            t.brand
                        } else if s.playback.lyrics.timed {
                            t.muted
                        } else {
                            t.text
                        })
                        .w_full()
                        .wrap()
                        .opacity(if active || !s.playback.lyrics.timed {
                            1.0
                        } else {
                            0.72
                        }),
                ),
            );
        }
    }

    // A sheet too short for the page takes equal blank runs above and below, so it sits in
    // the middle of the viewport instead of against its top edge.
    let pad = || {
        (s.playback.lyric_pad > 0.0).then(|| el().w_full().h(s.playback.lyric_pad).a11y_hidden())
    };
    let scroll_y = s.playback.lyric_scroll_y.clone();
    let scroll_events = s.playback.lyric_scroll_events.clone();
    let viewport = s.playback.lyric_viewport.clone();
    let body = col()
        .key("song/lyrics-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(Default::default())
        .px(metrics::PAD)
        .on_scroll_offset(move |at: ScrollPos| {
            scroll_y.set(at.offset[1]);
            // Where the page ends is what the follower fits whole rows into, so the viewport
            // reports its height here: a window resize reaches the follower the same way.
            viewport.set(at.viewport[1]);
            // Programmatic centring must not start the hold: only the user's own wheel, pan
            // or fling does.
            if matches!(at.source, ScrollSource::Direct | ScrollSource::Momentum) {
                scroll_events.set(scroll_events.get() + 1.0);
            }
        })
        .child(
            col()
                .w_full()
                .children(pad())
                .child(col().w_full().gap(s.playback.lyric_gap).children(children))
                .children(pad()),
        );

    let mut area = col()
        .key("song/lyrics")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // A mouse has no touch pan: claim vertical drags that start on a lyric line and move
        // the viewport by hand. Touch keeps the viewport's own momentum pan.
        .claims_drag_axis(false)
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
            Phase::Down => d.data = s.playback.lyric_scroll_y.get(),
            Phase::Move => {
                // Renew the hold about twice a second rather than on every frame: the pill's
                // whole seconds are all the view reads, so the other frames are live-only.
                let renew = s.playback.playing
                    && s.playback.lyric_hold_until
                        < s.playback.clock + crate::model::LYRIC_HOLD_SECS - 0.5;
                if renew {
                    s.note_lyric_scroll();
                }
                tx.scroll_to_instant("song/lyrics-body", 0.0, d.data - d.dy);
                if !renew {
                    tx.live_only();
                }
            }
            Phase::Up => {}
        })
        .child(body);

    let remaining = s.lyric_hold_remaining();
    if remaining > 0 {
        area = area.child(
            // A transparent strip pinned over the bottom edge; inert so a press still reaches
            // the lyric lines under it.
            row()
                .key("song/lyrics-hold")
                .pin(Some(0.0), None, Some(0.0), Some(metrics::GAP))
                .h(24.0)
                .justify_center()
                .items_center()
                .inert()
                .child(
                    row()
                        .role("status")
                        .label(crate::tf!(
                            "detail.lyrics_return",
                            &[("seconds", &remaining.to_string())]
                        ))
                        .h(24.0)
                        .px(metrics::GAP)
                        .radius(12.0)
                        .gap(metrics::n(4))
                        .center_y()
                        .fill(t.surface_2)
                        .border(1.0, t.line)
                        .child(icons::lyrics(13.0, t.muted))
                        .child(
                            text(crate::tf!(
                                "detail.lyrics_return",
                                &[("seconds", &remaining.to_string())]
                            ))
                            .font(CAPTION)
                            .color(t.muted),
                        ),
                ),
        );
    }
    area
}

/// The two rows of the playback bar: the scrubber with its times, and the transport. Their
/// total is the bar's height, which the level popover reads so it floats clear of the
/// transport instead of over it.
const PROGRESS_H: f32 = 28.0;
const TRANSPORT_H: f32 = 58.0;
pub(crate) const CONTROLS_H: f32 =
    metrics::GAP + PROGRESS_H + metrics::GAP + TRANSPORT_H + metrics::GAP;

/// The playback bar's height when the window's bottom safe area is `safe_bottom`: the
/// surface still reaches the window's edge, with the controls carried clear of the home
/// indicator.
pub(crate) fn controls_h(safe_bottom: f32) -> f32 {
    CONTROLS_H + safe_bottom
}

pub(crate) fn controls<D>(
    s: &State,
    t: &AppTheme,
    k: &Kit,
    safe_bottom: f32,
    decorate_transport: D,
) -> El
where
    D: FnOnce(El) -> El,
{
    let duration = s.playback.duration_ms.max(1) as f32;
    let fraction = (s.playback.position_ms as f32 / duration).clamp(0.0, 1.0);
    let playing = s.playback.playing && s.playback.player.is_some();
    let loading = s.playback.audio_loading;

    let track = row()
        .key("song/progress")
        .w_full()
        .h(PROGRESS_H)
        .center_y()
        // A finger scrubs from where it lands; the fraction is the element's own width, so the
        // ends of the bar are really 0% and 100%.
        .touch_drags_at_once()
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| {
            if matches!(d.phase, Phase::Down | Phase::Move) && d.w > 0.0 {
                s.seek_fraction((d.x / d.w).clamp(0.0, 1.0), tx);
            }
        })
        .child(
            row().w_full().h(4.0).radius(2.0).fill(t.line_strong).child(
                row()
                    .h_full()
                    .radius(2.0)
                    .fill(t.brand)
                    .w_frac(fraction)
                    .child(
                        // Centred on the played end, half a thumb out at both extremes.
                        el().key("song/progress-thumb")
                            .absolute(-5.0, -3.0)
                            .size(10.0, 10.0)
                            .radius(5.0)
                            .fill(t.brand)
                            .border(2.0, t.surface),
                    ),
            ),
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

    let transport = row()
        .h(TRANSPORT_H)
        .w_full()
        .gap(metrics::GAP)
        .center_y()
        .child(volume_button(s, t))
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
        .child(repeat_button(s, t));
    col()
        .key("song/controls")
        .w_full()
        .gap(metrics::GAP)
        .px(metrics::PAD)
        .pt(metrics::GAP)
        .pb(metrics::GAP + safe_bottom)
        .fill(t.surface)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .child(
            row()
                .w_full()
                .gap(metrics::GAP)
                .center_y()
                .child(
                    text(time_text(s.playback.position_ms))
                        .font(TIME)
                        .color(t.muted)
                        .w(38.0),
                )
                .child(col().grow(1.0).min_w(0.0).child(track))
                .child(
                    text(time_text(s.playback.duration_ms))
                        .font(TIME)
                        .color(t.muted)
                        .w(38.0)
                        .align(rune::Align::End),
                ),
        )
        .child(decorate_transport(transport))
}

/// The speaker beside the transport: it opens the level popover, and its glyph says whether
/// the sound is muted. The transport keeps one row because the level lives over the page
/// instead of under it — the lyrics fit whole rows into the viewport, so a taller bar would
/// move every one of them.
fn volume_button(s: &State, t: &AppTheme) -> El {
    let muted = s.playback.player.as_ref().is_some_and(|p| p.muted());
    row()
        .key("song/volume")
        .role("button")
        .label(crate::t!("detail.volume"))
        .focusable(true)
        .size(40.0, 40.0)
        .radius(20.0)
        .center()
        .hover(t.surface_2)
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.playback.volume_popover = true;
            tx.instant();
        })
        .child(if muted {
            icons::mute(18.0, t.faint)
        } else {
            icons::volume(18.0, t.muted)
        })
}

/// The level popover, drawn over the page just above whatever holds the speaker: a mute
/// toggle, the level slider and its percentage. `bottom` is the gap from the window's bottom
/// to the card, so the song page's transport and the list's mini player each float it clear of
/// themselves. A press outside it closes it (so the speaker button closes it too), and so does
/// Escape. The level is `settings.volume`, so it holds across songs and relaunches; a drag sets
/// it frame by frame and writes the file once, when the finger lifts.
pub(crate) fn volume_popover(s: &State, t: &AppTheme, bottom: f32) -> El {
    let level = s.settings.volume.clamp(0.0, 1.0);
    let percent = (level * 100.0).round() as i32;
    col()
        .key("volume/layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .justify_end()
        .items_center()
        .px(metrics::PAD)
        .pb(bottom)
        .on_press(|s: &mut State| s.playback.volume_popover = false)
        .child(
            row()
                .key("volume/card")
                .w_full()
                .gap(metrics::GAP)
                .padding(metrics::CARD_PAD)
                .radius(metrics::CARD_RADIUS)
                .fill(t.surface)
                .border(1.0, t.line)
                .shadow(-6.0, 26.0, t.shadow)
                .center_y()
                // The card keeps its own presses: only what is outside it dismisses the layer.
                .on_press(|_: &mut State| {})
                .child(mute_button(s, t))
                .child(volume_slider(s, t))
                .child(
                    text(crate::tf!(
                        "detail.volume_percent",
                        &[("percent", &percent)]
                    ))
                    .key("volume/percent")
                    .font(TIME)
                    .color(t.muted)
                    .w(38.0)
                    .align(rune::Align::End),
                ),
        )
}

/// The mute toggle in the popover: the glyph says what this tap does to the sound.
fn mute_button(s: &State, t: &AppTheme) -> El {
    let muted = s.playback.player.as_ref().is_some_and(|p| p.muted());
    row()
        .key("volume/mute")
        .role("button")
        .label(if muted {
            crate::t!("detail.unmute")
        } else {
            crate::t!("detail.mute")
        })
        .focusable(true)
        .size(36.0, 36.0)
        .radius(18.0)
        .center()
        .fill(t.surface_2)
        .hover(t.line)
        .press(t.line_strong)
        .on_press(|s: &mut State, tx: &mut Tx| s.toggle_mute(tx))
        .child(if muted {
            icons::mute(18.0, t.faint)
        } else {
            icons::volume(18.0, t.brand)
        })
}

/// The level bar itself, the same bare track the scrubber uses. Muted, it goes faint instead
/// of pretending to be at zero: the level under the mute is still where the user left it.
fn volume_slider(s: &State, t: &AppTheme) -> El {
    let level = s.settings.volume.clamp(0.0, 1.0);
    let muted = s.playback.player.as_ref().is_some_and(|p| p.muted());
    let ink = if muted { t.faint } else { t.brand };
    row()
        .key("volume/slider")
        .role("slider")
        .label(crate::t!("detail.volume"))
        .range_value(f64::from(level), 0.0, 1.0)
        .h(36.0)
        .grow(1.0)
        .min_w(0.0)
        .center_y()
        // As with the scrubber, a press jumps to where it landed and then follows the finger.
        .touch_drags_at_once()
        .on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
            Phase::Down | Phase::Move if d.w > 0.0 => s.set_volume(d.x / d.w, tx),
            Phase::Up => s.commit_volume(),
            _ => {}
        })
        .child(
            row().w_full().h(4.0).radius(2.0).fill(t.line_strong).child(
                row().h_full().radius(2.0).fill(ink).w_frac(level).child(
                    el().key("volume/slider/thumb")
                        .absolute(-5.0, -3.0)
                        .size(10.0, 10.0)
                        .radius(5.0)
                        .fill(ink)
                        .border(2.0, t.surface),
                ),
            ),
        )
}
