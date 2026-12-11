//! The channel rack: one row per instrument with mute, pan, volume, mixer routing and a
//! 16 step sequencer for the current pattern.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use super::browser::SamplePayload;
use super::widgets::*;
use super::{App, Focus};
use crate::project::*;

const ROW_H: f32 = 26.0;
const STEP_W: f32 = 17.0;
const STEP_GAP: f32 = 2.0;
const GROUP_GAP: f32 = 5.0;
const NAME_W: f32 = 118.0;

#[derive(Default)]
pub struct RackState {
    /// Channel being painted with the mouse and whether steps are switched on or off.
    paint: Option<(Id, bool)>,
    rename: Option<(Id, String)>,
}

enum RowAction {
    Select,
    ToggleWindow,
    PianoRoll,
    Duplicate,
    Delete,
    MoveUp,
    MoveDown,
    SetKind(InstrumentKind),
    LoadSample(std::path::PathBuf),
    StartRename,
}

fn step_x(i: usize) -> f32 {
    i as f32 * (STEP_W + STEP_GAP) + (i / 4) as f32 * GROUP_GAP
}

fn steps_width(steps: usize) -> f32 {
    if steps == 0 {
        0.0
    } else {
        step_x(steps - 1) + STEP_W
    }
}

fn step_at(x: f32, steps: usize) -> Option<usize> {
    (0..steps).find(|&i| x >= step_x(i) - STEP_GAP && x < step_x(i) + STEP_W + STEP_GAP)
}

impl App {
    pub(super) fn channel_rack(&mut self, ui: &mut Ui) {
        if ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.pointer.any_pressed()) {
            self.focus = Focus::Rack;
        }
        ui.horizontal(|ui| {
            self.pattern_picker(ui);
            ui.separator();
            let pattern = self.pattern;
            if let Some(p) = self.project.pattern_mut(pattern) {
                ui.label(RichText::new("Bars").color(TEXT_DIM));
                ui.add(egui::DragValue::new(&mut p.bars).range(1..=64).speed(0.05));
            }
            ui.separator();
            ui.add(
                Knob::new(&mut self.project.swing, 0.0, 1.0, 0.0)
                    .small()
                    .format(fmt_pct),
            )
            .on_hover_text("Swing");
            ui.label(RichText::new("Swing").color(TEXT_DIM));
        });
        ui.separator();

        let mut actions: Vec<(usize, RowAction)> = Vec::new();
        // Grow with the channel list, up to a limit; scroll after that.
        let rows_h = (self.project.channels.len() as f32 + 1.0) * (ROW_H + 4.0) + 12.0;
        egui::ScrollArea::both()
            .auto_shrink([false, true])
            .min_scrolled_height(rows_h.min(620.0))
            .show(ui, |ui| {
                for ci in 0..self.project.channels.len() {
                    if let Some(a) = self.rack_row(ui, ci) {
                        actions.push((ci, a));
                    }
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(64.0);
                    let r = ui.menu_button(RichText::new("  +  Add channel  ").strong(), |ui| {
                        for kind in InstrumentKind::ALL {
                            if ui
                                .button(kind.name())
                                .on_hover_text(kind.description())
                                .clicked()
                            {
                                self.add_channel(kind);
                                ui.close();
                            }
                        }
                    });
                    if let Some(payload) = r.response.dnd_release_payload::<SamplePayload>() {
                        self.add_sample_channel(&payload.0);
                    }
                    ui.label(
                        RichText::new("Drop WAV files here or on a channel")
                            .color(TEXT_DIM)
                            .small(),
                    );
                });
            });

        if !ui.input(|i| i.pointer.any_down()) {
            self.rack.paint = None;
        }
        for (ci, action) in actions {
            self.apply_row_action(ci, action);
        }
    }

    fn apply_row_action(&mut self, ci: usize, action: RowAction) {
        let Some(id) = self.project.channels.get(ci).map(|c| c.id) else {
            return;
        };
        match action {
            RowAction::Select => self.channel = id,
            RowAction::ToggleWindow => {
                self.channel = id;
                self.toggle_instrument(id);
            }
            RowAction::PianoRoll => self.open_piano_roll(id),
            RowAction::Duplicate => {
                if let Some(new) = self.project.duplicate_channel(id) {
                    self.channel = new;
                }
            }
            RowAction::Delete => {
                self.project.remove_channel(id);
                self.validate_selection();
            }
            RowAction::MoveUp => {
                if ci > 0 {
                    self.project.channels.swap(ci, ci - 1);
                }
            }
            RowAction::MoveDown => {
                if ci + 1 < self.project.channels.len() {
                    self.project.channels.swap(ci, ci + 1);
                }
            }
            RowAction::SetKind(kind) => {
                let ch = &mut self.project.channels[ci];
                if ch.instrument.kind() != kind {
                    ch.instrument = kind.default_instrument();
                    ch.name = kind.name().into();
                }
            }
            RowAction::LoadSample(path) => self.load_sample_into(id, &path),
            RowAction::StartRename => {
                let name = self.project.channels[ci].name.clone();
                self.rack.rename = Some((id, name));
            }
        }
    }

    fn rack_row(&mut self, ui: &mut Ui, ci: usize) -> Option<RowAction> {
        let mut action = None;
        let id = self.project.channels[ci].id;
        let selected = id == self.channel;
        let pattern_id = self.pattern;
        let play_step = self
            .pattern_position(pattern_id)
            .map(|t| (t / STEP as f64) as usize);
        let level = self.levels.channels.get(ci).copied().unwrap_or(0.0);

        ui.horizontal(|ui| {
            ui.set_height(ROW_H);
            {
                let ch = &mut self.project.channels[ci];
                let mut on = !ch.muted;
                if led(ui, &mut on, GREEN, "Mute").changed() {
                    ch.muted = !on;
                }
                ui.add(
                    Knob::new(&mut ch.pan, -1.0, 1.0, 0.0)
                        .small()
                        .bipolar()
                        .format(fmt_pan)
                        .label(""),
                );
                ui.add(
                    Knob::new(&mut ch.volume, 0.0, 1.0, DEFAULT_VELOCITY)
                        .small()
                        .format(fmt_pct),
                );
                let mut track = ch.mixer_track as u32;
                let r = ui
                    .add(
                        egui::DragValue::new(&mut track)
                            .range(0..=(MIXER_TRACKS as u32 - 1))
                            .speed(0.1)
                            .custom_formatter(
                                |v, _| if v == 0.0 { "M".into() } else { format!("{v}") },
                            ),
                    )
                    .on_hover_text("Mixer track (M = master)");
                if r.changed() {
                    ch.mixer_track = track as usize;
                }
            }

            // Name button.
            let renaming = matches!(&self.rack.rename, Some((rid, _)) if *rid == id);
            if renaming {
                let mut done = false;
                if let Some((_, text)) = &mut self.rack.rename {
                    let r = ui.add_sized([NAME_W, 20.0], egui::TextEdit::singleline(text));
                    r.request_focus();
                    if r.lost_focus() {
                        done = true;
                    }
                }
                if done && let Some((_, text)) = self.rack.rename.take() {
                    let text = text.trim().to_string();
                    if !text.is_empty() {
                        self.project.channels[ci].name = text;
                    }
                }
            } else {
                let ch = &self.project.channels[ci];
                let (rect, resp) = ui.allocate_exact_size(vec2(NAME_W, 20.0), Sense::click());
                let color = rgb(ch.color);
                let fill = if selected {
                    shade(color, 0.55)
                } else {
                    Color32::from_rgb(49, 50, 54)
                };
                let fill = if resp.hovered() {
                    shade(fill, 1.15)
                } else {
                    fill
                };
                ui.painter().rect_filled(rect, 3, fill);
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, vec2(4.0, rect.height())),
                    2,
                    color,
                );
                ui.painter().with_clip_rect(rect.shrink(2.0)).text(
                    pos2(rect.left() + 9.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    &ch.name,
                    FontId::proportional(12.5),
                    TEXT,
                );
                if selected {
                    outline(ui, rect, shade(color, 1.3));
                }
                let resp = resp.on_hover_text(format!(
                    "{}: click selects, double click opens, right click for more",
                    ch.instrument.kind().name()
                ));
                if resp.double_clicked() {
                    action = Some(RowAction::ToggleWindow);
                } else if resp.clicked() {
                    action = Some(RowAction::Select);
                }
                if let Some(payload) = resp.dnd_release_payload::<SamplePayload>() {
                    action = Some(RowAction::LoadSample(payload.0.clone()));
                }
                if resp.dnd_hover_payload::<SamplePayload>().is_some() {
                    outline(ui, rect, ACCENT);
                }
                resp.context_menu(|ui| {
                    if ui.button("Open instrument").clicked() {
                        action = Some(RowAction::ToggleWindow);
                        ui.close();
                    }
                    if ui.button("Piano roll").clicked() {
                        action = Some(RowAction::PianoRoll);
                        ui.close();
                    }
                    if ui.button("Rename").clicked() {
                        action = Some(RowAction::StartRename);
                        ui.close();
                    }
                    ui.menu_button("Change instrument", |ui| {
                        for kind in InstrumentKind::ALL {
                            if ui.button(kind.name()).clicked() {
                                action = Some(RowAction::SetKind(kind));
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    if ui.button("Move up").clicked() {
                        action = Some(RowAction::MoveUp);
                        ui.close();
                    }
                    if ui.button("Move down").clicked() {
                        action = Some(RowAction::MoveDown);
                        ui.close();
                    }
                    if ui.button("Duplicate").clicked() {
                        action = Some(RowAction::Duplicate);
                        ui.close();
                    }
                    if ui.button("Delete").clicked() {
                        action = Some(RowAction::Delete);
                        ui.close();
                    }
                });
            }

            let (meter_rect, _) = ui.allocate_exact_size(vec2(5.0, 18.0), Sense::hover());
            activity(ui, meter_rect, level);

            self.step_row(ui, ci, play_step, &mut action);
        });
        action
    }

    fn step_row(
        &mut self,
        ui: &mut Ui,
        ci: usize,
        play_step: Option<usize>,
        action: &mut Option<RowAction>,
    ) {
        let id = self.project.channels[ci].id;
        let color = rgb(self.project.channels[ci].color);
        let Some(pattern) = self.project.pattern(self.pattern) else {
            return;
        };
        let steps = (pattern.len_ticks() / STEP) as usize;
        let notes = pattern.notes(id);
        let step_mode = notes.iter().all(|n| n.start % STEP == 0 && n.len == STEP);
        let (rect, resp) =
            ui.allocate_exact_size(vec2(steps_width(steps), 20.0), Sense::click_and_drag());
        let painter = ui.painter_at(rect.expand(1.0));

        if !step_mode {
            // Notes edited in the piano roll: show a preview instead of steps.
            painter.rect_filled(rect, 3, Color32::from_rgb(24, 25, 29));
            let len = pattern.len_ticks() as f32;
            let (lo, hi) = notes
                .iter()
                .fold((127u8, 0u8), |(lo, hi), n| (lo.min(n.key), hi.max(n.key)));
            let span = (hi as f32 - lo as f32).max(6.0);
            for n in notes {
                if n.start >= pattern.len_ticks() {
                    continue;
                }
                let x0 = rect.left() + n.start as f32 / len * rect.width();
                let x1 = rect.left() + (n.end() as f32 / len * rect.width()).min(rect.width());
                let y = rect.bottom() - 3.0 - (n.key - lo) as f32 / span * (rect.height() - 6.0);
                painter.rect_filled(
                    Rect::from_min_max(pos2(x0, y - 1.5), pos2(x1.max(x0 + 2.0), y + 1.5)),
                    1,
                    color,
                );
            }
            if let Some(s) = play_step {
                let x = rect.left() + (s * STEP as usize) as f32 / len * rect.width();
                painter.vline(x, rect.y_range(), Stroke::new(1.0, PLAYHEAD));
            }
            if resp.clicked() {
                *action = Some(RowAction::PianoRoll);
            }
            resp.on_hover_text("Edited in the piano roll; click to open it")
                .on_hover_cursor(CursorIcon::PointingHand);
            return;
        }

        let on: Vec<bool> = (0..steps)
            .map(|i| notes.iter().any(|n| n.start == i as u32 * STEP))
            .collect();
        for (i, &step_on) in on.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(rect.left() + step_x(i), rect.top()),
                vec2(STEP_W, rect.height()),
            );
            let group_dark = (i / 4) % 2 == 1;
            let fill = if step_on {
                shade(color, 1.05)
            } else if group_dark {
                Color32::from_rgb(92, 60, 64)
            } else {
                Color32::from_rgb(48, 49, 53)
            };
            painter.rect_filled(r, 2, fill);
            painter.rect_stroke(
                r,
                2,
                Stroke::new(1.0, Color32::from_rgb(19, 20, 24)),
                StrokeKind::Inside,
            );
            if step_on {
                painter.rect_filled(
                    Rect::from_min_size(r.min + vec2(3.0, 3.0), vec2(STEP_W - 6.0, 3.0)),
                    1,
                    shade(color, 1.6),
                );
            }
            if play_step == Some(i) {
                painter.rect_stroke(r, 2, Stroke::new(2.0, PLAYHEAD), StrokeKind::Inside);
            }
        }

        // Painting: a press sets the mode (left: toggle, right: off), dragging applies it along the row.
        let mut target = None;
        if let Some((button, pos, _)) = press_event(ui, rect)
            && let Some(step) = step_at(pos.x - rect.left(), steps)
        {
            let mode = button == egui::PointerButton::Primary && !on[step];
            self.rack.paint = Some((id, mode));
            self.channel = id;
            target = Some(step);
        } else if ui.input(|i| i.pointer.any_down())
            && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
            && rect.y_range().contains(pos.y)
        {
            target = step_at(pos.x - rect.left(), steps);
        }
        if let Some(step) = target
            && let Some((pid, mode)) = self.rack.paint
            && pid == id
            && on[step] != mode
        {
            let pattern = self.pattern;
            if let Some(p) = self.project.pattern_mut(pattern) {
                let notes = p.notes_mut(id);
                let start = step as u32 * STEP;
                if mode {
                    notes.push(Note {
                        start,
                        len: STEP,
                        key: DEFAULT_KEY,
                        vel: DEFAULT_VELOCITY,
                    });
                } else {
                    notes.retain(|n| n.start != start);
                }
            }
        }
    }

    /// Position inside `pattern` if it is playing now.
    pub fn pattern_position(&self, pattern: Id) -> Option<f64> {
        if !self.playing {
            return None;
        }
        let pat = self.project.pattern(pattern)?;
        let len = pat.len_ticks() as f64;
        match self.mode {
            crate::audio::PlayMode::Pattern => {
                (self.pattern == pattern).then_some(self.position % len)
            }
            crate::audio::PlayMode::Song => self
                .project
                .playlist
                .clips
                .iter()
                .find(|c| {
                    c.pattern == pattern
                        && c.start as f64 <= self.position
                        && self.position < c.end() as f64
                })
                .map(|c| (self.position - c.start as f64) % len),
        }
    }
}
