//! Widgets both apps use, so menus, headers, transport buttons and meters
//! look and behave the same everywhere.

use crate::theme::*;
use egui::{
    Align2, Color32, CornerRadius, FontId, Rect, Response, RichText, Sense, Shape, Stroke, Ui, vec2,
};

/// A menu entry with its shortcut on the right. Closes the menu when clicked.
/// On macOS, "Ctrl+" in the shortcut is shown as "Cmd+".
pub fn menu_item(ui: &mut Ui, label: &str, shortcut: &str) -> bool {
    let shortcut = if cfg!(target_os = "macos") {
        shortcut.replace("Ctrl+", "Cmd+")
    } else {
        shortcut.to_string()
    };
    let b = egui::Button::new(label).shortcut_text(RichText::new(shortcut).color(TEXT_DIM));
    let clicked = ui.add(b).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// [`menu_item`] that can be greyed out.
pub fn menu_item_enabled(ui: &mut Ui, enabled: bool, label: &str, shortcut: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| menu_item(ui, label, shortcut))
        .inner
}

/// A bold heading with a rule under it, for grouping settings.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(title).strong().color(TEXT));
    let r = ui.available_rect_before_wrap();
    ui.painter()
        .hline(r.x_range(), r.top(), Stroke::new(1.0, BORDER));
    ui.add_space(4.0);
}

/// The title strip at the top of a panel, with room for buttons on the right.
pub fn panel_header(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, HEADER);
    ui.painter().text(
        rect.left_center() + vec2(10.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.0),
        TEXT,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(6.0, 3.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right(&mut child);
}

/// Shortens `s` to `max` characters with an ellipsis.
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

/// `"Song • — PPPSLLC Mozart"`: the window title, with a dot while there are unsaved changes.
pub fn window_title(name: &str, unsaved: bool, app: &str) -> String {
    format!("{name}{} — {app}", if unsaved { " •" } else { "" })
}

/// A two-column table of keys and what they do, for help windows.
pub fn shortcuts_grid(ui: &mut Ui, id: &str, rows: &[(&str, &str)]) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([24.0, 4.0])
        .striped(true)
        .show(ui, |ui| {
            for (k, d) in rows {
                ui.label(RichText::new(*k).monospace().color(ACCENT));
                ui.label(*d);
                ui.end_row();
            }
        });
}

/// Icons of [`transport_button`]. They are drawn, not taken from a font, so they look the
/// same on every platform.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransportIcon {
    /// Drawn as a pause sign while `active` (playing).
    Play,
    Stop,
    ToStart,
    ToEnd,
    StepBack,
    StepForward,
    Metronome,
}

/// A small transport button with a drawn icon. `active` highlights it (playing, metronome on).
pub fn transport_button(ui: &mut Ui, icon: TransportIcon, active: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(32.0, 26.0), Sense::click());
    let painter = ui.painter_at(rect);
    let bg = if response.is_pointer_button_down_on() {
        BUTTON_ACTIVE
    } else if response.hovered() {
        BUTTON_HOVER
    } else {
        BUTTON
    };
    painter.rect_filled(rect, 3, bg);
    let c = rect.center();
    let color = if active { GREEN } else { TEXT };
    let tri = |dir: f32, x: f32, size: f32, color: Color32| {
        // A triangle pointing right (dir = 1) or left (dir = -1), centred on c.x + x.
        let cx = c.x + x;
        Shape::convex_polygon(
            vec![
                egui::pos2(cx - dir * size * 0.6, c.y - size),
                egui::pos2(cx + dir * size * 0.8, c.y),
                egui::pos2(cx - dir * size * 0.6, c.y + size),
            ],
            color,
            Stroke::NONE,
        )
    };
    let bar = |x: f32, h: f32| Rect::from_center_size(egui::pos2(c.x + x, c.y), vec2(2.5, h));
    match icon {
        TransportIcon::Play if active => {
            painter.rect_filled(
                Rect::from_center_size(c - vec2(3.5, 0.0), vec2(4.0, 12.0)),
                1,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(c + vec2(3.5, 0.0), vec2(4.0, 12.0)),
                1,
                color,
            );
        }
        TransportIcon::Play => {
            painter.add(tri(1.0, 0.5, 7.0, color));
        }
        TransportIcon::Stop => {
            painter.rect_filled(Rect::from_center_size(c, vec2(11.0, 11.0)), 1, color);
        }
        TransportIcon::ToStart => {
            painter.rect_filled(bar(-5.5, 12.0), 0, color);
            painter.add(tri(-1.0, 1.5, 6.0, color));
        }
        TransportIcon::ToEnd => {
            painter.add(tri(1.0, -1.5, 6.0, color));
            painter.rect_filled(bar(5.5, 12.0), 0, color);
        }
        TransportIcon::StepBack => {
            painter.add(tri(-1.0, -3.0, 5.0, color));
            painter.add(tri(-1.0, 3.5, 5.0, color));
        }
        TransportIcon::StepForward => {
            painter.add(tri(1.0, -3.5, 5.0, color));
            painter.add(tri(1.0, 3.0, 5.0, color));
        }
        TransportIcon::Metronome => {
            let color = if active { ACCENT } else { TEXT_DIM };
            let pts = vec![
                c + vec2(-6.0, 8.0),
                c + vec2(-2.5, -8.0),
                c + vec2(2.5, -8.0),
                c + vec2(6.0, 8.0),
            ];
            painter.add(Shape::convex_polygon(
                pts,
                Color32::TRANSPARENT,
                Stroke::new(1.5, color),
            ));
            painter.line_segment(
                [c + vec2(0.0, 5.0), c + vec2(5.0, -6.0)],
                Stroke::new(1.5, color),
            );
        }
    }
    response
}

/// A horizontal level meter for a linear peak level (1.0 = 0 dBFS), drawn on a -60..0 dB
/// scale: green, yellow above -6 dB, red when clipping.
pub fn hmeter(ui: &Ui, rect: Rect, level: f32) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(2), PANEL_DARK);
    let db = if level > 1e-6 {
        20.0 * level.log10()
    } else {
        -120.0
    };
    let t = ((db.clamp(-60.0, 0.0) + 60.0) / 60.0).clamp(0.0, 1.0);
    if t > 0.0 {
        let color = if level >= 0.99 {
            RED
        } else if db > -6.0 {
            YELLOW
        } else {
            GREEN
        };
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(rect.width() * t, rect.height())),
            CornerRadius::same(2),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_helpers() {
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate("abc", 4), "abc");
        assert_eq!(
            window_title("Song", true, "PPPSLLC Mozart"),
            "Song • — PPPSLLC Mozart"
        );
        assert_eq!(
            window_title("Trip", false, "PPPSLLC Kubrick"),
            "Trip — PPPSLLC Kubrick"
        );
    }
}
