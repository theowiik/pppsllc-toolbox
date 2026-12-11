//! The playlist: arranges pattern clips on tracks to make the song.

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};

use super::piano_roll::wheel_delta;
use super::widgets::*;
use super::{App, EditCommand, Focus};
use crate::audio::PlayMode;
use crate::project::*;

const PICKER_W: f32 = 130.0;
const HEADER_W: f32 = 112.0;
const RULER_H: f32 = 22.0;
const CLIP_TITLE_H: f32 = 14.0;

const SNAPS: [(&str, u32); 5] = [
    ("None", 1),
    ("Step", STEP),
    ("Beat", PPQ),
    ("Bar", BAR),
    ("2 bars", 2 * BAR),
];

enum ClipDrag {
    Move {
        origin: Vec<(usize, Clip)>,
        anchor_tick: f64,
        anchor_track: i32,
        grabbed: usize,
    },
    Resize {
        origin: Vec<(usize, Clip)>,
        anchor_tick: f64,
        grabbed: usize,
    },
    Select {
        start: Pos2,
        additive: bool,
    },
    Erase,
    Pan,
    Seek,
}

pub struct PlaylistState {
    scroll_x: f32,
    scroll_y: f32,
    zoom_x: f32,
    track_h: f32,
    snap: u32,
    selected: BTreeSet<usize>,
    drag: Option<ClipDrag>,
    clipboard: Vec<Clip>,
    rename_track: Option<(usize, String)>,
    rename_pattern: Option<(Id, String)>,
}

impl Default for PlaylistState {
    fn default() -> Self {
        PlaylistState {
            scroll_x: 0.0,
            scroll_y: 0.0,
            zoom_x: 0.11,
            track_h: 44.0,
            snap: BAR,
            selected: BTreeSet::new(),
            drag: None,
            clipboard: Vec::new(),
            rename_track: None,
            rename_pattern: None,
        }
    }
}

impl PlaylistState {
    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.drag = None;
    }
}

#[derive(Clone, Copy)]
struct View {
    grid: Rect,
    sx: f32,
    zx: f32,
    sy: f32,
    th: f32,
}

impl View {
    fn x(&self, tick: f64) -> f32 {
        self.grid.left() + (tick as f32 - self.sx) * self.zx
    }
    fn tick(&self, x: f32) -> f64 {
        (self.sx + (x - self.grid.left()) / self.zx) as f64
    }
    fn y(&self, track: usize) -> f32 {
        self.grid.top() + (track as f32 - self.sy) * self.th
    }
    fn track(&self, y: f32) -> i32 {
        ((y - self.grid.top()) / self.th + self.sy).floor() as i32
    }
    fn clip_rect(&self, c: &Clip) -> Rect {
        let y = self.y(c.track);
        Rect::from_min_max(
            pos2(self.x(c.start as f64), y + 1.0),
            pos2(self.x(c.end() as f64), y + self.th - 1.0),
        )
    }
}

fn snap_floor(t: f64, snap: u32) -> u32 {
    let s = snap.max(1) as f64;
    ((t.max(0.0) / s).floor() * s) as u32
}

fn snap_round(t: f64, snap: u32) -> i64 {
    let s = snap.max(1) as f64;
    ((t / s).round() * s) as i64
}

fn hit_clip(clips: &[Clip], view: View, p: Pos2) -> Option<(usize, bool)> {
    for (i, c) in clips.iter().enumerate().rev() {
        let r = view.clip_rect(c);
        if r.contains(p) {
            let handle = (r.width() / 4.0).min(7.0);
            return Some((i, p.x >= r.right() - handle));
        }
    }
    None
}

impl App {
    pub(super) fn playlist_view(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, BG);
        let mut toolbar_ui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            full.min + vec2(8.0, 4.0),
            vec2(full.width() - 16.0, 24.0),
        )));
        self.playlist_toolbar(&mut toolbar_ui);
        let body = Rect::from_min_max(full.min + vec2(0.0, 32.0), full.max);

        let picker = Rect::from_min_max(body.min, pos2(body.left() + PICKER_W, body.bottom()));
        let mut picker_ui = ui.new_child(egui::UiBuilder::new().max_rect(picker.shrink(4.0)));
        self.pattern_list(&mut picker_ui);

        let area = Rect::from_min_max(pos2(picker.right(), body.top()), body.max);
        let resp = ui.interact(
            area,
            ui.scope_id().with("playlist_area"),
            Sense::click_and_drag(),
        );
        let headers = Rect::from_min_max(
            pos2(area.left(), area.top() + RULER_H),
            pos2(area.left() + HEADER_W, area.bottom()),
        );
        let grid = Rect::from_min_max(pos2(headers.right(), headers.top()), area.max);
        let ruler = Rect::from_min_max(
            pos2(grid.left(), area.top()),
            pos2(area.right(), grid.top()),
        );

        self.playlist_scroll(ui, &resp, grid);
        let view = View {
            grid,
            sx: self.playlist.scroll_x,
            zx: self.playlist.zoom_x,
            sy: self.playlist.scroll_y,
            th: self.playlist.track_h,
        };
        self.playlist_input(ui, &resp, view, headers, ruler);
        self.playlist_paint(ui, area, view, headers, ruler);
        self.track_headers(ui, view, headers);
    }

    fn playlist_toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Playlist").strong().size(14.0));
            ui.label(RichText::new(format!("· {}", self.project.name)).color(TEXT_DIM));
            ui.separator();
            ui.label(RichText::new("Snap").color(TEXT_DIM));
            let label = SNAPS.iter().find(|(_, t)| *t == self.playlist.snap).map(|(l, _)| *l).unwrap_or("?");
            egui::ComboBox::from_id_salt("playlist_snap").width(70.0).selected_text(label).show_ui(ui, |ui| {
                for (l, t) in SNAPS {
                    ui.selectable_value(&mut self.playlist.snap, t, l);
                }
            });
            if ui.small_button("-").on_hover_text("Zoom out (Ctrl+wheel)").clicked() {
                self.playlist.zoom_x = (self.playlist.zoom_x / 1.25).max(0.01);
            }
            if ui.small_button("+").on_hover_text("Zoom in").clicked() {
                self.playlist.zoom_x = (self.playlist.zoom_x * 1.25).min(1.5);
            }
            ui.separator();
            ui.label(
                RichText::new("Click: paint the selected pattern · Right click: delete · Double click: edit pattern")
                    .color(TEXT_DIM)
                    .small(),
            );
        });
    }

    fn pattern_list(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Patterns").color(TEXT_DIM).small());
        let mut action: Option<(Id, &'static str)> = None;
        egui::ScrollArea::vertical()
            .id_salt("pattern_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for p in &self.project.patterns {
                    let selected = p.id == self.pattern;
                    if let Some((rid, text)) = &mut self.playlist.rename_pattern
                        && *rid == p.id
                    {
                        let r =
                            ui.add(egui::TextEdit::singleline(text).desired_width(PICKER_W - 12.0));
                        r.request_focus();
                        if r.lost_focus() {
                            action = Some((p.id, "rename_done"));
                        }
                        continue;
                    }
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
                    let color = rgb(p.color);
                    let fill = if selected {
                        shade(color, 0.5)
                    } else if resp.hovered() {
                        Color32::from_rgb(46, 47, 51)
                    } else {
                        Color32::from_rgb(33, 34, 38)
                    };
                    ui.painter().rect_filled(rect, 3, fill);
                    ui.painter().rect_filled(
                        Rect::from_min_size(rect.min, vec2(4.0, rect.height())),
                        2,
                        color,
                    );
                    ui.painter().with_clip_rect(rect).text(
                        pos2(rect.left() + 9.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        &p.name,
                        FontId::proportional(12.0),
                        TEXT,
                    );
                    if resp.clicked() {
                        action = Some((p.id, "select"));
                    }
                    if resp.double_clicked() {
                        action = Some((p.id, "rename"));
                    }
                    resp.context_menu(|ui| {
                        for (label, a) in [
                            ("Rename", "rename"),
                            ("Duplicate", "duplicate"),
                            ("Delete", "delete"),
                        ] {
                            if ui.button(label).clicked() {
                                action = Some((p.id, a));
                                ui.close();
                            }
                        }
                    });
                }
                if ui.small_button("+ New pattern").clicked() {
                    action = Some((0, "new"));
                }
            });
        if let Some((id, a)) = action {
            match a {
                "select" => self.pattern = id,
                "rename" => {
                    let name = self
                        .project
                        .pattern(id)
                        .map(|p| p.name.clone())
                        .unwrap_or_default();
                    self.playlist.rename_pattern = Some((id, name));
                }
                "rename_done" => {
                    if let Some((id, text)) = self.playlist.rename_pattern.take()
                        && let Some(p) = self.project.pattern_mut(id)
                        && !text.trim().is_empty()
                    {
                        p.name = text.trim().to_string();
                    }
                }
                "duplicate" => {
                    if let Some(new) = self.project.duplicate_pattern(id) {
                        self.pattern = new;
                    }
                }
                "delete" => {
                    self.project.remove_pattern(id);
                    self.playlist.clear_selection();
                    self.validate_selection();
                }
                "new" => self.pattern = self.project.add_pattern(),
                _ => {}
            }
        }
    }

    fn playlist_scroll(&mut self, ui: &Ui, resp: &egui::Response, grid: Rect) {
        let st = &mut self.playlist;
        if resp.hovered() {
            let d = wheel_delta(ui);
            if d != Vec2::ZERO {
                let m = ui.input(|i| i.modifiers);
                if m.command {
                    let px = ui
                        .input(|i| i.pointer.hover_pos())
                        .map(|p| p.x)
                        .unwrap_or(grid.left());
                    let tick = st.scroll_x + (px - grid.left()).max(0.0) / st.zoom_x;
                    st.zoom_x = (st.zoom_x * (1.0 + d.y * 0.002)).clamp(0.01, 1.5);
                    st.scroll_x = tick - (px - grid.left()).max(0.0) / st.zoom_x;
                } else if m.alt {
                    st.track_h = (st.track_h * (1.0 + d.y * 0.002)).clamp(22.0, 120.0);
                } else if m.shift {
                    let amount = if d.x != 0.0 { d.x } else { d.y };
                    st.scroll_x -= amount / st.zoom_x;
                } else {
                    st.scroll_y -= d.y / st.track_h;
                    st.scroll_x -= d.x / st.zoom_x;
                }
            }
        }
        let tracks = self.project.playlist.tracks.len() as f32;
        let visible = grid.height() / st.track_h;
        st.scroll_x = st.scroll_x.max(0.0);
        st.scroll_y = st.scroll_y.clamp(0.0, (tracks - visible + 0.5).max(0.0));
    }

    fn playlist_input(
        &mut self,
        ui: &Ui,
        resp: &egui::Response,
        view: View,
        headers: Rect,
        ruler: Rect,
    ) {
        let modifiers = ui.input(|i| i.modifiers);
        let snap = if modifiers.alt {
            1
        } else {
            self.playlist.snap.max(1)
        };
        let press = press_event(ui, resp.rect);
        let pos = ui.input(|i| i.pointer.latest_pos());
        let tracks = self.project.playlist.tracks.len();

        if let Some(p) = resp.hover_pos()
            && view.grid.contains(p)
            && self.playlist.drag.is_none()
            && let Some((_, edge)) = hit_clip(&self.project.playlist.clips, view, p)
        {
            ui.ctx().set_cursor_icon(if edge {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::Grab
            });
        }

        if resp.double_clicked()
            && let Some(p) = pos
            && let Some((idx, _)) = hit_clip(&self.project.playlist.clips, view, p)
        {
            self.pattern = self.project.playlist.clips[idx].pattern;
            self.show_rack = true;
            self.playlist.drag = None;
            return;
        }

        if let Some((button, p, _)) = press {
            let p_primary = button == egui::PointerButton::Primary;
            let p_secondary = button == egui::PointerButton::Secondary;
            let p_middle = button == egui::PointerButton::Middle;
            self.focus = Focus::Playlist;
            let pattern_len = self
                .project
                .pattern(self.pattern)
                .map(|p| p.len_ticks())
                .unwrap_or(BAR);
            let pattern = self.pattern;
            let clips = &mut self.project.playlist.clips;
            let st = &mut self.playlist;
            if p_middle {
                st.drag = Some(ClipDrag::Pan);
            } else if ruler.contains(p) {
                st.drag = Some(ClipDrag::Seek);
            } else if headers.contains(p) {
                // Handled by the track header widgets.
            } else if view.grid.contains(p) {
                if p_secondary {
                    st.drag = Some(ClipDrag::Erase);
                    st.selected.clear();
                } else if p_primary {
                    let hit = hit_clip(clips, view, p);
                    if modifiers.command {
                        st.drag = Some(ClipDrag::Select {
                            start: p,
                            additive: modifiers.shift,
                        });
                        if !modifiers.shift {
                            st.selected.clear();
                        }
                    } else if let Some((idx, edge)) = hit {
                        if modifiers.shift && !edge {
                            if !st.selected.remove(&idx) {
                                st.selected.insert(idx);
                            }
                        } else {
                            if !st.selected.contains(&idx) {
                                st.selected.clear();
                                st.selected.insert(idx);
                            }
                            let origin: Vec<(usize, Clip)> =
                                st.selected.iter().map(|&i| (i, clips[i].clone())).collect();
                            let anchor_tick = view.tick(p.x);
                            st.drag = Some(if edge {
                                ClipDrag::Resize {
                                    origin,
                                    anchor_tick,
                                    grabbed: idx,
                                }
                            } else {
                                ClipDrag::Move {
                                    origin,
                                    anchor_tick,
                                    anchor_track: view.track(p.y),
                                    grabbed: idx,
                                }
                            });
                        }
                    } else {
                        let track = view.track(p.y);
                        if track >= 0 && (track as usize) < tracks {
                            let clip = Clip {
                                pattern,
                                track: track as usize,
                                start: snap_floor(view.tick(p.x), snap),
                                len: pattern_len,
                            };
                            clips.push(clip.clone());
                            let idx = clips.len() - 1;
                            st.selected.clear();
                            st.selected.insert(idx);
                            st.drag = Some(ClipDrag::Move {
                                origin: vec![(idx, clip)],
                                anchor_tick: view.tick(p.x),
                                anchor_track: track,
                                grabbed: idx,
                            });
                        }
                    }
                }
            }
        }

        let down = ui.input(|i| i.pointer.any_down());
        if let Some(p) = pos
            && (down || press.is_some())
        {
            let delta = ui.input(|i| i.pointer.delta());
            let mut seek = None;
            let clips = &mut self.project.playlist.clips;
            let st = &mut self.playlist;
            match &st.drag {
                Some(ClipDrag::Move {
                    origin,
                    anchor_tick,
                    anchor_track,
                    grabbed,
                }) => {
                    let g = origin
                        .iter()
                        .find(|(i, _)| i == grabbed)
                        .map(|(_, c)| c.clone())
                        .unwrap_or(origin[0].1.clone());
                    let new_start = snap_round(g.start as f64 + view.tick(p.x) - anchor_tick, snap);
                    let min_start = origin.iter().map(|(_, c)| c.start).min().unwrap_or(0) as i64;
                    let dt = (new_start - g.start as i64).max(-min_start);
                    let lo = origin.iter().map(|(_, c)| c.track).min().unwrap_or(0) as i32;
                    let hi = origin.iter().map(|(_, c)| c.track).max().unwrap_or(0) as i32;
                    let dtrack =
                        (view.track(p.y) - anchor_track).clamp(-lo, tracks as i32 - 1 - hi);
                    for (i, c0) in origin {
                        if let Some(c) = clips.get_mut(*i) {
                            c.start = (c0.start as i64 + dt) as u32;
                            c.track = (c0.track as i32 + dtrack) as usize;
                        }
                    }
                }
                Some(ClipDrag::Resize {
                    origin,
                    anchor_tick,
                    grabbed,
                }) => {
                    let g = origin
                        .iter()
                        .find(|(i, _)| i == grabbed)
                        .map(|(_, c)| c.clone())
                        .unwrap_or(origin[0].1.clone());
                    let new_end = snap_round(g.end() as f64 + view.tick(p.x) - anchor_tick, snap);
                    let min_len = snap.min(BAR) as i64;
                    let dlen = (new_end - g.end() as i64).max(min_len - g.len as i64);
                    for (i, c0) in origin {
                        if let Some(c) = clips.get_mut(*i) {
                            c.len = (c0.len as i64 + dlen).max(1) as u32;
                        }
                    }
                }
                Some(ClipDrag::Erase) => {
                    if let Some((idx, _)) = hit_clip(clips, view, p) {
                        clips.remove(idx);
                    }
                }
                Some(ClipDrag::Pan) => {
                    st.scroll_x = (st.scroll_x - delta.x / st.zoom_x).max(0.0);
                    st.scroll_y = (st.scroll_y - delta.y / st.track_h).max(0.0);
                }
                Some(ClipDrag::Seek) => seek = Some(snap_floor(view.tick(p.x), STEP) as f64),
                Some(ClipDrag::Select { .. }) | None => {}
            }
            if let Some(t) = seek {
                self.mode = PlayMode::Song;
                self.sync_transport();
                self.seek(t);
            }
        }

        if !down && let Some(drag) = self.playlist.drag.take() {
            if let ClipDrag::Select { start, additive } = drag
                && let Some(p) = pos
            {
                let r = Rect::from_two_pos(start, p);
                if !additive {
                    self.playlist.selected.clear();
                }
                for (i, c) in self.project.playlist.clips.iter().enumerate() {
                    if view.clip_rect(c).intersects(r) {
                        self.playlist.selected.insert(i);
                    }
                }
            }
            if matches!(drag, ClipDrag::Erase) {
                self.playlist.selected.clear();
            }
        }
    }

    fn playlist_paint(&mut self, ui: &Ui, area: Rect, view: View, headers: Rect, ruler: Rect) {
        let grid = view.grid;
        let painter = ui.painter_at(area);
        let gp = painter.with_clip_rect(grid);
        gp.rect_filled(grid, 0, GRID_BG);

        let tracks = self.project.playlist.tracks.len();
        for t in 0..=tracks {
            let y = view.y(t);
            if t < tracks && t % 2 == 1 {
                gp.rect_filled(
                    Rect::from_min_max(pos2(grid.left(), y), pos2(grid.right(), y + view.th)),
                    0,
                    Color32::from_rgb(26, 27, 31),
                );
            }
            gp.hline(grid.x_range(), y, Stroke::new(1.0, GRID_LINE));
        }
        let below = view.y(tracks);
        if below < grid.bottom() {
            gp.rect_filled(
                Rect::from_min_max(pos2(grid.left(), below), grid.max),
                0,
                Color32::from_black_alpha(60),
            );
        }

        let t0 = view.tick(grid.left()).max(0.0);
        let t1 = view.tick(grid.right());
        let beat_px = PPQ as f32 * view.zx;
        let every = if beat_px >= 8.0 { PPQ } else { BAR };
        let mut t = (t0 / every as f64).floor() as u32 * every;
        while (t as f64) <= t1 {
            let x = view.x(t as f64);
            let color = if t.is_multiple_of(4 * BAR) {
                GRID_BAR
            } else if t.is_multiple_of(BAR) {
                GRID_BEAT
            } else {
                GRID_LINE
            };
            gp.vline(x, grid.y_range(), Stroke::new(1.0, color));
            t += every;
        }

        // Clips.
        let title_font = FontId::proportional(11.0);
        for (i, clip) in self.project.playlist.clips.iter().enumerate() {
            let r = view.clip_rect(clip);
            if !r.intersects(grid) {
                continue;
            }
            let Some(pat) = self.project.pattern(clip.pattern) else {
                continue;
            };
            let color = rgb(pat.color);
            let selected = self.playlist.selected.contains(&i);
            let muted = self
                .project
                .playlist
                .tracks
                .get(clip.track)
                .is_some_and(|t| t.muted);
            let alpha = if muted { 0.45 } else { 1.0 };
            gp.rect_filled(r, 3, shade(color, 0.32 * alpha + 0.1));
            let title = Rect::from_min_max(
                r.min,
                pos2(r.right(), (r.top() + CLIP_TITLE_H).min(r.bottom())),
            );
            gp.rect_filled(title, CornerRadius3::TOP, shade(color, 0.75 * alpha));
            gp.with_clip_rect(title.intersect(grid)).text(
                pos2(title.left() + 4.0, title.center().y),
                Align2::LEFT_CENTER,
                &pat.name,
                title_font.clone(),
                Color32::from_black_alpha(220),
            );
            // Note preview, repeated for each loop of the pattern inside the clip.
            let body = Rect::from_min_max(
                pos2(r.left(), title.bottom() + 2.0),
                pos2(r.right(), r.bottom() - 2.0),
            );
            if body.height() > 4.0 {
                let all: Vec<&Note> = pat.notes.values().flatten().collect();
                if !all.is_empty() {
                    let (lo, hi) = all
                        .iter()
                        .fold((127u8, 0u8), |(lo, hi), n| (lo.min(n.key), hi.max(n.key)));
                    let span = (hi as f32 - lo as f32).max(1.0);
                    let plen = pat.len_ticks();
                    let reps = clip.len.div_ceil(plen);
                    let cp = gp.with_clip_rect(body.intersect(grid));
                    let note_color = shade(color, 1.25 * alpha);
                    for rep in 0..reps {
                        let base = clip.start + rep * plen;
                        if rep > 0 {
                            let x = view.x(base as f64);
                            cp.vline(
                                x,
                                body.y_range(),
                                Stroke::new(1.0, Color32::from_black_alpha(80)),
                            );
                        }
                        for n in &all {
                            if n.start >= plen || base + n.start >= clip.end() {
                                continue;
                            }
                            let x0 = view.x((base + n.start) as f64);
                            if x0 > grid.right() {
                                continue;
                            }
                            let x1 = view
                                .x((base + n.end().min(plen)).min(clip.end()) as f64)
                                .max(x0 + 1.5);
                            let y = if hi == lo {
                                body.center().y
                            } else {
                                body.bottom()
                                    - 2.0
                                    - (n.key - lo) as f32 / span * (body.height() - 4.0)
                            };
                            cp.hline(x0..=x1, y, Stroke::new(2.0, note_color));
                        }
                    }
                }
            }
            gp.rect_stroke(
                r,
                3,
                Stroke::new(
                    if selected { 2.0 } else { 1.0 },
                    if selected { SELECT } else { shade(color, 0.5) },
                ),
                StrokeKind::Inside,
            );
        }

        if let Some(ClipDrag::Select { start, .. }) = &self.playlist.drag
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        {
            let r = Rect::from_two_pos(*start, p);
            gp.rect_filled(r, 0, Color32::from_rgba_unmultiplied(255, 120, 120, 30));
            gp.rect_stroke(r, 0, Stroke::new(1.0, SELECT), StrokeKind::Inside);
        }

        // Ruler.
        let rp = painter.with_clip_rect(ruler);
        rp.rect_filled(ruler, 0, PANEL_DARK);
        let bar_px = BAR as f32 * view.zx;
        let label_every = if bar_px > 36.0 {
            1
        } else if bar_px > 12.0 {
            4
        } else {
            8
        };
        let first_bar = (t0 / BAR as f64).floor() as u32;
        let last_bar = (t1 / BAR as f64).ceil() as u32;
        for b in first_bar..=last_bar {
            let x = view.x((b * BAR) as f64);
            if b % label_every == 0 {
                rp.vline(x, ruler.y_range(), Stroke::new(1.0, GRID_BAR));
                rp.text(
                    pos2(x + 3.0, ruler.center().y),
                    Align2::LEFT_CENTER,
                    format!("{}", b + 1),
                    FontId::proportional(11.0),
                    TEXT_DIM,
                );
            }
        }
        let song_end = self.project.song_len();
        if song_end > 0 {
            let x = view.x(song_end as f64);
            rp.vline(x, ruler.y_range(), Stroke::new(2.0, shade(ACCENT, 0.7)));
        }

        if self.mode == PlayMode::Song {
            let x = view.x(self.position);
            if x >= grid.left() && x <= grid.right() {
                let color = if self.playing { PLAYHEAD } else { ACCENT };
                painter.vline(x, ruler.top()..=grid.bottom(), Stroke::new(1.5, color));
                let tri = vec![
                    pos2(x - 6.0, ruler.top() + 3.0),
                    pos2(x + 6.0, ruler.top() + 3.0),
                    pos2(x, ruler.bottom() - 3.0),
                ];
                painter.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
            }
        }
        painter.rect_filled(
            Rect::from_min_max(area.min, pos2(headers.right(), ruler.bottom())),
            0,
            PANEL_DARK,
        );
        painter.rect_filled(headers, 0, PANEL);
    }

    fn track_headers(&mut self, ui: &mut Ui, view: View, headers: Rect) {
        let tracks = self.project.playlist.tracks.len();
        let clip = ui.clip_rect().intersect(headers);
        let mut add_track = false;
        for t in 0..tracks {
            let y = view.y(t);
            let r = Rect::from_min_max(pos2(headers.left(), y), pos2(headers.right(), y + view.th));
            if !r.intersects(headers) {
                continue;
            }
            let mut child =
                ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 4.0))));
            child.set_clip_rect(clip);
            child
                .painter()
                .hline(r.x_range(), r.bottom(), Stroke::new(1.0, GRID_LINE));
            child.horizontal(|ui| {
                let track = &mut self.project.playlist.tracks[t];
                let mut on = !track.muted;
                if led(ui, &mut on, GREEN, "Mute track").changed() {
                    track.muted = !on;
                }
                if let Some((rt, text)) = &mut self.playlist.rename_track
                    && *rt == t
                {
                    let resp = ui.add(egui::TextEdit::singleline(text).desired_width(76.0));
                    resp.request_focus();
                    if resp.lost_focus() {
                        let text = text.trim().to_string();
                        if !text.is_empty() {
                            track.name = text;
                        }
                        self.playlist.rename_track = None;
                    }
                } else {
                    let resp = ui.add(
                        egui::Label::new(RichText::new(&track.name).color(if track.muted {
                            TEXT_DIM
                        } else {
                            TEXT
                        }))
                        .truncate()
                        .sense(Sense::click()),
                    );
                    if resp.double_clicked() {
                        self.playlist.rename_track = Some((t, track.name.clone()));
                    }
                    resp.on_hover_text("Double click to rename");
                }
            });
        }
        let y = view.y(tracks);
        if y + 24.0 < headers.bottom() && y > headers.top() - 24.0 {
            let r = Rect::from_min_size(
                pos2(headers.left() + 6.0, y + 4.0),
                vec2(headers.width() - 12.0, 20.0),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            child.set_clip_rect(clip);
            if child.small_button("+ Track").clicked() {
                add_track = true;
            }
        }
        if add_track {
            let n = tracks + 1;
            self.project.playlist.tracks.push(PlaylistTrack {
                name: format!("Track {n}"),
                muted: false,
            });
        }
    }

    pub(super) fn playlist_command(&mut self, cmd: EditCommand) {
        let snap = self.playlist.snap.max(1);
        let ctx = self.ctx.clone();
        let tracks = self.project.playlist.tracks.len();
        let clips = &mut self.project.playlist.clips;
        let st = &mut self.playlist;
        st.selected.retain(|&i| i < clips.len());
        let selection: Vec<usize> = st.selected.iter().copied().collect();
        match cmd {
            EditCommand::Delete => {
                for &i in selection.iter().rev() {
                    clips.remove(i);
                }
                st.selected.clear();
            }
            EditCommand::SelectAll => st.selected = (0..clips.len()).collect(),
            EditCommand::Deselect => st.selected.clear(),
            EditCommand::Copy | EditCommand::Cut => {
                st.clipboard = selection.iter().map(|&i| clips[i].clone()).collect();
                if !st.clipboard.is_empty() {
                    ctx.copy_text(format!("{} clips", st.clipboard.len()));
                }
                if cmd == EditCommand::Cut {
                    for &i in selection.iter().rev() {
                        clips.remove(i);
                    }
                    st.selected.clear();
                }
            }
            EditCommand::Paste => {
                st.selected.clear();
                for c in &st.clipboard {
                    clips.push(c.clone());
                    st.selected.insert(clips.len() - 1);
                }
            }
            EditCommand::Duplicate => {
                if selection.is_empty() {
                    return;
                }
                let start = selection.iter().map(|&i| clips[i].start).min().unwrap_or(0);
                let end = selection.iter().map(|&i| clips[i].end()).max().unwrap_or(0);
                let shift = (end - start).div_ceil(BAR).max(1) * BAR;
                st.selected.clear();
                for &i in &selection {
                    let mut c = clips[i].clone();
                    c.start += shift;
                    clips.push(c);
                    st.selected.insert(clips.len() - 1);
                }
            }
            EditCommand::Quantize => {
                for &i in &selection {
                    clips[i].start = snap_round(clips[i].start as f64, snap).max(0) as u32;
                }
            }
            EditCommand::Nudge(dx, dy) => {
                if selection.is_empty() {
                    return;
                }
                let min_start = selection.iter().map(|&i| clips[i].start).min().unwrap_or(0) as i64;
                let lo = selection.iter().map(|&i| clips[i].track).min().unwrap_or(0) as i32;
                let hi = selection.iter().map(|&i| clips[i].track).max().unwrap_or(0) as i32;
                let dt = (dx as i64 * snap as i64).max(-min_start);
                // Up arrow moves clips up, to lower track numbers.
                let dtrack = (-dy).clamp(-lo, tracks as i32 - 1 - hi);
                for &i in &selection {
                    clips[i].start = (clips[i].start as i64 + dt) as u32;
                    clips[i].track = (clips[i].track as i32 + dtrack) as usize;
                }
            }
        }
    }
}

/// Corner radius with only the top corners rounded.
struct CornerRadius3;

impl CornerRadius3 {
    const TOP: egui::CornerRadius = egui::CornerRadius {
        nw: 3,
        ne: 3,
        sw: 0,
        se: 0,
    };
}
