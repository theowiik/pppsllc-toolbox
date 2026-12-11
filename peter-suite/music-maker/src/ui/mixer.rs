//! The mixer: a strip per track (fader, pan, mute, solo, meters) and the effects of
//! the selected track.

use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use super::widgets::*;
use super::{App, Focus};
use crate::project::*;

const STRIP_W: f32 = 58.0;
const FADER_H: f32 = 150.0;

#[derive(Default)]
pub struct MixerState {
    pub selected: usize,
}

impl App {
    pub(super) fn mixer_window(&mut self, ui: &mut Ui) {
        if ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.pointer.any_pressed()) {
            self.focus = Focus::Mixer;
        }
        egui::Panel::right("mixer_fx")
            .exact_size(330.0)
            .resizable(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 8,
                ..Default::default()
            }))
            .show(ui, |ui| self.fx_panel(ui));
        egui::ScrollArea::horizontal()
            .id_salt("mixer_strips")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    for t in 0..MIXER_TRACKS {
                        self.mixer_strip(ui, t);
                        if t == 0 {
                            ui.add_space(8.0);
                        }
                    }
                });
            });
    }

    fn mixer_strip(&mut self, ui: &mut Ui, t: usize) {
        let selected = self.mixer.selected == t;
        let level = self.levels.mixer[t];
        let fill = if selected {
            Color32::from_rgb(50, 51, 55)
        } else {
            Color32::from_rgb(32, 33, 37)
        };
        let routed: Vec<String> = self
            .project
            .channels
            .iter()
            .filter(|c| c.mixer_track == t)
            .map(|c| c.name.clone())
            .collect();
        let resp = egui::Frame::new()
            .fill(fill)
            .corner_radius(3)
            .stroke(Stroke::new(
                1.0,
                if selected {
                    ACCENT
                } else {
                    Color32::from_rgb(21, 22, 26)
                },
            ))
            .inner_margin(egui::Margin::symmetric(4, 4))
            .show(ui, |ui| {
                ui.set_width(STRIP_W);
                ui.vertical_centered(|ui| {
                    let track = &mut self.project.mixer[t];
                    let title = if t == 0 {
                        "Master".to_string()
                    } else {
                        format!("{t}")
                    };
                    ui.label(RichText::new(title).small().color(if t == 0 {
                        ACCENT
                    } else {
                        TEXT_DIM
                    }));
                    let (name_rect, _) =
                        ui.allocate_exact_size(vec2(STRIP_W, 14.0), Sense::hover());
                    ui.painter().with_clip_rect(name_rect).text(
                        name_rect.center(),
                        Align2::CENTER_CENTER,
                        &track.name,
                        FontId::proportional(11.0),
                        TEXT,
                    );
                    ui.add(
                        Knob::new(&mut track.pan, -1.0, 1.0, 0.0)
                            .small()
                            .bipolar()
                            .format(fmt_pan),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        let (meter_rect, _) =
                            ui.allocate_exact_size(vec2(12.0, FADER_H), Sense::hover());
                        let half = meter_rect.width() / 2.0;
                        meter(
                            ui,
                            Rect::from_min_size(meter_rect.min, vec2(half - 1.0, FADER_H)),
                            level[0],
                        );
                        meter(
                            ui,
                            Rect::from_min_size(
                                meter_rect.min + vec2(half, 0.0),
                                vec2(half - 1.0, FADER_H),
                            ),
                            level[1],
                        );
                        fader(ui, &mut track.volume);
                    });
                    let db = gain_to_db(fader_gain(track.volume));
                    ui.label(
                        RichText::new(if db < -100.0 {
                            "-inf".into()
                        } else {
                            format!("{db:+.1}")
                        })
                        .small()
                        .monospace(),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let mut on = !track.muted;
                        if led(ui, &mut on, GREEN, "Mute").changed() {
                            track.muted = !on;
                        }
                        if t > 0 {
                            toggle_box(ui, &mut track.solo, "S", ACCENT, "Solo");
                        }
                        let fx_on = fx_count(&track.fx);
                        if fx_on > 0 {
                            ui.label(RichText::new(format!("fx{fx_on}")).small().color(ACCENT));
                        }
                    });
                });
            })
            .response;
        let resp = ui.interact(resp.rect, ui.scope_id().with(("strip", t)), Sense::click());
        if resp.clicked() {
            self.mixer.selected = t;
        }
        if !routed.is_empty() {
            resp.on_hover_text(format!("Channels: {}", routed.join(", ")));
        }
    }

    fn fx_panel(&mut self, ui: &mut Ui) {
        let t = self.mixer.selected.min(MIXER_TRACKS - 1);
        let bpm = self.project.bpm;
        let track = &mut self.project.mixer[t];
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if t == 0 {
                    "Master".to_string()
                } else {
                    format!("Insert {t}")
                })
                .strong(),
            );
            ui.add(egui::TextEdit::singleline(&mut track.name).desired_width(150.0));
        });
        let fx = &mut track.fx;
        egui::ScrollArea::vertical()
            .id_salt("fx_panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                fx_section(ui, "Drive", &mut fx.drive.enabled, |ui| {
                    ui.add(
                        Knob::new(&mut fx.drive.drive_db, 0.0, 36.0, 12.0)
                            .label("Drive")
                            .format(fmt_db),
                    );
                    ui.add(
                        Knob::new(&mut fx.drive.output_db, -24.0, 6.0, -6.0)
                            .label("Output")
                            .format(fmt_db),
                    );
                    ui.add(
                        Knob::new(&mut fx.drive.mix, 0.0, 1.0, 1.0)
                            .label("Mix")
                            .format(fmt_pct),
                    );
                });
                fx_section(ui, "EQ", &mut fx.eq.enabled, |ui| {
                    ui.add(
                        Knob::new(&mut fx.eq.low_db, -15.0, 15.0, 0.0)
                            .bipolar()
                            .label("Low")
                            .format(fmt_db),
                    );
                    ui.add(
                        Knob::new(&mut fx.eq.mid_db, -15.0, 15.0, 0.0)
                            .bipolar()
                            .label("Mid")
                            .format(fmt_db),
                    );
                    ui.add(
                        Knob::new(&mut fx.eq.mid_freq, 200.0, 8000.0, 1000.0)
                            .log()
                            .label("Freq")
                            .format(fmt_hz),
                    );
                    ui.add(
                        Knob::new(&mut fx.eq.high_db, -15.0, 15.0, 0.0)
                            .bipolar()
                            .label("High")
                            .format(fmt_db),
                    );
                });
                fx_section(ui, "Filter", &mut fx.filter.enabled, |ui| {
                    egui::ComboBox::from_id_salt("fx_filter_mode")
                        .width(64.0)
                        .selected_text(fx.filter.mode.name())
                        .show_ui(ui, |ui| {
                            for m in FilterMode::ALL.into_iter().skip(1) {
                                ui.selectable_value(&mut fx.filter.mode, m, m.name());
                            }
                        });
                    ui.add(
                        Knob::new(&mut fx.filter.cutoff, 20.0, 20_000.0, 2000.0)
                            .log()
                            .label("Cutoff")
                            .format(fmt_hz),
                    );
                    ui.add(
                        Knob::new(&mut fx.filter.resonance, 0.0, 1.0, 0.2)
                            .label("Reso")
                            .format(fmt_pct),
                    );
                });
                fx_section(ui, "Compressor", &mut fx.comp.enabled, |ui| {
                    ui.add(
                        Knob::new(&mut fx.comp.threshold_db, -48.0, 0.0, -18.0)
                            .label("Thresh")
                            .format(fmt_db),
                    );
                    ui.add(
                        Knob::new(&mut fx.comp.ratio, 1.0, 20.0, 4.0)
                            .log()
                            .label("Ratio")
                            .format(|v| format!("{v:.1}:1")),
                    );
                    ui.add(
                        Knob::new(&mut fx.comp.attack_ms, 0.1, 100.0, 5.0)
                            .log()
                            .label("Attack")
                            .format(|v| format!("{v:.1} ms")),
                    );
                    ui.add(
                        Knob::new(&mut fx.comp.release_ms, 10.0, 1000.0, 120.0)
                            .log()
                            .label("Release")
                            .format(|v| format!("{v:.0} ms")),
                    );
                    ui.add(
                        Knob::new(&mut fx.comp.makeup_db, 0.0, 24.0, 4.0)
                            .label("Gain")
                            .format(fmt_db),
                    );
                });
                fx_section(ui, "Chorus", &mut fx.chorus.enabled, |ui| {
                    ui.add(
                        Knob::new(&mut fx.chorus.rate, 0.05, 5.0, 0.8)
                            .log()
                            .label("Rate")
                            .format(|v| format!("{v:.2} Hz")),
                    );
                    ui.add(
                        Knob::new(&mut fx.chorus.depth, 0.0, 1.0, 0.5)
                            .label("Depth")
                            .format(fmt_pct),
                    );
                    ui.add(
                        Knob::new(&mut fx.chorus.mix, 0.0, 1.0, 0.5)
                            .label("Mix")
                            .format(fmt_pct),
                    );
                });
                fx_section(ui, "Delay", &mut fx.delay.enabled, |ui| {
                    let label = DELAY_TIMES
                        .iter()
                        .find(|(b, _)| (*b - fx.delay.beats).abs() < 1e-3)
                        .map(|(_, l)| *l)
                        .unwrap_or("custom");
                    ui.vertical(|ui| {
                        egui::ComboBox::from_id_salt("fx_delay_time")
                            .width(84.0)
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                for (b, l) in DELAY_TIMES {
                                    ui.selectable_value(&mut fx.delay.beats, b, l);
                                }
                            });
                        ui.label(
                            RichText::new(format!("{:.0} ms", fx.delay.beats * 60_000.0 / bpm))
                                .small()
                                .color(TEXT_DIM),
                        );
                        ui.checkbox(&mut fx.delay.ping_pong, "Ping-pong");
                    });
                    ui.add(
                        Knob::new(&mut fx.delay.feedback, 0.0, 0.95, 0.4)
                            .label("Feedback")
                            .format(fmt_pct),
                    );
                    ui.add(
                        Knob::new(&mut fx.delay.damping, 0.0, 0.95, 0.3)
                            .label("Damp")
                            .format(fmt_pct),
                    );
                    ui.add(
                        Knob::new(&mut fx.delay.mix, 0.0, 1.0, 0.3)
                            .label("Mix")
                            .format(fmt_pct),
                    );
                });
                fx_section(ui, "Reverb", &mut fx.reverb.enabled, |ui| {
                    ui.add(
                        Knob::new(&mut fx.reverb.size, 0.0, 1.0, 0.7)
                            .label("Size")
                            .format(fmt_pct),
                    );
                    ui.add(
                        Knob::new(&mut fx.reverb.damping, 0.0, 1.0, 0.5)
                            .label("Damp")
                            .format(fmt_pct),
                    );
                    ui.add(
                        Knob::new(&mut fx.reverb.width, 0.0, 1.0, 1.0)
                            .label("Width")
                            .format(fmt_pct),
                    );
                    ui.add(
                        Knob::new(&mut fx.reverb.mix, 0.0, 1.0, 0.25)
                            .label("Mix")
                            .format(fmt_pct),
                    );
                });
                fx_section(ui, "Limiter", &mut fx.limiter.enabled, |ui| {
                    ui.add(
                        Knob::new(&mut fx.limiter.gain_db, 0.0, 18.0, 0.0)
                            .label("Gain")
                            .format(fmt_db),
                    );
                    ui.add(
                        Knob::new(&mut fx.limiter.ceiling_db, -12.0, 0.0, -0.3)
                            .label("Ceiling")
                            .format(fmt_db),
                    );
                    ui.add(
                        Knob::new(&mut fx.limiter.release_ms, 10.0, 500.0, 80.0)
                            .log()
                            .label("Release")
                            .format(|v| format!("{v:.0} ms")),
                    );
                });
            });
    }
}

fn fx_count(fx: &FxChain) -> usize {
    [
        fx.drive.enabled,
        fx.eq.enabled,
        fx.filter.enabled,
        fx.comp.enabled,
        fx.chorus.enabled,
        fx.delay.enabled,
        fx.reverb.enabled,
        fx.limiter.enabled,
    ]
    .iter()
    .filter(|e| **e)
    .count()
}

fn fx_section(ui: &mut Ui, name: &str, enabled: &mut bool, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(if *enabled {
            Color32::from_rgb(34, 35, 39)
        } else {
            Color32::from_rgb(28, 29, 33)
        })
        .stroke(Stroke::new(1.0, Color32::from_rgb(44, 45, 49)))
        .corner_radius(3)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                led(ui, enabled, GREEN, "Enable");
                ui.label(RichText::new(name).strong().color(if *enabled {
                    TEXT
                } else {
                    TEXT_DIM
                }));
            });
            ui.add_enabled_ui(*enabled, |ui| {
                ui.horizontal(add);
            });
        });
    ui.add_space(2.0);
}

/// Vertical fader for a mixer track.
fn fader(ui: &mut Ui, value: &mut f32) {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(22.0, FADER_H), Sense::click_and_drag());
    let to_y = |v: f32| rect.bottom() - 8.0 - v * (rect.height() - 16.0);
    if resp.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let dy = resp.drag_delta().y / (rect.height() - 16.0) * if fine { 0.2 } else { 1.0 };
        *value = (*value - dy).clamp(0.0, 1.0);
        resp.mark_changed();
    }
    if resp.double_clicked() {
        *value = FADER_UNITY;
        resp.mark_changed();
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            *value = (*value + scroll / 1500.0).clamp(0.0, 1.0);
            ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        }
    }
    let painter = ui.painter();
    painter.rect_filled(
        Rect::from_center_size(rect.center(), vec2(4.0, rect.height() - 12.0)),
        2,
        Color32::from_rgb(14, 15, 19),
    );
    let unity = to_y(FADER_UNITY);
    painter.hline(
        rect.left() + 2.0..=rect.right() - 2.0,
        unity,
        Stroke::new(1.0, TEXT_DIM),
    );
    let y = to_y(*value);
    let cap = Rect::from_center_size(pos2(rect.center().x, y), vec2(20.0, 10.0));
    painter.rect_filled(
        cap,
        2,
        if resp.hovered() || resp.dragged() {
            Color32::from_rgb(204, 205, 209)
        } else {
            Color32::from_rgb(174, 175, 179)
        },
    );
    painter.hline(
        cap.x_range(),
        y,
        Stroke::new(1.0, Color32::from_rgb(27, 28, 32)),
    );
    resp.on_hover_text(fmt_db(gain_to_db(fader_gain(*value))));
}
