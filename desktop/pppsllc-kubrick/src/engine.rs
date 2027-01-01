//! Preview engine: a render thread that composites timeline frames for the viewer, and an
//! audio thread that mixes ahead into the output device. Audio drives the playback clock.

use crate::audio::{AudioOutput, Mixer, OutputShared};
use crate::decode::{ScaleQuality, VideoDecoder};
use crate::model::{Clip, Id, Project, TrackKind};
use crate::render::{Compositor, Fetched, FrameProvider};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------------------------
// Decoder pool

struct DecEntry {
    path: PathBuf,
    dec: Option<VideoDecoder>,
    used: u64,
    /// When opening last failed, and whether the file was missing then.
    failed: Option<(Instant, bool)>,
}

/// One decoder per clip, so clips of the same file on different tracks don't fight over
/// the read position.
pub struct DecoderPool {
    entries: HashMap<Id, DecEntry>,
    tick: u64,
    threads: usize,
    quality: ScaleQuality,
    max: usize,
}

impl DecoderPool {
    pub fn new(threads: usize, quality: ScaleQuality, max: usize) -> Self {
        Self {
            entries: HashMap::new(),
            tick: 0,
            threads,
            quality,
            max,
        }
    }

    fn evict(&mut self) {
        while self.entries.len() > self.max {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.used)
                .map(|(k, _)| *k);
            match oldest {
                Some(k) => {
                    self.entries.remove(&k);
                }
                None => break,
            }
        }
    }
}

impl FrameProvider for DecoderPool {
    fn video_frame(&mut self, clip: &Clip, path: &Path, secs: f64, w: u32, h: u32) -> Fetched {
        self.tick += 1;
        let tick = self.tick;
        let (threads, quality) = (self.threads, self.quality);
        let e = self.entries.entry(clip.id).or_insert_with(|| DecEntry {
            path: path.to_path_buf(),
            dec: None,
            used: 0,
            failed: None,
        });
        if e.path != path {
            *e = DecEntry {
                path: path.to_path_buf(),
                dec: None,
                used: 0,
                failed: None,
            };
        }
        // A file that is still syncing shows up later: try again every couple of seconds.
        if e.dec.is_none()
            && e.failed
                .is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(2))
        {
            match VideoDecoder::open(path, threads, quality) {
                Ok(d) => {
                    e.dec = Some(d);
                    e.failed = None;
                }
                Err(_) => e.failed = Some((Instant::now(), !path.exists())),
            }
        }
        e.used = tick;
        let out = match (&mut e.dec, e.failed) {
            (Some(d), _) => match d.frame_at(secs, w, h) {
                Ok(Some(f)) => Fetched::Frame(f),
                _ => Fetched::Nothing,
            },
            (None, Some((_, true))) => Fetched::Offline,
            _ => Fetched::Nothing,
        };
        if self.entries.len() > self.max {
            self.evict();
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Clock

pub struct Clock {
    playing: AtomicBool,
    start_frame: AtomicI64,
    /// Fallback when there is no audio device.
    started: Mutex<Instant>,
    output: Option<Arc<OutputShared>>,
    rate: u32,
}

impl Clock {
    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }

    /// Current playback position in timeline frames.
    pub fn frame(&self, fps: crate::model::Fps) -> i64 {
        let start = self.start_frame.load(Ordering::Acquire);
        if !self.is_playing() {
            return start;
        }
        let secs = match &self.output {
            Some(o) => o.played.load(Ordering::Acquire) as f64 / self.rate as f64,
            None => self.started.lock().elapsed().as_secs_f64(),
        };
        start + fps.frames_floor(secs)
    }
}

// ---------------------------------------------------------------------------------------------
// Engine

pub struct RenderedFrame {
    pub frame: i64,
    pub image: egui::ColorImage,
    pub ms: f32,
}

enum VideoCmd {
    Project(Arc<Project>),
    Seek(i64),
    Size(u32, u32),
    Wake,
    Release(Sender<()>),
}

enum AudioCmd {
    Project(Arc<Project>),
    Play(i64),
    Stop,
    Release(Sender<()>),
}

pub struct Engine {
    video_tx: Sender<VideoCmd>,
    audio_tx: Sender<AudioCmd>,
    pub clock: Arc<Clock>,
    slot: Arc<Mutex<Option<RenderedFrame>>>,
    _output: Option<AudioOutput>,
    pub audio_error: Option<String>,
}

impl Engine {
    pub fn new(ctx: egui::Context) -> Self {
        let (output, audio_error) = match AudioOutput::open() {
            Ok(o) => (Some(o), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let rate = output.as_ref().map(|o| o.rate).unwrap_or(48000);
        let clock = Arc::new(Clock {
            playing: AtomicBool::new(false),
            start_frame: AtomicI64::new(0),
            started: Mutex::new(Instant::now()),
            output: output.as_ref().map(|o| o.shared.clone()),
            rate,
        });
        let slot = Arc::new(Mutex::new(None));
        let (video_tx, video_rx) = unbounded();
        let (audio_tx, audio_rx) = unbounded();
        {
            let clock = clock.clone();
            let slot = slot.clone();
            std::thread::Builder::new()
                .name("render".into())
                .spawn(move || video_thread(video_rx, clock, slot, ctx))
                .expect("spawn render thread");
        }
        {
            let clock = clock.clone();
            let shared = output.as_ref().map(|o| o.shared.clone());
            std::thread::Builder::new()
                .name("audio-mix".into())
                .spawn(move || audio_thread(audio_rx, clock, shared, rate))
                .expect("spawn audio thread");
        }
        Self {
            video_tx,
            audio_tx,
            clock,
            slot,
            _output: output,
            audio_error,
        }
    }

    pub fn set_project(&self, p: Arc<Project>) {
        let _ = self.video_tx.send(VideoCmd::Project(p.clone()));
        let _ = self.audio_tx.send(AudioCmd::Project(p));
    }

    /// Closes every media file, and returns once they are closed (or after a few seconds).
    /// Windows can't rename a folder while a file in it is open.
    pub fn release_files(&self) {
        let (tx, rx) = unbounded();
        let _ = self.video_tx.send(VideoCmd::Release(tx.clone()));
        let _ = self.audio_tx.send(AudioCmd::Release(tx));
        for _ in 0..2 {
            let _ = rx.recv_timeout(Duration::from_secs(3));
        }
    }

    pub fn seek(&self, frame: i64) {
        let _ = self.video_tx.send(VideoCmd::Seek(frame));
    }

    pub fn set_size(&self, w: u32, h: u32) {
        let _ = self.video_tx.send(VideoCmd::Size(w, h));
    }

    pub fn play(&self, from: i64) {
        let _ = self.audio_tx.send(AudioCmd::Play(from));
        let _ = self.video_tx.send(VideoCmd::Wake);
    }

    pub fn stop(&self) {
        let _ = self.audio_tx.send(AudioCmd::Stop);
        let _ = self.video_tx.send(VideoCmd::Wake);
    }

    pub fn take_frame(&self) -> Option<RenderedFrame> {
        self.slot.lock().take()
    }
}

fn publish(
    slot: &Mutex<Option<RenderedFrame>>,
    ctx: &egui::Context,
    frame: i64,
    canvas: crate::render::Canvas,
    ms: f32,
) {
    let size = [canvas.w as usize, canvas.h as usize];
    let pixels: Vec<egui::Color32> = bytemuck::cast_vec(canvas.px);
    *slot.lock() = Some(RenderedFrame {
        frame,
        image: egui::ColorImage::new(size, pixels),
        ms,
    });
    ctx.request_repaint();
}

fn video_thread(
    rx: Receiver<VideoCmd>,
    clock: Arc<Clock>,
    slot: Arc<Mutex<Option<RenderedFrame>>>,
    ctx: egui::Context,
) {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 6))
        .unwrap_or(4);
    let mut pool = DecoderPool::new(threads, ScaleQuality::Fast, 8);
    let mut comp = Compositor::new();
    let mut project = Arc::new(Project::new());
    let mut size = (640u32, 360u32);
    let mut target = 0i64;
    let mut dirty = true;
    let mut last_play_frame: Option<i64> = None;
    let mut prefetched: Vec<Id> = Vec::new();
    loop {
        let playing = clock.is_playing();
        let first = if playing || dirty {
            match rx.try_recv() {
                Ok(c) => Some(c),
                Err(crossbeam_channel::TryRecvError::Empty) => None,
                Err(_) => return,
            }
        } else {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(c) => Some(c),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        };
        let mut cmd = first;
        while let Some(c) = cmd {
            match c {
                VideoCmd::Project(p) => {
                    project = p;
                    dirty = true;
                }
                VideoCmd::Seek(f) => {
                    target = f;
                    dirty = true;
                }
                VideoCmd::Size(w, h) => {
                    if size != (w, h) {
                        size = (w, h);
                        dirty = true;
                    }
                }
                VideoCmd::Wake => {}
                VideoCmd::Release(done) => {
                    project = Arc::new(Project::new());
                    pool.entries.clear();
                    let _ = done.send(());
                }
            }
            cmd = rx.try_recv().ok();
        }

        if clock.is_playing() {
            let f = clock.frame(project.fps());
            if last_play_frame != Some(f) || dirty {
                let t0 = Instant::now();
                let canvas = comp.render(&project, f, size.0, size.1, &mut pool);
                publish(&slot, &ctx, f, canvas, t0.elapsed().as_secs_f32() * 1000.0);
                last_play_frame = Some(f);
                dirty = false;
            } else {
                // Spare time before the next frame: warm up decoders for upcoming clips.
                if !prefetch(&project, f, size, &mut pool, &mut prefetched) {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        } else {
            if last_play_frame.take().is_some() {
                prefetched.clear();
            }
            if dirty {
                let t0 = Instant::now();
                let canvas = comp.render(&project, target, size.0, size.1, &mut pool);
                publish(
                    &slot,
                    &ctx,
                    target,
                    canvas,
                    t0.elapsed().as_secs_f32() * 1000.0,
                );
                dirty = false;
            }
        }
    }
}

/// Decodes the first frame of one clip that starts within the next second.
fn prefetch(
    project: &Project,
    frame: i64,
    size: (u32, u32),
    pool: &mut DecoderPool,
    done: &mut Vec<Id>,
) -> bool {
    let fps = project.fps();
    let horizon = frame + fps.nominal() + fps.nominal() / 2;
    for ti in project.tracks_of(TrackKind::Video) {
        let track = &project.tracks[ti];
        if !track.enabled {
            continue;
        }
        for clip in &track.clips {
            let lead = clip.transition_in.map(|t| t.before()).unwrap_or(0);
            let start = clip.start - lead;
            if start <= frame || start > horizon || done.contains(&clip.id) {
                continue;
            }
            done.push(clip.id);
            if done.len() > 64 {
                done.remove(0);
            }
            let Some((rel, info)) = project.clip_media(clip) else {
                continue;
            };
            // Same request the compositor will make when the clip comes up.
            let local = clip.offset - lead;
            let (tw, th) = crate::render::request_size(clip, info, size.0, size.1, local as f64);
            let secs = clip.media_secs(fps.secs(local.max(0)), info.duration);
            let _ = pool.video_frame(clip, &project.media_path(rel), secs, tw, th);
            return true;
        }
    }
    false
}

fn audio_thread(
    rx: Receiver<AudioCmd>,
    clock: Arc<Clock>,
    shared: Option<Arc<OutputShared>>,
    rate: u32,
) {
    const BLOCK: usize = 1024;
    let mut mixer = Mixer::new(rate);
    let mut project = Arc::new(Project::new());
    let mut pos = 0i64;
    let mut block = vec![0f32; BLOCK * 2];
    let ahead = (rate as usize / 8) * 2; // ~125 ms queued
    let mut playing = false;
    let mut since_prefetch = 0;
    loop {
        let cmd = if playing {
            match rx.recv_timeout(Duration::from_millis(4)) {
                Ok(c) => Some(c),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        };
        let mut cmd = cmd;
        while let Some(c) = cmd {
            match c {
                AudioCmd::Project(p) => project = p,
                AudioCmd::Release(done) => {
                    project = Arc::new(Project::new());
                    mixer = Mixer::new(rate);
                    let _ = done.send(());
                }
                AudioCmd::Play(from) => {
                    pos = (project.fps().secs(from) * rate as f64).round() as i64;
                    match &shared {
                        Some(s) => {
                            let mut q = s.queue.lock();
                            q.clear();
                            s.played.store(0, Ordering::Release);
                            clock.start_frame.store(from, Ordering::Release);
                            s.playing.store(true, Ordering::Release);
                            clock.playing.store(true, Ordering::Release);
                        }
                        None => {
                            *clock.started.lock() = Instant::now();
                            clock.start_frame.store(from, Ordering::Release);
                            clock.playing.store(true, Ordering::Release);
                        }
                    }
                    playing = true;
                }
                AudioCmd::Stop => {
                    let f = clock.frame(project.fps());
                    if let Some(s) = &shared {
                        let mut q = s.queue.lock();
                        s.playing.store(false, Ordering::Release);
                        q.clear();
                    }
                    clock.start_frame.store(f, Ordering::Release);
                    clock.playing.store(false, Ordering::Release);
                    playing = false;
                }
            }
            cmd = rx.try_recv().ok();
        }
        if !playing {
            continue;
        }
        let Some(s) = &shared else { continue };
        loop {
            let queued = s.queue.lock().len();
            if queued >= ahead {
                break;
            }
            mixer.mix(&project, pos, &mut block);
            s.queue.lock().extend(block.iter().copied());
            pos += BLOCK as i64;
        }
        since_prefetch += 1;
        if since_prefetch > 10 {
            since_prefetch = 0;
            mixer.prefetch(&project, pos, rate as i64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ClipSource, TextStyle};
    use crate::testutil;

    #[test]
    fn playback_runs_in_real_time() {
        let (mut p, rels) = testutil::project_with(&[testutil::counter()]);
        p.settings.fps = crate::model::Fps::new(30, 1);
        let v = p.tracks_of(TrackKind::Video);
        let a = p.tracks_of(TrackKind::Audio);
        p.place_media(&rels[0], 0, Some(v[0]), Some(a[0]));
        let engine = Engine::new(egui::Context::default());
        engine.set_project(Arc::new(p.clone()));
        engine.set_size(160, 120);
        engine.seek(10);
        let t0 = Instant::now();
        // The render thread may draw frame 0 before the seek arrives; the seeked frame follows.
        loop {
            if engine.take_frame().is_some_and(|f| f.frame == 10) {
                break;
            }
            assert!(
                t0.elapsed() < Duration::from_secs(5),
                "frame 10 never rendered"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let started = Instant::now();
        engine.play(0);
        std::thread::sleep(Duration::from_millis(600));
        let f = engine.clock.frame(p.fps());
        // 30 frames a second of wall time (a busy machine may sleep longer than asked; the
        // audio clock starts a little late while its buffer fills).
        let expected = started.elapsed().as_secs_f64() * 30.0;
        assert!(engine.clock.is_playing());
        assert!(
            f as f64 >= expected * 0.6 && f as f64 <= expected + 3.0,
            "clock at frame {f}, expected about {expected:.0} ({:?})",
            engine.audio_error
        );
        let shown = engine.take_frame().expect("frames published while playing");
        assert!(shown.frame > 0);
        engine.stop();
        std::thread::sleep(Duration::from_millis(50));
        assert!(!engine.clock.is_playing());
    }

    /// `cargo test --release bench -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_render() {
        let (mut p, rels) = testutil::project_with(&[testutil::hd()]);
        let v = p.tracks_of(TrackKind::Video);
        let id = p.place_media(&rels[0], 0, Some(v[0]), None)[0];
        let mut kenburns = p.clone();
        {
            let props = &mut kenburns.clip_mut(id).unwrap().props;
            props.zoom.toggle_key(0);
            props.zoom.toggle_key(150);
            props.zoom.set(150, 1.3);
            props.x.toggle_key(0);
            props.x.toggle_key(150);
            props.x.set(150, 120.0);
        }
        let mut rotated = p.clone();
        rotated.clip_mut(id).unwrap().props.rotation = crate::model::Anim::constant(12.0);
        let frames = 150;
        for (label, proj, w, h, q, text) in [
            (
                "preview 960x540 fast",
                &p,
                960,
                540,
                ScaleQuality::Fast,
                false,
            ),
            (
                "preview 960x540 fast + title",
                &p,
                960,
                540,
                ScaleQuality::Fast,
                true,
            ),
            (
                "preview 960x540 ken burns",
                &kenburns,
                960,
                540,
                ScaleQuality::Fast,
                false,
            ),
            (
                "export 1920x1080 high",
                &p,
                1920,
                1080,
                ScaleQuality::High,
                false,
            ),
            (
                "export 1920x1080 fast",
                &p,
                1920,
                1080,
                ScaleQuality::Fast,
                false,
            ),
            (
                "export 1920x1080 high + title",
                &p,
                1920,
                1080,
                ScaleQuality::High,
                true,
            ),
            (
                "export 1920x1080 ken burns",
                &kenburns,
                1920,
                1080,
                ScaleQuality::High,
                false,
            ),
            (
                "export 1920x1080 rotated",
                &rotated,
                1920,
                1080,
                ScaleQuality::High,
                false,
            ),
        ] {
            let mut p = proj.clone();
            if text {
                p.place_generator(v[1], 0, ClipSource::Text(TextStyle::default()));
            }
            let mut pool = DecoderPool::new(8, q, 8);
            let mut comp = Compositor::new();
            comp.render(&p, 0, w, h, &mut pool);
            let t0 = Instant::now();
            for f in 0..frames {
                std::hint::black_box(comp.render(&p, f, w, h, &mut pool));
            }
            let ms = t0.elapsed().as_secs_f64() * 1000.0 / frames as f64;
            println!("{label}: {ms:.2} ms/frame ({:.0} fps)", 1000.0 / ms);
        }
        // Scrubbing: random seeks.
        let mut pool = DecoderPool::new(8, ScaleQuality::Fast, 8);
        let mut comp = Compositor::new();
        let t0 = Instant::now();
        let seeks = [120i64, 10, 90, 45, 140, 3, 77, 30, 100, 60];
        for f in seeks {
            std::hint::black_box(comp.render(&p, f, 960, 540, &mut pool));
        }
        println!(
            "scrub seek: {:.1} ms/seek",
            t0.elapsed().as_secs_f64() * 1000.0 / seeks.len() as f64
        );
    }
}
