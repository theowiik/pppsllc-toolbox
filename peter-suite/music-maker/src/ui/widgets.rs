//! The DAW's colours and custom widgets: knobs, LEDs, meters, envelope graphs.

use std::f32::consts::PI;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, Widget, pos2, vec2,
};

use crate::project::{Adsr, gain_to_db};

// The suite's shared palette (peter-common), plus the DAW's own grid and editing colours.
pub use peter_common::theme::{
    ACCENT, BG, GREEN, PANEL, PANEL_DARK, RED, TEXT, TEXT_DIM, rgb, shade,
};
pub const GRID_BG: Color32 = Color32::from_rgb(17, 18, 22);
pub const GRID_ROW_DARK: Color32 = Color32::from_rgb(15, 16, 20);
pub const GRID_LINE: Color32 = Color32::from_rgb(23, 24, 28);
pub const GRID_BEAT: Color32 = Color32::from_rgb(30, 31, 35);
pub const GRID_BAR: Color32 = Color32::from_rgb(47, 48, 52);
/// FL Studio's green playhead.
pub const PLAYHEAD: Color32 = Color32::from_rgb(140, 255, 150);
pub const SELECT: Color32 = Color32::from_rgb(255, 96, 96);

/// The suite's look: fonts, colours and widget style shared with the video editor.
pub fn setup_theme(ctx: &egui::Context) {
    peter_common::theme::apply(ctx);
}

// ---------------------------------------------------------------------------------------------
// Knob

pub struct Knob<'a> {
    value: &'a mut f32,
    min: f32,
    max: f32,
    default: f32,
    log: bool,
    bipolar: bool,
    label: &'a str,
    format: Box<dyn Fn(f32) -> String + 'a>,
    diameter: f32,
    color: Color32,
}

impl<'a> Knob<'a> {
    pub fn new(value: &'a mut f32, min: f32, max: f32, default: f32) -> Self {
        Knob {
            value,
            min,
            max,
            default,
            log: false,
            bipolar: false,
            label: "",
            format: Box::new(|v| format!("{v:.2}")),
            diameter: 30.0,
            color: ACCENT,
        }
    }

    pub fn log(mut self) -> Self {
        self.log = true;
        self
    }

    /// Draws the value arc from the middle (for pan, detune, ...).
    pub fn bipolar(mut self) -> Self {
        self.bipolar = true;
        self
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    pub fn format(mut self, f: impl Fn(f32) -> String + 'a) -> Self {
        self.format = Box::new(f);
        self
    }

    pub fn small(mut self) -> Self {
        self.diameter = 20.0;
        self
    }

    fn to_norm(&self, v: f32) -> f32 {
        let t = if self.log {
            (v.max(self.min) / self.min).ln() / (self.max / self.min).ln()
        } else {
            (v - self.min) / (self.max - self.min)
        };
        t.clamp(0.0, 1.0)
    }

    fn value_at(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if self.log {
            self.min * (self.max / self.min).powf(t)
        } else {
            self.min + (self.max - self.min) * t
        }
    }
}

impl Widget for Knob<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let d = self.diameter;
        let label_h = if self.label.is_empty() { 0.0 } else { 13.0 };
        let width = (d + 14.0).max(if self.label.is_empty() { 0.0 } else { 40.0 });
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, d + label_h + 2.0), Sense::click_and_drag());
        let mut t = self.to_norm(*self.value);
        let old = *self.value;

        if response.dragged() {
            let fine = ui.input(|i| i.modifiers.shift || i.modifiers.ctrl);
            let speed = if fine { 1.0 / 800.0 } else { 1.0 / 160.0 };
            let delta = response.drag_delta();
            t = (t + (delta.x - delta.y) * speed).clamp(0.0, 1.0);
            *self.value = self.value_at(t);
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                t = (t + scroll / 1200.0).clamp(0.0, 1.0);
                *self.value = self.value_at(t);
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            }
        }
        if response.double_clicked() {
            *self.value = self.default;
            t = self.to_norm(self.default);
        }
        if *self.value != old {
            response.mark_changed();
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }
        let response = response.on_hover_text_at_pointer(format!(
            "{}{}{}",
            self.label,
            if self.label.is_empty() { "" } else { ": " },
            (self.format)(*self.value)
        ));

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let center = pos2(rect.center().x, rect.top() + d / 2.0 + 1.0);
            let r = d / 2.0;
            let start = -0.75 * PI;
            let sweep = 1.5 * PI;
            let point = |angle: f32, radius: f32| center + vec2(angle.sin(), -angle.cos()) * radius;
            let arc = |from: f32, to: f32, radius: f32| -> Vec<Pos2> {
                let steps = ((to - from).abs() / 0.12).ceil().max(1.0) as usize;
                (0..=steps)
                    .map(|i| point(from + (to - from) * i as f32 / steps as f32, radius))
                    .collect()
            };
            painter.circle_filled(center, r, Color32::from_rgb(19, 20, 24));
            painter.add(Shape::line(
                arc(start, start + sweep, r - 2.0),
                Stroke::new(3.0, Color32::from_rgb(45, 46, 50)),
            ));
            let value_angle = start + sweep * t;
            let from = if self.bipolar { 0.0 } else { start };
            if (value_angle - from).abs() > 0.01 {
                painter.add(Shape::line(
                    arc(from, value_angle, r - 2.0),
                    Stroke::new(3.0, self.color),
                ));
            }
            let body = if response.hovered() || response.dragged() {
                Color32::from_rgb(65, 66, 70)
            } else {
                Color32::from_rgb(52, 53, 57)
            };
            painter.circle_filled(center, r - 5.0, body);
            painter.line_segment(
                [point(value_angle, 2.0), point(value_angle, r - 5.0)],
                Stroke::new(2.0, TEXT),
            );
            if !self.label.is_empty() {
                let text = if response.dragged() {
                    (self.format)(*self.value)
                } else {
                    self.label.to_string()
                };
                painter.text(
                    pos2(rect.center().x, rect.bottom() - 1.0),
                    Align2::CENTER_BOTTOM,
                    text,
                    FontId::proportional(10.5),
                    TEXT_DIM,
                );
            }
        }
        response
    }
}

// ---------------------------------------------------------------------------------------------

/// A round on/off light, like FL Studio's mute switches.
pub fn led(ui: &mut Ui, on: &mut bool, color: Color32, tooltip: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let c = rect.center();
    let painter = ui.painter();
    painter.circle_filled(c, 5.5, Color32::from_rgb(15, 16, 20));
    painter.circle_filled(
        c,
        4.0,
        if *on {
            color
        } else {
            Color32::from_rgb(41, 42, 46)
        },
    );
    response.on_hover_text(tooltip)
}

/// A small square toggle button with a letter, e.g. solo.
pub fn toggle_box(
    ui: &mut Ui,
    on: &mut bool,
    text: &str,
    color: Color32,
    tooltip: &str,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(18.0, 16.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        2,
        if *on {
            color
        } else {
            Color32::from_rgb(28, 29, 33)
        },
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(11.0),
        if *on { Color32::BLACK } else { TEXT_DIM },
    );
    response.on_hover_text(tooltip)
}

/// Vertical peak meter. `level` is linear gain.
pub fn meter(ui: &Ui, rect: Rect, level: f32) {
    let painter = ui.painter();
    painter.rect_filled(rect, 1, Color32::from_rgb(14, 15, 19));
    let db = gain_to_db(level).clamp(-60.0, 6.0);
    let t = (db + 60.0) / 66.0;
    if t <= 0.0 {
        return;
    }
    let h = rect.height() * t;
    let filled = Rect::from_min_max(pos2(rect.left(), rect.bottom() - h), rect.max);
    let color = if db > 0.0 {
        RED
    } else if db > -6.0 {
        Color32::from_rgb(240, 210, 80)
    } else {
        GREEN
    };
    painter.rect_filled(filled, 1, color);
    // 0 dB mark
    let zero = rect.bottom() - rect.height() * (60.0 / 66.0);
    painter.hline(
        rect.x_range(),
        zero,
        Stroke::new(1.0, Color32::from_rgb(90, 90, 90)),
    );
}

/// Horizontal activity bar, used next to channel names.
pub fn activity(ui: &Ui, rect: Rect, level: f32) {
    let painter = ui.painter();
    painter.rect_filled(rect, 1, Color32::from_rgb(14, 15, 19));
    let db = gain_to_db(level).clamp(-48.0, 0.0);
    let t = (db + 48.0) / 48.0;
    if t > 0.0 {
        let h = rect.height() * t;
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - h), rect.max),
            1,
            GREEN,
        );
    }
}

/// Draws the shape of an envelope.
pub fn adsr_graph(ui: &mut Ui, env: &Adsr, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(120.0, 44.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 2, PANEL_DARK);
    let total = env.a + env.d + 0.25 + env.r;
    let w = rect.width() - 4.0;
    let x = |t: f32| rect.left() + 2.0 + t / total * w;
    let y = |v: f32| rect.bottom() - 3.0 - v * (rect.height() - 6.0);
    let mut pts = vec![pos2(x(0.0), y(0.0)), pos2(x(env.a), y(1.0))];
    let steps = 12;
    for i in 1..=steps {
        let f = i as f32 / steps as f32;
        let level = env.s + (1.0 - env.s) * (-6.9 * f).exp();
        pts.push(pos2(x(env.a + env.d * f), y(level)));
    }
    let hold_end = env.a + env.d + 0.25;
    pts.push(pos2(x(hold_end), y(env.s)));
    for i in 1..=steps {
        let f = i as f32 / steps as f32;
        pts.push(pos2(x(hold_end + env.r * f), y(env.s * (-6.9 * f).exp())));
    }
    painter.add(Shape::line(pts, Stroke::new(1.5, color)));
}

/// A group box with a title, used to organize instrument and effect panels.
pub fn section<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::from_rgb(31, 32, 36))
        .stroke(Stroke::new(1.0, Color32::from_rgb(44, 45, 49)))
        .corner_radius(3)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(11.0)
                    .color(TEXT_DIM)
                    .strong(),
            );
            add(ui)
        })
        .inner
}

pub fn fmt_hz(v: f32) -> String {
    if v >= 1000.0 {
        format!("{:.2} kHz", v / 1000.0)
    } else {
        format!("{v:.0} Hz")
    }
}

pub fn fmt_time(v: f32) -> String {
    if v >= 1.0 {
        format!("{v:.2} s")
    } else {
        format!("{:.0} ms", v * 1000.0)
    }
}

pub fn fmt_pct(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

pub fn fmt_db(v: f32) -> String {
    format!("{v:+.1} dB")
}

pub fn fmt_pan(v: f32) -> String {
    if v.abs() < 0.005 {
        "Center".into()
    } else if v < 0.0 {
        format!("{:.0}% L", -v * 100.0)
    } else {
        format!("{:.0}% R", v * 100.0)
    }
}

/// A mouse button press inside `rect` this frame, if `rect` is not covered by another window.
///
/// Reads the raw events, so a click whose press and release land in the same frame is not lost.
pub fn press_event(ui: &Ui, rect: Rect) -> Option<(egui::PointerButton, Pos2, egui::Modifiers)> {
    let press = ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::PointerButton {
                pos,
                button,
                pressed: true,
                modifiers,
            } if rect.contains(*pos) => Some((*button, *pos, *modifiers)),
            _ => None,
        })
    })?;
    (ui.ctx().layer_id_at(press.1) == Some(ui.layer_id())).then_some(press)
}

/// Paints a rectangle outline inside `rect`.
pub fn outline(ui: &Ui, rect: Rect, color: Color32) {
    ui.painter()
        .rect_stroke(rect, 2, Stroke::new(1.0, color), StrokeKind::Inside);
}
