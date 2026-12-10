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
    pub ok: Color,
    pub warn: Color,
    pub warn_soft: Color,
    pub danger: Color,
    pub danger_soft: Color,
    /// The app icon's green badge and the white sound wave inside it; the music tab wears it.
    pub logo_bg: Color,
    pub logo_fg: Color,
    pub shadow: Color,
}

fn c(spec: &str) -> Color {
    hex(spec).expect("theme colour literal")
}

pub fn theme(dark: bool) -> AppTheme {
    if dark {
        let brand = c("#B69CFF");
        AppTheme {
            dark,
            bg: c("#0B0A10"),
            surface: c("#15131D"),
            surface_2: c("#1E1B29"),
            line: Color::WHITE.alpha(0.07),
            line_strong: Color::WHITE.alpha(0.14),
            text: c("#F4F1FA"),
            muted: c("#A39DB4"),
            faint: c("#736D85"),
            brand,
            brand_soft: brand.alpha(0.16),
            on_brand: c("#0F0A1A"),
            ok: c("#62D6A4"),
            warn: c("#F1B45A"),
            warn_soft: c("#F1B45A").alpha(0.15),
            danger: c("#FF7B8A"),
            danger_soft: c("#FF7B8A").alpha(0.13),
            logo_bg: c("#1FA96B"),
            logo_fg: Color::WHITE,
            shadow: Color::BLACK.alpha(0.55),
        }
    } else {
        let brand = c("#6D45D9");
        AppTheme {
            dark,
            bg: c("#F6F4FB"),
            surface: c("#FFFFFF"),
            surface_2: c("#EFEBF7"),
            line: Color::BLACK.alpha(0.07),
            line_strong: Color::BLACK.alpha(0.13),
            text: c("#17131F"),
            muted: c("#5E586D"),
            faint: c("#817A90"),
            brand,
            brand_soft: brand.alpha(0.10),
            on_brand: Color::WHITE,
            ok: c("#12825C"),
            warn: c("#A96700"),
            warn_soft: c("#F1B45A").alpha(0.2),
            danger: c("#C3354B"),
            danger_soft: c("#C3354B").alpha(0.09),
            logo_bg: c("#1FA96B"),
            logo_fg: Color::WHITE,
            shadow: Color::BLACK.alpha(0.10),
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

    pub const PAD: f32 = n(9);
    pub const CARD_PAD: f32 = n(7);
    pub const CARD_RADIUS: f32 = 18.0;
    pub const FIELD_H: f32 = 46.0;
}
