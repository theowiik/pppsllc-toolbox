//! The look the apps share: a dark, neutral palette with an orange accent, Geist for all text
//! (Geist Mono for numbers and times),
//! and the same widget style in every app.
//!
//! The greys are neutral on purpose: a tinted interface changes how the colours in a
//! picture look, which matters in PPPSLLC Kubrick.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, vec2};
use std::sync::Arc;

/// Behind everything (timeline lanes, the viewer, the playlist).
pub const BG: Color32 = Color32::from_rgb(24, 25, 28);
/// Panels and windows.
pub const PANEL: Color32 = Color32::from_rgb(33, 34, 38);
/// Hovered rows and tiles on a panel.
pub const PANEL_HI: Color32 = Color32::from_rgb(42, 43, 48);
/// Insets: text fields, meters, time displays.
pub const PANEL_DARK: Color32 = Color32::from_rgb(19, 20, 22);
/// Menu bar, panel headers, status bar.
pub const HEADER: Color32 = Color32::from_rgb(38, 39, 44);
pub const BORDER: Color32 = Color32::from_rgb(52, 53, 59);
pub const BUTTON: Color32 = Color32::from_rgb(48, 49, 55);
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(60, 61, 68);
pub const BUTTON_ACTIVE: Color32 = Color32::from_rgb(72, 73, 82);
pub const TEXT: Color32 = Color32::from_rgb(212, 213, 217);
pub const TEXT_DIM: Color32 = Color32::from_rgb(136, 138, 147);
pub const ACCENT: Color32 = Color32::from_rgb(240, 144, 58);
/// Outline of selected things.
pub const SELECT: Color32 = Color32::from_rgb(255, 176, 64);
pub const GREEN: Color32 = Color32::from_rgb(120, 232, 110);
pub const YELLOW: Color32 = Color32::from_rgb(240, 210, 80);
pub const RED: Color32 = Color32::from_rgb(240, 84, 84);

/// The interface fonts: Geist by Vercel, a sans and a mono family, each regular and semibold.
pub const GEIST: &[u8] = include_bytes!("../fonts/Geist-Regular.ttf");
pub const GEIST_BOLD: &[u8] = include_bytes!("../fonts/Geist-SemiBold.ttf");
pub const GEIST_MONO: &[u8] = include_bytes!("../fonts/GeistMono-Regular.ttf");
pub const GEIST_MONO_BOLD: &[u8] = include_bytes!("../fonts/GeistMono-SemiBold.ttf");

/// The bold sans, for headings and emphasis: `FontId::new(size, bold())`.
pub fn bold() -> FontFamily {
    FontFamily::Name("geist-bold".into())
}

/// The bold mono, for emphasized numbers and times: `FontId::new(size, mono_bold())`.
pub fn mono_bold() -> FontFamily {
    FontFamily::Name("geist-mono-bold".into())
}

/// Sets the fonts, colours and spacing on an app's context. Call once at start-up.
pub fn apply(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // egui's own fonts stay behind Geist in every family, for the symbols Geist lacks.
    let fallbacks = fonts.families[&FontFamily::Proportional].clone();
    for (name, data) in [
        ("geist", GEIST),
        ("geist-bold", GEIST_BOLD),
        ("geist-mono", GEIST_MONO),
        ("geist-mono-bold", GEIST_MONO_BOLD),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(egui::FontData::from_static(data)));
    }
    for (family, font) in [
        (FontFamily::Proportional, "geist"),
        (FontFamily::Monospace, "geist-mono"),
        (bold(), "geist-bold"),
        (mono_bold(), "geist-mono-bold"),
    ] {
        let list = fonts
            .families
            .entry(family)
            .or_insert_with(|| fallbacks.clone());
        list.insert(0, font.into());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(15.0, bold())),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
        s.interaction.selectable_labels = false;
        s.spacing.item_spacing = vec2(6.0, 4.0);
        s.spacing.button_padding = vec2(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.spacing.slider_width = 130.0;
        s.spacing.combo_width = 150.0;
        let v = &mut s.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(TEXT);
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.extreme_bg_color = PANEL_DARK;
        v.faint_bg_color = PANEL_HI;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(6);
        v.menu_corner_radius = CornerRadius::same(5);
        v.selection.bg_fill = Color32::from_rgb(140, 85, 37);
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.hyperlink_color = ACCENT;
        let r = CornerRadius::same(3);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PANEL;
        w.noninteractive.weak_bg_fill = PANEL;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = r;
        w.inactive.bg_fill = BUTTON;
        w.inactive.weak_bg_fill = BUTTON;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = BUTTON_HOVER;
        w.hovered.weak_bg_fill = BUTTON_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(85, 86, 94));
        w.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        w.hovered.corner_radius = r;
        w.active.bg_fill = BUTTON_ACTIVE;
        w.active.weak_bg_fill = BUTTON_ACTIVE;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        w.active.corner_radius = r;
        w.open.corner_radius = r;
    });
}

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Scales a colour towards black (`f` < 1) or white (`f` > 1).
pub fn shade(c: Color32, f: f32) -> Color32 {
    let s = |v: u8| {
        if f <= 1.0 {
            (v as f32 * f) as u8
        } else {
            (v as f32 + (255.0 - v as f32) * (f - 1.0).min(1.0)) as u8
        }
    };
    Color32::from_rgb(s(c.r()), s(c.g()), s(c.b()))
}
