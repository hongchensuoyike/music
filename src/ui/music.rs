use super::*;
use rune::{
    col, el, row, text, ArenaOutput, GesturePhase, GrowthSpec, PanRecognizer, RecognizerOutput,
    Spring, TextEdit, Transition, Tx,
};
use rune_kit::{
    watch_scroll_viewport, Kit, SortableItem, SortableKeyboardMode, SortableLabel, SortableList,
    SortableMove, TextInput,
};

use crate::model::{Screen, State};

/// The side of a control on the music bar. The search box matches the buttons beside it, so
/// the bar reads as one line of equal-height controls.
const BAR_BTN: f32 = 34.0;

/// A right-to-left pull across this far opens the search box: the bar itself is the target,
/// not the 34 pt button.
const SWIPE_LEFT_PT: f32 = 48.0;

/// How far the box travels as it slides out of the search button.
const SEARCH_SLIDE_PT: f32 = 96.0;

/// The bar's block: one 34 pt control row with the page's 12 pt rhythm above and below it.
/// The text under the bar starts right below the block, and the scroll observer shrinks it to
/// nothing while the reader moves on down the list.
pub const BAR_H: f32 = metrics::GAP + BAR_BTN + metrics::GAP;

/// The mini player's height. The volume card reads it to float above the bar instead of over
/// it, the same way the song page's transport reports its own height.
pub const MINI_H: f32 = 58.0;

/// The spring both collapsing bars travel on: the same settle spring the rest of the page uses
/// for a block closing its slot.
const CHROME_SPRING: Spring = rune::tok::motion::SETTLE;

/// The page's list. Reorder mode swaps the rows for a kit `SortableList` under the same key,
/// and the page body watches it as the drag's scroll viewport.
const LIST_KEY: &str = "music/list";

pub fn music(s: &State, t: &AppTheme, k: &Kit) -> El {
    let search = ui_icon(
        t,
        icons::search(16.5, if s.list.search_open { t.brand } else { t.text }),
        "music/search",
        crate::t!("music.search"),
        |s: &mut State, tx: &mut Tx| {
            // A query would filter the list the mode is reordering, so search leaves the
            // mode first; the order it saved stays.
            if s.list.reorder {
                s.toggle_reorder(tx);
            }
            s.list.search_open = !s.list.search_open;
            if s.list.search_open {
                s.list.music_chrome.show();
                tx.focus("music/search-input", true);
            } else {
                s.list.search = TextEdit::new("");
            }
        },
        s.list.search_open,
    );
    let add = ui_icon(
        t,
        icons::plus(16.5, t.text),
        "music/add",
        crate::t!("music.add"),
        |s: &mut State, _tx: &mut Tx| {
            s.drafts.add.reset();
            s.go(Screen::Add);
        },
        false,
    );
    // The way into reorder mode, and the way out of it: the button keeps its glyph and its
    // place in the bar, and the mode only lights it up. Tapping the lit button saves.
    let reorder = ui_icon(
        t,
        icons::sort(16.5, if s.list.reorder { t.brand } else { t.text }),
        "music/reorder",
        if s.list.reorder {
            crate::t!("music.reorder_done")
        } else {
            crate::t!("music.reorder")
        },
        |s: &mut State, tx: &mut Tx| s.toggle_reorder(tx),
        s.list.reorder,
    );

    // Opening the search box clears the bar for it: the add button hides and the box takes its
    // row, leaving only the box and the search button, which now closes it. A right-to-left
    // pull anywhere on the bar does the same, so the button never has to be hit exactly.
    let mut bar = row()
        .key("music/bar")
        .w_full()
        .h(BAR_BTN)
        .px(metrics::PAD)
        .gap(metrics::GAP)
        .items_center()
        // The box travels in from under the search button, so it must not paint past the bar
        // while it moves. Only the horizontal overflow is cut: the buttons' focus rings still
        // draw below the bar's bottom edge.
        .clip_x();
    if s.list.search_open {
        bar = bar.child(search_box(s, t, k)).child(search);
    } else {
        bar = bar.child(add).child(el().grow(1.0));
        // One song has no order to change, so the way in only appears once there are two.
        if s.list.songs.len() > 1 {
            bar = bar.child(reorder);
        }
        bar = bar.child(search);
    }

    // The bar's block is the 12 pt rhythm above the control row and the 12 pt rhythm below it,
    // so the list's first row starts right under the buttons instead of under a second gap.
    // The bar and its page-coloured block stay fixed at the top; only the mini player collapses.
    let header = col()
        .key("music/header")
        .w_full()
        .h(BAR_H)
        .fill(t.bg)
        .justify_end()
        .child(bar)
        // The bar's own 12 pt below the controls, inside the block so it leaves with them.
        .child(el().h(metrics::GAP).a11y_hidden());
    // The bar's right-to-left pull opens search through the gesture arena, and only while the
    // bar is in its ordinary state: an open search box keeps its own text selection, and
    // reorder mode leaves the bar's buttons alone.
    let header = if s.list.search_open || s.list.reorder {
        header
    } else {
        header
            .on_gesture_arena(
                |arena| {
                    arena.add(PanRecognizer::horizontal().with_slop(SWIPE_LEFT_PT));
                },
                |s: &mut State, out: ArenaOutput, tx: &mut Tx| {
                    if s.list.search_open || s.list.reorder {
                        return;
                    }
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
                    // The recognizer subtracted its slop from X on activation; add it back so the
                    // dominance check matches the pull the finger actually made.
                    let dx = total_dx.abs() + SWIPE_LEFT_PT;
                    if total_dx >= 0.0 || dx <= total_dy.abs() {
                        return;
                    }
                    open_search_from_swipe(s, tx);
                },
            )
            // The same right-to-left pull with two fingers on a trackpad: a horizontal wheel
            // gesture across the bar opens the box, while a vertical scroll declines.
            .on_wheel(|s: &mut State, ev: WheelEvent, tx: &mut Tx| {
                wheel_page_swipe(s, tx, ev, false, SWIPE_LEFT_PT, |s, tx, way| {
                    if way == PageSwipe::Left && !s.list.search_open && !s.list.reorder {
                        open_search_from_swipe(s, tx);
                    }
                })
            })
    };

    let mut blocks: Vec<El> = Vec::new();

    // Reorder mode owns the page: no connect or sync banner pushes the rows around while
    // their order is being changed.
    if s.list.reorder {
        // Nothing above the list.
    } else if !s.settings.is_configured() {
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
    } else if let Some(error) = &s.cloud.sync_message {
        blocks.push(
            // The notice fades and its slot closes on the kit's settle spring, so the rows
            // take the room back instead of jumping under it. A tap closes it at once.
            row()
                .key("music/sync-error")
                .role("button")
                .label(crate::t!("music.sync_dismiss"))
                .focusable(true)
                .on_press(|s: &mut State, tx: &mut Tx| s.dismiss_notice(tx))
                .motion(rune::tok::motion::SETTLE)
                .transition(Transition::opacity().hold_layout())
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

    let row_indices = std::rc::Rc::new(s.visible_row_indices());
    let row_h = s.settings.row_h as f32;
    let rows_version = list_version(s, &row_indices);
    if row_indices.is_empty() {
        blocks.push(if s.list.search.text.trim().is_empty() {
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
    } else if s.list.reorder {
        // Reorder mode: the kit's sortable list owns the rows, windowed to the mounted
        // viewport so a long library does not build every row. Its move (a pointer drop or a
        // keyboard lift) is the one place the order changes; the list keeps the page key so
        // the body below can watch it as the drag's scroll viewport.
        let ids = row_indices.clone();
        let items = row_indices.clone();
        let theme = *t;
        blocks.push(
            SortableList::<State>::new(LIST_KEY)
                .label(crate::t!("music.list_label"))
                .virtual_rows(
                    row_indices.len(),
                    row_h,
                    move |s: &State, index| {
                        let song_id = ids
                            .get(index)
                            .and_then(|&song| s.list.songs.get(song))
                            .map_or("", |song| song.id.as_str());
                        std::borrow::Cow::Owned(song_id.to_string())
                    },
                    move |s: &State, index| {
                        let Some(&song_index) = items.get(index) else {
                            return SortableItem::new(format!("missing-{index}"), "", el());
                        };
                        let Some(song) = s.list.songs.get(song_index) else {
                            return SortableItem::new(format!("missing-{index}"), "", el());
                        };
                        let line = s.lyric_hit_for(song_index).map(|hit| hit.text.as_str());
                        SortableItem::new(
                            song.id.clone(),
                            row_label(song, line),
                            song_row(s, &theme, song, line, false),
                        )
                    },
                )
                .virtual_rows_version(rows_version)
                .gap(metrics::n(4))
                .scroll_viewport_key("body")
                .keyboard_mode(SortableKeyboardMode::Standard)
                .state(&s.list.sortable, |s: &mut State| &mut s.list.sortable)
                .on_move_tx(|s: &mut State, mv: SortableMove, tx: &mut Tx| {
                    s.move_song(mv.from_index, mv.to_index, tx);
                })
                .labels(sort_labels)
                .build(k),
        );
    } else {
        // The mount is the moment another page hands the list back: the row playing now is
        // brought to the middle of the page before this frame draws, so the reader arrives on
        // the music instead of on wherever the viewport was left.
        //
        // The rows are a virtual window: only the rows in and around the viewport become
        // layout, text and scene nodes, so scrolling a large library costs the same few rows
        // as scrolling a shelf of three.
        // The plain wrapper stays the scroll body's direct child: a notice leaving above the
        // list shifts that child as its slot closes, and the virtual window rides along with it.
        let ids = row_indices.clone();
        let rows = row_indices.clone();
        let theme = *t;
        blocks.push(
            col().key(LIST_KEY).w_full().child(
                col()
                    .key("music/rows")
                    .w_full()
                    .gap(metrics::n(4))
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        row_indices.len(),
                        row_h,
                        move |s: &State, index| {
                            let song_id = ids
                                .get(index)
                                .and_then(|&song| s.list.songs.get(song))
                                .map_or("", |song| song.id.as_str());
                            format!("song/{song_id}").into()
                        },
                        move |s: &State, index| {
                            let Some(&song_index) = rows.get(index) else {
                                return el();
                            };
                            let Some(song) = s.list.songs.get(song_index) else {
                                return el();
                            };
                            let line = s.lyric_hit_for(song_index).map(|hit| hit.text.as_str());
                            song_row(s, &theme, song, line, true)
                        },
                    )
                    .virtual_rows_version(rows_version)
                    .on_mount(land_on_playing),
            ),
        );
    }

    // The mini player floats over the foot of the list instead of taking its own row: the
    // footer's height must not change while it tucks away, or the viewport would resize, the
    // scroll would clamp and the rows would jerk backwards at the list's end.
    let mini = s.current_song().filter(|_| s.playback.player.is_some());
    let mut footer = col().key("music/footer").w_full();
    if let Some(song) = mini {
        footer = footer.child(mini_player(s, t, song).absolute(0.0, -MINI_H));
    }
    footer = footer.child(nav(s, t));

    // The bar carries the page's top inset above it and its own block below the controls, so the
    // first row starts right below the bar and the body scrolls beneath the fixed header. The
    // mini player's height is the page's bottom padding, which keeps the last row clear of the
    // bar that floats over it.
    let mut page = body_insets(blocks, 0.0, if mini.is_some() { MINI_H } else { 0.0 });
    // Only the mini player travels with the list; the top bar stays fixed, and the page's own
    // modes (search, reorder) leave the mini player where it is.
    if !s.list.search_open && !s.list.reorder {
        let chrome = s.list.music_chrome.clone();
        page = page.on_scroll_offset(move |at| chrome.follow(at));
    }
    // The sortable list lives inside the page's own scroll viewport, so reorder mode hands
    // that viewport to the kit: the drag can then auto-scroll it at the edges and measure
    // the rows in the same frame they move.
    let page = if s.list.reorder {
        watch_scroll_viewport(page, LIST_KEY)
    } else {
        page
    };
    // With a song in hand either sideways pull across the list opens its page, the same trip
    // as the mini player's tap; with nothing loaded the pull is still swallowed so a sideways
    // drag never lands as a tap on the row under it. The bar keeps its own right-to-left
    // gesture, and reorder mode leaves every row's drag to the sortable list. The pull rides
    // the gesture arena instead of claiming the drag axis: a finger that starts a vertical
    // scroll slightly sideways keeps scrolling instead of being handed to a dead horizontal drag.
    let sideways = !s.list.reorder;
    let page = if sideways { list_swipe(page) } else { page };
    let footer = if sideways { list_swipe(footer) } else { footer };
    screen(s, "music", Some(header), page, Some(footer))
}

/// Lets either sideways pull across the list open the song in hand once the finger has really
/// travelled sideways. The arena runs alongside the scroll viewport's own pan: vertical motion
/// scrolls from the first few points even if the thumb drifts sideways on the way, and the
/// horizontal recognizer only takes over after the pull clears `SWIPE_SIDE_PT` sideways.
fn list_swipe(root: El) -> El {
    root.on_gesture_arena(
        |arena| {
            arena.add(PanRecognizer::horizontal().with_slop(SWIPE_SIDE_PT));
        },
        |s: &mut State, out: ArenaOutput, tx: &mut Tx| {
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
            // The recognizer subtracted its slop from X on activation; add it back so the
            // dominance check matches the pull the finger actually made.
            let dx = total_dx.abs() + SWIPE_SIDE_PT;
            if dx <= total_dy.abs() * 1.2 {
                return;
            }
            open_song_from_swipe(s, tx);
        },
    )
    // Two fingers sideways on a trackpad report a wheel gesture, not a touch drag: this is
    // the same trip as the pull above. Vertical scrolling still goes to the list viewport.
    .on_wheel(|s: &mut State, ev: WheelEvent, tx: &mut Tx| {
        wheel_page_swipe(s, tx, ev, false, SWIPE_SIDE_PT, |s, tx, _way| {
            open_song_from_swipe(s, tx);
        })
    })
}

/// The box slides in on its transition, even if this gesture's commit would land the rest at
/// once, as a drag's does.
fn open_search_from_swipe(s: &mut State, tx: &mut Tx) {
    tx.animated();
    s.list.search_open = true;
    s.list.music_chrome.show();
    tx.focus("music/search-input", true);
}

/// A sideways pull across the list opens the song in hand, if there is one.
fn open_song_from_swipe(s: &mut State, tx: &mut Tx) {
    let Some(id) = s
        .current_song()
        .filter(|_| s.playback.player.is_some())
        .map(|song| song.id.clone())
    else {
        return;
    };
    s.open_song(&id, tx);
    tx.instant();
}

/// A hash of the visible row ids in order, so the virtual list only re-keys when the list's
/// content or order changes instead of asking for every row's key on every view commit.
fn list_version(s: &State, row_indices: &[usize]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    row_indices.len().hash(&mut hasher);
    for &index in row_indices {
        if let Some(song) = s.list.songs.get(index) {
            song.id.hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// A list that comes back from another page lands on the song playing now: its row is
/// centred in the page instead of leaving the viewport where it was left. Only a page switch
/// asks for this (`State::land_on_playing`), so ending reorder mode or filtering the list
/// leaves the viewport alone.
fn land_on_playing(s: &mut State, tx: &mut Tx) {
    if !std::mem::take(&mut s.land_on_playing) {
        return;
    }
    let Some(id) = s
        .playback
        .playing_id
        .clone()
        .filter(|_| s.playback.player.is_some())
    else {
        return;
    };
    if !s.visible_rows().iter().any(|(song, _)| song.id == id) {
        return;
    }
    // A jump, not a glide: the page's first frame already shows the row where the reader
    // stands, with no list sliding under them as it appears.
    tx.scroll_center_in_instant("body", format!("song/{id}"));
}

/// The accessible name of a row: the lyric line it matched when the hit came from the
/// lyrics, otherwise its title and artist.
fn row_label(song: &crate::model::song::Song, lyric: Option<&str>) -> String {
    match lyric {
        Some(line) => crate::tf!(
            "music.row_label_lyric",
            &[("title", &song.title), ("line", &line.to_string())]
        ),
        None => crate::tf!(
            "music.row_label",
            &[("title", &song.title), ("artist", &song.subtitle())]
        ),
    }
}

/// The sortable list's visible actions and screen-reader announcements in the app language.
fn sort_labels(label: SortableLabel<'_>) -> Option<String> {
    let text = match label {
        SortableLabel::MoveUp => crate::t!("sort.move_up").to_string(),
        SortableLabel::MoveDown => crate::t!("sort.move_down").to_string(),
        SortableLabel::DropItemsHere => crate::t!("sort.drop_here").to_string(),
        SortableLabel::AnnounceLift {
            item,
            group,
            position,
            total,
        } => {
            let (position, total) = (position.to_string(), total.to_string());
            match group {
                Some(group) => crate::tf!(
                    "sort.lift_group",
                    &[
                        ("item", &item),
                        ("group", &group),
                        ("position", &position),
                        ("total", &total),
                    ]
                ),
                None => crate::tf!(
                    "sort.lift",
                    &[("item", &item), ("position", &position), ("total", &total)]
                ),
            }
        }
        SortableLabel::AnnounceMovePreview {
            item,
            group,
            position,
            total,
        } => {
            let (position, total) = (position.to_string(), total.to_string());
            match group {
                Some(group) => crate::tf!(
                    "sort.preview_group",
                    &[
                        ("item", &item),
                        ("group", &group),
                        ("position", &position),
                        ("total", &total),
                    ]
                ),
                None => crate::tf!(
                    "sort.preview",
                    &[("item", &item), ("position", &position), ("total", &total)]
                ),
            }
        }
        SortableLabel::AnnounceDrop {
            item,
            group,
            position,
            total,
        } => {
            let (position, total) = (position.to_string(), total.to_string());
            match group {
                Some(group) => crate::tf!(
                    "sort.dropped_group",
                    &[
                        ("item", &item),
                        ("group", &group),
                        ("position", &position),
                        ("total", &total),
                    ]
                ),
                None => crate::tf!(
                    "sort.dropped",
                    &[("item", &item), ("position", &position), ("total", &total)]
                ),
            }
        }
        SortableLabel::AnnounceKept {
            item,
            group,
            position,
            total,
        } => {
            let (position, total) = (position.to_string(), total.to_string());
            match group {
                Some(group) => crate::tf!(
                    "sort.kept_group",
                    &[
                        ("item", &item),
                        ("group", &group),
                        ("position", &position),
                        ("total", &total),
                    ]
                ),
                None => crate::tf!(
                    "sort.kept",
                    &[("item", &item), ("position", &position), ("total", &total)]
                ),
            }
        }
        SortableLabel::AnnounceDirectMove {
            item,
            group,
            position,
            total,
        } => {
            let (position, total) = (position.to_string(), total.to_string());
            match group {
                Some(group) => crate::tf!(
                    "sort.moved_group",
                    &[
                        ("item", &item),
                        ("group", &group),
                        ("position", &position),
                        ("total", &total),
                    ]
                ),
                None => crate::tf!(
                    "sort.moved",
                    &[("item", &item), ("position", &position), ("total", &total)]
                ),
            }
        }
        SortableLabel::AnnounceCancelled { item } => {
            crate::tf!("sort.cancelled", &[("item", &item)])
        }
        _ => return None,
    };
    Some(text)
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
        .on_press(|s: &mut State| s.list.search = TextEdit::new(""))
        .child(icons::x(13.0, t.muted));
    let mut field = TextInput::new(&s.list.search)
        .placeholder(crate::t!("music.search_placeholder"))
        .width(None)
        .height(BAR_BTN)
        .leading_icon(k.glyph.search)
        .on_edit(|s: &mut State| &mut s.list.search)
        .on_key(|s: &mut State, ev: &rune::KeyEvent, tx: &mut Tx| {
            if ev.key == rune::Key::Escape {
                if s.list.search.text.is_empty() {
                    s.list.search_open = false;
                } else {
                    s.list.search = TextEdit::new("");
                }
                tx.blur();
                true
            } else {
                false
            }
        });
    if !s.list.search.text.is_empty() {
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
/// is on screen. `interactive` is false in reorder mode: the kit's sortable slot owns the
/// gesture there, and a tap must never open a song in the middle of changing the order.
fn song_row(
    s: &State,
    t: &AppTheme,
    song: &crate::model::song::Song,
    lyric: Option<&str>,
    interactive: bool,
) -> El {
    let playing =
        s.playback.playing_id.as_deref() == Some(song.id.as_str()) && s.playback.player.is_some();
    // The cover follows the row: the row's padding (10 pt on each side) leaves the rest for
    // the artwork. At the default 72 pt row that is the familiar 52 pt tile. Both text
    // columns span exactly that tile: the title and the duration start on its top edge, the
    // artist and the local/cloud state end on its bottom edge, so the row reads as artwork
    // with two lines framing it rather than a table of centred cells.
    let row_h = s.settings.row_h as f32;
    let cover = (row_h - 20.0).clamp(32.0, 72.0);
    let id = song.id.clone();
    let key = |part: &str| format!("song/{}/{part}", song.id);
    // The query the list was filtered with: a row paints the words it matched, so the reason
    // for its place in the list is on screen.
    let query = s.list.search.text.trim();
    // In reorder mode the trailing end carries the grip that says the row can be picked up and
    // the pin that lifts the song to the top; the duration and cache state come back the moment
    // the mode ends.
    let trailing = if s.list.reorder {
        let pin_id = song.id.clone();
        let key_id = song.id.clone();
        row()
            .items_end()
            .min_h(cover)
            .gap(metrics::n(2))
            .center_y()
            .child(icons::grip(15.0, t.muted))
            .child(
                row()
                    .key(key("pin"))
                    .role("button")
                    .label(crate::t!("music.pin_top"))
                    .focusable(true)
                    .size(28.0, 28.0)
                    .radius(14.0)
                    .center()
                    .fill(t.surface)
                    .border(1.0, t.line)
                    .hover(t.surface_2)
                    .press(t.line)
                    .motion(rune::tok::motion::SNAPPY)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.pin_song(&pin_id, tx))
                    // The row's keyboard lift is on the slot above, so the pin takes Return and
                    // Space itself: focused here, the button pins instead of picking the row up.
                    .on_key(move |s: &mut State, ev: &rune::KeyEvent, tx: &mut Tx| {
                        if ev.key != rune::Key::Enter
                            && !matches!(&ev.key, rune::Key::Text(t) if t == " ")
                        {
                            return false;
                        }
                        if !tx.key_repeat() {
                            s.pin_song(&key_id, tx);
                        }
                        true
                    })
                    .child(icons::pin(15.0, t.muted)),
            )
    } else {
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
            .child(availability(song, t).key(key("state")))
    };
    // The painted cover and words are the row's content. In reorder mode the sortable slot
    // already names the row, so they leave the accessibility tree and only the pin at the end
    // stays in it: it is a control of its own, not a second copy of the row.
    let mut artwork = cover_image(song, s.cover_thumb(&song.id), cover, t).key(key("cover"));
    let mut words = col()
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
        });
    if !interactive {
        artwork = artwork.a11y_hidden();
        words = words.a11y_hidden();
    }
    let mut item = row()
        .key(format!("song/{}", song.id))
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
        .child(artwork)
        .child(words)
        .child(trailing);
    if interactive {
        item = item
            .label(row_label(song, lyric))
            .role("button")
            .focusable(true)
            .on_press(move |s: &mut State, tx: &mut Tx| s.open_song(&id, tx));
    }
    item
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
    let playing = s.playback.playing;
    let bar = row()
        .key("music/mini/bar")
        .w_full()
        .h(MINI_H)
        .px(metrics::PAD)
        .gap(metrics::GAP)
        .center_y()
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
        // The bar's trailing controls: the level speaker, the lyrics word, then play. The
        // word button names the page it opens, so the row reads without an icon legend.
        .child(
            row()
                .key("music/mini/actions")
                .gap(metrics::n(3))
                .center_y()
                .child(mini_volume_button(s, t))
                .child(mini_page_button(
                    t,
                    "music/mini/lyrics",
                    crate::t!("music.mini_lyrics"),
                    crate::t!("music.mini_lyrics_word"),
                    |s: &mut State, tx: &mut Tx| s.open_lyrics(Screen::Music, tx),
                ))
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
                        // Filled, not a bare glyph: a 38 pt target reads as a button rather
                        // than as a small icon floating at the bar's end.
                        .fill(t.brand)
                        .hover(lighten(t.brand, t.dark))
                        .press_scale(0.97)
                        .on_press(|s: &mut State, tx: &mut Tx| s.toggle_play(tx))
                        .child(if playing {
                            icons::pause(16.0, t.on_brand)
                        } else {
                            icons::play(16.0, t.on_brand)
                        }),
                ),
        );
    // The page's collapsible piece: the scroll observer lowers this block's height to 0 and
    // fades it out while the list scrolls on, and the navigation keeps the window's bottom
    // edge. The bar hangs from the block's bottom, so it slides under the navigation instead
    // of being squashed as the block closes.
    col()
        .key("music/mini")
        .role("button")
        .label(crate::tf!("music.mini_playing", &[("title", &song.title)]))
        .focusable(true)
        .w_full()
        .h(MINI_H)
        .live_height(s.list.music_chrome.mini_h.smooth(CHROME_SPRING))
        .live_opacity(s.list.music_chrome.opacity.smooth(CHROME_SPRING))
        .justify_end()
        .clip_y()
        .fill(t.surface_2)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_song(&id, tx))
        .child(bar)
}

/// The chip every mini-player control wears: one 34 pt surface pill, so the speaker and the
/// page word read as one group beside the filled play button instead of competing with it.
fn mini_chip(t: &AppTheme, key: &str, label: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .min_w(34.0)
        .h(34.0)
        .px(metrics::n(4))
        .radius(17.0)
        .center()
        .fill(t.surface)
        .border(1.0, t.line)
        .hover(t.line)
        .press(t.line_strong)
        .motion(rune::tok::motion::SNAPPY)
}

/// A word button on the mini player: the page's own name ("词").
fn mini_page_button<F>(t: &AppTheme, key: &str, label: &str, word: &str, on: F) -> El
where
    F: Fn(&mut State, &mut Tx) + 'static,
{
    mini_chip(t, key, label)
        .on_press(on)
        .child(text(word).font(LABEL).color(t.muted))
}

/// The speaker on the mini player: it opens the same level card the song page's transport
/// carries, and its glyph says whether the sound is muted.
fn mini_volume_button(s: &State, t: &AppTheme) -> El {
    let muted = s.playback.player.as_ref().is_some_and(|p| p.muted());
    mini_chip(t, "music/mini/volume", crate::t!("detail.volume"))
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.playback.volume_popover = true;
            tx.instant();
        })
        .child(if muted {
            icons::mute(16.0, t.faint)
        } else {
            icons::volume(16.0, t.muted)
        })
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
                // Icon-only tabs, both on the app's badge: the music tab wears the app icon,
                // the settings tab its sliders tile, each dimmed when it is not current.
                // The music tab is always a way home: from another page it shows the list,
                // and tapped again with the list up it scrolls straight back to the top.
                .child(nav_item(
                    "nav/music",
                    crate::t!("nav.music"),
                    icons::app_icon(
                        27.0,
                        if music_on { t.logo_bg } else { t.faint },
                        if music_on { t.logo_fg } else { t.surface },
                    ),
                    |s: &mut State, tx: &mut Tx| s.go_music(tx),
                ))
                .child(nav_item(
                    "nav/settings",
                    crate::t!("nav.settings"),
                    icons::settings(
                        27.0,
                        if settings_on { t.brand } else { t.faint },
                        if settings_on { t.on_brand } else { t.surface },
                    ),
                    |s: &mut State, _tx: &mut Tx| s.go(Screen::Settings),
                )),
        )
}

fn nav_item<F>(key: &str, label: &str, icon: El, on: F) -> El
where
    F: Fn(&mut State, &mut Tx) + 'static,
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
