//! The compositor: renders one timeline frame into an RGBA canvas. Preview and export
//! both go through here, so what you see is what you export.
//!
//! Clips that sit still are decoded at exactly their size on screen and copied in. Clips
//! that move, zoom or rotate (keyframes, rotation, the zoom transition) are decoded at a
//! fixed size step and drawn with a bilinear sampler, which gives smooth sub-pixel motion
//! without asking the decoder for a new size every frame.

use crate::decode::{VideoFrame, fit_size};
use crate::effects;
use crate::model::{
    Clip, ClipSource, MediaInfo, MediaKind, Project, TextStyle, Track, TrackKind, TransitionKind,
};
use crate::text::{TextCache, TextImage};
use rayon::prelude::*;
use std::path::Path;
use std::sync::Arc;

/// Premultiplied RGBA8, one `u32` per pixel (byte order R, G, B, A in memory).
#[derive(Clone, Default)]
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u32>,
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            px: vec![0; w as usize * h as usize],
        }
    }

    fn reset(&mut self, w: u32, h: u32) {
        self.w = w;
        self.h = h;
        self.px.clear();
        self.px.resize(w as usize * h as usize, 0);
    }

    pub fn fill(&mut self, c: [u8; 4]) {
        self.px.fill(u32::from_ne_bytes(c));
    }

    pub fn bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.px)
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        bytemuck::cast_slice_mut(&mut self.px)
    }

    fn stride(&self) -> usize {
        self.w as usize * 4
    }
}

/// What a frame request gave.
pub enum Fetched {
    Frame(Arc<VideoFrame>),
    /// The file isn't there (not synced yet, moved or deleted).
    Offline,
    /// The file is there but produced no picture.
    Nothing,
}

/// Supplies decoded frames for media clips.
pub trait FrameProvider {
    /// The frame of `path` at `secs`, scaled to `w`×`h`.
    fn video_frame(&mut self, clip: &Clip, path: &Path, secs: f64, w: u32, h: u32) -> Fetched;
}

#[inline(always)]
pub(crate) fn mul255(a: u32, b: u32) -> u32 {
    let t = a * b + 128;
    (t + (t >> 8)) >> 8
}

fn alpha_u8(a: f32) -> u32 {
    (a.clamp(0.0, 1.0) * 255.0).round() as u32
}

/// Clipped rectangle copy parameters: (src x, src y, dst x, dst y, width, height).
fn clip_rect(
    sw: u32,
    sh: u32,
    dw: u32,
    dh: u32,
    x0: i32,
    y0: i32,
) -> Option<(usize, usize, usize, usize, usize, usize)> {
    let (sx, dx) = if x0 < 0 { (-x0, 0) } else { (0, x0) };
    let (sy, dy) = if y0 < 0 { (-y0, 0) } else { (0, y0) };
    let w = (sw as i32 - sx).min(dw as i32 - dx);
    let h = (sh as i32 - sy).min(dh as i32 - dy);
    if w <= 0 || h <= 0 {
        return None;
    }
    Some((
        sx as usize,
        sy as usize,
        dx as usize,
        dy as usize,
        w as usize,
        h as usize,
    ))
}

/// Draws a straight-alpha frame onto the canvas at `(x0, y0)` with an opacity.
pub fn blit_frame(dst: &mut Canvas, src: &VideoFrame, x0: i32, y0: i32, alpha: f32) {
    let a = alpha_u8(alpha);
    if a == 0 {
        return;
    }
    let Some((sx, sy, dx, dy, w, h)) = clip_rect(src.width, src.height, dst.w, dst.h, x0, y0)
    else {
        return;
    };
    let ss = src.width as usize * 4;
    let ds = dst.stride();
    let opaque = src.opaque;
    dst.bytes_mut()
        .par_chunks_mut(ds)
        .enumerate()
        .skip(dy)
        .take(h)
        .for_each(|(y, row)| {
            let s = &src.data[(y - dy + sy) * ss + sx * 4..][..w * 4];
            let d = &mut row[dx * 4..][..w * 4];
            if opaque && a == 255 {
                d.copy_from_slice(s);
                return;
            }
            for (dp, sp) in d
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(s.as_chunks::<4>().0)
            {
                let sa = mul255(sp[3] as u32, a);
                let ia = 255 - sa;
                dp[0] = (mul255(sp[0] as u32, sa) + mul255(dp[0] as u32, ia)) as u8;
                dp[1] = (mul255(sp[1] as u32, sa) + mul255(dp[1] as u32, ia)) as u8;
                dp[2] = (mul255(sp[2] as u32, sa) + mul255(dp[2] as u32, ia)) as u8;
                dp[3] = (sa + mul255(dp[3] as u32, ia)) as u8;
            }
        });
}

/// Draws a premultiplied image onto the canvas with an opacity.
pub fn blit_premul(dst: &mut Canvas, src: &TextImage, x0: i32, y0: i32, alpha: f32) {
    let a = alpha_u8(alpha);
    if a == 0 {
        return;
    }
    let Some((sx, sy, dx, dy, w, h)) = clip_rect(src.w, src.h, dst.w, dst.h, x0, y0) else {
        return;
    };
    let ss = src.w as usize * 4;
    let ds = dst.stride();
    dst.bytes_mut()
        .par_chunks_mut(ds)
        .enumerate()
        .skip(dy)
        .take(h)
        .for_each(|(y, row)| {
            let s = &src.data[(y - dy + sy) * ss + sx * 4..][..w * 4];
            let d = &mut row[dx * 4..][..w * 4];
            for (dp, sp) in d
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(s.as_chunks::<4>().0)
            {
                if sp[3] == 0 {
                    continue;
                }
                let sa = mul255(sp[3] as u32, a);
                let ia = 255 - sa;
                for k in 0..3 {
                    dp[k] = (mul255(sp[k] as u32, a) + mul255(dp[k] as u32, ia)).min(255) as u8;
                }
                dp[3] = (sa + mul255(dp[3] as u32, ia)) as u8;
            }
        });
}

/// Fills the whole canvas with an unmultiplied colour at an opacity.
pub fn fill_over(dst: &mut Canvas, color: [u8; 4], alpha: f32) {
    let (w, h) = (dst.w, dst.h);
    fill_rect(dst, 0, 0, w, h, color, alpha);
}

/// Fills a rectangle (clipped to the canvas) with an unmultiplied colour at an opacity.
fn fill_rect(dst: &mut Canvas, x0: i32, y0: i32, w: u32, h: u32, color: [u8; 4], alpha: f32) {
    let sa = mul255(color[3] as u32, alpha_u8(alpha));
    if sa == 0 {
        return;
    }
    let Some((_, _, dx, dy, w, h)) = clip_rect(w, h, dst.w, dst.h, x0, y0) else {
        return;
    };
    let c = [
        mul255(color[0] as u32, sa),
        mul255(color[1] as u32, sa),
        mul255(color[2] as u32, sa),
    ];
    let ia = 255 - sa;
    let ds = dst.stride();
    dst.bytes_mut()
        .par_chunks_mut(ds)
        .skip(dy)
        .take(h)
        .for_each(|row| {
            for dp in row[dx * 4..(dx + w) * 4].as_chunks_mut::<4>().0 {
                dp[0] = (c[0] + mul255(dp[0] as u32, ia)) as u8;
                dp[1] = (c[1] + mul255(dp[1] as u32, ia)) as u8;
                dp[2] = (c[2] + mul255(dp[2] as u32, ia)) as u8;
                dp[3] = (sa + mul255(dp[3] as u32, ia)) as u8;
            }
        });
}

/// An image to draw with [`draw_transformed`].
struct Src<'a> {
    data: &'a [u8],
    w: u32,
    h: u32,
    /// Already premultiplied (text) rather than straight alpha (video).
    premul: bool,
    /// Every pixel opaque: no need to premultiply.
    opaque: bool,
}

/// Draws `src` centred at `(cx, cy)`, scaled by `k` canvas pixels per source pixel and
/// rotated `deg` degrees clockwise, with bilinear filtering and anti-aliased edges.
fn draw_transformed(dst: &mut Canvas, src: &Src, cx: f32, cy: f32, k: f32, deg: f32, alpha: f32) {
    let a = alpha_u8(alpha);
    if a == 0 || k <= 0.0 || src.w == 0 || src.h == 0 {
        return;
    }
    let (sin, cos) = (deg.to_radians() as f64).sin_cos();
    let (cx, cy, k) = (cx as f64, cy as f64, k as f64);
    let (hw, hh) = (src.w as f64 / 2.0, src.h as f64 / 2.0);
    // Bounding box of the transformed image.
    let mut bx0 = f64::MAX;
    let mut bx1 = f64::MIN;
    let mut by0 = f64::MAX;
    let mut by1 = f64::MIN;
    for (px, py) in [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)] {
        let x = cx + k * (cos * px - sin * py);
        let y = cy + k * (sin * px + cos * py);
        bx0 = bx0.min(x);
        bx1 = bx1.max(x);
        by0 = by0.min(y);
        by1 = by1.max(y);
    }
    let x0 = (bx0.floor() as i64 - 1).clamp(0, dst.w as i64) as usize;
    let x1 = (bx1.ceil() as i64 + 1).clamp(0, dst.w as i64) as usize;
    let y0 = (by0.floor() as i64 - 1).clamp(0, dst.h as i64) as usize;
    let y1 = (by1.ceil() as i64 + 1).clamp(0, dst.h as i64) as usize;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    // Source position of a canvas pixel centre, minus half a texel for bilinear lookup.
    let du = cos / k;
    let dv = -sin / k;
    let (sw, sh) = (src.w as i64, src.h as i64);
    let ss = src.w as usize * 4;
    let ds = dst.stride();
    let fetch = |x: i64, y: i64| -> [u32; 4] {
        if x < 0 || y < 0 || x >= sw || y >= sh {
            return [0; 4];
        }
        let i = y as usize * ss + x as usize * 4;
        let p = &src.data[i..i + 4];
        let al = p[3] as u32;
        if src.premul || (src.opaque && al == 255) {
            [p[0] as u32, p[1] as u32, p[2] as u32, al]
        } else {
            [
                mul255(p[0] as u32, al),
                mul255(p[1] as u32, al),
                mul255(p[2] as u32, al),
                al,
            ]
        }
    };
    dst.bytes_mut()
        .par_chunks_mut(ds)
        .enumerate()
        .skip(y0)
        .take(y1 - y0)
        .for_each(|(y, row)| {
            let ry = y as f64 + 0.5 - cy;
            let rx0 = x0 as f64 + 0.5 - cx;
            let u0 = (cos * rx0 + sin * ry) / k + hw - 0.5;
            let v0 = (-sin * rx0 + cos * ry) / k + hh - 0.5;
            // Only the span where the lookup can touch the image.
            let span = |s0: f64, ds: f64, lim: f64| -> (f64, f64) {
                if ds.abs() < 1e-12 {
                    if s0 > -1.0 && s0 < lim {
                        (0.0, f64::MAX)
                    } else {
                        (1.0, 0.0)
                    }
                } else {
                    let a = (-1.0 - s0) / ds;
                    let b = (lim - s0) / ds;
                    (a.min(b), a.max(b))
                }
            };
            let (ua, ub) = span(u0, du, src.w as f64);
            let (va, vb) = span(v0, dv, src.h as f64);
            let lo = ua.max(va).max(0.0).floor() as usize;
            let hi = (ub.min(vb).ceil() as i64).clamp(0, (x1 - x0) as i64) as usize;
            for i in lo..hi {
                let u = u0 + du * i as f64;
                let v = v0 + dv * i as f64;
                let (fu, fv) = (u.floor(), v.floor());
                let (ix, iy) = (fu as i64, fv as i64);
                let fx = ((u - fu) * 256.0) as u32;
                let fy = ((v - fv) * 256.0) as u32;
                let (t00, t10, t01, t11) = (
                    fetch(ix, iy),
                    fetch(ix + 1, iy),
                    fetch(ix, iy + 1),
                    fetch(ix + 1, iy + 1),
                );
                let w00 = (256 - fx) * (256 - fy);
                let w10 = fx * (256 - fy);
                let w01 = (256 - fx) * fy;
                let w11 = fx * fy;
                let mut c = [0u32; 4];
                for ch in 0..4 {
                    c[ch] = (t00[ch] * w00 + t10[ch] * w10 + t01[ch] * w01 + t11[ch] * w11 + 32768)
                        >> 16;
                }
                if c[3] == 0 {
                    continue;
                }
                let sa = mul255(c[3], a);
                let ia = 255 - sa;
                let dp = &mut row[(x0 + i) * 4..(x0 + i) * 4 + 4];
                for ch in 0..3 {
                    dp[ch] = (mul255(c[ch], a) + mul255(dp[ch] as u32, ia)).min(255) as u8;
                }
                dp[3] = (sa + mul255(dp[3] as u32, ia)).min(255) as u8;
            }
        });
}

/// `out = lerp(a, b, weight(x, y)) over out`, all premultiplied. `weight` is 0..=255.
fn mix_over(out: &mut Canvas, a: &Canvas, b: &Canvas, weight: impl Fn(usize, usize) -> u32 + Sync) {
    let ds = out.stride();
    out.bytes_mut()
        .par_chunks_mut(ds)
        .zip(a.bytes().par_chunks(ds))
        .zip(b.bytes().par_chunks(ds))
        .enumerate()
        .for_each(|(y, ((o, ra), rb))| {
            for (x, ((op, ap), bp)) in o
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(ra.as_chunks::<4>().0)
                .zip(rb.as_chunks::<4>().0)
                .enumerate()
            {
                let wb = weight(x, y);
                let wa = 255 - wb;
                let m = [
                    mul255(ap[0] as u32, wa) + mul255(bp[0] as u32, wb),
                    mul255(ap[1] as u32, wa) + mul255(bp[1] as u32, wb),
                    mul255(ap[2] as u32, wa) + mul255(bp[2] as u32, wb),
                    mul255(ap[3] as u32, wa) + mul255(bp[3] as u32, wb),
                ];
                if m[3] == 0 {
                    continue;
                }
                let ia = 255 - m[3].min(255);
                for k in 0..4 {
                    op[k] = (m[k] + mul255(op[k] as u32, ia)).min(255) as u8;
                }
            }
        });
}

// ---------------------------------------------------------------------------------------------

/// What a track shows at one frame.
pub enum Active<'a> {
    One(&'a Clip),
    Transition {
        a: &'a Clip,
        b: &'a Clip,
        kind: TransitionKind,
        /// 0 = all A, 1 = all B.
        p: f32,
    },
}

pub fn active_at(track: &Track, frame: i64) -> Option<Active<'_>> {
    let clips = &track.clips;
    let i = clips.partition_point(|c| c.end() <= frame);
    let c = clips.get(i).filter(|c| c.contains(frame))?;
    let progress = |cut: i64, tr: &crate::model::Transition| {
        ((frame - (cut - tr.before())) as f32 + 0.5) / tr.duration.max(1) as f32
    };
    if let Some(tr) = &c.transition_in
        && i > 0
        && clips[i - 1].end() == c.start
        && frame < c.start + tr.after()
    {
        return Some(Active::Transition {
            a: &clips[i - 1],
            b: c,
            kind: tr.kind,
            p: progress(c.start, tr),
        });
    }
    if let Some(n) = clips.get(i + 1)
        && n.start == c.end()
        && let Some(tr) = &n.transition_in
        && frame >= n.start - tr.before()
    {
        return Some(Active::Transition {
            a: c,
            b: n,
            kind: tr.kind,
            p: progress(n.start, tr),
        });
    }
    Some(Active::One(c))
}

/// Zoom levels in steps of √2, so a zooming clip only changes its decode size now and then
/// and the sampler never shrinks the image by more than ~0.7.
fn zoom_level(zoom: f32) -> f32 {
    let steps = (2.0 * zoom.max(1e-3).log2()).ceil();
    2f32.powf(steps / 2.0)
}

/// Decode size for a clip drawn by the sampler at `zoom`: a zoom level above the fitted
/// size, but no larger than the file itself (beyond that there is no more detail).
pub fn sampled_size(info: &MediaInfo, fw: u32, fh: u32, zoom: f32) -> (u32, u32) {
    let max = (info.width as f32 / fw.max(1) as f32).max(1.0);
    let s = zoom_level(zoom).min(max);
    (
        ((fw as f32 * s).round() as u32).max(1),
        ((fh as f32 * s).round() as u32).max(1),
    )
}

/// Size the compositor asks the decoder for when drawing `clip` (with `media`) at
/// `local` on a `w`×`h` canvas. The engine uses it to warm up decoders before cuts.
pub fn request_size(clip: &Clip, info: &MediaInfo, w: u32, h: u32, local: f64) -> (u32, u32) {
    let t = clip.props.transform_at(local);
    let (fw, fh) = fit_size(info.width, info.height, w, h);
    if needs_sampler(clip, t.rotation, 1.0) {
        sampled_size(info, fw, fh, t.zoom)
    } else {
        (
            (fw as f32 * t.zoom).round().max(1.0) as u32,
            (fh as f32 * t.zoom).round().max(1.0) as u32,
        )
    }
}

fn needs_sampler(clip: &Clip, rotation: f32, extra_scale: f32) -> bool {
    clip.props.has_motion() || rotation.rem_euclid(360.0).abs() > 0.01 || extra_scale != 1.0
}

struct Ctx<'a> {
    project: &'a Project,
    frame: i64,
    w: u32,
    h: u32,
    /// Canvas pixels per project pixel.
    s: f32,
}

/// Extra transform applied by transitions.
#[derive(Clone, Copy)]
struct Xf {
    dx: f32,
    dy: f32,
    scale: f32,
}

impl Default for Xf {
    fn default() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            scale: 1.0,
        }
    }
}

#[derive(Default)]
pub struct Compositor {
    text: TextCache,
    la: Canvas,
    lb: Canvas,
}

impl Compositor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Renders timeline frame `frame` at `w`×`h`.
    pub fn render(
        &mut self,
        project: &Project,
        frame: i64,
        w: u32,
        h: u32,
        frames: &mut dyn FrameProvider,
    ) -> Canvas {
        let mut out = Canvas::new(w, h);
        out.fill([0, 0, 0, 255]);
        let ctx = Ctx {
            project,
            frame,
            w,
            h,
            s: h as f32 / project.settings.height.max(1) as f32,
        };
        self.draw_tracks(&mut out, &ctx, &project.tracks, frames);
        out
    }

    fn draw_tracks(
        &mut self,
        out: &mut Canvas,
        ctx: &Ctx,
        tracks: &[Track],
        frames: &mut dyn FrameProvider,
    ) {
        for track in tracks.iter().filter(|t| t.kind == TrackKind::Video) {
            if !track.enabled {
                continue;
            }
            match active_at(track, ctx.frame) {
                None => {}
                Some(Active::One(c)) => self.draw(out, ctx, c, frames, Xf::default()),
                Some(Active::Transition { a, b, kind, p }) => {
                    self.transition(out, ctx, a, b, kind, p.clamp(0.0, 1.0), frames)
                }
            }
        }
    }

    /// Draws a clip with its colour, effects and blend mode.
    fn draw(
        &mut self,
        dst: &mut Canvas,
        ctx: &Ctx,
        clip: &Clip,
        frames: &mut dyn FrameProvider,
        mut xf: Xf,
    ) {
        if !clip.props.needs_layer() {
            return self.draw_plain(dst, ctx, clip, frames, xf);
        }
        let local = clip.local(ctx.frame as f64);
        let (dx, dy) = effects::shake(&clip.props.effects, local, ctx.frame, ctx.h as f32);
        xf.dx += dx;
        xf.dy += dy;
        let mut layer = Canvas::new(ctx.w, ctx.h);
        self.draw_plain(&mut layer, ctx, clip, frames, xf);
        effects::color(&mut layer, &clip.props.color);
        for e in &clip.props.effects {
            let amount = e.amount.at(local).clamp(0.0, 1.0);
            effects::apply(&mut layer, e.kind, amount, ctx.frame);
        }
        effects::blend(dst, &layer, clip.props.blend);
    }

    fn draw_plain(
        &mut self,
        dst: &mut Canvas,
        ctx: &Ctx,
        clip: &Clip,
        frames: &mut dyn FrameProvider,
        xf: Xf,
    ) {
        let t = clip.props.transform_at(clip.local(ctx.frame as f64));
        let opacity = t.opacity * clip.fade_gain(ctx.frame as f64 + 0.5);
        if opacity < 0.002 {
            return;
        }
        let cx = ctx.w as f32 / 2.0 + t.x * ctx.s + xf.dx;
        let cy = ctx.h as f32 / 2.0 + t.y * ctx.s + xf.dy;
        let zoom = t.zoom * xf.scale;
        let sampled = needs_sampler(clip, t.rotation, xf.scale);
        match &clip.source {
            ClipSource::Timeline { id } => {
                let Some(child) = ctx.project.timelines.get(id) else {
                    return;
                };
                let local = Ctx {
                    frame: clip.offset + ctx.frame - clip.start,
                    ..*ctx
                };
                let mut layer = Canvas::new(ctx.w, ctx.h);
                self.draw_tracks(&mut layer, &local, &child.tracks, frames);
                let src = Src {
                    data: layer.bytes(),
                    w: ctx.w,
                    h: ctx.h,
                    premul: true,
                    opaque: false,
                };
                draw_transformed(dst, &src, cx, cy, zoom, t.rotation, opacity);
            }
            ClipSource::Media { path: rel } => {
                let Some(info) = ctx.project.media.get(rel) else {
                    self.draw_offline(dst, ctx, rel, (cx, cy), (ctx.w, ctx.h), opacity);
                    return;
                };
                let path = ctx.project.media_path(rel);
                let mut secs = ctx.project.fps().secs(clip.offset + ctx.frame - clip.start);
                if info.kind != MediaKind::Image {
                    secs = clip.media_secs(secs, info.duration);
                    secs = secs.clamp(0.0, (info.duration - 0.001).max(0.0));
                }
                let (fw, fh) = fit_size(info.width, info.height, ctx.w, ctx.h);
                let shown = (
                    (fw as f32 * zoom).round().max(1.0) as u32,
                    (fh as f32 * zoom).round().max(1.0) as u32,
                );
                let (rw, rh) = if sampled {
                    sampled_size(info, fw, fh, zoom)
                } else {
                    shown
                };
                match frames.video_frame(clip, &path, secs, rw, rh) {
                    Fetched::Frame(img) if sampled => {
                        let src = Src {
                            data: &img.data,
                            w: img.width,
                            h: img.height,
                            premul: false,
                            opaque: img.opaque,
                        };
                        let k = fw as f32 * zoom / img.width.max(1) as f32;
                        draw_transformed(dst, &src, cx, cy, k, t.rotation, opacity);
                    }
                    Fetched::Frame(img) => {
                        let x0 = (cx - img.width as f32 / 2.0).round() as i32;
                        let y0 = (cy - img.height as f32 / 2.0).round() as i32;
                        blit_frame(dst, &img, x0, y0, opacity);
                    }
                    Fetched::Offline => self.draw_offline(dst, ctx, rel, (cx, cy), shown, opacity),
                    Fetched::Nothing => {}
                }
            }
            ClipSource::Text(style) => {
                let font = style.font_file.as_ref().map(|f| ctx.project.media_path(f));
                let font = font.as_deref();
                if sampled {
                    let level = zoom_level(zoom);
                    let img = self.text.get(style, ctx.s * level, font);
                    let src = Src {
                        data: &img.data,
                        w: img.w,
                        h: img.h,
                        premul: true,
                        opaque: false,
                    };
                    draw_transformed(dst, &src, cx, cy, zoom / level, t.rotation, opacity);
                } else {
                    let img = self.text.get(style, ctx.s * zoom, font);
                    let x0 = (cx - img.w as f32 / 2.0).round() as i32;
                    let y0 = (cy - img.h as f32 / 2.0).round() as i32;
                    blit_premul(dst, &img, x0, y0, opacity);
                }
            }
            ClipSource::Solid { color } => fill_over(dst, *color, opacity),
        }
    }

    /// Resolve-style placeholder for a clip whose file is missing.
    fn draw_offline(
        &mut self,
        dst: &mut Canvas,
        ctx: &Ctx,
        rel: &str,
        c: (f32, f32),
        size: (u32, u32),
        opacity: f32,
    ) {
        let (w, h) = size;
        let x0 = (c.0 - w as f32 / 2.0).round() as i32;
        let y0 = (c.1 - h as f32 / 2.0).round() as i32;
        fill_rect(dst, x0, y0, w, h, [150, 24, 30, 255], opacity);
        let style = TextStyle {
            text: format!("Media offline\n{}", crate::model::file_name(rel)),
            size: 44.0,
            shadow: false,
            ..TextStyle::default()
        };
        let img = self.text.get(&style, ctx.s, None);
        let x = (c.0 - img.w as f32 / 2.0).round() as i32;
        let y = (c.1 - img.h as f32 / 2.0).round() as i32;
        blit_premul(dst, &img, x, y, opacity);
    }

    /// Renders a clip into a transparent layer.
    fn layer(
        &mut self,
        which_b: bool,
        ctx: &Ctx,
        clip: &Clip,
        frames: &mut dyn FrameProvider,
        xf: Xf,
    ) -> Canvas {
        let mut l = std::mem::take(if which_b { &mut self.lb } else { &mut self.la });
        l.reset(ctx.w, ctx.h);
        self.draw(&mut l, ctx, clip, frames, xf);
        l
    }

    #[allow(clippy::too_many_arguments)]
    fn transition(
        &mut self,
        out: &mut Canvas,
        ctx: &Ctx,
        a: &Clip,
        b: &Clip,
        kind: TransitionKind,
        p: f32,
        frames: &mut dyn FrameProvider,
    ) {
        let (w, h) = (ctx.w as f32, ctx.h as f32);
        let none = Xf::default();
        let smooth = p * p * (3.0 - 2.0 * p);
        match kind {
            TransitionKind::PushLeft | TransitionKind::PushRight => {
                let dir = if kind == TransitionKind::PushLeft {
                    -1.0
                } else {
                    1.0
                };
                let off = smooth * w * dir;
                self.draw(out, ctx, a, frames, Xf { dx: off, ..none });
                self.draw(
                    out,
                    ctx,
                    b,
                    frames,
                    Xf {
                        dx: off - w * dir,
                        ..none
                    },
                );
            }
            TransitionKind::DipToBlack | TransitionKind::DipToWhite => {
                let c = if kind == TransitionKind::DipToBlack {
                    [0, 0, 0, 255]
                } else {
                    [255, 255, 255, 255]
                };
                let (la, lb, t) = if p < 0.5 {
                    let la = self.layer(false, ctx, a, frames, none);
                    let mut lb = std::mem::take(&mut self.lb);
                    lb.reset(ctx.w, ctx.h);
                    lb.fill(c);
                    (la, lb, p * 2.0)
                } else {
                    let mut la = std::mem::take(&mut self.la);
                    la.reset(ctx.w, ctx.h);
                    la.fill(c);
                    let lb = self.layer(true, ctx, b, frames, none);
                    (la, lb, p * 2.0 - 1.0)
                };
                let wb = alpha_u8(t);
                mix_over(out, &la, &lb, |_, _| wb);
                self.la = la;
                self.lb = lb;
            }
            _ => {
                let (xa, xb) = if kind == TransitionKind::Zoom {
                    (
                        Xf {
                            scale: 1.0 + 0.35 * smooth,
                            ..none
                        },
                        Xf {
                            scale: 0.65 + 0.35 * smooth,
                            ..none
                        },
                    )
                } else {
                    (none, none)
                };
                let la = self.layer(false, ctx, a, frames, xa);
                let lb = self.layer(true, ctx, b, frames, xb);
                let feather = (w.max(h) * 0.03).max(1.0);
                let edge = |len: f32| p * (len + feather) - feather / 2.0;
                let ramp = |d: f32| alpha_u8(d / feather + 0.5);
                match kind {
                    TransitionKind::WipeRight => {
                        let e = edge(w);
                        mix_over(out, &la, &lb, |x, _| ramp(e - x as f32))
                    }
                    TransitionKind::WipeLeft => {
                        let e = edge(w);
                        mix_over(out, &la, &lb, |x, _| ramp(e - (w - x as f32)))
                    }
                    TransitionKind::WipeDown => {
                        let e = edge(h);
                        mix_over(out, &la, &lb, |_, y| ramp(e - y as f32))
                    }
                    TransitionKind::WipeUp => {
                        let e = edge(h);
                        mix_over(out, &la, &lb, |_, y| ramp(e - (h - y as f32)))
                    }
                    TransitionKind::Heart | TransitionKind::Star => {
                        let shape = if kind == TransitionKind::Heart {
                            effects::heart
                        } else {
                            effects::star
                        };
                        // Grows from nothing until it covers the corners.
                        let r = (p * p * w.hypot(h) * 1.7).max(1.0);
                        mix_over(out, &la, &lb, |x, y| {
                            let u = (x as f32 - w / 2.0) / r;
                            let v = (y as f32 - h / 2.0) / r;
                            alpha_u8(-shape(u, v) * r / 3.0 + 0.5)
                        })
                    }
                    TransitionKind::Additive | TransitionKind::NonAdditive => {
                        effects::dissolve(out, &la, &lb, p, kind == TransitionKind::Additive)
                    }
                    TransitionKind::Flip => {
                        let (img, turn) = if p < 0.5 { (&la, p) } else { (&lb, p - 1.0) };
                        effects::flip(out, img, turn * std::f32::consts::PI)
                    }
                    TransitionKind::Glitch => {
                        let mut m = if effects::flicker(ctx.frame, p) {
                            lb.clone()
                        } else {
                            la.clone()
                        };
                        let k = 1.0 - (2.0 * p - 1.0).abs();
                        effects::apply(&mut m, crate::model::EffectKind::Glitch, k, ctx.frame);
                        effects::blend(out, &m, crate::model::Blend::Normal)
                    }
                    _ => {
                        let wb = alpha_u8(p);
                        mix_over(out, &la, &lb, |_, _| wb)
                    }
                }
                self.la = la;
                self.lb = lb;
            }
        }
    }
}

/// Canvas size for a preview that fits `max_w`×`max_h`, keeping the project aspect.
pub fn preview_size(project: &Project, max_w: u32, max_h: u32) -> (u32, u32) {
    let (pw, ph) = (project.settings.width, project.settings.height);
    let (w, h) = fit_size(pw, ph, max_w.min(pw), max_h.min(ph));
    (w.max(2) & !1, h.max(2) & !1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Anim, Transition};

    struct NoFrames;
    impl FrameProvider for NoFrames {
        fn video_frame(&mut self, _: &Clip, _: &Path, _: f64, _: u32, _: u32) -> Fetched {
            Fetched::Offline
        }
    }

    /// Left half red, right half blue, at whatever size is asked for.
    struct Halves;
    impl FrameProvider for Halves {
        fn video_frame(&mut self, _: &Clip, _: &Path, _: f64, w: u32, h: u32) -> Fetched {
            let mut data = Vec::with_capacity((w * h * 4) as usize);
            for _y in 0..h {
                for x in 0..w {
                    data.extend_from_slice(if x < w / 2 {
                        &[255, 0, 0, 255]
                    } else {
                        &[0, 0, 255, 255]
                    });
                }
            }
            Fetched::Frame(Arc::new(VideoFrame {
                width: w,
                height: h,
                data,
                time: 0.0,
                opaque: true,
            }))
        }
    }

    fn solid(p: &mut Project, track: usize, start: i64, dur: i64, color: [u8; 4]) -> u64 {
        let id = p.alloc_id();
        p.insert_clip(
            track,
            Clip::new(id, start, dur, ClipSource::Solid { color }),
        );
        id
    }

    fn pixel(c: &Canvas, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * c.w + x) * 4) as usize;
        let b = c.bytes();
        [b[i], b[i + 1], b[i + 2], b[i + 3]]
    }

    #[test]
    fn nested_timeline_edits_save_from_inside_and_render_in_parent() {
        let mut p = Project::new();
        let red = [255, 0, 0, 255];
        let first = solid(&mut p, 0, 10, 10, red);
        let last = solid(&mut p, 0, 20, 10, red);
        let made = p.nest(&[first, last].into()).unwrap();
        let ClipSource::Timeline { id } = p.clip(made[0]).unwrap().source else {
            panic!()
        };
        p.switch_timeline(id);
        p.timeline_names.insert(id, "Intro".into());
        p.timeline_names.insert(0, "Final cut".into());
        assert_eq!(p.clip(last).unwrap().start, 10);
        let green = [0, 255, 0, 255];
        p.clip_mut(last).unwrap().source = ClipSource::Solid { color: green };
        let json = p.to_json();
        let mut saved = Project::from_json(&json, std::path::Path::new(".")).unwrap();
        assert_eq!(saved.active, 0);
        assert_eq!(saved.timeline_name(0), "Final cut");
        assert_eq!(saved.clip_name(saved.clip(made[0]).unwrap()), "Intro");
        let mut comp = Compositor::new();
        for (frame, color) in [(9, [0, 0, 0, 255]), (12, red), (22, green)] {
            assert_eq!(
                pixel(&comp.render(&saved, frame, 64, 36, &mut NoFrames), 5, 5),
                color
            );
        }
        saved.switch_timeline(id);
        saved.clip_mut(last).unwrap().source = ClipSource::Timeline { id };
        assert!(!saved.valid_timelines());
        assert!(Project::from_json(&saved.to_json(), std::path::Path::new(".")).is_err());
    }

    #[test]
    fn layers_fades_and_transitions() {
        let mut p = Project::new();
        p.settings.width = 64;
        p.settings.height = 36;
        let v = p.tracks_of(TrackKind::Video);
        solid(&mut p, v[0], 0, 30, [255, 0, 0, 255]);
        let b = solid(&mut p, v[0], 30, 30, [0, 0, 255, 255]);
        p.clip_mut(b).unwrap().transition_in = Some(Transition {
            kind: TransitionKind::CrossDissolve,
            duration: 10,
        });
        p.validate();
        let mut comp = Compositor::new();
        let r = |comp: &mut Compositor, p: &Project, f| comp.render(p, f, 64, 36, &mut NoFrames);
        assert_eq!(pixel(&r(&mut comp, &p, 10), 5, 5), [255, 0, 0, 255]);
        assert_eq!(pixel(&r(&mut comp, &p, 50), 5, 5), [0, 0, 255, 255]);
        // Middle of the dissolve: about half and half.
        let mid = pixel(&r(&mut comp, &p, 30), 5, 5);
        assert!(
            (mid[0] as i32 - 115).abs() < 20 && (mid[2] as i32 - 140).abs() < 20,
            "{mid:?}"
        );
        // Upper track at half opacity over V1.
        let top = solid(&mut p, v[1], 0, 20, [0, 255, 0, 255]);
        p.clip_mut(top).unwrap().props.opacity = Anim::constant(0.5);
        let px = pixel(&r(&mut comp, &p, 5), 5, 5);
        assert!(
            (px[0] as i32 - 128).abs() < 3 && (px[1] as i32 - 128).abs() < 3,
            "{px:?}"
        );
        // Hidden track is skipped.
        p.tracks[v[1]].enabled = false;
        assert_eq!(pixel(&r(&mut comp, &p, 5), 5, 5), [255, 0, 0, 255]);
        // Fade in from black.
        p.tracks[v[1]].enabled = true;
        p.clip_mut(top).unwrap().props.opacity = Anim::constant(1.0);
        p.tracks[v[0]].clips.clear();
        p.clip_mut(top).unwrap().props.fade_in = 10;
        let px = pixel(&r(&mut comp, &p, 0), 5, 5);
        assert!(px[1] < 20, "{px:?}");
        let px = pixel(&r(&mut comp, &p, 15), 5, 5);
        assert_eq!(px[1], 255);
        // Opacity keyframes: 0 at the clip start, 1 ten frames in.
        p.clip_mut(top).unwrap().props.fade_in = 0;
        let op = &mut p.clip_mut(top).unwrap().props.opacity;
        op.toggle_key(0);
        op.set(0, 0.0);
        op.toggle_key(10);
        op.set(10, 1.0);
        let px = pixel(&r(&mut comp, &p, 5), 5, 5);
        assert!((px[1] as i32 - 128).abs() < 4, "half way: {px:?}");
    }

    #[test]
    fn wipe_moves_across() {
        let mut p = Project::new();
        p.settings.width = 100;
        p.settings.height = 50;
        let v = p.tracks_of(TrackKind::Video);
        solid(&mut p, v[0], 0, 30, [255, 0, 0, 255]);
        let b = solid(&mut p, v[0], 30, 30, [0, 0, 255, 255]);
        p.set_transition(b, TransitionKind::WipeRight, 20);
        let mut comp = Compositor::new();
        let f = comp.render(&p, 30, 100, 50, &mut NoFrames);
        // Left side already blue, right side still red.
        assert!(pixel(&f, 5, 25)[2] > 200);
        assert!(pixel(&f, 95, 25)[0] > 200);
    }

    fn halves_project() -> (Project, u64) {
        let mut p = Project::new();
        p.settings.width = 200;
        p.settings.height = 200;
        let info = crate::model::MediaInfo {
            kind: MediaKind::Video,
            duration: 10.0,
            width: 100,
            height: 50,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            rotation: 0,
            video_codec: String::new(),
            audio_codec: String::new(),
            audio_rate: 0,
            audio_channels: 0,
        };
        p.media.insert("Video/halves.mp4".into(), info);
        let v = p.tracks_of(TrackKind::Video);
        let id = p.place_media("Video/halves.mp4", 0, Some(v[0]), None)[0];
        (p, id)
    }

    #[test]
    fn rotation_and_animated_zoom() {
        let (mut p, id) = halves_project();
        let mut comp = Compositor::new();
        // Fitted to 200x100 in the middle of the frame: red left, blue right, black above.
        let f = comp.render(&p, 0, 200, 200, &mut Halves);
        assert_eq!(pixel(&f, 50, 100), [255, 0, 0, 255]);
        assert_eq!(pixel(&f, 150, 100), [0, 0, 255, 255]);
        assert_eq!(pixel(&f, 100, 20), [0, 0, 0, 255]);
        // Rotated 90° clockwise: the left (red) half ends up on top.
        p.clip_mut(id).unwrap().props.rotation = Anim::constant(90.0);
        let f = comp.render(&p, 0, 200, 200, &mut Halves);
        assert_eq!(pixel(&f, 100, 50), [255, 0, 0, 255]);
        assert_eq!(pixel(&f, 100, 150), [0, 0, 255, 255]);
        assert_eq!(pixel(&f, 20, 100), [0, 0, 0, 255], "now 100 wide");
        // Zoom keyframed from 1 to 2 over 10 frames: at frame 10 the picture fills the
        // top and bottom too.
        let c = p.clip_mut(id).unwrap();
        c.props.rotation = Anim::constant(0.0);
        c.props.zoom.toggle_key(0);
        c.props.zoom.toggle_key(10);
        c.props.zoom.set(10, 2.0);
        let f = comp.render(&p, 0, 200, 200, &mut Halves);
        assert_eq!(pixel(&f, 100, 20), [0, 0, 0, 255]);
        let f = comp.render(&p, 10, 200, 200, &mut Halves);
        assert_eq!(pixel(&f, 60, 20), [255, 0, 0, 255]);
        assert_eq!(pixel(&f, 140, 180), [0, 0, 255, 255]);
        // Missing media draws the offline placeholder rather than nothing.
        let f = comp.render(&p, 10, 200, 200, &mut NoFrames);
        let px = pixel(&f, 5, 100);
        assert!(px[0] > 100 && px[2] < 60, "offline red: {px:?}");
    }

    #[test]
    fn zoom_levels() {
        assert_eq!(zoom_level(1.0), 1.0);
        assert!((zoom_level(1.2) - 2f32.sqrt()).abs() < 1e-5);
        assert!((zoom_level(1.5) - 2.0).abs() < 1e-5);
        assert!((zoom_level(0.6) - 0.70710677).abs() < 1e-5);
        let info = crate::model::MediaInfo {
            kind: MediaKind::Video,
            duration: 1.0,
            width: 3840,
            height: 2160,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            rotation: 0,
            video_codec: String::new(),
            audio_codec: String::new(),
            audio_rate: 0,
            audio_channels: 0,
        };
        // Never larger than the file.
        assert_eq!(sampled_size(&info, 1920, 1080, 3.0), (3840, 2160));
        assert_eq!(sampled_size(&info, 1920, 1080, 1.0), (1920, 1080));
    }

    /// A test picture with edges and gradients, different for each file.
    struct Pattern;
    impl FrameProvider for Pattern {
        fn video_frame(&mut self, c: &Clip, _: &Path, _: f64, w: u32, h: u32) -> Fetched {
            let other = c.media().is_some_and(|m| m.ends_with("b.mp4"));
            let mut data = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    let (u, v) = (x * 255 / w.max(1), y * 255 / h.max(1));
                    let check = if (x * 8 / w + y * 4 / h).is_multiple_of(2) {
                        220
                    } else {
                        60
                    };
                    let (r, g, b) = if other { (40, check, u) } else { (u, v, check) };
                    data.extend_from_slice(&[r as u8, g as u8, b as u8, 255]);
                }
            }
            Fetched::Frame(Arc::new(VideoFrame {
                width: w,
                height: h,
                data,
                time: 0.0,
                opaque: true,
            }))
        }
    }

    /// Old projects have to keep looking the way they did. Every look has a picture in
    /// `tests/looks`. When one changes, give the new look a new name in the project format
    /// instead of replacing the picture. `KUBRICK_NEW_LOOKS=1` adds pictures that are missing.
    #[test]
    fn nothing_looks_different_than_before() {
        use crate::model::{Blend, ColorAdjust, Effect, EffectKind, FontFace, TextStyle};
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/looks");
        let media = |p: &mut Project, track: usize, start: i64, file: &str| {
            let info = r#"{"kind":"video","duration":100.0,"width":640,"height":360,"fps":30.0,"has_video":true,"has_audio":false}"#;
            p.media
                .insert(file.into(), serde_json::from_str(info).unwrap());
            let id = p.alloc_id();
            let source = ClipSource::Media { path: file.into() };
            p.insert_clip(track, Clip::new(id, start, 30, source));
            id
        };
        let name = |v: serde_json::Value| v.as_str().unwrap().to_string();
        let base = || {
            let mut p = Project::new();
            (p.settings.width, p.settings.height) = (640, 360);
            p
        };
        let mut looks: Vec<(String, Project, i64)> = Vec::new();
        for kind in EffectKind::ALL {
            let mut p = base();
            let id = media(&mut p, 0, 0, "a.mp4");
            p.clip_mut(id).unwrap().props.effects = vec![Effect {
                kind,
                amount: Anim::constant(0.6),
            }];
            let n = name(serde_json::to_value(kind).unwrap());
            looks.push((format!("effect-{n}"), p, 7));
        }
        for blend in Blend::ALL {
            let mut p = base();
            media(&mut p, 0, 0, "a.mp4");
            let id = media(&mut p, 1, 0, "b.mp4");
            p.clip_mut(id).unwrap().props.blend = blend;
            let n = name(serde_json::to_value(blend).unwrap());
            looks.push((format!("blend-{n}"), p, 7));
        }
        for kind in TransitionKind::ALL {
            let mut p = base();
            media(&mut p, 0, 0, "a.mp4");
            let id = media(&mut p, 0, 30, "b.mp4");
            p.clip_mut(id).unwrap().transition_in = Some(Transition { kind, duration: 20 });
            let n = name(serde_json::to_value(kind).unwrap());
            looks.push((format!("transition-{n}"), p, 27));
        }
        for font in FontFace::ALL {
            let mut p = base();
            let id = p.alloc_id();
            let style = TextStyle {
                text: "Abg".into(),
                font,
                size: 200.0,
                outline: 8.0,
                outline_color: [200, 30, 30, 255],
                ..Default::default()
            };
            p.insert_clip(0, Clip::new(id, 0, 30, ClipSource::Text(style)));
            let n = name(serde_json::to_value(font).unwrap());
            looks.push((format!("font-{n}"), p, 7));
        }
        let mut p = base();
        let id = media(&mut p, 0, 0, "a.mp4");
        let props = &mut p.clip_mut(id).unwrap().props;
        props.color = ColorAdjust {
            gain: 1.3,
            gamma: 1.4,
            contrast: 1.2,
            curve: vec![[0.0, 0.1], [0.5, 0.4], [1.0, 1.0]],
            saturation: 0.7,
            hue: 40.0,
        };
        looks.push(("color".into(), p.clone(), 7));
        let props = &mut p.clip_mut(id).unwrap().props;
        props.color = ColorAdjust::default();
        props.rotation = Anim::constant(20.0);
        props.zoom = Anim::constant(0.7);
        props.x = Anim::constant(60.0);
        props.fade_in = 14;
        looks.push(("transform-and-fade".into(), p, 7));
        let frozen = include_str!("../tests/projects/v3.vproj");
        let frozen = Project::from_json(frozen, Path::new("/nowhere")).unwrap();
        for frame in [60, 150, 210] {
            looks.push((format!("project-v3-{frame}"), frozen.clone(), frame));
        }

        let mut changed = Vec::new();
        for (name, p, frame) in looks {
            let c = Compositor::new().render(&p, frame, 64, 36, &mut Pattern);
            let mut now = b"P6 64 36 255\n".to_vec();
            now.extend(c.bytes().chunks(4).flat_map(|px| &px[..3]));
            let file = dir.join(format!("{name}.ppm"));
            if !file.exists() && std::env::var_os("KUBRICK_NEW_LOOKS").is_some() {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&file, &now).unwrap();
            }
            let Ok(before) = std::fs::read(&file) else {
                changed.push(format!("{name} (no picture yet)"));
                continue;
            };
            assert_eq!(before.len(), now.len());
            // Processors round a little differently.
            let diff: u64 = before
                .iter()
                .zip(&now)
                .map(|(a, b)| a.abs_diff(*b) as u64)
                .sum();
            let mean = diff as f64 / now.len() as f64;
            if mean > 1.0 {
                changed.push(format!("{name} (by {mean:.1})"));
            }
        }
        assert!(changed.is_empty(), "looks changed: {}", changed.join(", "));
    }
}
