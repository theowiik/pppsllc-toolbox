//! Audio files loaded into memory for the sampler.

use std::path::Path;
use std::sync::Arc;

/// A decoded audio file, stored as two channels of f32 (mono files use the same data twice).
#[derive(Debug)]
pub struct SampleData {
    pub name: String,
    pub sample_rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl SampleData {
    pub fn len(&self) -> usize {
        self.left.len()
    }

    pub fn duration_secs(&self) -> f32 {
        self.len() as f32 / self.sample_rate.max(1) as f32
    }

    /// Loads a WAV file (8/16/24/32 bit integer or 32 bit float, any channel count).
    pub fn load_wav(path: &Path) -> Result<Arc<SampleData>, String> {
        let mut reader =
            hound::WavReader::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let spec = reader.spec();
        let channels = spec.channels.max(1) as usize;
        let interleaved: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .samples::<f32>()
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?,
            hound::SampleFormat::Int => {
                let scale = 1.0 / (1u64 << (spec.bits_per_sample.clamp(1, 32) - 1)) as f32;
                reader
                    .samples::<i32>()
                    .map(|s| s.map(|v| v as f32 * scale))
                    .collect::<Result<_, _>>()
                    .map_err(|e| e.to_string())?
            }
        };
        let frames = interleaved.len() / channels;
        let mut left = Vec::with_capacity(frames);
        let mut right = Vec::with_capacity(frames);
        for frame in interleaved.chunks_exact(channels) {
            left.push(frame[0]);
            right.push(if channels > 1 { frame[1] } else { frame[0] });
        }
        if left.is_empty() {
            return Err(format!("{}: file has no audio", path.display()));
        }
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "sample".into());
        Ok(Arc::new(SampleData {
            name,
            sample_rate: spec.sample_rate,
            left,
            right,
        }))
    }
}

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}
