//! Per-clip picture processing: colour, effects, blend modes and the shapes some
//! transitions use. Everything works on premultiplied canvases, scales with the canvas (so
//! preview and export match) and depends only on the frame number, never on real randomness.

use crate::model::{Blend, ColorAdjust, Effect, EffectKind};
use crate::render::{Canvas, mul255};
use rayon::prelude::*;

type Px = [u8; 4];

fn rows(c: &mut Canvas) -> impl IndexedParallelIterator<Item = (usize, &mut [Px])> {
    let w = c.w.max(1) as usize;
    let px: &mut [Px] = bytemuck::cast_slice_mut(&mut c.px);
    px.par_chunks_mut(w).enumerate()
}

fn pixels(c: &Canvas) -> &[Px] {
    bytemuck::cast_slice(&c.px)
}

/// A repeatable pseudo-random number from 0 to 1.
fn rnd(a: i64, b: i64) -> f32 {
    let mut x = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (b as u64).rotate_left(32);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

// ---------------------------------------------------------------------------------------------
// Colour

fn curve_at(points: &[[f32; 2]], v: f32) -> f32 {
    let i = points.partition_point(|p| p[0] <= v);
    match (i.checked_sub(1).map(|i| points[i]), points.get(i)) {
        (Some(a), Some(b)) => a[1] + (b[1] - a[1]) * (v - a[0]) / (b[0] - a[0]).max(1e-6),
        (Some(a), None) => a[1],
        (None, Some(b)) => b[1],
        (None, None) => v,
    }
}

pub fn color(c: &mut Canvas, adj: &ColorAdjust) {
    if adj.is_default() {
        return;
    }
    let table: Vec<f32> = (0..256)
        .map(|i| {
            let v = (i as f32 / 255.0 * adj.gain).clamp(0.0, 1.0);
            let v = v.powf(1.0 / adj.gamma.max(0.01));
            let v = ((v - 0.5) * adj.contrast + 0.5).clamp(0.0, 1.0);
            curve_at(&adj.curve, v) * 255.0
        })
        .collect();
    // Saturation and hue as one matrix around the grey axis (BT.709 luma).
    let (sin, cos) = adj.hue.to_radians().sin_cos();
    let s = adj.saturation;
    let l = [0.2126f32, 0.7152, 0.0722];
    let a = [
        [1.0 - l[0], -l[1], -l[2]],
        [-l[0], 1.0 - l[1], -l[2]],
        [-l[0], -l[1], 1.0 - l[2]],
    ];
    let b = [
        [-l[0], -l[1], 1.0 - l[2]],
        [0.143, 0.140, -0.283],
        [-(1.0 - l[0]), l[1], l[2]],
    ];
    let mut m = [[0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = l[j] + s * (cos * a[i][j] + sin * b[i][j]);
        }
    }
    let matrix = s != 1.0 || adj.hue != 0.0;
    rows(c).for_each(|(_, row)| {
        for p in row {
            let al = p[3] as u32;
            if al == 0 {
                continue;
            }
            let straight = |v: u8| match al {
                255 => v as usize,
                _ => ((v as u32 * 255 + al / 2) / al).min(255) as usize,
            };
            let mut v = [
                table[straight(p[0])],
                table[straight(p[1])],
                table[straight(p[2])],
            ];
            if matrix {
                v = m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2]);
            }
            for k in 0..3 {
                p[k] = mul255(v[k].clamp(0.0, 255.0).round() as u32, al) as u8;
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Blend modes

/// Combines `src` with what is already on `dst`.
pub fn blend(dst: &mut Canvas, src: &Canvas, mode: Blend) {
    let w = dst.w.max(1) as usize;
    let s = pixels(src);
    rows(dst).for_each(|(y, row)| {
        for (d, s) in row.iter_mut().zip(&s[y * w..]) {
            let (sa, da) = (s[3] as u32, d[3] as u32);
            if sa == 0 {
                continue;
            }
            let ia = 255 - sa;
            for k in 0..3 {
                // `a` is the clip, `b` what is below it, both premultiplied.
                let (a, b) = (s[k] as u32, d[k] as u32);
                let over = |both: u32| both + mul255(a, 255 - da) + mul255(b, ia);
                let v = match mode {
                    Blend::Normal => a + mul255(b, ia),
                    Blend::Add => a + b,
                    Blend::Screen => a + b - mul255(a, b),
                    Blend::Multiply => over(mul255(a, b)),
                    Blend::Overlay => over(if 2 * b <= da {
                        2 * mul255(a, b)
                    } else {
                        mul255(sa, da).saturating_sub(2 * mul255(sa.max(a) - a, da - b.min(da)))
                    }),
                    Blend::Lighten => over(mul255(a, da).max(mul255(b, sa))),
                    Blend::Darken => over(mul255(a, da).min(mul255(b, sa))),
                    Blend::Difference => over(mul255(a, da).abs_diff(mul255(b, sa))),
                    Blend::LinearLight => {
                        let both = mul255(sa, da);
                        over((mul255(b, sa) + 2 * mul255(a, da)).clamp(both, 2 * both) - both)
                    }
                };
                d[k] = v.min(255) as u8;
            }
            d[3] = (sa + mul255(da, ia)).min(255) as u8;
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Effects

/// Moves every pixel: `from(x, y)` says where each one comes from.
fn remap(c: &mut Canvas, from: impl Fn(i32, i32) -> (i32, i32) + Sync) {
    let src = std::mem::take(&mut c.px);
    c.px = vec![0; src.len()];
    let (w, h) = (c.w as i32, c.h as i32);
    let src: &[Px] = bytemuck::cast_slice(&src);
    rows(c).for_each(|(y, row)| {
        for (x, p) in row.iter_mut().enumerate() {
            let (sx, sy) = from(x as i32, y as i32);
            *p = src[(sy.clamp(0, h - 1) * w + sx.clamp(0, w - 1)) as usize];
        }
    });
}

/// Moves red `d` pixels right and blue `d` pixels left; `d` can differ per row.
fn split(c: &mut Canvas, d: impl Fn(i32) -> i32 + Sync) {
    let src = c.px.clone();
    let w = c.w as i32;
    let src: &[Px] = bytemuck::cast_slice(&src);
    rows(c).for_each(|(y, row)| {
        let line = &src[y * w as usize..][..w as usize];
        let d = d(y as i32);
        for (x, p) in row.iter_mut().enumerate() {
            let r = line[(x as i32 - d).clamp(0, w - 1) as usize];
            let b = line[(x as i32 + d).clamp(0, w - 1) as usize];
            *p = [r[0], p[1], b[2], p[3].max(r[3]).max(b[3])];
        }
    });
}

fn per_pixel(c: &mut Canvas, f: impl Fn(usize, usize, &mut Px) + Sync) {
    rows(c).for_each(|(y, row)| {
        for (x, p) in row.iter_mut().enumerate() {
            if p[3] > 0 {
                f(x, y, p);
            }
        }
    });
}

pub fn apply(c: &mut Canvas, kind: EffectKind, amount: f32, frame: i64) {
    if amount <= 0.0 || c.w == 0 || c.h == 0 {
        return;
    }
    let (w, h) = (c.w as i32, c.h as i32);
    let hf = h as f32;
    match kind {
        // Moves the clip instead, see `shake`.
        EffectKind::Shake => {}
        EffectKind::Blur => blur(c, amount * hf * 0.08),
        EffectKind::Invert => {
            let a = (amount * 255.0) as i32;
            per_pixel(c, |_, _, p| {
                let al = p[3] as i32;
                for v in &mut p[..3] {
                    let i = *v as i32;
                    *v = (i + (al - 2 * i) * a / 255).clamp(0, al) as u8;
                }
            });
        }
        EffectKind::Posterize => {
            let step = 255.0 / (12.0 - 10.0 * amount).round();
            let table: Vec<u8> = (0..256)
                .map(|i| ((i as f32 / step).round() * step) as u8)
                .collect();
            per_pixel(c, |_, _, p| {
                for k in 0..3 {
                    p[k] = table[p[k] as usize].min(p[3]);
                }
            });
        }
        EffectKind::Pixelate => {
            let s = ((amount * hf * 0.08) as i32).max(1);
            remap(c, |x, y| (x / s * s + s / 2, y / s * s + s / 2));
        }
        EffectKind::Mirror => {
            // The left half on both sides; the amount slides the middle in from the right.
            let mid = w - (amount * w as f32 / 2.0) as i32;
            remap(c, |x, y| (if x < mid { x } else { 2 * mid - x - 1 }, y));
        }
        EffectKind::Kaleidoscope => {
            let n = (3.0 + amount * 5.0).round();
            let wedge = std::f32::consts::TAU / n;
            let turn = frame as f32 * 0.004;
            let (cx, cy) = (w as f32 / 2.0, hf / 2.0);
            remap(c, |x, y| {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let a = ((dy.atan2(dx) + turn).rem_euclid(wedge) - wedge / 2.0).abs();
                // Folded back at the edge, so the corners are filled too.
                let r = dx.hypot(dy);
                let r = if r > cy { 2.0 * cy - r } else { r }.abs();
                let a = a + turn * 0.5;
                ((cx + a.cos() * r) as i32, (cy + a.sin() * r) as i32)
            });
        }
        EffectKind::Wave => {
            let (size, t) = (amount * hf * 0.06, frame as f32 * 0.08);
            remap(c, |x, y| {
                let (u, v) = (x as f32 / hf, y as f32 / hf);
                (
                    x + ((v * 14.0 + t).sin() * size) as i32,
                    y + ((u * 11.0 + t * 1.3).cos() * size) as i32,
                )
            });
        }
        EffectKind::RgbSplit => {
            let d = (amount * hf * 0.05) as i32;
            split(c, |_| d);
        }
        EffectKind::Noise => {
            let a = amount * 110.0;
            let cell = (hf / 540.0).ceil() as usize;
            per_pixel(c, |x, y, p| {
                let n = rnd((y / cell * 16384 + x / cell) as i64, frame) - 0.5;
                for k in 0..3 {
                    p[k] = (p[k] as f32 + n * a).clamp(0.0, p[3] as f32) as u8;
                }
            });
        }
        EffectKind::Glitch => {
            let t = frame / 4;
            let band = (h / 28).max(1);
            remap(c, |x, y| {
                let b = (y / band) as i64;
                if rnd(b, t) < amount * 0.7 {
                    let dx = (rnd(b + 1000, t) - 0.5) * amount * w as f32 * 0.4;
                    ((x + dx as i32).rem_euclid(w), y)
                } else {
                    (x, y)
                }
            });
            split(c, |y| {
                let b = (y / band / 3) as i64;
                ((rnd(b + 2000, t) - 0.3) * amount * hf * 0.05) as i32
            });
        }
        EffectKind::Vhs => {
            let line = (h / 360).max(1);
            // A band of tracking error that rolls up the picture.
            let roll = hf * (1.0 - (frame as f32 / 300.0).fract());
            remap(c, |x, y| {
                let jitter = (rnd((y / line) as i64, frame) - 0.5) * hf * 0.004;
                let near = (1.0 - (y as f32 - roll).abs() / (hf * 0.05)).max(0.0);
                let tear = near * (rnd((y / line) as i64 + 5000, frame)) * hf * 0.12;
                (x + ((jitter + tear) * amount) as i32, y)
            });
            let d = (amount * hf * 0.006).ceil() as i32;
            split(c, |_| d);
            let dark = 1.0 - 0.25 * amount;
            per_pixel(c, |x, y, p| {
                let y = y as i32 / line;
                let n = (rnd((y * 8192 + x as i32 / (2 * line)) as i64, frame) - 0.5) * 36.0;
                let g = if y % 2 == 0 { 1.0 } else { dark };
                for k in 0..3 {
                    let v = p[k] as f32 * g + n * amount;
                    p[k] = v.clamp(0.0, p[3] as f32) as u8;
                }
            });
        }
    }
}

/// How far the shake effects move a clip at this frame, in canvas pixels.
pub fn shake(effects: &[Effect], local: f64, frame: i64, h: f32) -> (f32, f32) {
    let mut d = (0.0, 0.0);
    for e in effects.iter().filter(|e| e.kind == EffectKind::Shake) {
        let size = e.amount.at(local).clamp(0.0, 1.0) * h * 0.08;
        let t = frame / 2;
        d.0 += (rnd(t, 1) - 0.5) * size;
        d.1 += (rnd(t, 2) - 0.5) * size;
    }
    d
}

/// A soft blur: shrinks the picture, blurs the small one and scales it back up.
fn blur(c: &mut Canvas, radius: f32) {
    let f = ((radius / 3.0) as usize).max(1);
    let r = ((radius / f as f32).round() as i32).max(1);
    let (w, h) = (c.w as usize, c.h as usize);
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    let src = pixels(c);
    let mut small = vec![[0f32; 4]; sw * sh];
    small.par_chunks_mut(sw).enumerate().for_each(|(y, row)| {
        for (x, p) in row.iter_mut().enumerate() {
            let (y1, x1) = (((y + 1) * f).min(h), ((x + 1) * f).min(w));
            let mut n = 0.0;
            for yy in y * f..y1 {
                for s in &src[yy * w + x * f..yy * w + x1] {
                    for k in 0..4 {
                        p[k] += s[k] as f32;
                    }
                    n += 1.0;
                }
            }
            *p = p.map(|v| v / n);
        }
    });
    // Two box passes in each direction are close to a Gaussian.
    for pass in 0..4 {
        let from = small.clone();
        let (dx, dy) = if pass % 2 == 0 { (1, 0) } else { (0, 1) };
        small.par_chunks_mut(sw).enumerate().for_each(|(y, row)| {
            for (x, p) in row.iter_mut().enumerate() {
                let mut sum = [0f32; 4];
                for i in -r..=r {
                    let xx = (x as i32 + i * dx).clamp(0, sw as i32 - 1) as usize;
                    let yy = (y as i32 + i * dy).clamp(0, sh as i32 - 1) as usize;
                    for k in 0..4 {
                        sum[k] += from[yy * sw + xx][k];
                    }
                }
                *p = sum.map(|v| v / (2 * r + 1) as f32);
            }
        });
    }
    rows(c).for_each(|(y, row)| {
        let v = ((y as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let (y0, fy) = (v as usize, v.fract());
        let y1 = (y0 + 1).min(sh - 1);
        for (x, p) in row.iter_mut().enumerate() {
            let u = ((x as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let (x0, fx) = (u as usize, u.fract());
            let x1 = (x0 + 1).min(sw - 1);
            for k in 0..4 {
                let a = small[y0 * sw + x0][k] * (1.0 - fx) + small[y0 * sw + x1][k] * fx;
                let b = small[y1 * sw + x0][k] * (1.0 - fx) + small[y1 * sw + x1][k] * fx;
                p[k] = (a * (1.0 - fy) + b * fy + 0.5) as u8;
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Transitions

/// Distance-like value for a heart of size 1: negative inside.
pub fn heart(x: f32, y: f32) -> f32 {
    let (x, y) = (x.abs() * 1.25, 0.25 - y * 1.25);
    let y = y - 0.75 * x.sqrt() * 0.8;
    (x * x + y * y).sqrt() - 1.0
}

/// Distance-like value for a five-pointed star of size 1: negative inside.
pub fn star(x: f32, y: f32) -> f32 {
    let wedge = std::f32::consts::TAU / 5.0;
    let a = (x.atan2(-y).rem_euclid(wedge) - wedge / 2.0).abs() / (wedge / 2.0);
    // From the notches (0.42) out to the points (1).
    x.hypot(y) - (0.42 + 0.58 * a * a)
}

/// Which side a glitch transition shows, more and more often the new one.
pub fn flicker(frame: i64, p: f32) -> bool {
    p > 0.8 || (p > 0.2 && rnd(frame / 4, 77) < p)
}

/// Additive: both pictures at full strength in the middle. Otherwise the brighter one wins.
pub fn dissolve(out: &mut Canvas, a: &Canvas, b: &Canvas, p: f32, add: bool) {
    let w = out.w.max(1) as usize;
    let ka = ((2.0 - 2.0 * p).min(1.0) * 255.0) as u32;
    let kb = ((2.0 * p).min(1.0) * 255.0) as u32;
    let (a, b) = (pixels(a), pixels(b));
    rows(out).for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let (a, b) = (a[y * w + x], b[y * w + x]);
            let mut m = [0u32; 4];
            for k in 0..4 {
                let (a, b) = (mul255(a[k] as u32, ka), mul255(b[k] as u32, kb));
                m[k] = if add { (a + b).min(255) } else { a.max(b) };
            }
            for k in 0..4 {
                o[k] = (m[k] + mul255(o[k] as u32, 255 - m[3])).min(255) as u8;
            }
        }
    });
}

/// Draws a picture turned `angle` radians around its vertical axis, seen in perspective.
pub fn flip(out: &mut Canvas, img: &Canvas, angle: f32) {
    let (w, h) = (out.w as i32, out.h as i32);
    let (sin, cos) = angle.sin_cos();
    if cos < 0.01 {
        return;
    }
    let half = w as f32 / 2.0;
    let dist = 2.2f32;
    let s = pixels(img);
    rows(out).for_each(|(y, row)| {
        let v = (y as f32 + 0.5 - h as f32 / 2.0) / half;
        for (x, o) in row.iter_mut().enumerate() {
            let u = (x as f32 + 0.5 - half) / half;
            // Where the line of sight through this pixel meets the turned picture.
            let px = u * dist / (dist * cos - u * sin);
            let py = v * (dist + px * sin) / dist;
            let sx = (px * half + half) as i32;
            let sy = (py * half + h as f32 / 2.0) as i32;
            if px.abs() < 1.0 && sy >= 0 && sy < h && sx >= 0 && sx < w {
                let p = s[(sy * w + sx) as usize];
                for k in 0..4 {
                    o[k] = (p[k] as u32 + mul255(o[k] as u32, 255 - p[3] as u32)).min(255) as u8;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Anim;

    fn gradient(w: u32, h: u32) -> Canvas {
        let mut c = Canvas::new(w, h);
        for (i, p) in bytemuck::cast_slice_mut::<u32, Px>(&mut c.px)
            .iter_mut()
            .enumerate()
        {
            *p = [(i % 251) as u8, (i / w as usize) as u8, 90, 255];
        }
        c
    }

    #[test]
    fn effects_change_the_picture_and_repeat_exactly() {
        for kind in EffectKind::ALL {
            let base = gradient(160, 90);
            let (mut a, mut b, mut off) = (base.clone(), base.clone(), base.clone());
            apply(&mut a, kind, 0.8, 12);
            apply(&mut b, kind, 0.8, 12);
            apply(&mut off, kind, 0.0, 12);
            assert!(a.px == b.px, "{kind:?} is not repeatable");
            assert!(off.px == base.px, "{kind:?} at 0 changes the picture");
            if kind != EffectKind::Shake {
                assert!(a.px != base.px, "{kind:?} does nothing");
            }
            assert!(
                pixels(&a).iter().all(|p| p[3] == 255),
                "{kind:?} leaves holes"
            );
        }
        let e = [Effect {
            kind: EffectKind::Shake,
            amount: Anim::constant(1.0),
        }];
        assert_ne!(shake(&e, 0.0, 12, 1080.0), (0.0, 0.0));
    }

    #[test]
    fn blend_modes_give_the_textbook_values() {
        for (mode, want) in [
            (Blend::Normal, 200),
            (Blend::Add, 255),
            (Blend::Screen, 222),
            (Blend::Multiply, 78),
            (Blend::Overlay, 157),
            (Blend::Lighten, 200),
            (Blend::Darken, 100),
            (Blend::Difference, 100),
            (Blend::LinearLight, 245),
        ] {
            let mut d = Canvas::new(1, 1);
            d.fill([100, 100, 100, 255]);
            let mut s = Canvas::new(1, 1);
            s.fill([200, 200, 200, 255]);
            blend(&mut d, &s, mode);
            let got = pixels(&d)[0][0] as i32;
            assert!((got - want).abs() <= 2, "{mode:?}: {got}, want {want}");
        }
    }

    #[test]
    fn color_lifts_shadows_and_removes_saturation() {
        let mut c = Canvas::new(1, 1);
        c.fill([64, 20, 20, 255]);
        let adj = ColorAdjust {
            gamma: 2.0,
            saturation: 0.0,
            ..Default::default()
        };
        color(&mut c, &adj);
        let p = pixels(&c)[0];
        assert!(p[0] > 60 && p[0] == p[1] && p[1] == p[2], "{p:?}");
        assert_eq!(curve_at(&[[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]], 0.25), 0.4);
    }

    #[test]
    fn shapes_have_their_centre_inside_and_corners_outside() {
        for f in [heart, star] {
            assert!(f(0.0, 0.0) < 0.0);
            assert!(f(1.5, 1.5) > 0.0);
        }
    }
}
