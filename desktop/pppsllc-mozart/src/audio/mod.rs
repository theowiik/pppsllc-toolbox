//! Audio output. The engine runs inside the cpal callback; the GUI talks to it through
//! a bounded channel and reads its state from [`Shared`].

pub mod dsp;
pub mod effects;
pub mod engine;
pub mod instruments;
pub mod raw;
pub mod recording;
pub mod render;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, StreamConfig, SupportedBufferSize};

pub use engine::{Command, Engine, Garbage, PlayMode, Shared};

use crate::project::{Id, Instrument, Project};

fn raw_ids(project: &Project) -> Vec<Id> {
    project
        .channels
        .iter()
        .filter(|ch| matches!(ch.instrument, Instrument::Raw(_)))
        .map(|ch| ch.id)
        .collect()
}

/// Frames per callback we ask the device for (about 10 ms at 48 kHz).
const PREFERRED_BUFFER: u32 = 512;

pub struct AudioHandle {
    raw_ids: Vec<Id>,
    tx: Option<SyncSender<Command>>,
    garbage: Option<Receiver<Garbage>>,
    pub shared: Arc<Shared>,
    _stream: Option<cpal::Stream>,
    pub status: String,
    pub sample_rate: u32,
}

impl AudioHandle {
    /// Starts audio output with the default device. Never fails: without a device the
    /// GUI still works, it just makes no sound.
    pub fn start(project: &Project) -> Self {
        let shared = Arc::new(Shared::new());
        match open(project, shared.clone()) {
            Ok(opened) => AudioHandle {
                raw_ids: raw_ids(project),
                tx: Some(opened.tx),
                garbage: Some(opened.garbage),
                shared,
                _stream: Some(opened.stream),
                status: opened.status,
                sample_rate: opened.sample_rate,
            },
            Err(e) => {
                eprintln!("audio: {e}");
                AudioHandle {
                    raw_ids: Vec::new(),
                    tx: None,
                    garbage: None,
                    shared,
                    _stream: None,
                    status: format!("No audio output: {e}"),
                    sample_rate: 48_000,
                }
            }
        }
    }

    pub fn send_project(&mut self, project: &Project) -> bool {
        let buses = raw::Buses::prepare(project, self.sample_rate as f32, &self.raw_ids);
        if !self.send(Command::Project(Box::new(project.clone()), buses)) {
            return false;
        }
        self.raw_ids = raw_ids(project);
        true
    }

    pub fn is_running(&self) -> bool {
        self.tx.is_some()
    }

    /// Returns false if the audio thread is not running or is not keeping up.
    pub fn send(&self, cmd: Command) -> bool {
        match &self.tx {
            Some(tx) => tx.try_send(cmd).is_ok(),
            None => false,
        }
    }

    /// Frees what the audio thread sent back.
    pub fn collect_garbage(&self) {
        if let Some(rx) = &self.garbage {
            while rx.try_recv().is_ok() {}
        }
    }
}

struct Opened {
    stream: cpal::Stream,
    tx: SyncSender<Command>,
    garbage: Receiver<Garbage>,
    status: String,
    sample_rate: u32,
}

fn open(project: &Project, shared: Arc<Shared>) -> Result<Opened, String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or("no output device found")?;
    let name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "default device".into());
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let format = supported.sample_format();
    let mut config = supported.config();
    let sample_rate = config.sample_rate;

    // Ask for a small buffer for low latency; fall back to the default if refused.
    let mut attempts = Vec::new();
    if let SupportedBufferSize::Range { min, max } = supported.buffer_size() {
        attempts.push(BufferSize::Fixed(PREFERRED_BUFFER.clamp(*min, *max)));
    }
    attempts.push(BufferSize::Default);

    let mut last_error = String::new();
    for buffer_size in attempts {
        config.buffer_size = buffer_size;
        let (tx, rx) = sync_channel(1024);
        let (garbage_tx, garbage_rx) = sync_channel(1024);
        let engine = Engine::new(
            sample_rate as f32,
            project.clone(),
            shared.clone(),
            Some(rx),
            Some(garbage_tx),
        );
        match build(&device, config, format, engine) {
            Ok(stream) => {
                stream.play().map_err(|e| e.to_string())?;
                let buffer = match buffer_size {
                    BufferSize::Fixed(n) => format!("{n} frames"),
                    BufferSize::Default => "default buffer".into(),
                };
                let status = format!("{name} · {sample_rate} Hz · {buffer}");
                eprintln!(
                    "audio: {status} · {format:?} · {} channels",
                    config.channels
                );
                return Ok(Opened {
                    stream,
                    tx,
                    garbage: garbage_rx,
                    status,
                    sample_rate,
                });
            }
            Err(e) => last_error = e,
        }
    }
    Err(last_error)
}

fn build(
    device: &cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
    engine: Engine,
) -> Result<cpal::Stream, String> {
    match format {
        SampleFormat::F32 => build_typed::<f32>(device, config, engine),
        SampleFormat::F64 => build_typed::<f64>(device, config, engine),
        SampleFormat::I16 => build_typed::<i16>(device, config, engine),
        SampleFormat::I32 => build_typed::<i32>(device, config, engine),
        SampleFormat::I8 => build_typed::<i8>(device, config, engine),
        SampleFormat::U16 => build_typed::<u16>(device, config, engine),
        SampleFormat::U8 => build_typed::<u8>(device, config, engine),
        other => Err(format!("unsupported sample format {other:?}")),
    }
}

fn build_typed<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut engine: Engine,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let mut scratch = vec![0.0f32; 8192 * channels.max(1)];
    device
        .build_output_stream::<T, _, _>(
            config,
            move |data: &mut [T], _| {
                dsp::flush_denormals_to_zero();
                if scratch.len() < data.len() {
                    scratch.resize(data.len(), 0.0);
                }
                let buf = &mut scratch[..data.len()];
                engine.process_interleaved(buf, channels);
                for (out, s) in data.iter_mut().zip(buf.iter()) {
                    *out = T::from_sample(*s);
                }
            },
            |err| eprintln!("audio stream error: {err}"),
            None,
        )
        .map_err(|e| e.to_string())
}
