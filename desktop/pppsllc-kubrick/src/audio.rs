//! Timeline audio: the mixer (shared by playback and export) and the output device.

use crate::decode::AudioDecoder;
use crate::model::{Clip, ClipSource, Id, Project, Track, TrackKind};
use anyhow::{Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

struct Entry {
    path: PathBuf,
    dec: Option<AudioDecoder>,
    used: u64,
    /// Low-pass filter memory: two stages for each channel.
    filter: [[f32; 2]; 2],
}

/// Mixes all audio tracks of a project into interleaved stereo at a fixed rate.
pub struct Mixer {
    rate: u32,
    decoders: HashMap<Id, Entry>,
    tick: u64,
    scratch: Vec<f32>,
}

impl Mixer {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            decoders: HashMap::new(),
            tick: 0,
            scratch: Vec::new(),
        }
    }

    fn decoder(&mut self, clip: Id, path: &Path) -> Option<&mut AudioDecoder> {
        let tick = self.tick;
        let rate = self.rate;
        let e = self.decoders.entry(clip).or_insert_with(|| Entry {
            path: path.to_path_buf(),
            dec: None,
            used: 0,
            filter: [[0.0; 2]; 2],
        });
        if e.path != path || (e.dec.is_none() && (e.used == 0 || tick.is_multiple_of(100))) {
            // Also retried now and then: the file may still be syncing.
            e.path = path.to_path_buf();
            e.dec = AudioDecoder::open(path, rate).ok();
        }
        e.used = tick.max(1);
        e.dec.as_mut()
    }

    fn evict(&mut self) {
        let tick = self.tick;
        self.decoders
            .retain(|_, e| tick.saturating_sub(e.used) < 400);
    }

    /// Mixes timeline samples `[pos, pos + out.len()/2)` into `out`.
    pub fn mix(&mut self, project: &Project, pos: i64, out: &mut [f32]) {
        self.tick += 1;
        self.mix_tracks(project, &project.tracks, pos, out);
        if self.tick.is_multiple_of(64) {
            self.evict();
        }
    }

    fn mix_tracks(&mut self, project: &Project, tracks: &[Track], pos: i64, out: &mut [f32]) {
        out.fill(0.0);
        let n = (out.len() / 2) as i64;
        let fps = project.fps();
        let rate = self.rate as f64;
        let fpsf = fps.as_f64();
        let to_sample = |frame: i64| (fps.secs(frame) * rate).round() as i64;
        let (b0, b1) = (pos, pos + n);
        for track in tracks.iter().filter(|t| t.kind == TrackKind::Audio) {
            if !track.enabled {
                continue;
            }
            for ci in 0..track.clips.len() {
                let clip = &track.clips[ci];
                let tr_in = clip
                    .transition_in
                    .filter(|_| track.prev_adjacent(ci).is_some());
                let tr_out = track.next_adjacent(ci).and_then(|n| n.transition_in);
                let s_frame = clip.start - tr_in.map(|t| t.before()).unwrap_or(0);
                let e_frame = clip.end() + tr_out.map(|t| t.after()).unwrap_or(0);
                let (cs, ce) = (to_sample(s_frame), to_sample(e_frame));
                if ce <= b0 || cs >= b1 {
                    continue;
                }
                let from = b0.max(cs);
                let to = b1.min(ce);
                let len = (to - from) as usize;
                let media_pos =
                    (fps.secs(clip.offset) * rate).round() as i64 + (from - to_sample(clip.start));
                let mut scratch = std::mem::take(&mut self.scratch);
                scratch.resize(len * 2, 0.0);
                let ok = if let ClipSource::Timeline { id } = clip.source {
                    let Some(child) = project.timelines.get(&id) else {
                        continue;
                    };
                    self.mix_tracks(project, &child.tracks, media_pos, &mut scratch);
                    true
                } else if let Some((rel, info)) = project.clip_media(clip) {
                    info.has_audio
                        && self
                            .decoder(clip.id, &project.media_path(rel))
                            .is_some_and(|dec| {
                                read_at_speed(
                                    dec,
                                    clip,
                                    info.duration,
                                    rate,
                                    media_pos,
                                    &mut scratch,
                                )
                                .is_ok()
                            })
                } else {
                    false
                };
                if ok {
                    let low_pass = &clip.props.low_pass;
                    if !low_pass.is_zero()
                        && let Some(e) = self.decoders.get_mut(&clip.id)
                    {
                        let tf = from as f64 / rate * fpsf;
                        let hz = low_pass.at(clip.local(tf)) as f64;
                        if hz > 0.0 {
                            low_pass_filter(&mut scratch, &mut e.filter, hz, rate);
                        }
                    }
                    let base = (from - b0) as usize;
                    let volume = &clip.props.volume;
                    let constant = (!volume.is_animated()).then_some(volume.value);
                    for i in 0..len {
                        let tf = (from + i as i64) as f64 / rate * fpsf;
                        let v = constant.unwrap_or_else(|| volume.at(clip.local(tf)).max(0.0));
                        let mut g = v * clip.fade_gain(tf);
                        if let Some(tr) = tr_in {
                            let a = (tf - (clip.start - tr.before()) as f64) / tr.duration as f64;
                            g *= a.clamp(0.0, 1.0) as f32;
                        }
                        if let Some(tr) = tr_out {
                            let b = ((clip.end() + tr.after()) as f64 - tf) / tr.duration as f64;
                            g *= b.clamp(0.0, 1.0) as f32;
                        }
                        out[2 * (base + i)] += scratch[2 * i] * g;
                        out[2 * (base + i) + 1] += scratch[2 * i + 1] * g;
                    }
                }
                self.scratch = scratch;
            }
        }
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
    }

    /// Opens and positions decoders for clips starting soon so playback doesn't stall at cuts.
    pub fn prefetch(&mut self, project: &Project, pos: i64, horizon: i64) {
        let fps = project.fps();
        let rate = self.rate as f64;
        let mut todo = Vec::new();
        for ti in project.tracks_of(TrackKind::Audio) {
            let track = &project.tracks[ti];
            if !track.enabled {
                continue;
            }
            for clip in &track.clips {
                let Some(rel) = clip.media() else { continue };
                let lead = clip.transition_in.map(|t| t.before()).unwrap_or(0);
                let start = (fps.secs(clip.start - lead) * rate).round() as i64;
                if start > pos && start <= pos + horizon && !self.decoders.contains_key(&clip.id) {
                    let secs = fps.secs(clip.offset - lead);
                    let secs = match project.clip_media(clip) {
                        Some((_, info)) => clip.media_secs(secs, info.duration),
                        None => secs,
                    };
                    let media = (secs * rate).round() as i64;
                    todo.push((clip.id, project.media_path(rel), media));
                }
            }
        }
        for (clip, path, media) in todo.into_iter().take(2) {
            let mut tmp = [0f32; 2];
            if let Some(dec) = self.decoder(clip, &path) {
                let _ = dec.read(media.max(0), &mut tmp);
            }
        }
    }
}

/// Reads a clip's sound from content sample `pos`. Other speeds play like a tape: faster is
/// higher, and a negative speed plays backwards.
fn read_at_speed(
    dec: &mut AudioDecoder,
    clip: &Clip,
    duration: f64,
    rate: f64,
    pos: i64,
    out: &mut [f32],
) -> Result<()> {
    if clip.speed == 1.0 {
        return dec.read(pos, out);
    }
    let n = out.len() / 2;
    let at = |i: usize| clip.media_secs((pos + i as i64) as f64 / rate, duration) * rate;
    let (a, b) = (at(0), at(n.saturating_sub(1)));
    let first = a.min(b).floor() as i64;
    let len = (a.max(b).floor() as i64 - first + 2) as usize;
    let mut src = vec![0f32; len * 2];
    dec.read(first, &mut src)?;
    for i in 0..n {
        let p = at(i) - first as f64;
        let k = (p.floor().max(0.0) as usize).min(len - 2);
        let f = (p - k as f64) as f32;
        for ch in 0..2 {
            out[2 * i + ch] = src[2 * k + ch] * (1.0 - f) + src[2 * k + 2 + ch] * f;
        }
    }
    Ok(())
}

/// Two one-pole stages (12 dB per octave).
fn low_pass_filter(buf: &mut [f32], state: &mut [[f32; 2]; 2], hz: f64, rate: f64) {
    let k = (1.0 - (-std::f64::consts::TAU * hz / rate).exp()) as f32;
    for (i, s) in buf.iter_mut().enumerate() {
        let [a, b] = &mut state[i % 2];
        *a += (*s - *a) * k;
        *b += (*a - *b) * k;
        *s = *b;
    }
}

// ---------------------------------------------------------------------------------------------
// Output device

/// State shared between the audio thread and the device callback.
pub struct OutputShared {
    pub queue: Mutex<VecDeque<f32>>,
    /// Stereo frames played since playback started.
    pub played: AtomicU64,
    pub playing: AtomicBool,
}

pub struct AudioOutput {
    _stream: cpal::Stream,
    pub rate: u32,
    pub shared: Arc<OutputShared>,
}

impl AudioOutput {
    pub fn open() -> Result<Self> {
        let host = cpal::default_host();
        let dev = host
            .default_output_device()
            .ok_or_else(|| anyhow!("no audio output device"))?;
        let def = dev.default_output_config()?;
        let rate = def.sample_rate();
        let channels = def.channels() as usize;
        let config = cpal::StreamConfig {
            channels: def.channels(),
            sample_rate: rate,
            buffer_size: cpal::BufferSize::Default,
        };
        let shared = Arc::new(OutputShared {
            queue: Mutex::new(VecDeque::with_capacity(rate as usize)),
            played: AtomicU64::new(0),
            playing: AtomicBool::new(false),
        });
        let stream = match def.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&dev, config, shared.clone(), channels)?,
            cpal::SampleFormat::I16 => build::<i16>(&dev, config, shared.clone(), channels)?,
            cpal::SampleFormat::U16 => build::<u16>(&dev, config, shared.clone(), channels)?,
            cpal::SampleFormat::I32 => build::<i32>(&dev, config, shared.clone(), channels)?,
            f => return Err(anyhow!("unsupported sample format {f:?}")),
        };
        stream.play()?;
        Ok(Self {
            _stream: stream,
            rate,
            shared,
        })
    }
}

fn build<T>(
    dev: &cpal::Device,
    config: cpal::StreamConfig,
    shared: Arc<OutputShared>,
    channels: usize,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let stream = dev.build_output_stream::<T, _, _>(
        config,
        move |data: &mut [T], _| {
            let frames = data.len() / channels.max(1);
            let mut played = 0u64;
            {
                let mut q = shared.queue.lock();
                if shared.playing.load(Ordering::Acquire) {
                    for f in 0..frames {
                        if q.len() < 2 {
                            break;
                        }
                        let l = q.pop_front().unwrap_or(0.0);
                        let r = q.pop_front().unwrap_or(0.0);
                        let frame = &mut data[f * channels..(f + 1) * channels];
                        if channels == 1 {
                            frame[0] = T::from_sample((l + r) * 0.5);
                        } else {
                            frame[0] = T::from_sample(l);
                            frame[1] = T::from_sample(r);
                            for s in &mut frame[2..] {
                                *s = T::EQUILIBRIUM;
                            }
                        }
                        played += 1;
                    }
                    shared.played.fetch_add(played, Ordering::Release);
                }
            }
            for s in &mut data[played as usize * channels..] {
                *s = T::EQUILIBRIUM;
            }
        },
        |err| eprintln!("audio output error: {err}"),
        None,
    )?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Anim, Transition, TransitionKind};
    use crate::testutil;

    fn tone_project() -> (Project, Vec<Id>) {
        let (mut p, rels) = testutil::project_with(&[testutil::tone()]);
        let a1 = p.tracks_of(TrackKind::Audio)[0];
        let ids = p.place_media(&rels[0], 0, None, Some(a1));
        (p, ids)
    }

    fn peak(buf: &[f32]) -> f32 {
        buf.iter().fold(0f32, |a, s| a.max(s.abs()))
    }

    #[test]
    fn nested_audio_survives_reload_and_parent_gain() {
        let (mut p, ids) = tone_project();
        let made = p.nest(&ids.into_iter().collect()).unwrap();
        p.clip_mut(made[0]).unwrap().props.volume = Anim::constant(0.5);
        let p = Project::from_json(&p.to_json(), &p.root).unwrap();
        assert!(crate::export::has_audio(&p));
        let mut buf = vec![0.; 9600];
        Mixer::new(48000).mix(&p, 24000, &mut buf);
        assert!((peak(&buf) - 0.0625).abs() < 0.01);
    }

    #[test]
    fn mixes_with_volume_fades_and_crossfades() {
        let (mut p, ids) = tone_project();
        let mut m = Mixer::new(48000);
        let mut buf = vec![0f32; 4800 * 2];
        m.mix(&p, 24000, &mut buf);
        assert!((peak(&buf) - 0.125).abs() < 0.01, "{}", peak(&buf));
        p.clip_mut(ids[0]).unwrap().props.volume = Anim::constant(0.5);
        m.mix(&p, 24000, &mut buf);
        assert!((peak(&buf) - 0.0625).abs() < 0.01, "{}", peak(&buf));
        // Fade in: the first frames are near silent.
        p.clip_mut(ids[0]).unwrap().props.volume = Anim::constant(1.0);
        p.clip_mut(ids[0]).unwrap().props.fade_in = 15;
        m.mix(&p, 0, &mut buf[..480 * 2]);
        assert!(peak(&buf[..480 * 2]) < 0.02, "{}", peak(&buf[..480 * 2]));
        // Split + cross-fade keeps a continuous level through the cut.
        p.clip_mut(ids[0]).unwrap().props.fade_in = 0;
        let right = p.split_clips(&ids, 30)[0];
        p.clip_mut(right).unwrap().transition_in = Some(Transition {
            kind: TransitionKind::CrossDissolve,
            duration: 10,
        });
        p.validate();
        m.mix(&p, 48000 - 4800, &mut buf);
        assert!((peak(&buf) - 0.125).abs() < 0.015, "{}", peak(&buf));
        // Muted track is silent.
        let a1 = p.tracks_of(TrackKind::Audio)[0];
        p.tracks[a1].enabled = false;
        m.mix(&p, 24000, &mut buf);
        assert!(buf.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn volume_keyframes_duck_the_level() {
        let (mut p, ids) = tone_project();
        // Full level until frame 15, down to a quarter by frame 30 (30 fps project).
        let vol = &mut p.clip_mut(ids[0]).unwrap().props.volume;
        vol.toggle_key(15);
        vol.toggle_key(30);
        vol.set(30, 0.25);
        let mut m = Mixer::new(48000);
        let mut buf = vec![0f32; 4800 * 2];
        m.mix(&p, 0, &mut buf);
        assert!(
            (peak(&buf) - 0.125).abs() < 0.01,
            "before the ramp: {}",
            peak(&buf)
        );
        m.mix(&p, 48000 + 4800, &mut buf);
        assert!(
            (peak(&buf) - 0.125 / 4.0).abs() < 0.005,
            "after the ramp: {}",
            peak(&buf)
        );
        // Half way down the ramp (frame 22.5 = 36000 samples).
        let mut short = vec![0f32; 96 * 2];
        m.mix(&p, 36000 - 48, &mut short);
        let expected = 0.125 * (1.0 - 0.75 * 0.5);
        assert!(
            (peak(&short) - expected).abs() < 0.01,
            "{} vs {expected}",
            peak(&short)
        );
    }
}
