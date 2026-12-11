//! Factory presets for the built-in instruments.

use crate::project::*;

fn osc(wave: Wave, level: f32, semi: i32, fine: f32) -> Osc {
    Osc {
        wave,
        level,
        semi,
        fine,
    }
}

const OFF: Osc = Osc {
    wave: Wave::Sine,
    level: 0.0,
    semi: 0,
    fine: 0.0,
};

pub fn synth_presets() -> Vec<(&'static str, SynthParams)> {
    let d = SynthParams::default();
    vec![
        ("Init", d.clone()),
        (
            "Saw Lead",
            SynthParams {
                osc: [
                    osc(Wave::Saw, 1.0, 0, 0.0),
                    osc(Wave::Saw, 0.8, 0, 9.0),
                    OFF,
                ],
                filter: FilterMode::LowPass24,
                cutoff: 3200.0,
                resonance: 0.2,
                env_amount: 0.25,
                filter_env: Adsr::new(0.001, 0.3, 0.3, 0.2),
                amp_env: Adsr::new(0.005, 0.2, 0.9, 0.2),
                lfo_rate: 5.5,
                lfo_pitch: 0.12,
                gain: 0.5,
                ..d.clone()
            },
        ),
        (
            "Super Saw",
            SynthParams {
                osc: [
                    osc(Wave::Saw, 1.0, 0, 0.0),
                    osc(Wave::Saw, 0.4, 12, 0.0),
                    OFF,
                ],
                unison: 7,
                detune: 28.0,
                spread: 0.9,
                filter: FilterMode::LowPass12,
                cutoff: 8000.0,
                resonance: 0.05,
                amp_env: Adsr::new(0.01, 0.4, 0.85, 0.35),
                gain: 0.45,
                ..d.clone()
            },
        ),
        (
            "Bass",
            SynthParams {
                osc: [
                    osc(Wave::Saw, 0.9, 0, 0.0),
                    osc(Wave::Square, 0.6, -12, 0.0),
                    OFF,
                ],
                filter: FilterMode::LowPass24,
                cutoff: 380.0,
                resonance: 0.25,
                env_amount: 0.35,
                key_track: 0.5,
                filter_env: Adsr::new(0.001, 0.25, 0.15, 0.1),
                amp_env: Adsr::new(0.002, 0.3, 0.85, 0.06),
                gain: 0.75,
                ..d.clone()
            },
        ),
        (
            "Acid",
            SynthParams {
                osc: [osc(Wave::Saw, 1.0, 0, 0.0), OFF, OFF],
                filter: FilterMode::LowPass24,
                cutoff: 300.0,
                resonance: 0.82,
                env_amount: 0.55,
                key_track: 0.4,
                filter_env: Adsr::new(0.001, 0.22, 0.0, 0.1),
                amp_env: Adsr::new(0.002, 0.2, 0.9, 0.05),
                mono: true,
                glide: 0.07,
                gain: 0.55,
                ..d.clone()
            },
        ),
        (
            "Sub Bass",
            SynthParams {
                osc: [
                    osc(Wave::Sine, 1.0, 0, 0.0),
                    osc(Wave::Triangle, 0.25, 0, 0.0),
                    OFF,
                ],
                filter: FilterMode::Off,
                amp_env: Adsr::new(0.003, 0.2, 1.0, 0.08),
                gain: 0.9,
                ..d.clone()
            },
        ),
        (
            "Pad",
            SynthParams {
                osc: [
                    osc(Wave::Saw, 1.0, 0, 0.0),
                    osc(Wave::Triangle, 0.5, 12, 0.0),
                    OFF,
                ],
                unison: 5,
                detune: 18.0,
                spread: 0.8,
                filter: FilterMode::LowPass12,
                cutoff: 1600.0,
                resonance: 0.1,
                env_amount: 0.15,
                filter_env: Adsr::new(0.8, 1.5, 0.5, 1.2),
                amp_env: Adsr::new(0.5, 1.0, 0.85, 1.0),
                lfo_rate: 0.3,
                lfo_cutoff: 0.4,
                gain: 0.45,
                ..d.clone()
            },
        ),
        (
            "Strings",
            SynthParams {
                osc: [
                    osc(Wave::Saw, 1.0, 0, 0.0),
                    osc(Wave::Saw, 0.6, 0, -11.0),
                    OFF,
                ],
                unison: 3,
                detune: 10.0,
                filter: FilterMode::LowPass12,
                cutoff: 2500.0,
                amp_env: Adsr::new(0.25, 0.5, 0.9, 0.6),
                lfo_rate: 5.0,
                lfo_pitch: 0.08,
                gain: 0.45,
                ..d.clone()
            },
        ),
        (
            "Pluck",
            SynthParams {
                osc: [
                    osc(Wave::Saw, 1.0, 0, 0.0),
                    osc(Wave::Square, 0.4, 12, 0.0),
                    OFF,
                ],
                filter: FilterMode::LowPass24,
                cutoff: 500.0,
                resonance: 0.2,
                env_amount: 0.6,
                filter_env: Adsr::new(0.001, 0.18, 0.0, 0.15),
                amp_env: Adsr::new(0.001, 0.35, 0.0, 0.25),
                gain: 0.6,
                ..d.clone()
            },
        ),
        (
            "Square Lead",
            SynthParams {
                osc: [
                    osc(Wave::Square, 1.0, 0, 0.0),
                    osc(Wave::Pulse, 0.3, 12, 0.0),
                    OFF,
                ],
                filter: FilterMode::LowPass12,
                cutoff: 4000.0,
                amp_env: Adsr::new(0.005, 0.1, 0.9, 0.15),
                lfo_rate: 5.0,
                lfo_pitch: 0.2,
                mono: true,
                glide: 0.05,
                gain: 0.45,
                ..d.clone()
            },
        ),
    ]
}

fn op(ratio: f32, level: f32, a: f32, d: f32, s: f32, r: f32) -> FmOp {
    FmOp {
        ratio,
        level,
        env: Adsr::new(a, d, s, r),
    }
}

pub fn fm_presets() -> Vec<(&'static str, FmParams)> {
    let silent = op(1.0, 0.0, 0.001, 0.5, 0.0, 0.2);
    vec![
        (
            "E.Piano",
            FmParams {
                ops: [
                    op(1.0, 0.9, 0.001, 1.8, 0.15, 0.4),
                    op(1.0, 0.45, 0.001, 0.9, 0.1, 0.3),
                    op(1.0, 0.35, 0.001, 0.5, 0.0, 0.3),
                    op(14.0, 0.35, 0.001, 0.15, 0.0, 0.1),
                ],
                algorithm: 4,
                feedback: 0.0,
                vel_sens: 0.7,
                gain: 0.7,
            },
        ),
        (
            "Bell",
            FmParams {
                ops: [
                    op(1.0, 0.8, 0.001, 3.5, 0.0, 2.5),
                    op(3.5, 0.5, 0.001, 2.5, 0.0, 2.0),
                    op(2.0, 0.4, 0.001, 2.0, 0.0, 1.5),
                    op(7.1, 0.3, 0.001, 1.2, 0.0, 1.0),
                ],
                algorithm: 4,
                feedback: 0.0,
                vel_sens: 0.5,
                gain: 0.6,
            },
        ),
        (
            "FM Bass",
            FmParams {
                ops: [
                    op(1.0, 0.9, 0.001, 0.5, 0.7, 0.08),
                    op(1.0, 0.5, 0.001, 0.2, 0.25, 0.08),
                    silent,
                    silent,
                ],
                algorithm: 0,
                feedback: 0.0,
                vel_sens: 0.6,
                gain: 0.8,
            },
        ),
        (
            "Brass",
            FmParams {
                ops: [
                    op(1.0, 0.85, 0.04, 0.3, 0.8, 0.2),
                    op(1.0, 0.55, 0.08, 0.4, 0.6, 0.2),
                    silent,
                    silent,
                ],
                algorithm: 0,
                feedback: 0.0,
                vel_sens: 0.5,
                gain: 0.6,
            },
        ),
        (
            "Organ",
            FmParams {
                ops: [
                    op(0.5, 0.7, 0.005, 0.1, 1.0, 0.08),
                    op(1.0, 0.7, 0.005, 0.1, 1.0, 0.08),
                    op(2.0, 0.5, 0.005, 0.1, 1.0, 0.08),
                    op(4.0, 0.3, 0.005, 0.1, 1.0, 0.08),
                ],
                algorithm: 7,
                feedback: 0.15,
                vel_sens: 0.0,
                gain: 0.6,
            },
        ),
        (
            "Glass",
            FmParams {
                ops: [
                    op(1.0, 0.7, 0.002, 2.5, 0.2, 1.5),
                    op(2.01, 0.5, 0.002, 2.0, 0.1, 1.2),
                    op(3.99, 0.4, 0.002, 1.5, 0.0, 1.0),
                    op(5.0, 0.3, 0.002, 0.8, 0.0, 0.6),
                ],
                algorithm: 5,
                feedback: 0.1,
                vel_sens: 0.5,
                gain: 0.6,
            },
        ),
    ]
}

pub fn pluck_presets() -> Vec<(&'static str, PluckParams)> {
    let d = PluckParams::default();
    vec![
        ("Guitar", d.clone()),
        (
            "Harp",
            PluckParams {
                decay: 5.0,
                brightness: 0.5,
                damping: 0.2,
                ..d.clone()
            },
        ),
        (
            "Muted",
            PluckParams {
                decay: 0.4,
                brightness: 0.45,
                damping: 0.7,
                ..d.clone()
            },
        ),
        (
            "Bright",
            PluckParams {
                decay: 2.0,
                brightness: 1.0,
                damping: 0.08,
                ..d.clone()
            },
        ),
    ]
}

pub fn synth_preset(name: &str) -> Instrument {
    let presets = synth_presets();
    let p = presets
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or(&presets[0]);
    Instrument::Synth(p.1.clone())
}

pub fn fm_preset(name: &str) -> Instrument {
    let presets = fm_presets();
    let p = presets
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or(&presets[0]);
    Instrument::Fm(p.1.clone())
}
