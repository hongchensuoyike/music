//! Hand-authored glyphs for the whole interface. There is no icon library in the app, so
//! every shape below is drawn here on a 24 pt grid, stroked with round caps and joins, and
//! tinted at the call site. Icon-only controls carry an accessible label where they are used.
#![allow(dead_code)]

use rune::{el, icon, text, Color, El, Icon, TextStyle};

fn glyph(source: &'static Icon, size: f32, color: Color) -> El {
    icon(source, size).color(color).a11y_hidden()
}

pub fn back(size: f32, c: Color) -> El {
    glyph(&BACK, size, c)
}

pub fn chevron(size: f32, c: Color) -> El {
    glyph(&CHEVRON, size, c)
}

pub fn plus(size: f32, c: Color) -> El {
    glyph(&PLUS, size, c)
}

pub fn minus(size: f32, c: Color) -> El {
    glyph(&MINUS, size, c)
}

pub fn search(size: f32, c: Color) -> El {
    glyph(&SEARCH, size, c)
}

pub fn music(size: f32, c: Color) -> El {
    glyph(&MUSIC, size, c)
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

/// The settings tab wears a tile of its own: the same rounded badge, size and mark weight as
/// `app_icon`, with two slider tracks and their knobs instead of the sound wave. The nav's two
/// tabs then read as one pair of equally heavy tiles, rather than a filled badge beside a thin
/// stroke glyph. `badge`/`mark` let the caller dim it when the tab is inactive.
pub fn settings(size: f32, badge: Color, mark: Color) -> El {
    let s = size / 1024.0;
    let mut root = el().size(size, size).child(
        el().absolute(40.0 * s, 40.0 * s)
            .size(944.0 * s, 944.0 * s)
            .radius(228.0 * s)
            .fill(badge),
    );
    // Two tracks across the badge, each knob sitting on its track at the app icon's inner-bar
    // rhythm. Every length is on the icon's own 1024 grid, so the tile scales with `size`.
    for (track_y, knob_x) in [(318.0, 284.0), (622.0, 508.0)] {
        root = root
            .child(
                el().absolute(188.0 * s, track_y * s)
                    .size(648.0 * s, 84.0 * s)
                    .radius(42.0 * s)
                    .fill(mark),
            )
            .child(
                el().absolute(knob_x * s, (track_y - 74.0) * s)
                    .size(232.0 * s, 232.0 * s)
                    .radius(116.0 * s)
                    .fill(mark),
            );
    }
    root.a11y_hidden()
}

pub fn play(size: f32, c: Color) -> El {
    glyph(&PLAY, size, c)
}

pub fn pause(size: f32, c: Color) -> El {
    glyph(&PAUSE, size, c)
}

pub fn prev(size: f32, c: Color) -> El {
    glyph(&PREV, size, c)
}

pub fn next(size: f32, c: Color) -> El {
    glyph(&NEXT, size, c)
}

/// List repeat: both arrows of a loop, each with its own head.
pub fn repeat(size: f32, c: Color) -> El {
    glyph(&REPEAT, size, c)
}

/// Single-song repeat: the same loop with a numeral one inside it. The numeral is real text,
/// not a stroked path, so it stays legible at transport size.
pub fn repeat_one(size: f32, c: Color) -> El {
    el().size(size, size)
        .child(glyph(&REPEAT, size, c))
        .child(
            el().absolute(0.0, 0.0)
                .size(size, size)
                .center()
                .child(text("1").font(TextStyle::new(size * 0.36, 700.0)).color(c)),
        )
        .a11y_hidden()
}

/// A crescent moon for the sleep timer.
pub fn sleep(size: f32, c: Color) -> El {
    glyph(&SLEEP, size, c)
}

pub fn trash(size: f32, c: Color) -> El {
    glyph(&TRASH, size, c)
}

pub fn cloud(size: f32, c: Color) -> El {
    glyph(&CLOUD, size, c)
}

pub fn image(size: f32, c: Color) -> El {
    glyph(&IMAGE, size, c)
}

pub fn lyrics(size: f32, c: Color) -> El {
    glyph(&LYRICS, size, c)
}

pub fn x(size: f32, c: Color) -> El {
    glyph(&X, size, c)
}

pub fn check(size: f32, c: Color) -> El {
    glyph(&CHECK, size, c)
}

pub fn volume(size: f32, c: Color) -> El {
    glyph(&VOLUME, size, c)
}

pub fn mute(size: f32, c: Color) -> El {
    glyph(&MUTE, size, c)
}

pub fn refresh(size: f32, c: Color) -> El {
    glyph(&REFRESH, size, c)
}

pub fn upload(size: f32, c: Color) -> El {
    glyph(&UPLOAD, size, c)
}

pub fn folder(size: f32, c: Color) -> El {
    glyph(&FOLDER, size, c)
}

/// The edit control: a pencil over the corner of a line.
pub fn pencil(size: f32, c: Color) -> El {
    glyph(&PENCIL, size, c)
}

/// The way into reorder mode: the list's lines beside an up/down arrow.
pub fn sort(size: f32, c: Color) -> El {
    glyph(&SORT, size, c)
}

/// The grip a row shows while the list is in reorder mode.
pub fn grip(size: f32, c: Color) -> El {
    glyph(&GRIP, size, c)
}

/// The pin at a reorder row's end: lift this song to the top of the list.
pub fn pin(size: f32, c: Color) -> El {
    glyph(&PIN, size, c)
}

static PENCIL: Icon = Icon {
    name: "music-pencil",
    view: 24.0,
    body: r#"<path d="M5 19l.6-3.5L15.9 5.2a2.1 2.1 0 0 1 3 0l.1.1a2.1 2.1 0 0 1 0 3L8.7 18.4 5 19Z" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static SORT: Icon = Icon {
    name: "music-sort",
    view: 24.0,
    body: r#"<path d="M3.6 7.2h8.8M3.6 12h8.8M3.6 16.8h8.8" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/><path d="M17.6 4.6v14.8M14.8 7.4l2.8-2.8 2.8 2.8M14.8 16.6l2.8 2.8 2.8-2.8" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static PIN: Icon = Icon {
    name: "music-pin",
    view: 24.0,
    body: r#"<path d="M9.2 3.8h5.6M10.6 3.8v4.5l-2.2 2.4v1.6h7.2v-1.6l-2.2-2.4V3.8M12 12.3v7.4" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static GRIP: Icon = Icon {
    name: "music-grip",
    view: 24.0,
    body: r#"<circle cx="9.2" cy="6.8" r="1.7" fill="currentColor"/><circle cx="14.8" cy="6.8" r="1.7" fill="currentColor"/><circle cx="9.2" cy="12" r="1.7" fill="currentColor"/><circle cx="14.8" cy="12" r="1.7" fill="currentColor"/><circle cx="9.2" cy="17.2" r="1.7" fill="currentColor"/><circle cx="14.8" cy="17.2" r="1.7" fill="currentColor"/>"#,
};

static BACK: Icon = Icon {
    name: "music-back",
    view: 24.0,
    body: r#"<path d="M14.6 5.4 8 12l6.6 6.6" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static CHEVRON: Icon = Icon {
    name: "music-chevron",
    view: 24.0,
    body: r#"<path d="M9.6 5.8 15.8 12l-6.2 6.2" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static PLUS: Icon = Icon {
    name: "music-plus",
    view: 24.0,
    body: r#"<path d="M12 5.4v13.2M5.4 12h13.2" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>"#,
};

static MINUS: Icon = Icon {
    name: "music-minus",
    view: 24.0,
    body: r#"<path d="M5.4 12h13.2" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>"#,
};

static SEARCH: Icon = Icon {
    name: "music-search",
    view: 24.0,
    body: r#"<circle cx="10.6" cy="10.6" r="6.3" fill="none" stroke="currentColor" stroke-width="2"/><path d="M15.3 15.3 20.4 20.4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#,
};

static MUSIC: Icon = Icon {
    name: "music-note",
    view: 24.0,
    body: r#"<path d="M9.4 17.4V6.2l9.2-1.8v11" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><circle cx="6.8" cy="18" r="2.8" fill="currentColor"/><circle cx="16" cy="16.4" r="2.8" fill="currentColor"/>"#,
};

static PLAY: Icon = Icon {
    name: "music-play",
    view: 24.0,
    body: r#"<path d="M8.6 5.7 18.4 12 8.6 18.3Z" fill="currentColor" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/>"#,
};

static PAUSE: Icon = Icon {
    name: "music-pause",
    view: 24.0,
    body: r#"<rect x="6.7" y="5.2" width="3.6" height="13.6" rx="1.8" fill="currentColor"/><rect x="13.7" y="5.2" width="3.6" height="13.6" rx="1.8" fill="currentColor"/>"#,
};

static PREV: Icon = Icon {
    name: "music-prev",
    view: 24.0,
    body: r#"<path d="M6.4 5.6v12.8" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/><path d="M18.4 6 18.4 18 9.4 12Z" fill="currentColor" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

static NEXT: Icon = Icon {
    name: "music-next",
    view: 24.0,
    body: r#"<path d="M17.6 5.6v12.8" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/><path d="M5.6 6 5.6 18 14.6 12Z" fill="currentColor" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

static REPEAT: Icon = Icon {
    name: "music-repeat",
    view: 24.0,
    body: r#"<path d="M16.5 3.6 20 7.1l-3.5 3.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M20 7.1H8.3A4.3 4.3 0 0 0 4 11.4v1.1" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/><path d="M7.5 20.4 4 16.9l3.5-3.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M4 16.9h11.7a4.3 4.3 0 0 0 4.3-4.3v-1.1" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#,
};

static SLEEP: Icon = Icon {
    name: "music-sleep",
    view: 24.0,
    body: r#"<path d="M20.4 14.8A8.7 8.7 0 0 1 9.2 3.6 8.7 8.7 0 1 0 20.4 14.8Z" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round"/>"#,
};

static TRASH: Icon = Icon {
    name: "music-trash",
    view: 24.0,
    body: r#"<path d="M4.4 7h15.2" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/><path d="M9.4 7V5.5a1.6 1.6 0 0 1 1.6-1.6h2a1.6 1.6 0 0 1 1.6 1.6V7" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/><path d="M6.4 7.4 7.3 18a2 2 0 0 0 2 1.8h5.4a2 2 0 0 0 2-1.8l.9-10.6" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round"/><path d="M10.4 11v5.2M13.6 11v5.2" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/>"#,
};

static CLOUD: Icon = Icon {
    name: "music-cloud",
    view: 24.0,
    body: r#"<path d="M17.8 19H7.2A4.2 4.2 0 0 1 6 10.8a5.7 5.7 0 0 1 11-1.2A4.7 4.7 0 0 1 17.8 19Z" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static IMAGE: Icon = Icon {
    name: "music-image",
    view: 24.0,
    body: r#"<rect x="4" y="4.6" width="16" height="14.8" rx="2.6" fill="none" stroke="currentColor" stroke-width="1.9"/><circle cx="9.1" cy="9.6" r="1.6" fill="currentColor"/><path d="M4.6 16.9 9.3 12.3l3.2 3 2.6-2.4 3.8 3.6" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static LYRICS: Icon = Icon {
    name: "music-lyrics",
    view: 24.0,
    body: r#"<path d="M5 7h14M5 12h10.5M5 17h7" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/>"#,
};

static X: Icon = Icon {
    name: "music-x",
    view: 24.0,
    body: r#"<path d="M6.4 6.4 17.6 17.6M17.6 6.4 6.4 17.6" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>"#,
};

static CHECK: Icon = Icon {
    name: "music-check",
    view: 24.0,
    body: r#"<path d="M4.9 12.6 9.5 17.1 19.1 6.9" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static VOLUME: Icon = Icon {
    name: "music-volume",
    view: 24.0,
    body: r#"<path d="M3.8 9.3h3.4L12 5.5v13L7.2 14.7H3.8Z" fill="currentColor" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round"/><path d="M15.2 9.2a4.1 4.1 0 0 1 0 5.6" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/><path d="M18.3 6.4a8.2 8.2 0 0 1 0 11.2" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#,
};

static MUTE: Icon = Icon {
    name: "music-mute",
    view: 24.0,
    body: r#"<path d="M3.6 9.3h3.4L11.8 5.5v13L7 14.7H3.6Z" fill="currentColor" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round"/><path d="M15.4 9.8 20.2 14.6M20.2 9.8 15.4 14.6" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#,
};

static REFRESH: Icon = Icon {
    name: "music-refresh",
    view: 24.0,
    body: r#"<path d="M22.2 4.2v6h-6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M20 15.2a9 9 0 1 1-2.1-9.4l4.3 4.4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static UPLOAD: Icon = Icon {
    name: "music-upload",
    view: 24.0,
    body: r#"<path d="M12 16.4V4.7M7.2 9.5 12 4.7l4.8 4.8" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/><path d="M4.8 15v3.4a1.7 1.7 0 0 0 1.7 1.7h11a1.7 1.7 0 0 0 1.7-1.7V15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#,
};

static FOLDER: Icon = Icon {
    name: "music-folder",
    view: 24.0,
    body: r#"<path d="M3.8 7.2a1.9 1.9 0 0 1 1.9-1.9h3.9l2.1 2.4h7.6a1.9 1.9 0 0 1 1.9 1.9v8.2a1.9 1.9 0 0 1-1.9 1.9H5.7a1.9 1.9 0 0 1-1.9-1.9Z" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round"/>"#,
};
