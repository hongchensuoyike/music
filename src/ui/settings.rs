use super::*;
use rune::tok::motion;
use rune::{col, el, row, text, Align, Tx};
use rune_kit::{Kit, Loader, SegmentedControl, Slider, TextInput};

use crate::cache;
use crate::model::{settings as prefs, ConnState, State, SyncState};
use crate::ui::music::nav;

pub fn settings(s: &State, t: &AppTheme, k: &Kit) -> El {
    let mut items: Vec<El> = Vec::new();

    items.push(section(t, "界面"));
    items.push(
        card(t)
            .key("settings/appearance")
            .gap(metrics::n(3))
            .child(field_label(t, "外观"))
            .child(
                SegmentedControl::new(
                    &["跟随系统", "浅色", "深色"],
                    Some(s.settings.appearance.index()),
                )
                .label("外观")
                .width(None)
                .on_pick(|s: &mut State, picked, _| s.set_appearance(picked))
                .build(k),
            )
            .child(
                text("选择浅色或深色会覆盖系统外观；跟随系统时随系统切换。")
                    .font(CAPTION)
                    .color(t.muted)
                    .w_full()
                    .wrap(),
            ),
    );
    items.push(
        card(t)
            .key("settings/layout")
            .gap(metrics::n(3))
            .child(field_label(t, "布局"))
            .children(layout_rows(s, t, k))
            .child(
                text("顶部距离默认：手机 20 pt，平板和桌面 0 pt；底部导航默认 65 pt。")
                    .font(CAPTION)
                    .color(t.muted)
                    .w_full()
                    .wrap(),
            ),
    );

    items.push(section(t, "CLOUDFLARE R2"));
    items.push(status_card(s, t, k));
    let mut cloud = card(t).key("settings/cloud");
    cloud = cloud
        .child(field_label(t, "账户 ID 或 S3 Endpoint"))
        .child(
            TextInput::new(&s.form.account)
                .placeholder("账户 ID 或 S3 Endpoint")
                .width(None)
                .height(metrics::FIELD_H)
                .on_edit(|s: &mut State| &mut s.form.account)
                .build(k)
                .key("settings/account"),
        )
        .child(field_label(t, "Access Key ID"))
        .child(
            TextInput::new(&s.form.access)
                .placeholder("R2 API 令牌的 Access Key ID")
                .width(None)
                .height(metrics::FIELD_H)
                .on_edit(|s: &mut State| &mut s.form.access)
                .build(k)
                .key("settings/access"),
        )
        .child(field_label(t, "Secret Access Key"))
        .child(
            TextInput::new(&s.form.secret)
                .placeholder("只保存在本机")
                .width(None)
                .height(metrics::FIELD_H)
                .secure()
                .on_edit(|s: &mut State| &mut s.form.secret)
                .build(k)
                .key("settings/secret"),
        )
        .child(field_label(t, "存储桶"))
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
            text("凭据来自 R2 的“管理 API 令牌”，不是 Cloudflare 全局 API Token。需要自动建桶时给令牌 Admin 读写权限。")
                .font(CAPTION)
                .color(t.muted)
                .w_full()
                .wrap(),
        )
        .child(
            text("保存后会检查存储桶；不存在就自动创建，并写入本应用的 library.json 标记。")
                .font(CAPTION)
                .color(t.muted)
                .w_full()
                .wrap(),
        )
        .child(primary_tx(t, "保存并连接", "settings/save", true, |s: &mut State, tx: &mut Tx| {
            s.save_and_connect(tx);
        }))
        .child(secondary_tx(
            t,
            if s.sync == SyncState::Syncing {
                "正在同步…"
            } else {
                "立即同步"
            },
            "settings/sync",
            s.settings.is_configured() && s.sync != SyncState::Syncing,
            |s: &mut State, tx: &mut Tx| s.start_sync(tx),
        ));
    if s.settings.is_configured() {
        cloud = cloud.child(secondary(
            t,
            "清除 R2 凭据",
            "settings/clear-creds",
            true,
            |s: &mut State| s.remove_creds_confirm = true,
        ));
    }
    items.push(cloud);

    items.push(section(t, "本地缓存"));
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
                        text(format!("{} 首 · {} 个文件", s.cache_dirs, s.cache_files))
                            .font(CAPTION)
                            .color(t.muted),
                    ),
            )
            .child(
                text("音频、歌词和封面全部保留在本机。断网、慢网或再开 VPN 都不影响播放。")
                    .font(CAPTION)
                    .color(t.muted)
                    .w_full()
                    .wrap(),
            )
            .child(secondary(
                t,
                "清空本地缓存",
                "settings/clear-cache",
                s.cache_bytes > 0,
                |s: &mut State| s.clear_cache_confirm = true,
            )),
    );

    items.push(section(t, "关于"));
    items.push(
        card(t)
            .key("settings/about")
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        text("Rune Music")
                            .font(rune::TextStyle::new(17.0, 620.0))
                            .color(t.text)
                            .grow(1.0),
                    )
                    .child(text("0.1.0").font(TIME).color(t.faint)),
            )
            .child(
                text("Rust + Rune。歌曲、歌词和封面存放在你自己的 Cloudflare R2；本机始终保留完整缓存。")
                    .font(CAPTION)
                    .color(t.muted)
                    .w_full()
                    .wrap(),
            ),
    );

    screen(s, "settings", None, body(items), Some(nav(s, t)))
}

fn status_card(s: &State, t: &AppTheme, k: &Kit) -> El {
    let (color, label) = match &s.conn {
        ConnState::Unset => (t.faint, "未连接".to_string()),
        ConnState::Configured => (t.warn, "已保存凭据，等待同步".to_string()),
        ConnState::Checking => (t.warn, "正在检测存储桶…".to_string()),
        ConnState::Ready {
            created_bucket,
            created_library,
        } => (
            t.ok,
            if *created_bucket {
                format!("已创建并连接 {}", s.settings.bucket)
            } else if *created_library {
                format!("已初始化并连接 {}", s.settings.bucket)
            } else {
                format!("已连接 {}", s.settings.bucket)
            },
        ),
        ConnState::Error(message) => (t.danger, message.clone()),
    };
    let mut card = ui_card(t).key("settings/status");
    card = card.child(
        row()
            .w_full()
            .gap(metrics::n(3))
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
            ),
    );
    if s.sync == SyncState::Syncing {
        card = card.child(
            row()
                .gap(metrics::n(3))
                .center_y()
                .child(Loader::new().size(14.0).color(t.brand).build(k))
                .child(text("正在同步歌曲与本地缓存…").font(CAPTION).color(t.brand)),
        );
    }
    if s.last_sync_ms > 0 {
        card = card.child(
            text(format!("上次同步：{}", relative_time(s.last_sync_ms)))
                .font(CAPTION)
                .color(t.muted),
        );
    }
    card
}

fn ui_card(t: &AppTheme) -> El {
    card(t).gap(metrics::n(3))
}

fn relative_time(ms: i64) -> String {
    let delta = crate::model::now_ms().saturating_sub(ms).max(0);
    if delta < 60_000 {
        "刚刚".into()
    } else if delta < 3_600_000 {
        format!("{} 分钟前", delta / 60_000)
    } else if delta < 86_400_000 {
        format!("{} 小时前", delta / 3_600_000)
    } else {
        format!("{} 天前", delta / 86_400_000)
    }
}

fn layout_rows(s: &State, t: &AppTheme, k: &Kit) -> Vec<El> {
    vec![
        px_row(
            t,
            k,
            "settings/top-pad",
            "距顶部高度",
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
            "歌曲行高",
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
            "底部导航高度",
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
            "底部栏内容垂直位置",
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
        .gap(metrics::n(3))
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
                .gap(metrics::n(3))
                .center_y()
                .child(step_button(
                    t,
                    format!("{key}/minus"),
                    "−",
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
                    "+",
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
    glyph: &str,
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
        .child(text(glyph.to_string()).font(CAPTION).color(t.text))
}
