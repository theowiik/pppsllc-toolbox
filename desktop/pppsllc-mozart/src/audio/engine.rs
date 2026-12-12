//! The audio engine: sequencer, voices and mixer. It runs on the audio thread, so it
//! never blocks and never allocates after it is created. Old project copies are sent back
//! to the GUI thread to be freed there.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::time::Instant;

use super::dsp::{Rng, pan_gains, sin_cycles, wrap01};
use super::effects::TrackFx;
use super::instruments::{NoteStart, Voice};
use crate::project::{
    BAR, Channel, Id, Instrument, MIXER_TRACKS, PPQ, Pattern, Project, STEP, fader_gain,
};
use crate::sample::SampleData;

pub const MAX_BLOCK: usize = 512;
pub const MAX_VOICES: usize = 128;
pub const MAX_CHANNEL_METERS: usize = 256;
const MAX_EVENTS: usize = 4096;
const METRONOME: usize = usize::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayMode {
    Pattern,
    Song,
}

/// Messages from the GUI to the audio thread.
pub enum Command {
    Recording(bool),
    Project(Box<Project>, super::raw::Buses),
    Play,
    /// Stop and go back to where playback started.
    Stop,
    Seek(f64),
    SetMode(PlayMode),
    SetPattern(Id),
    SetMetronome(bool),
    NoteOn {
        channel: Id,
        key: u8,
        vel: f32,
    },
    NoteOff {
        channel: Id,
        key: u8,
    },
    AllNotesOff,
    PreviewSample(Arc<SampleData>),
}

/// Things the audio thread is done with; freed on the GUI thread.
#[allow(dead_code)] // The payloads are only dropped.
pub enum Garbage {
    Project(Box<Project>, super::raw::Buses),
    Sample(Arc<SampleData>),
}

/// State the audio thread publishes for the GUI.
pub struct Shared {
    pub playing: AtomicBool,
    /// Transport position in ticks (f64 bits).
    pub position: AtomicU64,
    /// Fraction of the available time spent rendering (f32 bits).
    pub cpu: AtomicU32,
    /// Peak levels since the GUI last read them (f32 bits, the GUI swaps in 0).
    pub mixer_peaks: [[AtomicU32; 2]; MIXER_TRACKS],
    pub channel_peaks: Vec<AtomicU32>,
}

impl Shared {
    pub fn new() -> Self {
        Shared {
            playing: AtomicBool::new(false),
            position: AtomicU64::new(0f64.to_bits()),
            cpu: AtomicU32::new(0),
            mixer_peaks: std::array::from_fn(|_| [AtomicU32::new(0), AtomicU32::new(0)]),
            channel_peaks: (0..MAX_CHANNEL_METERS).map(|_| AtomicU32::new(0)).collect(),
        }
    }

    pub fn position(&self) -> f64 {
        f64::from_bits(self.position.load(Ordering::Relaxed))
    }

    pub fn take_peak(cell: &AtomicU32) -> f32 {
        f32::from_bits(cell.swap(0, Ordering::Relaxed))
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

fn store_peak(cell: &AtomicU32, peak: f32) {
    // Non-negative floats order the same way as their bit patterns.
    if peak.is_finite() {
        cell.fetch_max(peak.to_bits(), Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug)]
struct SeqEvent {
    /// Sample offset in the block.
    offset: usize,
    ch_idx: usize,
    key: u8,
    vel: f32,
    gate: u32,
}

struct TrackState {
    l: Vec<f32>,
    r: Vec<f32>,
    gain: [f32; 2],
    fx: TrackFx,
}

struct Click {
    phase: f32,
    amp: f32,
    freq: f32,
}

struct Preview {
    sample: Arc<SampleData>,
    pos: f64,
}

pub struct Engine {
    pub sr: f32,
    pub project: Box<Project>,
    pub playing: bool,
    pub mode: PlayMode,
    pub pattern: Id,
    pub pos: f64,
    start_pos: f64,
    /// Loop at the end of the song or pattern (off for offline rendering).
    pub looping: bool,
    recording: bool,
    /// Set when the end is reached with looping off.
    pub finished: bool,
    metronome: bool,
    raw: super::raw::Buses,
    voices: Vec<Voice>,
    age: u64,
    rng: Rng,
    smooth: f32,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    tracks: Vec<TrackState>,
    channel_gain: Vec<[f32; 2]>,
    master_gain: [f32; 2],
    events: Vec<SeqEvent>,
    click: Click,
    preview: Option<Preview>,
    out_l: Vec<f32>,
    out_r: Vec<f32>,
    rx: Option<Receiver<Command>>,
    garbage: Option<SyncSender<Garbage>>,
    shared: Arc<Shared>,
}

impl Engine {
    pub fn new(
        sr: f32,
        project: Project,
        shared: Arc<Shared>,
        rx: Option<Receiver<Command>>,
        garbage: Option<SyncSender<Garbage>>,
    ) -> Self {
        let pattern = project.patterns.first().map(|p| p.id).unwrap_or(0);
        super::raw::prepare();
        let mut engine = Engine {
            raw: super::raw::Buses::prepare(&project, sr, &[]),
            sr,
            project: Box::new(project),
            playing: false,
            mode: PlayMode::Song,
            pattern,
            pos: 0.0,
            start_pos: 0.0,
            looping: true,
            recording: false,
            finished: false,
            metronome: false,
            voices: (0..MAX_VOICES).map(|_| Voice::new()).collect(),
            age: 0,
            rng: Rng::new(0x1234_5678),
            smooth: 1.0 - (-1.0 / (0.01 * sr)).exp(),
            scratch_l: vec![0.0; MAX_BLOCK],
            scratch_r: vec![0.0; MAX_BLOCK],
            tracks: (0..MIXER_TRACKS)
                .map(|_| TrackState {
                    l: vec![0.0; MAX_BLOCK],
                    r: vec![0.0; MAX_BLOCK],
                    gain: [0.0; 2],
                    fx: TrackFx::new(sr),
                })
                .collect(),
            channel_gain: vec![[0.0; 2]; MAX_CHANNEL_METERS],
            master_gain: [0.0; 2],
            events: Vec::with_capacity(MAX_EVENTS),
            click: Click {
                phase: 0.0,
                amp: 0.0,
                freq: 1000.0,
            },
            preview: None,
            out_l: vec![0.0; MAX_BLOCK],
            out_r: vec![0.0; MAX_BLOCK],
            rx,
            garbage,
            shared,
        };
        engine.snap_mixer_gains();
        engine
    }

    /// Sets the smoothed mixer gains to their targets (no fade in at start).
    fn snap_mixer_gains(&mut self) {
        let any_solo = self.project.mixer.iter().skip(1).any(|t| t.solo);
        for (ti, t) in self.tracks.iter_mut().enumerate() {
            t.gain = track_target(&self.project, ti, any_solo);
        }
        self.master_gain = track_target(&self.project, 0, false);
    }

    /// Fills an interleaved buffer with `channels` channels.
    pub fn process_interleaved(&mut self, out: &mut [f32], channels: usize) {
        let started = Instant::now();
        self.handle_commands();
        let channels = channels.max(1);
        let frames = out.len() / channels;
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(MAX_BLOCK);
            self.render_block(n);
            for i in 0..n {
                let frame = &mut out[(done + i) * channels..(done + i + 1) * channels];
                let (l, r) = (self.out_l[i], self.out_r[i]);
                if channels == 1 {
                    frame[0] = (l + r) * 0.5;
                } else {
                    frame[0] = l;
                    frame[1] = r;
                    frame[2..].fill(0.0);
                }
            }
            done += n;
        }
        if frames > 0 {
            let available = frames as f32 / self.sr;
            let load = started.elapsed().as_secs_f32() / available;
            let old = f32::from_bits(self.shared.cpu.load(Ordering::Relaxed));
            self.shared
                .cpu
                .store((old * 0.9 + load * 0.1).to_bits(), Ordering::Relaxed);
        }
        self.shared.playing.store(self.playing, Ordering::Relaxed);
        self.shared
            .position
            .store(self.pos.to_bits(), Ordering::Relaxed);
    }

    fn handle_commands(&mut self) {
        for _ in 0..512 {
            let cmd = match &self.rx {
                Some(rx) => match rx.try_recv() {
                    Ok(cmd) => cmd,
                    Err(_) => break,
                },
                None => break,
            };
            self.apply(cmd);
        }
    }

    pub fn apply(&mut self, cmd: Command) {
        match cmd {
            Command::Recording(on) => self.recording = on,
            Command::Project(p, mut raw) => {
                raw.inherit(&p, &mut self.raw, &self.project);
                std::mem::swap(&mut raw, &mut self.raw);
                let old = std::mem::replace(&mut self.project, p);
                self.discard(Garbage::Project(old, raw));
                self.project_changed();
            }
            Command::Play => {
                if !self.playing {
                    self.start_pos = self.pos;
                }
                self.playing = true;
                self.finished = false;
            }
            Command::Stop => {
                self.playing = false;
                self.pos = self.start_pos;
                self.release_sequenced();
            }
            Command::Seek(t) => {
                self.pos = t.max(0.0);
                self.start_pos = self.pos;
                if self.playing {
                    self.release_sequenced();
                }
            }
            Command::SetMode(mode) => {
                if mode != self.mode {
                    self.mode = mode;
                    self.pos = 0.0;
                    self.start_pos = 0.0;
                    self.release_sequenced();
                }
            }
            Command::SetPattern(id) => {
                self.pattern = id;
                if self.mode == PlayMode::Pattern {
                    let (_, end) = self.loop_range();
                    if self.pos >= end {
                        self.pos %= end;
                    }
                }
            }
            Command::SetMetronome(on) => self.metronome = on,
            Command::NoteOn { channel, key, vel } => {
                if let Some(ci) = self.project.channel_index(channel) {
                    self.note_on(ci, key, vel, None, true);
                }
            }
            Command::NoteOff { channel, key } => {
                for v in &mut self.voices {
                    if v.active && v.live && v.ch_id == channel && v.key == key {
                        v.release();
                    }
                }
            }
            Command::AllNotesOff => {
                for v in &mut self.voices {
                    v.force_release();
                }
            }
            Command::PreviewSample(sample) => {
                if let Some(old) = self.preview.take() {
                    self.discard(Garbage::Sample(old.sample));
                }
                self.preview = Some(Preview { sample, pos: 0.0 });
            }
        }
    }

    fn discard(&mut self, garbage: Garbage) {
        if let Some(tx) = &self.garbage {
            match tx.try_send(garbage) {
                Ok(()) => {}
                // Nothing else to do with it; freeing here is the lesser evil.
                Err(TrySendError::Full(g)) | Err(TrySendError::Disconnected(g)) => drop(g),
            }
        }
    }

    /// Points voices at the new positions of their channels.
    fn project_changed(&mut self) {
        let project = &*self.project;
        for v in &mut self.voices {
            if !v.active {
                continue;
            }
            match project.channel_index(v.ch_id) {
                Some(ci) => v.ch_idx = ci,
                None => v.active = false,
            }
        }
    }

    fn release_sequenced(&mut self) {
        for v in &mut self.voices {
            if v.active && !v.live {
                v.force_release();
            }
        }
    }

    pub fn ticks_per_sample(&self) -> f64 {
        self.project.bpm as f64 * PPQ as f64 / 60.0 / self.sr as f64
    }

    fn loop_range(&self) -> (f64, f64) {
        if self.recording {
            return (0., f64::INFINITY);
        }
        let end = match self.mode {
            PlayMode::Pattern => self
                .project
                .pattern(self.pattern)
                .map(|p| p.len_ticks())
                .unwrap_or(BAR),
            PlayMode::Song => self.project.song_len().max(BAR),
        };
        (0.0, end as f64)
    }

    fn note_on(&mut self, ci: usize, key: u8, vel: f32, gate: Option<u32>, live: bool) {
        let Some(ch) = self.project.channels.get(ci) else {
            return;
        };
        if ch.muted && !live {
            return;
        }
        // A silent channel can jump straight to its gain; this avoids fading in the first note.
        if !self.voices.iter().any(|v| v.active && v.ch_idx == ci)
            && let Some(g) = self.channel_gain.get_mut(ci)
        {
            *g = channel_target(ch);
        }
        let inst = &ch.instrument;
        let mono = matches!(inst, Instrument::Synth(p) if p.mono)
            || matches!(inst, Instrument::Raw(p) if p.mono);
        if mono
            && let Some(v) = self
                .voices
                .iter_mut()
                .find(|v| v.active && v.ch_idx == ci && !v.released)
        {
            v.legato(key, vel, gate, live);
            return;
        }
        if mono || inst.is_drum() {
            for v in self
                .voices
                .iter_mut()
                .filter(|v| v.active && v.ch_idx == ci)
            {
                v.choke(self.sr);
            }
        }
        let index = self
            .voices
            .iter()
            .position(|v| !v.active)
            .unwrap_or_else(|| {
                // Steal the oldest voice, preferring released ones.
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| (!v.released, v.age))
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        self.age += 1;
        let start = NoteStart {
            ch_idx: ci,
            ch_id: ch.id,
            key,
            vel,
            gate,
            live,
            age: self.age,
            seed: self.rng.next_u32(),
        };
        self.voices[index].start(inst, start, self.sr);
    }

    fn render_block(&mut self, n: usize) {
        for t in &mut self.tracks {
            t.l[..n].fill(0.0);
            t.r[..n].fill(0.0);
        }

        self.events.clear();
        let tps = self.ticks_per_sample();
        if self.playing {
            self.collect_events(n, tps);
            self.events.sort_unstable_by_key(|e| e.offset);
        }

        let mut cursor = 0;
        for e in 0..self.events.len() {
            let ev = self.events[e];
            let offset = ev.offset.min(n);
            if offset > cursor {
                self.render_voices(cursor, offset);
                cursor = offset;
            }
            if ev.ch_idx == METRONOME {
                self.click.amp = 0.5;
                self.click.phase = 0.0;
                self.click.freq = if ev.key == 1 { 1500.0 } else { 1000.0 };
            } else {
                self.note_on(ev.ch_idx, ev.key, ev.vel, Some(ev.gate), false);
            }
        }
        if cursor < n {
            self.render_voices(cursor, n);
        }

        if self.playing {
            self.advance(n, tps);
        }
        self.mix(n);
    }

    fn collect_events(&mut self, n: usize, tps: f64) {
        let (loop_start, loop_end) = self.loop_range();
        let mut t0 = self.pos;
        let mut remaining = n as f64 * tps;
        let mut base: f64 = 0.0;
        for _ in 0..8 {
            if remaining <= 1e-9 {
                break;
            }
            if t0 >= loop_end {
                if !self.looping {
                    break;
                }
                t0 = loop_start;
            }
            let t1 = (t0 + remaining).min(loop_end);
            // Read takes by playhead position so seeking into a recording works too.
            let master = &mut self.tracks[0];
            let mut mix_take = |pattern: Id, start: f64, end: f64| {
                let Some(take) = self.project.pattern(pattern).and_then(|p| p.take.as_ref()) else {
                    return;
                };
                let sample = &take.0;
                let ratio = sample.sample_rate as f64 / self.sr as f64;
                let first = (base + (start - t0).max(0.) / tps).round() as usize;
                let last = (base + (end.min(t1) - t0) / tps).round() as usize;
                for i in first..last.min(n) {
                    let pos = ((t0 - start) / tps + i as f64 - base).max(0.) * ratio;
                    let j = pos as usize;
                    if j >= sample.len() {
                        break;
                    }
                    let k = (j + 1).min(sample.len() - 1);
                    let frac = pos.fract() as f32;
                    let read = |data: &[f32]| data[j] + (data[k] - data[j]) * frac;
                    master.l[i] += read(&sample.left);
                    master.r[i] += read(&sample.right);
                }
            };
            match self.mode {
                PlayMode::Pattern => mix_take(self.pattern, 0., loop_end),
                PlayMode::Song => {
                    for clip in &self.project.playlist.clips {
                        if (clip.start as f64) < t1
                            && clip.end() as f64 > t0
                            && !self.project.playlist.tracks[clip.track].muted
                        {
                            mix_take(clip.pattern, clip.start as f64, clip.end() as f64);
                        }
                    }
                }
            }
            collect_range(
                &mut self.events,
                &self.project,
                self.mode,
                self.pattern,
                self.metronome,
                Range {
                    t0,
                    t1,
                    base,
                    tps,
                    frames: n,
                },
            );
            let used = t1 - t0;
            remaining -= used;
            base += used / tps;
            t0 = t1;
        }
    }

    fn advance(&mut self, n: usize, tps: f64) {
        let (loop_start, loop_end) = self.loop_range();
        self.pos += n as f64 * tps;
        if self.pos >= loop_end {
            if self.looping {
                let len = loop_end - loop_start;
                self.pos = loop_start + (self.pos - loop_end) % len;
            } else {
                self.pos = loop_end;
                self.playing = false;
                self.finished = true;
            }
        }
    }

    fn render_voices(&mut self, from: usize, to: usize) {
        let len = to - from;
        if len == 0 {
            return;
        }
        let sr = self.sr;
        let smooth = self.smooth;
        let project = &*self.project;
        for (ci, ch) in project.channels.iter().enumerate() {
            let mut any = false;
            {
                let sl = &mut self.scratch_l[..len];
                let sr_ = &mut self.scratch_r[..len];
                for v in self.voices.iter_mut() {
                    if v.active && v.ch_idx == ci {
                        if !any {
                            sl.fill(0.0);
                            sr_.fill(0.0);
                            any = true;
                        }
                        v.render(&ch.instrument, sr, project.bpm, sl, sr_);
                    }
                }
                if let Instrument::Raw(p) = &ch.instrument
                    && let Some(bus) = self.raw.get(ci)
                {
                    any = bus.process(p, project.bpm, any, sl, sr_);
                }
            }
            let [target_l, target_r] = channel_target(ch);
            let Some(g) = self.channel_gain.get_mut(ci) else {
                continue;
            };
            if !any {
                *g = [target_l, target_r];
                continue;
            }
            let track = &mut self.tracks[ch.mixer_track.min(MIXER_TRACKS - 1)];
            let mut peak = 0.0f32;
            for i in 0..len {
                g[0] += (target_l - g[0]) * smooth;
                g[1] += (target_r - g[1]) * smooth;
                let l = self.scratch_l[i] * g[0];
                let r = self.scratch_r[i] * g[1];
                track.l[from + i] += l;
                track.r[from + i] += r;
                peak = peak.max(l.abs()).max(r.abs());
            }
            if let Some(cell) = self.shared.channel_peaks.get(ci) {
                store_peak(cell, peak);
            }
        }

        // Metronome and browser preview go straight to the master.
        let master = &mut self.tracks[0];
        if self.click.amp > 1e-4 {
            let decay = (-1.0 / (0.012 * sr)).exp();
            for i in from..to {
                let s = sin_cycles(self.click.phase) * self.click.amp;
                self.click.phase = wrap01(self.click.phase + self.click.freq / sr);
                self.click.amp *= decay;
                master.l[i] += s;
                master.r[i] += s;
            }
        }
        let mut preview_done = false;
        if let Some(p) = &mut self.preview {
            let s = &*p.sample;
            let step = s.sample_rate as f64 / sr as f64;
            for i in from..to {
                let idx = p.pos as usize;
                if idx >= s.len() {
                    break;
                }
                master.l[i] += s.left[idx] * 0.8;
                master.r[i] += s.right[idx] * 0.8;
                p.pos += step;
            }
            preview_done = p.pos as usize >= s.len();
        }
        if preview_done && let Some(old) = self.preview.take() {
            self.discard(Garbage::Sample(old.sample));
        }
    }

    fn mix(&mut self, n: usize) {
        let smooth = self.smooth;
        let project = &*self.project;
        let bpm = project.bpm;
        let any_solo = project.mixer.iter().skip(1).any(|t| t.solo);
        let (master, inserts) = self.tracks.split_at_mut(1);
        let master = &mut master[0];
        for (k, t) in inserts.iter_mut().enumerate() {
            let ti = k + 1;
            let Some(mt) = project.mixer.get(ti) else {
                continue;
            };
            t.fx.process(&mt.fx, &mut t.l[..n], &mut t.r[..n], bpm);
            let [target_l, target_r] = track_target(project, ti, any_solo);
            let mut peak = [0.0f32; 2];
            for i in 0..n {
                t.gain[0] += (target_l - t.gain[0]) * smooth;
                t.gain[1] += (target_r - t.gain[1]) * smooth;
                let l = t.l[i] * t.gain[0];
                let r = t.r[i] * t.gain[1];
                master.l[i] += l;
                master.r[i] += r;
                peak[0] = peak[0].max(l.abs());
                peak[1] = peak[1].max(r.abs());
            }
            store_peak(&self.shared.mixer_peaks[ti][0], peak[0]);
            store_peak(&self.shared.mixer_peaks[ti][1], peak[1]);
        }

        let mt = &project.mixer[0];
        master
            .fx
            .process(&mt.fx, &mut master.l[..n], &mut master.r[..n], bpm);
        let [target_l, target_r] = track_target(project, 0, false);
        let mut peak = [0.0f32; 2];
        let g = &mut self.master_gain;
        for i in 0..n {
            g[0] += (target_l - g[0]) * smooth;
            g[1] += (target_r - g[1]) * smooth;
            let mut l = master.l[i] * g[0];
            let mut r = master.r[i] * g[1];
            if !l.is_finite() {
                l = 0.0;
            }
            if !r.is_finite() {
                r = 0.0;
            }
            peak[0] = peak[0].max(l.abs());
            peak[1] = peak[1].max(r.abs());
            self.out_l[i] = l.clamp(-1.0, 1.0);
            self.out_r[i] = r.clamp(-1.0, 1.0);
        }
        store_peak(&self.shared.mixer_peaks[0][0], peak[0]);
        store_peak(&self.shared.mixer_peaks[0][1], peak[1]);
    }

    #[cfg(test)]
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }
}

fn channel_target(ch: &Channel) -> [f32; 2] {
    if ch.muted {
        return [0.0; 2];
    }
    let (l, r) = pan_gains(ch.pan);
    [l * ch.volume, r * ch.volume]
}

/// Fader and pan gains of a mixer track. Solo only applies to inserts.
fn track_target(project: &Project, ti: usize, any_solo: bool) -> [f32; 2] {
    let Some(mt) = project.mixer.get(ti) else {
        return [0.0; 2];
    };
    let audible = !mt.muted && (ti == 0 || !any_solo || mt.solo);
    if !audible {
        return [0.0; 2];
    }
    let g = fader_gain(mt.volume);
    let (l, r) = pan_gains(mt.pan);
    [l * g, r * g]
}

#[derive(Clone, Copy)]
struct Range {
    /// Ticks covered, [t0, t1).
    t0: f64,
    t1: f64,
    /// Sample offset of t0 in the block.
    base: f64,
    tps: f64,
    frames: usize,
}

impl Range {
    fn offset(&self, tick: f64) -> usize {
        ((self.base + (tick - self.t0) / self.tps) as usize).min(self.frames.saturating_sub(1))
    }
}

/// Start of a note, with swing applied to every other 16th.
fn swung(start: u32, swing: f32) -> f64 {
    if swing > 0.0 && start % (2 * STEP) == STEP {
        start as f64 + swing as f64 * STEP as f64 * 0.5
    } else {
        start as f64
    }
}

fn collect_range(
    events: &mut Vec<SeqEvent>,
    project: &Project,
    mode: PlayMode,
    pattern: Id,
    metronome: bool,
    range: Range,
) {
    if metronome {
        let first = (range.t0 / PPQ as f64).ceil() as u64;
        let mut beat = first;
        while (beat * PPQ as u64) as f64 >= range.t0 && ((beat * PPQ as u64) as f64) < range.t1 {
            if events.len() < events.capacity() {
                let tick = (beat * PPQ as u64) as f64;
                let downbeat = (beat * PPQ as u64).is_multiple_of(BAR as u64);
                events.push(SeqEvent {
                    offset: range.offset(tick),
                    ch_idx: METRONOME,
                    key: downbeat as u8,
                    vel: 1.0,
                    gate: 1,
                });
            }
            beat += 1;
        }
    }
    match mode {
        PlayMode::Pattern => {
            if let Some(pat) = project.pattern(pattern) {
                push_pattern(
                    events,
                    project,
                    pat,
                    0.0,
                    range.t0,
                    range.t1,
                    f64::INFINITY,
                    &range,
                );
            }
        }
        PlayMode::Song => {
            for clip in &project.playlist.clips {
                if project
                    .playlist
                    .tracks
                    .get(clip.track)
                    .is_some_and(|t| t.muted)
                {
                    continue;
                }
                let start = clip.start as f64;
                let end = clip.end() as f64;
                let a = range.t0.max(start);
                let b = range.t1.min(end);
                if a >= b {
                    continue;
                }
                let Some(pat) = project.pattern(clip.pattern) else {
                    continue;
                };
                let plen = pat.len_ticks() as f64;
                // The pattern repeats inside the clip; visit the repeats that overlap [a, b).
                // Swing can push a note a little past its repeat, so look one repeat back.
                let k0 = (((a - start) / plen).floor() as i64 - 1).max(0);
                let k1 = ((b - start) / plen).ceil() as i64;
                for k in k0..k1 {
                    let origin = start + k as f64 * plen;
                    push_pattern(events, project, pat, origin, a, b, end, &range);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_pattern(
    events: &mut Vec<SeqEvent>,
    project: &Project,
    pat: &Pattern,
    origin: f64,
    a: f64,
    b: f64,
    clip_end: f64,
    range: &Range,
) {
    let plen = pat.len_ticks();
    for (ch_id, notes) in &pat.notes {
        let Some(ci) = project.channel_index(*ch_id) else {
            continue;
        };
        if project.channels[ci].muted {
            continue;
        }
        for note in notes {
            if note.start >= plen {
                continue;
            }
            let t = origin + swung(note.start, project.swing);
            if t < a || t >= b {
                continue;
            }
            let end = (t + note.len as f64).min(clip_end);
            let gate = ((end - t) / range.tps).max(1.0) as u32;
            if events.len() < events.capacity() {
                events.push(SeqEvent {
                    offset: range.offset(t),
                    ch_idx: ci,
                    key: note.key,
                    vel: note.vel,
                    gate,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::*;
    use crate::sample::SampleData;

    fn render(engine: &mut Engine, seconds: f32) -> Vec<f32> {
        let frames = (seconds * engine.sr) as usize;
        let mut out = vec![0.0; frames * 2];
        for chunk in out.chunks_mut(256 * 2) {
            engine.process_interleaved(chunk, 2);
        }
        out
    }

    fn engine_for(project: Project) -> Engine {
        Engine::new(48_000.0, project, Arc::new(Shared::new()), None, None)
    }

    #[test]
    fn recorded_take_reloads_at_playhead_and_respects_track_mute() {
        let path = std::env::temp_dir().join(format!("mozart-record-test-{}", std::process::id()));
        let mut w = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 24000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..12000 {
            w.write_sample(0.25f32).unwrap();
        }
        w.finalize().unwrap();
        let mut p = Project::empty();
        p.bpm = 120.;
        p.add_recording(path.clone(), PPQ).unwrap();
        let mut p: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert!(p.load_samples().is_empty());
        std::fs::remove_file(path).unwrap();
        for muted in [false, true] {
            p.playlist.tracks[0].muted = muted;
            let mut e = engine_for(p.clone());
            e.apply(Command::SetMode(PlayMode::Song));
            e.apply(Command::Play);
            let out = render(&mut e, 1.1);
            assert!(out[..48000].iter().all(|s| s.abs() < 0.0001));
            assert_eq!(out[60000] > 0.01, !muted);
            assert!(out[97000].abs() < 0.0001);
        }
    }

    #[test]
    fn demo_song_renders_cleanly() {
        let mut e = engine_for(Project::demo());
        e.apply(Command::Play);
        let out = render(&mut e, 34.0);
        assert!(out.iter().all(|s| s.is_finite()));
        let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
        println!("peak {peak} rms {rms}");
        assert!(peak > 0.1 && peak <= 1.0, "peak {peak}");
        assert!(rms > 0.02, "rms {rms}");
    }

    #[test]
    fn every_instrument_makes_sound() {
        for kind in InstrumentKind::ALL {
            if kind == InstrumentKind::Sampler {
                continue;
            }
            let mut p = Project::default();
            let id = p.add_channel(kind.default_instrument(), kind.name());
            let pat = p.patterns[0].id;
            p.pattern_mut(pat).unwrap().notes.insert(
                id,
                vec![Note {
                    start: 0,
                    len: PPQ,
                    key: 60,
                    vel: 0.8,
                }],
            );
            let mut e = engine_for(p);
            e.apply(Command::SetMode(PlayMode::Pattern));
            e.apply(Command::SetPattern(pat));
            e.apply(Command::Play);
            let out = render(&mut e, 0.4);
            let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(out.iter().all(|s| s.is_finite()), "{kind:?} produced NaN");
            assert!(peak > 0.05, "{kind:?} is silent (peak {peak})");
        }
    }

    #[test]
    fn notes_start_on_time() {
        let mut p = Project::default();
        let id = p.add_channel(InstrumentKind::Kick.default_instrument(), "Kick");
        p.channels[0].volume = 1.0;
        let pat = p.patterns[0].id;
        p.bpm = 120.0;
        // A hit on beat 3 of the bar: 1 second in at 120 BPM.
        p.pattern_mut(pat).unwrap().notes.insert(
            id,
            vec![Note {
                start: 2 * PPQ,
                len: STEP,
                key: 60,
                vel: 1.0,
            }],
        );
        let mut e = engine_for(p);
        e.apply(Command::SetMode(PlayMode::Pattern));
        e.apply(Command::SetPattern(pat));
        e.apply(Command::Play);
        let out = render(&mut e, 1.2);
        let first = out.iter().position(|s| s.abs() > 1e-3).unwrap() / 2;
        assert!(
            (first as i64 - 48_000).abs() <= 2,
            "first sound at frame {first}"
        );
    }

    #[test]
    fn song_mode_loops_patterns_inside_clips() {
        let mut p = Project::default();
        let id = p.add_channel(InstrumentKind::Kick.default_instrument(), "Kick");
        let pat = p.patterns[0].id;
        p.bpm = 120.0;
        p.pattern_mut(pat).unwrap().notes.insert(
            id,
            vec![Note {
                start: 0,
                len: STEP,
                key: 60,
                vel: 1.0,
            }],
        );
        // One bar pattern in a two bar clip that starts at bar 2: hits at 2 s and 4 s.
        p.playlist.clips.push(Clip {
            pattern: pat,
            track: 0,
            start: BAR,
            len: 2 * BAR,
        });
        let mut e = engine_for(p);
        e.apply(Command::Play);
        let out = render(&mut e, 5.5);
        let frame_level = |f: usize| out[f * 2].abs();
        assert!((0..95_000).all(|f| frame_level(f) < 1e-6));
        assert!((96_000..96_500).any(|f| frame_level(f) > 1e-3));
        assert!((192_000..192_500).any(|f| frame_level(f) > 1e-3));
    }

    #[test]
    fn live_notes_play_and_stop() {
        let mut p = Project::default();
        let id = p.add_channel(InstrumentKind::Synth.default_instrument(), "Synth");
        let mut e = engine_for(p);
        e.apply(Command::NoteOn {
            channel: id,
            key: 60,
            vel: 1.0,
        });
        let out = render(&mut e, 0.2);
        assert!(out.iter().any(|s| s.abs() > 0.05));
        e.apply(Command::NoteOff {
            channel: id,
            key: 60,
        });
        render(&mut e, 2.0);
        assert_eq!(e.active_voices(), 0);
    }

    #[test]
    fn presets_play_cleanly_and_stop() {
        let mut instruments: Vec<(String, Instrument)> = Vec::new();
        for (name, p) in crate::presets::synth_presets() {
            instruments.push((format!("synth {name}"), Instrument::Synth(p)));
        }
        for (name, p) in crate::presets::raw_presets() {
            instruments.push((format!("raw {name}"), Instrument::Raw(p)));
        }
        for (name, p) in crate::presets::fm_presets() {
            instruments.push((format!("fm {name}"), Instrument::Fm(p)));
        }
        for (name, p) in crate::presets::pluck_presets() {
            instruments.push((format!("pluck {name}"), Instrument::Pluck(p)));
        }
        for (name, inst) in instruments {
            let mut p = Project::default();
            let id = p.add_channel(inst, &name);
            let mut e = engine_for(p);
            for key in [48, 60, 64, 67] {
                e.apply(Command::NoteOn {
                    channel: id,
                    key,
                    vel: 1.0,
                });
            }
            let out = render(&mut e, 0.6);
            let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(out.iter().all(|s| s.is_finite()), "{name}: NaN");
            assert!(peak > 0.02, "{name}: silent ({peak})");
            for key in [48, 60, 64, 67] {
                e.apply(Command::NoteOff { channel: id, key });
            }
            render(&mut e, 4.0);
            assert_eq!(
                e.active_voices(),
                0,
                "{name}: voices still sounding after release"
            );
        }
    }

    /// Pitch of a mono signal by autocorrelation, in Hz.
    fn detect_pitch(signal: &[f32], sr: f32) -> f32 {
        let window = &signal[..4096];
        let corr = |lag: usize| -> f32 {
            window[..4096 - lag]
                .iter()
                .zip(&window[lag..])
                .map(|(a, b)| a * b)
                .sum()
        };
        let (lo, hi) = ((sr / 2000.0) as usize, (sr / 60.0) as usize);
        let values: Vec<f32> = (lo..=hi).map(corr).collect();
        // The first peak that is nearly as high as the best one is the period.
        let best = values.iter().cloned().fold(f32::MIN, f32::max);
        let i = (1..values.len() - 1)
            .find(|&i| {
                values[i] > 0.9 * best && values[i] >= values[i - 1] && values[i] >= values[i + 1]
            })
            .unwrap();
        let (a, b, c) = (values[i - 1], values[i], values[i + 1]);
        let shift = 0.5 * (a - c) / (a - 2.0 * b + c);
        sr / ((lo + i) as f32 + shift)
    }

    #[test]
    fn raw_is_stereo_and_keeps_echoes_across_edits() {
        let mut p = Project {
            bpm: 120.0,
            ..Project::default()
        };
        let patch = RawParams {
            amp_env: Adsr::new(0.001, 0.1, 0.9, 0.02),
            reverb: 0.0,
            chorus: 0.0,
            delay: 0.6,
            echo_beats: 0.5,
            ..RawParams::default()
        };
        let id = p.add_channel(Instrument::Raw(patch), "Raw");
        let mut e = engine_for(p.clone());
        e.apply(Command::NoteOn {
            channel: id,
            key: 64,
            vel: 1.0,
        });
        let start = render(&mut e, 0.07);
        let side = start
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| (s[0] - s[1]).abs())
            .sum::<f32>();
        assert!(side > 10.0);
        e.apply(Command::NoteOff {
            channel: id,
            key: 64,
        });
        render(&mut e, 0.10);
        assert_eq!(e.active_voices(), 0);
        p.add_channel(InstrumentKind::Raw.default_instrument(), "Second");
        p.channels.swap(0, 1);
        let buses = super::super::raw::Buses::prepare(&p, e.sr, &[id]);
        e.apply(Command::Project(Box::new(p), buses));
        assert!(render(&mut e, 0.055).iter().all(|x| x.abs() < 0.001));
        let echo = render(&mut e, 0.09);
        assert!(echo.as_chunks::<2>().0.iter().any(|s| s[0].abs() > 0.025));
        assert!(echo.as_chunks::<2>().0.iter().all(|s| s[1].abs() < 0.001));
    }

    #[test]
    fn instruments_are_in_tune() {
        let cases = [
            ("synth", InstrumentKind::Synth.default_instrument()),
            (
                "raw",
                Instrument::Raw(RawParams {
                    a: RawOsc {
                        voices: 1,
                        ..RawOsc::default()
                    },
                    b: RawOsc {
                        level: 0.0,
                        ..RawOsc::default()
                    },
                    punch: 0.0,
                    sub: 0.0,
                    noise: 0.0,
                    chorus: 0.0,
                    ..RawParams::default()
                }),
            ),
            ("fm", crate::presets::fm_preset("E.Piano")),
            ("pluck", InstrumentKind::Pluck.default_instrument()),
            (
                "pluck bright",
                Instrument::Pluck(crate::presets::pluck_presets()[3].1.clone()),
            ),
            (
                "pluck muted",
                Instrument::Pluck(crate::presets::pluck_presets()[2].1.clone()),
            ),
        ];
        for key in [45u8, 69, 81] {
            let expected = 440.0 * ((key as f32 - 69.0) / 12.0).exp2();
            for (name, inst) in &cases {
                let mut p = Project::default();
                let id = p.add_channel(inst.clone(), name);
                let mut e = engine_for(p);
                e.apply(Command::NoteOn {
                    channel: id,
                    key,
                    vel: 1.0,
                });
                let out = render(&mut e, 0.3);
                let mono: Vec<f32> = out.chunks(2).skip(2400).map(|f| f[0]).collect();
                let hz = detect_pitch(&mono, 48_000.0);
                let cents = 1200.0 * (hz / expected).log2();
                println!("{name:>12} key {key}: {hz:8.2} Hz ({cents:+.2} cents)");
                assert!(
                    cents.abs() < 8.0,
                    "{name} key {key}: {hz:.2} Hz, expected {expected:.2} ({cents:+.1} cents)"
                );
            }
        }
    }

    #[test]
    fn mono_synth_glides_on_one_voice() {
        let mut p = Project::default();
        let id = p.add_channel(crate::presets::synth_preset("Acid"), "Acid");
        let pat = p.patterns[0].id;
        // Overlapping notes: the second starts before the first ends.
        p.pattern_mut(pat).unwrap().notes.insert(
            id,
            vec![
                Note {
                    start: 0,
                    len: 2 * STEP,
                    key: 48,
                    vel: 1.0,
                },
                Note {
                    start: STEP,
                    len: 2 * STEP,
                    key: 60,
                    vel: 1.0,
                },
            ],
        );
        let mut e = engine_for(p);
        e.apply(Command::SetMode(PlayMode::Pattern));
        e.apply(Command::SetPattern(pat));
        e.apply(Command::Play);
        let frames_per_step = (STEP as f64 / e.ticks_per_sample()) as usize;
        let mut out = vec![0.0; (frames_per_step + 2048) * 2];
        e.process_interleaved(&mut out, 2);
        assert_eq!(e.active_voices(), 1);
    }

    #[test]
    fn sampler_follows_the_key() {
        let sr = 48_000.0;
        let len = 4800;
        let left: Vec<f32> = (0..len).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let sample = Arc::new(SampleData {
            name: "sine".into(),
            sample_rate: 48_000,
            right: left.clone(),
            left,
        });
        let params = SamplerParams {
            sample: Some(SampleRef(sample)),
            env: Adsr::new(0.0005, 0.1, 1.0, 0.001),
            ..Default::default()
        };
        let audible_frames = |key: u8| {
            let mut p = Project::default();
            let id = p.add_channel(Instrument::Sampler(params.clone()), "s");
            let mut e = Engine::new(sr, p, Arc::new(Shared::new()), None, None);
            e.apply(Command::NoteOn {
                channel: id,
                key,
                vel: 1.0,
            });
            let out = render(&mut e, 0.3);
            out.chunks(2).rposition(|f| f[0].abs() > 1e-4).unwrap_or(0)
        };
        let root = audible_frames(60) as i64;
        let octave_up = audible_frames(72) as i64;
        assert!((root - 4800).abs() < 40, "root plays {root} frames");
        assert!(
            (octave_up - 2400).abs() < 40,
            "octave up plays {octave_up} frames"
        );
    }
}
