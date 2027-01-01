//! Project data model, the `.vproj` file format, and the timeline edit operations.
//!
//! All timeline positions are integer frames at the project frame rate. A clip's `offset` is
//! where it starts inside its content (the in-point of a media file, in timeline frames), and
//! keyframes are stored in content frames, so trimming or splitting a clip never moves its
//! animation. Media is referenced by a path relative to the project file, written with `/`.
//! See `FORMAT.md` for the file format.

use crate::format::{self, SavedWith};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Component, Path, PathBuf};

pub type Id = u64;

/// Extension of project files ("video project").
pub const EXTENSION: &str = "vproj";
/// The `format` field of every project file.
pub const FORMAT: &str = "video-editor-project";
/// The file format version this build writes. It reads this one and every older one
/// (`format::migrate`).
pub const FORMAT_VERSION: u32 = 3;

// ---------------------------------------------------------------------------------------------
// Time

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fps {
    pub num: u32,
    pub den: u32,
}

impl Fps {
    pub const fn new(num: u32, den: u32) -> Self {
        Self { num, den }
    }

    pub fn as_f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }

    /// Seconds at the start of `frames`.
    pub fn secs(self, frames: i64) -> f64 {
        frames as f64 * self.den as f64 / self.num as f64
    }

    pub fn frames_floor(self, secs: f64) -> i64 {
        (secs * self.as_f64() + 1e-6).floor() as i64
    }

    pub fn frames_round(self, secs: f64) -> i64 {
        (secs * self.as_f64()).round() as i64
    }

    /// Whole frames per timecode second (30 for 29.97).
    pub fn nominal(self) -> i64 {
        self.as_f64().round().max(1.0) as i64
    }

    /// Non-drop-frame timecode `HH:MM:SS:FF`.
    pub fn timecode(self, frame: i64) -> String {
        let sign = if frame < 0 { "-" } else { "" };
        let f = frame.abs();
        let n = self.nominal();
        let total = f / n;
        format!(
            "{sign}{:02}:{:02}:{:02}:{:02}",
            total / 3600,
            (total / 60) % 60,
            total % 60,
            f % n
        )
    }

    pub fn label(self) -> String {
        if self.den == 1 {
            format!("{}", self.num)
        } else {
            format!("{:.3}", self.as_f64())
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        }
    }

    /// Closest standard rate to a measured one.
    pub fn from_f64(fps: f64) -> Fps {
        FPS_PRESETS
            .iter()
            .copied()
            .min_by(|a, b| {
                (a.as_f64() - fps)
                    .abs()
                    .partial_cmp(&(b.as_f64() - fps).abs())
                    .unwrap()
            })
            .unwrap_or(Fps::new(30, 1))
    }
}

pub const FPS_PRESETS: &[Fps] = &[
    Fps::new(24000, 1001),
    Fps::new(24, 1),
    Fps::new(25, 1),
    Fps::new(30000, 1001),
    Fps::new(30, 1),
    Fps::new(50, 1),
    Fps::new(60000, 1001),
    Fps::new(60, 1),
];

// ---------------------------------------------------------------------------------------------
// Media

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

/// What probing a media file found. The project file keeps a copy for every file the
/// timeline uses, so clips keep their length while a file is still syncing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub kind: MediaKind,
    /// Seconds. Zero for still images.
    pub duration: f64,
    /// Display size: after rotation and pixel aspect ratio.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_video: bool,
    pub has_audio: bool,
    /// Clockwise rotation to apply to decoded frames: 0, 90, 180 or 270.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub rotation: i32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub video_codec: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub audio_codec: String,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub audio_rate: u32,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub audio_channels: u16,
}

impl MediaInfo {
    /// Usable length in timeline frames, `None` for stills (unlimited).
    pub fn len_frames(&self, fps: Fps) -> Option<i64> {
        match self.kind {
            MediaKind::Image => None,
            _ => Some(fps.frames_floor(self.duration).max(1)),
        }
    }
}

/// File name part of a `/`-separated relative path.
pub fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// `abs` as a `/`-separated path relative to `root`, if it lies inside it.
pub fn relative_path(root: &Path, abs: &Path) -> Option<String> {
    let rest = abs.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for c in rest.components() {
        match c {
            Component::Normal(s) => parts.push(s.to_str()?.to_string()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Joins a `/`-separated relative path onto `root` with the platform's separator.
pub fn join_relative(root: &Path, rel: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    for part in rel.split('/') {
        // Only plain names: no `..`, and no `C:` on Windows, which would replace the root.
        p.extend(
            Path::new(part)
                .components()
                .filter(|c| matches!(c, Component::Normal(_))),
        );
    }
    p
}

/// True for a path that doesn't stay inside the project folder on every system, such as
/// `../a.mp4`, `/a.mp4`, `C:/a.mp4` or a Windows network path.
fn leaves_folder(rel: &str) -> bool {
    let b = rel.as_bytes();
    rel.starts_with(['/', '\\'])
        || (b.len() > 1 && b[0].is_ascii_alphabetic() && b[1] == b':')
        || rel.split(['/', '\\']).any(|part| part == "..")
}

// ---------------------------------------------------------------------------------------------
// Keyframes

/// How a value travels from one keyframe to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ease {
    #[default]
    Linear,
    /// Slow out of this keyframe and slow into the next.
    Smooth,
    /// Keep this value until the next keyframe, then jump.
    Hold,
}

impl Ease {
    pub const ALL: [Ease; 3] = [Ease::Linear, Ease::Smooth, Ease::Hold];

    pub fn name(self) -> &'static str {
        match self {
            Ease::Linear => "Linear",
            Ease::Smooth => "Smooth",
            Ease::Hold => "Hold",
        }
    }

    fn is_linear(&self) -> bool {
        *self == Ease::Linear
    }

    fn shape(self, u: f64) -> f64 {
        match self {
            Ease::Linear => u,
            Ease::Smooth => u * u * (3.0 - 2.0 * u),
            Ease::Hold => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Content frame (see the module docs).
    pub frame: i64,
    pub value: f32,
    /// Interpolation towards the next keyframe.
    #[serde(default, skip_serializing_if = "Ease::is_linear")]
    pub ease: Ease,
}

/// A value that is either constant or animated by keyframes. In the file it is a plain
/// number, or `{"keys": [{"frame": 0, "value": 1.0}, …]}` when animated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "AnimRepr", into = "AnimRepr")]
pub struct Anim {
    /// The value when there are no keyframes.
    pub value: f32,
    /// Sorted by frame, no two on the same frame.
    pub keys: Vec<Key>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum AnimRepr {
    Value(f32),
    Keys { keys: Vec<Key> },
}

impl From<AnimRepr> for Anim {
    fn from(r: AnimRepr) -> Self {
        match r {
            AnimRepr::Value(value) => Anim {
                value,
                keys: Vec::new(),
            },
            AnimRepr::Keys { mut keys } => {
                keys.sort_by_key(|k| k.frame);
                keys.dedup_by_key(|k| k.frame);
                let value = keys.first().map(|k| k.value).unwrap_or(0.0);
                Anim { value, keys }
            }
        }
    }
}

impl From<Anim> for AnimRepr {
    fn from(a: Anim) -> Self {
        if a.keys.is_empty() {
            AnimRepr::Value(a.value)
        } else {
            AnimRepr::Keys { keys: a.keys }
        }
    }
}

impl Anim {
    pub const fn constant(value: f32) -> Self {
        Anim {
            value,
            keys: Vec::new(),
        }
    }

    pub fn is_animated(&self) -> bool {
        !self.keys.is_empty()
    }

    /// Value at a content frame (fractional frames interpolate).
    pub fn at(&self, frame: f64) -> f32 {
        let k = &self.keys;
        match k.len() {
            0 => self.value,
            1 => k[0].value,
            _ => {
                let i = k.partition_point(|key| (key.frame as f64) <= frame);
                if i == 0 {
                    return k[0].value;
                }
                if i == k.len() {
                    return k[k.len() - 1].value;
                }
                let (a, b) = (k[i - 1], k[i]);
                let u = ((frame - a.frame as f64) / (b.frame - a.frame) as f64).clamp(0.0, 1.0);
                let e = a.ease.shape(u);
                (a.value as f64 + (b.value - a.value) as f64 * e) as f32
            }
        }
    }

    pub fn key_index(&self, frame: i64) -> Option<usize> {
        self.keys.binary_search_by_key(&frame, |k| k.frame).ok()
    }

    /// Sets the value seen at `frame`: the constant when not animated, otherwise the
    /// keyframe there (added if missing), the way auto-keying works in most editors.
    pub fn set(&mut self, frame: i64, v: f32) {
        if self.keys.is_empty() {
            self.value = v;
            return;
        }
        match self.keys.binary_search_by_key(&frame, |k| k.frame) {
            Ok(i) => self.keys[i].value = v,
            Err(i) => {
                let ease = i
                    .checked_sub(1)
                    .map(|p| self.keys[p].ease)
                    .unwrap_or_default();
                self.keys.insert(
                    i,
                    Key {
                        frame,
                        value: v,
                        ease,
                    },
                );
            }
        }
    }

    /// Adds a keyframe holding the current value at `frame`, or removes the one there.
    pub fn toggle_key(&mut self, frame: i64) {
        match self.keys.binary_search_by_key(&frame, |k| k.frame) {
            Ok(i) => {
                let k = self.keys.remove(i);
                if self.keys.is_empty() {
                    self.value = k.value;
                }
            }
            Err(i) => {
                let value = self.at(frame as f64);
                let ease = i
                    .checked_sub(1)
                    .map(|p| self.keys[p].ease)
                    .unwrap_or_default();
                self.keys.insert(i, Key { frame, value, ease });
            }
        }
    }

    /// Drops all keyframes, keeping the value seen at `frame`.
    pub fn clear_keys(&mut self, frame: i64) {
        self.value = self.at(frame as f64);
        self.keys.clear();
    }

    /// Moves the keyframe at `from` to `to`, replacing one that is already there.
    pub fn move_key(&mut self, from: i64, to: i64) {
        if from == to {
            return;
        }
        if let Some(i) = self.key_index(from) {
            let mut k = self.keys.remove(i);
            k.frame = to;
            if let Some(j) = self.key_index(to) {
                self.keys.remove(j);
            }
            let pos = self.keys.partition_point(|o| o.frame < to);
            self.keys.insert(pos, k);
        }
    }

    pub fn set_ease(&mut self, frame: i64, ease: Ease) {
        if let Some(i) = self.key_index(frame) {
            self.keys[i].ease = ease;
        }
    }

    pub fn is_zero(&self) -> bool {
        self.keys.is_empty() && self.value == 0.0
    }

    fn is_one(&self) -> bool {
        self.keys.is_empty() && self.value == 1.0
    }
}

// ---------------------------------------------------------------------------------------------
// Clips

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontFace {
    Sans,
    SansBold,
    Display,
    Condensed,
    Serif,
    Mono,
}

impl FontFace {
    pub const ALL: [FontFace; 6] = [
        FontFace::Sans,
        FontFace::SansBold,
        FontFace::Display,
        FontFace::Condensed,
        FontFace::Serif,
        FontFace::Mono,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FontFace::Sans => "Roboto",
            FontFace::SansBold => "Roboto Bold",
            FontFace::Display => "Montserrat Bold",
            FontFace::Condensed => "Oswald Bold",
            FontFace::Serif => "DejaVu Serif",
            FontFace::Mono => "DejaVu Sans Mono",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub text: String,
    pub font: FontFace,
    /// Font size in project pixels.
    pub size: f32,
    /// Unmultiplied RGBA, `#rrggbb` or `#rrggbbaa` in the file.
    #[serde(with = "hex_color")]
    pub color: [u8; 4],
    pub align: TextAlign,
    /// Outline width in project pixels, 0 for none.
    pub outline: f32,
    #[serde(with = "hex_color")]
    pub outline_color: [u8; 4],
    pub shadow: bool,
    pub background: bool,
    #[serde(with = "hex_color")]
    pub background_color: [u8; 4],
    /// A font file in the project folder (relative path), used instead of `font`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_file: Option<String>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            text: "Title".into(),
            font: FontFace::SansBold,
            size: 96.0,
            color: [255, 255, 255, 255],
            align: TextAlign::Center,
            outline: 0.0,
            outline_color: [0, 0, 0, 255],
            shadow: true,
            background: false,
            background_color: [0, 0, 0, 160],
            font_file: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ClipSource {
    /// A media file, by its path relative to the project file.
    Media {
        path: String,
    },
    Timeline {
        id: Id,
    },
    Text(TextStyle),
    Solid {
        #[serde(with = "hex_color")]
        color: [u8; 4],
    },
}

/// How a clip's picture is combined with the tracks below it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Normal,
    Add,
    Screen,
    Multiply,
    Overlay,
    Lighten,
    Darken,
    Difference,
    LinearLight,
}

impl Blend {
    pub const ALL: [Blend; 9] = [
        Blend::Normal,
        Blend::Add,
        Blend::Screen,
        Blend::Multiply,
        Blend::Overlay,
        Blend::Lighten,
        Blend::Darken,
        Blend::Difference,
        Blend::LinearLight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Blend::Normal => "Normal",
            Blend::Add => "Add",
            Blend::Screen => "Screen",
            Blend::Multiply => "Multiply",
            Blend::Overlay => "Overlay",
            Blend::Lighten => "Lighten",
            Blend::Darken => "Darken",
            Blend::Difference => "Difference",
            Blend::LinearLight => "Linear light",
        }
    }

    fn is_normal(&self) -> bool {
        *self == Blend::Normal
    }
}

/// Colour correction, applied in the order of the fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorAdjust {
    /// Multiplies the picture, 1 = unchanged.
    #[serde(skip_serializing_if = "is_one_f32")]
    pub gain: f32,
    /// Above 1 lifts the shadows and midtones.
    #[serde(skip_serializing_if = "is_one_f32")]
    pub gamma: f32,
    #[serde(skip_serializing_if = "is_one_f32")]
    pub contrast: f32,
    /// Points `[in, out]` from 0 to 1, sorted, with straight lines between them. Empty = off.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub curve: Vec<[f32; 2]>,
    /// 0 is black and white, 1 unchanged.
    #[serde(skip_serializing_if = "is_one_f32")]
    pub saturation: f32,
    /// Degrees around the colour wheel.
    #[serde(skip_serializing_if = "is_zero_f32")]
    pub hue: f32,
}

impl Default for ColorAdjust {
    fn default() -> Self {
        Self {
            gain: 1.0,
            gamma: 1.0,
            contrast: 1.0,
            curve: Vec::new(),
            saturation: 1.0,
            hue: 0.0,
        }
    }
}

impl ColorAdjust {
    pub fn is_default(&self) -> bool {
        *self == ColorAdjust::default()
    }
}

fn is_one_f32(v: &f32) -> bool {
    *v == 1.0
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    Blur,
    Glitch,
    Invert,
    Kaleidoscope,
    Mirror,
    Noise,
    Pixelate,
    Posterize,
    RgbSplit,
    Shake,
    Vhs,
    Wave,
}

impl EffectKind {
    pub const ALL: [EffectKind; 12] = [
        EffectKind::Blur,
        EffectKind::Glitch,
        EffectKind::Invert,
        EffectKind::Kaleidoscope,
        EffectKind::Mirror,
        EffectKind::Noise,
        EffectKind::Pixelate,
        EffectKind::Posterize,
        EffectKind::RgbSplit,
        EffectKind::Shake,
        EffectKind::Vhs,
        EffectKind::Wave,
    ];

    pub fn name(self) -> &'static str {
        match self {
            EffectKind::Blur => "Blur",
            EffectKind::Glitch => "Glitch",
            EffectKind::Invert => "Invert",
            EffectKind::Kaleidoscope => "Kaleidoscope",
            EffectKind::Mirror => "Mirror",
            EffectKind::Noise => "Noise",
            EffectKind::Pixelate => "Pixelate",
            EffectKind::Posterize => "Posterize",
            EffectKind::RgbSplit => "RGB Split",
            EffectKind::Shake => "Shake",
            EffectKind::Vhs => "VHS",
            EffectKind::Wave => "Wave",
        }
    }
}

/// A picture effect. `amount` goes from 0 (off) to 1 (strong) and can be keyframed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub kind: EffectKind,
    pub amount: Anim,
}

/// Clip properties. The transform and levels can be keyframed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipProps {
    /// Position offset from the frame centre, in project pixels.
    #[serde(skip_serializing_if = "Anim::is_zero")]
    pub x: Anim,
    #[serde(skip_serializing_if = "Anim::is_zero")]
    pub y: Anim,
    /// Size relative to "fit to frame".
    #[serde(skip_serializing_if = "Anim::is_one")]
    pub zoom: Anim,
    /// Degrees, clockwise.
    #[serde(skip_serializing_if = "Anim::is_zero")]
    pub rotation: Anim,
    #[serde(skip_serializing_if = "Anim::is_one")]
    pub opacity: Anim,
    /// Linear gain for audio clips.
    #[serde(skip_serializing_if = "Anim::is_one")]
    pub volume: Anim,
    /// Fade handles, in frames from the clip's edges.
    #[serde(skip_serializing_if = "is_zero_i64")]
    pub fade_in: i64,
    #[serde(skip_serializing_if = "is_zero_i64")]
    pub fade_out: i64,
    #[serde(skip_serializing_if = "Blend::is_normal")]
    pub blend: Blend,
    #[serde(skip_serializing_if = "ColorAdjust::is_default")]
    pub color: ColorAdjust,
    /// Applied in order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// Low-pass filter for audio clips: the cutoff in Hz, 0 for off.
    #[serde(skip_serializing_if = "Anim::is_zero")]
    pub low_pass: Anim,
}

impl Default for ClipProps {
    fn default() -> Self {
        Self {
            x: Anim::constant(0.0),
            y: Anim::constant(0.0),
            zoom: Anim::constant(1.0),
            rotation: Anim::constant(0.0),
            opacity: Anim::constant(1.0),
            volume: Anim::constant(1.0),
            fade_in: 0,
            fade_out: 0,
            blend: Blend::Normal,
            color: ColorAdjust::default(),
            effects: Vec::new(),
            low_pass: Anim::constant(0.0),
        }
    }
}

/// The animatable clip properties, for code that treats them alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Param {
    X,
    Y,
    Zoom,
    Rotation,
    Opacity,
    Volume,
}

impl Param {
    pub const ALL: [Param; 6] = [
        Param::X,
        Param::Y,
        Param::Zoom,
        Param::Rotation,
        Param::Opacity,
        Param::Volume,
    ];
}

/// The transform and opacity of a clip at one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    pub rotation: f32,
    pub opacity: f32,
}

impl ClipProps {
    fn is_default(&self) -> bool {
        *self == ClipProps::default()
    }

    pub fn get(&self, p: Param) -> &Anim {
        match p {
            Param::X => &self.x,
            Param::Y => &self.y,
            Param::Zoom => &self.zoom,
            Param::Rotation => &self.rotation,
            Param::Opacity => &self.opacity,
            Param::Volume => &self.volume,
        }
    }

    pub fn get_mut(&mut self, p: Param) -> &mut Anim {
        match p {
            Param::X => &mut self.x,
            Param::Y => &mut self.y,
            Param::Zoom => &mut self.zoom,
            Param::Rotation => &mut self.rotation,
            Param::Opacity => &mut self.opacity,
            Param::Volume => &mut self.volume,
        }
    }

    pub fn transform_at(&self, local: f64) -> Transform {
        Transform {
            x: self.x.at(local),
            y: self.y.at(local),
            zoom: self.zoom.at(local).clamp(0.01, 16.0),
            rotation: self.rotation.at(local),
            opacity: self.opacity.at(local).clamp(0.0, 1.0),
        }
    }

    /// True when the clip has to be drawn on a layer of its own before it is combined.
    pub fn needs_layer(&self) -> bool {
        !self.blend.is_normal() || !self.color.is_default() || !self.effects.is_empty()
    }

    /// True when position, zoom or rotation change over time.
    pub fn has_motion(&self) -> bool {
        self.x.is_animated()
            || self.y.is_animated()
            || self.zoom.is_animated()
            || self.rotation.is_animated()
    }

    pub fn has_keys(&self) -> bool {
        Param::ALL.iter().any(|&p| self.get(p).is_animated())
    }

    /// Every content frame that has a keyframe on any property, sorted.
    pub fn key_frames(&self) -> Vec<i64> {
        let set: BTreeSet<i64> = Param::ALL
            .iter()
            .flat_map(|&p| self.get(p).keys.iter().map(|k| k.frame))
            .collect();
        set.into_iter().collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    CrossDissolve,
    DipToBlack,
    DipToWhite,
    WipeLeft,
    WipeRight,
    WipeUp,
    WipeDown,
    PushLeft,
    PushRight,
    Zoom,
    Heart,
    Star,
    Additive,
    NonAdditive,
    Flip,
    Glitch,
}

impl TransitionKind {
    pub const ALL: [TransitionKind; 16] = [
        TransitionKind::CrossDissolve,
        TransitionKind::DipToBlack,
        TransitionKind::DipToWhite,
        TransitionKind::WipeLeft,
        TransitionKind::WipeRight,
        TransitionKind::WipeUp,
        TransitionKind::WipeDown,
        TransitionKind::PushLeft,
        TransitionKind::PushRight,
        TransitionKind::Zoom,
        TransitionKind::Heart,
        TransitionKind::Star,
        TransitionKind::Additive,
        TransitionKind::NonAdditive,
        TransitionKind::Flip,
        TransitionKind::Glitch,
    ];

    pub fn name(self) -> &'static str {
        match self {
            TransitionKind::CrossDissolve => "Cross Dissolve",
            TransitionKind::DipToBlack => "Dip to Black",
            TransitionKind::DipToWhite => "Dip to White",
            TransitionKind::WipeLeft => "Wipe Left",
            TransitionKind::WipeRight => "Wipe Right",
            TransitionKind::WipeUp => "Wipe Up",
            TransitionKind::WipeDown => "Wipe Down",
            TransitionKind::PushLeft => "Push Left",
            TransitionKind::PushRight => "Push Right",
            TransitionKind::Zoom => "Zoom",
            TransitionKind::Heart => "Heart",
            TransitionKind::Star => "Star",
            TransitionKind::Additive => "Additive Dissolve",
            TransitionKind::NonAdditive => "Non-Additive Dissolve",
            TransitionKind::Flip => "Flip",
            TransitionKind::Glitch => "Glitch",
        }
    }

    /// Audio tracks only cross-fade.
    pub fn for_audio(self) -> TransitionKind {
        TransitionKind::CrossDissolve
    }
}

/// A transition into a clip from the clip that ends exactly where it starts.
/// It is centred on the cut and uses media past the outgoing clip's end and before the
/// incoming clip's start (held frames when the file has none).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: TransitionKind,
    pub duration: i64,
}

impl Transition {
    /// Frames of the transition before the cut.
    pub fn before(&self) -> i64 {
        self.duration / 2
    }
    /// Frames of the transition after the cut.
    pub fn after(&self) -> i64 {
        self.duration - self.duration / 2
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: Id,
    pub start: i64,
    pub duration: i64,
    /// Where the clip starts inside its content (the in-point of a media file).
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub offset: i64,
    /// Playback speed of a media file: 2 is twice as fast, a negative speed plays backwards
    /// from the file's end. `offset` counts frames of the content at this speed.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub speed: f64,
    pub source: ClipSource,
    /// Clips that share a link id are selected, moved and cut together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Id>,
    #[serde(default, skip_serializing_if = "ClipProps::is_default")]
    pub props: ClipProps,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_in: Option<Transition>,
}

impl Clip {
    pub fn new(id: Id, start: i64, duration: i64, source: ClipSource) -> Self {
        Clip {
            id,
            start,
            duration,
            offset: 0,
            speed: 1.0,
            source,
            link: None,
            props: ClipProps::default(),
            transition_in: None,
        }
    }

    pub fn end(&self) -> i64 {
        self.start + self.duration
    }

    pub fn contains(&self, frame: i64) -> bool {
        frame >= self.start && frame < self.end()
    }

    /// The media file this clip plays, as a project-relative path.
    pub fn media(&self) -> Option<&str> {
        match &self.source {
            ClipSource::Media { path } => Some(path),
            _ => None,
        }
    }

    /// Seconds into a file of `duration` seconds at content time `secs`.
    pub fn media_secs(&self, secs: f64, duration: f64) -> f64 {
        if self.speed < 0.0 {
            duration + secs * self.speed
        } else {
            secs * self.speed
        }
    }

    /// Content frame shown at timeline frame `frame` (keyframes use this time base).
    pub fn local(&self, frame: f64) -> f64 {
        frame - self.start as f64 + self.offset as f64
    }

    /// Content frame at timeline frame `frame`, clamped to the clip.
    pub fn local_frame(&self, frame: i64) -> i64 {
        frame.clamp(self.start, self.end() - 1) - self.start + self.offset
    }

    /// Timeline frame of content frame `local`.
    pub fn timeline_frame(&self, local: i64) -> i64 {
        local + self.start - self.offset
    }

    fn shift_offset(&mut self, by: i64) {
        self.offset += by;
    }

    /// Video opacity / audio gain multiplier from the clip's fade handles.
    pub fn fade_gain(&self, frame_pos: f64) -> f32 {
        let mut g = 1.0f64;
        let local = frame_pos - self.start as f64;
        if self.props.fade_in > 0 && local < self.props.fade_in as f64 {
            g *= (local / self.props.fade_in as f64).clamp(0.0, 1.0);
        }
        let to_end = self.end() as f64 - frame_pos;
        if self.props.fade_out > 0 && to_end < self.props.fade_out as f64 {
            g *= (to_end / self.props.fade_out as f64).clamp(0.0, 1.0);
        }
        g as f32
    }

    fn clamp_fades(&mut self) {
        self.props.fade_in = self.props.fade_in.clamp(0, self.duration);
        self.props.fade_out = self
            .props
            .fade_out
            .clamp(0, self.duration - self.props.fade_in);
    }
}

fn one() -> f64 {
    1.0
}

fn is_one(v: &f64) -> bool {
    *v == 1.0
}

// ---------------------------------------------------------------------------------------------
// Tracks and project

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    Video,
    Audio,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: Id,
    pub kind: TrackKind,
    /// Video: visible. Audio: not muted.
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub locked: bool,
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn clip_at(&self, frame: i64) -> Option<&Clip> {
        // Clips are sorted and never overlap.
        let i = self.clips.partition_point(|c| c.end() <= frame);
        self.clips.get(i).filter(|c| c.contains(frame))
    }

    pub fn index_of(&self, id: Id) -> Option<usize> {
        self.clips.iter().position(|c| c.id == id)
    }

    /// The clip ending exactly where clip `i` starts.
    pub fn prev_adjacent(&self, i: usize) -> Option<&Clip> {
        let c = &self.clips[i];
        i.checked_sub(1)
            .map(|p| &self.clips[p])
            .filter(|p| p.end() == c.start)
    }

    /// The clip starting exactly where clip `i` ends.
    pub fn next_adjacent(&self, i: usize) -> Option<&Clip> {
        let c = &self.clips[i];
        self.clips.get(i + 1).filter(|n| n.start == c.end())
    }

    pub fn end(&self) -> i64 {
        self.clips.last().map(|c| c.end()).unwrap_or(0)
    }

    fn sort(&mut self) {
        self.clips.sort_by_key(|c| c.start);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectSettings {
    pub width: u32,
    pub height: u32,
    pub fps: Fps,
    pub sample_rate: u32,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: Fps::new(30, 1),
            sample_rate: 48000,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub tracks: Vec<Track>,
    pub mark_in: Option<i64>,
    pub mark_out: Option<i64>,
}

/// The parts of a project that undo/redo restores.
#[derive(Clone, Debug, PartialEq)]
pub struct EditState {
    pub timeline_names: BTreeMap<Id, String>,
    pub timelines: BTreeMap<Id, Timeline>,
    pub active: Id,
    pub settings: ProjectSettings,
    pub tracks: Vec<Track>,
    pub mark_in: Option<i64>,
    pub mark_out: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    /// Always [`FORMAT`]; lets other tools recognise the file.
    pub format: String,
    pub version: u32,
    /// The build that last saved the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_with: Option<SavedWith>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub timelines: BTreeMap<Id, Timeline>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub timeline_names: BTreeMap<Id, String>,
    // The active tracks live in Project.tracks. Main is always active on disk.
    #[serde(skip)]
    pub active: Id,
    pub name: String,
    pub settings: ProjectSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark_in: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark_out: Option<i64>,
    pub tracks: Vec<Track>,
    /// Probe results by project-relative path. In memory this holds every file seen in the
    /// project folder; the file only keeps the ones the timeline uses.
    #[serde(default)]
    pub media: BTreeMap<String, MediaInfo>,
    #[serde(skip)]
    pub next_id: Id,
    /// The folder the project file is in. Media paths are relative to it.
    #[serde(skip)]
    pub root: PathBuf,
    /// Why the file it was read from must not be overwritten; empty when it can be.
    #[serde(skip)]
    pub problems: Vec<String>,
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

pub const DEFAULT_STILL_SECS: f64 = 5.0;
pub const DEFAULT_TEXT_SECS: f64 = 5.0;

impl Project {
    pub fn new() -> Self {
        let mut p = Project {
            format: FORMAT.into(),
            version: FORMAT_VERSION,
            saved_with: None,
            active: 0,
            timelines: BTreeMap::new(),
            timeline_names: BTreeMap::new(),
            name: "Untitled".into(),
            settings: ProjectSettings::default(),
            mark_in: None,
            mark_out: None,
            tracks: Vec::new(),
            media: BTreeMap::new(),
            next_id: 1,
            root: PathBuf::new(),
            problems: Vec::new(),
        };
        p.add_track(TrackKind::Video);
        p.add_track(TrackKind::Video);
        p.add_track(TrackKind::Audio);
        p.add_track(TrackKind::Audio);
        p
    }

    // -----------------------------------------------------------------------------------------
    // File format

    /// The project as JSON, without the record of the build that saved it: two projects are the
    /// same edit when this is the same. The media table is limited to the files the timeline
    /// uses.
    pub fn to_json(&self) -> String {
        self.write(None)
    }

    /// The project as it is written to disk. Only write it when [`Project::to_json`] changed,
    /// which keeps sync tools and diffs quiet.
    pub fn to_file(&self) -> String {
        self.write(Some(SavedWith::current()))
    }

    fn write(&self, saved_with: Option<SavedWith>) -> String {
        let used = self.used_media();
        let mut p = self.clone();
        p.format = FORMAT.into();
        p.version = FORMAT_VERSION;
        p.saved_with = saved_with;
        p.switch_timeline(0);
        p.media.retain(|k, _| used.contains(k.as_str()));
        let mut s = serde_json::to_string_pretty(&p).expect("project serializes");
        s.push('\n');
        s
    }

    /// Parses a project file of any format version. `root` is the folder it was read from.
    pub fn from_json(text: &str, root: &Path) -> anyhow::Result<Project> {
        let mut v: serde_json::Value = serde_json::from_str(text)?;
        let format = v.get("format").and_then(|f| f.as_str()).unwrap_or("");
        if format != FORMAT {
            anyhow::bail!("not a video editor project (format is {format:?})");
        }
        format::migrate(&mut v)?;
        let unknown = format::unknown_fields(&v);
        let mut p: Project = serde_json::from_value(v)?;
        p.root = root.to_path_buf();
        anyhow::ensure!(
            !p.timelines.contains_key(&0) && p.valid_timelines(),
            "Invalid, circular or excessively deep timeline reference"
        );
        if !unknown.is_empty() {
            p.problems.push(format!(
                "it has parts this version doesn't know ({})",
                unknown.join(", ")
            ));
        }
        for path in p.files() {
            if leaves_folder(&path) {
                p.problems
                    .push(format!("{path} is outside the project folder"));
            }
        }
        p.fix_ids();
        p.validate();
        Ok(p)
    }

    pub fn load(path: &Path) -> anyhow::Result<Project> {
        let text = std::fs::read_to_string(path)?;
        let root = path.parent().unwrap_or(Path::new("."));
        Self::from_json(&text, root)
    }

    /// Absolute path of a project-relative media path.
    pub fn media_path(&self, rel: &str) -> PathBuf {
        join_relative(&self.root, rel)
    }

    /// Media needed by this edit, excluding detached timelines and other edits.
    pub fn active_media(&self) -> BTreeSet<&str> {
        let mut files = BTreeSet::new();
        let mut visited = BTreeSet::new();
        let mut pending = vec![&self.tracks];
        while let Some(tracks) = pending.pop() {
            for c in tracks.iter().flat_map(|t| &t.clips) {
                if let Some(path) = c.media() {
                    files.insert(path);
                }
                if let ClipSource::Timeline { id } = c.source
                    && visited.insert(id)
                    && let Some(child) = self.timelines.get(&id)
                {
                    pending.push(&child.tracks);
                }
            }
        }
        files
    }

    /// Media referenced anywhere in the project.
    pub fn used_media(&self) -> BTreeSet<&str> {
        self.all_tracks()
            .flat_map(|t| t.clips.iter().filter_map(|c| c.media()))
            .collect()
    }

    /// Every file the project refers to: its media and its fonts.
    pub fn files(&self) -> BTreeSet<String> {
        let fonts = self
            .all_tracks()
            .flat_map(|t| &t.clips)
            .filter_map(|c| match &c.source {
                ClipSource::Text(t) => t.font_file.clone(),
                _ => None,
            });
        let media = self.used_media().into_iter().map(String::from);
        media.chain(fonts).collect()
    }

    /// Replaces the path of every file the project refers to.
    pub fn map_files(&mut self, new_path: impl Fn(&str) -> String) {
        let timelines = self.timelines.values_mut().flat_map(|t| &mut t.tracks);
        for c in self
            .tracks
            .iter_mut()
            .chain(timelines)
            .flat_map(|t| &mut t.clips)
        {
            match &mut c.source {
                ClipSource::Media { path } => *path = new_path(path),
                ClipSource::Text(TextStyle {
                    font_file: Some(path),
                    ..
                }) => *path = new_path(path),
                _ => {}
            }
        }
        self.media = std::mem::take(&mut self.media)
            .into_iter()
            .map(|(path, info)| (new_path(&path), info))
            .collect();
    }

    // -----------------------------------------------------------------------------------------

    fn all_tracks(&self) -> impl Iterator<Item = &Track> {
        self.tracks
            .iter()
            .chain(self.timelines.values().flat_map(|t| &t.tracks))
    }

    pub fn timeline_name(&self, id: Id) -> String {
        self.timeline_names.get(&id).cloned().unwrap_or_else(|| {
            if id == 0 {
                "Main Timeline".into()
            } else {
                format!("Timeline {id}")
            }
        })
    }

    pub fn switch_timeline(&mut self, id: Id) {
        let Some(mut other) = self.timelines.remove(&id) else {
            return;
        };
        std::mem::swap(&mut self.tracks, &mut other.tracks);
        std::mem::swap(&mut self.mark_in, &mut other.mark_in);
        std::mem::swap(&mut self.mark_out, &mut other.mark_out);
        self.timelines.insert(self.active, other);
        self.active = id;
    }

    // Check every timeline, including ones no longer placed on the main timeline.
    pub fn valid_timelines(&self) -> bool {
        fn depth(
            p: &Project,
            id: Id,
            level: usize,
            seen: &mut BTreeMap<Id, usize>,
        ) -> Option<usize> {
            if level > 16 {
                return None;
            }
            if let Some(&d) = seen.get(&id) {
                return (d > 0).then_some(d);
            }
            seen.insert(id, 0);
            let tracks = if id == p.active {
                &p.tracks
            } else {
                &p.timelines.get(&id)?.tracks
            };
            let mut d = 1;
            for c in tracks.iter().flat_map(|t| &t.clips) {
                if let ClipSource::Timeline { id: child } = c.source {
                    d = d.max(1 + depth(p, child, level + 1, seen)?);
                }
            }
            seen.insert(id, d);
            Some(d)
        }
        let mut seen = BTreeMap::new();
        std::iter::once(self.active)
            .chain(self.timelines.keys().copied())
            .all(|id| depth(self, id, 1, &mut seen).is_some_and(|d| d <= 16))
    }

    pub fn nest(&mut self, ids: &BTreeSet<Id>) -> Result<Vec<Id>, &'static str> {
        let mut start = i64::MAX;
        let mut end = 0;
        let mut destinations = BTreeSet::new();
        for (i, t) in self.tracks.iter().enumerate() {
            for c in t.clips.iter().filter(|c| ids.contains(&c.id)) {
                if t.locked {
                    return Err("Unlock selected tracks first");
                }
                start = start.min(c.start);
                end = end.max(c.end());
                if !destinations
                    .iter()
                    .any(|&j: &usize| self.tracks[j].kind == t.kind)
                {
                    destinations.insert(i);
                }
            }
        }
        if destinations.is_empty() {
            return Err("Select clips to nest first");
        }
        for &i in &destinations {
            if self.tracks[i]
                .clips
                .iter()
                .any(|c| !ids.contains(&c.id) && c.start < end && c.end() > start)
            {
                return Err("Selection would cover other clips on the same track");
            }
        }
        let before = self.edit_state();
        let id = self.alloc_id();
        let mut child = Timeline::default();
        for i in 0..self.tracks.len() {
            let track_id = self.alloc_id();
            let t = &mut self.tracks[i];
            let mut clips = Vec::new();
            t.clips.retain(|c| {
                if !ids.contains(&c.id) {
                    return true;
                }
                let mut moved = c.clone();
                moved.start -= start;
                if clips
                    .last()
                    .is_none_or(|prev: &Clip| prev.end() != moved.start)
                {
                    moved.transition_in = None;
                }
                clips.push(moved);
                false
            });
            child.tracks.push(Track {
                id: track_id,
                kind: t.kind,
                enabled: t.enabled,
                locked: false,
                clips,
            });
        }
        self.timelines.insert(id, child);
        let link = (destinations.len() > 1).then(|| self.alloc_id());
        let mut made = Vec::new();
        for i in destinations {
            let mut c = Clip::new(
                self.alloc_id(),
                start,
                end - start,
                ClipSource::Timeline { id },
            );
            c.link = link;
            made.push(c.id);
            self.insert_clip(i, c);
        }
        if !self.valid_timelines() {
            self.restore(before);
            return Err("Timeline nesting limit reached");
        }
        self.validate();
        Ok(made)
    }

    pub fn alloc_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Makes sure `next_id` is above every id in use (after loading a file).
    pub fn fix_ids(&mut self) {
        let mut max = self
            .active
            .max(self.timelines.keys().copied().max().unwrap_or(0));
        for t in self.all_tracks() {
            max = max.max(t.id);
            for c in &t.clips {
                max = max.max(c.id).max(c.link.unwrap_or(0));
            }
        }
        self.next_id = self.next_id.max(max + 1);
    }

    pub fn edit_state(&self) -> EditState {
        EditState {
            active: self.active,
            timelines: self.timelines.clone(),
            timeline_names: self.timeline_names.clone(),
            settings: self.settings.clone(),
            tracks: self.tracks.clone(),
            mark_in: self.mark_in,
            mark_out: self.mark_out,
        }
    }

    pub fn restore(&mut self, s: EditState) {
        self.active = s.active;
        self.timelines = s.timelines;
        self.timeline_names = s.timeline_names;
        self.settings = s.settings;
        self.tracks = s.tracks;
        self.mark_in = s.mark_in;
        self.mark_out = s.mark_out;
        self.fix_ids();
    }

    pub fn fps(&self) -> Fps {
        self.settings.fps
    }

    pub fn media_info(&self, rel: &str) -> Option<&MediaInfo> {
        self.media.get(rel)
    }

    /// Media info of a clip's file.
    pub fn clip_media(&self, clip: &Clip) -> Option<(&str, &MediaInfo)> {
        let (rel, info) = self.media.get_key_value(clip.media()?)?;
        Some((rel.as_str(), info))
    }

    pub fn add_track(&mut self, kind: TrackKind) -> usize {
        let id = self.alloc_id();
        let track = Track {
            id,
            kind,
            clips: Vec::new(),
            enabled: true,
            locked: false,
        };
        // Keep video tracks first, audio tracks after.
        let pos = match kind {
            TrackKind::Video => self
                .tracks
                .iter()
                .rposition(|t| t.kind == TrackKind::Video)
                .map(|i| i + 1)
                .unwrap_or(0),
            TrackKind::Audio => self.tracks.len(),
        };
        self.tracks.insert(pos, track);
        pos
    }

    pub fn remove_track(&mut self, idx: usize) {
        if idx < self.tracks.len() {
            let kind = self.tracks[idx].kind;
            if self.tracks_of(kind).len() > 1 {
                self.tracks.remove(idx);
            }
        }
    }

    /// Track indices of one kind, bottom-up for video (V1 first) and top-down for audio (A1 first).
    pub fn tracks_of(&self, kind: TrackKind) -> Vec<usize> {
        (0..self.tracks.len())
            .filter(|&i| self.tracks[i].kind == kind)
            .collect()
    }

    pub fn track_label(&self, idx: usize) -> String {
        let t = &self.tracks[idx];
        let n = self.tracks[..idx]
            .iter()
            .filter(|o| o.kind == t.kind)
            .count()
            + 1;
        match t.kind {
            TrackKind::Video => format!("V{n}"),
            TrackKind::Audio => format!("A{n}"),
        }
    }

    /// End of the last clip.
    pub fn duration(&self) -> i64 {
        self.tracks.iter().map(|t| t.end()).max().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.iter().all(|t| t.clips.is_empty())
    }

    pub fn find_clip(&self, id: Id) -> Option<(usize, usize)> {
        for (ti, t) in self.tracks.iter().enumerate() {
            if let Some(ci) = t.index_of(id) {
                return Some((ti, ci));
            }
        }
        None
    }

    pub fn clip(&self, id: Id) -> Option<&Clip> {
        self.find_clip(id).map(|(t, c)| &self.tracks[t].clips[c])
    }

    pub fn clip_mut(&mut self, id: Id) -> Option<&mut Clip> {
        self.find_clip(id)
            .map(|(t, c)| &mut self.tracks[t].clips[c])
    }

    pub fn clip_track(&self, id: Id) -> Option<usize> {
        self.find_clip(id).map(|(t, _)| t)
    }

    /// The clip and every clip linked to it.
    pub fn linked_group(&self, id: Id) -> Vec<Id> {
        let Some(clip) = self.clip(id) else {
            return Vec::new();
        };
        match clip.link {
            None => vec![id],
            Some(link) => self
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .filter(|c| c.link == Some(link))
                .map(|c| c.id)
                .collect(),
        }
    }

    /// Source length limit for a clip in timeline frames (`None` = unlimited).
    pub fn source_len(&self, clip: &Clip) -> Option<i64> {
        if let ClipSource::Timeline { id } = clip.source {
            let end = self
                .timelines
                .get(&id)?
                .tracks
                .iter()
                .map(Track::end)
                .max()
                .unwrap_or(0);
            return Some(end.max(clip.offset + clip.duration));
        }
        self.clip_media(clip)
            .and_then(|(_, info)| info.len_frames(self.fps()))
            .map(|n| ((n as f64 / clip.speed.abs()).floor() as i64).max(1))
    }

    pub fn clip_name(&self, clip: &Clip) -> String {
        match &clip.source {
            ClipSource::Timeline { id } => self.timeline_name(*id),
            ClipSource::Media { path } => file_name(path).to_string(),
            ClipSource::Text(t) => {
                let first = t.text.lines().next().unwrap_or("").trim();
                if first.is_empty() {
                    "Text".into()
                } else {
                    first.to_string()
                }
            }
            ClipSource::Solid { .. } => "Solid Color".into(),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Edit operations

    /// Overwrite: removes, trims or splits whatever lies in `[start, end)` on a track.
    pub fn clear_range(&mut self, track: usize, start: i64, end: i64) {
        if end <= start {
            return;
        }
        let old = std::mem::take(&mut self.tracks[track].clips);
        let mut out = Vec::with_capacity(old.len() + 1);
        for mut c in old {
            let (cs, ce) = (c.start, c.end());
            if ce <= start || cs >= end {
                out.push(c);
            } else if cs >= start && ce <= end {
                // Fully covered: dropped.
            } else if cs < start && ce > end {
                let mut right = c.clone();
                right.id = self.alloc_id();
                right.link = None;
                right.transition_in = None;
                right.props.fade_in = 0;
                right.start = end;
                right.duration = ce - end;
                right.shift_offset(end - cs);
                right.clamp_fades();
                c.duration = start - cs;
                c.props.fade_out = 0;
                c.clamp_fades();
                out.push(c);
                out.push(right);
            } else if cs < start {
                c.duration = start - cs;
                c.clamp_fades();
                out.push(c);
            } else {
                let cut = end - cs;
                c.start = end;
                c.duration -= cut;
                c.shift_offset(cut);
                c.transition_in = None;
                c.clamp_fades();
                out.push(c);
            }
        }
        self.tracks[track].clips = out;
        self.tracks[track].sort();
    }

    /// Places a clip on a track, overwriting what is under it.
    pub fn insert_clip(&mut self, track: usize, clip: Clip) {
        self.clear_range(track, clip.start, clip.end());
        self.tracks[track].clips.push(clip);
        self.tracks[track].sort();
    }

    /// Creates clips for a media file (which must be in `media`): video on `video_track`
    /// and/or audio on `audio_track`, linked when both exist. Returns the new clip ids.
    pub fn place_media(
        &mut self,
        rel: &str,
        start: i64,
        video_track: Option<usize>,
        audio_track: Option<usize>,
    ) -> Vec<Id> {
        let Some(info) = self.media.get(rel).cloned() else {
            return Vec::new();
        };
        let fps = self.fps();
        let duration = info
            .len_frames(fps)
            .unwrap_or_else(|| fps.frames_round(DEFAULT_STILL_SECS));
        let start = start.max(0);
        let video_track = video_track.filter(|_| info.has_video);
        let audio_track = audio_track.filter(|_| info.has_audio);
        let link = if video_track.is_some() && audio_track.is_some() {
            Some(self.alloc_id())
        } else {
            None
        };
        let mut ids = Vec::new();
        for track in [video_track, audio_track].into_iter().flatten() {
            let id = self.alloc_id();
            let mut clip = Clip::new(
                id,
                start,
                duration,
                ClipSource::Media {
                    path: rel.to_string(),
                },
            );
            clip.link = link;
            self.insert_clip(track, clip);
            ids.push(id);
        }
        self.validate();
        ids
    }

    /// Adds a generated clip (text or solid) on a video track.
    pub fn place_generator(&mut self, track: usize, start: i64, source: ClipSource) -> Id {
        let id = self.alloc_id();
        let duration = self.fps().frames_round(DEFAULT_TEXT_SECS);
        self.insert_clip(track, Clip::new(id, start.max(0), duration, source));
        self.validate();
        id
    }

    /// Changes a media clip's speed. It keeps showing the same part of the file, so its
    /// length on the timeline changes, but never runs into the next clip.
    pub fn set_speed(&mut self, id: Id, speed: f64) {
        let Some(track) = self.clip_track(id) else {
            return;
        };
        let Some(old) = self.clip(id).cloned().filter(|c| c.media().is_some()) else {
            return;
        };
        let speed = speed.clamp(-10.0, 10.0);
        if speed.abs() < 0.05 || speed == old.speed {
            return;
        }
        let whole = |s: f64| {
            let c = Clip {
                speed: s,
                ..old.clone()
            };
            self.source_len(&c).unwrap_or(i64::MAX)
        };
        let (before, after) = (whole(old.speed), whole(speed));
        // Turning a clip around counts its start from the other end of the file.
        let from = if (old.speed < 0.0) == (speed < 0.0) {
            old.offset
        } else {
            (before - old.offset - old.duration).max(0)
        };
        let k = old.speed.abs() / speed.abs();
        let offset = ((from as f64 * k).round() as i64).min(after - 1).max(0);
        let next = self.tracks[track]
            .clips
            .iter()
            .map(|c| c.start)
            .filter(|&s| s > old.start)
            .min()
            .unwrap_or(i64::MAX);
        let duration = ((old.duration as f64 * k).round() as i64)
            .min(after - offset)
            .min(next - old.start)
            .max(1);
        if let Some(c) = self.clip_mut(id) {
            c.speed = speed;
            c.offset = offset;
            c.duration = duration;
        }
        self.validate();
    }

    /// Splits one clip at `at`. Returns the id of the new right-hand part.
    pub fn split_clip(&mut self, id: Id, at: i64) -> Option<Id> {
        let (ti, ci) = self.find_clip(id)?;
        let c = &self.tracks[ti].clips[ci];
        if at <= c.start || at >= c.end() || self.tracks[ti].locked {
            return None;
        }
        let new_id = self.alloc_id();
        let c = &mut self.tracks[ti].clips[ci];
        let mut right = c.clone();
        right.id = new_id;
        right.start = at;
        right.duration = c.end() - at;
        right.shift_offset(at - c.start);
        right.transition_in = None;
        right.props.fade_in = 0;
        right.clamp_fades();
        c.duration = at - c.start;
        c.props.fade_out = 0;
        c.clamp_fades();
        self.tracks[ti].clips.insert(ci + 1, right);
        Some(new_id)
    }

    /// Splits the given clips (and their linked partners) at `at`.
    /// The right-hand parts keep their own shared link.
    pub fn split_clips(&mut self, ids: &[Id], at: i64) -> Vec<Id> {
        let mut done = HashSet::new();
        let mut new_links: BTreeMap<Id, Id> = BTreeMap::new();
        let mut created = Vec::new();
        for &id in ids {
            if !done.insert(id) {
                continue;
            }
            let old_link = self.clip(id).and_then(|c| c.link);
            if let Some(new_id) = self.split_clip(id, at) {
                created.push(new_id);
                if let Some(old) = old_link {
                    let link = match new_links.get(&old) {
                        Some(&l) => l,
                        None => {
                            let l = self.alloc_id();
                            new_links.insert(old, l);
                            l
                        }
                    };
                    if let Some(c) = self.clip_mut(new_id) {
                        c.link = Some(link);
                    }
                }
            }
        }
        self.validate();
        created
    }

    /// Clips on unlocked tracks under `frame`.
    pub fn clips_at(&self, frame: i64) -> Vec<Id> {
        self.tracks
            .iter()
            .filter(|t| !t.locked)
            .filter_map(|t| t.clip_at(frame).map(|c| c.id))
            .collect()
    }

    pub fn remove_clips(&mut self, ids: &HashSet<Id>) -> Vec<(usize, Clip)> {
        let mut removed = Vec::new();
        for (ti, t) in self.tracks.iter_mut().enumerate() {
            if t.locked {
                continue;
            }
            let mut keep = Vec::with_capacity(t.clips.len());
            for c in t.clips.drain(..) {
                if ids.contains(&c.id) {
                    removed.push((ti, c));
                } else {
                    keep.push(c);
                }
            }
            t.clips = keep;
        }
        self.validate();
        removed
    }

    /// Deletes clips and closes the gaps they leave on their tracks.
    pub fn ripple_delete(&mut self, ids: &HashSet<Id>) {
        let removed = self.remove_clips(ids);
        let mut per_track: BTreeMap<usize, Vec<(i64, i64)>> = BTreeMap::new();
        for (ti, c) in &removed {
            per_track.entry(*ti).or_default().push((c.start, c.end()));
        }
        for (ti, mut ranges) in per_track {
            ranges.sort();
            // Merge overlapping ranges so nothing shifts twice.
            let mut merged: Vec<(i64, i64)> = Vec::new();
            for (s, e) in ranges {
                if let Some(last) = merged.last_mut()
                    && s <= last.1
                {
                    last.1 = last.1.max(e);
                    continue;
                }
                merged.push((s, e));
            }
            for c in &mut self.tracks[ti].clips {
                let shift: i64 = merged
                    .iter()
                    .filter(|(_, e)| *e <= c.start)
                    .map(|(s, e)| e - s)
                    .sum();
                c.start -= shift;
            }
            self.tracks[ti].sort();
        }
        self.validate();
    }

    /// How far a group of clips may move left/right without leaving frame 0.
    pub fn clamp_move_delta(&self, ids: &[Id], delta: i64) -> i64 {
        let min_start = ids
            .iter()
            .filter_map(|&id| self.clip(id))
            .map(|c| c.start)
            .min()
            .unwrap_or(0);
        delta.max(-min_start)
    }

    /// Track a clip lands on when moved `track_delta` tracks within its kind.
    pub fn shifted_track(&self, track: usize, track_delta: i32) -> usize {
        let kind = self.tracks[track].kind;
        let list = self.tracks_of(kind);
        let pos = list.iter().position(|&t| t == track).unwrap_or(0) as i32;
        let new = (pos + track_delta).clamp(0, list.len() as i32 - 1);
        list[new as usize]
    }

    /// Moves clips by `delta` frames. Clips of `kind` also move `track_delta` tracks.
    /// What lies under the moved clips is overwritten.
    pub fn move_clips(&mut self, ids: &[Id], delta: i64, kind: TrackKind, track_delta: i32) {
        let delta = self.clamp_move_delta(ids, delta);
        let mut targets = Vec::new();
        for &id in ids {
            if let Some((ti, _)) = self.find_clip(id) {
                if self.tracks[ti].locked {
                    continue;
                }
                let nt = if self.tracks[ti].kind == kind {
                    self.shifted_track(ti, track_delta)
                } else {
                    ti
                };
                if self.tracks[nt].locked {
                    continue;
                }
                targets.push((id, nt));
            }
        }
        let set: HashSet<Id> = targets.iter().map(|(id, _)| *id).collect();
        let mut removed: BTreeMap<Id, Clip> = BTreeMap::new();
        for t in &mut self.tracks {
            let mut keep = Vec::with_capacity(t.clips.len());
            for c in t.clips.drain(..) {
                if set.contains(&c.id) {
                    removed.insert(c.id, c);
                } else {
                    keep.push(c);
                }
            }
            t.clips = keep;
        }
        for (id, nt) in targets {
            if let Some(mut c) = removed.remove(&id) {
                c.start += delta;
                self.insert_clip(nt, c);
            }
        }
        self.validate();
    }

    /// Allowed range for moving a clip's left (`left = true`) or right edge by `delta`.
    fn trim_limits(&self, id: Id, left: bool) -> Option<(i64, i64)> {
        let (ti, ci) = self.find_clip(id)?;
        let t = &self.tracks[ti];
        let c = &t.clips[ci];
        let src_len = self.source_len(c);
        if left {
            let prev_end = if ci > 0 { t.clips[ci - 1].end() } else { 0 };
            let mut lo = prev_end - c.start;
            if src_len.is_some() {
                lo = lo.max(-c.offset);
            }
            let hi = c.duration - 1;
            Some((lo, hi))
        } else {
            let next_start = t.clips.get(ci + 1).map(|n| n.start).unwrap_or(i64::MAX / 4);
            let mut hi = next_start - c.end();
            if let Some(len) = src_len {
                hi = hi.min(len - c.offset - c.duration);
            }
            let lo = 1 - c.duration;
            Some((lo, hi))
        }
    }

    /// Trims the left or right edge of the clips by `delta` frames (positive = later).
    /// All clips move by the same amount, limited by the tightest one.
    pub fn trim_clips(&mut self, ids: &[Id], left: bool, delta: i64) -> i64 {
        let mut lo = i64::MIN;
        let mut hi = i64::MAX;
        for &id in ids {
            if let Some((l, h)) = self.trim_limits(id, left) {
                lo = lo.max(l);
                hi = hi.min(h);
            }
        }
        if lo > hi {
            return 0;
        }
        let d = delta.clamp(lo, hi);
        if d == 0 {
            return 0;
        }
        for &id in ids {
            if let Some(c) = self.clip_mut(id) {
                if left {
                    c.start += d;
                    c.duration -= d;
                    c.shift_offset(d);
                } else {
                    c.duration += d;
                }
                c.clamp_fades();
            }
        }
        self.validate();
        d
    }

    /// Finds a cut (a clip ending exactly where the next begins) on a track near `frame`.
    /// Returns the id of the incoming clip.
    pub fn cut_near(&self, track: usize, frame: f64, tolerance: f64) -> Option<Id> {
        let t = &self.tracks[track];
        let mut best: Option<(f64, Id)> = None;
        for i in 1..t.clips.len() {
            if t.prev_adjacent(i).is_some() {
                let d = (t.clips[i].start as f64 - frame).abs();
                if d <= tolerance && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, t.clips[i].id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// Adds a transition into clip `id` (which must have an adjacent clip before it).
    pub fn set_transition(&mut self, id: Id, kind: TransitionKind, duration: i64) -> bool {
        let Some((ti, ci)) = self.find_clip(id) else {
            return false;
        };
        if self.tracks[ti].prev_adjacent(ci).is_none() {
            return false;
        }
        let kind = match self.tracks[ti].kind {
            TrackKind::Audio => kind.for_audio(),
            TrackKind::Video => kind,
        };
        self.tracks[ti].clips[ci].transition_in = Some(Transition {
            kind,
            duration: duration.max(2),
        });
        self.validate();
        true
    }

    /// Adds a transition at a cut, plus a matching cross-fade on the linked audio cut.
    pub fn add_transition_at_cut(&mut self, id: Id, kind: TransitionKind, duration: i64) -> bool {
        if !self.set_transition(id, kind, duration) {
            return false;
        }
        let Some((ti, ci)) = self.find_clip(id) else {
            return true;
        };
        let t = &self.tracks[ti];
        let prev_link = t.prev_adjacent(ci).and_then(|p| p.link);
        let this_link = t.clips[ci].link;
        if let (Some(pl), Some(tl)) = (prev_link, this_link) {
            let partner: Vec<Id> = self
                .tracks
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != ti)
                .flat_map(|(_, t)| {
                    (0..t.clips.len()).filter_map(move |i| {
                        let c = &t.clips[i];
                        let p = t.prev_adjacent(i)?;
                        (c.link == Some(tl) && p.link == Some(pl)).then_some(c.id)
                    })
                })
                .collect();
            for p in partner {
                self.set_transition(p, kind, duration);
            }
        }
        true
    }

    /// Sorts clips, drops transitions whose cut no longer exists, clamps fades and
    /// transition lengths. Call after every edit.
    pub fn validate(&mut self) {
        for t in &mut self.tracks {
            t.sort();
            for i in 0..t.clips.len() {
                let prev = if i > 0 && t.clips[i - 1].end() == t.clips[i].start {
                    Some(t.clips[i - 1].duration)
                } else {
                    None
                };
                let c = &mut t.clips[i];
                match (prev, c.transition_in.as_mut()) {
                    (None, Some(_)) => c.transition_in = None,
                    (Some(prev_dur), Some(tr)) => {
                        let max = 2 * prev_dur.min(c.duration);
                        tr.duration = tr.duration.clamp(1.min(max), max.max(1));
                    }
                    _ => {}
                }
                c.clamp_fades();
            }
        }
    }

    /// Edit points (clip starts and ends) on all tracks, sorted, without duplicates.
    pub fn edit_points(&self) -> Vec<i64> {
        let mut v: Vec<i64> = self
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter().flat_map(|c| [c.start, c.end()]))
            .collect();
        v.push(0);
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Export range: in/out marks if both are set, else the whole timeline.
    pub fn render_range(&self, use_marks: bool) -> (i64, i64) {
        if use_marks
            && let (Some(i), Some(o)) = (self.mark_in, self.mark_out)
            && o > i
        {
            return (i, o);
        }
        (0, self.duration())
    }
}

// ---------------------------------------------------------------------------------------------
// Serde helpers

fn yes() -> bool {
    true
}

fn is_zero_i64(v: &i64) -> bool {
    *v == 0
}

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

fn is_zero_u16(v: &u16) -> bool {
    *v == 0
}

/// Colours as `#rrggbb` (opaque) or `#rrggbbaa`. Reading also accepts `[r, g, b, a]`.
mod hex_color {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(c: &[u8; 4], s: S) -> Result<S::Ok, S::Error> {
        let t = if c[3] == 255 {
            format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
        };
        s.serialize_str(&t)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 4], D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Hex(String),
            Array([u8; 4]),
        }
        match Repr::deserialize(d)? {
            Repr::Array(a) => Ok(a),
            Repr::Hex(s) => parse(&s).ok_or_else(|| D::Error::custom(format!("bad colour {s:?}"))),
        }
    }

    pub fn parse(s: &str) -> Option<[u8; 4]> {
        let h = s.strip_prefix('#')?;
        if !h.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        match h.len() {
            6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
            8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    pub fn video_info(secs: f64) -> MediaInfo {
        MediaInfo {
            kind: MediaKind::Video,
            duration: secs,
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            rotation: 0,
            video_codec: "h264".into(),
            audio_codec: "aac".into(),
            audio_rate: 48000,
            audio_channels: 2,
        }
    }

    fn project_with_media(secs: f64) -> (Project, String) {
        let mut p = Project::new();
        let rel = "Video/x.mp4".to_string();
        p.media.insert(rel.clone(), video_info(secs));
        (p, rel)
    }

    fn v1(p: &Project) -> usize {
        p.tracks_of(TrackKind::Video)[0]
    }
    fn a1(p: &Project) -> usize {
        p.tracks_of(TrackKind::Audio)[0]
    }

    #[test]
    fn timecode() {
        let f = Fps::new(30, 1);
        assert_eq!(f.timecode(0), "00:00:00:00");
        assert_eq!(f.timecode(30 * 61 + 5), "00:01:01:05");
        assert_eq!(Fps::new(30000, 1001).nominal(), 30);
        assert_eq!(Fps::new(30000, 1001).label(), "29.97");
        assert_eq!(Fps::new(25, 1).label(), "25");
    }

    #[test]
    fn place_links_video_and_audio() {
        let (mut p, m) = project_with_media(10.0);
        let ids = p.place_media(&m, 0, Some(v1(&p)), Some(a1(&p)));
        assert_eq!(ids.len(), 2);
        let link = p.clip(ids[0]).unwrap().link;
        assert!(link.is_some());
        assert_eq!(p.clip(ids[1]).unwrap().link, link);
        assert_eq!(p.clip(ids[0]).unwrap().duration, 300);
        assert_eq!(p.linked_group(ids[0]).len(), 2);
    }

    #[test]
    fn overwrite_splits_and_trims() {
        let (mut p, m) = project_with_media(10.0);
        let t = v1(&p);
        p.place_media(&m, 0, Some(t), None);
        // Overwrite the middle: [100, 150)
        p.clear_range(t, 100, 150);
        let clips = &p.tracks[t].clips;
        assert_eq!(clips.len(), 2);
        assert_eq!((clips[0].start, clips[0].duration), (0, 100));
        assert_eq!(
            (clips[1].start, clips[1].duration, clips[1].offset),
            (150, 150, 150)
        );
        // Trim the head of the second clip.
        p.clear_range(t, 140, 160);
        let clips = &p.tracks[t].clips;
        assert_eq!(
            (clips[1].start, clips[1].duration, clips[1].offset),
            (160, 140, 160)
        );
    }

    #[test]
    fn split_and_transition() {
        let (mut p, m) = project_with_media(10.0);
        let ids = p.place_media(&m, 0, Some(v1(&p)), Some(a1(&p)));
        let new = p.split_clips(&ids, 120);
        assert_eq!(new.len(), 2);
        // Right parts are linked to each other, not to the left parts.
        let l0 = p.clip(new[0]).unwrap().link;
        assert_eq!(l0, p.clip(new[1]).unwrap().link);
        assert_ne!(l0, p.clip(ids[0]).unwrap().link);
        assert_eq!(p.clip(new[0]).unwrap().offset, 120);
        // Transition at the cut also cross-fades the linked audio.
        let vid_right = new
            .iter()
            .copied()
            .find(|&id| p.clip_track(id) == Some(v1(&p)))
            .unwrap();
        assert!(p.add_transition_at_cut(vid_right, TransitionKind::CrossDissolve, 30));
        let aud_right = new.iter().copied().find(|&id| id != vid_right).unwrap();
        assert!(p.clip(aud_right).unwrap().transition_in.is_some());
        // Moving the right clip away removes the transition.
        p.move_clips(&[vid_right], 10, TrackKind::Video, 0);
        assert!(p.clip(vid_right).unwrap().transition_in.is_none());
    }

    #[test]
    fn trim_is_limited_by_media_and_neighbours() {
        let (mut p, m) = project_with_media(4.0);
        let t = v1(&p);
        let ids = p.place_media(&m, 0, Some(t), None);
        // Can't extend past the end of the media.
        assert_eq!(p.trim_clips(&ids, false, 50), 0);
        // Shorten by 30, then extend by 50 -> limited to 30.
        assert_eq!(p.trim_clips(&ids, false, -30), -30);
        assert_eq!(p.trim_clips(&ids, false, 50), 30);
        // Left edge can't go before the source start.
        assert_eq!(p.trim_clips(&ids, true, -10), 0);
        assert_eq!(p.trim_clips(&ids, true, 15), 15);
        let c = p.clip(ids[0]).unwrap();
        assert_eq!((c.start, c.duration, c.offset), (15, 105, 15));
        // A neighbour blocks the right edge.
        let ids2 = p.place_media(&m, 130, Some(t), None);
        assert_eq!(p.trim_clips(&ids, false, 100), 0);
        assert_eq!(p.trim_clips(&ids2, true, 20), 20);
        assert_eq!(p.trim_clips(&ids2, true, -100), -20);
        assert_eq!(p.clip(ids2[0]).unwrap().start, 130);
    }

    #[test]
    fn ripple_delete_closes_gap() {
        let (mut p, m) = project_with_media(2.0);
        let t = v1(&p);
        let first = p.place_media(&m, 0, Some(t), None);
        p.place_media(&m, 60, Some(t), None);
        p.place_media(&m, 120, Some(t), None);
        p.ripple_delete(&first.into_iter().collect());
        let starts: Vec<i64> = p.tracks[t].clips.iter().map(|c| c.start).collect();
        assert_eq!(starts, vec![0, 60]);
    }

    #[test]
    fn move_between_tracks_overwrites() {
        let (mut p, m) = project_with_media(2.0);
        let v = p.tracks_of(TrackKind::Video);
        let c1 = p.place_media(&m, 0, Some(v[0]), None);
        p.place_media(&m, 0, Some(v[1]), None);
        p.move_clips(&c1, 30, TrackKind::Video, 1);
        assert!(p.tracks[v[0]].clips.is_empty());
        let clips = &p.tracks[v[1]].clips;
        assert_eq!(clips.len(), 2);
        assert_eq!((clips[0].start, clips[0].duration), (0, 30));
        assert_eq!((clips[1].start, clips[1].duration), (30, 60));
        // Moving left past zero is clamped.
        p.move_clips(&c1, -1000, TrackKind::Video, 0);
        assert_eq!(p.clip(c1[0]).unwrap().start, 0);
    }

    #[test]
    fn keyframes_interpolate_and_edit() {
        let mut a = Anim::constant(1.0);
        assert_eq!(a.at(50.0), 1.0);
        // Setting a value without keyframes changes the constant.
        a.set(10, 2.0);
        assert_eq!((a.value, a.keys.len()), (2.0, 0));
        // Two keyframes: linear in between, held outside.
        a.toggle_key(0);
        a.set(100, 4.0);
        assert_eq!(a.keys.len(), 2);
        assert_eq!(a.at(-5.0), 2.0);
        assert_eq!(a.at(50.0), 3.0);
        assert_eq!(a.at(200.0), 4.0);
        // Smooth is slower near the ends, equal in the middle.
        a.set_ease(0, Ease::Smooth);
        assert!(a.at(10.0) < 2.2);
        assert!((a.at(50.0) - 3.0).abs() < 1e-6);
        a.set_ease(0, Ease::Hold);
        assert_eq!(a.at(99.0), 2.0);
        // Adding a key in between keeps the current value there; moving and removing.
        a.set_ease(0, Ease::Linear);
        a.toggle_key(50);
        assert_eq!(a.keys[1].value, 3.0);
        a.move_key(50, 100);
        assert_eq!(a.keys.len(), 2, "moving onto a key replaces it");
        assert_eq!(a.at(100.0), 3.0);
        a.toggle_key(0);
        a.toggle_key(100);
        assert!(!a.is_animated());
        assert_eq!(a.value, 3.0, "the last value stays");
    }

    #[test]
    fn keyframes_stay_with_the_content() {
        let (mut p, m) = project_with_media(10.0);
        let t = v1(&p);
        let id = p.place_media(&m, 30, Some(t), None)[0];
        {
            let c = p.clip_mut(id).unwrap();
            c.props.zoom.toggle_key(0);
            c.props.zoom.set(60, 2.0);
        }
        let zoom_at = |p: &Project, frame: i64| {
            let c = p.tracks[t].clip_at(frame).unwrap();
            c.props.zoom.at(c.local(frame as f64))
        };
        assert_eq!(zoom_at(&p, 60), 1.5);
        // Splitting and left-trimming don't move the animation on the timeline.
        p.split_clips(&[id], 50);
        assert_eq!(zoom_at(&p, 60), 1.5);
        let right = p.tracks[t].clips[1].id;
        p.trim_clips(&[right], true, 5);
        assert_eq!(zoom_at(&p, 60), 1.5);
        // Moving the clip moves the animation with it.
        p.move_clips(&[right], 10, TrackKind::Video, 0);
        assert_eq!(zoom_at(&p, 70), 1.5);
    }

    #[test]
    fn file_format_round_trip() {
        let (mut p, m) = project_with_media(10.0);
        p.media.insert("Audio/unused.wav".into(), video_info(1.0));
        p.name = "Holiday".into();
        let v = p.tracks_of(TrackKind::Video);
        let ids = p.place_media(&m, 0, Some(v[0]), Some(a1(&p)));
        p.clip_mut(ids[0]).unwrap().props.x.toggle_key(0);
        p.clip_mut(ids[0]).unwrap().props.x.set(30, 100.0);
        let title = p.place_generator(v[1], 10, ClipSource::Text(TextStyle::default()));
        p.clip_mut(title).unwrap().props.opacity = Anim::constant(0.5);
        let json = p.to_json();
        // Readable: type tags, relative paths, hex colours, defaults left out.
        assert!(
            json.contains("\"format\": \"video-editor-project\""),
            "{json}"
        );
        assert!(json.contains("\"type\": \"media\""));
        assert!(json.contains("\"path\": \"Video/x.mp4\""));
        assert!(json.contains("\"color\": \"#ffffff\""));
        assert!(json.contains("\"keys\""));
        assert!(!json.contains("unused.wav"), "only used media is written");
        assert!(!json.contains("fade_in"));
        assert!(!json.contains("next_id"));
        let back = Project::from_json(&json, Path::new("/somewhere")).unwrap();
        assert_eq!(back.tracks, p.tracks);
        assert_eq!(back.media.len(), 1);
        assert_eq!(
            back.media_path("Video/x.mp4"),
            Path::new("/somewhere").join("Video").join("x.mp4")
        );
        assert!(back.next_id > title);
        // Saving again gives identical bytes.
        assert_eq!(back.to_json(), json);
        // Foreign and future files are refused.
        assert!(Project::from_json("{\"format\": \"other\"}", Path::new(".")).is_err());
        let future = json.replace("\"version\": 3", "\"version\": 99");
        assert!(Project::from_json(&future, Path::new(".")).is_err());
    }

    #[test]
    fn format_doc_example_loads() {
        let doc = include_str!("../FORMAT.md");
        let json = doc
            .split("```json\n")
            .nth(1)
            .unwrap()
            .split("\n```")
            .next()
            .unwrap();
        let p = Project::from_json(json, Path::new("/p")).unwrap();
        assert_eq!(p.tracks.len(), 4);
        let zoom = &p.clip(6).unwrap().props.zoom;
        assert_eq!(zoom.keys[0].ease, Ease::Smooth);
        // Content frame 45 is the clip's first frame on the timeline (start 0, offset 45).
        assert_eq!(zoom.at(p.clip(6).unwrap().local(0.0)), 1.0);
        assert_eq!(
            p.clip(9).unwrap().transition_in.unwrap().kind,
            TransitionKind::CrossDissolve
        );
        assert_eq!(p.clip(7).unwrap().link, p.clip(6).unwrap().link);
        // The example is exactly what the editor writes.
        assert_eq!(p.to_json(), format!("{json}\n"));
    }

    #[test]
    fn relative_paths() {
        let root = Path::new("/p/Holiday");
        assert_eq!(
            relative_path(root, &root.join("Video").join("a b.mp4")).as_deref(),
            Some("Video/a b.mp4")
        );
        assert_eq!(relative_path(root, Path::new("/p/other.mp4")), None);
        assert_eq!(
            join_relative(root, "Video/../x.mp4"),
            root.join("Video").join("x.mp4")
        );
        assert_eq!(file_name("Video/a.mp4"), "a.mp4");
        assert_eq!(
            hex_color::parse("#11223380"),
            Some([0x11, 0x22, 0x33, 0x80])
        );
        assert_eq!(hex_color::parse("#112233"), Some([0x11, 0x22, 0x33, 255]));
        assert_eq!(hex_color::parse("112233"), None);
    }

    #[test]
    fn speed_changes_length_and_source_position() {
        let mut p = Project::new();
        p.media.insert(
            "a.mov".into(),
            MediaInfo {
                kind: MediaKind::Video,
                duration: 10.0,
                has_video: true,
                ..serde_json::from_str(r#"{"kind":"video","duration":10.0,"width":16,"height":9,"fps":30.0,"has_video":true,"has_audio":false,"video_codec":"h264"}"#).unwrap()
            },
        );
        let id = p.place_media("a.mov", 0, Some(0), None)[0];
        p.clip_mut(id).unwrap().offset = 60;
        p.clip_mut(id).unwrap().duration = 90;
        p.set_speed(id, 0.5);
        let c = p.clip(id).unwrap().clone();
        assert_eq!((c.offset, c.duration), (120, 180));
        assert_eq!(p.source_len(&c), Some(600));
        assert_eq!(c.media_secs(4.0, 10.0), 2.0);
        // Backwards: the same two to five seconds, now from the other end.
        p.set_speed(id, -1.0);
        let c = p.clip(id).unwrap().clone();
        assert_eq!((c.offset, c.duration), (150, 90));
        assert_eq!(c.media_secs(5.0, 10.0), 5.0);
        let json = p.to_json();
        assert!(json.contains("\"speed\": -1.0"));
    }
}
