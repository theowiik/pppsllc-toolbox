//! Rasterizes title text (with outline, shadow and background box) into premultiplied RGBA.

use crate::model::{FontFace, TextAlign, TextStyle};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const ROBOTO: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");
const ROBOTO_BOLD: &[u8] = include_bytes!("../assets/fonts/Roboto-Bold.ttf");
const MONTSERRAT_BOLD: &[u8] = include_bytes!("../assets/fonts/Montserrat-Bold.ttf");
const OSWALD_BOLD: &[u8] = include_bytes!("../assets/fonts/Oswald-Bold.ttf");
const DEJAVU_SERIF: &[u8] = include_bytes!("../assets/fonts/DejaVuSerif.ttf");
const DEJAVU_MONO: &[u8] = include_bytes!("../assets/fonts/DejaVuSansMono.ttf");

pub fn font_bytes(face: FontFace) -> &'static [u8] {
    match face {
        FontFace::Sans => ROBOTO,
        FontFace::SansBold => ROBOTO_BOLD,
        FontFace::Display => MONTSERRAT_BOLD,
        FontFace::Condensed => OSWALD_BOLD,
        FontFace::Serif => DEJAVU_SERIF,
        FontFace::Mono => DEJAVU_MONO,
    }
}

fn font(face: FontFace) -> &'static FontRef<'static> {
    static FONTS: OnceLock<Vec<FontRef<'static>>> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        FontFace::ALL
            .iter()
            .map(|&f| FontRef::try_from_slice(font_bytes(f)).expect("bundled font"))
            .collect()
    });
    &fonts[FontFace::ALL.iter().position(|&f| f == face).unwrap()]
}

/// A font file from the project folder, loaded once per run. `None` when it can't be used.
fn file_font(path: &Path) -> Option<&'static FontRef<'static>> {
    type Fonts = Mutex<HashMap<PathBuf, &'static FontRef<'static>>>;
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    let mut fonts = FONTS.get_or_init(Default::default).lock();
    if let Some(f) = fonts.get(path) {
        return Some(f);
    }
    // Leaked on purpose: a project uses a handful of fonts and they live as long as the app.
    let bytes = std::fs::read(path).ok()?;
    FontRef::try_from_slice(&bytes).ok()?;
    let font = FontRef::try_from_slice(Box::leak(bytes.into_boxed_slice())).ok()?;
    let font: &'static FontRef<'static> = Box::leak(Box::new(font));
    fonts.insert(path.to_path_buf(), font);
    Some(font)
}

/// Premultiplied RGBA image, centred on the text block.
pub struct TextImage {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// Renders `style` with all sizes multiplied by `scale` (canvas pixels per project pixel).
/// `font_file` is where `style.font_file` is on this computer.
pub fn render(style: &TextStyle, scale: f32, font_file: Option<&Path>) -> TextImage {
    let px = style.size * scale;
    if px < 1.0 || style.text.trim().is_empty() {
        return TextImage {
            w: 1,
            h: 1,
            data: vec![0; 4],
        };
    }
    let f = font_file
        .and_then(file_font)
        .unwrap_or_else(|| font(style.font));
    let sf = f.as_scaled(PxScale::from(px));
    let line_h = sf.ascent() - sf.descent() + sf.line_gap();

    // Lay out glyphs per line.
    let lines: Vec<&str> = style.text.split('\n').collect();
    let mut laid: Vec<(Vec<(ab_glyph::GlyphId, f32)>, f32)> = Vec::new();
    for line in &lines {
        let mut x = 0.0f32;
        let mut prev = None;
        let mut glyphs = Vec::new();
        for c in line.chars() {
            let id = f.glyph_id(c);
            if let Some(p) = prev {
                x += sf.kern(p, id);
            }
            glyphs.push((id, x));
            x += sf.h_advance(id);
            prev = Some(id);
        }
        laid.push((glyphs, x));
    }
    let block_w = laid.iter().map(|(_, w)| *w).fold(0.0, f32::max).ceil();
    let block_h = (line_h * lines.len() as f32).ceil();

    let outline = (style.outline * scale).max(0.0);
    let shadow_off = if style.shadow {
        (px * 0.05).max(1.0)
    } else {
        0.0
    };
    let blur = if style.shadow {
        (px * 0.04).max(1.0)
    } else {
        0.0
    };
    let (bg_x, bg_y) = if style.background {
        (px * 0.4, px * 0.18)
    } else {
        (0.0, 0.0)
    };
    let extra = outline + shadow_off + blur * 2.0;
    let pad_x = (bg_x.max(extra) + 2.0).ceil() as i32;
    let pad_y = (bg_y.max(extra) + 2.0).ceil() as i32;
    let w = block_w as i32 + 2 * pad_x;
    let h = block_h as i32 + 2 * pad_y;
    let (wu, hu) = (w as usize, h as usize);

    // Glyph coverage.
    let mut mask = vec![0f32; wu * hu];
    for (li, (glyphs, line_w)) in laid.iter().enumerate() {
        let x0 = pad_x as f32
            + match style.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => (block_w - line_w) / 2.0,
                TextAlign::Right => block_w - line_w,
            };
        let baseline = pad_y as f32 + li as f32 * line_h + sf.ascent();
        for &(id, gx) in glyphs {
            let g = id.with_scale_and_position(PxScale::from(px), point(x0 + gx, baseline));
            if let Some(og) = f.outline_glyph(g) {
                let b = og.px_bounds();
                og.draw(|x, y, c| {
                    let px = b.min.x as i32 + x as i32;
                    let py = b.min.y as i32 + y as i32;
                    if px >= 0 && py >= 0 && px < w && py < h {
                        let m = &mut mask[py as usize * wu + px as usize];
                        *m = (*m + c).min(1.0);
                    }
                });
            }
        }
    }

    let outline_mask = if outline > 0.2 {
        dilate(&mask, wu, hu, outline)
    } else {
        mask.clone()
    };

    // Composite in premultiplied float RGBA.
    let mut out = vec![[0f32; 4]; wu * hu];
    if style.background {
        let c = premul(style.background_color);
        let (x0, y0) = (pad_x as f32 - bg_x, pad_y as f32 - bg_y);
        let (x1, y1) = (x0 + block_w + 2.0 * bg_x, y0 + block_h + 2.0 * bg_y);
        let radius = px * 0.12;
        for y in 0..hu {
            for x in 0..wu {
                let a =
                    rounded_rect_coverage(x as f32 + 0.5, y as f32 + 0.5, x0, y0, x1, y1, radius);
                if a > 0.0 {
                    over(&mut out[y * wu + x], c, a);
                }
            }
        }
    }
    if style.shadow {
        let soft = box_blur(&outline_mask, wu, hu, blur.round().max(1.0) as usize);
        let off = shadow_off.round() as isize;
        let c = [0.0, 0.0, 0.0, 0.6];
        for y in 0..hu {
            for x in 0..wu {
                let sx = x as isize - off;
                let sy = y as isize - off;
                if sx >= 0 && sy >= 0 && (sx as usize) < wu && (sy as usize) < hu {
                    let a = soft[sy as usize * wu + sx as usize];
                    if a > 0.0 {
                        over(&mut out[y * wu + x], c, a);
                    }
                }
            }
        }
    }
    if outline > 0.2 {
        let c = premul(style.outline_color);
        for (o, &a) in out.iter_mut().zip(&outline_mask) {
            if a > 0.0 {
                over(o, c, a);
            }
        }
    }
    let c = premul(style.color);
    for (o, &a) in out.iter_mut().zip(&mask) {
        if a > 0.0 {
            over(o, c, a);
        }
    }

    let mut data = Vec::with_capacity(wu * hu * 4);
    for p in out {
        for v in p {
            data.push((v * 255.0 + 0.5).clamp(0.0, 255.0) as u8);
        }
    }
    TextImage {
        w: w as u32,
        h: h as u32,
        data,
    }
}

fn premul(c: [u8; 4]) -> [f32; 4] {
    let a = c[3] as f32 / 255.0;
    [
        c[0] as f32 / 255.0 * a,
        c[1] as f32 / 255.0 * a,
        c[2] as f32 / 255.0 * a,
        a,
    ]
}

/// `dst = src * coverage over dst`, premultiplied.
fn over(dst: &mut [f32; 4], src: [f32; 4], coverage: f32) {
    let sa = src[3] * coverage;
    let k = 1.0 - sa;
    for i in 0..3 {
        dst[i] = src[i] * coverage + dst[i] * k;
    }
    dst[3] = sa + dst[3] * k;
}

fn rounded_rect_coverage(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    let cx = x.clamp(x0 + r, x1 - r);
    let cy = y.clamp(y0 + r, y1 - r);
    let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r;
    (0.5 - d).clamp(0.0, 1.0)
}

/// Grows the mask by `r` pixels with a round brush.
fn dilate(mask: &[f32], w: usize, h: usize, r: f32) -> Vec<f32> {
    let ri = r.ceil() as isize;
    let mut offsets = Vec::new();
    for dy in -ri..=ri {
        for dx in -ri..=ri {
            let d = ((dx * dx + dy * dy) as f32).sqrt();
            let wgt = (r + 0.5 - d).clamp(0.0, 1.0);
            if wgt > 0.0 {
                offsets.push((dx, dy, wgt));
            }
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h as isize {
        for x in 0..w as isize {
            let m = mask[y as usize * w + x as usize];
            if m <= 0.0 {
                continue;
            }
            for &(dx, dy, wgt) in &offsets {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                    let o = &mut out[ny as usize * w + nx as usize];
                    *o = o.max(m * wgt);
                }
            }
        }
    }
    out
}

fn box_blur(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut tmp = vec![0f32; w * h];
    let mut out = vec![0f32; w * h];
    let norm = 1.0 / (2 * r + 1) as f32;
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let mut acc: f32 = (0..=r).map(|i| row[i.min(w - 1)]).sum::<f32>() + row[0] * r as f32;
        for x in 0..w {
            tmp[y * w + x] = acc * norm;
            let add = row[(x + r + 1).min(w - 1)];
            let sub = row[x.saturating_sub(r)];
            acc += add - sub;
        }
    }
    for x in 0..w {
        let col = |y: usize| tmp[y * w + x];
        let mut acc: f32 = (0..=r).map(|i| col(i.min(h - 1))).sum::<f32>() + col(0) * r as f32;
        for y in 0..h {
            out[y * w + x] = acc * norm;
            acc += col((y + r + 1).min(h - 1)) - col(y.saturating_sub(r));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------

fn style_key(style: &TextStyle, scale: f32) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    style.text.hash(&mut h);
    style.font.hash(&mut h);
    style.font_file.hash(&mut h);
    style.size.to_bits().hash(&mut h);
    style.color.hash(&mut h);
    style.align.hash(&mut h);
    style.outline.to_bits().hash(&mut h);
    style.outline_color.hash(&mut h);
    style.shadow.hash(&mut h);
    style.background.hash(&mut h);
    style.background_color.hash(&mut h);
    scale.to_bits().hash(&mut h);
    h.finish()
}

/// Keeps recently rendered titles so unchanged text costs nothing per frame.
#[derive(Default)]
pub struct TextCache {
    map: HashMap<u64, Arc<TextImage>>,
    order: VecDeque<u64>,
}

impl TextCache {
    pub fn get(
        &mut self,
        style: &TextStyle,
        scale: f32,
        font_file: Option<&Path>,
    ) -> Arc<TextImage> {
        let key = style_key(style, scale);
        if let Some(img) = self.map.get(&key) {
            return img.clone();
        }
        let img = Arc::new(render(style, scale, font_file));
        self.map.insert(key, img.clone());
        self.order.push_back(key);
        while self.order.len() > 48 {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
        img
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_text_with_effects() {
        let mut style = TextStyle {
            text: "Hello\nWorld".into(),
            ..Default::default()
        };
        style.outline = 4.0;
        style.background = true;
        let img = render(&style, 0.5, None);
        assert!(img.w > 100 && img.h > 80, "{}x{}", img.w, img.h);
        // Some fully opaque white-ish pixels exist (text fill).
        let white = img
            .data
            .chunks(4)
            .filter(|p| p[0] > 240 && p[3] > 240)
            .count();
        assert!(white > 100, "{white}");
        for face in FontFace::ALL {
            style.font = face;
            assert!(render(&style, 0.25, None).w > 10);
        }
    }
}
