//! Stream the selected input to a WAV file without disk access in the callback.
use cpal::{
    FromSample, SampleFormat, SizedSample, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    thread::JoinHandle,
};

type Block = ([f32; 1024], usize);

pub struct Input {
    pub name: String,
    pub device: cpal::Device,
}

impl Input {
    pub fn channels(&self) -> Result<usize, String> {
        self.device
            .default_input_config()
            .map(|c| c.channels() as usize)
            .map_err(|e| e.to_string())
    }
}

pub fn inputs() -> Result<Vec<Input>, String> {
    let host = cpal::default_host();
    let default = host.default_input_device();
    let default_id = default.as_ref().and_then(|d| d.id().ok());
    let mut list = Vec::new();
    let devices = host.input_devices().map_err(|e| e.to_string())?;
    for device in default
        .into_iter()
        .chain(devices.filter(|d| default_id.is_none() || d.id().ok() != default_id))
    {
        let name = device
            .description()
            .map(|d| d.name().to_owned())
            .unwrap_or_else(|_| "Audio input".into());
        let index = list.len() + 1;
        list.push(Input {
            name: format!("{index}. {name}"),
            device,
        });
    }
    if list.is_empty() {
        return Err("No audio inputs found. Connect a device and reopen Rec.".into());
    }
    Ok(list)
}

pub struct Recording {
    stream: cpal::Stream,
    worker: JoinHandle<Result<(), String>>,
    failed: Arc<AtomicBool>,
    pub path: PathBuf,
    pub start: u32,
    pub started: std::time::Instant,
}

impl Recording {
    pub fn start(
        dir: PathBuf,
        start: u32,
        device: &cpal::Device,
        mono: Option<usize>,
    ) -> Result<Self, String> {
        let supported = device.default_input_config().map_err(|e| e.to_string())?;
        let config = supported.config();
        if mono.is_some_and(|i| i >= config.channels as usize) {
            return Err("The selected input channel is unavailable.".into());
        }
        let (tx, rx) = sync_channel::<Block>(256);
        let failed = Arc::new(AtomicBool::new(false));
        macro_rules! input {
            ($t:ty) => {
                build::<$t>(device, config.clone(), mono, tx, failed.clone())
            };
        }
        let stream = match supported.sample_format() {
            SampleFormat::F32 => input!(f32),
            SampleFormat::F64 => input!(f64),
            SampleFormat::I8 => input!(i8),
            SampleFormat::I16 => input!(i16),
            SampleFormat::I32 => input!(i32),
            SampleFormat::U16 => input!(u16),
            SampleFormat::U8 => input!(u8),
            f => return Err(format!("Unsupported audio input format {f:?}")),
        }?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let path = dir.join(format!("take-{stamp}.wav"));
        let file = std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
        let spec = hound::WavSpec {
            channels: if mono.is_some() {
                1
            } else {
                config.channels.min(2)
            },
            sample_rate: config.sample_rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::new(std::io::BufWriter::new(file), spec)
            .map_err(|e| e.to_string())?;
        let worker = std::thread::spawn(move || {
            for (block, len) in rx {
                for &s in &block[..len] {
                    writer.write_sample(s).map_err(|e| e.to_string())?;
                }
            }
            writer.finalize().map_err(|e| e.to_string())
        });
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            stream,
            worker,
            failed,
            path,
            start,
            started: std::time::Instant::now(),
        })
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub fn finish(self) -> Result<(), String> {
        drop(self.stream);
        self.worker
            .join()
            .map_err(|_| "Recording writer stopped")??;
        if self.failed.load(Ordering::Relaxed) {
            return Err("Audio input interrupted".into());
        }
        Ok(())
    }
}

fn build<T: SizedSample>(
    device: &cpal::Device,
    config: StreamConfig,
    mono: Option<usize>,
    tx: SyncSender<Block>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let err = failed.clone();
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _| {
                if !send_samples(data, channels, mono, &tx) {
                    failed.store(true, Ordering::Relaxed);
                }
            },
            move |_| err.store(true, Ordering::Relaxed),
            None,
        )
        .map_err(|e| e.to_string())
}

fn send_samples<T: SizedSample>(
    data: &[T],
    channels: usize,
    mono: Option<usize>,
    tx: &SyncSender<Block>,
) -> bool
where
    f32: FromSample<T>,
{
    let mut block = [0.; 1024];
    let mut len = 0;
    for frame in data.chunks_exact(channels) {
        let selected = match mono {
            Some(i) => &frame[i..=i],
            None => &frame[..channels.min(2)],
        };
        for &sample in selected {
            block[len] = f32::from_sample_(sample);
            len += 1;
        }
        if len == block.len() {
            if tx.try_send((block, len)).is_err() {
                return false;
            }
            len = 0;
        }
    }
    len == 0 || tx.try_send((block, len)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mono_input_uses_only_selected_channel() {
        let (tx, rx) = sync_channel(1);
        assert!(send_samples(&[1., 2., 3., 4., 5., 6.], 3, Some(2), &tx));
        let (block, len) = rx.recv().unwrap();
        assert_eq!(&block[..len], &[3., 6.]);
    }

    #[test]
    fn capture_keeps_first_stereo_pair_and_reports_overflow() {
        let (tx, rx) = sync_channel(2);
        let input = [16384i16, -16384, 100].repeat(513);
        assert!(send_samples(&input, 3, None, &tx));
        assert!(!send_samples(&input, 3, None, &tx));
        for expected in [1024, 2] {
            let (block, len) = rx.recv().unwrap();
            assert_eq!(len, expected);
            assert!(
                block[..len]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .all(|&pair| pair == [0.5, -0.5])
            );
        }
    }
}
