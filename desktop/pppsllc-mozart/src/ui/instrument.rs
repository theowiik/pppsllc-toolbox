//! Instrument windows: the parameters of each built-in instrument.

use eframe::egui::{self, Color32, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use super::App;
mod raw;
use super::widgets::*;
use crate::presets;
use crate::project::*;
use raw::raw_ui;

impl App {
    pub(super) fn instrument_window(&mut self, ui: &mut Ui, id: Id) {
        let Some(ci) = self.project.channel_index(id) else {
            return;
        };
        let mut open_piano = false;
        let mut pick_sample = false;
        {
            let ch = &mut self.project.channels[ci];
            ui.horizontal(|ui| {
                ui.color_edit_button_srgb(&mut ch.color);
                ui.add(egui::TextEdit::singleline(&mut ch.name).desired_width(120.0));
                ui.add(
                    Knob::new(&mut ch.volume, 0.0, 1.0, DEFAULT_VELOCITY)
                        .small()
                        .format(fmt_pct),
                )
                .on_hover_text("Volume");
                ui.add(
                    Knob::new(&mut ch.pan, -1.0, 1.0, 0.0)
                        .small()
                        .bipolar()
                        .format(fmt_pan),
                )
                .on_hover_text("Pan");
                ui.label(RichText::new("Mixer").color(TEXT_DIM));
                let mut track = ch.mixer_track as u32;
                if ui
                    .add(
                        egui::DragValue::new(&mut track)
                            .range(0..=(MIXER_TRACKS as u32 - 1))
                            .speed(0.1)
                            .custom_formatter(
                                |v, _| if v == 0.0 { "M".into() } else { format!("{v}") },
                            ),
                    )
                    .changed()
                {
                    ch.mixer_track = track as usize;
                }
                if ui.button("Piano roll").clicked() {
                    open_piano = true;
                }
            });
            ui.separator();
            match &mut ch.instrument {
                Instrument::Synth(p) => synth_ui(ui, p, id),
                Instrument::Raw(p) => {
                    if let Some(path) = raw_ui(ui, p, id) {
                        match self.browser.load_sample(&path) {
                            Ok(sample) => {
                                p.path = Some(path);
                                p.sample = Some(SampleRef(sample));
                                p.source = RawNoise::Sample;
                            }
                            Err(e) => self.set_status(e),
                        }
                    }
                }
                Instrument::Fm(p) => fm_ui(ui, p, id),
                Instrument::Pluck(p) => pluck_ui(ui, p, id),
                Instrument::Kick(p) => kick_ui(ui, p),
                Instrument::Snare(p) => snare_ui(ui, p),
                Instrument::HiHat(p) => hat_ui(ui, p),
                Instrument::Clap(p) => clap_ui(ui, p),
                Instrument::Sampler(p) => pick_sample = sampler_ui(ui, p),
            }
        }
        if open_piano {
            self.open_piano_roll(id);
        }
        if pick_sample {
            self.show_browser = true;
            self.set_status(
                "Drag a WAV file from the browser onto the channel, or double click it",
            );
        }
    }
}

fn preset_menu<T: Clone>(ui: &mut Ui, id: Id, presets: Vec<(&'static str, T)>, target: &mut T) {
    egui::ComboBox::from_id_salt(("preset", id))
        .selected_text("Presets")
        .width(110.0)
        .show_ui(ui, |ui| {
            for (name, p) in presets {
                if ui.selectable_label(false, name).clicked() {
                    *target = p;
                }
            }
        });
}

fn envelope(ui: &mut Ui, title: &str, env: &mut Adsr, color: Color32) {
    section(ui, title, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                Knob::new(&mut env.a, 0.0005, 5.0, 0.005)
                    .log()
                    .label("Att")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut env.d, 0.005, 10.0, 0.3)
                    .log()
                    .label("Dec")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut env.s, 0.0, 1.0, 0.8)
                    .label("Sus")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut env.r, 0.005, 10.0, 0.15)
                    .log()
                    .label("Rel")
                    .format(fmt_time),
            );
            adsr_graph(ui, env, color);
        });
    });
}

fn wave_picker(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, wave: &mut Wave) {
    ui.push_id(id, |ui| {
        egui::ComboBox::from_id_salt("wave")
            .width(76.0)
            .selected_text(wave.name())
            .show_ui(ui, |ui| {
                for w in Wave::ALL {
                    ui.selectable_value(wave, w, w.name());
                }
            });
    });
}

fn synth_ui(ui: &mut Ui, p: &mut SynthParams, id: Id) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Synth").strong().color(ACCENT));
        let mut copy = p.clone();
        preset_menu(ui, id, presets::synth_presets(), &mut copy);
        if copy != *p {
            *p = copy;
        }
        ui.add(
            Knob::new(&mut p.gain, 0.0, 1.0, 0.7)
                .small()
                .format(fmt_pct),
        )
        .on_hover_text("Output gain");
    });
    section(ui, "OSCILLATORS", |ui| {
        for (i, osc) in p.osc.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}", i + 1)).strong());
                wave_picker(ui, ("osc", id, i), &mut osc.wave);
                ui.add(
                    Knob::new(&mut osc.level, 0.0, 1.0, if i == 0 { 1.0 } else { 0.0 })
                        .small()
                        .format(fmt_pct),
                )
                .on_hover_text("Level");
                ui.label(RichText::new("Semi").color(TEXT_DIM).small());
                ui.add(
                    egui::DragValue::new(&mut osc.semi)
                        .range(-48..=48)
                        .speed(0.1),
                );
                ui.add(
                    Knob::new(&mut osc.fine, -100.0, 100.0, 0.0)
                        .small()
                        .bipolar()
                        .format(|v| format!("{v:+.0} ct")),
                )
                .on_hover_text("Fine tune");
            });
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Unison").color(TEXT_DIM));
            ui.add(egui::DragValue::new(&mut p.unison).range(1..=7).speed(0.05));
            ui.add(
                Knob::new(&mut p.detune, 0.0, 100.0, 12.0)
                    .small()
                    .format(|v| format!("{v:.0} ct")),
            )
            .on_hover_text("Detune");
            ui.add(
                Knob::new(&mut p.spread, 0.0, 1.0, 0.6)
                    .small()
                    .format(fmt_pct),
            )
            .on_hover_text("Stereo spread");
        });
    });
    section(ui, "FILTER", |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                for m in FilterMode::ALL {
                    ui.selectable_value(&mut p.filter, m, m.name());
                }
            });
            ui.add(
                Knob::new(&mut p.cutoff, 20.0, 20_000.0, 6000.0)
                    .log()
                    .label("Cutoff")
                    .format(fmt_hz),
            );
            ui.add(
                Knob::new(&mut p.resonance, 0.0, 1.0, 0.15)
                    .label("Reso")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut p.env_amount, -1.0, 1.0, 0.0)
                    .bipolar()
                    .label("Env")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut p.key_track, 0.0, 1.0, 0.3)
                    .label("Key")
                    .format(fmt_pct),
            );
        });
    });
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            envelope(ui, "AMP ENVELOPE", &mut p.amp_env, GREEN);
            envelope(ui, "FILTER ENVELOPE", &mut p.filter_env, ACCENT);
        });
        ui.vertical(|ui| {
            section(ui, "LFO", |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        Knob::new(&mut p.lfo_rate, 0.05, 20.0, 5.0)
                            .log()
                            .label("Rate")
                            .format(|v| format!("{v:.2} Hz")),
                    );
                    ui.add(
                        Knob::new(&mut p.lfo_pitch, 0.0, 2.0, 0.0)
                            .label("Pitch")
                            .format(|v| format!("{v:.2} st")),
                    );
                    ui.add(
                        Knob::new(&mut p.lfo_cutoff, 0.0, 4.0, 0.0)
                            .label("Cutoff")
                            .format(|v| format!("{v:.1} oct")),
                    );
                });
            });
            section(ui, "VOICE", |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut p.mono, "Mono / legato");
                    ui.add_enabled(
                        p.mono,
                        Knob::new(&mut p.glide, 0.0, 1.0, 0.06)
                            .label("Glide")
                            .format(fmt_time),
                    );
                });
            });
        });
    });
}

fn fm_ui(ui: &mut Ui, p: &mut FmParams, id: Id) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("FM Synth").strong().color(ACCENT));
        let mut copy = p.clone();
        preset_menu(ui, id, presets::fm_presets(), &mut copy);
        if copy != *p {
            *p = copy;
        }
        ui.add(
            Knob::new(&mut p.gain, 0.0, 1.0, 0.7)
                .small()
                .format(fmt_pct),
        )
        .on_hover_text("Output gain");
    });
    section(ui, "ALGORITHM", |ui| {
        ui.horizontal(|ui| {
            let alg = &FM_ALGORITHMS[p.algorithm.min(FM_ALGORITHMS.len() - 1)];
            egui::ComboBox::from_id_salt(("fm_alg", id))
                .width(120.0)
                .selected_text(alg.name)
                .show_ui(ui, |ui| {
                    for (i, a) in FM_ALGORITHMS.iter().enumerate() {
                        ui.selectable_value(&mut p.algorithm, i, a.name);
                    }
                });
            ui.label(
                RichText::new("\">\" means modulates; numbers after the last \">\" are heard")
                    .small()
                    .color(TEXT_DIM),
            );
        });
        ui.horizontal(|ui| {
            ui.add(
                Knob::new(&mut p.feedback, 0.0, 1.0, 0.0)
                    .label("Feedback")
                    .format(fmt_pct),
            )
            .on_hover_text("Operator 4 modulates itself");
            ui.add(
                Knob::new(&mut p.vel_sens, 0.0, 1.0, 0.5)
                    .label("Vel>Mod")
                    .format(fmt_pct),
            )
            .on_hover_text("Velocity brightens the sound");
        });
    });
    let carriers = FM_ALGORITHMS[p.algorithm.min(FM_ALGORITHMS.len() - 1)].carriers;
    for (i, op) in p.ops.iter_mut().enumerate() {
        let carrier = carriers & (1 << i) != 0;
        let title = format!(
            "OPERATOR {} · {}",
            i + 1,
            if carrier { "carrier" } else { "modulator" }
        );
        section(ui, &title, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Ratio").color(TEXT_DIM).small());
                    ui.add(
                        egui::DragValue::new(&mut op.ratio)
                            .range(0.0..=32.0)
                            .speed(0.01)
                            .fixed_decimals(2),
                    );
                });
                ui.add(
                    Knob::new(&mut op.level, 0.0, 1.0, 0.5)
                        .label(if carrier { "Level" } else { "Depth" })
                        .format(fmt_pct),
                );
                ui.add(
                    Knob::new(&mut op.env.a, 0.0005, 5.0, 0.001)
                        .log()
                        .label("Att")
                        .format(fmt_time),
                );
                ui.add(
                    Knob::new(&mut op.env.d, 0.005, 10.0, 0.5)
                        .log()
                        .label("Dec")
                        .format(fmt_time),
                );
                ui.add(
                    Knob::new(&mut op.env.s, 0.0, 1.0, 0.5)
                        .label("Sus")
                        .format(fmt_pct),
                );
                ui.add(
                    Knob::new(&mut op.env.r, 0.005, 10.0, 0.3)
                        .log()
                        .label("Rel")
                        .format(fmt_time),
                );
                adsr_graph(ui, &op.env, if carrier { GREEN } else { ACCENT });
            });
        });
    }
}

fn pluck_ui(ui: &mut Ui, p: &mut PluckParams, id: Id) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Pluck").strong().color(ACCENT));
        let mut copy = p.clone();
        preset_menu(ui, id, presets::pluck_presets(), &mut copy);
        if copy != *p {
            *p = copy;
        }
    });
    section(ui, "STRING", |ui| {
        ui.horizontal(|ui| {
            ui.add(
                Knob::new(&mut p.decay, 0.1, 10.0, 3.0)
                    .log()
                    .label("Decay")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut p.brightness, 0.0, 1.0, 0.7)
                    .label("Bright")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut p.damping, 0.0, 0.95, 0.35)
                    .label("Damp")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut p.release, 0.01, 3.0, 0.3)
                    .log()
                    .label("Release")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut p.gain, 0.0, 1.0, 0.8)
                    .label("Gain")
                    .format(fmt_pct),
            );
        });
    });
}

fn drum_header(ui: &mut Ui, name: &str) {
    ui.label(RichText::new(name).strong().color(ACCENT));
    ui.label(
        RichText::new("Pitched by the note: C5 plays it as designed")
            .small()
            .color(TEXT_DIM),
    );
}

fn kick_ui(ui: &mut Ui, p: &mut KickParams) {
    drum_header(ui, "Kick");
    section(ui, "BODY", |ui| {
        ui.horizontal(|ui| {
            ui.add(
                Knob::new(&mut p.pitch_start, 50.0, 800.0, 230.0)
                    .log()
                    .label("Start")
                    .format(fmt_hz),
            );
            ui.add(
                Knob::new(&mut p.pitch_end, 20.0, 200.0, 48.0)
                    .log()
                    .label("End")
                    .format(fmt_hz),
            );
            ui.add(
                Knob::new(&mut p.sweep, 0.002, 0.5, 0.045)
                    .log()
                    .label("Sweep")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut p.decay, 0.05, 3.0, 0.45)
                    .log()
                    .label("Decay")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut p.click, 0.0, 1.0, 0.35)
                    .label("Click")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut p.drive, 0.0, 1.0, 0.25)
                    .label("Drive")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut p.gain, 0.0, 1.0, 0.9)
                    .label("Gain")
                    .format(fmt_pct),
            );
        });
    });
    if ui.button("Reset").clicked() {
        *p = KickParams::default();
    }
}

fn snare_ui(ui: &mut Ui, p: &mut SnareParams) {
    drum_header(ui, "Snare");
    section(ui, "TONE AND NOISE", |ui| {
        ui.horizontal(|ui| {
            ui.add(
                Knob::new(&mut p.tone, 80.0, 500.0, 190.0)
                    .log()
                    .label("Tone")
                    .format(fmt_hz),
            );
            ui.add(
                Knob::new(&mut p.tone_decay, 0.01, 1.0, 0.1)
                    .log()
                    .label("T.Decay")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut p.noise_decay, 0.01, 1.5, 0.2)
                    .log()
                    .label("N.Decay")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut p.noise_color, 200.0, 12_000.0, 1800.0)
                    .log()
                    .label("Color")
                    .format(fmt_hz),
            );
            ui.add(
                Knob::new(&mut p.snappy, 0.0, 1.0, 0.65)
                    .label("Snappy")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut p.gain, 0.0, 1.0, 0.8)
                    .label("Gain")
                    .format(fmt_pct),
            );
        });
    });
    if ui.button("Reset").clicked() {
        *p = SnareParams::default();
    }
}

fn hat_ui(ui: &mut Ui, p: &mut HatParams) {
    drum_header(ui, "Hi-Hat");
    section(ui, "METAL", |ui| {
        ui.horizontal(|ui| {
            ui.add(
                Knob::new(&mut p.decay, 0.01, 2.0, 0.07)
                    .log()
                    .label("Decay")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut p.tone, 2000.0, 14_000.0, 7500.0)
                    .log()
                    .label("Tone")
                    .format(fmt_hz),
            );
            ui.add(
                Knob::new(&mut p.metal, 0.0, 1.0, 0.55)
                    .label("Metal")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut p.gain, 0.0, 1.0, 0.6)
                    .label("Gain")
                    .format(fmt_pct),
            );
        });
    });
    ui.horizontal(|ui| {
        if ui.button("Closed").clicked() {
            p.decay = 0.06;
        }
        if ui.button("Open").clicked() {
            p.decay = 0.45;
        }
        if ui.button("Reset").clicked() {
            *p = HatParams::default();
        }
    });
}

fn clap_ui(ui: &mut Ui, p: &mut ClapParams) {
    drum_header(ui, "Clap");
    section(ui, "CLAP", |ui| {
        ui.horizontal(|ui| {
            ui.add(
                Knob::new(&mut p.decay, 0.02, 2.0, 0.22)
                    .log()
                    .label("Decay")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut p.tone, 400.0, 5000.0, 1300.0)
                    .log()
                    .label("Tone")
                    .format(fmt_hz),
            );
            ui.add(
                Knob::new(&mut p.spread, 0.002, 0.05, 0.011)
                    .log()
                    .label("Spread")
                    .format(fmt_time),
            );
            ui.add(
                Knob::new(&mut p.gain, 0.0, 1.0, 0.8)
                    .label("Gain")
                    .format(fmt_pct),
            );
        });
    });
    if ui.button("Reset").clicked() {
        *p = ClapParams::default();
    }
}

/// Returns true if the user asked to pick a sample.
fn sampler_ui(ui: &mut Ui, p: &mut SamplerParams) -> bool {
    let mut pick = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Sampler").strong().color(ACCENT));
        match &p.sample {
            Some(s) => {
                ui.label(format!(
                    "{} · {:.2} s · {} Hz",
                    s.0.name,
                    s.0.duration_secs(),
                    s.0.sample_rate
                ));
            }
            None => {
                let missing = p.path.as_ref().map(|p| format!("missing: {}", p.display()));
                ui.label(
                    RichText::new(missing.unwrap_or_else(|| "No sample loaded".into()))
                        .color(TEXT_DIM),
                );
            }
        }
        if ui.button("Load...").clicked() {
            pick = true;
        }
    });
    if let Some(s) = &p.sample {
        waveform(ui, &s.0, p.start, p.reverse);
    }
    section(ui, "PLAYBACK", |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Root key").color(TEXT_DIM).small());
                let mut root = p.root_key as i32;
                ui.add(
                    egui::DragValue::new(&mut root)
                        .range(0..=127)
                        .speed(0.1)
                        .custom_formatter(|v, _| note_name(v as u8)),
                );
                p.root_key = root as u8;
            });
            ui.add(
                Knob::new(&mut p.fine, -100.0, 100.0, 0.0)
                    .bipolar()
                    .label("Fine")
                    .format(|v| format!("{v:+.0} ct")),
            );
            ui.add(
                Knob::new(&mut p.start, 0.0, 0.99, 0.0)
                    .label("Start")
                    .format(fmt_pct),
            );
            ui.add(
                Knob::new(&mut p.gain, 0.0, 1.0, 0.9)
                    .label("Gain")
                    .format(fmt_pct),
            );
            ui.vertical(|ui| {
                ui.checkbox(&mut p.one_shot, "One shot")
                    .on_hover_text("Play to the end, ignoring note length");
                ui.checkbox(&mut p.reverse, "Reverse");
            });
        });
    });
    envelope(ui, "ENVELOPE", &mut p.env, GREEN);
    pick
}

fn waveform(ui: &mut Ui, s: &crate::sample::SampleData, start: f32, reverse: bool) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width().max(360.0), 70.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3, PANEL_DARK);
    let n = s.len();
    let cols = rect.width() as usize;
    if n == 0 || cols == 0 {
        return;
    }
    let mid = rect.center().y;
    let h = rect.height() / 2.0 - 3.0;
    for c in 0..cols {
        let a = c * n / cols;
        let b = ((c + 1) * n / cols).max(a + 1).min(n);
        let (mut lo, mut hi) = (0.0f32, 0.0f32);
        for i in (a..b).step_by(((b - a) / 64).max(1)) {
            let v = (s.left[i] + s.right[i]) * 0.5;
            lo = lo.min(v);
            hi = hi.max(v);
        }
        let x = rect.left() + c as f32 + 0.5;
        painter.vline(
            x,
            (mid - hi * h)..=(mid - lo * h).max(mid - hi * h + 1.0),
            Stroke::new(1.0, GREEN),
        );
    }
    let sx = if reverse {
        rect.right() - start * rect.width()
    } else {
        rect.left() + start * rect.width()
    };
    painter.vline(sx, rect.y_range(), Stroke::new(2.0, ACCENT));
    let shaded = if reverse {
        Rect::from_min_max(pos2(sx, rect.top()), rect.max)
    } else {
        Rect::from_min_max(rect.min, pos2(sx, rect.bottom()))
    };
    painter.rect_filled(shaded, 0, Color32::from_black_alpha(100));
}
