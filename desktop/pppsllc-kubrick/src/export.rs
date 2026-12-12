//! Export ("Deliver"): renders every frame with the compositor and encodes it in-process
//! with FFmpeg's libraries (the same ones that decode), muxing video and audio into an MP4
//! or MOV file. No separate `ffmpeg` program is needed, on any platform.

use crate::audio::Mixer;
use crate::decode::ScaleQuality;
use crate::engine::DecoderPool;
use crate::model::{Fps, Project, TrackKind};
use crate::render::{Canvas, Compositor};
use anyhow::{Context as _, Result, anyhow, bail};
use ff::util::error::EAGAIN;
use ffmpeg_next as ff;
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    H264Nvenc,
    HevcNvenc,
    H264VideoToolbox,
    HevcVideoToolbox,
    H264Amf,
    HevcAmf,
    H264Qsv,
    HevcQsv,
    H264,
    H265,
    Av1,
    ProRes,
    OpenH264,
}

impl VideoCodec {
    /// In menu order: hardware encoders first (they are much faster), then software.
    pub const ALL: [VideoCodec; 13] = [
        VideoCodec::H264Nvenc,
        VideoCodec::HevcNvenc,
        VideoCodec::H264VideoToolbox,
        VideoCodec::HevcVideoToolbox,
        VideoCodec::H264Amf,
        VideoCodec::HevcAmf,
        VideoCodec::H264Qsv,
        VideoCodec::HevcQsv,
        VideoCodec::H264,
        VideoCodec::H265,
        VideoCodec::Av1,
        VideoCodec::ProRes,
        VideoCodec::OpenH264,
    ];

    pub fn label(self) -> &'static str {
        match self {
            VideoCodec::H264 => "H.264 (x264)",
            VideoCodec::H265 => "H.265 / HEVC (x265)",
            VideoCodec::Av1 => "AV1 (SVT-AV1)",
            VideoCodec::ProRes => "Apple ProRes 422 HQ",
            VideoCodec::OpenH264 => "H.264 (OpenH264)",
            VideoCodec::H264Nvenc => "H.264 – NVIDIA NVENC",
            VideoCodec::HevcNvenc => "H.265 – NVIDIA NVENC",
            VideoCodec::H264VideoToolbox => "H.264 – Apple VideoToolbox",
            VideoCodec::HevcVideoToolbox => "H.265 – Apple VideoToolbox",
            VideoCodec::H264Amf => "H.264 – AMD AMF",
            VideoCodec::HevcAmf => "H.265 – AMD AMF",
            VideoCodec::H264Qsv => "H.264 – Intel Quick Sync",
            VideoCodec::HevcQsv => "H.265 – Intel Quick Sync",
        }
    }

    pub fn encoder(self) -> &'static str {
        match self {
            VideoCodec::H264 => "libx264",
            VideoCodec::H265 => "libx265",
            VideoCodec::Av1 => "libsvtav1",
            VideoCodec::ProRes => "prores_ks",
            VideoCodec::OpenH264 => "libopenh264",
            VideoCodec::H264Nvenc => "h264_nvenc",
            VideoCodec::HevcNvenc => "hevc_nvenc",
            VideoCodec::H264VideoToolbox => "h264_videotoolbox",
            VideoCodec::HevcVideoToolbox => "hevc_videotoolbox",
            VideoCodec::H264Amf => "h264_amf",
            VideoCodec::HevcAmf => "hevc_amf",
            VideoCodec::H264Qsv => "h264_qsv",
            VideoCodec::HevcQsv => "hevc_qsv",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            VideoCodec::ProRes => "mov",
            _ => "mp4",
        }
    }

    pub fn is_hardware(self) -> bool {
        !matches!(
            self,
            VideoCodec::H264
                | VideoCodec::H265
                | VideoCodec::Av1
                | VideoCodec::ProRes
                | VideoCodec::OpenH264
        )
    }

    fn is_hevc(self) -> bool {
        matches!(
            self,
            VideoCodec::H265
                | VideoCodec::HevcNvenc
                | VideoCodec::HevcVideoToolbox
                | VideoCodec::HevcAmf
                | VideoCodec::HevcQsv
        )
    }

    pub fn from_name(s: &str) -> Option<VideoCodec> {
        let s = s.to_ascii_lowercase();
        if let Some(c) = VideoCodec::ALL.into_iter().find(|c| c.encoder() == s) {
            return Some(c);
        }
        Some(match s.as_str() {
            "h264" | "x264" => VideoCodec::H264,
            "h265" | "hevc" | "x265" => VideoCodec::H265,
            "nvenc" | "h265_nvenc" => {
                if s == "nvenc" {
                    VideoCodec::H264Nvenc
                } else {
                    VideoCodec::HevcNvenc
                }
            }
            "videotoolbox" => VideoCodec::H264VideoToolbox,
            "amf" => VideoCodec::H264Amf,
            "qsv" => VideoCodec::H264Qsv,
            "av1" | "svtav1" => VideoCodec::Av1,
            "prores" => VideoCodec::ProRes,
            "openh264" => VideoCodec::OpenH264,
            _ => return None,
        })
    }

    /// Pixel formats to use, in order of preference.
    fn pixel_formats(self) -> &'static [ff::format::Pixel] {
        use ff::format::Pixel;
        match self {
            VideoCodec::ProRes => &[Pixel::YUV422P10LE],
            VideoCodec::H264Qsv | VideoCodec::HevcQsv => &[Pixel::NV12],
            _ => &[Pixel::YUV420P, Pixel::NV12],
        }
    }

    /// Encoder settings for a quality level: private options, bit rate, global quality.
    fn settings(
        self,
        q: Quality,
        w: u32,
        h: u32,
        fps: Fps,
    ) -> (Vec<(&'static str, String)>, Option<usize>, Option<i32>) {
        let i = q as usize;
        let pick = |v: [&str; 3]| v[i].to_string();
        // Bits per pixel per frame, for encoders without a constant-quality mode.
        let bitrate = |bpp: [f64; 3]| {
            let hevc = if self.is_hevc() { 0.7 } else { 1.0 };
            Some((w as f64 * h as f64 * fps.as_f64() * bpp[i] * hevc) as usize)
        };
        match self {
            VideoCodec::H264 => (
                vec![
                    ("preset", pick(["medium", "veryfast", "veryfast"])),
                    ("crf", pick(["18", "21", "27"])),
                ],
                None,
                None,
            ),
            VideoCodec::H265 => (
                vec![
                    ("preset", pick(["medium", "fast", "fast"])),
                    ("crf", pick(["20", "24", "29"])),
                    ("x265-params", "log-level=error".into()),
                ],
                None,
                None,
            ),
            VideoCodec::Av1 => (
                vec![
                    ("preset", pick(["6", "8", "10"])),
                    ("crf", pick(["26", "32", "40"])),
                ],
                None,
                None,
            ),
            VideoCodec::ProRes => (
                vec![
                    ("profile", pick(["3", "3", "2"])),
                    ("vendor", "apl0".into()),
                ],
                None,
                None,
            ),
            VideoCodec::OpenH264 => (vec![], bitrate([0.2, 0.1, 0.05]), None),
            VideoCodec::H264Nvenc | VideoCodec::HevcNvenc => {
                let cq = if self == VideoCodec::H264Nvenc {
                    pick(["19", "23", "28"])
                } else {
                    pick(["21", "25", "30"])
                };
                (
                    vec![
                        ("preset", pick(["p6", "p4", "p4"])),
                        ("tune", "hq".into()),
                        ("rc", "vbr".into()),
                        ("cq", cq),
                    ],
                    Some(0),
                    None,
                )
            }
            VideoCodec::H264VideoToolbox | VideoCodec::HevcVideoToolbox => (
                vec![("allow_sw", "1".into())],
                bitrate([0.2, 0.1, 0.05]),
                None,
            ),
            VideoCodec::H264Amf | VideoCodec::HevcAmf => {
                let qp = if self == VideoCodec::H264Amf {
                    pick(["20", "24", "30"])
                } else {
                    pick(["22", "26", "32"])
                };
                (
                    vec![
                        ("rc", "cqp".into()),
                        ("qp_i", qp.clone()),
                        ("qp_p", qp.clone()),
                        ("qp_b", qp),
                        ("quality", pick(["quality", "balanced", "balanced"])),
                    ],
                    None,
                    None,
                )
            }
            VideoCodec::H264Qsv | VideoCodec::HevcQsv => (
                vec![("preset", pick(["slow", "medium", "medium"]))],
                None,
                Some([20, 25, 31][i]),
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    High = 0,
    Standard = 1,
    Small = 2,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::High, Quality::Standard, Quality::Small];
    pub fn label(self) -> &'static str {
        match self {
            Quality::High => "High",
            Quality::Standard => "Standard",
            Quality::Small => "Small file",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportSettings {
    pub path: PathBuf,
    pub codec: VideoCodec,
    pub quality: Quality,
    pub width: u32,
    pub height: u32,
    pub range: (i64, i64),
    pub audio: bool,
}

#[derive(Clone, Debug)]
pub enum ExportStatus {
    Running(&'static str),
    Finished { secs: f64, path: PathBuf },
    Failed(String),
    Cancelled,
}

pub struct ExportProgress {
    pub total: u64,
    pub done: AtomicU64,
    pub cancel: AtomicBool,
    pub status: Mutex<ExportStatus>,
    pub started: Instant,
}

impl ExportProgress {
    pub fn new(total: u64) -> Self {
        Self {
            total,
            done: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
            status: Mutex::new(ExportStatus::Running("Starting…")),
            started: Instant::now(),
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(*self.status.lock(), ExportStatus::Running(_))
    }
}

/// Encoders that this FFmpeg build has and that work on this machine. Each one is opened
/// and fed a few frames, so missing GPUs or drivers simply leave their encoders out.
pub fn detect_codecs() -> Vec<VideoCodec> {
    VideoCodec::ALL
        .into_iter()
        .filter(|c| ff::encoder::find_by_name(c.encoder()).is_some())
        .filter(|c| test_encoder(*c).is_ok())
        .collect()
}

fn test_encoder(codec: VideoCodec) -> Result<()> {
    let (w, h) = (320, 240);
    let fps = Fps::new(30, 1);
    let (mut enc, pix) = open_video(codec, Quality::Standard, w, h, fps, false)?;
    let mut frame = ff::frame::Video::new(pix, w, h);
    for i in 0..3 {
        frame.set_pts(Some(i));
        enc.send_frame(&frame)?;
    }
    enc.send_eof()?;
    let mut pkt = ff::Packet::empty();
    let mut got = false;
    loop {
        match enc.receive_packet(&mut pkt) {
            Ok(()) => got = true,
            Err(ff::Error::Eof) => break,
            Err(ff::Error::Other { errno }) if errno == EAGAIN => break,
            Err(e) => return Err(e.into()),
        }
    }
    if !got {
        bail!("no output");
    }
    Ok(())
}

fn open_video(
    codec: VideoCodec,
    quality: Quality,
    w: u32,
    h: u32,
    fps: Fps,
    global_header: bool,
) -> Result<(ff::encoder::video::Encoder, ff::format::Pixel)> {
    let c = ff::encoder::find_by_name(codec.encoder())
        .ok_or_else(|| anyhow!("this FFmpeg has no {} encoder", codec.encoder()))?;
    let supported: Option<Vec<ff::format::Pixel>> = c
        .video()
        .ok()
        .and_then(|v| v.formats().map(|f| f.collect()));
    let pix = codec
        .pixel_formats()
        .iter()
        .copied()
        .find(|p| supported.as_ref().is_none_or(|s| s.contains(p)))
        .unwrap_or(codec.pixel_formats()[0]);
    let mut enc = ff::codec::context::Context::new_with_codec(c)
        .encoder()
        .video()?;
    enc.set_width(w);
    enc.set_height(h);
    enc.set_format(pix);
    enc.set_time_base(ff::Rational(fps.den as i32, fps.num as i32));
    enc.set_frame_rate(Some(ff::Rational(fps.num as i32, fps.den as i32)));
    enc.set_colorspace(ff::color::Space::BT709);
    enc.set_color_range(ff::color::Range::MPEG);
    enc.set_color_primaries(ff::color::Primaries::BT709);
    enc.set_color_transfer_characteristic(ff::color::TransferCharacteristic::BT709);
    if global_header {
        enc.set_flags(ff::codec::Flags::GLOBAL_HEADER);
    }
    let (options, bit_rate, global_quality) = codec.settings(quality, w, h, fps);
    if let Some(b) = bit_rate {
        enc.set_bit_rate(b);
    }
    if let Some(q) = global_quality {
        enc.set_global_quality(q);
    }
    unsafe {
        // Let the encoder pick its thread count (libavcodec's default is a single thread).
        let p = enc.as_mut_ptr();
        (*p).thread_count = 0;
    }
    let mut dict = ff::Dictionary::new();
    for (k, v) in &options {
        dict.set(k, v);
    }
    let enc = enc
        .open_with(dict)
        .with_context(|| format!("could not start the {} encoder", codec.encoder()))?;
    Ok((enc, pix))
}

pub fn has_audio(project: &Project) -> bool {
    project.tracks_of(TrackKind::Audio).iter().any(|&t| {
        let t = &project.tracks[t];
        t.enabled
            && t.clips.iter().any(|c| {
                matches!(c.source, crate::model::ClipSource::Timeline { .. })
                    || project.clip_media(c).is_some_and(|(_, i)| i.has_audio)
            })
    })
}

/// Media the export needs but can't find (still syncing, moved or deleted).
pub fn missing_media(project: &Project) -> Vec<String> {
    project
        .active_media()
        .into_iter()
        .filter(|rel| !project.media_path(rel).is_file())
        .map(String::from)
        .collect()
}

pub fn spawn(project: Arc<Project>, settings: ExportSettings) -> Arc<ExportProgress> {
    let total = (settings.range.1 - settings.range.0).max(0) as u64;
    let progress = Arc::new(ExportProgress::new(total));
    let p = progress.clone();
    std::thread::Builder::new()
        .name("export".into())
        .spawn(move || {
            let status = match run(&project, &settings, &p) {
                Ok(()) => ExportStatus::Finished {
                    secs: p.started.elapsed().as_secs_f64(),
                    path: settings.path.clone(),
                },
                Err(_) if p.cancel.load(Ordering::Relaxed) => ExportStatus::Cancelled,
                Err(e) => ExportStatus::Failed(format!("{e:#}")),
            };
            *p.status.lock() = status;
        })
        .expect("spawn export thread");
    progress
}

const AUDIO_RATE: u32 = 48000;

pub fn run(project: &Project, s: &ExportSettings, progress: &ExportProgress) -> Result<()> {
    let (start, end) = s.range;
    if end <= start {
        bail!("nothing to export: the timeline is empty");
    }
    let missing = missing_media(project);
    if !missing.is_empty() {
        bail!("media offline: {}", missing.join(", "));
    }
    let w = s.width.max(2) & !1;
    let h = s.height.max(2) & !1;
    let audio = s.audio && has_audio(project);
    let result = (|| -> Result<()> {
        let mut out = Output::create(project, s, w, h, audio)?;
        *progress.status.lock() = ExportStatus::Running("Rendering…");
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 16))
            .unwrap_or(4);
        let cancel = &progress.cancel;
        std::thread::scope(|scope| -> Result<()> {
            let (tx, rx) = crossbeam_channel::bounded::<Canvas>(3);
            scope.spawn(move || {
                let mut pool = DecoderPool::new(threads, ScaleQuality::High, 16);
                let mut comp = Compositor::new();
                for f in start..end {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let c = comp.render(project, f, w, h, &mut pool);
                    if tx.send(c).is_err() {
                        break;
                    }
                }
            });
            for (i, canvas) in rx.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    bail!("cancelled");
                }
                out.video(&canvas)?;
                out.audio_until(project, start + i as i64 + 1)?;
                progress.done.fetch_add(1, Ordering::Relaxed);
            }
            Ok(())
        })?;
        if cancel.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        *progress.status.lock() = ExportStatus::Running("Finishing…");
        out.finish(project, end)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&s.path);
    }
    result
}

/// The muxer and its encoders.
struct Output {
    octx: ff::format::context::Output,
    video: ff::encoder::video::Encoder,
    v_index: usize,
    v_tb: ff::Rational,
    yuv: ToYuv,
    frame_index: i64,
    audio: Option<AudioOut>,
}

struct AudioOut {
    enc: ff::encoder::audio::Encoder,
    index: usize,
    planar: bool,
    frame_size: usize,
    mixer: Mixer,
    /// Next timeline sample to encode, and the first one of the export.
    pos: i64,
    first: i64,
    buf: Vec<f32>,
}

impl Output {
    fn create(
        project: &Project,
        s: &ExportSettings,
        w: u32,
        h: u32,
        audio: bool,
    ) -> Result<Output> {
        let fps = project.fps();
        let mut octx = ff::format::output(&s.path)
            .with_context(|| format!("can't write {}", s.path.display()))?;
        let global = octx
            .format()
            .flags()
            .contains(ff::format::Flags::GLOBAL_HEADER);
        let (video, pix) = open_video(s.codec, s.quality, w, h, fps, global)?;
        let v_tb = ff::Rational(fps.den as i32, fps.num as i32);
        let v_index = {
            let mut st = octx.add_stream(ff::encoder::find_by_name(s.codec.encoder()))?;
            st.set_parameters(&video);
            st.set_time_base(v_tb);
            st.index()
        };
        if s.codec.is_hevc() {
            // `hvc1` rather than `hev1`: what Apple's players require.
            unsafe {
                let st = *(*octx.as_mut_ptr()).streams.add(v_index);
                (*(*st).codecpar).codec_tag = u32::from_le_bytes(*b"hvc1");
            }
        }
        let audio = if audio {
            let pcm = s.codec == VideoCodec::ProRes;
            let codec = if pcm {
                ff::encoder::find(ff::codec::Id::PCM_S16LE)
            } else {
                ff::encoder::find(ff::codec::Id::AAC)
            }
            .ok_or_else(|| anyhow!("this FFmpeg has no audio encoder"))?;
            let mut enc = ff::codec::context::Context::new_with_codec(codec)
                .encoder()
                .audio()?;
            let format = if pcm {
                ff::format::Sample::I16(ff::format::sample::Type::Packed)
            } else {
                ff::format::Sample::F32(ff::format::sample::Type::Planar)
            };
            enc.set_rate(AUDIO_RATE as i32);
            enc.set_channel_layout(ff::ChannelLayout::STEREO);
            enc.set_format(format);
            enc.set_time_base(ff::Rational(1, AUDIO_RATE as i32));
            if !pcm {
                enc.set_bit_rate(192_000);
            }
            if global {
                enc.set_flags(ff::codec::Flags::GLOBAL_HEADER);
            }
            let enc = enc
                .open_as(codec)
                .context("could not start the audio encoder")?;
            let index = {
                let mut st = octx.add_stream(codec)?;
                st.set_parameters(&enc);
                st.set_time_base(ff::Rational(1, AUDIO_RATE as i32));
                st.index()
            };
            let frame_size = match enc.frame_size() {
                0 => 1024,
                n => n as usize,
            };
            let first = (fps.secs(s.range.0) * AUDIO_RATE as f64).round() as i64;
            Some(AudioOut {
                enc,
                index,
                planar: !pcm,
                frame_size,
                mixer: Mixer::new(AUDIO_RATE),
                pos: first,
                first,
                buf: Vec::new(),
            })
        } else {
            None
        };
        let mut opts = ff::Dictionary::new();
        if matches!(
            s.path.extension().and_then(|e| e.to_str()),
            Some("mp4" | "mov" | "m4v")
        ) {
            opts.set("movflags", "+faststart");
        }
        octx.write_header_with(opts)
            .context("could not start the file")?;
        Ok(Output {
            octx,
            video,
            v_index,
            v_tb,
            yuv: ToYuv::new(w, h, pix)?,
            frame_index: 0,
            audio,
        })
    }

    fn video(&mut self, canvas: &Canvas) -> Result<()> {
        self.yuv.convert(canvas)?;
        self.yuv.dst.set_pts(Some(self.frame_index));
        self.frame_index += 1;
        loop {
            match self.video.send_frame(&self.yuv.dst) {
                Ok(()) => break,
                Err(ff::Error::Other { errno }) if errno == EAGAIN => {
                    drain(&mut self.video, &mut self.octx, self.v_index, self.v_tb)?
                }
                Err(e) => return Err(anyhow!("video encoder: {e}")),
            }
        }
        drain(&mut self.video, &mut self.octx, self.v_index, self.v_tb)
    }

    /// Encodes the timeline's audio up to the start of timeline frame `frame`.
    fn audio_until(&mut self, project: &Project, frame: i64) -> Result<()> {
        let Some(a) = &mut self.audio else {
            return Ok(());
        };
        let target = (project.fps().secs(frame) * AUDIO_RATE as f64).round() as i64;
        while a.pos + a.frame_size as i64 <= target {
            let n = a.frame_size;
            a.encode(project, n, &mut self.octx)?;
        }
        Ok(())
    }

    fn finish(mut self, project: &Project, end: i64) -> Result<()> {
        if let Some(a) = &mut self.audio {
            let target = (project.fps().secs(end) * AUDIO_RATE as f64).round() as i64;
            while a.pos < target {
                let n = ((target - a.pos) as usize).min(a.frame_size);
                a.encode(project, n, &mut self.octx)?;
            }
            a.enc.send_eof()?;
            let tb = ff::Rational(1, AUDIO_RATE as i32);
            drain(&mut a.enc, &mut self.octx, a.index, tb)?;
        }
        self.video.send_eof()?;
        drain(&mut self.video, &mut self.octx, self.v_index, self.v_tb)?;
        self.octx
            .write_trailer()
            .context("could not finish the file")?;
        Ok(())
    }
}

impl AudioOut {
    fn encode(
        &mut self,
        project: &Project,
        n: usize,
        octx: &mut ff::format::context::Output,
    ) -> Result<()> {
        self.buf.resize(n * 2, 0.0);
        self.mixer.mix(project, self.pos, &mut self.buf);
        let format = if self.planar {
            ff::format::Sample::F32(ff::format::sample::Type::Planar)
        } else {
            ff::format::Sample::I16(ff::format::sample::Type::Packed)
        };
        let mut frame = ff::frame::Audio::new(format, n, ff::ChannelLayout::STEREO);
        frame.set_rate(AUDIO_RATE);
        if self.planar {
            for ch in 0..2 {
                let plane: &mut [f32] = bytemuck::cast_slice_mut(&mut frame.data_mut(ch)[..n * 4]);
                for (i, s) in plane.iter_mut().enumerate() {
                    *s = self.buf[2 * i + ch];
                }
            }
        } else {
            let data: &mut [i16] = bytemuck::cast_slice_mut(&mut frame.data_mut(0)[..n * 4]);
            for (d, s) in data.iter_mut().zip(&self.buf) {
                *d = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            }
        }
        frame.set_pts(Some(self.pos - self.first));
        self.pos += n as i64;
        let tb = ff::Rational(1, AUDIO_RATE as i32);
        loop {
            match self.enc.send_frame(&frame) {
                Ok(()) => break,
                Err(ff::Error::Other { errno }) if errno == EAGAIN => {
                    drain(&mut self.enc, octx, self.index, tb)?
                }
                Err(e) => return Err(anyhow!("audio encoder: {e}")),
            }
        }
        drain(&mut self.enc, octx, self.index, tb)
    }
}

/// Writes every packet the encoder has ready.
fn drain(
    enc: &mut ff::encoder::Encoder,
    octx: &mut ff::format::context::Output,
    index: usize,
    enc_tb: ff::Rational,
) -> Result<()> {
    let stream_tb = octx.stream(index).map(|s| s.time_base()).unwrap_or(enc_tb);
    let video = enc.medium() == ff::media::Type::Video;
    loop {
        let mut pkt = ff::Packet::empty();
        match enc.receive_packet(&mut pkt) {
            Ok(()) => {
                // Some encoders leave packet durations unset; without them the muxer
                // can't tell how long the last frame lasts and the file comes out short.
                if video && pkt.duration() <= 0 {
                    pkt.set_duration(1);
                }
                pkt.set_stream(index);
                pkt.rescale_ts(enc_tb, stream_tb);
                pkt.write_interleaved(octx).context("writing the file")?;
            }
            Err(ff::Error::Other { errno }) if errno == EAGAIN => return Ok(()),
            Err(ff::Error::Eof) => return Ok(()),
            Err(e) => return Err(e.into()),
        }
    }
}

/// Converts finished RGBA frames to the encoder's YUV format with FFmpeg's threaded scaler.
struct ToYuv {
    ctx: *mut ff::ffi::SwsContext,
    src: ff::frame::Video,
    dst: ff::frame::Video,
}

impl ToYuv {
    fn new(w: u32, h: u32, pix: ff::format::Pixel) -> Result<Self> {
        use ff::ffi::{
            AVColorPrimaries, AVColorRange, AVColorSpace, AVColorTransferCharacteristic,
        };
        let ctx = unsafe { ff::ffi::sws_alloc_context() };
        if ctx.is_null() {
            bail!("could not allocate a scaler");
        }
        unsafe {
            use ff::software::scaling::Flags;
            (*ctx).flags = (Flags::BICUBIC | Flags::FULL_CHR_H_INP).bits() as u32;
            (*ctx).threads = 0;
        }
        let mut src = ff::frame::Video::new(ff::format::Pixel::RGBA, w, h);
        let mut dst = ff::frame::Video::new(pix, w, h);
        unsafe {
            let s = src.as_mut_ptr();
            (*s).color_range = AVColorRange::AVCOL_RANGE_JPEG;
            (*s).colorspace = AVColorSpace::AVCOL_SPC_RGB;
            (*s).color_primaries = AVColorPrimaries::AVCOL_PRI_BT709;
            (*s).color_trc = AVColorTransferCharacteristic::AVCOL_TRC_BT709;
            let d = dst.as_mut_ptr();
            (*d).color_range = AVColorRange::AVCOL_RANGE_MPEG;
            (*d).colorspace = AVColorSpace::AVCOL_SPC_BT709;
            (*d).color_primaries = AVColorPrimaries::AVCOL_PRI_BT709;
            (*d).color_trc = AVColorTransferCharacteristic::AVCOL_TRC_BT709;
        }
        Ok(Self { ctx, src, dst })
    }

    fn convert(&mut self, c: &Canvas) -> Result<()> {
        let row = c.w as usize * 4;
        let stride = self.src.stride(0);
        let bytes = c.bytes();
        let data = self.src.data_mut(0);
        for y in 0..c.h as usize {
            data[y * stride..y * stride + row].copy_from_slice(&bytes[y * row..(y + 1) * row]);
        }
        unsafe {
            // The encoder may still hold the previous frame: give it its own buffers.
            if ff::ffi::av_frame_make_writable(self.dst.as_mut_ptr()) < 0 {
                bail!("out of memory");
            }
            let r = ff::ffi::sws_scale_frame(self.ctx, self.dst.as_mut_ptr(), self.src.as_ptr());
            if r < 0 {
                bail!("colour conversion failed: {}", ff::Error::from(r));
            }
        }
        Ok(())
    }
}

impl Drop for ToYuv {
    fn drop(&mut self) {
        unsafe { ff::ffi::sws_free_context(&mut self.ctx) }
    }
}

// Only used by the thread that runs the export.
unsafe impl Send for ToYuv {}

/// Saves an RGBA image as PNG with FFmpeg's encoder (used for `--screenshot`).
pub fn save_png(rgba: &[u8], w: u32, h: u32, path: &std::path::Path) -> Result<()> {
    let codec = ff::encoder::find(ff::codec::Id::PNG).ok_or_else(|| anyhow!("no png encoder"))?;
    let mut enc = ff::codec::context::Context::new_with_codec(codec)
        .encoder()
        .video()?;
    enc.set_width(w);
    enc.set_height(h);
    enc.set_format(ff::format::Pixel::RGBA);
    enc.set_time_base(ff::Rational(1, 1));
    let mut enc = enc.open_as(codec).context("starting the png encoder")?;
    let mut frame = ff::frame::Video::new(ff::format::Pixel::RGBA, w, h);
    let stride = frame.stride(0);
    let row = w as usize * 4;
    for y in 0..h as usize {
        frame.data_mut(0)[y * stride..y * stride + row]
            .copy_from_slice(&rgba[y * row..(y + 1) * row]);
    }
    frame.set_pts(Some(0));
    enc.send_frame(&frame)?;
    enc.send_eof()?;
    let mut pkt = ff::Packet::empty();
    let mut bytes = Vec::new();
    while enc.receive_packet(&mut pkt).is_ok() {
        bytes.extend_from_slice(pkt.data().unwrap_or_default());
    }
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Anim, ClipSource, TextStyle, TransitionKind};
    use crate::testutil;

    /// `cargo test --release bench_export -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_export() {
        let (mut p, rels) = testutil::project_with(&[testutil::hd()]);
        let v = p.tracks_of(TrackKind::Video);
        let a = p.tracks_of(TrackKind::Audio);
        for i in 0..4 {
            p.place_media(&rels[0], i * 150, Some(v[0]), Some(a[0]));
        }
        p.place_generator(v[1], 30, ClipSource::Text(TextStyle::default()));
        for codec in detect_codecs() {
            if codec == VideoCodec::Av1 {
                continue;
            }
            let out = testutil::media_dir().join(format!("bench.{}", codec.extension()));
            let s = ExportSettings {
                path: out.clone(),
                codec,
                quality: Quality::Standard,
                width: 1920,
                height: 1080,
                range: p.render_range(false),
                audio: true,
            };
            let prog = ExportProgress::new((s.range.1 - s.range.0) as u64);
            run(&p, &s, &prog).unwrap();
            let secs = prog.started.elapsed().as_secs_f64();
            println!(
                "{:28} {:5.0} fps  ({:.2} s for 600 frames)",
                codec.label(),
                600.0 / secs,
                secs
            );
        }
    }

    #[test]
    fn exports_video_with_audio_transition_text_and_keyframes() {
        check_export(false);
    }

    #[test]
    fn exports_nested_picture_and_sound() {
        check_export(true);
    }

    fn check_export(nested: bool) {
        let (mut p, rels) = testutil::project_with(&[testutil::counter(), testutil::bars()]);
        p.settings.width = 320;
        p.settings.height = 180;
        p.settings.fps = crate::model::Fps::new(25, 1);
        let v = p.tracks_of(TrackKind::Video);
        let a = p.tracks_of(TrackKind::Audio);
        let first = p.place_media(&rels[0], 0, Some(v[0]), Some(a[0]));
        let len = p.clip(first[0]).unwrap().duration;
        let second = p.place_media(&rels[1], len, Some(v[0]), Some(a[0]));
        assert!(p.add_transition_at_cut(second[0], TransitionKind::CrossDissolve, 12));
        let title = p.place_generator(v[1], 10, ClipSource::Text(TextStyle::default()));
        {
            let props = &mut p.clip_mut(title).unwrap().props;
            props.rotation = Anim::constant(-8.0);
            props.zoom.toggle_key(0);
            props.zoom.toggle_key(40);
            props.zoom.set(40, 1.5);
        }
        if nested {
            let ids = p
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter().map(|c| c.id))
                .collect();
            p.nest(&ids).unwrap();
        }
        let out = testutil::media_dir().join(if nested {
            "export-nested.mp4"
        } else {
            "export-test.mp4"
        });
        let codecs = detect_codecs();
        assert!(codecs.contains(&VideoCodec::H264), "{codecs:?}");
        let settings = ExportSettings {
            path: out.clone(),
            codec: VideoCodec::H264,
            quality: Quality::Standard,
            width: 320,
            height: 180,
            range: p.render_range(false),
            audio: true,
        };
        let total = (settings.range.1 - settings.range.0) as u64;
        let prog = ExportProgress::new(total);
        run(&p, &settings, &prog).unwrap();
        assert_eq!(prog.done.load(Ordering::Relaxed), total);
        let info = crate::decode::probe(&out).unwrap();
        assert!(info.has_audio && info.has_video);
        assert_eq!((info.width, info.height), (320, 180));
        assert!((info.fps - 25.0).abs() < 0.01, "{}", info.fps);
        let expected = p.fps().secs(total as i64);
        assert!(
            (info.duration - expected).abs() < 0.1,
            "{} vs {expected}",
            info.duration
        );
        // The picture survives the round trip: counter.mp4's frame 5 has red = 10.
        let mut dec = crate::decode::VideoDecoder::open(&out, 2, ScaleQuality::High).unwrap();
        let f = dec.frame_at(0.2, 320, 180).unwrap().unwrap();
        let px = &f.data[(170 * 320 + 160) * 4..][..3];
        assert!(
            (px[0] as i32 - 10).abs() < 12 && (px[1] as i32 - 128).abs() < 12,
            "{px:?}"
        );
        // The audio too: the 440 Hz tone at full level.
        let mut ad = crate::decode::AudioDecoder::open(&out, 48000).unwrap();
        let mut buf = vec![0f32; 4800 * 2];
        ad.read(24000, &mut buf).unwrap();
        let peak = buf.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.1, "{peak}");

        if nested {
            return;
        }
        // ProRes goes into a MOV with PCM audio.
        let mov = testutil::media_dir().join("export-test.mov");
        let settings = ExportSettings {
            path: mov.clone(),
            codec: VideoCodec::ProRes,
            range: (0, 20),
            ..settings
        };
        run(&p, &settings, &ExportProgress::new(20)).unwrap();
        let info = crate::decode::probe(&mov).unwrap();
        assert_eq!(info.video_codec, "prores");
        assert_eq!(info.audio_codec, "pcm_s16le");
    }

    #[test]
    fn saves_png_screenshots() {
        crate::decode::init();
        let (w, h) = (64u32, 32u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for px in rgba.chunks_mut(4) {
            px.copy_from_slice(&[200, 30, 40, 255]);
        }
        let out = testutil::media_dir().join("shot-test.png");
        save_png(&rgba, w, h, &out).unwrap();
        let info = crate::decode::probe(&out).unwrap();
        assert_eq!(
            (info.width, info.height, info.kind),
            (64, 32, crate::model::MediaKind::Image)
        );
    }

    #[test]
    fn refuses_offline_media() {
        let (mut p, rels) = testutil::project_with(&[testutil::tone()]);
        p.media
            .insert("Video/not-synced-yet.mp4".into(), p.media[&rels[0]].clone());
        let a = p.tracks_of(TrackKind::Audio);
        p.place_media("Video/not-synced-yet.mp4", 0, None, Some(a[0]));
        assert_eq!(
            missing_media(&p),
            vec!["Video/not-synced-yet.mp4".to_string()]
        );
        let s = ExportSettings {
            path: testutil::media_dir().join("offline.mp4"),
            codec: VideoCodec::H264,
            quality: Quality::Small,
            width: 64,
            height: 36,
            range: (0, 10),
            audio: true,
        };
        let err = run(&p, &s, &ExportProgress::new(10)).unwrap_err();
        assert!(err.to_string().contains("offline"), "{err}");
    }
}
