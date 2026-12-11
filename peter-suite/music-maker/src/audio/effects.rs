//! The effects of one mixer track. All buffers are allocated up front, so processing
//! never allocates on the audio thread.

use super::dsp::*;
use crate::project::{FilterMode, FxChain, gain_to_db};

pub struct TrackFx {
    sr: f32,
    eq: [[Biquad; 3]; 2],
    eq_settings: Option<[f32; 4]>,
    filter: [Svf; 4],
    comp_env: f32,
    chorus: Chorus,
    delay: Delay,
    reverb: Reverb,
    limiter_gain: f32,
}

impl TrackFx {
    pub fn new(sr: f32) -> Self {
        TrackFx {
            sr,
            eq: [[Biquad::default(); 3]; 2],
            eq_settings: None,
            filter: [Svf::default(); 4],
            comp_env: 0.0,
            chorus: Chorus::new(sr),
            delay: Delay::new(sr),
            reverb: Reverb::new(sr),
            limiter_gain: 1.0,
        }
    }

    pub fn process(&mut self, fx: &FxChain, l: &mut [f32], r: &mut [f32], bpm: f32) {
        let sr = self.sr;
        let n = l.len().min(r.len());
        let (l, r) = (&mut l[..n], &mut r[..n]);

        if fx.drive.enabled {
            let drive = db_to_gain(fx.drive.drive_db);
            let out = db_to_gain(fx.drive.output_db);
            let mix = fx.drive.mix.clamp(0.0, 1.0);
            for x in l.iter_mut().chain(r.iter_mut()) {
                let wet = soft_clip(*x * drive) * out;
                *x += (wet - *x) * mix;
            }
        }

        if fx.eq.enabled {
            let settings = [fx.eq.low_db, fx.eq.mid_db, fx.eq.mid_freq, fx.eq.high_db];
            if self.eq_settings != Some(settings) {
                for ch in &mut self.eq {
                    ch[0].set(BiquadKind::LowShelf, 120.0, 0.707, fx.eq.low_db, sr);
                    ch[1].set(BiquadKind::Peak, fx.eq.mid_freq, 0.9, fx.eq.mid_db, sr);
                    ch[2].set(BiquadKind::HighShelf, 8000.0, 0.707, fx.eq.high_db, sr);
                }
                self.eq_settings = Some(settings);
            }
            let [el, er] = &mut self.eq;
            for i in 0..n {
                let a = el[0].process(l[i]);
                let a = el[1].process(a);
                l[i] = el[2].process(a);
                let b = er[0].process(r[i]);
                let b = er[1].process(b);
                r[i] = er[2].process(b);
            }
        }

        if fx.filter.enabled && fx.filter.mode != FilterMode::Off {
            let (first_res, res) = match fx.filter.mode {
                FilterMode::LowPass24 => (0.0, fx.filter.resonance),
                _ => (fx.filter.resonance, fx.filter.resonance),
            };
            self.filter[0].set(fx.filter.cutoff, first_res, sr);
            self.filter[1].set(fx.filter.cutoff, first_res, sr);
            self.filter[2].set(fx.filter.cutoff, res, sr);
            self.filter[3].set(fx.filter.cutoff, res, sr);
            let [f0, f1, f2, f3] = &mut self.filter;
            for i in 0..n {
                let (a, b) = (f0.process(l[i]), f1.process(r[i]));
                (l[i], r[i]) = match fx.filter.mode {
                    FilterMode::LowPass24 => (f2.process(a.low).low, f3.process(b.low).low),
                    FilterMode::HighPass => (a.high, b.high),
                    FilterMode::BandPass => (a.band, b.band),
                    _ => (a.low, b.low),
                };
            }
        }

        if fx.comp.enabled {
            let c = &fx.comp;
            let attack = (-1.0 / (c.attack_ms.max(0.05) * 0.001 * sr)).exp();
            let release = (-1.0 / (c.release_ms.max(1.0) * 0.001 * sr)).exp();
            let slope = 1.0 - 1.0 / c.ratio.max(1.0);
            let makeup = db_to_gain(c.makeup_db);
            for i in 0..n {
                let x = l[i].abs().max(r[i].abs());
                let coef = if x > self.comp_env { attack } else { release };
                self.comp_env = x + (self.comp_env - x) * coef;
                let over = gain_to_db(self.comp_env) - c.threshold_db;
                let g = if over > 0.0 {
                    db_to_gain(-over * slope) * makeup
                } else {
                    makeup
                };
                l[i] *= g;
                r[i] *= g;
            }
        }

        if fx.chorus.enabled {
            self.chorus
                .process(fx.chorus.rate, fx.chorus.depth, fx.chorus.mix, l, r, sr);
        }

        if fx.delay.enabled {
            let d = &fx.delay;
            let seconds = d.beats.clamp(0.05, 2.0) * 60.0 / bpm.max(40.0);
            self.delay
                .process(seconds, d.feedback, d.mix, d.ping_pong, d.damping, l, r, sr);
        }

        if fx.reverb.enabled {
            self.reverb.process(
                fx.reverb.size,
                fx.reverb.damping,
                fx.reverb.width,
                fx.reverb.mix,
                l,
                r,
            );
        }

        if fx.limiter.enabled {
            let lim = &fx.limiter;
            let ceiling = db_to_gain(lim.ceiling_db.min(0.0));
            let pre = db_to_gain(lim.gain_db);
            let release = (-1.0 / (lim.release_ms.max(1.0) * 0.001 * sr)).exp();
            for i in 0..n {
                let a = l[i] * pre;
                let b = r[i] * pre;
                let peak = a.abs().max(b.abs());
                let target = if peak > ceiling { ceiling / peak } else { 1.0 };
                self.limiter_gain = if target < self.limiter_gain {
                    target
                } else {
                    target + (self.limiter_gain - target) * release
                };
                l[i] = (a * self.limiter_gain).clamp(-ceiling, ceiling);
                r[i] = (b * self.limiter_gain).clamp(-ceiling, ceiling);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------

struct Chorus {
    l: Vec<f32>,
    r: Vec<f32>,
    write: usize,
    phase: f32,
}

impl Chorus {
    fn new(sr: f32) -> Self {
        let len = ((0.05 * sr) as usize).next_power_of_two();
        Chorus {
            l: vec![0.0; len],
            r: vec![0.0; len],
            write: 0,
            phase: 0.0,
        }
    }

    fn process(&mut self, rate: f32, depth: f32, mix: f32, l: &mut [f32], r: &mut [f32], sr: f32) {
        let mask = self.l.len() - 1;
        let base = 0.012 * sr;
        let swing = 0.006 * sr * depth.clamp(0.0, 1.0);
        let inc = rate.clamp(0.01, 10.0) / sr;
        let mix = mix.clamp(0.0, 1.0);
        let read = |buf: &[f32], pos: f32| {
            let i = pos as usize;
            let t = pos - i as f32;
            let a = buf[i & mask];
            let b = buf[(i + 1) & mask];
            a + (b - a) * t
        };
        for i in 0..l.len() {
            self.l[self.write] = l[i];
            self.r[self.write] = r[i];
            let dl = base + swing * (1.0 + sin_cycles(self.phase)) * 0.5;
            let dr = base + swing * (1.0 + sin_cycles(self.phase + 0.25)) * 0.5;
            let size = self.l.len() as f32;
            let wl = read(&self.l, self.write as f32 - dl + size);
            let wr = read(&self.r, self.write as f32 - dr + size);
            l[i] += (wl - l[i]) * mix;
            r[i] += (wr - r[i]) * mix;
            self.write = (self.write + 1) & mask;
            self.phase = wrap01(self.phase + inc);
        }
    }
}

struct Delay {
    l: Vec<f32>,
    r: Vec<f32>,
    write: usize,
    lp: [f32; 2],
}

impl Delay {
    fn new(sr: f32) -> Self {
        // Two beats at 40 BPM.
        let len = (3.1 * sr) as usize;
        Delay {
            l: vec![0.0; len],
            r: vec![0.0; len],
            write: 0,
            lp: [0.0; 2],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn process(
        &mut self,
        seconds: f32,
        feedback: f32,
        mix: f32,
        ping_pong: bool,
        damping: f32,
        l: &mut [f32],
        r: &mut [f32],
        sr: f32,
    ) {
        let len = self.l.len();
        let d = ((seconds * sr) as usize).clamp(1, len - 1);
        let fb = feedback.clamp(0.0, 0.95);
        let damp = damping.clamp(0.0, 0.95);
        let mix = mix.clamp(0.0, 1.0);
        for i in 0..l.len() {
            let read = (self.write + len - d) % len;
            let dl = self.l[read];
            let dr = self.r[read];
            self.lp[0] = dl * (1.0 - damp) + self.lp[0] * damp;
            self.lp[1] = dr * (1.0 - damp) + self.lp[1] * damp;
            if ping_pong {
                self.l[self.write] = (l[i] + r[i]) * 0.5 + self.lp[1] * fb;
                self.r[self.write] = self.lp[0] * fb;
            } else {
                self.l[self.write] = l[i] + self.lp[0] * fb;
                self.r[self.write] = r[i] + self.lp[1] * fb;
            }
            l[i] += dl * mix;
            r[i] += dr * mix;
            self.write = (self.write + 1) % len;
        }
    }
}

// Freeverb (Jezar at Dreampoint), tunings for 44.1 kHz.
const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: usize = 23;

struct Comb {
    buf: Vec<f32>,
    pos: usize,
    store: f32,
}

impl Comb {
    #[inline]
    fn process(&mut self, x: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.pos];
        self.store = out * (1.0 - damp) + self.store * damp;
        self.buf[self.pos] = x + self.store * feedback;
        self.pos += 1;
        if self.pos == self.buf.len() {
            self.pos = 0;
        }
        out
    }
}

struct Allpass {
    buf: Vec<f32>,
    pos: usize,
}

impl Allpass {
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let b = self.buf[self.pos];
        self.buf[self.pos] = x + b * 0.5;
        self.pos += 1;
        if self.pos == self.buf.len() {
            self.pos = 0;
        }
        b - x
    }
}

struct Reverb {
    combs: [Vec<Comb>; 2],
    allpasses: [Vec<Allpass>; 2],
}

impl Reverb {
    fn new(sr: f32) -> Self {
        let scale = sr / 44_100.0;
        let size = |n: usize| ((n as f32 * scale) as usize).max(1);
        let combs = |spread: usize| {
            COMBS
                .iter()
                .map(|&n| Comb {
                    buf: vec![0.0; size(n + spread)],
                    pos: 0,
                    store: 0.0,
                })
                .collect()
        };
        let allpasses = |spread: usize| {
            ALLPASSES
                .iter()
                .map(|&n| Allpass {
                    buf: vec![0.0; size(n + spread)],
                    pos: 0,
                })
                .collect()
        };
        Reverb {
            combs: [combs(0), combs(STEREO_SPREAD)],
            allpasses: [allpasses(0), allpasses(STEREO_SPREAD)],
        }
    }

    fn process(
        &mut self,
        size: f32,
        damping: f32,
        width: f32,
        mix: f32,
        l: &mut [f32],
        r: &mut [f32],
    ) {
        let feedback = size.clamp(0.0, 1.0) * 0.28 + 0.7;
        let damp = damping.clamp(0.0, 1.0) * 0.4;
        let width = width.clamp(0.0, 1.0);
        let wet1 = width * 0.5 + 0.5;
        let wet2 = (1.0 - width) * 0.5;
        let mix = mix.clamp(0.0, 1.0);
        let wet = mix * 2.5;
        let dry = 1.0 - mix * 0.6;
        let [cl, cr] = &mut self.combs;
        let [al, ar] = &mut self.allpasses;
        for i in 0..l.len() {
            let input = (l[i] + r[i]) * 0.015;
            let mut ol = 0.0;
            let mut or = 0.0;
            for c in cl.iter_mut() {
                ol += c.process(input, feedback, damp);
            }
            for c in cr.iter_mut() {
                or += c.process(input, feedback, damp);
            }
            for a in al.iter_mut() {
                ol = a.process(ol);
            }
            for a in ar.iter_mut() {
                or = a.process(or);
            }
            let wl = ol * wet1 + or * wet2;
            let wr = or * wet1 + ol * wet2;
            l[i] = l[i] * dry + wl * wet;
            r[i] = r[i] * dry + wr * wet;
        }
    }
}
