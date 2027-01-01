//! FFmpeg-backed decoding: probing files, frame-accurate video decoding into RGBA,
//! and audio decoding into interleaved stereo `f32`.

use crate::model::{MediaInfo, MediaKind};
use anyhow::{Result, anyhow};
use ff::util::error::EAGAIN;
use ff::{Packet, codec, decoder, format, frame, media, software};
use ffmpeg_next as ff;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

pub fn init() {
    let _ = ff::init();
    ff::util::log::set_level(ff::util::log::Level::Fatal);
}

/// A decoded video frame, scaled and converted to opaque RGBA.
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    /// Presentation time in seconds from the start of the media.
    pub time: f64,
    /// False when the source has an alpha channel.
    pub opaque: bool,
}

fn rational_f64(r: ff::Rational) -> f64 {
    if r.numerator() > 0 && r.denominator() > 0 {
        r.numerator() as f64 / r.denominator() as f64
    } else {
        0.0
    }
}

fn is_image_format(name: &str) -> bool {
    name == "image2" || name.ends_with("_pipe")
}

/// Clockwise rotation (0/90/180/270) stored in the stream's display matrix.
fn stream_rotation(stream: &ff::Stream) -> i32 {
    unsafe {
        let par = (*stream.as_ptr()).codecpar;
        if par.is_null() {
            return 0;
        }
        let sd = ff::ffi::av_packet_side_data_get(
            (*par).coded_side_data,
            (*par).nb_coded_side_data,
            ff::ffi::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX,
        );
        if sd.is_null() || (*sd).size < 36 {
            return 0;
        }
        let angle = ff::ffi::av_display_rotation_get((*sd).data as *const i32);
        if !angle.is_finite() {
            return 0;
        }
        (((-angle).rem_euclid(360.0) / 90.0).round() as i32 * 90).rem_euclid(360)
    }
}

fn stream_start(stream: &ff::Stream) -> i64 {
    let s = stream.start_time();
    if s == ff::ffi::AV_NOPTS_VALUE { 0 } else { s }
}

fn stream_fps(stream: &ff::Stream) -> f64 {
    let avg = rational_f64(stream.avg_frame_rate());
    if avg > 0.0 && avg < 1000.0 {
        return avg;
    }
    let r = rational_f64(stream.rate());
    if r > 0.0 && r < 1000.0 { r } else { 30.0 }
}

fn video_stream(input: &format::context::Input) -> Option<ff::Stream<'_>> {
    input
        .streams()
        .filter(|s| s.parameters().medium() == media::Type::Video)
        .filter(|s| {
            !s.disposition()
                .contains(format::stream::Disposition::ATTACHED_PIC)
        })
        .max_by_key(|s| unsafe {
            let p = (*s.as_ptr()).codecpar;
            (*p).width as i64 * (*p).height as i64
        })
}

pub fn probe(path: &Path) -> Result<MediaInfo> {
    let input = format::input(path)?;
    let fmt_name = input.format().name().to_string();
    let mut duration = if input.duration() > 0 {
        input.duration() as f64 / ff::ffi::AV_TIME_BASE as f64
    } else {
        0.0
    };

    let mut info = MediaInfo {
        kind: MediaKind::Video,
        duration: 0.0,
        width: 0,
        height: 0,
        fps: 0.0,
        has_video: false,
        has_audio: false,
        rotation: 0,
        video_codec: String::new(),
        audio_codec: String::new(),
        audio_rate: 0,
        audio_channels: 0,
    };

    let mut still = false;
    if let Some(vs) = video_stream(&input) {
        let par = vs.parameters();
        let (w, h, sar) = unsafe {
            let p = par.as_ptr();
            ((*p).width, (*p).height, (*p).sample_aspect_ratio)
        };
        if w > 0 && h > 0 {
            info.has_video = true;
            info.video_codec = par.id().name().to_string();
            info.rotation = stream_rotation(&vs);
            info.fps = stream_fps(&vs);
            let mut dw = w as f64;
            if sar.num > 0 && sar.den > 0 && sar.num != sar.den {
                dw = w as f64 * sar.num as f64 / sar.den as f64;
            }
            let dw = dw.round().max(1.0) as u32;
            let (dw, dh) = if info.rotation % 180 != 0 {
                (h as u32, dw)
            } else {
                (dw, h as u32)
            };
            info.width = dw;
            info.height = dh;
            still = is_image_format(&fmt_name) || (vs.frames() == 1 && duration < 0.1);
            if vs.duration() > 0 {
                let d = vs.duration() as f64 * rational_f64(vs.time_base());
                if d > 0.0 && (duration <= 0.0 || d < duration) {
                    duration = d;
                }
            }
        }
    }

    if let Some(as_) = input.streams().best(media::Type::Audio) {
        let par = as_.parameters();
        info.has_audio = true;
        info.audio_codec = par.id().name().to_string();
        unsafe {
            let p = par.as_ptr();
            info.audio_rate = (*p).sample_rate.max(0) as u32;
            info.audio_channels = (*p).ch_layout.nb_channels.max(0) as u16;
        }
    }

    info.kind = if info.has_video {
        if still {
            MediaKind::Image
        } else {
            MediaKind::Video
        }
    } else if info.has_audio {
        MediaKind::Audio
    } else {
        return Err(anyhow!("no audio or video streams"));
    };
    if info.kind == MediaKind::Image {
        info.has_audio = false;
        info.duration = 0.0;
    } else {
        if duration <= 0.0 {
            return Err(anyhow!("unknown duration"));
        }
        info.duration = duration;
    }
    Ok(info)
}

// ---------------------------------------------------------------------------------------------
// Video

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScaleQuality {
    Fast,
    High,
}

/// FFmpeg's dynamic scaler (`sws_scale_frame`), which takes the conversion from frame
/// metadata and can use several threads.
struct Scaler {
    ctx: *mut ff::ffi::SwsContext,
    dst: (u32, u32),
    out: frame::Video,
}

pub struct VideoDecoder {
    input: format::context::Input,
    stream: usize,
    decoder: decoder::Video,
    tb: f64,
    start: i64,
    frame_dur: f64,
    rotation: i32,
    still: bool,
    eof_sent: bool,
    at_end: bool,
    cur: Option<(f64, frame::Video)>,
    scaler: Option<Scaler>,
    last_out: Option<(f64, u32, u32, Arc<VideoFrame>)>,
    quality: ScaleQuality,
}

impl VideoDecoder {
    pub fn open(path: &Path, threads: usize, quality: ScaleQuality) -> Result<Self> {
        let input = format::input(path)?;
        let st = video_stream(&input).ok_or_else(|| anyhow!("no video stream"))?;
        let stream = st.index();
        let tb = rational_f64(st.time_base());
        let start = stream_start(&st);
        let frame_dur = 1.0 / stream_fps(&st);
        let rotation = stream_rotation(&st);
        let mut ctx = codec::context::Context::from_parameters(st.parameters())?;
        // The struct has an extra field on older FFmpeg versions.
        #[allow(clippy::needless_update)]
        ctx.set_threading(codec::threading::Config {
            kind: codec::threading::Type::Frame,
            count: threads,
            ..Default::default()
        });
        let mut dec = ctx.decoder();
        dec.set_packet_time_base(st.time_base());
        let decoder = dec.video()?;
        let still = is_image_format(input.format().name());
        Ok(Self {
            input,
            stream,
            decoder,
            tb,
            start,
            frame_dur,
            rotation,
            still,
            eof_sent: false,
            at_end: false,
            cur: None,
            scaler: None,
            last_out: None,
            quality,
        })
    }

    fn feed(&mut self) -> Result<()> {
        loop {
            let mut pkt = Packet::empty();
            match pkt.read(&mut self.input) {
                Ok(()) => {
                    if pkt.stream() != self.stream {
                        continue;
                    }
                    match self.decoder.send_packet(&pkt) {
                        Ok(()) => return Ok(()),
                        Err(ff::Error::InvalidData) => continue,
                        Err(ff::Error::Other { errno }) if errno == EAGAIN => return Ok(()),
                        Err(e) => return Err(e.into()),
                    }
                }
                Err(ff::Error::InvalidData) => continue,
                Err(_) => {
                    let _ = self.decoder.send_eof();
                    self.eof_sent = true;
                    return Ok(());
                }
            }
        }
    }

    fn decode_next(&mut self) -> Result<Option<(f64, frame::Video)>> {
        loop {
            let mut f = frame::Video::empty();
            match self.decoder.receive_frame(&mut f) {
                Ok(()) => {
                    let ts = f.timestamp().or(f.pts()).unwrap_or(0);
                    let t = (ts - self.start) as f64 * self.tb;
                    return Ok(Some((t, f)));
                }
                Err(ff::Error::Eof) => {
                    self.at_end = true;
                    return Ok(None);
                }
                Err(ff::Error::Other { errno }) if errno == EAGAIN => {}
                Err(ff::Error::InvalidData) => {}
                Err(e) => return Err(e.into()),
            }
            if self.eof_sent {
                self.at_end = true;
                return Ok(None);
            }
            self.feed()?;
        }
    }

    fn seek(&mut self, t: f64) {
        let secs = t + self.start as f64 * self.tb;
        let ts = (secs * ff::ffi::AV_TIME_BASE as f64) as i64;
        if self.input.seek(ts, ..ts).is_err() {
            let _ = self.input.seek(i64::MIN, ..);
        }
        self.decoder.flush();
        self.eof_sent = false;
        self.at_end = false;
        self.cur = None;
    }

    /// The frame shown at `t` seconds, scaled to `w`×`h` (display orientation).
    pub fn frame_at(&mut self, t: f64, w: u32, h: u32) -> Result<Option<Arc<VideoFrame>>> {
        if self.still {
            if self.cur.is_none() {
                self.cur = self.decode_next()?;
            }
            return self.output(w, h);
        }
        let t = t.max(0.0);
        let half = self.frame_dur * 0.5;
        let need_seek = match &self.cur {
            Some((ct, _)) => {
                if (t - ct).abs() <= half + 1e-6 || (self.at_end && t > *ct) {
                    return self.output(w, h);
                }
                t < *ct - half || t > *ct + 2.0
            }
            None => true,
        };
        let mut backoff = 0.0;
        if need_seek {
            self.seek(t);
        }
        let mut first = need_seek;
        while let Some((ft, f)) = self.decode_next()? {
            // Some demuxers land after the target: step further back once or twice.
            if first && ft > t + half && t > half && backoff < 8.0 {
                backoff = if backoff == 0.0 { 2.0 } else { backoff * 2.0 };
                self.seek((t - backoff).max(0.0));
                continue;
            }
            first = false;
            self.cur = Some((ft, f));
            if ft > t - half {
                break;
            }
        }
        self.output(w, h)
    }

    fn output(&mut self, w: u32, h: u32) -> Result<Option<Arc<VideoFrame>>> {
        let Some((t, f)) = &self.cur else {
            return Ok(None);
        };
        let w = w.max(1);
        let h = h.max(1);
        if let Some((lt, lw, lh, img)) = &self.last_out
            && *lt == *t
            && *lw == w
            && *lh == h
        {
            return Ok(Some(img.clone()));
        }
        let (sw, sh) = if self.rotation % 180 != 0 {
            (h, w)
        } else {
            (w, h)
        };
        let src = (f.format(), f.width(), f.height());
        if self.scaler.as_ref().is_none_or(|s| s.dst != (sw, sh)) {
            use software::scaling::Flags;
            let (flags, threads) = match self.quality {
                ScaleQuality::Fast => (Flags::BILINEAR, 2),
                ScaleQuality::High => (Flags::BICUBIC | Flags::FULL_CHR_H_INT, 0),
            };
            self.scaler = Some(Scaler::new(flags.bits() as u32, threads, sw, sh)?);
        }
        let s = self.scaler.as_mut().unwrap();
        s.run(f)?;
        let stride = s.out.stride(0);
        let data = s.out.data(0);
        let row = sw as usize * 4;
        let mut buf = vec![0u8; row * sh as usize];
        for y in 0..sh as usize {
            buf[y * row..(y + 1) * row].copy_from_slice(&data[y * stride..y * stride + row]);
        }
        let opaque = src
            .0
            .descriptor()
            .is_none_or(|d| unsafe { (*d.as_ptr()).flags } & (1 << 7) == 0);
        let (buf, ow, oh) = rotate(buf, sw, sh, self.rotation);
        let img = Arc::new(VideoFrame {
            width: ow,
            height: oh,
            data: buf,
            time: *t,
            opaque,
        });
        self.last_out = Some((*t, w, h, img.clone()));
        Ok(Some(img))
    }
}

impl Scaler {
    fn new(flags: u32, threads: i32, w: u32, h: u32) -> Result<Self> {
        let ctx = unsafe { ff::ffi::sws_alloc_context() };
        if ctx.is_null() {
            return Err(anyhow!("could not allocate a scaler"));
        }
        unsafe {
            (*ctx).flags = flags;
            (*ctx).threads = threads;
        }
        Ok(Self {
            ctx,
            dst: (w, h),
            out: frame::Video::new(format::Pixel::RGBA, w, h),
        })
    }

    /// Converts `f` into `self.out` (RGBA). Colour metadata the file leaves unset is
    /// guessed the way players do: BT.709 for HD, BT.601 for SD, limited range for YUV.
    fn run(&mut self, f: &frame::Video) -> Result<()> {
        use ff::ffi::{AVColorRange, AVColorSpace};
        let mut src = f.clone();
        let is_rgb = f
            .format()
            .descriptor()
            .is_some_and(|d| unsafe { (*d.as_ptr()).flags } & (1 << 5) != 0);
        let full = matches!(
            f.format(),
            format::Pixel::YUVJ420P | format::Pixel::YUVJ422P | format::Pixel::YUVJ444P
        );
        unsafe {
            let p = src.as_mut_ptr();
            if !is_rgb {
                if (*p).colorspace == AVColorSpace::AVCOL_SPC_UNSPECIFIED {
                    (*p).colorspace = if (*p).height >= 720 {
                        AVColorSpace::AVCOL_SPC_BT709
                    } else {
                        AVColorSpace::AVCOL_SPC_SMPTE170M
                    };
                }
                if (*p).color_range == AVColorRange::AVCOL_RANGE_UNSPECIFIED {
                    (*p).color_range = if full {
                        AVColorRange::AVCOL_RANGE_JPEG
                    } else {
                        AVColorRange::AVCOL_RANGE_MPEG
                    };
                }
            }
            let o = self.out.as_mut_ptr();
            (*o).color_range = AVColorRange::AVCOL_RANGE_JPEG;
            (*o).colorspace = AVColorSpace::AVCOL_SPC_RGB;
            // Same primaries and transfer: convert the matrix only, no gamut mapping.
            (*o).color_primaries = (*p).color_primaries;
            (*o).color_trc = (*p).color_trc;
            let r = ff::ffi::sws_scale_frame(self.ctx, o, p);
            if r < 0 {
                return Err(anyhow!("scaling failed: {}", ff::Error::from(r)));
            }
        }
        Ok(())
    }
}

impl Drop for Scaler {
    fn drop(&mut self) {
        unsafe { ff::ffi::sws_free_context(&mut self.ctx) }
    }
}

// The scaler is only ever used by the thread that owns its decoder.
unsafe impl Send for Scaler {}

/// Rotates an RGBA buffer clockwise by 0/90/180/270 degrees.
fn rotate(src: Vec<u8>, w: u32, h: u32, rot: i32) -> (Vec<u8>, u32, u32) {
    let (w, h) = (w as usize, h as usize);
    let px: &[u32] = bytemuck::cast_slice(&src);
    match rot {
        90 | 270 => {
            let mut dst = vec![0u32; w * h];
            for y in 0..h {
                for x in 0..w {
                    let (dx, dy) = if rot == 90 {
                        (h - 1 - y, x)
                    } else {
                        (y, w - 1 - x)
                    };
                    dst[dy * h + dx] = px[y * w + x];
                }
            }
            (bytemuck::cast_slice(&dst).to_vec(), h as u32, w as u32)
        }
        180 => {
            let dst: Vec<u32> = px.iter().rev().copied().collect();
            (bytemuck::cast_slice(&dst).to_vec(), w as u32, h as u32)
        }
        _ => (src, w as u32, h as u32),
    }
}

// ---------------------------------------------------------------------------------------------
// Audio

pub struct AudioDecoder {
    input: format::context::Input,
    stream: usize,
    decoder: decoder::Audio,
    tb: f64,
    start: i64,
    rate: u32,
    resampler: Option<(software::resampling::Context, (format::Sample, u64, u32))>,
    /// Interleaved stereo samples starting at `buf_pos`.
    buf: VecDeque<f32>,
    buf_pos: i64,
    synced: bool,
    eof_sent: bool,
    at_end: bool,
}

impl AudioDecoder {
    pub fn open(path: &Path, rate: u32) -> Result<Self> {
        let input = format::input(path)?;
        let st = input
            .streams()
            .best(media::Type::Audio)
            .ok_or_else(|| anyhow!("no audio stream"))?;
        let stream = st.index();
        let tb = rational_f64(st.time_base());
        let start = stream_start(&st);
        let mut dec = codec::context::Context::from_parameters(st.parameters())?.decoder();
        dec.set_packet_time_base(st.time_base());
        let decoder = dec.audio()?;
        Ok(Self {
            input,
            stream,
            decoder,
            tb,
            start,
            rate,
            resampler: None,
            buf: VecDeque::new(),
            buf_pos: 0,
            synced: false,
            eof_sent: false,
            at_end: false,
        })
    }

    fn seek(&mut self, pos: i64) {
        let secs = pos as f64 / self.rate as f64 + self.start as f64 * self.tb;
        let ts = (secs * ff::ffi::AV_TIME_BASE as f64) as i64;
        if self.input.seek(ts, ..ts).is_err() {
            let _ = self.input.seek(i64::MIN, ..);
        }
        self.decoder.flush();
        self.resampler = None;
        self.buf.clear();
        self.synced = false;
        self.eof_sent = false;
        self.at_end = false;
    }

    fn feed(&mut self) -> Result<()> {
        loop {
            let mut pkt = Packet::empty();
            match pkt.read(&mut self.input) {
                Ok(()) => {
                    if pkt.stream() != self.stream {
                        continue;
                    }
                    match self.decoder.send_packet(&pkt) {
                        Ok(()) => return Ok(()),
                        Err(ff::Error::InvalidData) => continue,
                        Err(ff::Error::Other { errno }) if errno == EAGAIN => return Ok(()),
                        Err(e) => return Err(e.into()),
                    }
                }
                Err(ff::Error::InvalidData) => continue,
                Err(_) => {
                    let _ = self.decoder.send_eof();
                    self.eof_sent = true;
                    return Ok(());
                }
            }
        }
    }

    /// Decodes one more frame into the buffer. Returns false at the end of the stream.
    fn decode_more(&mut self) -> Result<bool> {
        loop {
            let mut f = frame::Audio::empty();
            match self.decoder.receive_frame(&mut f) {
                Ok(()) => {
                    self.push_frame(&f)?;
                    return Ok(true);
                }
                Err(ff::Error::Eof) => {
                    self.at_end = true;
                    return Ok(false);
                }
                Err(ff::Error::Other { errno }) if errno == EAGAIN => {}
                Err(ff::Error::InvalidData) => {}
                Err(e) => return Err(e.into()),
            }
            if self.eof_sent {
                self.at_end = true;
                return Ok(false);
            }
            self.feed()?;
        }
    }

    fn push_frame(&mut self, f: &frame::Audio) -> Result<()> {
        if f.samples() == 0 || f.rate() == 0 {
            return Ok(());
        }
        let mut layout = f.channel_layout();
        if layout.is_empty() || layout.channels() != f.channels() as i32 {
            layout = ff::ChannelLayout::default(f.channels() as i32);
        }
        // Mono plays at full level on both channels (swresample would lower it by 3 dB).
        let mono = layout.channels() == 1;
        let out_layout = if mono {
            ff::ChannelLayout::MONO
        } else {
            ff::ChannelLayout::STEREO
        };
        let key = (
            f.format(),
            layout.bits() ^ ((layout.channels() as u64) << 56),
            f.rate(),
        );
        if self.resampler.as_ref().is_none_or(|(_, k)| *k != key) {
            let ctx = software::resampling::Context::get(
                f.format(),
                layout,
                f.rate(),
                format::Sample::F32(format::sample::Type::Packed),
                out_layout,
                self.rate,
            )?;
            self.resampler = Some((ctx, key));
        }
        if !self.synced {
            let ts = f.timestamp().or(f.pts()).unwrap_or(self.start);
            let secs = (ts - self.start) as f64 * self.tb;
            self.buf_pos = (secs * self.rate as f64).round() as i64;
            self.synced = true;
        }
        let cap = (f.samples() as u64 * self.rate as u64 / f.rate() as u64) as usize + 256;
        let mut out = frame::Audio::new(
            format::Sample::F32(format::sample::Type::Packed),
            cap,
            out_layout,
        );
        // The input frame's layout may be unset; give the resampler the one it expects.
        let mut input = f.clone();
        input.set_channel_layout(layout);
        let (ctx, _) = self.resampler.as_mut().unwrap();
        ctx.run(&input, &mut out)?;
        let n = out.samples();
        if n > 0 && mono {
            let floats: &[f32] = bytemuck::cast_slice(&out.data(0)[..n * 4]);
            self.buf.extend(floats.iter().flat_map(|&s| [s, s]));
        } else if n > 0 {
            let floats: &[f32] = bytemuck::cast_slice(&out.data(0)[..n * 8]);
            self.buf.extend(floats.iter().copied());
        }
        Ok(())
    }

    /// Fills `out` (interleaved stereo) with the samples starting at sample `pos` of the
    /// media (at the decoder's output rate). Silence outside the media.
    pub fn read(&mut self, pos: i64, out: &mut [f32]) -> Result<()> {
        let n = (out.len() / 2) as i64;
        let buffered = (self.buf.len() / 2) as i64;
        if !self.synced
            || pos < self.buf_pos
            || pos > self.buf_pos + buffered + self.rate as i64 / 2
        {
            if pos < 0 && pos + n <= 0 {
                out.fill(0.0);
                return Ok(());
            }
            // Start a little early, as an MP3's first frames after a seek can be silent. MP3s
            // without a seek table can also land after the requested spot, or the end: go further back.
            let mut back = self.rate as i64 / 10;
            loop {
                self.seek((pos - back).max(0));
                if (self.decode_more()? && self.buf_pos <= pos) || back >= pos {
                    break;
                }
                back *= 8;
            }
        }
        while !self.at_end
            && (!self.synced || self.buf_pos + ((self.buf.len() / 2) as i64) < pos + n)
        {
            if !self.decode_more()? {
                break;
            }
        }
        if self.synced && pos > self.buf_pos {
            let drop = ((pos - self.buf_pos) as usize).min(self.buf.len() / 2);
            self.buf.drain(..drop * 2);
            self.buf_pos += drop as i64;
        }
        let (a, b) = self.buf.as_slices();
        let get = |i: usize| if i < a.len() { a[i] } else { b[i - a.len()] };
        let avail = (self.buf.len() / 2) as i64;
        for i in 0..n {
            let idx = pos + i - self.buf_pos;
            let o = (2 * i) as usize;
            if self.synced && idx >= 0 && idx < avail {
                out[o] = get(2 * idx as usize);
                out[o + 1] = get(2 * idx as usize + 1);
            } else {
                out[o] = 0.0;
                out[o + 1] = 0.0;
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Thumbnails and waveforms

/// Fits `w`×`h` inside `max_w`×`max_h`, keeping the aspect ratio.
pub fn fit_size(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (max_w.max(1), max_h.max(1));
    }
    let s = (max_w as f64 / w as f64).min(max_h as f64 / h as f64);
    (
        ((w as f64 * s).round() as u32).max(1),
        ((h as f64 * s).round() as u32).max(1),
    )
}

pub fn thumbnail(path: &Path, info: &MediaInfo, max_w: u32, max_h: u32) -> Result<VideoFrame> {
    let mut dec = VideoDecoder::open(path, 2, ScaleQuality::High)?;
    let (w, h) = fit_size(info.width, info.height, max_w, max_h);
    let t = (info.duration * 0.1).min(1.0);
    let f = dec.frame_at(t, w, h)?.ok_or_else(|| anyhow!("no frames"))?;
    Ok(Arc::try_unwrap(f).unwrap_or_else(|a| VideoFrame {
        width: a.width,
        height: a.height,
        data: a.data.clone(),
        time: a.time,
        opaque: a.opaque,
    }))
}

/// Peak levels, `WAVEFORM_RATE` values per second.
pub const WAVEFORM_RATE: u32 = 100;

pub fn waveform(path: &Path, duration: f64) -> Result<Vec<f32>> {
    const RATE: u32 = 8000;
    let per_bucket = (RATE / WAVEFORM_RATE) as usize;
    let mut dec = AudioDecoder::open(path, RATE)?;
    let total = (duration * RATE as f64).ceil() as i64;
    let mut peaks = Vec::with_capacity((duration * WAVEFORM_RATE as f64) as usize + 1);
    let mut block = vec![0f32; per_bucket * 200 * 2];
    let mut pos = 0i64;
    while pos < total {
        dec.read(pos, &mut block)?;
        for chunk in block.chunks(per_bucket * 2) {
            let p = chunk.iter().fold(0f32, |m, s| m.max(s.abs()));
            peaks.push(p.min(1.0));
        }
        pos += (block.len() / 2) as i64;
    }
    peaks.truncate((duration * WAVEFORM_RATE as f64).ceil() as usize);
    Ok(peaks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil;

    fn red_at(dec: &mut VideoDecoder, t: f64) -> i32 {
        let f = dec.frame_at(t, 160, 120).unwrap().unwrap();
        let i = ((60 * 160) + 80) * 4;
        f.data[i] as i32
    }

    #[test]
    fn probe_kinds() {
        init();
        let v = probe(&testutil::counter()).unwrap();
        assert_eq!(v.kind, MediaKind::Video);
        assert_eq!((v.width, v.height), (160, 120));
        assert!((v.fps - 30.0).abs() < 0.01);
        assert!((v.duration - 3.0).abs() < 0.1, "{}", v.duration);
        assert!(v.has_audio);
        let a = probe(&testutil::tone()).unwrap();
        assert_eq!(a.kind, MediaKind::Audio);
        assert!(!a.has_video);
        let s = probe(&testutil::still()).unwrap();
        assert_eq!(s.kind, MediaKind::Image);
        assert_eq!((s.width, s.height), (200, 100));
    }

    #[test]
    fn frame_accurate_seeking() {
        init();
        let mut dec = VideoDecoder::open(&testutil::counter(), 4, ScaleQuality::High).unwrap();
        // Forward, backward, far jumps and sequential steps.
        for n in [0i32, 1, 2, 45, 44, 89, 10, 11, 12, 60, 31, 30, 29, 0] {
            let r = red_at(&mut dec, n as f64 / 30.0);
            assert!((r - 2 * n).abs() <= 3, "frame {n}: red {r}");
        }
        // Past the end holds the last frame.
        let r = red_at(&mut dec, 10.0);
        assert!((r - 178).abs() <= 3, "last frame red {r}");
    }

    #[test]
    fn audio_decoding_and_seek() {
        init();
        let mut dec = AudioDecoder::open(&testutil::tone(), 48000).unwrap();
        let mut buf = vec![0f32; 4800 * 2];
        dec.read(0, &mut buf).unwrap();
        let rms = (buf.iter().map(|s| s * s).sum::<f32>() / buf.len() as f32).sqrt();
        // ffmpeg's sine source has amplitude 1/8.
        assert!((rms - 0.125 / 2f32.sqrt()).abs() < 0.005, "rms {rms}");
        // 1 kHz -> 200 zero crossings in 0.1 s per channel.
        let crossings = buf
            .chunks(2)
            .map(|c| c[0])
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        assert!((195..=205).contains(&crossings), "{crossings}");
        // Seek far, then continue sequentially; then past the end is silence.
        dec.read(48000, &mut buf).unwrap();
        assert!(buf.iter().any(|s| s.abs() > 0.1));
        dec.read(48000 + 4800, &mut buf).unwrap();
        assert!(buf.iter().any(|s| s.abs() > 0.1));
        dec.read(48000 * 5, &mut buf).unwrap();
        assert!(buf.iter().all(|s| *s == 0.0));
        // Before the start is silence too.
        dec.read(-9600, &mut buf).unwrap();
        assert!(buf.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn mp3_without_seek_table_has_no_silent_start() {
        init();
        let mut buf = vec![0f32; 480 * 2];
        for secs in 1..10 {
            let mut dec = AudioDecoder::open(&testutil::vbr(), 48000).unwrap();
            dec.read(48000 * secs, &mut buf).unwrap();
            assert!(buf.iter().any(|s| s.abs() > 0.05), "silent at {secs} s");
        }
    }

    #[test]
    fn resampled_audio_from_video() {
        init();
        let mut dec = AudioDecoder::open(&testutil::counter(), 48000).unwrap();
        let mut buf = vec![0f32; 48000 * 2];
        dec.read(24000, &mut buf).unwrap();
        let crossings = buf
            .chunks(2)
            .map(|c| c[0])
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        assert!((870..=890).contains(&crossings), "{crossings}");
    }

    #[test]
    fn rotated_phone_video() {
        init();
        let p = testutil::rotated();
        let info = probe(&p).unwrap();
        assert_eq!(
            (info.width, info.height),
            (120, 160),
            "portrait display size"
        );
        assert_eq!(info.rotation, 270, "90 degrees counter-clockwise");
        let mut dec = VideoDecoder::open(&p, 2, ScaleQuality::High).unwrap();
        let f = dec.frame_at(0.0, 120, 160).unwrap().unwrap();
        assert_eq!((f.width, f.height), (120, 160));
        let px = |x: usize, y: usize| f.data[(y * 120 + x) * 4] as i32;
        // The red top-left quadrant ends up bottom-left after a CCW turn.
        assert!(px(30, 120) > 200, "bottom-left red: {}", px(30, 120));
        assert!(px(30, 40) < 40, "top-left black: {}", px(30, 40));
        assert!(px(90, 120) < 40, "bottom-right black: {}", px(90, 120));
    }

    #[test]
    fn thumbnails_and_waveforms() {
        init();
        let info = probe(&testutil::bars()).unwrap();
        let t = thumbnail(&testutil::bars(), &info, 64, 64).unwrap();
        assert_eq!((t.width, t.height), (64, 48));
        let w = waveform(&testutil::bars(), info.duration).unwrap();
        assert!((w.len() as i64 - 200).abs() <= 2, "{}", w.len());
        assert!(w[50] > 0.05);
        let still = probe(&testutil::still()).unwrap();
        let t = thumbnail(&testutil::still(), &still, 100, 100).unwrap();
        assert_eq!((t.width, t.height), (100, 50));
        // Blue-ish.
        assert!(t.data[2] > 150 && t.data[0] < 60, "{:?}", &t.data[..4]);
    }
}
