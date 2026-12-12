//! Voices of the built-in instruments. A voice is one sounding note.
//!
//! Voices read their parameters from the project on every block, so turning a knob
//! changes notes that are already playing.

use super::dsp::*;
use super::raw::RawVoice;
use crate::project::*;

pub const MAX_UNISON: usize = 7;
/// Size of the Karplus-Strong delay line (a power of two).
pub const KS_BUF: usize = 8192;
/// Voices render in chunks of at most this many samples; modulation updates once per chunk.
const CHUNK: usize = 64;
/// Fade time when a voice is cut by a new note.
const CHOKE_SECONDS: f32 = 0.004;
/// Modulation depth of a modulator at full level, in cycles (about 8 radians).
const FM_DEPTH: f32 = 1.3;

pub struct Voice {
    pub active: bool,
    pub ch_idx: usize,
    pub ch_id: Id,
    pub key: u8,
    /// Played from the GUI (keyboard, piano roll preview) instead of the sequencer.
    pub live: bool,
    pub released: bool,
    pub age: u64,
    /// Samples until note off, for sequenced notes.
    gate: Option<u32>,
    fade: f32,
    fade_step: f32,
    kind: VoiceKind,
    ks: Box<[f32]>,
}

enum VoiceKind {
    None,
    Synth(SynthVoice),
    Raw(RawVoice),
    Fm(FmVoice),
    Pluck(PluckVoice),
    Kick(KickVoice),
    Snare(SnareVoice),
    Hat(HatVoice),
    Clap(ClapVoice),
    Sampler(SamplerVoice),
}

pub struct NoteStart {
    pub ch_idx: usize,
    pub ch_id: Id,
    pub key: u8,
    pub vel: f32,
    pub gate: Option<u32>,
    pub live: bool,
    pub age: u64,
    pub seed: u32,
}

impl Voice {
    pub fn new() -> Self {
        Voice {
            active: false,
            ch_idx: 0,
            ch_id: 0,
            key: 0,
            live: false,
            released: false,
            age: 0,
            gate: None,
            fade: 1.0,
            fade_step: 0.0,
            kind: VoiceKind::None,
            ks: vec![0.0; KS_BUF].into_boxed_slice(),
        }
    }

    pub fn start(&mut self, inst: &Instrument, n: NoteStart, sr: f32) {
        self.active = true;
        self.ch_idx = n.ch_idx;
        self.ch_id = n.ch_id;
        self.key = n.key;
        self.live = n.live;
        self.released = false;
        self.age = n.age;
        self.gate = n.gate;
        self.fade = 1.0;
        self.fade_step = 0.0;
        let vel = n.vel.clamp(0.0, 1.0);
        let key = n.key;
        self.kind = match inst {
            Instrument::Synth(p) => VoiceKind::Synth(SynthVoice::new(p, key, vel, sr, n.seed)),
            Instrument::Raw(p) => VoiceKind::Raw(RawVoice::new(p, key, vel, sr, n.seed)),
            Instrument::Fm(p) => VoiceKind::Fm(FmVoice::new(p, key, vel, sr)),
            Instrument::Pluck(p) => {
                VoiceKind::Pluck(PluckVoice::new(p, key, vel, sr, &mut self.ks, n.seed))
            }
            Instrument::Kick(_) => VoiceKind::Kick(KickVoice::new(key, vel, n.seed)),
            Instrument::Snare(_) => VoiceKind::Snare(SnareVoice::new(key, vel, n.seed)),
            Instrument::HiHat(_) => VoiceKind::Hat(HatVoice::new(key, vel, n.seed)),
            Instrument::Clap(_) => VoiceKind::Clap(ClapVoice::new(key, vel, n.seed)),
            Instrument::Sampler(p) => VoiceKind::Sampler(SamplerVoice::new(p, key, vel, sr)),
        };
    }

    /// Mono synth: move this voice to a new note without restarting its envelopes.
    pub fn legato(&mut self, key: u8, vel: f32, gate: Option<u32>, live: bool) {
        self.key = key;
        self.gate = gate;
        self.live = live;
        self.released = false;
        if let VoiceKind::Synth(v) = &mut self.kind {
            v.target = key as f32;
            v.vel = vel;
        } else if let VoiceKind::Raw(v) = &mut self.kind {
            v.legato(key, vel);
        }
    }

    /// Note off.
    pub fn release(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        self.gate = None;
        match &mut self.kind {
            VoiceKind::Synth(v) => {
                v.amp.release();
                v.fenv.release();
            }
            VoiceKind::Raw(v) => v.release(),
            VoiceKind::Fm(v) => v.env.iter_mut().for_each(Env::release),
            VoiceKind::Pluck(v) => v.released = true,
            VoiceKind::Sampler(v) if !v.one_shot => {
                v.env.release();
            }
            // Drums ring out.
            _ => {}
        }
    }

    /// Note off that also stops one-shot samples (used when the transport stops).
    pub fn force_release(&mut self) {
        self.release();
        if let VoiceKind::Sampler(v) = &mut self.kind {
            v.env.release();
        }
    }

    /// Quick fade out, used when a new note cuts this one.
    pub fn choke(&mut self, sr: f32) {
        if self.fade_step == 0.0 {
            self.fade_step = 1.0 / (CHOKE_SECONDS * sr);
        }
    }

    /// Adds this voice's output to `out_l`/`out_r`.
    pub fn render(
        &mut self,
        inst: &Instrument,
        sr: f32,
        bpm: f32,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let n = out_l.len().min(out_r.len());
        let mut tl = [0.0f32; CHUNK];
        let mut tr = [0.0f32; CHUNK];
        let mut pos = 0;
        while pos < n && self.active {
            let mut len = (n - pos).min(CHUNK);
            if let Some(g) = self.gate {
                if g == 0 {
                    self.release();
                } else {
                    len = len.min(g as usize);
                }
            }
            let l = &mut tl[..len];
            let r = &mut tr[..len];
            let alive = match (&mut self.kind, inst) {
                (VoiceKind::Synth(v), Instrument::Synth(p)) => v.render(p, sr, l, r),
                (VoiceKind::Raw(v), Instrument::Raw(p)) => v.render(p, sr, bpm, l, r),
                (VoiceKind::Fm(v), Instrument::Fm(p)) => v.render(p, sr, l, r),
                (VoiceKind::Pluck(v), Instrument::Pluck(p)) => v.render(p, sr, &mut self.ks, l, r),
                (VoiceKind::Kick(v), Instrument::Kick(p)) => v.render(p, sr, l, r),
                (VoiceKind::Snare(v), Instrument::Snare(p)) => v.render(p, sr, l, r),
                (VoiceKind::Hat(v), Instrument::HiHat(p)) => v.render(p, sr, l, r),
                (VoiceKind::Clap(v), Instrument::Clap(p)) => v.render(p, sr, l, r),
                (VoiceKind::Sampler(v), Instrument::Sampler(p)) => v.render(p, sr, l, r),
                // The channel's instrument was changed: stop.
                _ => false,
            };
            if let Some(g) = &mut self.gate {
                *g -= len as u32;
            }
            let mut faded_out = false;
            if self.fade_step > 0.0 {
                for i in 0..len {
                    self.fade = (self.fade - self.fade_step).max(0.0);
                    out_l[pos + i] += l[i] * self.fade;
                    out_r[pos + i] += r[i] * self.fade;
                }
                faded_out = self.fade <= 0.0;
            } else {
                for i in 0..len {
                    out_l[pos + i] += l[i];
                    out_r[pos + i] += r[i];
                }
            }
            pos += len;
            if !alive || faded_out {
                self.active = false;
            }
        }
    }
}

fn key_ratio(key: u8) -> f32 {
    ((key as f32 - DEFAULT_KEY as f32) / 12.0).exp2()
}

// ---------------------------------------------------------------------------------------------

struct SynthVoice {
    phase: [[f32; MAX_UNISON]; 3],
    amp: Env,
    fenv: Env,
    filt: [Svf; 4],
    lfo_phase: f32,
    rng: Rng,
    key: f32,
    target: f32,
    vel: f32,
}

impl SynthVoice {
    fn new(p: &SynthParams, key: u8, vel: f32, sr: f32, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let mut phase = [[0.0; MAX_UNISON]; 3];
        if p.unison > 1 {
            for osc in phase.iter_mut() {
                for ph in osc.iter_mut() {
                    *ph = rng.unit();
                }
            }
        }
        let mut amp = Env::new();
        amp.set(&p.amp_env, sr);
        amp.trigger();
        let mut fenv = Env::new();
        fenv.set(&p.filter_env, sr);
        fenv.trigger();
        SynthVoice {
            phase,
            amp,
            fenv,
            filt: [Svf::default(); 4],
            lfo_phase: 0.0,
            rng,
            key: key as f32,
            target: key as f32,
            vel,
        }
    }

    fn render(&mut self, p: &SynthParams, sr: f32, out_l: &mut [f32], out_r: &mut [f32]) -> bool {
        let n = out_l.len();
        self.amp.set(&p.amp_env, sr);
        self.fenv.set(&p.filter_env, sr);

        if p.mono && p.glide > 0.0 {
            let k = 1.0 - (-(n as f32) / (p.glide * 0.25 * sr)).exp();
            self.key += (self.target - self.key) * k;
        } else {
            self.key = self.target;
        }

        self.lfo_phase = wrap01(self.lfo_phase + p.lfo_rate * n as f32 / sr);
        let lfo = sin_cycles(self.lfo_phase);
        let pitch = self.key + lfo * p.lfo_pitch;

        let uni = (p.unison as usize).clamp(1, MAX_UNISON);
        let mut inc = [[0.0f32; MAX_UNISON]; 3];
        let mut gain_l = [0.0f32; MAX_UNISON];
        let mut gain_r = [0.0f32; MAX_UNISON];
        for u in 0..uni {
            // -1..=1 across the unison voices
            let x = if uni > 1 {
                u as f32 / (uni - 1) as f32 * 2.0 - 1.0
            } else {
                0.0
            };
            let pan = x * p.spread.clamp(0.0, 1.0);
            gain_l[u] = (1.0 - pan).sqrt();
            gain_r[u] = (1.0 + pan).sqrt();
            for (o, osc) in p.osc.iter().enumerate() {
                let detune = x * p.detune * 0.5 / 100.0;
                let hz = midi_to_hz(pitch + osc.semi as f32 + osc.fine / 100.0 + detune);
                inc[o][u] = (hz / sr).min(0.45);
            }
        }
        let norm = p.gain / (uni as f32).sqrt() * self.vel;

        let octaves = self.fenv.level * p.env_amount * 6.0
            + lfo * p.lfo_cutoff
            + p.key_track * (self.key - DEFAULT_KEY as f32) / 12.0;
        let cutoff = p.cutoff * octaves.clamp(-10.0, 10.0).exp2();
        let (first_res, second_res) = match p.filter {
            FilterMode::LowPass24 => (0.0, p.resonance),
            _ => (p.resonance, p.resonance),
        };
        self.filt[0].set(cutoff, first_res, sr);
        self.filt[1].set(cutoff, first_res, sr);
        self.filt[2].set(cutoff, second_res, sr);
        self.filt[3].set(cutoff, second_res, sr);

        let levels = [p.osc[0].level, p.osc[1].level, p.osc[2].level];
        let waves = [p.osc[0].wave, p.osc[1].wave, p.osc[2].wave];
        for i in 0..n {
            let mut l = 0.0;
            let mut r = 0.0;
            for o in 0..3 {
                let level = levels[o];
                if level <= 0.0 {
                    continue;
                }
                for u in 0..uni {
                    let ph = self.phase[o][u];
                    let s = oscillator(waves[o], ph, inc[o][u], &mut self.rng) * level;
                    let mut next = ph + inc[o][u];
                    if next >= 1.0 {
                        next -= 1.0;
                    }
                    self.phase[o][u] = next;
                    l += s * gain_l[u];
                    r += s * gain_r[u];
                }
            }
            l *= norm;
            r *= norm;
            let (l, r) = match p.filter {
                FilterMode::Off => (l, r),
                FilterMode::LowPass12 => (self.filt[0].process(l).low, self.filt[1].process(r).low),
                FilterMode::LowPass24 => {
                    let a = self.filt[0].process(l).low;
                    let b = self.filt[1].process(r).low;
                    (self.filt[2].process(a).low, self.filt[3].process(b).low)
                }
                FilterMode::HighPass => {
                    (self.filt[0].process(l).high, self.filt[1].process(r).high)
                }
                FilterMode::BandPass => {
                    (self.filt[0].process(l).band, self.filt[1].process(r).band)
                }
            };
            let a = self.amp.next();
            self.fenv.next();
            out_l[i] = l * a;
            out_r[i] = r * a;
        }
        !self.amp.is_idle()
    }
}

// ---------------------------------------------------------------------------------------------

struct FmVoice {
    phase: [f32; 4],
    env: [Env; 4],
    feedback: [f32; 2],
    key: f32,
    vel: f32,
}

impl FmVoice {
    fn new(p: &FmParams, key: u8, vel: f32, sr: f32) -> Self {
        let mut env = [Env::new(); 4];
        for (e, op) in env.iter_mut().zip(&p.ops) {
            e.set(&op.env, sr);
            e.trigger();
        }
        FmVoice {
            phase: [0.0; 4],
            env,
            feedback: [0.0; 2],
            key: key as f32,
            vel,
        }
    }

    fn render(&mut self, p: &FmParams, sr: f32, out_l: &mut [f32], out_r: &mut [f32]) -> bool {
        let alg = &FM_ALGORITHMS[p.algorithm.min(FM_ALGORITHMS.len() - 1)];
        let hz = midi_to_hz(self.key);
        let carriers = alg.carriers.count_ones().max(1) as f32;
        let vel_mod = 1.0 - p.vel_sens + p.vel_sens * self.vel;
        let mut inc = [0.0f32; 4];
        let mut depth = [0.0f32; 4];
        for o in 0..4 {
            let op = &p.ops[o];
            self.env[o].set(&op.env, sr);
            inc[o] = (hz * op.ratio.max(0.0) / sr).min(0.49);
            depth[o] = if alg.carriers & (1 << o) != 0 {
                op.level / carriers
            } else {
                op.level * op.level * FM_DEPTH * vel_mod
            };
        }
        let fb_amount = p.feedback.clamp(0.0, 1.0) * 0.3;
        let out_gain = p.gain * self.vel;
        for i in 0..out_l.len() {
            let mut out = [0.0f32; 4];
            for o in (0..4).rev() {
                let mask = alg.mods[o];
                let mut pm = 0.0;
                for (src, &value) in out.iter().enumerate().skip(o + 1) {
                    if mask & (1 << src) != 0 {
                        pm += value;
                    }
                }
                if o == 3 {
                    pm += (self.feedback[0] + self.feedback[1]) * 0.5 * fb_amount;
                }
                let e = self.env[o].next();
                let raw = sin_cycles(self.phase[o] + pm) * e;
                if o == 3 {
                    self.feedback[1] = self.feedback[0];
                    self.feedback[0] = raw;
                }
                out[o] = raw * depth[o];
                let mut next = self.phase[o] + inc[o];
                if next >= 1.0 {
                    next -= 1.0;
                }
                self.phase[o] = next;
            }
            let mut s = 0.0;
            for (o, &value) in out.iter().enumerate() {
                if alg.carriers & (1 << o) != 0 {
                    s += value;
                }
            }
            s *= out_gain;
            out_l[i] = s;
            out_r[i] = s;
        }
        (0..4).any(|o| alg.carriers & (1 << o) != 0 && !self.env[o].is_idle())
    }
}

// ---------------------------------------------------------------------------------------------

struct PluckVoice {
    hz: f32,
    write: usize,
    lowpass: f32,
    released: bool,
    age: usize,
    dc: DcBlock,
}

impl PluckVoice {
    fn new(p: &PluckParams, key: u8, vel: f32, sr: f32, buf: &mut [f32], seed: u32) -> Self {
        let hz = midi_to_hz(key as f32);
        let delay = (sr / hz).clamp(2.0, (KS_BUF - 4) as f32);
        let n = (delay.ceil() as usize + 2).min(KS_BUF);
        let mut rng = Rng::new(seed);
        // The pick: a burst of noise, darker for low brightness.
        let coef = 0.05 + 0.95 * p.brightness.clamp(0.0, 1.0);
        let mut lp = 0.0;
        let mut mean = 0.0;
        for x in buf[..n].iter_mut() {
            lp += (rng.bipolar() - lp) * coef;
            *x = lp;
            mean += lp;
        }
        mean /= n as f32;
        let scale = vel / (0.3 + 0.7 * coef);
        for x in buf[..n].iter_mut() {
            *x = (*x - mean) * scale;
        }
        PluckVoice {
            hz,
            write: n % KS_BUF,
            lowpass: 0.0,
            released: false,
            age: 0,
            dc: DcBlock::default(),
        }
    }

    fn render(
        &mut self,
        p: &PluckParams,
        sr: f32,
        buf: &mut [f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> bool {
        let mask = KS_BUF - 1;
        let damp = p.damping.clamp(0.0, 0.95);
        // The loop lowpass delays by about damp / (1 - damp) samples; compensate to stay in tune.
        let delay = (sr / self.hz - damp / (1.0 - damp)).clamp(2.0, (KS_BUF - 4) as f32);
        let t60 = if self.released {
            p.release.min(p.decay)
        } else {
            p.decay
        }
        .max(0.02);
        let feedback = 10f32.powf(-3.0 / (t60 * self.hz));
        let mut peak = 0.0f32;
        for i in 0..out_l.len() {
            let mut rp = self.write as f32 - delay;
            if rp < 0.0 {
                rp += KS_BUF as f32;
            }
            let i0 = rp as usize;
            let frac = rp - i0 as f32;
            let a = buf[i0 & mask];
            let b = buf[(i0 + 1) & mask];
            let y = a + (b - a) * frac;
            self.lowpass = y * (1.0 - damp) + self.lowpass * damp;
            buf[self.write] = self.lowpass * feedback;
            self.write = (self.write + 1) & mask;
            let o = self.dc.process(y) * p.gain;
            out_l[i] = o;
            out_r[i] = o;
            peak = peak.max(o.abs());
        }
        self.age += out_l.len();
        !(self.age as f32 > delay * 4.0 && peak < 1e-4)
    }
}

// ---------------------------------------------------------------------------------------------

struct KickVoice {
    phase: f32,
    amp: f32,
    pitch_env: f32,
    click_env: f32,
    vel: f32,
    ratio: f32,
    rng: Rng,
}

impl KickVoice {
    fn new(key: u8, vel: f32, seed: u32) -> Self {
        KickVoice {
            phase: 0.0,
            amp: 1.0,
            pitch_env: 1.0,
            click_env: 1.0,
            vel,
            ratio: key_ratio(key),
            rng: Rng::new(seed),
        }
    }

    fn render(&mut self, p: &KickParams, sr: f32, out_l: &mut [f32], out_r: &mut [f32]) -> bool {
        let amp_coef = exp_coef(p.decay, sr);
        let pitch_coef = (-1.0 / (p.sweep.max(0.001) * sr)).exp();
        let click_coef = (-1.0 / (0.0015 * sr)).exp();
        let drive = 1.0 + p.drive * 6.0;
        let gain = p.gain * self.vel;
        for i in 0..out_l.len() {
            let f = (p.pitch_end + (p.pitch_start - p.pitch_end) * self.pitch_env) * self.ratio;
            self.phase = wrap01(self.phase + f / sr);
            let body = sin_cycles(self.phase) * self.amp;
            let click = self.rng.bipolar() * self.click_env * p.click * 0.5;
            let y = soft_clip((body + click) * drive) * gain;
            out_l[i] = y;
            out_r[i] = y;
            self.amp *= amp_coef;
            self.pitch_env *= pitch_coef;
            self.click_env *= click_coef;
        }
        self.amp > 1e-4
    }
}

struct SnareVoice {
    phase: [f32; 2],
    tone_amp: f32,
    noise_amp: f32,
    pitch_env: f32,
    vel: f32,
    ratio: f32,
    rng: Rng,
    filter: Svf,
}

impl SnareVoice {
    fn new(key: u8, vel: f32, seed: u32) -> Self {
        SnareVoice {
            phase: [0.0; 2],
            tone_amp: 1.0,
            noise_amp: 1.0,
            pitch_env: 1.0,
            vel,
            ratio: key_ratio(key),
            rng: Rng::new(seed),
            filter: Svf::default(),
        }
    }

    fn render(&mut self, p: &SnareParams, sr: f32, out_l: &mut [f32], out_r: &mut [f32]) -> bool {
        let tone_coef = exp_coef(p.tone_decay, sr);
        let noise_coef = exp_coef(p.noise_decay, sr);
        let pitch_coef = (-1.0 / (0.012 * sr)).exp();
        self.filter.set(p.noise_color * self.ratio, 0.1, sr);
        let snappy = p.snappy.clamp(0.0, 1.0);
        let gain = p.gain * self.vel;
        for i in 0..out_l.len() {
            let f = p.tone * self.ratio * (1.0 + 0.5 * self.pitch_env);
            self.phase[0] = wrap01(self.phase[0] + f / sr);
            self.phase[1] = wrap01(self.phase[1] + f * 1.62 / sr);
            let tone = (sin_cycles(self.phase[0]) + 0.45 * sin_cycles(self.phase[1]))
                * self.tone_amp
                * (1.0 - 0.5 * snappy);
            let noise =
                self.filter.process(self.rng.bipolar()).high * self.noise_amp * snappy * 1.3;
            let y = soft_clip(tone + noise) * gain;
            out_l[i] = y;
            out_r[i] = y;
            self.tone_amp *= tone_coef;
            self.noise_amp *= noise_coef;
            self.pitch_env *= pitch_coef;
        }
        self.tone_amp > 1e-4 || self.noise_amp > 1e-4
    }
}

/// The six square wave oscillators of the TR-808 cymbal and hi-hat circuit, in Hz.
const HAT_FREQS: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];

struct HatVoice {
    phase: [f32; 6],
    amp: f32,
    vel: f32,
    ratio: f32,
    rng: Rng,
    hp: [Svf; 2],
}

impl HatVoice {
    fn new(key: u8, vel: f32, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let mut phase = [0.0; 6];
        for ph in &mut phase {
            *ph = rng.unit();
        }
        HatVoice {
            phase,
            amp: 1.0,
            vel,
            ratio: key_ratio(key),
            rng,
            hp: [Svf::default(); 2],
        }
    }

    fn render(&mut self, p: &HatParams, sr: f32, out_l: &mut [f32], out_r: &mut [f32]) -> bool {
        let coef = exp_coef(p.decay, sr);
        let cutoff = p.tone * self.ratio;
        self.hp[0].set(cutoff, 0.3, sr);
        self.hp[1].set(cutoff, 0.0, sr);
        let metal = p.metal.clamp(0.0, 1.0);
        let gain = p.gain * self.vel * 1.6;
        let mut inc = [0.0f32; 6];
        for (i, f) in HAT_FREQS.iter().enumerate() {
            inc[i] = f * self.ratio / sr;
        }
        for i in 0..out_l.len() {
            let mut squares = 0.0;
            for (ph, d) in self.phase.iter_mut().zip(&inc) {
                *ph = wrap01(*ph + d);
                squares += if *ph < 0.5 { 1.0 } else { -1.0 };
            }
            let x = squares * (metal / 3.0) + self.rng.bipolar() * (1.0 - metal);
            let first = self.hp[0].process(x).high;
            let y = self.hp[1].process(first).high;
            let s = y * self.amp * gain;
            out_l[i] = s;
            out_r[i] = s;
            self.amp *= coef;
        }
        self.amp > 1e-4
    }
}

struct ClapVoice {
    t: u32,
    tail: f32,
    vel: f32,
    ratio: f32,
    rng: Rng,
    bp: Svf,
}

impl ClapVoice {
    fn new(key: u8, vel: f32, seed: u32) -> Self {
        ClapVoice {
            t: 0,
            tail: 1.0,
            vel,
            ratio: key_ratio(key),
            rng: Rng::new(seed),
            bp: Svf::default(),
        }
    }

    fn render(&mut self, p: &ClapParams, sr: f32, out_l: &mut [f32], out_r: &mut [f32]) -> bool {
        let spread = (p.spread.clamp(0.002, 0.05) * sr) as u32;
        let tail_start = 3 * spread;
        let tail_coef = exp_coef(p.decay, sr);
        let burst = 1.0 / (0.0035 * sr);
        self.bp.set(p.tone * self.ratio, 0.45, sr);
        let gain = p.gain * self.vel;
        for i in 0..out_l.len() {
            let mut env = 0.0f32;
            if self.t < tail_start {
                for k in 0..3 {
                    let s = k * spread;
                    if self.t >= s {
                        env = env.max((-((self.t - s) as f32) * burst).exp());
                    }
                }
            } else {
                env = self.tail;
                self.tail *= tail_coef;
            }
            let x = self.bp.process(self.rng.bipolar()).band * env * 2.5;
            let y = soft_clip(x) * gain;
            out_l[i] = y;
            out_r[i] = y;
            self.t += 1;
        }
        self.t < tail_start || self.tail > 1e-4
    }
}

// ---------------------------------------------------------------------------------------------

struct SamplerVoice {
    pos: f64,
    step: f64,
    env: Env,
    vel: f32,
    len: usize,
    one_shot: bool,
}

/// 4 point Hermite interpolation.
#[inline]
fn hermite(data: &[f32], i: usize, t: f32) -> f32 {
    let last = data.len() - 1;
    let xm1 = data[i.saturating_sub(1)];
    let x0 = data[i.min(last)];
    let x1 = data[(i + 1).min(last)];
    let x2 = data[(i + 2).min(last)];
    let c = (x1 - xm1) * 0.5;
    let v = x0 - x1;
    let w = c + v;
    let a = w + v + (x2 - x0) * 0.5;
    let b = w + a;
    ((a * t - b) * t + c) * t + x0
}

impl SamplerVoice {
    fn new(p: &SamplerParams, key: u8, vel: f32, sr: f32) -> Self {
        let mut env = Env::new();
        env.set(&p.env, sr);
        env.trigger();
        let (len, rate) = match &p.sample {
            Some(s) => (s.0.len(), s.0.sample_rate),
            None => (0, 44_100),
        };
        let semis = key as f32 - p.root_key as f32 + p.fine / 100.0;
        let step = (semis / 12.0).exp2() as f64 * rate as f64 / sr as f64;
        let start = (p.start.clamp(0.0, 0.99) * len as f32) as f64;
        let (pos, step) = if p.reverse {
            (len as f64 - 1.0 - start, -step)
        } else {
            (start, step)
        };
        SamplerVoice {
            pos,
            step,
            env,
            vel,
            len,
            one_shot: p.one_shot,
        }
    }

    fn render(&mut self, p: &SamplerParams, sr: f32, out_l: &mut [f32], out_r: &mut [f32]) -> bool {
        let Some(sample) = &p.sample else {
            return false;
        };
        let s = &*sample.0;
        if s.len() != self.len || self.len < 2 {
            return false;
        }
        self.env.set(&p.env, sr);
        let gain = p.gain * self.vel;
        let end = (self.len - 1) as f64;
        for i in 0..out_l.len() {
            if self.pos < 0.0 || self.pos >= end {
                out_l[i..].fill(0.0);
                out_r[i..].fill(0.0);
                return false;
            }
            let i0 = self.pos as usize;
            let t = (self.pos - i0 as f64) as f32;
            let e = self.env.next() * gain;
            out_l[i] = hermite(&s.left, i0, t) * e;
            out_r[i] = hermite(&s.right, i0, t) * e;
            self.pos += self.step;
        }
        !self.env.is_idle()
    }
}
