//! The piano roll: edits the notes of one channel in the current pattern.

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Event, FontId, MouseWheelUnit, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::widgets::*;
use super::{App, EditCommand, Focus};
use crate::project::*;

const KEYS_W: f32 = 58.0;
const RULER_H: f32 = 20.0;
const VEL_H: f32 = 72.0;
const ROWS: f32 = 128.0;

pub const SNAPS: [(&str, u32); 9] = [
    ("None", 1),
    ("1/4 step", STEP / 4),
    ("1/2 step", STEP / 2),
    ("Step", STEP),
    ("1/3 beat", PPQ / 3),
    ("1/2 beat", PPQ / 2),
    ("Beat", PPQ),
    ("1/6 bar", BAR / 6),
    ("Bar", BAR),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Draw,
    Select,
}

enum Drag {
    Move {
        origin: Vec<(usize, Note)>,
        anchor_tick: f64,
        anchor_key: i32,
        grabbed: usize,
    },
    Resize {
        origin: Vec<(usize, Note)>,
        anchor_tick: f64,
        grabbed: usize,
    },
    Select {
        start: Pos2,
        additive: bool,
    },
    Erase,
    Pan,
    Keys,
    Velocity,
    Seek,
}

pub struct PianoState {
    scroll_x: f32,
    scroll_y: f32,
    zoom_x: f32,
    row_h: f32,
    snap: u32,
    tool: Tool,
    selected: BTreeSet<usize>,
    drag: Option<Drag>,
    last_len: u32,
    last_vel: f32,
    clipboard: Vec<Note>,
    ghosts: bool,
    /// Scroll to the notes the next time the piano roll is drawn.
    pub reveal: bool,
    shown: (Id, Id),
}

impl Default for PianoState {
    fn default() -> Self {
        PianoState {
            scroll_x: 0.0,
            scroll_y: 127.0 - 84.0,
            zoom_x: 0.55,
            row_h: 14.0,
            snap: STEP,
            tool: Tool::Draw,
            selected: BTreeSet::new(),
            drag: None,
            last_len: PPQ / 2,
            last_vel: DEFAULT_VELOCITY,
            clipboard: Vec::new(),
            ghosts: true,
            reveal: true,
            shown: (0, 0),
        }
    }
}

impl PianoState {
    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.drag = None;
    }
}

/// Maps between ticks/keys and screen positions.
#[derive(Clone, Copy)]
struct View {
    grid: Rect,
    sx: f32,
    zx: f32,
    sy: f32,
    rh: f32,
}

impl View {
    fn x(&self, tick: f64) -> f32 {
        self.grid.left() + (tick as f32 - self.sx) * self.zx
    }
    fn tick(&self, x: f32) -> f64 {
        (self.sx + (x - self.grid.left()) / self.zx) as f64
    }
    /// Top of the row of `key`.
    fn y(&self, key: u8) -> f32 {
        self.grid.top() + ((127 - key) as f32 - self.sy) * self.rh
    }
    fn key(&self, y: f32) -> i32 {
        127 - ((y - self.grid.top()) / self.rh + self.sy).floor() as i32
    }
    fn note_rect(&self, n: &Note) -> Rect {
        let y = self.y(n.key);
        Rect::from_min_max(
            pos2(self.x(n.start as f64), y + 0.5),
            pos2(self.x(n.end() as f64), y + self.rh - 0.5),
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

/// Total mouse wheel movement this frame, in points.
pub fn wheel_delta(ui: &Ui) -> Vec2 {
    ui.input(|i| {
        let mut d = Vec2::ZERO;
        for e in &i.events {
            if let Event::MouseWheel { unit, delta, .. } = e {
                d += match unit {
                    MouseWheelUnit::Point => *delta,
                    MouseWheelUnit::Line => *delta * 40.0,
                    MouseWheelUnit::Page => *delta * 400.0,
                };
            }
        }
        d
    })
}

impl App {
    pub(super) fn piano_roll(&mut self, ui: &mut Ui) {
        let (pid, cid) = (self.pattern, self.channel);
        if self.piano.shown != (pid, cid) {
            self.piano.shown = (pid, cid);
            self.piano.clear_selection();
            self.piano.reveal = true;
        }
        self.piano_toolbar(ui);
        ui.add_space(2.0);
        let size = ui.available_size().max(vec2(300.0, 200.0));
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let grid = Rect::from_min_max(
            pos2(rect.left() + KEYS_W, rect.top() + RULER_H),
            pos2(rect.right(), rect.bottom() - VEL_H),
        );
        let keys = Rect::from_min_max(
            pos2(rect.left(), grid.top()),
            pos2(grid.left(), grid.bottom()),
        );
        let ruler = Rect::from_min_max(
            pos2(grid.left(), rect.top()),
            pos2(rect.right(), grid.top()),
        );
        let vel = Rect::from_min_max(pos2(grid.left(), grid.bottom()), rect.max);

        if self.piano.reveal {
            self.piano.reveal = false;
            self.reveal_notes(grid);
        }
        self.piano_scroll(ui, &resp, grid);
        let view = View {
            grid,
            sx: self.piano.scroll_x,
            zx: self.piano.zoom_x,
            sy: self.piano.scroll_y,
            rh: self.piano.row_h,
        };
        self.piano_input(ui, &resp, view, keys, ruler, vel);
        self.piano_paint(ui, rect, view, keys, ruler, vel);
    }

    fn piano_toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let current = self
                .project
                .channel(self.channel)
                .map(|c| (c.name.clone(), c.color));
            if let Some((name, color)) = current {
                egui::ComboBox::from_id_salt("piano_channel")
                    .width(120.0)
                    .selected_text(RichText::new(name).color(rgb(color)))
                    .show_ui(ui, |ui| {
                        for c in &self.project.channels {
                            ui.selectable_value(
                                &mut self.channel,
                                c.id,
                                RichText::new(&c.name).color(rgb(c.color)),
                            );
                        }
                    });
            }
            ui.separator();
            ui.selectable_value(&mut self.piano.tool, Tool::Draw, "Draw")
                .on_hover_text("Click to add notes");
            ui.selectable_value(&mut self.piano.tool, Tool::Select, "Select")
                .on_hover_text("Drag to select (Ctrl+drag in draw mode)");
            ui.separator();
            ui.label(RichText::new("Snap").color(TEXT_DIM));
            let label = SNAPS
                .iter()
                .find(|(_, t)| *t == self.piano.snap)
                .map(|(l, _)| *l)
                .unwrap_or("?");
            egui::ComboBox::from_id_salt("piano_snap")
                .width(78.0)
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for (l, t) in SNAPS {
                        ui.selectable_value(&mut self.piano.snap, t, l);
                    }
                });
            ui.separator();
            if ui.button("Quantize").on_hover_text("Ctrl+Q").clicked() {
                self.piano_command(EditCommand::Quantize);
            }
            if ui.button("Select all").clicked() {
                self.piano_command(EditCommand::SelectAll);
            }
            ui.checkbox(&mut self.piano.ghosts, "Ghosts")
                .on_hover_text("Show the other channels' notes");
            ui.separator();
            let pid = self.pattern;
            if let Some(p) = self.project.pattern_mut(pid) {
                ui.label(RichText::new("Bars").color(TEXT_DIM));
                ui.add(egui::DragValue::new(&mut p.bars).range(1..=64).speed(0.05));
            }
            ui.separator();
            if ui
                .small_button("-")
                .on_hover_text("Zoom out (Ctrl+wheel)")
                .clicked()
            {
                self.piano.zoom_x = (self.piano.zoom_x / 1.25).max(0.05);
            }
            if ui.small_button("+").on_hover_text("Zoom in").clicked() {
                self.piano.zoom_x = (self.piano.zoom_x * 1.25).min(6.0);
            }
        });
    }

    fn reveal_notes(&mut self, grid: Rect) {
        let visible = grid.height() / self.piano.row_h;
        let notes = self
            .project
            .pattern(self.pattern)
            .map(|p| p.notes(self.channel).to_vec())
            .unwrap_or_default();
        let center = if notes.is_empty() {
            DEFAULT_KEY as f32 + 6.0
        } else {
            let (lo, hi) = notes
                .iter()
                .fold((127u8, 0u8), |(lo, hi), n| (lo.min(n.key), hi.max(n.key)));
            (lo as f32 + hi as f32) / 2.0
        };
        self.piano.scroll_y =
            (127.0 - center - visible / 2.0).clamp(0.0, (ROWS - visible).max(0.0));
        self.piano.scroll_x = 0.0;
    }

    fn piano_scroll(&mut self, ui: &Ui, resp: &egui::Response, grid: Rect) {
        let st = &mut self.piano;
        let visible = grid.height() / st.row_h;
        if resp.hovered() {
            let d = wheel_delta(ui);
            if d != Vec2::ZERO {
                let m = ui.input(|i| i.modifiers);
                if m.command {
                    // Zoom around the pointer.
                    let px = ui
                        .input(|i| i.pointer.hover_pos())
                        .map(|p| p.x)
                        .unwrap_or(grid.left());
                    let tick = st.scroll_x + (px - grid.left()) / st.zoom_x;
                    st.zoom_x = (st.zoom_x * (1.0 + d.y * 0.002)).clamp(0.05, 6.0);
                    st.scroll_x = tick - (px - grid.left()) / st.zoom_x;
                } else if m.alt {
                    st.row_h = (st.row_h * (1.0 + d.y * 0.002)).clamp(7.0, 30.0);
                } else if m.shift {
                    let amount = if d.x != 0.0 { d.x } else { d.y };
                    st.scroll_x -= amount / st.zoom_x;
                } else {
                    st.scroll_y -= d.y / st.row_h;
                    st.scroll_x -= d.x / st.zoom_x;
                }
            }
        }
        st.scroll_x = st.scroll_x.max(0.0);
        st.scroll_y = st.scroll_y.clamp(0.0, (ROWS - visible).max(0.0));
    }

    fn piano_input(
        &mut self,
        ui: &Ui,
        resp: &egui::Response,
        view: View,
        keys: Rect,
        ruler: Rect,
        vel: Rect,
    ) {
        let (pid, cid) = (self.pattern, self.channel);
        let modifiers = ui.input(|i| i.modifiers);
        let snap = if modifiers.alt {
            1
        } else {
            self.piano.snap.max(1)
        };
        let press = press_event(ui, resp.rect);
        let pos = ui.input(|i| i.pointer.latest_pos());
        let mut preview: Option<Option<u8>> = None;

        // Hover cursor.
        if let Some(p) = resp.hover_pos()
            && view.grid.contains(p)
            && self.piano.drag.is_none()
            && let Some(pat) = self.project.pattern(pid)
        {
            let notes = pat.notes(cid);
            if let Some((_, edge)) = hit_note(notes, view, p) {
                ui.ctx().set_cursor_icon(if edge {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::Grab
                });
            }
        }

        // Start a drag.
        if let Some((button, p, _)) = press {
            let p_primary = button == egui::PointerButton::Primary;
            let p_secondary = button == egui::PointerButton::Secondary;
            let p_middle = button == egui::PointerButton::Middle;
            self.focus = Focus::PianoRoll;
            let Some(pat) = self.project.pattern_mut(pid) else {
                return;
            };
            let plen = pat.len_ticks();
            let notes = pat.notes_mut(cid);
            let st = &mut self.piano;
            if p_middle {
                st.drag = Some(Drag::Pan);
            } else if keys.contains(p) {
                if p_primary {
                    st.drag = Some(Drag::Keys);
                    preview = Some(Some(view.key(p.y).clamp(0, 127) as u8));
                }
            } else if ruler.contains(p) {
                st.drag = Some(Drag::Seek);
            } else if vel.contains(p) {
                if p_primary {
                    st.drag = Some(Drag::Velocity);
                }
            } else if view.grid.contains(p) {
                if p_secondary {
                    st.drag = Some(Drag::Erase);
                    st.selected.clear();
                } else if p_primary {
                    let hit = hit_note(notes, view, p);
                    if modifiers.command || (st.tool == Tool::Select && hit.is_none()) {
                        st.drag = Some(Drag::Select {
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
                            let origin: Vec<(usize, Note)> =
                                st.selected.iter().map(|&i| (i, notes[i])).collect();
                            st.last_len = notes[idx].len;
                            st.last_vel = notes[idx].vel;
                            let anchor_tick = view.tick(p.x);
                            if edge {
                                st.drag = Some(Drag::Resize {
                                    origin,
                                    anchor_tick,
                                    grabbed: idx,
                                });
                            } else {
                                st.drag = Some(Drag::Move {
                                    origin,
                                    anchor_tick,
                                    anchor_key: view.key(p.y),
                                    grabbed: idx,
                                });
                                preview = Some(Some(notes[idx].key));
                            }
                        }
                    } else if st.tool == Tool::Draw {
                        let key = view.key(p.y).clamp(0, 127) as u8;
                        let start = snap_floor(view.tick(p.x), snap);
                        if start < 64 * BAR {
                            let note = Note {
                                start,
                                len: st.last_len.max(1),
                                key,
                                vel: st.last_vel,
                            };
                            notes.push(note);
                            let idx = notes.len() - 1;
                            st.selected.clear();
                            st.selected.insert(idx);
                            st.drag = Some(Drag::Move {
                                origin: vec![(idx, note)],
                                anchor_tick: view.tick(p.x),
                                anchor_key: key as i32,
                                grabbed: idx,
                            });
                            preview = Some(Some(key));
                            let end = note.end();
                            if end > plen {
                                pat.fit(end);
                            }
                        }
                    }
                }
            }
        }

        // Continue the drag.
        let down = ui.input(|i| i.pointer.any_down());
        if let Some(p) = pos
            && (down || press.is_some())
        {
            let delta = ui.input(|i| i.pointer.delta());
            let mut seek = None;
            if let Some(pat) = self.project.pattern_mut(pid) {
                let notes = pat.notes_mut(cid);
                let st = &mut self.piano;
                let mut fit_to = 0;
                match &st.drag {
                    Some(Drag::Move {
                        origin,
                        anchor_tick,
                        anchor_key,
                        grabbed,
                    }) => {
                        let g = origin
                            .iter()
                            .find(|(i, _)| i == grabbed)
                            .map(|(_, n)| *n)
                            .unwrap_or(origin[0].1);
                        let new_start =
                            snap_round(g.start as f64 + view.tick(p.x) - anchor_tick, snap);
                        let min_start =
                            origin.iter().map(|(_, n)| n.start).min().unwrap_or(0) as i64;
                        let dt = (new_start - g.start as i64).max(-min_start);
                        let lo = origin.iter().map(|(_, n)| n.key).min().unwrap_or(0) as i32;
                        let hi = origin.iter().map(|(_, n)| n.key).max().unwrap_or(0) as i32;
                        let dk = (view.key(p.y) - anchor_key).clamp(-lo, 127 - hi);
                        for (i, n0) in origin {
                            if let Some(n) = notes.get_mut(*i) {
                                n.start = (n0.start as i64 + dt) as u32;
                                n.key = (n0.key as i32 + dk) as u8;
                                fit_to = fit_to.max(n.end());
                            }
                        }
                        if let Some(n) = notes.get(*grabbed) {
                            preview = Some(Some(n.key));
                        }
                    }
                    Some(Drag::Resize {
                        origin,
                        anchor_tick,
                        grabbed,
                    }) => {
                        let g = origin
                            .iter()
                            .find(|(i, _)| i == grabbed)
                            .map(|(_, n)| *n)
                            .unwrap_or(origin[0].1);
                        let new_end =
                            snap_round(g.end() as f64 + view.tick(p.x) - anchor_tick, snap);
                        let min_len = snap.min(STEP) as i64;
                        let dlen = (new_end - g.end() as i64).max(min_len - g.len as i64);
                        for (i, n0) in origin {
                            if let Some(n) = notes.get_mut(*i) {
                                n.len = (n0.len as i64 + dlen).max(1) as u32;
                                fit_to = fit_to.max(n.end());
                            }
                        }
                        if let Some(n) = notes.get(*grabbed) {
                            st.last_len = n.len;
                        }
                    }
                    Some(Drag::Erase) => {
                        if let Some((idx, _)) = hit_note(notes, view, p) {
                            notes.remove(idx);
                        }
                    }
                    Some(Drag::Pan) => {
                        st.scroll_x = (st.scroll_x - delta.x / st.zoom_x).max(0.0);
                        st.scroll_y -= delta.y / st.row_h;
                    }
                    Some(Drag::Keys) => {
                        if keys.y_range().contains(p.y) {
                            preview = Some(Some(view.key(p.y).clamp(0, 127) as u8));
                        }
                    }
                    Some(Drag::Velocity) => {
                        let v =
                            (1.0 - (p.y - vel.top() - 4.0) / (vel.height() - 8.0)).clamp(0.0, 1.0);
                        let x0 = p.x - delta.x;
                        let (a, b) = (x0.min(p.x) - 3.0, x0.max(p.x) + 3.0);
                        let only_selected = !st.selected.is_empty();
                        for (i, n) in notes.iter_mut().enumerate() {
                            let x = view.x(n.start as f64);
                            if x >= a && x <= b && (!only_selected || st.selected.contains(&i)) {
                                n.vel = v;
                            }
                        }
                        st.last_vel = v;
                    }
                    Some(Drag::Seek) => seek = Some(view.tick(p.x).max(0.0)),
                    Some(Drag::Select { .. }) | None => {}
                }
                if fit_to > pat.len_ticks() {
                    pat.fit(fit_to);
                }
            }
            if let Some(t) = seek
                && self.mode == crate::audio::PlayMode::Pattern
            {
                self.seek(t);
            }
        }

        // Finish the drag.
        if !down && let Some(drag) = self.piano.drag.take() {
            if let Drag::Select { start, additive } = drag
                && let Some(p) = pos
                && let Some(pat) = self.project.pattern(pid)
            {
                let r = Rect::from_two_pos(start, p);
                if !additive {
                    self.piano.selected.clear();
                }
                for (i, n) in pat.notes(cid).iter().enumerate() {
                    if view.note_rect(n).intersects(r) {
                        self.piano.selected.insert(i);
                    }
                }
            }
            if matches!(drag, Drag::Erase) {
                self.piano.selected.clear();
            }
            preview = Some(None);
        }

        match preview {
            Some(Some(key)) => {
                let v = self.piano.last_vel;
                self.preview_on(cid, key, v);
            }
            Some(None) => self.preview_off(),
            None => {}
        }
    }

    fn piano_paint(&mut self, ui: &Ui, rect: Rect, view: View, keys: Rect, ruler: Rect, vel: Rect) {
        let (pid, cid) = (self.pattern, self.channel);
        let Some(pat) = self.project.pattern(pid) else {
            return;
        };
        let channel_color = self
            .project
            .channel(cid)
            .map(|c| rgb(c.color))
            .unwrap_or(ACCENT);
        let grid = view.grid;
        let painter = ui.painter_at(rect);
        let gp = painter.with_clip_rect(grid);

        // Rows.
        let first_row = view.sy.floor().max(0.0) as i32;
        let last_row = ((view.sy + grid.height() / view.rh).ceil() as i32).min(127);
        for row in first_row..=last_row {
            let key = (127 - row) as u8;
            let y = view.y(key);
            let r = Rect::from_min_max(pos2(grid.left(), y), pos2(grid.right(), y + view.rh));
            gp.rect_filled(
                r,
                0,
                if is_black_key(key) {
                    GRID_ROW_DARK
                } else {
                    GRID_BG
                },
            );
            if key.is_multiple_of(12) {
                gp.hline(grid.x_range(), y + view.rh, Stroke::new(1.0, GRID_BEAT));
            } else {
                gp.hline(grid.x_range(), y + view.rh, Stroke::new(1.0, GRID_LINE));
            }
        }

        // Columns.
        let t0 = view.tick(grid.left()).max(0.0);
        let t1 = view.tick(grid.right());
        let step_px = STEP as f32 * view.zx;
        let line_every = if step_px >= 6.0 {
            STEP
        } else if PPQ as f32 * view.zx >= 6.0 {
            PPQ
        } else {
            BAR
        };
        let mut t = (t0 / line_every as f64).floor() as u32 * line_every;
        while (t as f64) <= t1 {
            let x = view.x(t as f64);
            let color = if t.is_multiple_of(BAR) {
                GRID_BAR
            } else if t.is_multiple_of(PPQ) {
                GRID_BEAT
            } else {
                GRID_LINE
            };
            gp.vline(x, grid.y_range(), Stroke::new(1.0, color));
            t += line_every;
        }

        // Past the end of the pattern.
        let end_x = view.x(pat.len_ticks() as f64);
        if end_x < grid.right() {
            gp.rect_filled(
                Rect::from_min_max(pos2(end_x.max(grid.left()), grid.top()), grid.max),
                0,
                Color32::from_black_alpha(90),
            );
            gp.vline(end_x, grid.y_range(), Stroke::new(2.0, shade(ACCENT, 0.7)));
        }

        // Other channels' notes.
        if self.piano.ghosts {
            for (other, notes) in &pat.notes {
                if *other == cid {
                    continue;
                }
                for n in notes {
                    let r = view.note_rect(n);
                    if r.intersects(grid) {
                        gp.rect_filled(r, 2, Color32::from_white_alpha(18));
                    }
                }
            }
        }

        // Notes.
        let notes = pat.notes(cid);
        let font = FontId::proportional((view.rh - 3.0).clamp(8.0, 11.0));
        for (i, n) in notes.iter().enumerate() {
            let r = view.note_rect(n);
            if !r.intersects(grid) {
                continue;
            }
            let selected = self.piano.selected.contains(&i);
            let base = if selected {
                shade(SELECT, 0.6 + 0.4 * n.vel)
            } else {
                shade(channel_color, 0.45 + 0.55 * n.vel)
            };
            gp.rect_filled(r, 2, base);
            gp.rect_stroke(
                r,
                2,
                Stroke::new(
                    1.0,
                    if selected {
                        shade(SELECT, 1.4)
                    } else {
                        shade(base, 0.5)
                    },
                ),
                StrokeKind::Inside,
            );
            if r.width() > 26.0 && view.rh >= 10.0 {
                gp.with_clip_rect(r.intersect(grid)).text(
                    pos2(r.left() + 3.0, r.center().y),
                    Align2::LEFT_CENTER,
                    note_name(n.key),
                    font.clone(),
                    Color32::from_black_alpha(200),
                );
            }
        }

        if let Some(Drag::Select { start, .. }) = &self.piano.drag
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        {
            let r = Rect::from_two_pos(*start, p);
            gp.rect_filled(r, 0, Color32::from_rgba_unmultiplied(255, 120, 120, 30));
            gp.rect_stroke(r, 0, Stroke::new(1.0, SELECT), StrokeKind::Inside);
        }

        // Playhead.
        let play = self.pattern_position(pid);
        if let Some(t) = play {
            let x = view.x(t);
            if grid.x_range().contains(x) {
                painter.vline(x, ruler.top()..=grid.bottom(), Stroke::new(1.5, PLAYHEAD));
            }
        }

        // Piano keys.
        let kp = painter.with_clip_rect(keys);
        let held: Vec<u8> = self
            .held
            .iter()
            .filter(|(_, c, _)| *c == cid)
            .map(|(_, _, k)| *k)
            .chain(self.preview.filter(|(c, _)| *c == cid).map(|(_, k)| k))
            .collect();
        for row in first_row..=last_row {
            let key = (127 - row) as u8;
            let y = view.y(key);
            let r = Rect::from_min_max(pos2(keys.left(), y), pos2(keys.right(), y + view.rh));
            let black = is_black_key(key);
            let mut fill = if black {
                Color32::from_rgb(18, 19, 23)
            } else {
                Color32::from_rgb(208, 209, 213)
            };
            if held.contains(&key) {
                fill = ACCENT;
            }
            let key_rect = if black {
                Rect::from_min_max(r.min, pos2(r.left() + keys.width() * 0.62, r.bottom()))
            } else {
                r
            };
            if black {
                kp.rect_filled(r, 0, Color32::from_rgb(208, 209, 213));
            }
            kp.rect_filled(key_rect.shrink2(vec2(0.0, 0.5)), 1, fill);
            if key.is_multiple_of(12) {
                kp.text(
                    pos2(r.right() - 3.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    note_name(key),
                    FontId::proportional(9.5),
                    Color32::from_rgb(40, 41, 45),
                );
                kp.hline(
                    r.x_range(),
                    r.bottom(),
                    Stroke::new(1.0, Color32::from_rgb(122, 123, 127)),
                );
            }
        }

        // Ruler.
        let rp = painter.with_clip_rect(ruler);
        rp.rect_filled(ruler, 0, PANEL_DARK);
        let bar_px = BAR as f32 * view.zx;
        let every = if bar_px > 40.0 {
            1
        } else if bar_px > 16.0 {
            4
        } else {
            8
        };
        let first_bar = (t0 / BAR as f64).floor() as u32;
        let last_bar = (t1 / BAR as f64).ceil() as u32;
        for b in first_bar..=last_bar {
            let x = view.x((b * BAR) as f64);
            if b % every == 0 {
                rp.text(
                    pos2(x + 3.0, ruler.center().y),
                    Align2::LEFT_CENTER,
                    format!("{}", b + 1),
                    FontId::proportional(11.0),
                    TEXT_DIM,
                );
                rp.vline(x, ruler.y_range(), Stroke::new(1.0, GRID_BAR));
            }
        }
        if end_x < ruler.right() {
            rp.vline(end_x, ruler.y_range(), Stroke::new(2.0, shade(ACCENT, 0.7)));
        }
        if let Some(t) = play {
            let x = view.x(t);
            let tri = vec![
                pos2(x - 5.0, ruler.top() + 4.0),
                pos2(x + 5.0, ruler.top() + 4.0),
                pos2(x, ruler.bottom() - 4.0),
            ];
            rp.add(egui::Shape::convex_polygon(tri, PLAYHEAD, Stroke::NONE));
        }
        painter.rect_filled(
            Rect::from_min_max(rect.min, pos2(keys.right(), ruler.bottom())),
            0,
            PANEL_DARK,
        );

        // Velocity lane.
        let vp = painter.with_clip_rect(vel);
        vp.rect_filled(vel, 0, Color32::from_rgb(21, 22, 26));
        vp.hline(vel.x_range(), vel.top(), Stroke::new(1.0, GRID_BAR));
        for (i, n) in notes.iter().enumerate() {
            let x = view.x(n.start as f64);
            if x < vel.left() - 4.0 || x > vel.right() + 4.0 {
                continue;
            }
            let h = (vel.height() - 8.0) * n.vel;
            let color = if self.piano.selected.contains(&i) {
                SELECT
            } else {
                channel_color
            };
            let top = vel.bottom() - 4.0 - h;
            vp.vline(
                x + 1.0,
                top..=vel.bottom(),
                Stroke::new(2.0, shade(color, 0.8)),
            );
            vp.circle_filled(pos2(x + 1.0, top), 3.0, color);
        }
        painter.text(
            pos2(rect.left() + 6.0, vel.top() + 8.0),
            Align2::LEFT_TOP,
            "Velocity",
            FontId::proportional(10.5),
            TEXT_DIM,
        );
        painter.rect_stroke(
            rect,
            0,
            Stroke::new(1.0, Color32::from_rgb(14, 15, 19)),
            StrokeKind::Inside,
        );
    }

    pub(super) fn piano_command(&mut self, cmd: EditCommand) {
        let (pid, cid) = (self.pattern, self.channel);
        let snap = self.piano.snap.max(1);
        let ctx = self.ctx.clone();
        let Some(pat) = self.project.pattern_mut(pid) else {
            return;
        };
        let notes = pat.notes_mut(cid);
        let st = &mut self.piano;
        st.selected.retain(|&i| i < notes.len());
        let selection: Vec<usize> = st.selected.iter().copied().collect();
        let mut fit_to = 0;
        match cmd {
            EditCommand::Delete => {
                for &i in selection.iter().rev() {
                    notes.remove(i);
                }
                st.selected.clear();
            }
            EditCommand::SelectAll => st.selected = (0..notes.len()).collect(),
            EditCommand::Deselect => st.selected.clear(),
            EditCommand::Copy | EditCommand::Cut => {
                st.clipboard = selection.iter().map(|&i| notes[i]).collect();
                if !st.clipboard.is_empty() {
                    // Something must be on the system clipboard for Ctrl+V to reach us.
                    ctx.copy_text(format!("{} notes", st.clipboard.len()));
                }
                if cmd == EditCommand::Cut {
                    for &i in selection.iter().rev() {
                        notes.remove(i);
                    }
                    st.selected.clear();
                }
            }
            EditCommand::Paste => {
                st.selected.clear();
                for n in &st.clipboard {
                    notes.push(*n);
                    st.selected.insert(notes.len() - 1);
                    fit_to = fit_to.max(n.end());
                }
            }
            EditCommand::Duplicate => {
                if selection.is_empty() {
                    return;
                }
                let start = selection.iter().map(|&i| notes[i].start).min().unwrap_or(0);
                let end = selection.iter().map(|&i| notes[i].end()).max().unwrap_or(0);
                let shift = (end - start).div_ceil(PPQ).max(1) * PPQ;
                st.selected.clear();
                for &i in &selection {
                    let mut n = notes[i];
                    n.start += shift;
                    notes.push(n);
                    st.selected.insert(notes.len() - 1);
                    fit_to = fit_to.max(n.end());
                }
            }
            EditCommand::Quantize => {
                let targets: Vec<usize> = if selection.is_empty() {
                    (0..notes.len()).collect()
                } else {
                    selection
                };
                for i in targets {
                    let n = &mut notes[i];
                    n.start = snap_round(n.start as f64, snap).max(0) as u32;
                }
            }
            EditCommand::Nudge(dx, dy) => {
                if selection.is_empty() {
                    return;
                }
                let min_start = selection.iter().map(|&i| notes[i].start).min().unwrap_or(0) as i64;
                let lo = selection.iter().map(|&i| notes[i].key).min().unwrap_or(0) as i32;
                let hi = selection.iter().map(|&i| notes[i].key).max().unwrap_or(0) as i32;
                let dt = (dx as i64 * snap as i64).max(-min_start);
                let dk = dy.clamp(-lo, 127 - hi);
                for &i in &selection {
                    let n = &mut notes[i];
                    n.start = (n.start as i64 + dt) as u32;
                    n.key = (n.key as i32 + dk) as u8;
                    fit_to = fit_to.max(n.end());
                }
            }
        }
        if fit_to > pat.len_ticks() {
            pat.fit(fit_to);
        }
    }
}

/// The topmost note under `p`, and whether `p` is on its right edge (resize handle).
fn hit_note(notes: &[Note], view: View, p: Pos2) -> Option<(usize, bool)> {
    for (i, n) in notes.iter().enumerate().rev() {
        let r = view.note_rect(n);
        if r.contains(p) {
            let handle = (r.width() / 3.0).min(6.0);
            return Some((i, p.x >= r.right() - handle));
        }
    }
    None
}
