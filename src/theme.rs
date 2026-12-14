//! Palette, metrics and the kit palette used by Rune's controls.

use rune::color::hex;
use rune::Color;
use rune_kit::{Kit, PaletteSeed};

#[derive(Clone, Copy)]
pub struct AppTheme {
    pub dark: bool,
    pub bg: Color,
    pub surface: Color,
    pub surface_2: Color,
    pub line: Color,
    pub line_strong: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub brand: Color,
    pub brand_soft: Color,
    pub on_brand: Color,
    /// The ink of a search hit: warm orange, deliberately not the brand, so a filtered row
    /// reads as "this word matched" rather than "this is the current song".
    pub mark: Color,
    pub ok: Color,
    pub warn: Color,
    pub warn_soft: Color,
    pub danger: Color,
    pub danger_soft: Color,
    /// The app icon's green badge and the white sound wave inside it; the music tab wears it.
    pub logo_bg: Color,
    pub logo_fg: Color,
    /// The record player on the song page: a dark vinyl disc, its grooves and rim, and the
    /// silver tonearm. The disc stays dark in both themes, as real black vinyl does.
    pub vinyl: Color,
    pub vinyl_light: Color,
    pub vinyl_edge: Color,
    pub vinyl_groove: Color,
    pub metal: Color,
    pub metal_hi: Color,
    pub shadow: Color,
}

fn c(spec: &str) -> Color {
    hex(spec).expect("theme colour literal")
}

pub fn theme(dark: bool) -> AppTheme {
    if dark {
        let brand = c("#74E3B0");
        AppTheme {
            dark,
            bg: c("#070F0B"),
            surface: c("#0F1813"),
            surface_2: c("#17241B"),
            line: Color::WHITE.alpha(0.07),
            line_strong: Color::WHITE.alpha(0.14),
            text: c("#EFF7F2"),
            muted: c("#9FB2A6"),
            faint: c("#6C8074"),
            brand,
            brand_soft: brand.alpha(0.16),
            on_brand: c("#052018"),
            mark: c("#FFB25C"),
            ok: c("#4FD3AC"),
            warn: c("#F1B45A"),
            warn_soft: c("#F1B45A").alpha(0.15),
            danger: c("#FF7B8A"),
            danger_soft: c("#FF7B8A").alpha(0.13),
            logo_bg: c("#34C98A"),
            logo_fg: Color::WHITE,
            vinyl: c("#16221B"),
            vinyl_light: c("#31453A"),
            vinyl_edge: c("#090F0B"),
            vinyl_groove: Color::WHITE.alpha(0.085),
            metal: c("#B9C8BE"),
            metal_hi: Color::WHITE.alpha(0.55),
            shadow: Color::BLACK.alpha(0.55),
        }
    } else {
        let brand = c("#0B7A52");
        AppTheme {
            dark,
            bg: c("#F2F8F4"),
            surface: c("#FFFFFF"),
            surface_2: c("#E7F2EB"),
            line: Color::BLACK.alpha(0.07),
            line_strong: Color::BLACK.alpha(0.13),
            text: c("#0D1A12"),
            muted: c("#526258"),
            faint: c("#75857B"),
            brand,
            brand_soft: brand.alpha(0.10),
            on_brand: Color::WHITE,
            mark: c("#B45309"),
            ok: c("#0F7A63"),
            warn: c("#A96700"),
            warn_soft: c("#F1B45A").alpha(0.2),
            danger: c("#C3354B"),
            danger_soft: c("#C3354B").alpha(0.09),
            logo_bg: c("#34C98A"),
            logo_fg: Color::WHITE,
            vinyl: c("#111A15"),
            vinyl_light: c("#2E3D34"),
            vinyl_edge: c("#050907"),
            vinyl_groove: Color::WHITE.alpha(0.06),
            metal: c("#74837A"),
            metal_hi: Color::WHITE.alpha(0.65),
            shadow: Color::BLACK.alpha(0.14),
        }
    }
}

pub fn kit(dark: bool) -> Kit {
    let t = theme(dark);
    let mut kit = Kit::from_palette(PaletteSeed {
        bg: t.bg,
        fg: t.text,
        accent: t.brand,
    });
    kit.dark = dark;
    kit.c.page = t.bg;
    kit.c.bg_base = t.surface;
    kit.c.bg_deep = t.bg;
    kit.c.layer_01 = t.surface;
    kit.c.layer_02 = t.surface_2;
    kit.c.layer_03 = t.line;
    kit.c.text_base = t.text;
    kit.c.text_muted = t.muted;
    kit.c.text_faint = t.faint;
    kit.c.icon_base = t.text;
    kit.c.icon_muted = t.muted;
    kit.c.border_muted = t.line;
    kit.c.border_base = t.line_strong;
    kit.c.bg_accent = t.brand;
    kit.c.text_accent = t.brand;
    kit.c.icon_accent = t.brand;
    kit.c.knob_on = t.on_brand;
    kit.c.border_focus = t.brand;
    kit
}

pub mod metrics {
    /// Every gap and padding is a whole number of grid steps.
    pub const UNIT: f32 = 2.0;

    pub const fn n(steps: u16) -> f32 {
        steps as f32 * UNIT
    }

    /// The one structural gap: page inset, block spacing, card padding and the rows inside a
    /// card all sit on the same 12 pt rhythm. `n(..)` stays for the tight, component-internal
    /// spacing that would break a control if it grew (song rows, text line pairs, lyrics).
    pub const GAP: f32 = 12.0;

    pub const PAD: f32 = GAP;
    pub const CARD_PAD: f32 = GAP;
    pub const CARD_RADIUS: f32 = 18.0;
    pub const FIELD_H: f32 = 46.0;
}
