//! The shared look (from `pppsllc-common`) plus PPPSLLC Kubrick's own colours.

use egui::Color32;

pub use pppsllc_common::theme::{
    ACCENT, BG, BORDER, HEADER, PANEL, PANEL_DARK, PANEL_HI, SELECT, TEXT, TEXT_DIM, apply,
};
pub use pppsllc_common::widgets::panel_header;

/// The playhead is red, as in most video editors.
pub const PLAYHEAD: Color32 = Color32::from_rgb(240, 62, 62);
pub const VIDEO: Color32 = Color32::from_rgb(58, 94, 137);
pub const AUDIO: Color32 = Color32::from_rgb(44, 107, 76);
pub const TITLE: Color32 = Color32::from_rgb(121, 76, 154);
pub const SOLID: Color32 = Color32::from_rgb(138, 100, 56);
pub const TRACK: Color32 = Color32::from_rgb(28, 29, 32);
pub const TRACK_ALT: Color32 = Color32::from_rgb(32, 33, 37);
