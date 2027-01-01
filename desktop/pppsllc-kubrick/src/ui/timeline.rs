//! The timeline: ruler, track headers, clips, and all mouse editing.

use super::{DragPayload, EditorApp, Tool, default_transition_frames, theme};
use crate::model::{Clip, ClipSource, Id, Track, TrackKind};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Mesh, Painter, PointerButton, Pos2, Rect,
    Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

const HEADER_W: f32 = 132.0;
const RULER_H: f32 = 28.0;
const TOOLBAR_H: f32 = 36.0;
const EDGE_PX: f32 = 7.0;
const SNAP_PX: f32 = 10.0;
const SECTION_GAP: f32 = 6.0;
/// Height of the strip at the bottom of a clip where its keyframes are drawn.
const KEY_ZONE: f32 = 12.0;

pub struct TimelineView {
    pub ppf: f32,
    pub scroll: f64,
    pub scroll_y: f32,
    pub video_h: f32,
    pub audio_h: f32,
    pub fit_pending: bool,
    pub trim_preview: Option<i64>,
    drag: Option<Drag>,
    snap_at: Option<i64>,
    ghosts: Vec<(usize, i64, i64, Color32)>,
    drop_cut: Option<(usize, i64)>,
    context_hit: Hit,
    width: f32,
    /// Last laid-out geometry (used by the UI tests).
    pub(super) lanes: Rect,
    pub(super) row_rects: Vec<(usize, Rect)>,
}

impl Default for TimelineView {
    fn default() -> Self {
        Self {
            ppf: 4.0,
            scroll: 0.0,
            scroll_y: 0.0,
            video_h: 64.0,
            audio_h: 52.0,
            fit_pending: true,
            trim_preview: None,
            drag: None,
            snap_at: None,
            ghosts: Vec::new(),
            drop_cut: None,
            context_hit: Hit::None,
            width: 800.0,
            lanes: Rect::NOTHING,
            row_rects: Vec::new(),
        }
    }
}

impl TimelineView {
    pub(super) fn x(&self, lanes: Rect, f: f64) -> f32 {
        lanes.left() + ((f - self.scroll) * self.ppf as f64) as f32
    }

    fn f(&self, lanes: Rect, x: f32) -> f64 {
        self.scroll + ((x - lanes.left()) / self.ppf) as f64
    }

    pub fn zoom_by(&mut self, factor: f32) {
        let center = self.scroll + (self.width / 2.0 / self.ppf) as f64;
        self.ppf = (self.ppf * factor).clamp(0.002, 60.0);
        self.scroll = (center - (self.width / 2.0 / self.ppf) as f64).max(0.0);
    }
}

#[derive(Clone)]
enum Drag {
    Playhead,
    Move {
        ids: Vec<Id>,
        anchor_track: usize,
        kind: TrackKind,
        grab: f64,
        delta: i64,
        track_delta: i32,
    },
    Trim {
        ids: Vec<Id>,
        left: bool,
        grab: f64,
        applied: i64,
        edge0: i64,
    },
    Fade {
        id: Id,
        fade_in: bool,
    },
    TransitionEdge {
        id: Id,
        grab: f64,
        orig: i64,
        left: bool,
    },
    Marquee {
        origin: Pos2,
        additive: bool,
    },
    /// Moving the keyframes of a clip that sit on one content frame.
    Key {
        id: Id,
        at: i64,
    },
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zone {
    Body,
    Left,
    Right,
    FadeIn,
    FadeOut,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    None,
    Clip {
        id: Id,
        zone: Zone,
    },
    Transition {
        id: Id,
        edge: Option<bool>,
    },
    /// A keyframe marker of a clip, by content frame.
    Key {
        id: Id,
        at: i64,
    },
}

struct Row {
    track: usize,
    rect: Rect,
}

fn clip_color(clip: &Clip, kind: TrackKind) -> Color32 {
    match (&clip.source, kind) {
        (_, TrackKind::Audio) => theme::AUDIO,
        (ClipSource::Media { .. } | ClipSource::Timeline { .. }, _) => theme::VIDEO,
        (ClipSource::Text(_), _) => theme::TITLE,
        (ClipSource::Solid { .. }, _) => theme::SOLID,
    }
}

impl EditorApp {
    fn rows(&self, lanes: Rect) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut y = lanes.top() - self.tl.scroll_y;
        for &t in self.project.tracks_of(TrackKind::Video).iter().rev() {
            rows.push(Row {
                track: t,
                rect: Rect::from_x_y_ranges(lanes.x_range(), y..=y + self.tl.video_h),
            });
            y += self.tl.video_h + 1.0;
        }
        y += SECTION_GAP;
        for t in self.project.tracks_of(TrackKind::Audio) {
            rows.push(Row {
                track: t,
                rect: Rect::from_x_y_ranges(lanes.x_range(), y..=y + self.tl.audio_h),
            });
            y += self.tl.audio_h + 1.0;
        }
        rows
    }

    fn content_height(&self) -> f32 {
        let nv = self.project.tracks_of(TrackKind::Video).len() as f32;
        let na = self.project.tracks_of(TrackKind::Audio).len() as f32;
        nv * (self.tl.video_h + 1.0) + na * (self.tl.audio_h + 1.0) + SECTION_GAP + 30.0
    }

    fn clip_x_range(&self, lanes: Rect, c: &Clip) -> (f32, f32) {
        (
            self.tl.x(lanes, c.start as f64),
            self.tl.x(lanes, c.end() as f64),
        )
    }

    fn hit(&self, rows: &[Row], lanes: Rect, pos: Pos2) -> Hit {
        if !lanes.contains(pos) {
            return Hit::None;
        }
        let Some(row) = rows.iter().find(|r| r.rect.y_range().contains(pos.y)) else {
            return Hit::None;
        };
        let track = &self.project.tracks[row.track];
        let rh = row.rect.height();
        for (i, c) in track.clips.iter().enumerate() {
            if let Some(tr) = c.transition_in
                && track.prev_adjacent(i).is_some()
            {
                let x0 = self.tl.x(lanes, (c.start - tr.before()) as f64);
                let x1 = self
                    .tl
                    .x(lanes, (c.start + tr.after()) as f64)
                    .max(x0 + 8.0);
                let band =
                    pos.y > row.rect.top() + rh * 0.3 && pos.y < row.rect.bottom() - rh * 0.15;
                if band && pos.x >= x0 - 3.0 && pos.x <= x1 + 3.0 {
                    let edge = if (pos.x - x0).abs() < 5.0 {
                        Some(true)
                    } else if (pos.x - x1).abs() < 5.0 {
                        Some(false)
                    } else {
                        None
                    };
                    return Hit::Transition { id: c.id, edge };
                }
            }
        }
        for c in &track.clips {
            let (x0, x1) = self.clip_x_range(lanes, c);
            if pos.x < x0 || pos.x > x1 {
                continue;
            }
            let edge = EDGE_PX.min((x1 - x0) / 4.0);
            // Keyframe markers along the bottom edge.
            if pos.y > row.rect.bottom() - KEY_ZONE && c.props.has_keys() {
                let near = c
                    .props
                    .key_frames()
                    .into_iter()
                    .filter(|&k| c.contains(c.timeline_frame(k)))
                    .map(|k| {
                        (
                            k,
                            (self.tl.x(lanes, c.timeline_frame(k) as f64) - pos.x).abs(),
                        )
                    })
                    .filter(|(_, d)| *d < 6.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((at, _)) = near {
                    return Hit::Key { id: c.id, at };
                }
            }
            if pos.y < row.rect.top() + 11.0 && (x1 - x0) > 30.0 {
                let fin = x0 + c.props.fade_in as f32 * self.tl.ppf;
                let fout = x1 - c.props.fade_out as f32 * self.tl.ppf;
                if (pos.x - fin).abs() < 6.0 {
                    return Hit::Clip {
                        id: c.id,
                        zone: Zone::FadeIn,
                    };
                }
                if (pos.x - fout).abs() < 6.0 {
                    return Hit::Clip {
                        id: c.id,
                        zone: Zone::FadeOut,
                    };
                }
            }
            let zone = if pos.x - x0 < edge {
                Zone::Left
            } else if x1 - pos.x < edge {
                Zone::Right
            } else {
                Zone::Body
            };
            return Hit::Clip { id: c.id, zone };
        }
        Hit::None
    }

    fn snap_targets(&self, exclude: &[Id]) -> Vec<i64> {
        let mut v = vec![0, self.playhead];
        for t in &self.project.tracks {
            for c in &t.clips {
                if !exclude.contains(&c.id) {
                    v.push(c.start);
                    v.push(c.end());
                }
            }
        }
        v.extend(self.project.mark_in);
        v.extend(self.project.mark_out);
        v
    }

    /// Best correction that moves one of `edges` onto a snap target.
    fn snap(&self, edges: &[i64], targets: &[i64]) -> Option<(i64, i64)> {
        if !self.snapping {
            return None;
        }
        let limit = (SNAP_PX / self.tl.ppf) as f64;
        let mut best: Option<(i64, i64)> = None;
        for &e in edges {
            for &t in targets {
                let d = t - e;
                if (d.abs() as f64) <= limit && best.is_none_or(|(bd, _)| d.abs() < bd.abs()) {
                    best = Some((d, t));
                }
            }
        }
        best
    }

    fn select_click(&mut self, id: Id, mods: egui::Modifiers) {
        let group = if self.linked_selection && !mods.alt {
            self.project.linked_group(id)
        } else {
            vec![id]
        };
        self.selection.transition = None;
        if mods.ctrl || mods.command {
            if self.selection.clips.contains(&id) {
                for g in group {
                    self.selection.clips.remove(&g);
                }
            } else {
                self.selection.clips.extend(group);
            }
        } else if mods.shift {
            self.selection.clips.extend(group);
        } else {
            self.selection.clips = group.into_iter().collect();
        }
    }

    fn unlocked(&self, ids: Vec<Id>) -> Vec<Id> {
        ids.into_iter()
            .filter(|&id| {
                self.project
                    .clip_track(id)
                    .is_some_and(|t| !self.project.tracks[t].locked)
            })
            .collect()
    }

    pub(super) fn zoom_fit(&mut self, width: f32) {
        let fps = self.fps();
        let dur = self.project.duration().max(fps.nominal() * 10) as f32;
        self.tl.ppf = ((width - 60.0) / dur).clamp(0.002, 60.0);
        self.tl.scroll = 0.0;
        self.tl.fit_pending = false;
    }

    pub(super) fn timeline_ui(&mut self, ui: &mut Ui) {
        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        let toolbar = Rect::from_min_size(full.min, vec2(full.width(), TOOLBAR_H));
        self.timeline_toolbar(ui, toolbar);
        let area = Rect::from_min_max(pos2(full.left(), toolbar.bottom()), full.max);
        let ruler = Rect::from_min_max(
            pos2(area.left() + HEADER_W, area.top()),
            pos2(area.right(), area.top() + RULER_H),
        );
        let lanes =
            Rect::from_min_max(pos2(area.left() + HEADER_W, area.top() + RULER_H), area.max);
        let headers = Rect::from_min_max(
            pos2(area.left(), area.top() + RULER_H),
            pos2(area.left() + HEADER_W, area.bottom()),
        );
        self.tl.width = lanes.width();
        if self.tl.fit_pending {
            self.zoom_fit(lanes.width());
        }
        let max_y = (self.content_height() - lanes.height()).max(0.0);
        self.tl.scroll_y = self.tl.scroll_y.clamp(0.0, max_y);

        self.timeline_scroll(ui, area, lanes);

        // Follow the playhead while playing.
        if self.playing {
            let x = self.tl.x(lanes, self.playhead as f64);
            if x > lanes.right() - 20.0 || x < lanes.left() {
                self.tl.scroll = self.playhead as f64 - (lanes.width() * 0.05 / self.tl.ppf) as f64;
            }
        }

        let rows = self.rows(lanes);
        self.tl.lanes = lanes;
        self.tl.row_rects = rows.iter().map(|r| (r.track, r.rect)).collect();
        let ruler_resp = ui.interact(ruler, ui.scope_id().with("ruler"), Sense::click_and_drag());
        let lanes_resp = ui.interact(lanes, ui.scope_id().with("lanes"), Sense::click_and_drag());
        self.ruler_input(ui, &ruler_resp, lanes);
        self.lanes_input(ui, &lanes_resp, lanes, &rows);
        self.drop_input(ui, &lanes_resp, lanes, &rows);

        let painter = ui.painter_at(area);
        painter.rect_filled(area, 0.0, theme::BG);
        self.paint_lanes(ui, &painter, lanes, &rows, &lanes_resp);
        self.paint_ruler(&painter, ruler);
        self.paint_headers(ui, headers, &rows);

        // Corner: playhead timecode.
        let corner =
            Rect::from_min_max(area.min, pos2(area.left() + HEADER_W, area.top() + RULER_H));
        painter.rect_filled(corner, 0.0, theme::HEADER);
        painter.text(
            corner.center(),
            Align2::CENTER_CENTER,
            self.fps().timecode(self.playhead),
            FontId::monospace(13.0),
            theme::ACCENT,
        );
        painter.vline(
            headers.right(),
            area.y_range(),
            Stroke::new(1.0, theme::BORDER),
        );

        self.timeline_context_menu(&lanes_resp);
    }

    fn timeline_toolbar(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0.0, theme::PANEL);
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, theme::BORDER),
        );
        let mut tb = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(8.0, 5.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ui = &mut tb;
        let tool_btn = |ui: &mut Ui, on: bool, text: &str, tip: &str| {
            ui.add(
                egui::Button::new(text)
                    .selected(on)
                    .min_size(vec2(30.0, 24.0)),
            )
            .on_hover_text(tip)
            .clicked()
        };
        if tool_btn(ui, self.tool == Tool::Select, "⬉", "Selection tool (A)") {
            self.tool = Tool::Select;
        }
        if tool_btn(
            ui,
            self.tool == Tool::Blade,
            "✂",
            "Blade tool (B): click a clip to cut it",
        ) {
            self.tool = Tool::Blade;
        }
        ui.separator();
        if tool_btn(ui, self.snapping, "⌖ Snap", "Snapping (N)") {
            self.snapping = !self.snapping;
        }
        if tool_btn(
            ui,
            self.linked_selection,
            "🔗 Link",
            "Linked selection (Ctrl+Shift+L)",
        ) {
            self.linked_selection = !self.linked_selection;
        }
        ui.separator();
        if ui
            .add_enabled(
                !self.undo.is_empty(),
                egui::Button::new("⟲").min_size(vec2(30.0, 24.0)),
            )
            .on_hover_text("Undo (Ctrl+Z)")
            .clicked()
        {
            self.undo();
        }
        if ui
            .add_enabled(
                !self.redo.is_empty(),
                egui::Button::new("⟳").min_size(vec2(30.0, 24.0)),
            )
            .on_hover_text("Redo (Ctrl+Shift+Z)")
            .clicked()
        {
            self.redo();
        }
        ui.separator();
        if ui
            .button("Split")
            .on_hover_text("Split clips at the playhead (Ctrl+B)")
            .clicked()
        {
            self.split_at_playhead();
        }
        if ui
            .button("Dissolve")
            .on_hover_text("Cross dissolve at the cut nearest the playhead (Ctrl+T)")
            .clicked()
        {
            self.add_transition_near_playhead(crate::model::TransitionKind::CrossDissolve);
        }
        if ui
            .button("Text")
            .on_hover_text("Add a title at the playhead (Ctrl+Shift+T)")
            .clicked()
        {
            self.add_title_at_playhead(0);
        }
        if ui
            .add_enabled(
                !self.selection.clips.is_empty() || self.selection.transition.is_some(),
                egui::Button::new("Delete"),
            )
            .on_hover_text("Delete selection (Del), ripple delete (Shift+Del)")
            .clicked()
        {
            self.delete_selection(false);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button("Fit")
                .on_hover_text("Zoom to fit (Shift+Z)")
                .clicked()
            {
                self.tl.fit_pending = true;
            }
            if ui.button("+").on_hover_text("Zoom in (=)").clicked() {
                self.tl.zoom_by(1.5);
            }
            let mut z = self.tl.ppf.ln();
            let r = ui.add(
                egui::Slider::new(&mut z, 0.002f32.ln()..=60f32.ln())
                    .show_value(false)
                    .trailing_fill(true),
            );
            r.widget_info(|| egui::WidgetInfo::slider(true, z as f64, "Zoom"));
            if r.changed() {
                let center = self.tl.scroll + (self.tl.width / 2.0 / self.tl.ppf) as f64;
                self.tl.ppf = z.exp();
                self.tl.scroll = (center - (self.tl.width / 2.0 / self.tl.ppf) as f64).max(0.0);
            }
            if ui.button("−").on_hover_text("Zoom out (-)").clicked() {
                self.tl.zoom_by(1.0 / 1.5);
            }
            ui.label(egui::RichText::new("Zoom").small().color(theme::TEXT_DIM));
            ui.separator();
            ui.label(
                egui::RichText::new(format!(
                    "Duration {}",
                    self.fps().timecode(self.project.duration())
                ))
                .monospace()
                .color(theme::TEXT_DIM),
            );
        });
    }

    fn timeline_scroll(&mut self, ui: &mut Ui, area: Rect, lanes: Rect) {
        if !ui.rect_contains_pointer(area) {
            return;
        }
        let (scroll, zoom, mods, ptr) = ui.input(|i| {
            (
                i.smooth_scroll_delta,
                i.zoom_delta(),
                i.modifiers,
                i.pointer.hover_pos(),
            )
        });
        if zoom != 1.0
            && let Some(p) = ptr
        {
            let f = self.tl.f(lanes, p.x);
            self.tl.ppf = (self.tl.ppf * zoom).clamp(0.002, 60.0);
            self.tl.scroll = f - ((p.x - lanes.left()) / self.tl.ppf) as f64;
        }
        if scroll != egui::Vec2::ZERO {
            if mods.shift {
                self.tl.scroll_y -= scroll.y + scroll.x;
            } else {
                self.tl.scroll -= ((scroll.x + scroll.y) / self.tl.ppf) as f64;
            }
            ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        }
        let max = (self.project.duration() as f64 * 1.5).max((lanes.width() / self.tl.ppf) as f64);
        self.tl.scroll = self.tl.scroll.clamp(-(20.0 / self.tl.ppf) as f64, max);
    }

    fn ruler_input(&mut self, ui: &Ui, resp: &egui::Response, lanes: Rect) {
        if (resp.dragged_by(PointerButton::Primary) || resp.clicked())
            && let Some(p) = resp.interact_pointer_pos()
        {
            let mut f = self.tl.f(lanes, p.x).round().max(0.0) as i64;
            if self.snapping && !ui.input(|i| i.modifiers.shift) {
                let pts = self.project.edit_points();
                let limit = (SNAP_PX / self.tl.ppf) as i64;
                if let Some(&s) = pts.iter().min_by_key(|&&e| (e - f).abs())
                    && (s - f).abs() <= limit
                {
                    f = s;
                }
            }
            if self.playing {
                self.stop_playback();
            }
            self.tl.drag = Some(Drag::Playhead);
            self.set_playhead(f);
        }
        if resp.drag_stopped() {
            self.tl.drag = None;
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    fn lanes_input(&mut self, ui: &Ui, resp: &egui::Response, lanes: Rect, rows: &[Row]) {
        let mods = ui.input(|i| i.modifiers);
        let hover = resp
            .hover_pos()
            .map(|p| self.hit(rows, lanes, p))
            .unwrap_or(Hit::None);
        if self.tl.drag.is_none() && resp.hovered() {
            let icon = match (self.tool, hover) {
                (Tool::Blade, Hit::Clip { .. }) => Some(CursorIcon::Crosshair),
                (
                    Tool::Select,
                    Hit::Clip {
                        zone: Zone::Left | Zone::Right,
                        ..
                    },
                ) => Some(CursorIcon::ResizeHorizontal),
                (
                    Tool::Select,
                    Hit::Clip {
                        zone: Zone::FadeIn | Zone::FadeOut,
                        ..
                    },
                ) => Some(CursorIcon::ResizeColumn),
                (Tool::Select, Hit::Transition { edge: Some(_), .. }) => {
                    Some(CursorIcon::ResizeHorizontal)
                }
                (Tool::Select, Hit::Key { .. }) => Some(CursorIcon::PointingHand),
                _ => None,
            };
            if let Some(i) = icon {
                ui.ctx().set_cursor_icon(i);
            }
        }

        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let hit = self.hit(rows, lanes, p);
            match (self.tool, hit) {
                (Tool::Blade, Hit::Clip { id, .. }) => {
                    let mut f = self.tl.f(lanes, p.x).round() as i64;
                    if self.snapping && ((self.playhead - f).abs() as f32) * self.tl.ppf < SNAP_PX {
                        f = self.playhead;
                    }
                    let ids = if self.linked_selection && !mods.alt {
                        self.project.linked_group(id)
                    } else {
                        vec![id]
                    };
                    if !self.project.split_clips(&ids, f).is_empty() {
                        self.mark_edit();
                    }
                }
                (_, Hit::Transition { id, .. }) => {
                    self.selection.clips.clear();
                    self.selection.transition = Some(id);
                }
                (_, Hit::Key { id, at }) => {
                    // Select the clip and jump to the keyframe, ready to edit it.
                    if !self.selection.clips.contains(&id) {
                        self.select_click(id, mods);
                    }
                    if let Some(c) = self.project.clip(id) {
                        let f = c.timeline_frame(at);
                        self.stop_playback();
                        self.set_playhead(f);
                    }
                }
                (Tool::Select, Hit::Clip { id, .. }) => self.select_click(id, mods),
                (_, Hit::None) => {
                    if !mods.ctrl && !mods.shift {
                        self.selection = Default::default();
                    }
                }
            }
        }
        if resp.secondary_clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let hit = self.hit(rows, lanes, p);
            self.tl.context_hit = hit;
            if let Hit::Clip { id, .. } | Hit::Key { id, .. } = hit
                && !self.selection.clips.contains(&id)
            {
                self.select_click(id, egui::Modifiers::NONE);
            }
        }

        if resp.drag_started_by(PointerButton::Primary) {
            let origin = ui
                .input(|i| i.pointer.press_origin())
                .or(resp.interact_pointer_pos())
                .unwrap_or(lanes.center());
            let grab = self.tl.f(lanes, origin.x);
            let hit = self.hit(rows, lanes, origin);
            self.tl.drag = match (self.tool, hit) {
                (Tool::Blade, _) => None,
                (_, Hit::Clip { id, zone }) => {
                    let locked = self
                        .project
                        .clip_track(id)
                        .is_none_or(|t| self.project.tracks[t].locked);
                    if locked {
                        None
                    } else {
                        match zone {
                            Zone::Body => {
                                if !self.selection.clips.contains(&id) {
                                    self.select_click(id, mods);
                                }
                                let ids = self.unlocked(self.selected_ids());
                                let anchor_track = self.project.clip_track(id).unwrap_or(0);
                                Some(Drag::Move {
                                    ids,
                                    anchor_track,
                                    kind: self.project.tracks[anchor_track].kind,
                                    grab,
                                    delta: 0,
                                    track_delta: 0,
                                })
                            }
                            Zone::Left | Zone::Right => {
                                let ids = if self.linked_selection && !mods.alt {
                                    self.unlocked(self.project.linked_group(id))
                                } else {
                                    vec![id]
                                };
                                self.select_only(ids.iter().copied());
                                let c = self.project.clip(id).unwrap();
                                let left = zone == Zone::Left;
                                Some(Drag::Trim {
                                    ids,
                                    left,
                                    grab,
                                    applied: 0,
                                    edge0: if left { c.start } else { c.end() },
                                })
                            }
                            Zone::FadeIn | Zone::FadeOut => Some(Drag::Fade {
                                id,
                                fade_in: zone == Zone::FadeIn,
                            }),
                        }
                    }
                }
                (
                    _,
                    Hit::Transition {
                        id,
                        edge: Some(left),
                    },
                ) => {
                    self.selection.clips.clear();
                    self.selection.transition = Some(id);
                    let orig = self
                        .project
                        .clip(id)
                        .and_then(|c| c.transition_in)
                        .map(|t| t.duration)
                        .unwrap_or(0);
                    Some(Drag::TransitionEdge {
                        id,
                        grab,
                        orig,
                        left,
                    })
                }
                (_, Hit::Transition { id, edge: None }) => {
                    self.selection.clips.clear();
                    self.selection.transition = Some(id);
                    None
                }
                (_, Hit::Key { id, at }) => {
                    let locked = self
                        .project
                        .clip_track(id)
                        .is_none_or(|t| self.project.tracks[t].locked);
                    if !self.selection.clips.contains(&id) {
                        self.select_click(id, mods);
                    }
                    (!locked).then_some(Drag::Key { id, at })
                }
                (_, Hit::None) => Some(Drag::Marquee {
                    origin,
                    additive: mods.ctrl || mods.shift,
                }),
            };
        }

        if resp.dragged_by(PointerButton::Primary)
            && let Some(p) = resp.interact_pointer_pos()
        {
            self.update_drag(p, lanes, rows);
        }
        if resp.drag_stopped() {
            self.finish_drag(ui, lanes, rows);
        }
    }

    fn update_drag(&mut self, p: Pos2, lanes: Rect, rows: &[Row]) {
        let Some(mut drag) = self.tl.drag.take() else {
            return;
        };
        self.tl.snap_at = None;
        let fnow = self.tl.f(lanes, p.x);
        match &mut drag {
            Drag::Playhead => {}
            Drag::Move {
                ids,
                anchor_track,
                kind,
                grab,
                delta,
                track_delta,
            } => {
                let mut d = (fnow - *grab).round() as i64;
                d = self.project.clamp_move_delta(ids, d);
                let edges: Vec<i64> = ids
                    .iter()
                    .filter_map(|&id| self.project.clip(id))
                    .flat_map(|c| [c.start + d, c.end() + d])
                    .collect();
                if let Some((corr, at)) = self.snap(&edges, &self.snap_targets(ids)) {
                    d += corr;
                    self.tl.snap_at = Some(at);
                }
                *delta = self.project.clamp_move_delta(ids, d);
                if let Some(row) = rows.iter().find(|r| r.rect.y_range().contains(p.y))
                    && self.project.tracks[row.track].kind == *kind
                {
                    let list = self.project.tracks_of(*kind);
                    let a = list.iter().position(|&t| t == *anchor_track).unwrap_or(0) as i32;
                    let b = list.iter().position(|&t| t == row.track).unwrap_or(0) as i32;
                    *track_delta = b - a;
                }
            }
            Drag::Trim {
                ids,
                left,
                grab,
                applied,
                edge0,
            } => {
                let mut want = (fnow - *grab).round() as i64;
                if let Some((corr, at)) = self.snap(&[*edge0 + want], &self.snap_targets(ids)) {
                    want += corr;
                    self.tl.snap_at = Some(at);
                }
                let got = self.project.trim_clips(ids, *left, want - *applied);
                if got != 0 {
                    *applied += got;
                    self.mark_edit();
                }
                if let Some(c) = ids.first().and_then(|&id| self.project.clip(id)) {
                    self.tl.trim_preview = Some(if *left { c.start } else { c.end() - 1 });
                }
            }
            Drag::Fade { id, fade_in } => {
                let f = fnow.round() as i64;
                if let Some(c) = self.project.clip_mut(*id) {
                    let before = c.props.clone();
                    if *fade_in {
                        c.props.fade_in = (f - c.start).clamp(0, c.duration - c.props.fade_out);
                    } else {
                        c.props.fade_out = (c.end() - f).clamp(0, c.duration - c.props.fade_in);
                    }
                    if c.props != before {
                        self.mark_edit();
                    }
                }
            }
            Drag::TransitionEdge {
                id,
                grab,
                orig,
                left,
            } => {
                let d = (fnow - *grab).round() as i64;
                let dur = if *left { *orig - 2 * d } else { *orig + 2 * d }.max(2);
                if let Some(c) = self.project.clip_mut(*id)
                    && let Some(tr) = c.transition_in.as_mut()
                    && tr.duration != dur
                {
                    tr.duration = dur;
                    self.project.validate();
                    self.mark_edit();
                }
            }
            Drag::Key { id, at } => {
                if let Some(c) = self.project.clip_mut(*id) {
                    // Keyframes stay inside the clip; moving onto another one replaces it.
                    // The playhead follows so the viewer shows the frame being keyed.
                    let to = c.local_frame(fnow.round() as i64);
                    if to != *at {
                        for p in crate::model::Param::ALL {
                            c.props.get_mut(p).move_key(*at, to);
                        }
                        *at = to;
                        let f = c.timeline_frame(to);
                        self.mark_edit();
                        self.set_playhead(f);
                    }
                }
            }
            Drag::Marquee { .. } => {}
        }
        self.tl.drag = Some(drag);
    }

    fn finish_drag(&mut self, ui: &Ui, lanes: Rect, rows: &[Row]) {
        let drag = self.tl.drag.take();
        self.tl.snap_at = None;
        self.tl.trim_preview = None;
        match drag {
            Some(Drag::Move {
                ids,
                kind,
                delta,
                track_delta,
                ..
            }) => {
                if delta != 0 || track_delta != 0 {
                    self.project.move_clips(&ids, delta, kind, track_delta);
                    self.mark_edit();
                }
            }
            Some(Drag::Marquee { origin, additive }) => {
                let Some(p) = ui.input(|i| i.pointer.latest_pos()) else {
                    return;
                };
                let r = Rect::from_two_pos(origin, p);
                if !additive {
                    self.selection = Default::default();
                }
                for row in rows {
                    if !row.rect.intersects(r) || self.project.tracks[row.track].locked {
                        continue;
                    }
                    for c in &self.project.tracks[row.track].clips {
                        let (x0, x1) = self.clip_x_range(lanes, c);
                        if x1 >= r.left() && x0 <= r.right() {
                            self.selection.clips.insert(c.id);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Which video and audio tracks a media drop over `row` lands on.
    fn drop_tracks(&self, row: usize, rel: &str) -> (Option<usize>, Option<usize>) {
        let Some(a) = self.project.media_info(rel) else {
            return (None, None);
        };
        let vids = self.project.tracks_of(TrackKind::Video);
        let auds = self.project.tracks_of(TrackKind::Audio);
        let (v, au) = match self.project.tracks[row].kind {
            TrackKind::Video => {
                let k = vids.iter().position(|&t| t == row).unwrap_or(0);
                (Some(row), auds.get(k).or(auds.last()).copied())
            }
            TrackKind::Audio => {
                let k = auds.iter().position(|&t| t == row).unwrap_or(0);
                (vids.get(k).or(vids.last()).copied(), Some(row))
            }
        };
        let ok = |t: &usize| !self.project.tracks[*t].locked;
        (
            v.filter(|_| a.has_video).filter(ok),
            au.filter(|_| a.has_audio).filter(ok),
        )
    }

    fn drop_input(&mut self, ui: &Ui, resp: &egui::Response, lanes: Rect, rows: &[Row]) {
        self.tl.ghosts.clear();
        self.tl.drop_cut = None;
        let Some(payload) = resp.dnd_hover_payload::<DragPayload>() else {
            return;
        };
        let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let row = rows
            .iter()
            .find(|r| r.rect.y_range().contains(pos.y))
            .or_else(|| {
                if rows.first().is_some_and(|r| pos.y < r.rect.top()) {
                    rows.first()
                } else {
                    rows.last()
                }
            });
        let Some(row) = row else { return };
        let track = row.track;
        let ff = self.tl.f(lanes, pos.x);
        let f = ff.round().max(0.0) as i64;
        let release = ui.input(|i| i.pointer.any_released());
        let fps = self.fps();
        match &*payload {
            DragPayload::Media(rel) => {
                let (vt, at) = self.drop_tracks(track, rel);
                let Some(a) = self.project.media_info(rel) else {
                    return;
                };
                let dur = a
                    .len_frames(fps)
                    .unwrap_or_else(|| fps.frames_round(crate::model::DEFAULT_STILL_SECS));
                let mut start = f;
                if let Some((corr, at_)) = self.snap(&[start, start + dur], &self.snap_targets(&[]))
                {
                    start = (start + corr).max(0);
                    self.tl.snap_at = Some(at_);
                }
                if let Some(v) = vt {
                    self.tl.ghosts.push((v, start, dur, theme::VIDEO));
                }
                if let Some(a) = at {
                    self.tl.ghosts.push((a, start, dur, theme::AUDIO));
                }
                if release {
                    egui::DragAndDrop::clear_payload(ui.ctx());
                    self.tl.snap_at = None;
                    self.place_media(rel, start, vt, at);
                }
            }
            DragPayload::Transition(kind) => {
                let tol = (16.0 / self.tl.ppf) as f64;
                if let Some(b) = self.project.cut_near(track, ff, tol) {
                    let cut = self.project.clip(b).map(|c| c.start).unwrap_or(0);
                    self.tl.drop_cut = Some((track, cut));
                    if release {
                        egui::DragAndDrop::clear_payload(ui.ctx());
                        self.project.add_transition_at_cut(
                            b,
                            *kind,
                            default_transition_frames(fps),
                        );
                        self.selection.clips.clear();
                        self.selection.transition = Some(b);
                        self.mark_edit();
                    }
                } else if let Some(c) = self.project.tracks[track].clip_at(f).cloned() {
                    // No neighbour: fade the clip's nearest end instead.
                    let near_start = (f - c.start) < (c.end() - f);
                    let len = default_transition_frames(fps).min(c.duration / 2).max(1);
                    let (s, d) = if near_start {
                        (c.start, len)
                    } else {
                        (c.end() - len, len)
                    };
                    self.tl
                        .ghosts
                        .push((track, s, d, Color32::from_white_alpha(70)));
                    if release {
                        egui::DragAndDrop::clear_payload(ui.ctx());
                        if let Some(cm) = self.project.clip_mut(c.id) {
                            if near_start {
                                cm.props.fade_in = len;
                            } else {
                                cm.props.fade_out = len;
                            }
                        }
                        self.project.validate();
                        self.select_only([c.id]);
                        self.mark_edit();
                    }
                }
            }
            DragPayload::Title(_) | DragPayload::Solid => {
                let track = if self.project.tracks[track].kind == TrackKind::Video {
                    track
                } else {
                    *self.project.tracks_of(TrackKind::Video).last().unwrap()
                };
                let dur = fps.frames_round(crate::model::DEFAULT_TEXT_SECS);
                let mut start = f;
                if let Some((corr, at_)) = self.snap(&[start, start + dur], &self.snap_targets(&[]))
                {
                    start = (start + corr).max(0);
                    self.tl.snap_at = Some(at_);
                }
                let color = if matches!(&*payload, DragPayload::Solid) {
                    theme::SOLID
                } else {
                    theme::TITLE
                };
                self.tl.ghosts.push((track, start, dur, color));
                if release && !self.project.tracks[track].locked {
                    egui::DragAndDrop::clear_payload(ui.ctx());
                    self.tl.snap_at = None;
                    match &*payload {
                        DragPayload::Title(i) => self.place_title(track, start, *i),
                        _ => {
                            let id = self.project.place_generator(
                                track,
                                start,
                                ClipSource::Solid {
                                    color: [30, 60, 110, 255],
                                },
                            );
                            self.select_only([id]);
                            self.mark_edit();
                        }
                    }
                }
            }
        }
    }

    /// Right-click menu of a keyframe marker (all properties keyed on that frame).
    fn keyframe_menu(&mut self, ui: &mut Ui, id: Id, at: i64) {
        use crate::model::{Ease, Param};
        let Some(c) = self.project.clip(id) else {
            return;
        };
        let keyed: Vec<Param> = Param::ALL
            .into_iter()
            .filter(|&p| c.props.get(p).key_index(at).is_some())
            .collect();
        let current = keyed
            .first()
            .and_then(|&p| c.props.get(p).keys.iter().find(|k| k.frame == at))
            .map(|k| k.ease);
        let names: Vec<&str> = keyed
            .iter()
            .map(|p| match p {
                Param::X => "Position X",
                Param::Y => "Position Y",
                Param::Zoom => "Zoom",
                Param::Rotation => "Rotation",
                Param::Opacity => "Opacity",
                Param::Volume => "Volume",
            })
            .collect();
        ui.label(
            egui::RichText::new(format!("Keyframe: {}", names.join(", ")))
                .small()
                .color(theme::TEXT_DIM),
        );
        ui.separator();
        let mut change: Option<Option<Ease>> = None;
        for e in Ease::ALL {
            if ui.radio(current == Some(e), e.name()).clicked() {
                change = Some(Some(e));
                ui.close();
            }
        }
        ui.separator();
        if super::menu_item(ui, "Delete Keyframe", "") {
            change = Some(None);
        }
        if let Some(what) = change
            && let Some(c) = self.project.clip_mut(id)
        {
            for p in keyed {
                let a = c.props.get_mut(p);
                match what {
                    Some(e) => a.set_ease(at, e),
                    None => a.toggle_key(at),
                }
            }
            self.mark_edit();
        }
    }

    fn timeline_context_menu(&mut self, resp: &egui::Response) {
        let hit = self.tl.context_hit;
        resp.context_menu(|ui| {
            ui.set_min_width(180.0);
            match hit {
                Hit::Clip { id, .. } => {
                    self.nesting_menu(ui);
                    if super::menu_item(ui, "Split at Playhead", "Ctrl+B") {
                        self.split_at_playhead();
                    }
                    if super::menu_item(ui, "Delete", "Del") {
                        self.delete_selection(false);
                    }
                    if super::menu_item(ui, "Ripple Delete", "Shift+Del") {
                        self.delete_selection(true);
                    }
                    ui.separator();
                    if super::menu_item(ui, "Copy", "Ctrl+C") {
                        self.copy_selection();
                    }
                    let linked = self.project.clip(id).is_some_and(|c| c.link.is_some());
                    if linked {
                        if super::menu_item(ui, "Unlink", "") {
                            self.set_link(false);
                        }
                    } else if self.selection.clips.len() > 1 && super::menu_item(ui, "Link", "") {
                        self.set_link(true);
                    }
                    if self
                        .project
                        .clip(id)
                        .is_some_and(|c| c.props.fade_in > 0 || c.props.fade_out > 0)
                        && super::menu_item(ui, "Remove Fades", "")
                    {
                        if let Some(c) = self.project.clip_mut(id) {
                            c.props.fade_in = 0;
                            c.props.fade_out = 0;
                        }
                        self.mark_edit();
                    }
                    if self.project.clip(id).is_some_and(|c| c.props.has_keys())
                        && super::menu_item(ui, "Remove Keyframes", "")
                    {
                        let playhead = self.playhead;
                        if let Some(c) = self.project.clip_mut(id) {
                            let lf = c.local_frame(playhead);
                            for p in crate::model::Param::ALL {
                                c.props.get_mut(p).clear_keys(lf);
                            }
                        }
                        self.mark_edit();
                    }
                }
                Hit::Key { id, at } => {
                    self.keyframe_menu(ui, id, at);
                }
                Hit::Transition { id, .. } => {
                    if super::menu_item(ui, "Delete Transition", "Del") {
                        self.selection.transition = Some(id);
                        self.delete_selection(false);
                    }
                }
                Hit::None => {
                    if super::menu_item(ui, "Paste", "Ctrl+V") {
                        self.paste();
                    }
                    if super::menu_item(ui, "Add Text at Playhead", "") {
                        self.add_title_at_playhead(0);
                    }
                    ui.separator();
                    if super::menu_item(ui, "Add Video Track", "") {
                        self.project.add_track(TrackKind::Video);
                        self.mark_edit();
                    }
                    if super::menu_item(ui, "Add Audio Track", "") {
                        self.project.add_track(TrackKind::Audio);
                        self.mark_edit();
                    }
                }
            }
        });
    }

    // -----------------------------------------------------------------------------------------
    // Painting

    fn paint_ruler(&self, painter: &Painter, ruler: Rect) {
        painter.rect_filled(ruler, 0.0, theme::HEADER);
        let p = painter.with_clip_rect(ruler);
        let fps = self.fps();
        let n = fps.nominal();
        let steps = [
            1,
            2,
            5,
            10,
            n,
            2 * n,
            5 * n,
            10 * n,
            15 * n,
            30 * n,
            60 * n,
            120 * n,
            300 * n,
            600 * n,
            900 * n,
            1800 * n,
            3600 * n,
            7200 * n,
        ];
        let lanes = Rect::from_x_y_ranges(ruler.x_range(), ruler.y_range());
        let major = steps
            .iter()
            .copied()
            .find(|s| *s as f32 * self.tl.ppf >= 96.0)
            .unwrap_or(7200 * n);
        let minor = if major % 5 == 0 && major >= 5 {
            major / 5
        } else if major % 2 == 0 {
            major / 2
        } else {
            major
        };
        let draw_minor = minor as f32 * self.tl.ppf >= 6.0;
        let f0 = self.tl.f(lanes, ruler.left()).floor() as i64;
        let f1 = self.tl.f(lanes, ruler.right()).ceil() as i64;
        let start = f0.div_euclid(minor) * minor;
        let mut f = start;
        while f <= f1 {
            let x = self.tl.x(lanes, f as f64).round() + 0.5;
            if f % major == 0 {
                p.vline(
                    x,
                    ruler.bottom() - 12.0..=ruler.bottom(),
                    Stroke::new(1.0, theme::TEXT_DIM),
                );
                if f >= 0 {
                    p.text(
                        pos2(x + 4.0, ruler.top() + 8.0),
                        Align2::LEFT_CENTER,
                        fps.timecode(f),
                        FontId::monospace(10.0),
                        theme::TEXT_DIM,
                    );
                }
            } else if draw_minor {
                p.vline(
                    x,
                    ruler.bottom() - 5.0..=ruler.bottom(),
                    Stroke::new(1.0, theme::BORDER),
                );
            }
            f += minor;
        }
        // In/out range.
        if let (Some(i), Some(o)) = (self.project.mark_in, self.project.mark_out)
            && o > i
        {
            let r = Rect::from_x_y_ranges(
                self.tl.x(lanes, i as f64)..=self.tl.x(lanes, o as f64),
                ruler.bottom() - 6.0..=ruler.bottom(),
            );
            p.rect_filled(r, 0.0, theme::ACCENT.gamma_multiply(0.6));
        }
        for (m, txt) in [(self.project.mark_in, "I"), (self.project.mark_out, "O")] {
            if let Some(m) = m {
                let x = self.tl.x(lanes, m as f64);
                p.text(
                    pos2(x, ruler.bottom() - 10.0),
                    Align2::CENTER_CENTER,
                    txt,
                    FontId::proportional(10.0),
                    theme::ACCENT,
                );
            }
        }
        // Playhead handle.
        let x = self.tl.x(lanes, self.playhead as f64);
        let y = ruler.bottom();
        p.add(Shape::convex_polygon(
            vec![
                pos2(x - 6.0, y - 14.0),
                pos2(x + 6.0, y - 14.0),
                pos2(x + 6.0, y - 6.0),
                pos2(x, y),
                pos2(x - 6.0, y - 6.0),
            ],
            theme::PLAYHEAD,
            Stroke::NONE,
        ));
        painter.hline(
            ruler.x_range(),
            ruler.bottom() - 0.5,
            Stroke::new(1.0, theme::BORDER),
        );
    }

    fn paint_headers(&mut self, ui: &mut Ui, headers: Rect, rows: &[Row]) {
        let painter = ui.painter_at(headers);
        painter.rect_filled(headers, 0.0, theme::PANEL);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(headers));
        child.set_clip_rect(headers);
        let mut toggles: Vec<(usize, u8)> = Vec::new();
        let mut menu_action: Option<(usize, u8)> = None;
        for row in rows {
            let t = &self.project.tracks[row.track];
            let r = Rect::from_x_y_ranges(headers.x_range(), row.rect.y_range());
            if !r.intersects(headers) {
                continue;
            }
            let bg = match t.kind {
                TrackKind::Video => theme::HEADER,
                TrackKind::Audio => Color32::from_rgb(0x24, 0x28, 0x26),
            };
            painter.rect_filled(r, 0.0, bg);
            painter.hline(r.x_range(), r.bottom() + 0.5, Stroke::new(1.0, theme::BG));
            let label = self.project.track_label(row.track);
            painter.text(
                pos2(r.left() + 12.0, r.top() + 14.0),
                Align2::LEFT_CENTER,
                &label,
                FontId::proportional(13.0),
                theme::TEXT,
            );
            let sub = match t.kind {
                TrackKind::Video => "Video",
                TrackKind::Audio => "Audio",
            };
            painter.text(
                pos2(r.left() + 12.0, r.top() + 30.0),
                Align2::LEFT_CENTER,
                format!("{sub} · {}", t.clips.len()),
                FontId::proportional(10.5),
                theme::TEXT_DIM,
            );
            let b1 = Rect::from_min_size(pos2(r.right() - 58.0, r.top() + 5.0), vec2(24.0, 20.0));
            let b2 = Rect::from_min_size(pos2(r.right() - 30.0, r.top() + 5.0), vec2(24.0, 20.0));
            let (icon_on, icon_off, tip) = match t.kind {
                TrackKind::Video => ("👁", "👁", "Show / hide track"),
                TrackKind::Audio => ("🔊", "🔇", "Mute track"),
            };
            let enabled = t.enabled;
            let locked = t.locked;
            let resp = child.put(
                b1,
                egui::Button::new(if enabled { icon_on } else { icon_off })
                    .small()
                    .selected(!enabled),
            );
            if resp.on_hover_text(tip).clicked() {
                toggles.push((row.track, 0));
            }
            let resp = child.put(b2, egui::Button::new("🔒").small().selected(locked));
            if resp.on_hover_text("Lock track").clicked() {
                toggles.push((row.track, 1));
            }
            let hr = child.interact(r, child.scope_id().with(("hdr", row.track)), Sense::click());
            let track = row.track;
            hr.context_menu(|ui| {
                if super::menu_item(ui, "Add Video Track", "") {
                    menu_action = Some((track, 0));
                }
                if super::menu_item(ui, "Add Audio Track", "") {
                    menu_action = Some((track, 1));
                }
                if super::menu_item(ui, "Delete Track", "") {
                    menu_action = Some((track, 2));
                }
            });
        }
        for (t, which) in toggles {
            let tr = &mut self.project.tracks[t];
            if which == 0 {
                tr.enabled = !tr.enabled;
            } else {
                tr.locked = !tr.locked;
            }
            self.mark_edit();
        }
        if let Some((t, a)) = menu_action {
            match a {
                0 => {
                    self.project.add_track(TrackKind::Video);
                }
                1 => {
                    self.project.add_track(TrackKind::Audio);
                }
                _ => {
                    let ids: std::collections::HashSet<Id> =
                        self.project.tracks[t].clips.iter().map(|c| c.id).collect();
                    for id in &ids {
                        self.selection.clips.remove(id);
                    }
                    self.project.remove_track(t);
                }
            }
            self.mark_edit();
        }
    }

    fn paint_lanes(
        &self,
        ui: &Ui,
        painter: &Painter,
        lanes: Rect,
        rows: &[Row],
        resp: &egui::Response,
    ) {
        let p = painter.with_clip_rect(lanes);
        let hover_pos = resp.hover_pos();
        let hover = hover_pos
            .map(|h| self.hit(rows, lanes, h))
            .unwrap_or(Hit::None);
        // Row backgrounds.
        for (i, row) in rows.iter().enumerate() {
            let t = &self.project.tracks[row.track];
            let mut c = if i % 2 == 0 {
                theme::TRACK
            } else {
                theme::TRACK_ALT
            };
            if !t.enabled {
                c = c.gamma_multiply(0.7);
            }
            p.rect_filled(row.rect, 0.0, c);
        }
        // Divider between video and audio.
        if let Some(first_audio) = rows
            .iter()
            .find(|r| self.project.tracks[r.track].kind == TrackKind::Audio)
        {
            let y = first_audio.rect.top() - SECTION_GAP / 2.0;
            p.hline(lanes.x_range(), y, Stroke::new(2.0, theme::BORDER));
        }
        // In/out range shading.
        if let (Some(i), Some(o)) = (self.project.mark_in, self.project.mark_out)
            && o > i
        {
            let r = Rect::from_x_y_ranges(
                self.tl.x(lanes, i as f64)..=self.tl.x(lanes, o as f64),
                lanes.y_range(),
            );
            p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(232, 134, 50, 10));
        }

        let moving: Vec<Id> = match &self.tl.drag {
            Some(Drag::Move { ids, .. }) => ids.clone(),
            _ => Vec::new(),
        };
        for row in rows {
            let t = &self.project.tracks[row.track];
            for (ci, c) in t.clips.iter().enumerate() {
                let (x0, x1) = self.clip_x_range(lanes, c);
                if x1 < lanes.left() || x0 > lanes.right() {
                    continue;
                }
                let r = Rect::from_x_y_ranges(
                    x0..=x1.max(x0 + 1.0),
                    row.rect.top() + 1.0..=row.rect.bottom() - 1.0,
                );
                let sel = self.selection.clips.contains(&c.id);
                let hovered = matches!(hover, Hit::Clip { id, .. } if id == c.id);
                let dim = if moving.contains(&c.id) { 0.35 } else { 1.0 };
                self.paint_clip(&p, lanes, r, c, t, sel, hovered, dim);
                // Transition into this clip.
                if let Some(tr) = c.transition_in
                    && t.prev_adjacent(ci).is_some()
                {
                    let tx0 = self.tl.x(lanes, (c.start - tr.before()) as f64);
                    let tx1 = self
                        .tl
                        .x(lanes, (c.start + tr.after()) as f64)
                        .max(tx0 + 8.0);
                    let tr_rect = Rect::from_x_y_ranges(
                        tx0..=tx1,
                        row.rect.top() + row.rect.height() * 0.3
                            ..=row.rect.bottom() - row.rect.height() * 0.15,
                    );
                    let selected = self.selection.transition == Some(c.id);
                    p.rect_filled(
                        tr_rect,
                        3.0,
                        Color32::from_rgba_unmultiplied(220, 220, 230, 150),
                    );
                    p.line_segment(
                        [tr_rect.left_bottom(), tr_rect.right_top()],
                        Stroke::new(1.0, Color32::from_black_alpha(120)),
                    );
                    if tr_rect.width() > 70.0 {
                        let name = match t.kind {
                            TrackKind::Audio => "Cross Fade",
                            TrackKind::Video => tr.kind.name(),
                        };
                        p.with_clip_rect(tr_rect).text(
                            tr_rect.center(),
                            Align2::CENTER_CENTER,
                            name,
                            FontId::proportional(10.5),
                            Color32::from_rgb(30, 30, 34),
                        );
                    }
                    let stroke = if selected {
                        Stroke::new(2.0, theme::SELECT)
                    } else {
                        Stroke::new(1.0, Color32::from_black_alpha(140))
                    };
                    p.rect_stroke(tr_rect, 3.0, stroke, StrokeKind::Inside);
                }
            }
        }

        // Move ghosts.
        if let Some(Drag::Move {
            ids,
            kind,
            delta,
            track_delta,
            ..
        }) = &self.tl.drag
        {
            for &id in ids {
                let Some(c) = self.project.clip(id) else {
                    continue;
                };
                let Some(t) = self.project.clip_track(id) else {
                    continue;
                };
                let nt = if self.project.tracks[t].kind == *kind {
                    self.project.shifted_track(t, *track_delta)
                } else {
                    t
                };
                if let Some(row) = rows.iter().find(|r| r.track == nt) {
                    let mut g = c.clone();
                    g.start += delta;
                    let (x0, x1) = self.clip_x_range(lanes, &g);
                    let r = Rect::from_x_y_ranges(
                        x0..=x1,
                        row.rect.top() + 1.0..=row.rect.bottom() - 1.0,
                    );
                    self.paint_clip(
                        &p,
                        lanes,
                        r,
                        &g,
                        &self.project.tracks[nt],
                        true,
                        false,
                        0.85,
                    );
                }
            }
        }
        // Drop ghosts.
        for &(t, s, d, color) in &self.tl.ghosts {
            if let Some(row) = rows.iter().find(|r| r.track == t) {
                let r = Rect::from_x_y_ranges(
                    self.tl.x(lanes, s as f64)..=self.tl.x(lanes, (s + d) as f64),
                    row.rect.top() + 1.0..=row.rect.bottom() - 1.0,
                );
                p.rect_filled(r, 3.0, color.gamma_multiply(0.55));
                p.rect_stroke(r, 3.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
            }
        }
        if let Some((t, cut)) = self.tl.drop_cut
            && let Some(row) = rows.iter().find(|r| r.track == t)
        {
            let x = self.tl.x(lanes, cut as f64);
            let r = Rect::from_center_size(
                pos2(x, row.rect.center().y),
                vec2(24.0, row.rect.height() - 6.0),
            );
            p.rect_filled(r, 3.0, Color32::from_white_alpha(120));
            p.rect_stroke(r, 3.0, Stroke::new(2.0, theme::SELECT), StrokeKind::Inside);
        }
        // Marquee.
        if let Some(Drag::Marquee { origin, .. }) = &self.tl.drag
            && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
        {
            let r = Rect::from_two_pos(*origin, pos);
            p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(255, 176, 64, 25));
            p.rect_stroke(r, 0.0, Stroke::new(1.0, theme::SELECT), StrokeKind::Inside);
        }
        // Blade preview.
        if self.tool == Tool::Blade
            && let (Some(h), Hit::Clip { .. }) = (hover_pos, hover)
            && let Some(row) = rows.iter().find(|r| r.rect.y_range().contains(h.y))
        {
            let mut f = self.tl.f(lanes, h.x).round() as i64;
            if self.snapping && ((self.playhead - f).abs() as f32) * self.tl.ppf < SNAP_PX {
                f = self.playhead;
            }
            let x = self.tl.x(lanes, f as f64);
            p.vline(
                x,
                row.rect.y_range(),
                Stroke::new(2.0, Color32::from_rgb(255, 80, 80)),
            );
        }
        // Snap indicator.
        if let Some(s) = self.tl.snap_at {
            let x = self.tl.x(lanes, s as f64);
            p.vline(
                x,
                lanes.y_range(),
                Stroke::new(1.0, Color32::from_rgb(255, 230, 120)),
            );
        }
        // Playhead.
        let x = self.tl.x(lanes, self.playhead as f64);
        p.vline(x, lanes.y_range(), Stroke::new(1.5, theme::PLAYHEAD));
        if let Some(tp) = self.tl.trim_preview {
            let x = self.tl.x(lanes, tp as f64);
            p.vline(
                x,
                lanes.y_range(),
                Stroke::new(1.0, Color32::from_white_alpha(90)),
            );
        }
        // Empty-timeline hint.
        if self.project.is_empty() && self.tl.ghosts.is_empty() {
            let v1 = self.project.tracks_of(TrackKind::Video)[0];
            let at = rows
                .iter()
                .find(|r| r.track == v1)
                .map(|r| pos2(lanes.center().x, r.rect.center().y))
                .unwrap_or(lanes.center());
            p.text(
                at,
                Align2::CENTER_CENTER,
                "Drag clips here from the Media Pool",
                FontId::proportional(15.0),
                theme::TEXT_DIM.gamma_multiply(0.7),
            );
        }
    }

    /// Diamonds along the bottom of a clip for its keyframes (brighter when selected).
    fn paint_keyframes(
        &self,
        p: &Painter,
        lanes: Rect,
        rect: Rect,
        clip: &Clip,
        selected: bool,
        alpha: f32,
    ) {
        if !clip.props.has_keys() || rect.height() < 20.0 {
            return;
        }
        let y = rect.bottom() - KEY_ZONE / 2.0;
        let (fill, line) = if selected {
            (theme::ACCENT, Color32::from_black_alpha(200))
        } else {
            (
                Color32::from_white_alpha(170),
                Color32::from_black_alpha(140),
            )
        };
        let playhead_local = clip
            .contains(self.playhead)
            .then(|| clip.local_frame(self.playhead));
        let mut last_x = f32::MIN;
        for k in clip.props.key_frames() {
            let f = clip.timeline_frame(k);
            if !clip.contains(f) {
                continue;
            }
            // Kept inside the clip so markers on its first or last frame stay visible.
            let x = self.tl.x(lanes, f as f64).clamp(
                rect.left() + 5.0,
                (rect.right() - 5.0).max(rect.left() + 5.0),
            );
            if x < lanes.left() - 6.0 || x > lanes.right() + 6.0 || x - last_x < 3.0 {
                continue;
            }
            last_x = x;
            let s = if playhead_local == Some(k) { 5.0 } else { 4.0 };
            let c = pos2(x, y);
            let pts = vec![
                c + vec2(0.0, -s),
                c + vec2(s, 0.0),
                c + vec2(0.0, s),
                c + vec2(-s, 0.0),
            ];
            p.add(Shape::convex_polygon(
                pts,
                fill.gamma_multiply(alpha),
                Stroke::new(1.0, line),
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_clip(
        &self,
        p: &Painter,
        lanes: Rect,
        rect: Rect,
        clip: &Clip,
        track: &Track,
        selected: bool,
        hovered: bool,
        alpha: f32,
    ) {
        let mut base = clip_color(clip, track.kind);
        if !track.enabled {
            base = base.gamma_multiply(0.45);
        }
        if hovered && !selected {
            base = base.gamma_multiply(1.12);
        }
        let base = base.gamma_multiply(alpha);
        let r = CornerRadius::same(3);
        p.rect_filled(rect, r, base);
        let cp = p.with_clip_rect(rect.intersect(lanes));
        let band_h = 15.0f32.min(rect.height() * 0.3);
        let band = Rect::from_min_size(rect.min, vec2(rect.width(), band_h));
        cp.rect_filled(
            band,
            CornerRadius {
                nw: 3,
                ne: 3,
                sw: 0,
                se: 0,
            },
            Color32::from_black_alpha((60.0 * alpha) as u8),
        );
        let body = Rect::from_min_max(pos2(rect.left(), band.bottom()), rect.max);
        let fps = self.fps();

        match (track.kind, &clip.source) {
            (TrackKind::Video, ClipSource::Media { path }) => {
                if let Some(tex) = self.thumbs.get(path) {
                    let [tw, th] = tex.resolution();
                    let h = (body.height() - 4.0).max(4.0);
                    let w = h * tw as f32 / th as f32;
                    let tint = Color32::WHITE
                        .gamma_multiply(alpha * if track.enabled { 1.0 } else { 0.5 });
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    let first =
                        Rect::from_min_size(pos2(body.left() + 2.0, body.top() + 2.0), vec2(w, h));
                    cp.image(tex.id(), first, uv, tint);
                    if rect.width() > w * 2.0 + 12.0 {
                        let last = Rect::from_min_size(
                            pos2(body.right() - 2.0 - w, body.top() + 2.0),
                            vec2(w, h),
                        );
                        cp.image(tex.id(), last, uv, tint);
                    }
                }
            }
            (TrackKind::Video, ClipSource::Text(style)) => {
                let text = style.text.replace('\n', " ");
                cp.text(
                    pos2(body.left() + 8.0, body.center().y),
                    Align2::LEFT_CENTER,
                    format!("T  {text}"),
                    FontId::proportional(12.0),
                    Color32::WHITE.gamma_multiply(0.85 * alpha),
                );
            }
            (TrackKind::Video, ClipSource::Solid { color }) => {
                let sw = Rect::from_min_size(
                    pos2(body.left() + 4.0, body.top() + 4.0),
                    vec2(18.0, (body.height() - 8.0).max(4.0)),
                );
                cp.rect_filled(sw, 2.0, Color32::from_rgb(color[0], color[1], color[2]));
            }
            (TrackKind::Audio, ClipSource::Media { path }) => {
                if let Some(peaks) = self.waves.get(path) {
                    let mut mesh = Mesh::default();
                    let col = Color32::from_rgb(0x9b, 0xe0, 0xb4)
                        .gamma_multiply(alpha * if track.enabled { 0.9 } else { 0.4 });
                    let mid = body.center().y;
                    let half = body.height() * 0.46;
                    let x0 = body.left().max(lanes.left()).floor();
                    let x1 = body.right().min(lanes.right());
                    let off_secs = fps.secs(clip.offset);
                    let rate = crate::decode::WAVEFORM_RATE as f64;
                    let fpsf = fps.as_f64();
                    let mut x = x0;
                    while x < x1 {
                        let fa = self.tl.f(lanes, x) - clip.start as f64;
                        let fb = self.tl.f(lanes, x + 1.0) - clip.start as f64;
                        let i0 = ((off_secs + fa / fpsf) * rate).floor().max(0.0) as usize;
                        let i1 = (((off_secs + fb / fpsf) * rate).ceil() as usize).max(i0 + 1);
                        let stride = ((i1 - i0) / 24).max(1);
                        let mut peak = 0f32;
                        let mut i = i0;
                        while i < i1.min(peaks.len()) {
                            peak = peak.max(peaks[i]);
                            i += stride;
                        }
                        let tf = clip.start as f64 + (fa + fb) / 2.0;
                        let g = (peak * clip.props.volume.at(clip.local(tf)) * clip.fade_gain(tf))
                            .min(1.0);
                        let h = (g * half).max(0.5);
                        mesh.add_colored_rect(
                            Rect::from_min_max(pos2(x, mid - h), pos2(x + 1.0, mid + h)),
                            col,
                        );
                        x += 1.0;
                    }
                    cp.add(Shape::mesh(mesh));
                }
            }
            _ => {}
        }

        // Name.
        let name = self.project.clip_name(clip);
        if rect.width() > 24.0 {
            let mut label = name;
            let op = &clip.props.opacity;
            if !op.is_animated() && op.value < 0.999 && track.kind == TrackKind::Video {
                label = format!("{label}  ·  {:.0}%", op.value * 100.0);
            }
            if let Some(rel) = clip.media()
                && self.is_offline(rel)
            {
                label = format!("{label}  ·  offline");
            }
            cp.text(
                pos2(rect.left() + 5.0, band.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(11.0),
                Color32::WHITE.gamma_multiply(0.92 * alpha),
            );
        }

        // Fades.
        let fade_color = Color32::from_black_alpha((110.0 * alpha) as u8);
        if clip.props.fade_in > 0 {
            let w = clip.props.fade_in as f32 * self.tl.ppf;
            cp.add(Shape::convex_polygon(
                vec![
                    rect.left_top(),
                    pos2(rect.left() + w, rect.top()),
                    rect.left_bottom(),
                ],
                fade_color,
                Stroke::NONE,
            ));
            cp.line_segment(
                [rect.left_bottom(), pos2(rect.left() + w, rect.top())],
                Stroke::new(1.0, Color32::from_white_alpha(120)),
            );
        }
        if clip.props.fade_out > 0 {
            let w = clip.props.fade_out as f32 * self.tl.ppf;
            cp.add(Shape::convex_polygon(
                vec![
                    pos2(rect.right() - w, rect.top()),
                    rect.right_top(),
                    rect.right_bottom(),
                ],
                fade_color,
                Stroke::NONE,
            ));
            cp.line_segment(
                [pos2(rect.right() - w, rect.top()), rect.right_bottom()],
                Stroke::new(1.0, Color32::from_white_alpha(120)),
            );
        }
        if (hovered || selected) && rect.width() > 30.0 && alpha > 0.5 {
            for x in [
                rect.left() + clip.props.fade_in as f32 * self.tl.ppf,
                rect.right() - clip.props.fade_out as f32 * self.tl.ppf,
            ] {
                let h = Rect::from_center_size(
                    pos2(
                        x.clamp(rect.left() + 4.0, rect.right() - 4.0),
                        rect.top() + 5.0,
                    ),
                    vec2(7.0, 7.0),
                );
                cp.rect_filled(h, 1.0, Color32::WHITE);
            }
        }

        if let Some(rel) = clip.media()
            && self.is_offline(rel)
        {
            cp.rect_filled(
                rect,
                r,
                Color32::from_rgba_unmultiplied(160, 20, 30, (110.0 * alpha) as u8),
            );
        }
        self.paint_keyframes(&cp, lanes, rect, clip, selected, alpha);

        let stroke = if selected {
            Stroke::new(2.0, theme::SELECT)
        } else {
            Stroke::new(1.0, Color32::from_black_alpha(110))
        };
        p.rect_stroke(rect, r, stroke, StrokeKind::Inside);
        if track.locked {
            cp.rect_filled(rect, r, Color32::from_black_alpha(60));
        }
    }
}
