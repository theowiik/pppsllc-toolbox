use super::*;
use crate::audio::raw::preview;
use crate::ui::browser::SamplePayload;
use std::path::PathBuf;

pub(super) fn raw_ui(ui: &mut Ui, p: &mut RawParams, id: Id) -> Option<PathBuf> {
    static PATCHES: std::sync::LazyLock<Vec<(&str, RawParams)>> =
        std::sync::LazyLock::new(presets::raw_presets);
    let patches = &*PATCHES;
    let current = patches.iter().position(|(_, params)| params == p);
    let key = egui::Id::unique(("raw_page", id));
    let mut page = ui.data_mut(|d| d.get_temp::<usize>(key).unwrap_or_default());
    ui.horizontal(|ui| {
        ui.label(RichText::new("RAW").strong().color(ACCENT));
        egui::ComboBox::from_id_salt(("raw_preset", id))
            .width(164.0)
            .selected_text(current.map_or("Custom", |i| patches[i].0))
            .show_ui(ui, |ui| {
                for (i, (name, patch)) in patches.iter().enumerate() {
                    if ui.selectable_label(current == Some(i), *name).clicked() {
                        *p = patch.clone();
                    }
                }
            });
        if ui.button("◀").clicked() {
            *p = patches[(current.unwrap_or(0) + patches.len() - 1) % patches.len()]
                .1
                .clone();
        }
        if ui.button("▶").clicked() {
            *p = patches[current.map_or(0, |i| (i + 1) % patches.len())]
                .1
                .clone();
        }
        ui.separator();
        for (i, title) in ["Sound", "Motion", "Effects"].iter().enumerate() {
            ui.selectable_value(&mut page, i, *title);
        }
        ui.add(
            Knob::new(&mut p.gain, 0.0, 1.0, 0.55)
                .small()
                .format(fmt_pct),
        )
        .on_hover_text("Output gain");
    });
    ui.data_mut(|d| d.insert_temp(key, page));
    let mut path = None;
    ui.spacing_mut().item_spacing.x = 11.0;
    match page {
        0 => {
            oscillator(ui, "OSC A", &mut p.a, ACCENT);
            oscillator(ui, "OSC B", &mut p.b, GREEN);
            section(ui, "MIX + NOISE", |ui| {
                ui.horizontal(|ui| {
                    knobs(
                        ui,
                        [
                            ("FM B→A", &mut p.fm, 0.0),
                            ("Sub", &mut p.sub, 0.36),
                            ("Noise", &mut p.noise, 0.045),
                            ("Color", &mut p.color, 0.9),
                        ],
                    );
                    ui.vertical(|ui| {
                        use RawNoise::*;
                        egui::ComboBox::from_id_salt("source")
                            .selected_text(format!("{:?}", p.source))
                            .show_ui(ui, |ui| {
                                for source in [White, Pink, Dust, Digital, Metal, Sample] {
                                    ui.add_enabled_ui(
                                        source != Sample || p.sample.is_some(),
                                        |ui| {
                                            ui.selectable_value(
                                                &mut p.source,
                                                source,
                                                format!("{source:?}"),
                                            );
                                        },
                                    );
                                }
                            });
                        let label = p
                            .sample
                            .as_ref()
                            .map_or("Drop WAV here", |s| s.0.name.as_str());
                        let drop = ui
                            .add_sized(
                                [220.0, 22.0],
                                egui::Label::new(label).truncate().sense(Sense::hover()),
                            )
                            .on_hover_text(
                                "Drag a WAV from the browser here to loop it as the noise source",
                            );
                        if drop.dnd_hover_payload::<SamplePayload>().is_some() {
                            ui.painter()
                                .rect_filled(drop.rect, 2, ACCENT.gamma_multiply(0.35));
                        }
                        if let Some(file) = drop.dnd_release_payload::<SamplePayload>() {
                            path = Some(file.0.clone());
                        }
                    });
                });
            });
            section(ui, "FILTER + ATTACK", |ui| {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("filter")
                        .width(66.0)
                        .selected_text(p.filter.name())
                        .show_ui(ui, |ui| {
                            for mode in FilterMode::ALL {
                                ui.selectable_value(&mut p.filter, mode, mode.name());
                            }
                        });
                    ui.add(
                        Knob::new(&mut p.cutoff, 40.0, 20000.0, 6800.0)
                            .log()
                            .label("Cutoff")
                            .format(fmt_hz),
                    );
                    knobs(
                        ui,
                        [
                            ("Res", &mut p.resonance, 0.19),
                            ("Punch", &mut p.punch, 0.08),
                        ],
                    );
                    ui.add(
                        Knob::new(&mut p.env_depth, -6.0, 6.0, 1.65)
                            .bipolar()
                            .label("Env"),
                    )
                    .on_hover_text("Filter envelope depth in octaves");
                    ui.checkbox(&mut p.mono, "Mono");
                    ui.add_enabled(
                        p.mono,
                        Knob::new(&mut p.glide, 0.0, 0.75, 0.075)
                            .label("Glide")
                            .format(fmt_time),
                    );
                });
            });
        }
        1 => {
            section(ui, "LFO  /  DRAW THE CURVE", |ui| {
                ui.horizontal(|ui| {
                    curve(ui, &mut p.curve);
                    ui.vertical(|ui| {
                        if ui.button("Sine").clicked() {
                            p.curve = RawParams::default().curve;
                        }
                        if ui.button("Ramp").clicked() {
                            p.curve = [-1.0, -0.72, -0.43, -0.14, 0.14, 0.43, 0.72, 1.0];
                        }
                        if ui.button("Gate").clicked() {
                            p.curve = [1.0, 1.0, 1.0, 1.0, -1.0, -1.0, -1.0, -1.0];
                        }
                    });
                });
                ui.horizontal(|ui| {
                    timing(ui, &mut p.beats, true);
                    ui.add_enabled(
                        p.beats == 0.0,
                        Knob::new(&mut p.rate, 0.05, 20.0, 0.55).log().label("Hz"),
                    );
                    for (label, value, default) in [
                        ("Cutoff", &mut p.sweep, 0.12),
                        ("Scan", &mut p.scan, 0.065),
                        ("FM", &mut p.fm_depth, 0.0),
                    ] {
                        ui.add(
                            Knob::new(value, -1.0, 1.0, default)
                                .bipolar()
                                .label(label)
                                .format(fmt_pct),
                        );
                    }
                    knobs(ui, [("Pump", &mut p.pump, 0.0)]);
                });
            });
            envelope(ui, "FILTER ENVELOPE", &mut p.filter_env, GREEN);
            envelope(ui, "AMPLITUDE", &mut p.amp_env, ACCENT);
        }
        _ => {
            section(ui, "DISTORTION + DYNAMICS", |ui| {
                ui.horizontal(|ui| {
                    use RawDrive::*;
                    for kind in [Soft, Hard, Fold, Sine] {
                        ui.selectable_value(&mut p.shape, kind, format!("{kind:?}"));
                    }
                    knobs(
                        ui,
                        [
                            ("Drive", &mut p.drive, 0.24),
                            ("3-band", &mut p.compression, 0.52),
                        ],
                    );
                });
            });
            section(ui, "PING-PONG DELAY", |ui| {
                ui.horizontal(|ui| {
                    timing(ui, &mut p.echo_beats, false);
                    knobs(
                        ui,
                        [
                            ("Mix", &mut p.delay, 0.24),
                            ("Damp", &mut p.echo_damp, 0.53),
                        ],
                    );
                    ui.add(
                        Knob::new(&mut p.feedback, 0.0, 0.8, 0.37)
                            .label("Feed")
                            .format(fmt_pct),
                    );
                });
            });
            section(ui, "CHORUS + REVERB", |ui| {
                ui.horizontal(|ui| {
                    knobs(
                        ui,
                        [
                            ("Chorus", &mut p.chorus, 0.22),
                            ("Depth", &mut p.chorus_depth, 0.5),
                        ],
                    );
                    ui.add(
                        Knob::new(&mut p.chorus_rate, 0.05, 8.0, 0.8)
                            .label("Hz")
                            .log(),
                    );
                    ui.separator();
                    knobs(
                        ui,
                        [
                            ("Verb", &mut p.reverb, 0.24),
                            ("Size", &mut p.size, 0.78),
                            ("Damp", &mut p.damping, 0.5),
                            ("Width", &mut p.reverb_width, 1.0),
                        ],
                    )
                });
            });
        }
    }
    path
}

fn knobs<const N: usize>(ui: &mut Ui, controls: [(&str, &mut f32, f32); N]) {
    for (name, value, default) in controls {
        ui.add(
            Knob::new(value, 0.0, 1.0, default)
                .label(name)
                .format(fmt_pct),
        );
    }
}

fn oscillator(ui: &mut Ui, title: &str, o: &mut RawOsc, color: Color32) {
    ui.push_id(title, |ui| {
        section(ui, title, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    egui::ComboBox::from_id_salt("table")
                        .width(102.0)
                        .selected_text(format!("{:?}", o.table))
                        .show_ui(ui, |ui| {
                            for table in RawTable::ALL {
                                ui.selectable_value(&mut o.table, table, format!("{table:?}"));
                            }
                        });
                    let (rect, _) = ui.allocate_exact_size(vec2(102.0, 36.0), Sense::hover());
                    ui.painter().rect_filled(rect, 2, GRID_BG);
                    let points = preview(o)
                        .into_iter()
                        .enumerate()
                        .map(|(i, x)| {
                            pos2(
                                rect.left() + rect.width() * i as f32 / 127.0,
                                rect.center().y - x.clamp(-1.6, 1.6) * 10.0,
                            )
                        })
                        .collect();
                    ui.painter()
                        .add(egui::Shape::line(points, Stroke::new(1.3, color)));
                });
                ui.vertical(|ui| {
                    ui.spacing_mut().interact_size.x = 54.0;
                    ui.add(
                        egui::DragValue::new(&mut o.voices)
                            .range(1..=16)
                            .suffix(" v"),
                    )
                    .on_hover_text("Unison voices");
                    ui.add(
                        egui::DragValue::new(&mut o.semi)
                            .range(-36..=36)
                            .suffix(" st"),
                    )
                    .on_hover_text("Semitones");
                    ui.add(
                        egui::DragValue::new(&mut o.fine)
                            .range(-100.0..=100.0)
                            .suffix(" ct"),
                    )
                    .on_hover_text("Cents");
                });
                knobs(
                    ui,
                    [
                        ("Pos", &mut o.morph, 0.0),
                        ("Detune", &mut o.detune, 0.52),
                        ("Width", &mut o.width, 0.93),
                    ],
                );
                ui.add(
                    Knob::new(&mut o.bend, -0.98, 0.98, 0.0)
                        .bipolar()
                        .label("Bend")
                        .format(fmt_pct),
                );
                knobs(ui, [("Level", &mut o.level, 0.86)]);
            });
        })
    });
}

fn timing(ui: &mut Ui, beats: &mut f32, free: bool) {
    let times = DELAY_TIMES
        .into_iter()
        .chain([(0.0, "Free"), (4.0, "1 bar"), (8.0, "2 bars")]);
    let name = times
        .clone()
        .find(|(t, _)| *t == *beats)
        .map_or("Custom", |(_, s)| s);
    egui::ComboBox::from_id_salt(("time", free))
        .selected_text(name)
        .show_ui(ui, |ui| {
            for (t, name) in times {
                if free || (t > 0.0 && t <= 2.0) {
                    ui.selectable_value(beats, t, name);
                }
            }
        });
}

fn curve(ui: &mut Ui, values: &mut [f32; 8]) {
    let (rect, response) = ui.allocate_exact_size(vec2(350.0, 90.0), Sense::click_and_drag());
    let press = press_event(ui, rect)
        .filter(|(button, _, _)| *button == egui::PointerButton::Primary)
        .map(|(_, pos, _)| pos);
    if let Some(pos) = press.or_else(|| {
        response
            .interact_pointer_pos()
            .filter(|_| response.dragged())
    }) {
        let i = ((pos.x - rect.left()) * 8.0 / rect.width())
            .round()
            .clamp(0.0, 8.0) as usize;
        values[i % 8] = ((rect.center().y - pos.y) / 40.0).clamp(-1.0, 1.0);
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 2, GRID_BG);
    painter.hline(rect.x_range(), rect.center().y, Stroke::new(1.0, GRID_BAR));
    let mut points = Vec::new();
    for i in 0..=8 {
        let x = rect.left() + rect.width() * i as f32 / 8.0;
        painter.vline(x, rect.y_range(), Stroke::new(1.0, GRID_BAR));
        let pos = pos2(x, rect.center().y - values[i % 8] * 40.0);
        points.push(pos);
        painter.circle_filled(pos, 3.0, GREEN);
    }
    painter.add(egui::Shape::line(points, Stroke::new(1.6, GREEN)));
}
