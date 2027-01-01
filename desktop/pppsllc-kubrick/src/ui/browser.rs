//! The project browser, shown when no project is open: create a project, open one, or
//! pick from the projects in the projects folder (which can be a synced folder, so every
//! device sees the same list).

use super::{EditorApp, Pending, theme};
use crate::library::{self, ProjectEntry};
use egui::{
    Align2, Color32, FontId, Key, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::time::{Duration, Instant, SystemTime};

#[derive(Default)]
pub struct BrowserUi {
    /// Name typed for a new project.
    pub name: String,
    pub error: Option<String>,
    pub focus_name: bool,
    list: Vec<ProjectEntry>,
    refreshed: Option<Instant>,
    /// Rows as laid out last frame (used by the UI tests).
    pub(super) rows: Vec<(std::path::PathBuf, Rect)>,
}

impl BrowserUi {
    pub fn refresh_now(&mut self) {
        self.refreshed = None;
    }
}

/// "5 min ago" style time.
pub(super) fn ago(t: Option<SystemTime>) -> String {
    let Some(t) = t else { return String::new() };
    let s = SystemTime::now()
        .duration_since(t)
        .unwrap_or_default()
        .as_secs();
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86400 => format!("{} h ago", s / 3600),
        86400..172800 => "yesterday".into(),
        _ if s < 60 * 86400 => format!("{} days ago", s / 86400),
        _ => format!("{} months ago", s / (30 * 86400)),
    }
}

impl EditorApp {
    pub(super) fn browser_ui(&mut self, ui: &mut Ui) {
        if self
            .browser
            .refreshed
            .is_none_or(|t| t.elapsed() > Duration::from_secs(3))
        {
            self.browser.list =
                library::list_projects(&self.settings.projects_folder, &self.settings.recent);
            self.browser.refreshed = Some(Instant::now());
        }
        ui.ctx().request_repaint_after(Duration::from_secs(3));
        let full = ui.max_rect();
        let width = full.width().min(980.0) - 48.0;
        let col = Rect::from_min_size(
            pos2(full.center().x - width / 2.0, full.top() + 40.0),
            vec2(width, full.height() - 60.0),
        );
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(col)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let ui = &mut ui;
        ui.label(
            RichText::new("PPPSLLC Kubrick")
                .size(30.0)
                .strong()
                .color(theme::TEXT),
        );
        ui.label(
            RichText::new("A lightweight video editor. Projects are plain folders with readable files, so they sync between your devices.")
                .color(theme::TEXT_DIM),
        );
        ui.add_space(24.0);
        let left_w = 320.0;
        let (left, right) = {
            let r = ui.available_rect_before_wrap();
            (
                Rect::from_min_size(r.min, vec2(left_w, r.height())),
                Rect::from_min_max(pos2(r.left() + left_w + 32.0, r.top()), r.max),
            )
        };
        let mut l = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        self.browser_actions(&mut l);
        let mut r = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        self.browser_list(&mut r);
    }

    fn browser_actions(&mut self, ui: &mut Ui) {
        egui::Frame::new()
            .fill(theme::PANEL)
            .corner_radius(6.0)
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("New project").strong().size(15.0).color(theme::TEXT));
                ui.add_space(8.0);
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.browser.name)
                        .hint_text("Project name")
                        .desired_width(f32::INFINITY),
                );
                if self.browser.focus_name {
                    r.request_focus();
                    self.browser.focus_name = false;
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("In {}", library::display_path(&self.settings.projects_folder)))
                        .small()
                        .color(theme::TEXT_DIM),
                )
                .on_hover_text("Creates a folder with videos, images, audio, fonts and exports inside");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let ok = !self.browser.name.trim().is_empty();
                    if ui
                        .add_enabled(ok, egui::Button::new(RichText::new("Create").strong()).min_size(vec2(90.0, 28.0)))
                        .clicked()
                        || (enter && ok)
                    {
                        let name = self.browser.name.trim().to_string();
                        if self.create_project(&name) {
                            self.browser.name.clear();
                        }
                    }
                    if ui.button("Change Folder…").on_hover_text("Where new projects go. Pick a synced folder to see your projects on every device.").clicked() {
                        self.pick_projects_folder();
                    }
                });
            });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui
                .button("Open Project…")
                .on_hover_text("Open a .vproj project file (Ctrl+O)")
                .clicked()
            {
                self.pick_open_project();
            }
            if ui
                .button("Open Folder…")
                .on_hover_text(
                    "Open a folder as a project; a folder of clips becomes a project in place",
                )
                .clicked()
            {
                self.pick_open_folder();
            }
        });
        if let Some(e) = &self.browser.error {
            ui.add_space(10.0);
            ui.colored_label(Color32::LIGHT_RED, e);
        }
        ui.add_space(18.0);
        for line in [
            "Each project is a folder. Its media lives inside it, in videos, images and audio, and the edit is a readable .vproj file (plain JSON) next to them.",
            "Imported files are copied in, so the folder has everything. Sync it (Syncthing, Dropbox, a USB stick) and open it on any computer.",
            "Changes save automatically and show up on your other devices when they sync.",
        ] {
            ui.label(RichText::new(line).small().color(theme::TEXT_DIM));
            ui.add_space(4.0);
        }
    }

    fn browser_list(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Projects")
                    .strong()
                    .size(15.0)
                    .color(theme::TEXT),
            );
            ui.label(
                RichText::new(library::display_path(&self.settings.projects_folder))
                    .small()
                    .color(theme::TEXT_DIM),
            );
        });
        ui.add_space(8.0);
        self.browser.rows.clear();
        if self.browser.list.is_empty() {
            ui.add_space(30.0);
            ui.label(
                RichText::new("No projects yet. Create one on the left.").color(theme::TEXT_DIM),
            );
            return;
        }
        let mut open = None;
        let mut forget = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for e in self.browser.list.clone() {
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
                    self.browser.rows.push((e.path.clone(), rect));
                    let p = ui.painter_at(rect);
                    p.rect_filled(
                        rect,
                        4.0,
                        if resp.hovered() {
                            theme::PANEL_HI
                        } else {
                            theme::PANEL
                        },
                    );
                    p.text(
                        rect.left_top() + vec2(14.0, 14.0),
                        Align2::LEFT_CENTER,
                        &e.name,
                        FontId::proportional(14.0),
                        theme::TEXT,
                    );
                    let folder = e
                        .path
                        .parent()
                        .map(library::display_path)
                        .unwrap_or_default();
                    p.text(
                        rect.left_bottom() + vec2(14.0, -12.0),
                        Align2::LEFT_CENTER,
                        super::truncate(&folder, 80),
                        FontId::proportional(11.0),
                        theme::TEXT_DIM,
                    );
                    p.text(
                        rect.right_center() - vec2(14.0, 0.0),
                        Align2::RIGHT_CENTER,
                        ago(e.modified),
                        FontId::proportional(11.5),
                        theme::TEXT_DIM,
                    );
                    if resp.hovered() {
                        p.rect_stroke(
                            rect,
                            4.0,
                            Stroke::new(1.0, theme::BORDER),
                            StrokeKind::Inside,
                        );
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        open = Some(e.path.clone());
                    }
                    resp.context_menu(|ui| {
                        if super::menu_item(ui, "Open", "") {
                            open = Some(e.path.clone());
                        }
                        if super::menu_item(ui, "Show in Folder", "") {
                            library::reveal(&e.path);
                        }
                        if self.settings.recent.contains(&e.path)
                            && super::menu_item(ui, "Remove from Recent", "")
                        {
                            forget = Some(e.path.clone());
                        }
                    });
                    ui.add_space(4.0);
                }
            });
        if let Some(p) = forget {
            self.settings.recent.retain(|r| *r != p);
            self.settings.save();
            self.browser.refresh_now();
        }
        if let Some(p) = open {
            self.request(Pending::Open(p));
        }
    }
}
