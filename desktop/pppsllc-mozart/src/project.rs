//! The song data: channels (instruments), patterns (notes), the playlist and the mixer.
//!
//! The GUI owns the authoritative [`Project`]. Each time it changes, a copy is sent to the
//! audio thread, which plays from its own copy. Everything here is plain data.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::presets;
use crate::sample::SampleData;

/// Ticks per beat (quarter note).
pub const PPQ: u32 = 96;
/// One step of the step sequencer: a 16th note.
pub const STEP: u32 = PPQ / 4;
pub const BEATS_PER_BAR: u32 = 4;
pub const BAR: u32 = PPQ * BEATS_PER_BAR;
/// Mixer track 0 is the master, the rest are inserts.
pub const MIXER_TRACKS: usize = 16;
pub const MIN_PLAYLIST_TRACKS: usize = 12;
/// The key that step sequencer notes get (C5 in FL Studio naming).
pub const DEFAULT_KEY: u8 = 60;
pub const DEFAULT_VELOCITY: f32 = 0.78;

pub type Id = u32;

pub const PALETTE: [[u8; 3]; 10] = [
    [242, 140, 64],
    [96, 200, 120],
    [90, 170, 240],
    [230, 90, 110],
    [190, 130, 240],
    [240, 210, 90],
    [80, 210, 200],
    [240, 120, 200],
    [160, 200, 80],
    [140, 150, 255],
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// Start in ticks from the start of the pattern.
    pub start: u32,
    /// Length in ticks.
    pub len: u32,
    /// MIDI key number (60 = C5).
    pub key: u8,
    /// 0..=1
    pub vel: f32,
}

impl Note {
    pub fn end(&self) -> u32 {
        self.start + self.len
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pattern {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording: Option<PathBuf>,
    #[serde(skip)]
    pub take: Option<SampleRef>,
    pub id: Id,
    pub name: String,
    pub color: [u8; 3],
    /// Length in bars; the pattern loops at this length.
    pub bars: u32,
    /// Notes per channel id.
    pub notes: BTreeMap<Id, Vec<Note>>,
}

impl Pattern {
    pub fn len_ticks(&self) -> u32 {
        self.bars.max(1) * BAR
    }

    pub fn notes(&self, channel: Id) -> &[Note] {
        self.notes
            .get(&channel)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn notes_mut(&mut self, channel: Id) -> &mut Vec<Note> {
        self.notes.entry(channel).or_default()
    }

    /// Grows the pattern so a note ending at `tick` fits.
    pub fn fit(&mut self, tick: u32) {
        let bars = tick.div_ceil(BAR).max(1);
        if bars > self.bars {
            self.bars = bars.min(64);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.recording.is_none() && self.notes.values().all(|n| n.is_empty())
    }
}

// ---------------------------------------------------------------------------------------------
// Instruments

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wave {
    Sine,
    Triangle,
    Saw,
    Square,
    Pulse,
    Noise,
}

impl Wave {
    pub const ALL: [Wave; 6] = [
        Wave::Sine,
        Wave::Triangle,
        Wave::Saw,
        Wave::Square,
        Wave::Pulse,
        Wave::Noise,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Wave::Sine => "Sine",
            Wave::Triangle => "Triangle",
            Wave::Saw => "Saw",
            Wave::Square => "Square",
            Wave::Pulse => "Pulse",
            Wave::Noise => "Noise",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterMode {
    Off,
    LowPass12,
    LowPass24,
    HighPass,
    BandPass,
}

impl FilterMode {
    pub const ALL: [FilterMode; 5] = [
        FilterMode::Off,
        FilterMode::LowPass12,
        FilterMode::LowPass24,
        FilterMode::HighPass,
        FilterMode::BandPass,
    ];
    pub fn name(self) -> &'static str {
        match self {
            FilterMode::Off => "Off",
            FilterMode::LowPass12 => "LP 12",
            FilterMode::LowPass24 => "LP 24",
            FilterMode::HighPass => "HP",
            FilterMode::BandPass => "BP",
        }
    }
}

/// Envelope times in seconds, sustain level 0..=1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Adsr {
    pub a: f32,
    pub d: f32,
    pub s: f32,
    pub r: f32,
}

impl Adsr {
    pub const fn new(a: f32, d: f32, s: f32, r: f32) -> Self {
        Self { a, d, s, r }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Osc {
    pub wave: Wave,
    pub level: f32,
    /// Coarse tuning in semitones.
    pub semi: i32,
    /// Fine tuning in cents.
    pub fine: f32,
}

/// Subtractive synth with three oscillators, unison, a filter, two envelopes and an LFO.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SynthParams {
    pub osc: [Osc; 3],
    pub unison: u32,
    /// Unison detune spread in cents.
    pub detune: f32,
    /// Unison stereo spread 0..=1.
    pub spread: f32,
    pub filter: FilterMode,
    /// Hz
    pub cutoff: f32,
    /// 0..=1
    pub resonance: f32,
    /// -1..=1, scaled to ±6 octaves.
    pub env_amount: f32,
    /// 0..=1, how much the cutoff follows the key.
    pub key_track: f32,
    pub amp_env: Adsr,
    pub filter_env: Adsr,
    /// Hz
    pub lfo_rate: f32,
    /// Vibrato depth in semitones.
    pub lfo_pitch: f32,
    /// Cutoff modulation depth in octaves.
    pub lfo_cutoff: f32,
    /// One voice at a time; overlapping notes glide (legato).
    pub mono: bool,
    /// Glide time in seconds.
    pub glide: f32,
    pub gain: f32,
}

impl Default for SynthParams {
    fn default() -> Self {
        Self {
            osc: [
                Osc {
                    wave: Wave::Saw,
                    level: 1.0,
                    semi: 0,
                    fine: 0.0,
                },
                Osc {
                    wave: Wave::Square,
                    level: 0.0,
                    semi: 0,
                    fine: 7.0,
                },
                Osc {
                    wave: Wave::Sine,
                    level: 0.0,
                    semi: -12,
                    fine: 0.0,
                },
            ],
            unison: 1,
            detune: 12.0,
            spread: 0.6,
            filter: FilterMode::LowPass24,
            cutoff: 6000.0,
            resonance: 0.15,
            env_amount: 0.0,
            key_track: 0.3,
            amp_env: Adsr::new(0.003, 0.3, 0.8, 0.15),
            filter_env: Adsr::new(0.001, 0.4, 0.0, 0.2),
            lfo_rate: 5.0,
            lfo_pitch: 0.0,
            lfo_cutoff: 0.0,
            mono: false,
            glide: 0.06,
            gain: 0.7,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum RawTable {
    Classic,
    Pulse,
    Vowel,
    Glass,
    Razor,
    Organ,
}

impl RawTable {
    pub const ALL: [Self; 6] = [
        Self::Classic,
        Self::Pulse,
        Self::Vowel,
        Self::Glass,
        Self::Razor,
        Self::Organ,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RawOsc {
    pub table: RawTable,
    pub morph: f32,
    pub detune: f32,
    pub voices: usize,
    pub width: f32,
    pub level: f32,
    pub semi: i32,
    pub fine: f32,
    pub bend: f32,
}

impl Default for RawOsc {
    fn default() -> Self {
        Self {
            table: RawTable::Classic,
            morph: 0.06,
            detune: 0.52,
            voices: 13,
            width: 0.93,
            level: 0.86,
            semi: 0,
            fine: 0.0,
            bend: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum RawNoise {
    White,
    Pink,
    Dust,
    Digital,
    Metal,
    Sample,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum RawDrive {
    Soft,
    Hard,
    Fold,
    Sine,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RawParams {
    // Keep the original morph and detune keys on oscillator A.
    #[serde(flatten)]
    pub a: RawOsc,
    pub b: RawOsc,
    pub mono: bool,
    pub glide: f32,
    pub fm: f32,
    pub sub: f32,
    pub noise: f32,
    pub source: RawNoise,
    pub path: Option<PathBuf>,
    #[serde(skip)]
    pub sample: Option<SampleRef>,
    pub color: f32,
    pub cutoff: f32,
    pub filter: FilterMode,
    pub resonance: f32,
    pub filter_env: Adsr,
    pub env_depth: f32,
    pub punch: f32,
    pub sweep: f32,
    pub rate: f32,
    /// Beats per cycle, zero selects the free-running rate.
    pub beats: f32,
    pub curve: [f32; 8],
    pub scan: f32,
    pub fm_depth: f32,
    pub pump: f32,
    pub drive: f32,
    pub shape: RawDrive,
    pub compression: f32,
    pub chorus: f32,
    pub chorus_rate: f32,
    pub chorus_depth: f32,
    pub delay: f32,
    pub echo_beats: f32,
    pub feedback: f32,
    pub echo_damp: f32,
    pub reverb: f32,
    pub damping: f32,
    pub reverb_width: f32,
    pub size: f32,
    pub gain: f32,
    pub amp_env: Adsr,
}

impl Default for RawParams {
    fn default() -> Self {
        Self {
            a: RawOsc::default(),
            b: RawOsc {
                table: RawTable::Pulse,
                voices: 7,
                level: 0.38,
                semi: 12,
                fine: 4.0,
                detune: 0.37,
                morph: 0.25,
                ..RawOsc::default()
            },
            mono: false,
            glide: 0.075,
            fm: 0.0,
            sub: 0.36,
            noise: 0.045,
            source: RawNoise::White,
            path: None,
            sample: None,
            color: 0.9,
            cutoff: 6800.0,
            filter: FilterMode::LowPass12,
            resonance: 0.19,
            filter_env: Adsr::new(0.001, 0.46, 0.14, 0.25),
            env_depth: 1.65,
            punch: 0.08,
            sweep: 0.12,
            rate: 0.55,
            beats: 0.0,
            curve: [0.0, 0.707, 1.0, 0.707, 0.0, -0.707, -1.0, -0.707],
            scan: 0.065,
            fm_depth: 0.0,
            pump: 0.0,
            drive: 0.24,
            shape: RawDrive::Soft,
            compression: 0.52,
            chorus: 0.22,
            chorus_rate: 0.8,
            chorus_depth: 0.5,
            echo_damp: 0.53,
            damping: 0.5,
            reverb_width: 1.0,
            delay: 0.24,
            echo_beats: 0.75,
            feedback: 0.37,
            reverb: 0.24,
            size: 0.78,
            gain: 0.55,
            amp_env: Adsr::new(0.003, 0.38, 0.83, 0.24),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FmOp {
    /// Frequency ratio to the note.
    pub ratio: f32,
    /// Output level (carriers) or modulation depth (modulators), 0..=1.
    pub level: f32,
    pub env: Adsr,
}

/// Four operator FM (phase modulation) synth.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FmParams {
    pub ops: [FmOp; 4],
    /// Index into [`FM_ALGORITHMS`].
    pub algorithm: usize,
    /// Self modulation of operator 4, 0..=1.
    pub feedback: f32,
    /// How much velocity brightens the sound (modulation depth), 0..=1.
    pub vel_sens: f32,
    pub gain: f32,
}

impl Default for FmParams {
    fn default() -> Self {
        presets::fm_presets()[0].1.clone()
    }
}

/// An FM routing: which operators modulate which, and which are heard.
pub struct FmAlgorithm {
    pub name: &'static str,
    /// `mods[i]` is a bit mask of the operators that modulate operator i.
    /// Only higher numbered operators can modulate lower ones.
    pub mods: [u8; 4],
    /// Bit mask of the operators that are heard.
    pub carriers: u8,
}

pub const FM_ALGORITHMS: [FmAlgorithm; 8] = [
    FmAlgorithm {
        name: "4>3>2>1",
        mods: [0b0010, 0b0100, 0b1000, 0],
        carriers: 0b0001,
    },
    FmAlgorithm {
        name: "(3+4)>2>1",
        mods: [0b0010, 0b1100, 0, 0],
        carriers: 0b0001,
    },
    FmAlgorithm {
        name: "(2 + 4>3)>1",
        mods: [0b0110, 0, 0b1000, 0],
        carriers: 0b0001,
    },
    FmAlgorithm {
        name: "(2+3+4)>1",
        mods: [0b1110, 0, 0, 0],
        carriers: 0b0001,
    },
    FmAlgorithm {
        name: "2>1, 4>3",
        mods: [0b0010, 0, 0b1000, 0],
        carriers: 0b0101,
    },
    FmAlgorithm {
        name: "4>(1, 2, 3)",
        mods: [0b1000, 0b1000, 0b1000, 0],
        carriers: 0b0111,
    },
    FmAlgorithm {
        name: "4>3, 2, 1",
        mods: [0, 0, 0b1000, 0],
        carriers: 0b0111,
    },
    FmAlgorithm {
        name: "1, 2, 3, 4",
        mods: [0, 0, 0, 0],
        carriers: 0b1111,
    },
];

/// Karplus-Strong plucked string.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluckParams {
    /// Seconds until the string has faded by 60 dB.
    pub decay: f32,
    /// Brightness of the pick, 0..=1.
    pub brightness: f32,
    /// High frequency loss in the string, 0..=1.
    pub damping: f32,
    /// Decay in seconds after note off.
    pub release: f32,
    pub gain: f32,
}

impl Default for PluckParams {
    fn default() -> Self {
        Self {
            decay: 3.0,
            brightness: 0.7,
            damping: 0.35,
            release: 0.3,
            gain: 0.8,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KickParams {
    /// Start pitch in Hz.
    pub pitch_start: f32,
    /// End pitch in Hz.
    pub pitch_end: f32,
    /// Pitch sweep time in seconds.
    pub sweep: f32,
    /// Amplitude decay in seconds.
    pub decay: f32,
    pub click: f32,
    pub drive: f32,
    pub gain: f32,
}

impl Default for KickParams {
    fn default() -> Self {
        Self {
            pitch_start: 230.0,
            pitch_end: 48.0,
            sweep: 0.045,
            decay: 0.45,
            click: 0.35,
            drive: 0.25,
            gain: 0.9,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnareParams {
    /// Body pitch in Hz.
    pub tone: f32,
    pub tone_decay: f32,
    pub noise_decay: f32,
    /// Noise filter cutoff in Hz.
    pub noise_color: f32,
    /// Noise level against the body, 0..=1.
    pub snappy: f32,
    pub gain: f32,
}

impl Default for SnareParams {
    fn default() -> Self {
        Self {
            tone: 190.0,
            tone_decay: 0.1,
            noise_decay: 0.2,
            noise_color: 1800.0,
            snappy: 0.65,
            gain: 0.8,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HatParams {
    pub decay: f32,
    /// High pass cutoff in Hz.
    pub tone: f32,
    /// Metallic oscillators against noise, 0..=1.
    pub metal: f32,
    pub gain: f32,
}

impl Default for HatParams {
    fn default() -> Self {
        Self {
            decay: 0.07,
            tone: 7500.0,
            metal: 0.55,
            gain: 0.6,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClapParams {
    /// Tail decay in seconds.
    pub decay: f32,
    /// Band pass center in Hz.
    pub tone: f32,
    /// Time between the hand claps in seconds.
    pub spread: f32,
    pub gain: f32,
}

impl Default for ClapParams {
    fn default() -> Self {
        Self {
            decay: 0.22,
            tone: 1300.0,
            spread: 0.011,
            gain: 0.8,
        }
    }
}

/// An audio file shared between the GUI and the audio thread. Compared by identity.
#[derive(Clone, Debug)]
pub struct SampleRef(pub Arc<SampleData>);

impl PartialEq for SampleRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SamplerParams {
    pub path: Option<PathBuf>,
    #[serde(skip)]
    pub sample: Option<SampleRef>,
    /// The key that plays the sample at its original pitch.
    pub root_key: u8,
    /// Fine tuning in cents.
    pub fine: f32,
    pub env: Adsr,
    /// Plays to the end, ignoring note length.
    pub one_shot: bool,
    pub reverse: bool,
    /// Start offset 0..=1 of the sample length.
    pub start: f32,
    pub gain: f32,
}

impl Default for SamplerParams {
    fn default() -> Self {
        Self {
            path: None,
            sample: None,
            root_key: DEFAULT_KEY,
            fine: 0.0,
            env: Adsr::new(0.001, 0.5, 1.0, 0.08),
            one_shot: true,
            reverse: false,
            start: 0.0,
            gain: 0.9,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstrumentKind {
    Synth,
    Raw,
    Fm,
    Pluck,
    Kick,
    Snare,
    HiHat,
    Clap,
    Sampler,
}

impl InstrumentKind {
    pub const ALL: [InstrumentKind; 9] = [
        InstrumentKind::Synth,
        InstrumentKind::Raw,
        InstrumentKind::Fm,
        InstrumentKind::Pluck,
        InstrumentKind::Kick,
        InstrumentKind::Snare,
        InstrumentKind::HiHat,
        InstrumentKind::Clap,
        InstrumentKind::Sampler,
    ];

    pub fn name(self) -> &'static str {
        match self {
            InstrumentKind::Synth => "Synth",
            InstrumentKind::Raw => "Raw",
            InstrumentKind::Fm => "FM Synth",
            InstrumentKind::Pluck => "Pluck",
            InstrumentKind::Kick => "Kick",
            InstrumentKind::Snare => "Snare",
            InstrumentKind::HiHat => "Hi-Hat",
            InstrumentKind::Clap => "Clap",
            InstrumentKind::Sampler => "Sampler",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            InstrumentKind::Synth => "3 oscillators, unison, filter, envelopes, LFO",
            InstrumentKind::Raw => "Dual wavetable synth with unison, FM, noise and effects",
            InstrumentKind::Fm => "4 operator FM with 8 algorithms",
            InstrumentKind::Pluck => "Karplus-Strong plucked string",
            InstrumentKind::Kick => "Synthesized bass drum",
            InstrumentKind::Snare => "Synthesized snare drum",
            InstrumentKind::HiHat => "Metallic hi-hat",
            InstrumentKind::Clap => "Hand clap",
            InstrumentKind::Sampler => "Plays a WAV file",
        }
    }

    pub fn default_instrument(self) -> Instrument {
        match self {
            InstrumentKind::Synth => Instrument::Synth(SynthParams::default()),
            InstrumentKind::Raw => Instrument::Raw(RawParams::default()),
            InstrumentKind::Fm => Instrument::Fm(FmParams::default()),
            InstrumentKind::Pluck => Instrument::Pluck(PluckParams::default()),
            InstrumentKind::Kick => Instrument::Kick(KickParams::default()),
            InstrumentKind::Snare => Instrument::Snare(SnareParams::default()),
            InstrumentKind::HiHat => Instrument::HiHat(HatParams::default()),
            InstrumentKind::Clap => Instrument::Clap(ClapParams::default()),
            InstrumentKind::Sampler => Instrument::Sampler(SamplerParams::default()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Instrument {
    Synth(SynthParams),
    Raw(RawParams),
    Fm(FmParams),
    Pluck(PluckParams),
    Kick(KickParams),
    Snare(SnareParams),
    HiHat(HatParams),
    Clap(ClapParams),
    Sampler(SamplerParams),
}

impl Instrument {
    pub fn kind(&self) -> InstrumentKind {
        match self {
            Instrument::Synth(_) => InstrumentKind::Synth,
            Instrument::Raw(_) => InstrumentKind::Raw,
            Instrument::Fm(_) => InstrumentKind::Fm,
            Instrument::Pluck(_) => InstrumentKind::Pluck,
            Instrument::Kick(_) => InstrumentKind::Kick,
            Instrument::Snare(_) => InstrumentKind::Snare,
            Instrument::HiHat(_) => InstrumentKind::HiHat,
            Instrument::Clap(_) => InstrumentKind::Clap,
            Instrument::Sampler(_) => InstrumentKind::Sampler,
        }
    }

    /// Drums play one note at a time per channel; a new hit cuts the previous one.
    pub fn is_drum(&self) -> bool {
        matches!(
            self,
            Instrument::Kick(_) | Instrument::Snare(_) | Instrument::HiHat(_) | Instrument::Clap(_)
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub id: Id,
    pub name: String,
    pub color: [u8; 3],
    pub instrument: Instrument,
    /// Linear gain 0..=1.
    pub volume: f32,
    /// -1 (left) ..= 1 (right)
    pub pan: f32,
    pub muted: bool,
    /// Mixer track this channel plays into (0 = master).
    pub mixer_track: usize,
}

// ---------------------------------------------------------------------------------------------
// Playlist

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub pattern: Id,
    pub track: usize,
    /// Start in ticks from the start of the song.
    pub start: u32,
    /// Length in ticks. A clip longer than its pattern repeats the pattern.
    pub len: u32,
}

impl Clip {
    pub fn end(&self) -> u32 {
        self.start + self.len
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaylistTrack {
    pub name: String,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Playlist {
    pub tracks: Vec<PlaylistTrack>,
    pub clips: Vec<Clip>,
}

// ---------------------------------------------------------------------------------------------
// Mixer

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DriveFx {
    pub enabled: bool,
    pub drive_db: f32,
    pub mix: f32,
    pub output_db: f32,
}

impl Default for DriveFx {
    fn default() -> Self {
        Self {
            enabled: false,
            drive_db: 12.0,
            mix: 1.0,
            output_db: -6.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqFx {
    pub enabled: bool,
    pub low_db: f32,
    pub mid_db: f32,
    pub mid_freq: f32,
    pub high_db: f32,
}

impl Default for EqFx {
    fn default() -> Self {
        Self {
            enabled: false,
            low_db: 0.0,
            mid_db: 0.0,
            mid_freq: 1000.0,
            high_db: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilterFx {
    pub enabled: bool,
    pub mode: FilterMode,
    pub cutoff: f32,
    pub resonance: f32,
}

impl Default for FilterFx {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: FilterMode::LowPass12,
            cutoff: 2000.0,
            resonance: 0.2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompFx {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub makeup_db: f32,
}

impl Default for CompFx {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold_db: -18.0,
            ratio: 4.0,
            attack_ms: 5.0,
            release_ms: 120.0,
            makeup_db: 4.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChorusFx {
    pub enabled: bool,
    pub rate: f32,
    pub depth: f32,
    pub mix: f32,
}

impl Default for ChorusFx {
    fn default() -> Self {
        Self {
            enabled: false,
            rate: 0.8,
            depth: 0.5,
            mix: 0.5,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DelayFx {
    pub enabled: bool,
    /// Delay time in beats (synced to the tempo).
    pub beats: f32,
    pub feedback: f32,
    pub mix: f32,
    pub ping_pong: bool,
    /// Lowpass in the feedback path, 0..=1.
    pub damping: f32,
}

impl Default for DelayFx {
    fn default() -> Self {
        Self {
            enabled: false,
            beats: 0.75,
            feedback: 0.4,
            mix: 0.3,
            ping_pong: true,
            damping: 0.3,
        }
    }
}

pub const DELAY_TIMES: [(f32, &str); 7] = [
    (0.25, "1/16"),
    (0.5, "1/8"),
    (0.75, "1/8 dotted"),
    (1.0, "1/4"),
    (1.5, "1/4 dotted"),
    (2.0, "1/2"),
    (1.0 / 3.0, "1/8 triplet"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReverbFx {
    pub enabled: bool,
    pub size: f32,
    pub damping: f32,
    pub width: f32,
    pub mix: f32,
}

impl Default for ReverbFx {
    fn default() -> Self {
        Self {
            enabled: false,
            size: 0.7,
            damping: 0.5,
            width: 1.0,
            mix: 0.25,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LimiterFx {
    pub enabled: bool,
    pub gain_db: f32,
    pub ceiling_db: f32,
    pub release_ms: f32,
}

impl Default for LimiterFx {
    fn default() -> Self {
        Self {
            enabled: false,
            gain_db: 0.0,
            ceiling_db: -0.3,
            release_ms: 80.0,
        }
    }
}

/// The effects of a mixer track, processed in this fixed order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FxChain {
    pub drive: DriveFx,
    pub eq: EqFx,
    pub filter: FilterFx,
    pub comp: CompFx,
    pub chorus: ChorusFx,
    pub delay: DelayFx,
    pub reverb: ReverbFx,
    pub limiter: LimiterFx,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerTrack {
    pub name: String,
    /// Fader position 0..=1, see [`fader_gain`].
    pub volume: f32,
    pub pan: f32,
    pub muted: bool,
    pub solo: bool,
    pub fx: FxChain,
}

impl Default for MixerTrack {
    fn default() -> Self {
        Self {
            name: String::new(),
            volume: FADER_UNITY,
            pan: 0.0,
            muted: false,
            solo: false,
            fx: FxChain::default(),
        }
    }
}

/// Fader position that gives unity gain.
pub const FADER_UNITY: f32 = 0.8;

/// Maps a fader position to a linear gain: 0.8 is 0 dB and 1.0 is about +5.8 dB.
pub fn fader_gain(pos: f32) -> f32 {
    let p = pos.clamp(0.0, 1.0);
    p * p * p / (FADER_UNITY * FADER_UNITY * FADER_UNITY)
}

pub fn gain_to_db(gain: f32) -> f32 {
    if gain <= 1e-6 {
        -120.0
    } else {
        20.0 * gain.log10()
    }
}

// ---------------------------------------------------------------------------------------------
// Project

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub name: String,
    pub bpm: f32,
    /// Delays every other 16th note, 0..=1.
    pub swing: f32,
    pub channels: Vec<Channel>,
    pub patterns: Vec<Pattern>,
    pub playlist: Playlist,
    pub mixer: Vec<MixerTrack>,
    pub next_id: Id,
}

impl Default for Project {
    fn default() -> Self {
        let mut p = Project {
            name: "Untitled".into(),
            bpm: 130.0,
            swing: 0.0,
            channels: Vec::new(),
            patterns: Vec::new(),
            playlist: Playlist::default(),
            mixer: Vec::new(),
            next_id: 1,
        };
        p.sanitize();
        p
    }
}

impl Project {
    /// An empty project with a basic drum kit, like FL Studio's empty template.
    pub fn empty() -> Self {
        let mut p = Project::default();
        for (i, kind) in [
            InstrumentKind::Kick,
            InstrumentKind::Clap,
            InstrumentKind::HiHat,
            InstrumentKind::Snare,
        ]
        .into_iter()
        .enumerate()
        {
            let id = p.add_channel(kind.default_instrument(), kind.name());
            p.channel_mut(id).unwrap().mixer_track = i + 1;
            p.mixer[i + 1].name = kind.name().into();
        }
        p
    }

    pub fn alloc_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Makes sure the invariants the rest of the program relies on hold
    /// (after loading a file, for example).
    pub fn sanitize(&mut self) {
        self.bpm = if self.bpm.is_finite() {
            self.bpm.clamp(40.0, 300.0)
        } else {
            130.0
        };
        self.swing = self.swing.clamp(0.0, 1.0);
        self.mixer.resize_with(MIXER_TRACKS, MixerTrack::default);
        for (i, t) in self.mixer.iter_mut().enumerate() {
            if t.name.is_empty() {
                t.name = if i == 0 {
                    "Master".into()
                } else {
                    format!("Insert {i}")
                };
            }
        }
        if self.patterns.is_empty() {
            let id = self.alloc_id();
            self.patterns.push(Pattern {
                recording: None,
                take: None,
                id,
                name: "Pattern 1".into(),
                color: PALETTE[0],
                bars: 1,
                notes: BTreeMap::new(),
            });
        }
        while self.playlist.tracks.len() < MIN_PLAYLIST_TRACKS {
            let n = self.playlist.tracks.len() + 1;
            self.playlist.tracks.push(PlaylistTrack {
                name: format!("Track {n}"),
                muted: false,
            });
        }
        let max_id = self
            .channels
            .iter()
            .map(|c| c.id)
            .chain(self.patterns.iter().map(|p| p.id))
            .max()
            .unwrap_or(0);
        self.next_id = self.next_id.max(max_id + 1);
        for c in &mut self.channels {
            if let Instrument::Raw(p) = &mut c.instrument {
                for o in [&mut p.a, &mut p.b] {
                    o.voices = o.voices.clamp(1, 16);
                    o.semi = o.semi.clamp(-36, 36);
                    o.fine = o.fine.clamp(-100.0, 100.0);
                    o.bend = o.bend.clamp(-0.98, 0.98);
                    for v in [&mut o.width, &mut o.level, &mut o.morph, &mut o.detune] {
                        *v = v.clamp(0.0, 1.0);
                    }
                }
                for v in p
                    .curve
                    .iter_mut()
                    .chain([&mut p.scan, &mut p.fm_depth, &mut p.sweep])
                {
                    *v = v.clamp(-1.0, 1.0);
                }
                for v in [
                    &mut p.noise,
                    &mut p.sub,
                    &mut p.fm,
                    &mut p.punch,
                    &mut p.gain,
                    &mut p.drive,
                    &mut p.pump,
                    &mut p.color,
                    &mut p.compression,
                ] {
                    *v = v.clamp(0.0, 1.0);
                }
                p.feedback = p.feedback.clamp(0.0, 0.8);
                p.env_depth = p.env_depth.clamp(-6.0, 6.0);
                p.cutoff = p.cutoff.clamp(40.0, 20000.0);
            }
            c.mixer_track = c.mixer_track.min(MIXER_TRACKS - 1);
        }
        let pattern_ids: Vec<Id> = self.patterns.iter().map(|p| p.id).collect();
        let tracks = self.playlist.tracks.len();
        self.playlist
            .clips
            .retain(|c| pattern_ids.contains(&c.pattern) && c.track < tracks && c.len > 0);
        for p in &mut self.patterns {
            p.bars = p.bars.clamp(1, 64);
            for notes in p.notes.values_mut() {
                for n in notes.iter_mut() {
                    n.len = n.len.max(1);
                    n.key = n.key.min(127);
                    n.vel = n.vel.clamp(0.0, 1.0);
                }
            }
        }
    }

    pub fn channel(&self, id: Id) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn channel_mut(&mut self, id: Id) -> Option<&mut Channel> {
        self.channels.iter_mut().find(|c| c.id == id)
    }

    pub fn channel_index(&self, id: Id) -> Option<usize> {
        self.channels.iter().position(|c| c.id == id)
    }

    pub fn pattern(&self, id: Id) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.id == id)
    }

    pub fn pattern_mut(&mut self, id: Id) -> Option<&mut Pattern> {
        self.patterns.iter_mut().find(|p| p.id == id)
    }

    pub fn add_channel(&mut self, instrument: Instrument, name: &str) -> Id {
        let id = self.alloc_id();
        let color = PALETTE[self.channels.len() % PALETTE.len()];
        self.channels.push(Channel {
            id,
            name: name.into(),
            color,
            instrument,
            volume: DEFAULT_VELOCITY,
            pan: 0.0,
            muted: false,
            mixer_track: 0,
        });
        id
    }

    pub fn remove_channel(&mut self, id: Id) {
        self.channels.retain(|c| c.id != id);
        for p in &mut self.patterns {
            p.notes.remove(&id);
        }
    }

    pub fn duplicate_channel(&mut self, id: Id) -> Option<Id> {
        let index = self.channel_index(id)?;
        let mut copy = self.channels[index].clone();
        copy.id = self.alloc_id();
        copy.name = format!("{} 2", copy.name);
        let new_id = copy.id;
        self.channels.insert(index + 1, copy);
        Some(new_id)
    }

    pub fn add_pattern(&mut self) -> Id {
        let id = self.alloc_id();
        let n = self.patterns.len() + 1;
        self.patterns.push(Pattern {
            recording: None,
            take: None,
            id,
            name: format!("Pattern {n}"),
            color: PALETTE[(n - 1) % PALETTE.len()],
            bars: 1,
            notes: BTreeMap::new(),
        });
        id
    }

    pub fn duplicate_pattern(&mut self, id: Id) -> Option<Id> {
        let index = self.patterns.iter().position(|p| p.id == id)?;
        let mut copy = self.patterns[index].clone();
        copy.id = self.alloc_id();
        copy.name = format!("{} copy", copy.name);
        let new_id = copy.id;
        self.patterns.insert(index + 1, copy);
        Some(new_id)
    }

    /// Removes a pattern and its clips. The last pattern is never removed.
    pub fn remove_pattern(&mut self, id: Id) {
        if self.patterns.len() <= 1 {
            return;
        }
        self.patterns.retain(|p| p.id != id);
        self.playlist.clips.retain(|c| c.pattern != id);
    }

    /// End of the last clip, rounded up to a whole bar.
    pub fn song_len(&self) -> u32 {
        let end = self
            .playlist
            .clips
            .iter()
            .map(|c| c.end())
            .max()
            .unwrap_or(0);
        end.div_ceil(BAR) * BAR
    }

    pub fn seconds_per_tick(&self) -> f64 {
        60.0 / (self.bpm as f64 * PPQ as f64)
    }

    pub fn add_recording(&mut self, path: PathBuf, start: u32) -> Result<Id, String> {
        let sample = SampleData::load_wav(&path)?;
        let len = (sample.duration_secs() as f64 / self.seconds_per_tick()).ceil() as u32;
        let track = (0..self.playlist.tracks.len())
            .find(|&i| {
                !self.playlist.tracks[i].muted && !self.playlist.clips.iter().any(|c| c.track == i)
            })
            .unwrap_or(self.playlist.tracks.len());
        if track == self.playlist.tracks.len() {
            self.playlist.tracks.push(PlaylistTrack {
                name: format!("Track {}", track + 1),
                muted: false,
            });
        }
        let id = self.add_pattern();
        let p = self.patterns.last_mut().unwrap();
        p.name = format!("Take {id}");
        p.fit(len);
        p.recording = Some(path);
        p.take = Some(SampleRef(sample));
        self.playlist.clips.push(Clip {
            pattern: id,
            track,
            start,
            len,
        });
        Ok(id)
    }

    /// Loads the audio files of sampler channels. Returns the errors.
    pub fn load_samples(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        for p in &mut self.patterns {
            if let Some(path) = &p.recording {
                match SampleData::load_wav(path) {
                    Ok(data) => p.take = Some(SampleRef(data)),
                    Err(e) => errors.push(e),
                }
            }
        }
        for c in &mut self.channels {
            let (path, sample) = match &mut c.instrument {
                Instrument::Sampler(s) => (&s.path, &mut s.sample),
                Instrument::Raw(s) => (&s.path, &mut s.sample),
                _ => continue,
            };
            if let Some(path) = path
                && sample.is_none()
            {
                match SampleData::load_wav(path) {
                    Ok(data) => *sample = Some(SampleRef(data)),
                    Err(e) => errors.push(e),
                }
            }
        }
        errors
    }

    /// Saves as pretty-printed JSON. The file is replaced in one step, so a crash or a sync
    /// tool never sees half a song.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        pppsllc_common::files::save_json(path, self).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn load(path: &Path) -> Result<(Project, Vec<String>), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut project: Project =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        project.sanitize();
        let errors = project.load_samples();
        Ok((project, errors))
    }

    /// The demo song that opens on first start.
    pub fn demo() -> Self {
        let mut p = Project {
            name: "Demo".into(),
            bpm: 124.0,
            swing: 0.12,
            ..Default::default()
        };

        let add = |p: &mut Project, name: &str, inst: Instrument, track: usize, vol: f32| {
            let id = p.add_channel(inst, name);
            let c = p.channel_mut(id).unwrap();
            c.mixer_track = track;
            c.volume = vol;
            p.mixer[track].name = name.into();
            id
        };
        let kick = add(
            &mut p,
            "Kick",
            Instrument::Kick(KickParams::default()),
            1,
            0.85,
        );
        let clap = add(
            &mut p,
            "Clap",
            Instrument::Clap(ClapParams::default()),
            2,
            0.62,
        );
        let hat = add(
            &mut p,
            "Hat",
            Instrument::HiHat(HatParams::default()),
            3,
            0.5,
        );
        let snare = add(
            &mut p,
            "Snare",
            Instrument::Snare(SnareParams::default()),
            4,
            0.45,
        );
        let bass = add(&mut p, "Bass", presets::synth_preset("Bass"), 5, 0.62);
        let chords = add(&mut p, "Chords", presets::synth_preset("Pad"), 6, 0.42);
        let arp = add(
            &mut p,
            "Arp",
            Instrument::Pluck(PluckParams::default()),
            7,
            0.5,
        );
        let keys = add(&mut p, "Keys", presets::fm_preset("E.Piano"), 8, 0.5);

        // Effects.
        p.mixer[2].fx.reverb = ReverbFx {
            enabled: true,
            size: 0.5,
            mix: 0.18,
            ..Default::default()
        };
        p.mixer[6].fx.reverb = ReverbFx {
            enabled: true,
            size: 0.85,
            mix: 0.35,
            ..Default::default()
        };
        p.mixer[6].fx.chorus = ChorusFx {
            enabled: true,
            ..Default::default()
        };
        p.mixer[7].fx.delay = DelayFx {
            enabled: true,
            beats: 0.75,
            feedback: 0.45,
            mix: 0.3,
            ..Default::default()
        };
        p.mixer[7].fx.reverb = ReverbFx {
            enabled: true,
            size: 0.7,
            mix: 0.2,
            ..Default::default()
        };
        p.mixer[8].fx.chorus = ChorusFx {
            enabled: true,
            rate: 0.5,
            depth: 0.4,
            mix: 0.4,
        };
        p.mixer[8].fx.reverb = ReverbFx {
            enabled: true,
            size: 0.6,
            mix: 0.2,
            ..Default::default()
        };
        p.mixer[5].fx.comp = CompFx {
            enabled: true,
            ..Default::default()
        };
        p.mixer[0].fx.limiter = LimiterFx {
            enabled: true,
            ..Default::default()
        };

        let n = |start: u32, len: u32, key: u8, vel: f32| Note {
            start,
            len,
            key,
            vel,
        };

        // Pattern 1: the beat.
        let beat = p.patterns[0].id;
        {
            let pat = p.pattern_mut(beat).unwrap();
            pat.name = "Beat".into();
            pat.color = PALETTE[0];
            pat.notes
                .insert(kick, (0..4).map(|b| n(b * PPQ, STEP, 60, 0.9)).collect());
            pat.notes
                .insert(clap, vec![n(PPQ, STEP, 60, 0.8), n(3 * PPQ, STEP, 60, 0.8)]);
            pat.notes.insert(
                hat,
                (0..16)
                    .map(|s| n(s * STEP, STEP, 60, if s % 4 == 2 { 0.85 } else { 0.4 }))
                    .collect(),
            );
            pat.notes.insert(
                snare,
                vec![n(14 * STEP, STEP, 60, 0.35), n(15 * STEP, STEP, 60, 0.5)],
            );
        }

        // Chords: Am F C G, one bar each.
        let chord_keys: [[u8; 3]; 4] = [[57, 60, 64], [53, 57, 60], [55, 60, 64], [55, 59, 62]];
        let roots: [u8; 4] = [45, 41, 48, 43];

        let chords_pat = p.add_pattern();
        {
            let pat = p.pattern_mut(chords_pat).unwrap();
            pat.name = "Chords".into();
            pat.color = PALETTE[4];
            pat.bars = 4;
            let mut v = Vec::new();
            for (bar, chord) in chord_keys.iter().enumerate() {
                for &k in chord {
                    v.push(n(bar as u32 * BAR, BAR - STEP, k, 0.7));
                }
            }
            pat.notes.insert(chords, v);
        }

        let bass_pat = p.add_pattern();
        {
            let pat = p.pattern_mut(bass_pat).unwrap();
            pat.name = "Bass".into();
            pat.color = PALETTE[2];
            pat.bars = 4;
            let mut v = Vec::new();
            for (bar, &root) in roots.iter().enumerate() {
                let b = bar as u32 * BAR;
                for beat in 0..4 {
                    let key = if beat == 3 { root + 12 } else { root };
                    v.push(n(b + beat * PPQ + 2 * STEP, 2 * STEP - 4, key, 0.8));
                }
            }
            pat.notes.insert(bass, v);
        }

        let arp_pat = p.add_pattern();
        {
            let pat = p.pattern_mut(arp_pat).unwrap();
            pat.name = "Arp".into();
            pat.color = PALETTE[1];
            pat.bars = 4;
            let mut v = Vec::new();
            for (bar, chord) in chord_keys.iter().enumerate() {
                let tones = [chord[0] + 12, chord[1] + 12, chord[2] + 12, chord[0] + 24];
                let order = [0, 1, 2, 3, 2, 1, 2, 1];
                for (i, &t) in order.iter().enumerate() {
                    let vel = if i % 2 == 0 { 0.8 } else { 0.55 };
                    v.push(n(
                        bar as u32 * BAR + i as u32 * 2 * STEP,
                        2 * STEP,
                        tones[t],
                        vel,
                    ));
                }
            }
            pat.notes.insert(arp, v);
        }

        let keys_pat = p.add_pattern();
        {
            let pat = p.pattern_mut(keys_pat).unwrap();
            pat.name = "Keys".into();
            pat.color = PALETTE[5];
            pat.bars = 4;
            let mut v = Vec::new();
            // Off-beat stabs.
            for (bar, chord) in chord_keys.iter().enumerate() {
                for hit in [3u32, 6, 11] {
                    for &k in chord {
                        v.push(n(bar as u32 * BAR + hit * STEP, 2 * STEP, k + 12, 0.6));
                    }
                }
            }
            pat.notes.insert(keys, v);
        }

        let names = ["Drums", "Bass", "Chords", "Arp", "Keys"];
        for (i, name) in names.iter().enumerate() {
            p.playlist.tracks[i].name = (*name).into();
        }
        let clip = |pattern: Id, track: usize, bar: u32, bars: u32| Clip {
            pattern,
            track,
            start: bar * BAR,
            len: bars * BAR,
        };
        p.playlist.clips = vec![
            clip(chords_pat, 2, 0, 4),
            clip(chords_pat, 2, 4, 4),
            clip(beat, 0, 4, 12),
            clip(chords_pat, 2, 8, 4),
            clip(chords_pat, 2, 12, 4),
            clip(bass_pat, 1, 8, 4),
            clip(bass_pat, 1, 12, 4),
            clip(arp_pat, 3, 8, 4),
            clip(arp_pat, 3, 12, 4),
            clip(keys_pat, 4, 4, 4),
            clip(keys_pat, 4, 12, 4),
        ];
        p.sanitize();
        p
    }
}

/// Note name in FL Studio style (60 = C5).
pub fn note_name(key: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", NAMES[key as usize % 12], key / 12)
}

pub fn is_black_key(key: u8) -> bool {
    matches!(key % 12, 1 | 3 | 6 | 8 | 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let p = Project::demo();
        let json = serde_json::to_string(&p).unwrap();
        let mut back: Project = serde_json::from_str(&json).unwrap();
        back.sanitize();
        assert_eq!(p, back);
    }

    #[test]
    fn raw_presets_roundtrip_and_older_settings_load() {
        for (_, params) in presets::raw_presets() {
            let inst = Instrument::Raw(params);
            let json = serde_json::to_string(&inst).unwrap();
            assert_eq!(serde_json::from_str::<Instrument>(&json).unwrap(), inst);
        }
        let Instrument::Raw(p) =
            serde_json::from_str(r#"{"type":"Raw","morph":0.9,"detune":0.21}"#).unwrap()
        else {
            panic!()
        };
        assert_eq!((p.a.morph, p.a.detune), (0.9, 0.21));
        assert_eq!(p.b, RawParams::default().b);
    }

    #[test]
    fn fader_unity() {
        assert!((fader_gain(FADER_UNITY) - 1.0).abs() < 1e-6);
        assert!(gain_to_db(fader_gain(1.0)) > 5.0);
    }

    #[test]
    fn note_names() {
        assert_eq!(note_name(60), "C5");
        assert_eq!(note_name(69), "A5");
    }
}
