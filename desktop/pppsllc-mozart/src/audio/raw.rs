//! Raw's shared wavetable bank and per-note signal path.
use super::dsp::*;
use crate::project::*;
use std::sync::LazyLock;

const LENGTH: usize = 1024;
const FRAMES: usize = 9;
const LEVELS: usize = 9;
const UNISON: usize = 16;
type Cycle = [f32; LENGTH + 1];

// Each octave drops the top half of the partials. Build once, before the stream starts.
static BANK: LazyLock<Vec<Cycle>> = LazyLock::new(|| {
    let mut bank = Vec::new();
    let sine: [f32; LENGTH] = std::array::from_fn(|i| sin_cycles(i as f32 / LENGTH as f32));
    for table in RawTable::ALL {
        for frame in 0..FRAMES {
            let t = frame as f32 / (FRAMES - 1) as f32;
            let mut cycle = [0.0; LENGTH + 1];
            for h in 1usize..=256 {
                let n = h as f32;
                let peak = |center: f32, width: f32| (-((n - center) / width).powi(2)).exp();
                let (amp, phase) = match table {
                    RawTable::Classic => {
                        ((if h.is_multiple_of(2) { 1.0 - t } else { 1.0 }) / n, 0.0)
                    }
                    RawTable::Pulse => (sin_cycles(n * (0.25 - 0.22 * t)) / n, 0.25),
                    RawTable::Vowel => (
                        0.32 / n
                            + 0.8 * peak(2.0 + 10.0 * t, 1.6)
                            + 0.5 * peak(22.0 - 8.0 * t, 2.4)
                            + 0.25 * peak(26.0 + 6.0 * t, 3.0),
                        n * n * 0.027,
                    ),
                    RawTable::Glass => (
                        0.8 / (n * n)
                            + peak(3.0 + 16.0 * t, 0.85)
                            + 0.45 * peak(7.0 + 26.0 * t, 1.3),
                        n * 0.13,
                    ),
                    RawTable::Razor => (
                        (0.35 + sin_cycles(n * (0.045 + t * 0.19)).abs()) / n.powf(0.82 - 0.29 * t),
                        n * n * 0.137,
                    ),
                    RawTable::Organ => (
                        if h.is_power_of_two() {
                            1.0 / n.powf(2.5 - t * 2.35)
                        } else {
                            0.0
                        },
                        0.0,
                    ),
                };
                let offset = (wrap01(phase) * LENGTH as f32) as usize;
                for (i, x) in cycle[..LENGTH].iter_mut().enumerate() {
                    *x += amp * sine[(i * h + offset) % LENGTH];
                }
                if h.is_power_of_two() {
                    cycle[LENGTH] = cycle[0];
                    let rms =
                        (cycle[..LENGTH].iter().map(|x| x * x).sum::<f32>() / LENGTH as f32).sqrt();
                    bank.push(cycle.map(|x| x * (0.5 / rms.max(0.001))));
                }
            }
        }
    }
    bank
});

pub fn prepare() {
    LazyLock::force(&BANK);
}

struct WaveRead {
    a: &'static Cycle,
    b: &'static Cycle,
    mix: f32,
}

impl WaveRead {
    fn new(table: RawTable, pos: f32, step: f32) -> Self {
        let frame = pos.clamp(0.0, 1.0) * (FRAMES - 1) as f32;
        let i = (frame as usize).min(FRAMES - 2);
        let partials = (0.46 / step).clamp(1.0, 256.0) as usize;
        let index = (table as usize * FRAMES + i) * LEVELS + partials.ilog2() as usize;
        Self {
            a: &BANK[index],
            b: &BANK[index + LEVELS],
            mix: frame - i as f32,
        }
    }

    #[inline]
    fn read(&self, phase: f32) -> f32 {
        let x = phase * LENGTH as f32;
        let i = x as usize % LENGTH;
        let frac = x - x.floor();
        let sample = |w: &Cycle| w[i] + (w[i + 1] - w[i]) * frac;
        let a = sample(self.a);
        a + (sample(self.b) - a) * self.mix
    }
}

pub fn preview(o: &RawOsc) -> [f32; 128] {
    let wave = WaveRead::new(o.table, o.morph, 0.006);
    std::array::from_fn(|i| wave.read(bend(i as f32 / 128.0, o.bend)))
}

#[inline]
fn bend(x: f32, amount: f32) -> f32 {
    x + amount * x * (1.0 - x)
}

struct Stack {
    wave: WaveRead,
    voices: usize,
    step: [f32; UNISON],
    pan: [f32; UNISON],
    bend: f32,
    norm: f32,
}

impl Stack {
    fn new(o: &RawOsc, base: f32, scan: f32, fm: f32) -> Self {
        let voices = o.voices.clamp(1, UNISON);
        let pitch = (o.semi.clamp(-36, 36) as f32 + o.fine.clamp(-100.0, 100.0) * 0.01) / 12.0;
        let dt = base * pitch.exp2();
        let warp = o.bend.clamp(-0.98, 0.98);
        let mut step = [0.0; UNISON];
        let mut pan = [0.0; UNISON];
        for i in 0..voices {
            let x = (2.0 * i as f32 + 1.0 - voices as f32) / (voices - 1).max(1) as f32;
            let cents = x * (0.55 + 0.45 * x * x) * o.detune.clamp(0.0, 1.0) * 55.0;
            step[i] = dt * (cents / 1200.0).exp2();
            pan[i] = x
                * o.width
                * if i.min(voices - i - 1).is_multiple_of(2) {
                    1.0
                } else {
                    -1.0
                };
        }
        Self {
            wave: WaveRead::new(o.table, o.morph + scan, dt * (1.04 + warp.abs() + 2.0 * fm)),
            voices,
            step,
            pan,
            bend: warp,
            norm: 1.0 / (voices as f32).sqrt(),
        }
    }

    #[inline]
    fn next(&self, phases: &mut [f32; UNISON], pitch: f32, modulation: f32) -> [f32; 2] {
        let mut sum = [0.0; 2];
        for (i, phase) in phases[..self.voices].iter_mut().enumerate() {
            let step = self.step[i] * pitch;
            if step >= 0.48 {
                continue;
            }
            let x = wrap01(*phase + modulation);
            let s = self.wave.read(bend(x, self.bend));
            let side = s * self.pan[i];
            sum[0] += s - side;
            sum[1] += s + side;
            *phase = wrap01(*phase + step);
        }
        [sum[0] * self.norm, sum[1] * self.norm]
    }
}

pub fn curve_at(curve: &[f32; 8], phase: f32) -> f32 {
    let x = phase * 8.0;
    let i = x as usize % 8;
    let t = x.fract();
    curve[i] + (curve[(i + 1) % 8] - curve[i]) * t
}

struct Texture {
    rng: Rng,
    memory: [[f32; 3]; 2],
    held: [f32; 2],
    clock: f32,
    pos: f64,
    filter: [Svf; 2],
}

impl Texture {
    fn next(&mut self, p: &RawParams, sr: f32) -> [f32; 2] {
        let mut pair = [0.0; 2];
        match p.source {
            RawNoise::Sample => {
                if let Some(SampleRef(data)) = &p.sample
                    && data.len() > 0
                {
                    self.pos %= data.len() as f64;
                    let i = self.pos as usize;
                    let j = (i + 1) % data.len();
                    pair = [&data.left, &data.right]
                        .map(|s| s[i] + (s[j] - s[i]) * self.pos.fract() as f32);
                    self.pos += data.sample_rate as f64 / sr as f64;
                }
            }
            RawNoise::Digital => {
                self.clock += (350.0 + p.color * 8500.0) / sr;
                if self.clock >= 1.0 {
                    self.clock = wrap01(self.clock);
                    self.held = [self.rng.bipolar(), self.rng.bipolar()];
                }
                pair = self.held;
            }
            RawNoise::Metal => {
                self.clock = wrap01(self.clock + 1.0 / sr);
                for (i, hz) in [731.0, 1087.0, 1741.0, 2593.0, 3671.0, 4877.0]
                    .into_iter()
                    .enumerate()
                {
                    pair[i % 2] += if wrap01(self.clock * hz) < 0.5 {
                        0.31
                    } else {
                        -0.31
                    };
                }
            }
            _ => {
                for (i, x) in pair.iter_mut().enumerate() {
                    let w = self.rng.bipolar();
                    *x = match p.source {
                        RawNoise::Pink => {
                            let m = &mut self.memory[i];
                            m[0] = 0.998 * m[0] + 0.055 * w;
                            m[1] = 0.96 * m[1] + 0.21 * w;
                            m[2] = 0.65 * m[2] + 0.53 * w;
                            (m[0] + m[1] + m[2] + 0.22 * w) * 0.57
                        }
                        RawNoise::Dust => {
                            if w.abs() > 0.974 {
                                w * 3.0
                            } else {
                                w * 0.015
                            }
                        }
                        _ => w,
                    };
                }
            }
        }
        for (x, f) in pair.iter_mut().zip(&mut self.filter) {
            let n = f.process(*x);
            *x = n.band * 0.55 + n.low * (1.0 - p.color) + n.high * p.color;
        }
        pair
    }
}

pub struct RawVoice {
    hz: f32,
    target: f32,
    vel: f32,
    phase: [[f32; UNISON]; 2],
    sub: f32,
    lfo: f32,
    transient: f32,
    noise: Texture,
    filter: [Svf; 4],
    env: Env,
    modulation: Env,
    previous: [f32; 2],
    shaped: [f32; 2],
}

impl RawVoice {
    pub fn new(p: &RawParams, key: u8, vel: f32, sr: f32, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let envelope = |adsr: &Adsr| {
            let mut e = Env::new();
            e.set(adsr, sr);
            e.trigger();
            e
        };
        Self {
            hz: midi_to_hz(key as f32),
            target: midi_to_hz(key as f32),
            vel,
            phase: std::array::from_fn(|_| std::array::from_fn(|_| rng.unit())),
            sub: 0.0,
            lfo: 0.0,
            transient: 1.0,
            noise: Texture {
                rng,
                memory: [[0.0; 3]; 2],
                held: [0.0; 2],
                clock: 1.0,
                pos: 0.0,
                filter: [Svf::default(); 2],
            },
            filter: [Svf::default(); 4],
            env: envelope(&p.amp_env),
            modulation: envelope(&p.filter_env),
            previous: [0.0; 2],
            shaped: [0.0; 2],
        }
    }

    pub fn legato(&mut self, key: u8, vel: f32) {
        self.target = midi_to_hz(key as f32);
        self.vel = vel.clamp(0.0, 1.0);
    }

    pub fn release(&mut self) {
        self.env.release();
        self.modulation.release();
    }

    pub fn render(
        &mut self,
        p: &RawParams,
        sr: f32,
        bpm: f32,
        left: &mut [f32],
        right: &mut [f32],
    ) -> bool {
        self.env.set(&p.amp_env, sr);
        self.modulation.set(&p.filter_env, sr);
        let rate = if p.beats > 0.0 {
            bpm / (60.0 * p.beats)
        } else {
            p.rate
        };
        let step = rate.clamp(0.01, 30.0) / sr;
        let lfo = curve_at(&p.curve, self.lfo);
        let fm = (p.fm + p.fm_depth * lfo).clamp(0.0, 1.0);
        let glide = if p.mono && p.glide > 0.0 {
            1.0 - (-4.0 / (p.glide * sr)).exp()
        } else {
            1.0
        };
        let dt = self.hz / sr;
        let tonal = p.noise < 1.0;
        let a = tonal.then(|| Stack::new(&p.a, dt, p.scan * lfo, fm));
        let b = (tonal && (p.b.level > 0.0 || p.fm > 0.0 || p.fm_depth != 0.0))
            .then(|| Stack::new(&p.b, dt, -p.scan * lfo, 0.0));
        let decay = exp_coef(0.085, sr);
        let drive = (p.drive * 3.5).exp2();
        let shape = |x: f32| match p.shape {
            RawDrive::Soft => soft_clip(x),
            RawDrive::Hard => x.clamp(-1.0, 1.0),
            RawDrive::Fold => 1.0 - ((x + 1.0).rem_euclid(4.0) - 2.0).abs(),
            RawDrive::Sine => sin_cycles(x * 0.16),
        };
        for (j, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let motion = curve_at(&p.curve, self.lfo);
            self.lfo = wrap01(self.lfo + step);
            let env = self.modulation.next();
            if j % 16 == 0 {
                let cutoff = p.cutoff * (motion * p.sweep * 4.0 + env * p.env_depth).exp2();
                if tonal && p.filter != FilterMode::Off {
                    for (i, f) in self.filter.iter_mut().enumerate() {
                        if i >= 2 && p.filter != FilterMode::LowPass24 {
                            break;
                        }
                        f.set(
                            cutoff,
                            if i < 2 && p.filter == FilterMode::LowPass24 {
                                0.0
                            } else {
                                p.resonance
                            },
                            sr,
                        );
                    }
                }
                if p.noise > 0.0 {
                    for f in &mut self.noise.filter {
                        f.set(cutoff, p.resonance, sr);
                    }
                }
            }
            let hiss = if p.noise > 0.0 {
                self.noise.next(p, sr)
            } else {
                [0.0; 2]
            };
            let mut tone = [0.0; 2];
            if let Some(a) = &a {
                let pitch = (1.0 + self.transient * p.punch) * (self.hz / sr) / dt;
                self.transient *= decay;
                let layer = b
                    .as_ref()
                    .map_or([0.0; 2], |b| b.next(&mut self.phase[1], pitch, 0.0));
                let depth = (p.fm + p.fm_depth * motion).clamp(0.0, 1.0);
                let carrier = a.next(
                    &mut self.phase[0],
                    pitch,
                    (layer[0] + layer[1]) * depth * 0.19,
                );
                for i in 0..2 {
                    let x = carrier[i] * p.a.level + layer[i] * p.b.level;
                    tone[i] = match p.filter {
                        FilterMode::Off => x,
                        FilterMode::LowPass12 => self.filter[i].process(x).low,
                        FilterMode::LowPass24 => {
                            let low = self.filter[i].process(x).low;
                            self.filter[i + 2].process(low).low
                        }
                        FilterMode::HighPass => self.filter[i].process(x).high,
                        FilterMode::BandPass => self.filter[i].process(x).band,
                    };
                }
            }
            let amp = self.env.next() * self.vel * (1.0 - p.pump * (1.0 - motion) * 0.5);
            let sub = sin_cycles(self.sub) * p.sub * (1.0 - p.noise);
            self.sub = wrap01(self.sub + self.hz / sr * 0.5);
            self.hz += (self.target - self.hz) * glide;
            for (i, out) in [l, r].into_iter().enumerate() {
                let x = (tone[i] * (1.0 - p.noise) + hiss[i] * p.noise) * drive;
                // Two waveshaper evaluations per sample, followed by a short low-pass.
                let mid = shape((x + self.previous[i]) * 0.5);
                let end = shape(x);
                let wet = (self.shaped[i] + 2.0 * mid + end) * 0.25;
                self.previous[i] = x;
                self.shaped[i] = end;
                *out = (wet + sub) * amp * 0.52;
            }
        }
        !self.env.is_idle()
    }
}

// The GUI prepares new buses. An empty slot in an update inherits the running
// bus for that channel, so edits and channel reordering preserve effect tails.
pub struct Buses(Vec<Option<Box<Bus>>>);

impl Buses {
    pub fn prepare(project: &Project, sr: f32, existing: &[Id]) -> Self {
        Self(
            project
                .channels
                .iter()
                .map(|ch| {
                    (matches!(ch.instrument, Instrument::Raw(_)) && !existing.contains(&ch.id))
                        .then(|| Box::new(Bus::new(sr)))
                })
                .collect(),
        )
    }

    pub fn inherit(&mut self, project: &Project, old: &mut Self, previous: &Project) {
        for (slot, ch) in self.0.iter_mut().zip(&project.channels) {
            if slot.is_none()
                && matches!(ch.instrument, Instrument::Raw(_))
                && let Some(i) = previous.channel_index(ch.id)
            {
                *slot = old.0[i].take();
            }
        }
    }

    pub fn get(&mut self, index: usize) -> Option<&mut Bus> {
        self.0[index].as_deref_mut()
    }
}

pub struct Bus {
    fx: super::effects::TrackFx,
    split: [[Svf; 2]; 2],
    dc: [f32; 2],
    dc_rate: f32,
    peaks: [f32; 3],
    attack: f32,
    release: f32,
    tail: usize,
    sr: f32,
}

impl Bus {
    fn new(sr: f32) -> Self {
        let mut split = [Svf::default(); 2];
        split[0].set(130.0, 0.3, sr);
        split[1].set(2900.0, 0.3, sr);
        Self {
            fx: super::effects::TrackFx::new(sr),
            split: [split; 2],
            dc: [0.0; 2],
            dc_rate: 1.0 - (-std::f32::consts::TAU * 12.0 / sr).exp(),
            peaks: [0.0; 3],
            attack: 1.0 - (-1.0 / (0.002 * sr)).exp(),
            release: 1.0 - (-1.0 / (0.095 * sr)).exp(),
            tail: 0,
            sr,
        }
    }

    // Complementary residuals sum back to the dry input at unity gain.
    // Link the detectors across stereo and cap the lift of quiet bands.
    fn compress(&mut self, left: &mut [f32], right: &mut [f32], amount: f32) {
        for (l, r) in left.iter_mut().zip(right) {
            // Phase bending and asymmetric waveforms can introduce a DC offset.
            for (dc, x) in self.dc.iter_mut().zip([&mut *l, &mut *r]) {
                *dc += (*x - *dc) * self.dc_rate;
                *x -= *dc;
            }
            let mut bands = [[0.0; 2]; 3];
            for (i, x) in [*l, *r].into_iter().enumerate() {
                let low = self.split[i][0].process(x).low;
                let high = self.split[i][1].process(x).high;
                bands[0][i] = low;
                bands[1][i] = x - low - high;
                bands[2][i] = high;
            }
            for (([a, b], peak), target) in bands
                .into_iter()
                .zip(&mut self.peaks)
                .zip([0.24, 0.38, 0.21])
            {
                let input = a.abs().max(b.abs());
                *peak += (input - *peak)
                    * if input > *peak {
                        self.attack
                    } else {
                        self.release
                    };
                let gain = (target / peak.max(0.001)).sqrt().clamp(0.18, 3.8);
                *l += a * (gain - 1.0) * amount;
                *r += b * (gain - 1.0) * amount;
            }
        }
    }

    pub fn process(
        &mut self,
        p: &RawParams,
        bpm: f32,
        active: bool,
        l: &mut [f32],
        r: &mut [f32],
    ) -> bool {
        if active {
            self.tail = (self.sr * 3.2) as usize;
        } else if self.tail == 0 {
            return false;
        } else {
            l.fill(0.0);
            r.fill(0.0);
            self.tail = self.tail.saturating_sub(l.len());
        }
        self.compress(l, r, p.compression);
        let mut chain = FxChain::default();
        chain.chorus.enabled = true;
        chain.chorus.mix = p.chorus;
        chain.chorus.rate = p.chorus_rate;
        chain.chorus.depth = p.chorus_depth;
        chain.delay.enabled = true;
        chain.delay.beats = p.echo_beats;
        chain.delay.mix = p.delay;
        chain.delay.feedback = p.feedback;
        chain.delay.damping = p.echo_damp;
        chain.reverb.enabled = true;
        chain.reverb.mix = p.reverb;
        chain.reverb.size = p.size;
        chain.reverb.damping = p.damping;
        chain.reverb.width = p.reverb_width;
        chain.limiter.enabled = true;
        chain.limiter.ceiling_db = -1.0;
        for x in l.iter_mut().chain(r.iter_mut()) {
            *x *= p.gain;
        }
        self.fx.process(&chain, l, r, bpm);
        // Wait at least one complete delay line after the last audible reflection.
        if !active && l.iter().chain(r.iter()).any(|x| x.abs() > 0.00001) {
            self.tail = (self.sr * 3.2) as usize;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::SampleData;
    use std::sync::Arc;

    #[test]
    fn sample_noise_loops_at_source_rate() {
        let p = RawParams {
            noise: 1.0,
            source: RawNoise::Sample,
            sample: Some(SampleRef(Arc::new(SampleData {
                name: "test".into(),
                sample_rate: 24000,
                left: vec![0.4, -0.4, 0.2, -0.2],
                right: vec![0.0; 4],
            }))),
            ..RawParams::default()
        };
        let mut v = RawVoice::new(&p, 60, 1.0, 48000.0, 1);
        let mut l = [0.0; 64];
        let mut r = l;
        for _ in 0..8 {
            v.render(&p, 48000.0, 120.0, &mut l, &mut r);
        }
        assert!(l.iter().any(|x| x.abs() > 0.01));
        assert_eq!(r, [0.0; 64]);
        assert_eq!(v.noise.pos, 4.0);
    }

    #[test]
    fn synced_motion_and_legato_follow_tempo_and_pitch() {
        let p = RawParams {
            mono: true,
            beats: 0.5,
            ..RawParams::default()
        };
        let mut v = RawVoice::new(&p, 57, 1.0, 48000.0, 1);
        v.legato(69, 1.0);
        let mut l = [0.0; 60];
        let mut r = l;
        for _ in 0..150 {
            v.render(&p, 48000.0, 120.0, &mut l, &mut r);
        }
        assert!((v.hz - 440.0).abs() < 0.1);
        assert!((v.lfo - 0.75).abs() < 0.001);
    }
}
