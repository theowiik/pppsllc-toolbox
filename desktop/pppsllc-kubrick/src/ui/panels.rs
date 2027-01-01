//! Media pool, effects library, viewer, inspector, and the export/settings windows.

use super::{DragPayload, EditorApp, LeftTab, PoolState, theme, truncate};
use crate::export::{self, ExportProgress, ExportStatus, Quality, VideoCodec};
use crate::library;
use crate::model::{
    Anim, Blend, Clip, ClipSource, ColorAdjust, Ease, Effect, EffectKind, FPS_PRESETS, FontFace,
    MediaKind, Param, TextAlign, TextStyle, TrackKind, TransitionKind,
};
use egui::{
    Align2, Color32, FontId, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};
use pppsllc_common::widgets::{TransportIcon, section, shortcuts_grid, transport_button};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Built-in title presets: name, style, and position as fractions of the frame size.
pub fn title_presets() -> Vec<(&'static str, TextStyle, (f32, f32))> {
    vec![
        ("Text", TextStyle::default(), (0.0, 0.0)),
        (
            "Big Title",
            TextStyle {
                text: "BIG TITLE".into(),
                font: FontFace::Display,
                size: 150.0,
                outline: 0.0,
                shadow: true,
                ..TextStyle::default()
            },
            (0.0, -0.05),
        ),
        (
            "Lower Third",
            TextStyle {
                text: "Name Surname\nTitle or role".into(),
                font: FontFace::SansBold,
                size: 54.0,
                align: TextAlign::Left,
                shadow: false,
                background: true,
                background_color: [12, 12, 16, 190],
                ..TextStyle::default()
            },
            (-0.27, 0.3),
        ),
        (
            "Subtitle",
            TextStyle {
                text: "Subtitle text".into(),
                font: FontFace::Sans,
                size: 52.0,
                shadow: false,
                outline: 3.0,
                ..TextStyle::default()
            },
            (0.0, 0.4),
        ),
        (
            "Headline",
            TextStyle {
                text: "HEADLINE".into(),
                font: FontFace::Condensed,
                size: 120.0,
                color: [255, 214, 64, 255],
                outline: 4.0,
                shadow: true,
                ..TextStyle::default()
            },
            (0.0, 0.0),
        ),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResChoice {
    Project,
    H2160,
    H1440,
    H1080,
    H720,
    H480,
}

impl ResChoice {
    const ALL: [ResChoice; 6] = [
        ResChoice::Project,
        ResChoice::H2160,
        ResChoice::H1440,
        ResChoice::H1080,
        ResChoice::H720,
        ResChoice::H480,
    ];

    fn size(self, pw: u32, ph: u32) -> (u32, u32) {
        let h = match self {
            ResChoice::Project => return (pw, ph),
            ResChoice::H2160 => 2160,
            ResChoice::H1440 => 1440,
            ResChoice::H1080 => 1080,
            ResChoice::H720 => 720,
            ResChoice::H480 => 480,
        };
        // Keep the project aspect; the short side gets the preset size.
        if pw >= ph {
            let w = (h as f64 * pw as f64 / ph as f64).round() as u32;
            (w & !1, h)
        } else {
            let w = h;
            let hh = (w as f64 * ph as f64 / pw as f64).round() as u32;
            (w, hh & !1)
        }
    }

    fn label(self, pw: u32, ph: u32) -> String {
        let (w, h) = self.size(pw, ph);
        match self {
            ResChoice::Project => format!("Project ({w}×{h})"),
            _ => format!("{w}×{h}"),
        }
    }
}

pub struct ExportUi {
    pub open: bool,
    pub path: String,
    pub codec: Option<VideoCodec>,
    pub quality: Quality,
    pub res: ResChoice,
    pub use_marks: bool,
    pub audio: bool,
    pub job: Option<Arc<ExportProgress>>,
}

impl Default for ExportUi {
    fn default() -> Self {
        Self {
            open: false,
            path: String::new(),
            codec: None,
            quality: Quality::Standard,
            res: ResChoice::Project,
            use_marks: false,
            audio: true,
            job: None,
        }
    }
}

fn secs_edit(ui: &mut Ui, frames: &mut i64, fps: crate::model::Fps, max: i64) -> egui::Response {
    let mut s = fps.secs(*frames);
    let r = ui.add(
        egui::DragValue::new(&mut s)
            .speed(0.02)
            .range(0.0..=fps.secs(max.max(0)))
            .max_decimals(2)
            .suffix(" s"),
    );
    if r.changed() {
        *frames = fps.frames_round(s).clamp(0, max.max(0));
    }
    r
}

/// The keyframe diamond: filled on a keyframe, outlined on an animated value, dim otherwise.
fn key_button(ui: &mut Ui, on_key: bool, animated: bool, enabled: bool) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), sense);
    let p = ui.painter_at(rect);
    if resp.hovered() && enabled {
        p.rect_filled(rect, 3.0, theme::PANEL_HI);
    }
    let c = rect.center();
    let r = 5.0;
    let pts = vec![
        c + vec2(0.0, -r),
        c + vec2(r, 0.0),
        c + vec2(0.0, r),
        c + vec2(-r, 0.0),
    ];
    let color = if !enabled {
        theme::BORDER
    } else if on_key {
        theme::ACCENT
    } else if animated {
        theme::TEXT
    } else {
        theme::TEXT_DIM
    };
    if on_key {
        p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    } else {
        p.add(Shape::closed_line(pts, Stroke::new(1.3, color)));
    }
    resp
}

/// Small ◀ / ▶ buttons that jump between keyframes.
fn arrow_button(ui: &mut Ui, left: bool, enabled: bool) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(12.0, 18.0), sense);
    let p = ui.painter_at(rect);
    let c = rect.center();
    let d = if left { -3.5 } else { 3.5 };
    let color = if !enabled {
        theme::BORDER
    } else if resp.hovered() {
        theme::TEXT
    } else {
        theme::TEXT_DIM
    };
    p.add(Shape::convex_polygon(
        vec![c + vec2(d, 0.0), c + vec2(-d, -4.0), c + vec2(-d, 4.0)],
        color,
        Stroke::NONE,
    ));
    enabled && resp.clicked()
}

fn lin_to_db(v: f32) -> f32 {
    if v <= 0.001 { -60.0 } else { 20.0 * v.log10() }
}

fn db_to_lin(db: f32) -> f32 {
    if db <= -59.9 {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

impl EditorApp {
    // -----------------------------------------------------------------------------------------
    // Left panel

    pub(super) fn left_panel(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, theme::HEADER);
        let mut tabs = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(6.0, 3.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        for (tab, name) in [
            (LeftTab::Media, "Media Pool"),
            (LeftTab::Timelines, "Timelines"),
            (LeftTab::Effects, "Effects"),
        ] {
            if tabs.selectable_label(self.left_tab == tab, name).clicked() {
                self.left_tab = tab;
                self.rename_timeline = None;
            }
        }
        match self.left_tab {
            LeftTab::Media => self.media_pool(ui),
            LeftTab::Timelines => self.timeline_browser(ui),
            LeftTab::Effects => self.effects(ui),
        }
    }

    fn import_progress(&mut self, ui: &mut Ui) {
        let (busy, done, queued, bytes_done, bytes_total, current, failed) = {
            let s = self.importer.state.lock();
            (
                s.busy(),
                s.done + s.skipped,
                s.queued,
                s.bytes_done,
                s.bytes_total,
                s.current.clone(),
                s.failed.clone(),
            )
        };
        if busy {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let frac = bytes_done as f32 / bytes_total.max(1) as f32;
                let gb = |b: u64| b as f64 / 1e9;
                ui.add(
                    egui::ProgressBar::new(frac)
                        .desired_width(ui.available_width() - 8.0)
                        .text(format!(
                            "Copying {} of {} · {:.2} / {:.2} GB",
                            (done + 1).min(queued),
                            queued,
                            gb(bytes_done),
                            gb(bytes_total)
                        )),
                )
                .on_hover_text(current.unwrap_or_default());
            });
        }
        if !failed.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.colored_label(
                    Color32::LIGHT_RED,
                    format!("{} file(s) could not be copied", failed.len()),
                )
                .on_hover_text(failed.join("\n"));
                if ui.small_button("Dismiss").clicked() {
                    self.importer.state.lock().failed.clear();
                }
            });
        }
    }

    fn timeline_browser(&mut self, ui: &mut Ui) {
        let mut ids: Vec<_> = self.project.timelines.keys().copied().collect();
        ids.push(self.project.active);
        ids.sort_unstable();
        egui::Frame::new().inner_margin(8.).show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("timeline_list")
                .show(ui, |ui| {
                    for &id in &ids {
                        ui.push_id(id, |ui| {
                            self.timeline_row(ui, id);
                        });
                    }
                    if ids.len() == 1 {
                        ui.label("Group clips with Timeline > Nest Selected Clips.");
                    }
                });
        });
    }

    fn timeline_row(&mut self, ui: &mut Ui, id: crate::model::Id) {
        let field_id = ui.make_persistent_id("edit");
        let active = id == self.project.active;
        let name = self.project.timeline_name(id);
        let tracks = if active {
            &self.project.tracks
        } else {
            &self.project.timelines[&id].tracks
        };
        let duration = self
            .fps()
            .timecode(tracks.iter().map(|t| t.end()).max().unwrap_or(0));
        if let Some((_, mut draft)) = self.rename_timeline.take_if(|(target, _)| *target == id) {
            let field = ui.add(
                egui::TextEdit::singleline(&mut draft)
                    .id(field_id)
                    .desired_width(f32::INFINITY),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let valid = !draft.trim().is_empty();
            ui.horizontal(|ui| {
                let save = ui.add_enabled(valid, egui::Button::new("Save")).clicked();
                if valid && (enter || save) {
                    if name != draft.trim() {
                        self.project.timeline_names.insert(id, draft.trim().into());
                        self.mark_edit();
                    }
                } else if !ui.button("Cancel").clicked()
                    && !ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    self.rename_timeline = Some((id, draft));
                }
            });
        } else {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 76.).max(60.);
                if ui
                    .add_sized(
                        [width, 26.],
                        egui::Button::selectable(active, &name).truncate(),
                    )
                    .on_hover_text(&name)
                    .clicked()
                    && !active
                {
                    self.open_timeline(id);
                }
                if ui.small_button("Rename").clicked() {
                    self.rename_timeline = Some((id, name));
                    ui.memory_mut(|m| m.request_focus(field_id));
                }
            });
        }
        let kind = if id == 0 { "Main" } else { "Nested" };
        ui.small(format!(
            "{kind}  ·  {duration}{}",
            if active { "  ·  Editing" } else { "" }
        ));
        ui.separator();
    }

    fn media_pool(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add_space(6.);
            if ui
                .button("+ Import")
                .on_hover_text("Copy media files into the project (Ctrl+I)")
                .clicked()
            {
                self.pick_import_files();
            }
            if ui
                .button("Folder")
                .on_hover_text("Show the project folder. Files you put in it appear here.")
                .clicked()
            {
                library::open_path(&self.project.root);
            }
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(
                RichText::new(tail_path(&self.project.root))
                    .small()
                    .color(theme::TEXT_DIM),
            )
            .on_hover_text(format!(
                "{}\nEverything in this folder is in the media pool.",
                self.project.root.display()
            ));
        });
        self.import_progress(ui);
        if self.pool.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                if !self.scanned {
                    ui.spinner();
                    return;
                }
                ui.label(RichText::new("No media yet").size(16.0).color(theme::TEXT_DIM));
                ui.add_space(10.0);
                if ui
                    .add(egui::Button::new(RichText::new("+  Import Media…").size(14.0)).min_size(vec2(220.0, 34.0)))
                    .clicked()
                {
                    self.pick_import_files();
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new("or drop files and folders on the window.\nThey are copied into the project folder.")
                        .small()
                        .color(theme::TEXT_DIM),
                );
            });
            return;
        }
        let mut append = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);
                let avail = ui.available_width() - 12.0;
                let cols = ((avail + 8.0) / 138.0).floor().max(1.0) as usize;
                let tile_w = ((avail - (cols as f32 - 1.0) * 8.0) / cols as f32).floor();
                let tile_h = tile_w * 9.0 / 16.0 + 22.0;
                let n = self.pool.len();
                let mut i = 0;
                while i < n {
                    let bin = self.pool[i].bin.clone();
                    let count = self.pool[i..].iter().take_while(|p| p.bin == bin).count();
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        let title = if bin.is_empty() {
                            "Project folder"
                        } else {
                            bin.as_str()
                        };
                        ui.label(RichText::new(title).small().strong().color(theme::TEXT_DIM));
                        ui.label(
                            RichText::new(format!("{count}"))
                                .small()
                                .color(theme::BORDER),
                        );
                    });
                    let end = i + count;
                    while i < end {
                        ui.horizontal(|ui| {
                            ui.add_space(6.0);
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for _ in 0..cols {
                                if i >= end {
                                    break;
                                }
                                if let Some(rel) = self.media_tile(ui, i, tile_w, tile_h) {
                                    append = Some(rel);
                                }
                                i += 1;
                            }
                        });
                        ui.add_space(4.0);
                    }
                    ui.add_space(6.0);
                }
                ui.add_space(8.0);
            });
        if let Some(rel) = append {
            self.append_media(&rel);
        }
    }

    /// One media pool tile. Returns a file to append to the timeline.
    fn media_tile(&mut self, ui: &mut Ui, idx: usize, w: f32, h: f32) -> Option<String> {
        let item = self.pool[idx].clone();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click_and_drag());
        self.tile_rects.insert(item.rel.clone(), rect);
        let selected = self.pool_selected.as_deref() == Some(item.rel.as_str());
        let p = ui.painter_at(rect);
        let bg = if selected {
            Color32::from_rgb(0x3a, 0x34, 0x2c)
        } else if resp.hovered() {
            theme::PANEL_HI
        } else {
            Color32::from_rgb(0x25, 0x25, 0x2a)
        };
        p.rect_filled(rect, 4.0, bg);
        let thumb = Rect::from_min_size(
            rect.min + vec2(3.0, 3.0),
            vec2(w - 6.0, w * 9.0 / 16.0 - 6.0),
        );
        p.rect_filled(thumb, 2.0, theme::PANEL_DARK);
        let info = item.info().cloned();
        if let Some(tex) = self.thumbs.get(&item.rel) {
            let [tw, th] = tex.resolution();
            let (fw, fh) = crate::decode::fit_size(
                tw as u32,
                th as u32,
                thumb.width() as u32,
                thumb.height() as u32,
            );
            let r = Rect::from_center_size(thumb.center(), vec2(fw as f32, fh as f32));
            p.image(
                tex.id(),
                r,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else if info.as_ref().is_some_and(|i| i.kind == MediaKind::Audio) {
            if let Some(peaks) = self.waves.get(&item.rel) {
                let n = thumb.width() as usize;
                let step = (peaks.len() as f32 / n as f32).max(1.0);
                for x in 0..n {
                    let i0 = (x as f32 * step) as usize;
                    let i1 = ((x + 1) as f32 * step) as usize;
                    let pk = peaks[i0.min(peaks.len().saturating_sub(1))
                        ..i1.min(peaks.len()).max(i0.min(peaks.len()))]
                        .iter()
                        .fold(0f32, |m, v| m.max(*v));
                    let hh = (pk * thumb.height() * 0.45).max(0.5);
                    let xx = thumb.left() + x as f32;
                    p.vline(
                        xx,
                        thumb.center().y - hh..=thumb.center().y + hh,
                        Stroke::new(1.0, Color32::from_rgb(0x6f, 0xc2, 0x8f)),
                    );
                }
            } else {
                p.text(
                    thumb.center(),
                    Align2::CENTER_CENTER,
                    "♪",
                    FontId::proportional(28.0),
                    theme::TEXT_DIM,
                );
            }
        } else {
            let mark = if matches!(item.state, PoolState::Failed(_)) {
                "⚠"
            } else {
                "…"
            };
            p.text(
                thumb.center(),
                Align2::CENTER_CENTER,
                mark,
                FontId::proportional(20.0),
                theme::TEXT_DIM,
            );
        }
        // Badges.
        if let Some(info) = &info {
            let badge = match info.kind {
                MediaKind::Image => "IMG".to_string(),
                _ => short_duration(info.duration),
            };
            let galley = p.layout_no_wrap(badge, FontId::monospace(10.0), Color32::WHITE);
            let br = Rect::from_min_size(
                pos2(
                    thumb.right() - galley.size().x - 8.0,
                    thumb.bottom() - galley.size().y - 6.0,
                ),
                galley.size() + vec2(6.0, 3.0),
            );
            p.rect_filled(br, 2.0, Color32::from_black_alpha(170));
            p.galley(br.min + vec2(3.0, 1.5), galley, Color32::WHITE);
            if info.kind == MediaKind::Video && !info.has_audio {
                p.text(
                    thumb.left_bottom() + vec2(5.0, -9.0),
                    Align2::LEFT_CENTER,
                    "🔇",
                    FontId::proportional(10.0),
                    Color32::WHITE,
                );
            }
        }
        let used = self.project.used_media().contains(item.rel.as_str());
        if used {
            p.circle_filled(thumb.left_top() + vec2(8.0, 8.0), 4.0, theme::ACCENT);
        }
        let max_chars = ((w - 10.0) / 6.2) as usize;
        p.text(
            pos2(rect.left() + 5.0, rect.bottom() - 10.0),
            Align2::LEFT_CENTER,
            truncate(&item.name, max_chars),
            FontId::proportional(11.5),
            if selected {
                Color32::WHITE
            } else {
                theme::TEXT
            },
        );
        if selected {
            p.rect_stroke(
                rect,
                4.0,
                Stroke::new(1.5, theme::SELECT),
                StrokeKind::Inside,
            );
        }

        let mut action = None;
        if resp.drag_started() && info.is_some() {
            egui::DragAndDrop::set_payload(ui.ctx(), DragPayload::Media(item.rel.clone()));
            self.pool_selected = Some(item.rel.clone());
        }
        if resp.clicked() {
            self.pool_selected = Some(item.rel.clone());
        }
        if resp.double_clicked() && info.is_some() {
            action = Some(item.rel.clone());
        }
        let resp = resp.on_hover_ui(|ui| {
            ui.label(RichText::new(&item.name).strong());
            match (&item.state, &info) {
                (PoolState::Probing, _) => {
                    ui.label("Reading…");
                }
                (PoolState::Failed(e), _) => {
                    ui.colored_label(Color32::LIGHT_RED, format!("Can't read this file: {e}"));
                }
                (_, Some(info)) => {
                    match info.kind {
                        MediaKind::Video => {
                            ui.label(format!(
                                "{}×{} · {:.2} fps · {}",
                                info.width, info.height, info.fps, info.video_codec
                            ));
                        }
                        MediaKind::Image => {
                            ui.label(format!("{}×{} still image", info.width, info.height));
                        }
                        MediaKind::Audio => {}
                    }
                    if info.has_audio {
                        ui.label(format!(
                            "Audio: {} · {} Hz · {} ch",
                            info.audio_codec, info.audio_rate, info.audio_channels
                        ));
                    }
                    if info.kind != MediaKind::Image {
                        ui.label(format!("Duration: {}", short_duration(info.duration)));
                    }
                }
                _ => {}
            }
            ui.label(RichText::new(&item.rel).small().color(theme::TEXT_DIM));
            ui.label(
                RichText::new("Drag to the timeline, or double-click to append")
                    .small()
                    .color(theme::TEXT_DIM),
            );
        });
        resp.context_menu(|ui| {
            if info.is_some() && super::menu_item(ui, "Append to Timeline", "Double-click") {
                action = Some(item.rel.clone());
            }
            if super::menu_item(ui, "Show in Folder", "") {
                library::reveal(&self.project.media_path(&item.rel));
            }
        });
        action
    }

    fn effects(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
                    section(ui, "Video Transitions");
                    for kind in TransitionKind::ALL {
                        let r = effect_row(ui, transition_icon(kind), kind.name(), theme::PANEL_HI);
                        self.effect_rects.insert(kind.name().to_string(), r.rect);
                        if r.drag_started() {
                            egui::DragAndDrop::set_payload(ui.ctx(), DragPayload::Transition(kind));
                        }
                        if r.double_clicked() {
                            self.add_transition_near_playhead(kind);
                        }
                        r.on_hover_text("Drag onto a cut between two clips, or onto a clip edge to fade it. Double-click: add at the cut nearest the playhead.");
                    }
                    section(ui, "Titles");
                    for (i, (name, _, _)) in title_presets().iter().enumerate() {
                        let r = effect_row(ui, "T", name, theme::TITLE.gamma_multiply(0.6));
                        if r.drag_started() {
                            egui::DragAndDrop::set_payload(ui.ctx(), DragPayload::Title(i));
                        }
                        if r.double_clicked() {
                            self.add_title_at_playhead(i);
                        }
                        r.on_hover_text("Drag onto a video track, or double-click to add at the playhead");
                    }
                    section(ui, "Generators");
                    let r = effect_row(ui, "■", "Solid Color", theme::SOLID.gamma_multiply(0.6));
                    if r.drag_started() {
                        egui::DragAndDrop::set_payload(ui.ctx(), DragPayload::Solid);
                    }
                    r.on_hover_text("Drag onto a video track");
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Tip: Ctrl+T adds a cross dissolve at the cut nearest the playhead.")
                            .small()
                            .color(theme::TEXT_DIM),
                    );
                });
            });
    }

    // -----------------------------------------------------------------------------------------
    // Viewer

    pub(super) fn viewer(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let header = Rect::from_min_size(full.min, vec2(full.width(), 30.0));
        let transport = Rect::from_min_max(pos2(full.left(), full.bottom() - 46.0), full.max);
        let area = Rect::from_min_max(
            pos2(full.left(), header.bottom()),
            pos2(full.right(), transport.top()),
        )
        .shrink(10.0);
        let painter = ui.painter_at(full);
        painter.rect_filled(header, 0.0, theme::HEADER);
        painter.text(
            header.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            format!("Timeline – {}", self.project.name),
            FontId::proportional(13.0),
            theme::TEXT,
        );
        painter.text(
            header.right_center() - vec2(12.0, 0.0),
            Align2::RIGHT_CENTER,
            self.fps().timecode(self.preview_frame()),
            FontId::monospace(15.0),
            theme::ACCENT,
        );

        // Image area.
        let (pw, ph) = (
            self.project.settings.width as f32,
            self.project.settings.height as f32,
        );
        let s = (area.width() / pw).min(area.height() / ph).max(0.01);
        let img = Rect::from_center_size(area.center(), vec2(pw * s, ph * s));
        self.viewer_rect = img;
        let ppp = ui.ctx().pixels_per_point();
        let want = crate::render::preview_size(
            &self.project,
            ((img.width() * ppp) as u32).clamp(64, 2560),
            ((img.height() * ppp) as u32).clamp(36, 2560),
        );
        if want != self.preview_size {
            self.preview_size = want;
            self.engine.set_size(want.0, want.1);
        }
        painter.rect_filled(img, 0.0, Color32::BLACK);
        if let Some(t) = &self.viewer_tex {
            painter.image(
                t.id(),
                img,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.rect_stroke(
            img,
            0.0,
            Stroke::new(1.0, theme::BORDER),
            StrokeKind::Outside,
        );

        // Drag in the viewer moves the selected clip (adding a keyframe when it's animated).
        let resp = ui.interact(img, ui.scope_id().with("viewer"), Sense::click_and_drag());
        let movable = self.single_visual_clip();
        if movable.is_some() && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }
        if resp.dragged()
            && let Some(id) = movable
        {
            let d = resp.drag_delta() / s;
            let playhead = self.playhead;
            if d != egui::Vec2::ZERO
                && let Some(c) = self.project.clip_mut(id)
            {
                let lf = c.local_frame(playhead);
                let x = c.props.x.at(lf as f64) + d.x;
                let y = c.props.y.at(lf as f64) + d.y;
                c.props.x.set(lf, x);
                c.props.y.set(lf, y);
                self.mark_edit();
            }
        }
        if resp.double_clicked() {
            self.toggle_play();
        }
        if self.project.is_empty() {
            painter.text(
                img.center(),
                Align2::CENTER_CENTER,
                if self.pool.is_empty() {
                    "Import media to begin"
                } else {
                    "Empty timeline"
                },
                FontId::proportional(16.0),
                theme::TEXT_DIM,
            );
        }

        // Transport.
        painter.rect_filled(transport, 0.0, theme::PANEL);
        let mut t = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(transport.shrink2(vec2(12.0, 8.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let fps = self.fps();
        t.label(
            RichText::new(fps.timecode(self.project.duration()))
                .monospace()
                .color(theme::TEXT_DIM),
        )
        .on_hover_text("Timeline duration");
        let total = 32.0 * 5.0 + 4.0 * 6.0;
        let left_pad =
            (transport.width() / 2.0 - total / 2.0 - t.min_rect().width() - 12.0).max(4.0);
        t.add_space(left_pad);
        let b = |ui: &mut Ui, icon: TransportIcon, active: bool, tip: &str| {
            transport_button(ui, icon, active)
                .on_hover_text(tip)
                .clicked()
        };
        if b(&mut t, TransportIcon::ToStart, false, "Go to start (Home)") {
            self.stop_playback();
            self.set_playhead(0);
        }
        if b(&mut t, TransportIcon::StepBack, false, "Previous frame (←)") {
            self.step(-1);
        }
        if b(
            &mut t,
            TransportIcon::Play,
            self.playing,
            "Play / pause (Space)",
        ) {
            self.toggle_play();
        }
        if b(&mut t, TransportIcon::StepForward, false, "Next frame (→)") {
            self.step(1);
        }
        if b(&mut t, TransportIcon::ToEnd, false, "Go to end (End)") {
            self.stop_playback();
            self.set_playhead(self.project.duration());
        }
        t.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (iw, ih) = self.preview_size;
            ui.label(
                RichText::new(format!("{}×{}", iw, ih))
                    .small()
                    .color(theme::TEXT_DIM),
            )
            .on_hover_text("Preview resolution (follows the viewer size)");
        });
    }

    /// The selected clip if exactly one video-track clip is selected and visible now.
    fn single_visual_clip(&self) -> Option<crate::model::Id> {
        if self.selection.clips.len() > 2 {
            return None;
        }
        self.selection.clips.iter().copied().find(|&id| {
            self.project.clip_track(id).is_some_and(|t| {
                self.project.tracks[t].kind == TrackKind::Video && !self.project.tracks[t].locked
            }) && self.project.clip(id).is_some_and(|c| {
                c.contains(self.playhead) && !matches!(c.source, ClipSource::Solid { .. })
            })
        })
    }

    // -----------------------------------------------------------------------------------------
    // Inspector

    pub(super) fn inspector(&mut self, ui: &mut Ui) {
        theme::panel_header(ui, "Inspector", |_| {});
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if let Some(id) = self.selection.transition {
                            self.transition_inspector(ui, id);
                        } else if self.selection.clips.len() == 1 {
                            let id = *self.selection.clips.iter().next().unwrap();
                            self.clip_inspector(ui, id);
                        } else if self.selection.clips.len() == 2
                            && let Some(&first) = self.selection.clips.iter().next()
                            && self.project.linked_group(first).len() == 2
                            && self
                                .selection
                                .clips
                                .iter()
                                .all(|id| self.project.linked_group(first).contains(id))
                        {
                            // A linked video+audio pair: show the video clip, then its audio.
                            let mut ids: Vec<_> = self.selection.clips.iter().copied().collect();
                            ids.sort_by_key(|id| {
                                self.project
                                    .clip_track(*id)
                                    .map(|t| self.project.tracks[t].kind == TrackKind::Audio)
                            });
                            for id in ids {
                                self.clip_inspector(ui, id);
                                ui.add_space(10.0);
                            }
                        } else if !self.selection.clips.is_empty() {
                            ui.add_space(8.0);
                            ui.label(format!("{} clips selected", self.selection.clips.len()));
                            ui.add_space(6.0);
                            if ui.button("Delete").clicked() {
                                self.delete_selection(false);
                            }
                            if ui.button("Ripple Delete").clicked() {
                                self.delete_selection(true);
                            }
                        } else {
                            self.project_summary(ui);
                        }
                    });
            });
    }

    fn project_summary(&mut self, ui: &mut Ui) {
        section(ui, "Project");
        let s = self.project.settings.clone();
        egui::Grid::new("proj")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Resolution").color(theme::TEXT_DIM));
                ui.label(format!("{}×{}", s.width, s.height));
                ui.end_row();
                ui.label(RichText::new("Frame rate").color(theme::TEXT_DIM));
                ui.label(format!("{} fps", s.fps.label()));
                ui.end_row();
                ui.label(RichText::new("Duration").color(theme::TEXT_DIM));
                ui.label(s.fps.timecode(self.project.duration()));
                ui.end_row();
                ui.label(RichText::new("Media").color(theme::TEXT_DIM));
                ui.label(format!("{} files", self.pool.len()));
                ui.end_row();
                ui.label(RichText::new("Folder").color(theme::TEXT_DIM));
                ui.label(truncate(&library::display_path(&self.project.root), 30))
                    .on_hover_text(self.project.root.display().to_string());
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Project Settings…").clicked() {
                self.show_settings = true;
            }
            if ui.button("Show Folder").clicked() {
                library::open_path(&self.project.root);
            }
        });
        let offline: Vec<String> = self
            .project
            .used_media()
            .into_iter()
            .filter(|r| self.is_offline(r))
            .map(String::from)
            .collect();
        if !offline.is_empty() {
            section(ui, "Offline media");
            ui.label(
                RichText::new("These files are used on the timeline but aren't in the project folder. If another device is still syncing, they appear when it's done.")
                    .small()
                    .color(theme::TEXT_DIM),
            );
            for r in offline.iter().take(12) {
                ui.label(
                    RichText::new(r)
                        .small()
                        .color(Color32::from_rgb(230, 110, 110)),
                );
            }
        }
        section(ui, "Getting started");
        for line in [
            "1. Import media (Ctrl+I) or drop files on the window. They are copied into the project folder.",
            "2. Drag clips onto the timeline.",
            "3. Cut with the blade (B) or Ctrl+B.",
            "4. Drag transitions and titles from Effects.",
            "5. Animate with keyframes: the diamond buttons in the inspector.",
            "6. Export with Ctrl+E.",
        ] {
            ui.label(RichText::new(line).color(theme::TEXT_DIM));
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new("Select a clip to edit its properties here.")
                .small()
                .color(theme::TEXT_DIM),
        );
    }

    fn transition_inspector(&mut self, ui: &mut Ui, id: crate::model::Id) {
        let Some(orig) = self.project.clip(id).cloned() else {
            return;
        };
        let Some(mut tr) = orig.transition_in else {
            return;
        };
        let is_audio = self
            .project
            .clip_track(id)
            .is_some_and(|t| self.project.tracks[t].kind == TrackKind::Audio);
        section(
            ui,
            if is_audio {
                "Audio Cross Fade"
            } else {
                "Transition"
            },
        );
        let fps = self.fps();
        egui::Grid::new("tr")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                if !is_audio {
                    ui.label(RichText::new("Type").color(theme::TEXT_DIM));
                    egui::ComboBox::from_id_salt("tr-kind")
                        .selected_text(tr.kind.name())
                        .show_ui(ui, |ui| {
                            for k in TransitionKind::ALL {
                                ui.selectable_value(&mut tr.kind, k, k.name());
                            }
                        });
                    ui.end_row();
                }
                ui.label(RichText::new("Duration").color(theme::TEXT_DIM));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut tr.duration)
                            .range(2..=fps.nominal() * 30)
                            .suffix(" fr"),
                    );
                    ui.label(
                        RichText::new(format!("{:.2} s", fps.secs(tr.duration)))
                            .color(theme::TEXT_DIM),
                    );
                });
                ui.end_row();
            });
        if Some(tr) != orig.transition_in
            && let Some(c) = self.project.clip_mut(id)
        {
            c.transition_in = Some(tr);
            self.project.validate();
            self.mark_edit();
        }
        ui.add_space(10.0);
        if ui.button("Delete Transition").clicked() {
            self.delete_selection(false);
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Centred on the cut. Drag its edges in the timeline to change the length.",
            )
            .small()
            .color(theme::TEXT_DIM),
        );
    }

    /// One animatable property in a three-column grid: name, value, keyframe buttons.
    #[allow(clippy::too_many_arguments)]
    fn anim_row(
        &mut self,
        ui: &mut Ui,
        c: &mut Clip,
        param: Param,
        label: &str,
        inside: bool,
        lf: i64,
        editor: impl FnOnce(&mut Ui, &mut f32) -> egui::Response,
    ) {
        ui.label(RichText::new(label).color(theme::TEXT_DIM));
        let anim = c.props.get_mut(param);
        let animated = anim.is_animated();
        let mut v = anim.at(lf as f64);
        // An animated value can only be changed at a frame inside the clip.
        let r = ui
            .add_enabled_ui(inside || !animated, |ui| editor(ui, &mut v))
            .inner;
        if r.changed() {
            anim.set(lf, v);
        }
        let on_key = anim.key_index(lf).is_some();
        let prev = anim
            .keys
            .iter()
            .rev()
            .find(|k| k.frame < lf)
            .map(|k| k.frame);
        let next = anim.keys.iter().find(|k| k.frame > lf).map(|k| k.frame);
        let mut jump = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if arrow_button(ui, true, animated && prev.is_some()) {
                jump = prev;
            }
            let tip = if !inside {
                "Move the playhead over the clip to add keyframes"
            } else if on_key {
                "Remove this keyframe (right-click: easing)"
            } else if animated {
                "Add a keyframe here"
            } else {
                "Animate: add a keyframe here, then change the value at another frame"
            };
            let kb = key_button(ui, on_key, animated, inside).on_hover_text(tip);
            self.key_rects.insert((c.id, param), kb.rect);
            if kb.clicked() {
                anim.toggle_key(lf);
            }
            if on_key {
                kb.context_menu(|ui| {
                    let cur = anim.keys[anim.key_index(lf).unwrap()].ease;
                    for e in Ease::ALL {
                        if ui.radio(cur == e, e.name()).clicked() {
                            anim.set_ease(lf, e);
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("Remove All Keyframes").clicked() {
                        anim.clear_keys(lf);
                        ui.close();
                    }
                });
            }
            if arrow_button(ui, false, animated && next.is_some()) {
                jump = next;
            }
        });
        ui.end_row();
        if let Some(local) = jump {
            self.stop_playback();
            self.set_playhead(c.timeline_frame(local));
        }
    }

    fn clip_inspector(&mut self, ui: &mut Ui, id: crate::model::Id) {
        let Some(orig) = self.project.clip(id).cloned() else {
            return;
        };
        let Some(ti) = self.project.clip_track(id) else {
            return;
        };
        let kind = self.project.tracks[ti].kind;
        let fps = self.fps();
        let mut c = orig.clone();
        let name = self.project.clip_name(&c);
        let kind_label = match (&c.source, kind) {
            (_, TrackKind::Audio) => "Audio clip",
            (ClipSource::Media { .. }, _) => "Video clip",
            (ClipSource::Timeline { .. }, _) => "Timeline",
            (ClipSource::Text(_), _) => "Text",
            (ClipSource::Solid { .. }, _) => "Solid color",
        };
        ui.add_space(6.0);
        ui.label(RichText::new(truncate(&name, 40)).strong().size(14.0));
        ui.label(
            RichText::new(format!(
                "{kind_label} on {} · {} – {}",
                self.project.track_label(ti),
                fps.timecode(c.start),
                fps.timecode(c.end())
            ))
            .small()
            .color(theme::TEXT_DIM),
        );
        let inside = c.contains(self.playhead);
        let lf = c.local_frame(self.playhead);

        if let ClipSource::Text(style) = &mut c.source {
            section(ui, "Text");
            ui.add(
                egui::TextEdit::multiline(&mut style.text)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            egui::Grid::new("text")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Font").color(theme::TEXT_DIM));
                    egui::ComboBox::from_id_salt("font")
                        .selected_text(style.font.name())
                        .show_ui(ui, |ui| {
                            for f in FontFace::ALL {
                                ui.selectable_value(&mut style.font, f, f.name());
                            }
                        });
                    ui.end_row();
                    ui.label(RichText::new("Size").color(theme::TEXT_DIM));
                    ui.add(
                        egui::DragValue::new(&mut style.size)
                            .range(4.0..=600.0)
                            .speed(0.5),
                    );
                    ui.end_row();
                    ui.label(RichText::new("Color").color(theme::TEXT_DIM));
                    color_edit(ui, &mut style.color);
                    ui.end_row();
                    ui.label(RichText::new("Align").color(theme::TEXT_DIM));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut style.align, TextAlign::Left, "Left");
                        ui.selectable_value(&mut style.align, TextAlign::Center, "Center");
                        ui.selectable_value(&mut style.align, TextAlign::Right, "Right");
                    });
                    ui.end_row();
                    ui.label(RichText::new("Outline").color(theme::TEXT_DIM));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut style.outline)
                                .range(0.0..=40.0)
                                .speed(0.1),
                        );
                        color_edit(ui, &mut style.outline_color);
                    });
                    ui.end_row();
                    ui.label(RichText::new("Shadow").color(theme::TEXT_DIM));
                    ui.checkbox(&mut style.shadow, "");
                    ui.end_row();
                    ui.label(RichText::new("Background").color(theme::TEXT_DIM));
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut style.background, "");
                        if style.background {
                            color_edit(ui, &mut style.background_color);
                        }
                    });
                    ui.end_row();
                });
        }
        if let ClipSource::Solid { color } = &mut c.source {
            section(ui, "Color");
            color_edit(ui, color);
        }

        if kind == TrackKind::Video {
            if !matches!(c.source, ClipSource::Solid { .. }) {
                section(ui, "Transform");
                egui::Grid::new(("xf", id))
                    .num_columns(3)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        self.anim_row(ui, &mut c, Param::Zoom, "Zoom", inside, lf, |ui, v| {
                            ui.add(
                                egui::DragValue::new(v)
                                    .range(0.05..=8.0)
                                    .speed(0.005)
                                    .fixed_decimals(3),
                            )
                        });
                        self.anim_row(ui, &mut c, Param::X, "Position X", inside, lf, |ui, v| {
                            ui.add(egui::DragValue::new(v).speed(1.0).fixed_decimals(0))
                        });
                        self.anim_row(ui, &mut c, Param::Y, "Position Y", inside, lf, |ui, v| {
                            ui.add(egui::DragValue::new(v).speed(1.0).fixed_decimals(0))
                        });
                        self.anim_row(
                            ui,
                            &mut c,
                            Param::Rotation,
                            "Rotation",
                            inside,
                            lf,
                            |ui, v| {
                                ui.add(
                                    egui::DragValue::new(v)
                                        .speed(0.5)
                                        .fixed_decimals(1)
                                        .suffix("°"),
                                )
                            },
                        );
                    });
                if ui.small_button("Reset Transform").clicked() {
                    c.props.zoom = Anim::constant(1.0);
                    c.props.x = Anim::constant(0.0);
                    c.props.y = Anim::constant(0.0);
                    c.props.rotation = Anim::constant(0.0);
                }
            }
            section(ui, "Composite");
            egui::Grid::new(("comp", id))
                .num_columns(3)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    self.anim_row(
                        ui,
                        &mut c,
                        Param::Opacity,
                        "Opacity",
                        inside,
                        lf,
                        |ui, v| {
                            let mut pct = *v * 100.0;
                            let r = ui.add(
                                egui::Slider::new(&mut pct, 0.0..=100.0)
                                    .suffix("%")
                                    .fixed_decimals(0),
                            );
                            r.widget_info(|| egui::WidgetInfo::slider(true, pct as f64, "Opacity"));
                            if r.changed() {
                                *v = pct / 100.0;
                            }
                            r
                        },
                    );
                    ui.label(RichText::new("Blend").color(theme::TEXT_DIM));
                    egui::ComboBox::from_id_salt(("blend", id))
                        .selected_text(c.props.blend.name())
                        .show_ui(ui, |ui| {
                            for b in Blend::ALL {
                                ui.selectable_value(&mut c.props.blend, b, b.name());
                            }
                        });
                    ui.end_row();
                });
            color_section(ui, id, &mut c.props.color);
            effects_section(ui, id, &mut c.props.effects, inside, lf);
        } else {
            section(ui, "Audio");
            egui::Grid::new(("aud", id))
                .num_columns(3)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    self.anim_row(ui, &mut c, Param::Volume, "Volume", inside, lf, |ui, v| {
                        let mut db = lin_to_db(*v);
                        let r = ui.add(
                            egui::Slider::new(&mut db, -60.0..=12.0)
                                .suffix(" dB")
                                .fixed_decimals(1),
                        );
                        r.widget_info(|| egui::WidgetInfo::slider(true, db as f64, "Volume"));
                        if r.changed() {
                            *v = db_to_lin(db);
                        }
                        r
                    });
                    ui.label(RichText::new("Low pass").color(theme::TEXT_DIM));
                    let mut hz = c.props.low_pass.at(lf as f64);
                    let r = ui
                        .add(
                            egui::DragValue::new(&mut hz)
                                .range(0.0..=20000.0)
                                .speed(10.0)
                                .suffix(" Hz"),
                        )
                        .on_hover_text("Muffles the sound above this frequency. 0 is off.");
                    if r.changed() {
                        c.props.low_pass.set(lf, hz);
                    }
                    ui.end_row();
                });
        }
        if c.props.has_keys() || kind == TrackKind::Video {
            ui.label(
                RichText::new("The diamond adds a keyframe at the playhead. Change the value at another frame and it animates. [ and ] jump between keyframes.")
                    .small()
                    .color(theme::TEXT_DIM),
            );
        }

        section(ui, "Fade");
        egui::Grid::new(("fade", id))
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                let max_in = c.duration - c.props.fade_out;
                ui.label(RichText::new("Fade in").color(theme::TEXT_DIM));
                secs_edit(ui, &mut c.props.fade_in, fps, max_in);
                ui.end_row();
                let max_out = c.duration - c.props.fade_in;
                ui.label(RichText::new("Fade out").color(theme::TEXT_DIM));
                secs_edit(ui, &mut c.props.fade_out, fps, max_out);
                ui.end_row();
            });

        let mut new_speed = None;
        if let Some(rel) = c.media() {
            section(ui, "Source");
            let offline = self.is_offline(rel);
            egui::Grid::new(("src", id))
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("File").color(theme::TEXT_DIM));
                    ui.label(truncate(rel, 30))
                        .on_hover_text(self.project.media_path(rel).display().to_string());
                    ui.end_row();
                    if offline {
                        ui.label("");
                        ui.colored_label(
                            Color32::from_rgb(230, 110, 110),
                            "Offline: not in the project folder",
                        );
                        ui.end_row();
                    }
                    let still = self
                        .project
                        .media_info(rel)
                        .is_some_and(|i| i.kind == crate::model::MediaKind::Image);
                    if !still {
                        ui.label(RichText::new("Speed").color(theme::TEXT_DIM));
                        let mut pct = c.speed * 100.0;
                        let r = ui
                            .add(
                                egui::DragValue::new(&mut pct)
                                    .range(-1000.0..=1000.0)
                                    .speed(1.0)
                                    .suffix("%"),
                            )
                            .on_hover_text(
                                "200% is twice as fast. A negative speed plays backwards.",
                            );
                        if r.changed() && pct.abs() >= 5.0 {
                            new_speed = Some(pct / 100.0);
                        }
                        ui.end_row();
                    }
                    ui.label(RichText::new("In point").color(theme::TEXT_DIM));
                    ui.label(fps.timecode(c.offset));
                    ui.end_row();
                    ui.label(RichText::new("Duration").color(theme::TEXT_DIM));
                    ui.label(fps.timecode(c.duration));
                    ui.end_row();
                    if let Some(info) = self.project.media_info(rel)
                        && info.has_video
                    {
                        ui.label(RichText::new("Format").color(theme::TEXT_DIM));
                        ui.label(format!(
                            "{}×{} {:.2} fps {}",
                            info.width, info.height, info.fps, info.video_codec
                        ));
                        ui.end_row();
                    }
                });
        }

        if let Some(v) = new_speed {
            // A linked clip (the sound of this picture) keeps the same speed.
            for id in self.project.linked_group(id) {
                self.project.set_speed(id, v);
            }
            if let Some(n) = self.project.clip(id) {
                (c.speed, c.offset, c.duration) = (n.speed, n.offset, n.duration);
            }
        }
        if c != orig {
            if let Some(slot) = self.project.clip_mut(id) {
                *slot = c;
            }
            self.project.validate();
            self.mark_edit();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Windows

    pub(super) fn windows(&mut self, ctx: &egui::Context) {
        if self.project_path.is_some() {
            self.export_window(ctx);
            self.settings_window(ctx);
        }
        let mut open = self.show_shortcuts;
        egui::Window::new("Keyboard Shortcuts")
            .open(&mut open)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center() - vec2(0.0, 80.0))
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| shortcuts_grid(ui, "keys", SHORTCUTS));
        self.show_shortcuts = open;
        let mut open = self.show_about;
        egui::Window::new("About")
            .open(&mut open)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center() - vec2(0.0, 80.0))
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.heading("PPPSLLC Kubrick");
                ui.label("A lightweight video editor, like DaVinci Resolve but simpler. By PPPSLLC.");
                ui.label("Projects are plain folders with readable JSON files, made to sync between devices.");
                ui.label(RichText::new(format!("Version {} · egui · FFmpeg · cpal", crate::format::SavedWith::current().label())).color(theme::TEXT_DIM));
            });
        self.show_about = open;
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_settings;
        let before = (self.project.settings.clone(), self.project.name.clone());
        let locked = !self.project.is_empty();
        egui::Window::new("Project Settings")
            .open(&mut open)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center() - vec2(0.0, 80.0))
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                let s = &mut self.project.settings;
                egui::Grid::new("settings")
                    .num_columns(2)
                    .spacing([16.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Name");
                        ui.text_edit_singleline(&mut self.project.name);
                        ui.end_row();
                        ui.label("Resolution");
                        ui.vertical(|ui| {
                            egui::ComboBox::from_id_salt("res")
                                .selected_text(format!("{}×{}", s.width, s.height))
                                .show_ui(ui, |ui| {
                                    for (name, w, h) in [
                                        ("HD 1080p", 1920, 1080),
                                        ("4K UHD", 3840, 2160),
                                        ("QHD 1440p", 2560, 1440),
                                        ("HD 720p", 1280, 720),
                                        ("Vertical 1080×1920", 1080, 1920),
                                        ("Square 1080×1080", 1080, 1080),
                                    ] {
                                        if ui
                                            .selectable_label(
                                                s.width == w && s.height == h,
                                                format!("{name}  ({w}×{h})"),
                                            )
                                            .clicked()
                                        {
                                            s.width = w;
                                            s.height = h;
                                        }
                                    }
                                });
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut s.width)
                                        .range(16..=8192)
                                        .speed(2.0),
                                );
                                ui.label("×");
                                ui.add(
                                    egui::DragValue::new(&mut s.height)
                                        .range(16..=8192)
                                        .speed(2.0),
                                );
                            });
                        });
                        ui.end_row();
                        ui.label("Frame rate");
                        ui.add_enabled_ui(!locked, |ui| {
                            egui::ComboBox::from_id_salt("fps")
                                .selected_text(format!("{} fps", s.fps.label()))
                                .show_ui(ui, |ui| {
                                    for f in FPS_PRESETS {
                                        ui.selectable_value(
                                            &mut s.fps,
                                            *f,
                                            format!("{} fps", f.label()),
                                        );
                                    }
                                });
                        })
                        .response
                        .on_disabled_hover_text(
                            "The frame rate is fixed once the timeline has clips",
                        );
                        ui.end_row();
                        ui.label("File");
                        ui.label(
                            RichText::new(
                                self.project_path
                                    .as_ref()
                                    .map(|p| library::display_path(p))
                                    .unwrap_or_default(),
                            )
                            .small()
                            .color(theme::TEXT_DIM),
                        );
                        ui.end_row();
                        if let Some(build) = &self.project.saved_with {
                            ui.label("Last saved with");
                            ui.label(RichText::new(build.label()).small().color(theme::TEXT_DIM))
                                .on_hover_text(format!(
                                    "Commit {}\nFFmpeg {}\n{}",
                                    build.commit, build.ffmpeg, build.platform
                                ));
                            ui.end_row();
                        }
                    });
                s.width = s.width.max(16) & !1;
                s.height = s.height.max(16) & !1;
                ui.add_space(6.0);
                ui.checkbox(
                    &mut self.settings.autosave,
                    "Save automatically (this computer)",
                );
            });
        self.show_settings = open;
        if (self.project.settings.clone(), self.project.name.clone()) != before {
            self.mark_edit();
        }
    }

    fn export_window(&mut self, ctx: &egui::Context) {
        if !self.export_ui.open {
            return;
        }
        let codecs = self.codecs.lock().clone();
        if self.export_ui.codec.is_none()
            && let Some(list) = &codecs
        {
            self.export_ui.codec = list.first().copied();
        }
        if self.export_ui.path.is_empty() {
            let ext = self.export_ui.codec.map(|c| c.extension()).unwrap_or("mp4");
            self.export_ui.path = library::exports_dir(&self.project.root)
                .join(format!(
                    "{}.{ext}",
                    library::sanitize_file_name(&self.project.name)
                ))
                .to_string_lossy()
                .into_owned();
        }
        let offline: Vec<String> = self
            .project
            .active_media()
            .into_iter()
            .filter(|r| self.is_offline(r))
            .map(String::from)
            .collect();
        let mut open = self.export_ui.open;
        let running = self.export_ui.job.as_ref().is_some_and(|j| j.is_running());
        let mut start = false;
        let mut browse = false;
        egui::Window::new("Export")
            .open(&mut open)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center() - vec2(0.0, 80.0))
            .resizable(false)
            .collapsible(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                let e = &mut self.export_ui;
                ui.add_enabled_ui(!running, |ui| {
                    egui::Grid::new("export").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                        ui.label("File");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut e.path).desired_width(300.0));
                            if ui.button("Browse…").clicked() {
                                browse = true;
                            }
                        });
                        ui.end_row();
                        ui.label("Format");
                        match &codecs {
                            None => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Checking encoders…");
                                });
                            }
                            Some(list) if list.is_empty() => {
                                ui.colored_label(Color32::LIGHT_RED, "This FFmpeg build has no usable video encoder");
                            }
                            Some(list) => {
                                let before = e.codec;
                                egui::ComboBox::from_id_salt("codec")
                                    .width(300.0)
                                    .selected_text(e.codec.map(|c| c.label()).unwrap_or("—"))
                                    .show_ui(ui, |ui| {
                                        for c in list {
                                            let mut label = c.label().to_string();
                                            if c.is_hardware() {
                                                label.push_str("  ⚡ GPU");
                                            }
                                            ui.selectable_value(&mut e.codec, Some(*c), label);
                                        }
                                    });
                                if e.codec != before
                                    && let Some(c) = e.codec
                                {
                                    let p = PathBuf::from(&e.path).with_extension(c.extension());
                                    e.path = p.to_string_lossy().into_owned();
                                }
                            }
                        }
                        ui.end_row();
                        ui.label("Quality");
                        ui.horizontal(|ui| {
                            for q in Quality::ALL {
                                ui.selectable_value(&mut e.quality, q, q.label());
                            }
                        });
                        ui.end_row();
                        let (pw, ph) = (self.project.settings.width, self.project.settings.height);
                        ui.label("Resolution");
                        egui::ComboBox::from_id_salt("res-out")
                            .selected_text(e.res.label(pw, ph))
                            .show_ui(ui, |ui| {
                                for r in ResChoice::ALL {
                                    ui.selectable_value(&mut e.res, r, r.label(pw, ph));
                                }
                            });
                        ui.end_row();
                        ui.label("Range");
                        let has_marks = matches!((self.project.mark_in, self.project.mark_out), (Some(i), Some(o)) if o > i);
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut e.use_marks, false, "Entire timeline");
                            ui.add_enabled_ui(has_marks, |ui| {
                                ui.selectable_value(&mut e.use_marks, true, "In / Out");
                            })
                            .response
                            .on_disabled_hover_text("Set in and out points with I and O");
                        });
                        if !has_marks {
                            e.use_marks = false;
                        }
                        ui.end_row();
                        ui.label("Audio");
                        ui.checkbox(&mut e.audio, "Include audio");
                        ui.end_row();
                    });
                });
                ui.add_space(8.0);
                let (s0, s1) = self.project.render_range(e.use_marks);
                let fps = self.project.fps();
                ui.label(
                    RichText::new(format!(
                        "{} frames · {} · {} fps",
                        s1 - s0,
                        fps.timecode(s1 - s0),
                        fps.label()
                    ))
                    .color(theme::TEXT_DIM),
                );
                if !offline.is_empty() {
                    ui.add_space(4.0);
                    ui.colored_label(
                        Color32::from_rgb(230, 110, 110),
                        format!("{} media file(s) are offline. Wait for them to sync before exporting.", offline.len()),
                    )
                    .on_hover_text(offline.join("\n"));
                }
                ui.add_space(6.0);
                if let Some(job) = &e.job {
                    let done = job.done.load(Ordering::Relaxed);
                    let frac = done as f32 / job.total.max(1) as f32;
                    let elapsed = job.started.elapsed().as_secs_f64();
                    let status = job.status.lock().clone();
                    match status {
                        ExportStatus::Running(stage) => {
                            let fps_now = done as f64 / elapsed.max(0.001);
                            let eta = if done > 0 {
                                (job.total - done) as f64 / fps_now
                            } else {
                                0.0
                            };
                            ui.add(egui::ProgressBar::new(frac).show_percentage().animate(true));
                            ui.label(format!(
                                "{stage}  {done}/{} frames · {:.0} fps · {} left",
                                job.total,
                                fps_now,
                                short_duration(eta)
                            ));
                            if ui.button("Cancel").clicked() {
                                job.cancel.store(true, Ordering::Relaxed);
                            }
                        }
                        ExportStatus::Finished { secs, path } => {
                            ui.colored_label(
                                Color32::from_rgb(120, 220, 140),
                                format!(
                                    "✔ Exported in {:.1} s ({:.0} fps)",
                                    secs,
                                    job.total as f64 / secs.max(0.001)
                                ),
                            );
                            ui.horizontal(|ui| {
                                if ui.button("Play").clicked() {
                                    library::open_path(&path);
                                }
                                if ui.button("Show in Folder").clicked() {
                                    library::reveal(&path);
                                }
                            });
                        }
                        ExportStatus::Failed(msg) => {
                            ui.colored_label(Color32::LIGHT_RED, "Export failed");
                            ui.label(RichText::new(msg).small());
                        }
                        ExportStatus::Cancelled => {
                            ui.label("Export cancelled");
                        }
                    }
                    ui.add_space(6.0);
                }
                ui.add_enabled_ui(!running && e.codec.is_some() && s1 > s0 && offline.is_empty(), |ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("Render").strong()).min_size(vec2(120.0, 30.0)))
                        .clicked()
                    {
                        start = true;
                    }
                });
            });
        self.export_ui.open = open;
        if browse {
            let ext = self.export_ui.codec.map(|c| c.extension()).unwrap_or("mp4");
            self.pick_export_path(ext);
        }
        if start {
            self.start_export();
        }
    }

    fn start_export(&mut self) {
        let Some(codec) = self.export_ui.codec else {
            return;
        };
        let mut path = PathBuf::from(self.export_ui.path.trim());
        if path.as_os_str().is_empty() {
            return;
        }
        if path.extension().is_none() {
            path.set_extension(codec.extension());
            self.export_ui.path = path.to_string_lossy().into_owned();
        }
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
            && !dir.is_dir()
        {
            // The project's own Exports folder is created on demand.
            let exports = library::exports_dir(&self.project.root);
            if dir != exports || std::fs::create_dir_all(dir).is_err() {
                self.set_status(format!("Folder does not exist: {}", dir.display()));
                return;
            }
        }
        let (w, h) = self
            .export_ui
            .res
            .size(self.project.settings.width, self.project.settings.height);
        let settings = export::ExportSettings {
            path,
            codec,
            quality: self.export_ui.quality,
            width: w,
            height: h,
            range: self.project.render_range(self.export_ui.use_marks),
            audio: self.export_ui.audio,
        };
        self.export_ui.job = Some(export::spawn(Arc::new(self.project.clone()), settings));
    }
}

fn effect_row(ui: &mut Ui, icon: &str, name: &str, icon_bg: Color32) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    if resp.hovered() {
        p.rect_filled(rect, 3.0, theme::PANEL_HI);
    }
    let icon_r = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(30.0, 20.0));
    p.rect_filled(icon_r, 3.0, icon_bg);
    p.text(
        icon_r.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(12.0),
        Color32::WHITE,
    );
    p.text(
        pos2(icon_r.right() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.0),
        theme::TEXT,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    resp
}

fn transition_icon(k: TransitionKind) -> &'static str {
    match k {
        TransitionKind::CrossDissolve => "◑",
        TransitionKind::DipToBlack => "⬛",
        TransitionKind::DipToWhite => "⬜",
        TransitionKind::WipeLeft => "⬅",
        TransitionKind::WipeRight => "➡",
        TransitionKind::WipeUp => "⬆",
        TransitionKind::WipeDown => "⬇",
        TransitionKind::PushLeft => "⏪",
        TransitionKind::PushRight => "⏩",
        TransitionKind::Zoom => "🔍",
        TransitionKind::Heart => "❤",
        TransitionKind::Star => "⭐",
        TransitionKind::Additive => "➕",
        TransitionKind::NonAdditive => "◑",
        TransitionKind::Flip => "🔄",
        TransitionKind::Glitch => "⚡",
    }
}

fn color_section(ui: &mut Ui, id: crate::model::Id, adj: &mut ColorAdjust) {
    section(ui, "Color");
    egui::Grid::new(("color", id))
        .num_columns(2)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            for (name, v, range) in [
                ("Gain", &mut adj.gain, 0.0..=8.0),
                ("Gamma", &mut adj.gamma, 0.2..=5.0),
                ("Contrast", &mut adj.contrast, 0.0..=4.0),
                ("Saturation", &mut adj.saturation, 0.0..=4.0),
                ("Hue", &mut adj.hue, -180.0..=180.0),
            ] {
                ui.label(RichText::new(name).color(theme::TEXT_DIM));
                let speed = if name == "Hue" { 1.0 } else { 0.01 };
                ui.add(
                    egui::DragValue::new(v)
                        .range(range)
                        .speed(speed)
                        .max_decimals(2),
                );
                ui.end_row();
            }
        });
    if !adj.is_default() && ui.small_button("Reset Color").clicked() {
        *adj = ColorAdjust::default();
    }
}

fn effects_section(
    ui: &mut Ui,
    id: crate::model::Id,
    effects: &mut Vec<Effect>,
    inside: bool,
    lf: i64,
) {
    section(ui, "Effects");
    let mut remove = None;
    egui::Grid::new(("fx", id))
        .num_columns(4)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            for (i, e) in effects.iter_mut().enumerate() {
                ui.label(RichText::new(e.kind.name()).color(theme::TEXT_DIM));
                let animated = e.amount.is_animated();
                let mut pct = e.amount.at(lf as f64) * 100.0;
                let slider = egui::Slider::new(&mut pct, 0.0..=100.0)
                    .suffix("%")
                    .fixed_decimals(0);
                let r = ui.add_enabled(inside || !animated, slider);
                r.widget_info(|| {
                    egui::WidgetInfo::slider(inside || !animated, pct as f64, e.kind.name())
                });
                if r.changed() {
                    e.amount.set(lf, pct / 100.0);
                }
                let on_key = e.amount.key_index(lf).is_some();
                if key_button(ui, on_key, animated, inside).clicked() {
                    e.amount.toggle_key(lf);
                }
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
    if let Some(i) = remove {
        effects.remove(i);
    }
    ui.menu_button("Add Effect", |ui| {
        for kind in EffectKind::ALL {
            if ui.button(kind.name()).clicked() {
                effects.push(Effect {
                    kind,
                    amount: Anim::constant(0.5),
                });
                ui.close();
            }
        }
    });
}

fn color_edit(ui: &mut Ui, c: &mut [u8; 4]) -> egui::Response {
    let mut col = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
    let r = egui::color_picker::color_edit_button_srgba(
        ui,
        &mut col,
        egui::color_picker::Alpha::OnlyBlend,
    );
    if r.changed() {
        *c = col.to_srgba_unmultiplied();
    }
    r
}

fn short_duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as i64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

const SHORTCUTS: &[(&str, &str)] = &[
    ("Space", "Play / pause"),
    ("L / K", "Play / stop"),
    ("J", "Back one second"),
    ("← / →", "Previous / next frame"),
    ("Shift+← / →", "Back / forward one second"),
    ("↑ / ↓", "Previous / next edit point"),
    ("[ / ]", "Previous / next keyframe of the selected clip"),
    ("Home / End", "Start / end of timeline"),
    ("A", "Selection tool"),
    ("B", "Blade tool"),
    ("Ctrl+B", "Split clips at the playhead"),
    ("Ctrl+T", "Cross dissolve at the nearest cut"),
    ("Ctrl+Shift+T", "Add text at the playhead"),
    ("Del", "Delete selection"),
    ("Shift+Del", "Ripple delete (close the gap)"),
    ("Ctrl+C / X / V", "Copy / cut / paste clips"),
    ("Ctrl+A", "Select all"),
    ("Alt+click", "Select one side of a linked clip"),
    ("I / O", "Mark in / out"),
    ("Alt+X", "Clear in and out"),
    ("N", "Snapping on / off"),
    ("Ctrl+Shift+L", "Linked selection on / off"),
    ("= / -", "Zoom in / out"),
    ("Shift+Z", "Zoom to fit"),
    ("Ctrl+scroll", "Zoom at the mouse"),
    ("Shift+scroll", "Scroll tracks"),
    ("Ctrl+Z / Ctrl+Shift+Z", "Undo / redo"),
    ("Ctrl+S", "Save (also automatic)"),
    ("Ctrl+O", "Open project"),
    ("Ctrl+N", "Project browser / new project"),
    ("Ctrl+I", "Import media into the project"),
    ("Ctrl+E", "Export"),
];

/// The last two components of a path, e.g. `…/Videos/holiday`.
fn tail_path(p: &std::path::Path) -> String {
    let parts: Vec<_> = p.components().rev().take(2).collect();
    let mut s: Vec<String> = parts
        .iter()
        .rev()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if p.components().count() > 2 {
        s.insert(0, "…".into());
    }
    truncate(&s.join("/"), 48)
}
