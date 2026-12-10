//! Hand-drawn vector glyphs. Icon-only controls carry an accessible label at the call site.
#![allow(dead_code)]

use rune::{canvas_with, el, Color, El, Shape};

fn paint(points: Vec<[f32; 2]>, size: f32, color: Color) -> El {
    canvas_with(move |_, _| Shape::new().fill(points.clone(), color))
        .size(size, size)
        .a11y_hidden()
}

fn stroke(points: Vec<[f32; 2]>, size: f32, width: f32, color: Color) -> El {
    canvas_with(move |_, _| {
        Shape::new().stroke_with(points.clone(), false, width, rune::LineCap::Round, color)
    })
    .size(size, size)
    .a11y_hidden()
}

fn stack(parts: Vec<El>, size: f32) -> El {
    let mut root = el().size(size, size);
    for part in parts {
        root = root.child(part.absolute(0.0, 0.0));
    }
    root.a11y_hidden()
}

pub fn circle_points(cx: f32, cy: f32, r: f32, steps: usize) -> Vec<[f32; 2]> {
    (0..=steps)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / steps as f32;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

fn triangle(x: f32, y: f32, w: f32, h: f32, dir: f32) -> Vec<[f32; 2]> {
    vec![[x, y], [x, y + h], [x + w * dir, y + h * 0.5]]
}

pub fn back(size: f32, c: Color) -> El {
    stroke(
        vec![
            [size * 0.62, size * 0.2],
            [size * 0.3, size * 0.5],
            [size * 0.62, size * 0.8],
        ],
        size,
        2.0,
        c,
    )
}

pub fn chevron(size: f32, c: Color) -> El {
    stroke(
        vec![
            [size * 0.35, size * 0.25],
            [size * 0.65, size * 0.5],
            [size * 0.35, size * 0.75],
        ],
        size,
        1.8,
        c,
    )
}

pub fn plus(size: f32, c: Color) -> El {
    stack(
        vec![
            stroke(
                vec![[size * 0.5, size * 0.18], [size * 0.5, size * 0.82]],
                size,
                2.0,
                c,
            ),
            stroke(
                vec![[size * 0.18, size * 0.5], [size * 0.82, size * 0.5]],
                size,
                2.0,
                c,
            ),
        ],
        size,
    )
}

pub fn search(size: f32, c: Color) -> El {
    stack(
        vec![
            stroke(
                circle_points(size * 0.45, size * 0.45, size * 0.27, 24),
                size,
                1.9,
                c,
            ),
            stroke(
                vec![[size * 0.65, size * 0.65], [size * 0.86, size * 0.86]],
                size,
                1.9,
                c,
            ),
        ],
        size,
    )
}

pub fn music(size: f32, c: Color) -> El {
    stack(
        vec![
            stroke(
                vec![[size * 0.62, size * 0.2], [size * 0.62, size * 0.72]],
                size,
                1.8,
                c,
            ),
            stroke(
                vec![
                    [size * 0.62, size * 0.2],
                    [size * 0.82, size * 0.15],
                    [size * 0.82, size * 0.56],
                ],
                size,
                1.8,
                c,
            ),
            paint(
                circle_points(size * 0.47, size * 0.76, size * 0.14, 18),
                size,
                c,
            ),
            paint(
                circle_points(size * 0.67, size * 0.62, size * 0.14, 18),
                size,
                c,
            ),
        ],
        size,
    )
}

/// The app icon as a tab glyph: the rounded green badge and five-bar sound wave from
/// `assets/app-icon.svg`, redrawn with flat fills so it stays crisp at tab size and 2× snapshots.
/// `badge`/`mark` let the caller dim it when the tab is inactive.
pub fn app_icon(size: f32, badge: Color, mark: Color) -> El {
    let s = size / 1024.0;
    let mut root = el().size(size, size).child(
        el().absolute(40.0 * s, 40.0 * s)
            .size(944.0 * s, 944.0 * s)
            .radius(228.0 * s)
            .fill(badge),
    );
    for (x, y, h) in [
        (168.0, 392.0, 240.0),
        (316.0, 302.0, 420.0),
        (464.0, 212.0, 600.0),
        (612.0, 302.0, 420.0),
        (760.0, 392.0, 240.0),
    ] {
        root = root.child(
            el().absolute(x * s, y * s)
                .size(96.0 * s, h * s)
                .radius(48.0 * s)
                .fill(mark),
        );
    }
    root.a11y_hidden()
}

pub fn sliders(size: f32, c: Color) -> El {
    let rail = |y: f32, knob: f32| {
        vec![
            stroke(
                vec![[size * 0.14, size * y], [size * 0.86, size * y]],
                size,
                2.0,
                c,
            ),
            paint(
                circle_points(size * knob, size * y, size * 0.09, 16),
                size,
                c,
            ),
        ]
    };
    stack(
        [rail(0.24, 0.62), rail(0.5, 0.36), rail(0.76, 0.56)].concat(),
        size,
    )
}

pub fn play(size: f32, c: Color) -> El {
    paint(
        vec![
            [size * 0.32, size * 0.2],
            [size * 0.32, size * 0.8],
            [size * 0.8, size * 0.5],
        ],
        size,
        c,
    )
}

pub fn pause(size: f32, c: Color) -> El {
    stack(
        vec![
            el().absolute(size * 0.29, size * 0.2)
                .w(size * 0.15)
                .h(size * 0.6)
                .radius(2.0)
                .fill(c),
            el().absolute(size * 0.56, size * 0.2)
                .w(size * 0.15)
                .h(size * 0.6)
                .radius(2.0)
                .fill(c),
        ],
        size,
    )
}

pub fn prev(size: f32, c: Color) -> El {
    stack(
        vec![
            el().absolute(size * 0.24, size * 0.24)
                .w(size * 0.09)
                .h(size * 0.52)
                .radius(2.0)
                .fill(c),
            paint(
                vec![
                    [size * 0.76, size * 0.24],
                    [size * 0.76, size * 0.76],
                    [size * 0.35, size * 0.5],
                ],
                size,
                c,
            ),
        ],
        size,
    )
}

pub fn next(size: f32, c: Color) -> El {
    stack(
        vec![
            el().absolute(size * 0.67, size * 0.24)
                .w(size * 0.09)
                .h(size * 0.52)
                .radius(2.0)
                .fill(c),
            paint(
                vec![
                    [size * 0.24, size * 0.24],
                    [size * 0.24, size * 0.76],
                    [size * 0.65, size * 0.5],
                ],
                size,
                c,
            ),
        ],
        size,
    )
}

pub fn trash(size: f32, c: Color) -> El {
    stack(
        vec![
            stroke(
                vec![
                    [size * 0.22, size * 0.3],
                    [size * 0.78, size * 0.3],
                    [size * 0.7, size * 0.82],
                    [size * 0.3, size * 0.82],
                    [size * 0.22, size * 0.3],
                ],
                size,
                1.6,
                c,
            ),
            stroke(
                vec![[size * 0.4, size * 0.22], [size * 0.6, size * 0.22]],
                size,
                1.6,
                c,
            ),
        ],
        size,
    )
}

pub fn cloud(size: f32, c: Color) -> El {
    stroke(
        vec![
            [size * 0.25, size * 0.68],
            [size * 0.16, size * 0.68],
            [size * 0.16, size * 0.56],
            [size * 0.3, size * 0.54],
            [size * 0.36, size * 0.38],
            [size * 0.58, size * 0.34],
            [size * 0.7, size * 0.48],
            [size * 0.84, size * 0.5],
            [size * 0.84, size * 0.68],
            [size * 0.25, size * 0.68],
        ],
        size,
        1.6,
        c,
    )
}

pub fn image(size: f32, c: Color) -> El {
    stack(
        vec![
            stroke(
                vec![
                    [size * 0.16, size * 0.2],
                    [size * 0.84, size * 0.2],
                    [size * 0.84, size * 0.8],
                    [size * 0.16, size * 0.8],
                    [size * 0.16, size * 0.2],
                ],
                size,
                1.6,
                c,
            ),
            stroke(
                vec![
                    [size * 0.22, size * 0.72],
                    [size * 0.42, size * 0.5],
                    [size * 0.56, size * 0.64],
                    [size * 0.66, size * 0.54],
                    [size * 0.8, size * 0.72],
                ],
                size,
                1.6,
                c,
            ),
            paint(
                circle_points(size * 0.34, size * 0.34, size * 0.06, 12),
                size,
                c,
            ),
        ],
        size,
    )
}

pub fn lyrics(size: f32, c: Color) -> El {
    stroke(
        vec![
            [size * 0.2, size * 0.26],
            [size * 0.8, size * 0.26],
            [size * 0.8, size * 0.36],
            [size * 0.2, size * 0.36],
            [size * 0.2, size * 0.26],
            [size * 0.2, size * 0.62],
            [size * 0.62, size * 0.62],
        ],
        size,
        1.6,
        c,
    )
}

pub fn x(size: f32, c: Color) -> El {
    stack(
        vec![
            stroke(
                vec![[size * 0.28, size * 0.28], [size * 0.72, size * 0.72]],
                size,
                2.0,
                c,
            ),
            stroke(
                vec![[size * 0.72, size * 0.28], [size * 0.28, size * 0.72]],
                size,
                2.0,
                c,
            ),
        ],
        size,
    )
}

pub fn check(size: f32, c: Color) -> El {
    stroke(
        vec![
            [size * 0.2, size * 0.52],
            [size * 0.44, size * 0.75],
            [size * 0.82, size * 0.26],
        ],
        size,
        2.2,
        c,
    )
}

pub fn volume(size: f32, c: Color) -> El {
    stack(
        vec![
            paint(
                vec![
                    [size * 0.18, size * 0.4],
                    [size * 0.34, size * 0.4],
                    [size * 0.52, size * 0.24],
                    [size * 0.52, size * 0.76],
                    [size * 0.34, size * 0.6],
                    [size * 0.18, size * 0.6],
                ],
                size,
                c,
            ),
            stroke(
                {
                    let mut points: Vec<[f32; 2]> = Vec::new();
                    for i in 0..=10 {
                        let a = -0.8 + 1.6 * i as f32 / 10.0;
                        points.push([
                            size * 0.62 + size * 0.2 * a.cos(),
                            size * 0.5 + size * 0.2 * a.sin(),
                        ]);
                    }
                    points
                },
                size,
                1.5,
                c,
            ),
        ],
        size,
    )
}

pub fn mute(size: f32, c: Color) -> El {
    stack(
        vec![
            paint(
                vec![
                    [size * 0.14, size * 0.4],
                    [size * 0.3, size * 0.4],
                    [size * 0.48, size * 0.24],
                    [size * 0.48, size * 0.76],
                    [size * 0.3, size * 0.6],
                    [size * 0.14, size * 0.6],
                ],
                size,
                c,
            ),
            x(size * 0.62, c).absolute(size * 0.3, 0.0),
        ],
        size,
    )
}

pub fn refresh(size: f32, c: Color) -> El {
    let arc: Vec<[f32; 2]> = (0..=24)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * 0.72 * i as f32 / 24.0;
            [
                size * 0.5 + size * 0.3 * a.cos(),
                size * 0.5 + size * 0.3 * a.sin(),
            ]
        })
        .collect();
    stack(
        vec![
            stroke(arc, size, 1.8, c),
            paint(
                vec![
                    [size * 0.7, size * 0.14],
                    [size * 0.9, size * 0.28],
                    [size * 0.7, size * 0.38],
                ],
                size,
                c,
            ),
        ],
        size,
    )
}

pub fn upload(size: f32, c: Color) -> El {
    stack(
        vec![
            stroke(
                vec![[size * 0.5, size * 0.76], [size * 0.5, size * 0.2]],
                size,
                2.0,
                c,
            ),
            stroke(
                vec![
                    [size * 0.3, size * 0.4],
                    [size * 0.5, size * 0.2],
                    [size * 0.7, size * 0.4],
                ],
                size,
                2.0,
                c,
            ),
            stroke(
                vec![
                    [size * 0.2, size * 0.76],
                    [size * 0.2, size * 0.86],
                    [size * 0.8, size * 0.86],
                    [size * 0.8, size * 0.76],
                ],
                size,
                1.8,
                c,
            ),
        ],
        size,
    )
}

pub fn folder(size: f32, c: Color) -> El {
    stroke(
        vec![
            [size * 0.16, size * 0.28],
            [size * 0.42, size * 0.28],
            [size * 0.5, size * 0.36],
            [size * 0.84, size * 0.36],
            [size * 0.84, size * 0.78],
            [size * 0.16, size * 0.78],
            [size * 0.16, size * 0.28],
        ],
        size,
        1.6,
        c,
    )
}
