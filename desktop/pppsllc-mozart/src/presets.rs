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

pub fn raw_presets() -> Vec<(&'static str, RawParams)> {
    use RawTable::*;
    let d = RawParams::default();
    let stab = Adsr::new(0.001, 0.41, 0.04, 0.19);
    let pump = [-1.0, -0.93, -0.36, 0.64, 1.0, 1.0, 0.95, 0.83];
    let chop = [1.0, 0.72, -0.9, -1.0, 0.92, -0.87, -0.95, -0.85];
    let bass = RawParams {
        mono: true,
        a: RawOsc {
            voices: 3,
            detune: 0.22,
            width: 0.49,
            ..d.a
        },
        b: RawOsc {
            voices: 1,
            table: Organ,
            semi: 0,
            fine: 0.0,
            level: 0.0,
            ..d.b
        },
        sub: 0.97,
        noise: 0.0,
        cutoff: 640.0,
        resonance: 0.42,
        env_depth: 2.4,
        chorus: 0.0,
        delay: 0.0,
        reverb: 0.045,
        size: 0.28,
        drive: 0.46,
        gain: 0.61,
        amp_env: Adsr::new(0.002, 0.18, 0.93, 0.09),
        ..d.clone()
    };
    let growl = RawParams {
        a: RawOsc {
            table: Vowel,
            morph: 0.45,
            voices: 2,
            detune: 0.11,
            ..bass.a
        },
        b: RawOsc {
            semi: 12,
            morph: 0.02,
            ..bass.b
        },
        fm: 0.34,
        fm_depth: 0.32,
        scan: 0.48,
        sweep: 0.56,
        beats: 0.5,
        cutoff: 1700.0,
        drive: 0.37,
        compression: 0.78,
        env_depth: 0.2,
        ..bass.clone()
    };
    let pad = RawParams {
        amp_env: Adsr::new(0.35, 0.9, 0.86, 1.65),
        filter_env: Adsr::new(0.96, 1.5, 0.65, 0.85),
        punch: 0.0,
        cutoff: 1050.0,
        env_depth: 2.4,
        sweep: 0.3,
        rate: 0.17,
        scan: 0.32,
        drive: 0.05,
        chorus: 0.36,
        reverb: 0.46,
        size: 0.86,
        gain: 0.49,
        ..d.clone()
    };
    let mut patches = vec![
        ("Festival Lead", d.clone()),
        (
            "Razor Stack",
            RawParams {
                a: RawOsc {
                    voices: 16,
                    detune: 0.75,
                    morph: 0.0,
                    ..d.a
                },
                b: RawOsc {
                    table: Razor,
                    voices: 8,
                    level: 0.31,
                    ..d.b
                },
                shape: RawDrive::Hard,
                drive: 0.22,
                compression: 0.7,
                ..d.clone()
            },
        ),
        (
            "Square Riot",
            RawParams {
                a: RawOsc {
                    morph: 1.0,
                    bend: 0.42,
                    voices: 5,
                    ..d.a
                },
                b: RawOsc {
                    semi: 7,
                    level: 0.26,
                    ..d.b
                },
                scan: 0.36,
                beats: 0.5,
                sweep: 0.52,
                cutoff: 2400.0,
                punch: 0.38,
                ..d.clone()
            },
        ),
        (
            "Hardstyle / Siren",
            RawParams {
                a: RawOsc {
                    bend: -0.84,
                    detune: 0.38,
                    ..d.a
                },
                b: RawOsc {
                    table: Classic,
                    semi: 12,
                    voices: 11,
                    level: 0.62,
                    ..d.b
                },
                punch: 0.75,
                fm: 0.09,
                drive: 0.48,
                shape: RawDrive::Hard,
                chorus: 0.08,
                delay: 0.14,
                reverb: 0.31,
                compression: 0.77,
                ..d.clone()
            },
        ),
        (
            "Big Room / Horns",
            RawParams {
                a: RawOsc {
                    table: Pulse,
                    bend: 0.63,
                    voices: 7,
                    ..d.a
                },
                b: RawOsc {
                    table: Classic,
                    semi: -12,
                    level: 0.64,
                    ..d.b
                },
                punch: 0.51,
                filter: FilterMode::LowPass24,
                cutoff: 1250.0,
                env_depth: 3.8,
                resonance: 0.4,
                delay: 0.35,
                amp_env: Adsr::new(0.008, 0.48, 0.45, 0.17),
                ..d.clone()
            },
        ),
        (
            "Future Bass / Lift",
            RawParams {
                beats: 1.0,
                curve: pump,
                pump: 0.88,
                sweep: 0.72,
                cutoff: 2200.0,
                scan: 0.2,
                a: RawOsc {
                    voices: 16,
                    detune: 0.67,
                    ..d.a
                },
                b: RawOsc {
                    table: Classic,
                    level: 0.51,
                    ..d.b
                },
                env_depth: 0.0,
                noise: 0.095,
                ..d.clone()
            },
        ),
        (
            "Trance / Gate",
            RawParams {
                beats: 1.0,
                curve: chop,
                pump: 1.0,
                sweep: 0.67,
                cutoff: 1550.0,
                echo_beats: 0.5,
                delay: 0.33,
                reverb: 0.34,
                ..d.clone()
            },
        ),
        (
            "Reese Bass",
            RawParams {
                a: RawOsc {
                    voices: 2,
                    detune: 0.29,
                    width: 0.44,
                    ..d.a
                },
                b: RawOsc {
                    table: Classic,
                    semi: 0,
                    voices: 3,
                    detune: 0.05,
                    level: 0.48,
                    ..d.b
                },
                cutoff: 380.0,
                rate: 0.28,
                sweep: 0.42,
                filter: FilterMode::LowPass24,
                ..bass.clone()
            },
        ),
        (
            "Crusher Bass",
            RawParams {
                a: RawOsc {
                    table: Razor,
                    morph: 0.37,
                    ..bass.a
                },
                shape: RawDrive::Hard,
                beats: 0.5,
                sweep: 0.85,
                scan: 0.37,
                drive: 0.69,
                ..bass.clone()
            },
        ),
        ("Dubstep / Maw", growl.clone()),
        (
            "Riddim / Clank",
            RawParams {
                a: RawOsc {
                    table: Glass,
                    voices: 1,
                    morph: 0.18,
                    ..bass.a
                },
                b: RawOsc { semi: 19, ..bass.b },
                curve: chop,
                beats: 1.0,
                pump: 0.65,
                shape: RawDrive::Fold,
                drive: 0.27,
                echo_beats: 0.25,
                delay: 0.15,
                ..growl.clone()
            },
        ),
        (
            "Electro / Voltage",
            RawParams {
                a: RawOsc {
                    table: Pulse,
                    voices: 1,
                    bend: 0.65,
                    ..bass.a
                },
                b: RawOsc { semi: 24, ..bass.b },
                shape: RawDrive::Sine,
                fm: 0.24,
                fm_depth: 0.19,
                env_depth: 3.9,
                cutoff: 370.0,
                beats: 1.0,
                ..bass.clone()
            },
        ),
        (
            "Neuro / Tear",
            RawParams {
                a: RawOsc {
                    table: Razor,
                    ..growl.a
                },
                b: RawOsc { semi: 7, ..growl.b },
                beats: 1.5,
                curve: [-0.9, 0.8, 0.32, -0.5, 1.0, 0.3, -0.75, -0.35],
                filter: FilterMode::BandPass,
                resonance: 0.68,
                shape: RawDrive::Sine,
                ..growl
            },
        ),
        (
            "Acid / Circuit",
            RawParams {
                a: RawOsc { voices: 1, ..d.a },
                filter: FilterMode::LowPass24,
                resonance: 0.91,
                cutoff: 240.0,
                env_depth: 5.2,
                filter_env: stab,
                delay: 0.23,
                sub: 0.34,
                ..bass
            },
        ),
        (
            "Spark Pluck",
            RawParams {
                a: RawOsc {
                    table: Glass,
                    voices: 5,
                    ..d.a
                },
                amp_env: stab,
                filter_env: stab,
                cutoff: 790.0,
                env_depth: 4.3,
                delay: 0.44,
                feedback: 0.51,
                reverb: 0.34,
                ..d.clone()
            },
        ),
        (
            "Storm Pad",
            RawParams {
                noise: 0.27,
                source: RawNoise::Pink,
                color: 0.45,
                ..pad.clone()
            },
        ),
        (
            "Choir / Eclipse",
            RawParams {
                a: RawOsc {
                    table: Vowel,
                    morph: 0.36,
                    detune: 0.23,
                    ..d.a
                },
                b: RawOsc {
                    table: Organ,
                    semi: 7,
                    level: 0.28,
                    ..d.b
                },
                beats: 8.0,
                ..pad
            },
        ),
    ];
    let sustained = d.amp_env;
    let swell = Adsr::new(1.2, 0.3, 1.0, 0.5);
    let hit = Adsr::new(0.001, 0.45, 0.0, 0.24);
    let tick = Adsr::new(0.001, 0.09, 0.0, 0.06);
    for (name, cutoff, color, sweep, rate, drive, amp_env) in [
        ("Noise / Air", 9500.0, 1.0, 0.0, 1.0, 0.0, sustained),
        ("Noise / Steam", 3200.0, 0.95, 0.2, 0.4, 0.25, sustained),
        ("Noise / Static", 1800.0, 0.5, 0.0, 1.0, 0.9, sustained),
        ("Noise / Rumble", 90.0, 0.0, 0.3, 0.2, 0.7, sustained),
        ("Noise / Wind", 540.0, 0.0, 0.65, 0.19, 0.14, sustained),
        ("Noise / Rotor", 330.0, 0.0, 1.0, 12.0, 0.6, sustained),
        ("Noise / Wobble", 720.0, 0.03, 1.0, 4.0, 0.42, sustained),
        ("Noise / Lift", 1100.0, 0.0, 1.0, 0.125, 0.12, swell),
        ("Noise / Jet", 2500.0, 0.8, -0.95, 0.16, 0.7, swell),
        ("Noise / Undertow", 420.0, 0.0, -0.85, 0.25, 0.5, swell),
        ("Noise / Downfall", 5200.0, 0.0, -1.0, 0.55, 0.2, hit),
        ("Noise / Blast", 900.0, 0.18, -0.95, 1.0, 1.0, hit),
        ("Noise / Crash", 7200.0, 1.0, 0.5, 1.3, 0.15, hit),
        ("Noise / Snap", 1500.0, 0.12, -0.8, 3.0, 0.7, tick),
        ("Noise / Tss", 11000.0, 1.0, 0.0, 1.0, 0.1, tick),
        ("Noise / Thump", 220.0, 0.0, -1.0, 3.0, 1.0, tick),
    ] {
        patches.push((
            name,
            RawParams {
                noise: 1.0,
                cutoff,
                color,
                sweep,
                rate,
                drive,
                amp_env,
                env_depth: 0.0,
                resonance: 0.48,
                delay: 0.0,
                chorus: 0.0,
                reverb: 0.12,
                ..d.clone()
            },
        ));
    }
    for (name, source, cutoff, color, sweep, beats, amp_env) in [
        (
            "Noise / Vinyl",
            RawNoise::Dust,
            2100.0,
            0.36,
            0.13,
            4.0,
            sustained,
        ),
        (
            "Noise / Geiger",
            RawNoise::Dust,
            7300.0,
            0.95,
            0.72,
            0.5,
            sustained,
        ),
        (
            "Noise / Modem",
            RawNoise::Digital,
            1800.0,
            0.26,
            0.81,
            0.5,
            sustained,
        ),
        (
            "Noise / Bit Crush",
            RawNoise::Digital,
            720.0,
            0.08,
            -0.47,
            1.0,
            hit,
        ),
        (
            "Noise / Anvil",
            RawNoise::Metal,
            1500.0,
            0.45,
            -0.2,
            1.0,
            hit,
        ),
        (
            "Noise / Shaker",
            RawNoise::Metal,
            6500.0,
            0.94,
            0.2,
            0.5,
            tick,
        ),
        (
            "Noise / Ocean",
            RawNoise::Pink,
            950.0,
            0.2,
            0.74,
            8.0,
            swell,
        ),
        (
            "Noise / Thunder",
            RawNoise::Pink,
            180.0,
            0.0,
            -0.66,
            2.0,
            Adsr::new(0.002, 2.4, 0.0, 0.6),
        ),
    ] {
        patches.push((
            name,
            RawParams {
                source,
                noise: 1.0,
                cutoff,
                color,
                sweep,
                beats,
                amp_env,
                env_depth: 0.0,
                drive: 0.21,
                resonance: 0.58,
                delay: 0.17,
                chorus: 0.09,
                reverb: 0.26,
                ..d.clone()
            },
        ));
    }
    patches
}
