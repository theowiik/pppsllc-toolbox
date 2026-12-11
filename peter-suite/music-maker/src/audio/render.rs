//! Offline rendering of the song to a WAV file.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::engine::{Command, Engine, PlayMode, Shared};
use crate::project::{BAR, Project};

/// Renders the whole song (song mode) plus its release tail to a 16 bit stereo WAV file.
/// `progress` receives 0..=1 as f32 bits.
pub fn export_wav(
    project: Project,
    path: &Path,
    sample_rate: u32,
    progress: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let song_ticks = project.song_len().max(BAR) as f64;
    let song_frames = (song_ticks * project.seconds_per_tick() * sample_rate as f64) as usize;
    let max_tail = 4 * sample_rate as usize;

    super::dsp::flush_denormals_to_zero();
    let mut engine = Engine::new(
        sample_rate as f32,
        project,
        Arc::new(Shared::new()),
        None,
        None,
    );
    engine.looping = false;
    engine.apply(Command::SetMode(PlayMode::Song));
    engine.apply(Command::Seek(0.0));
    engine.apply(Command::Play);

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer =
        hound::WavWriter::create(path, spec).map_err(|e| format!("{}: {e}", path.display()))?;

    const BLOCK: usize = 1024;
    let mut buf = vec![0.0f32; BLOCK * 2];
    let mut done = 0usize;
    let mut quiet = 0usize;
    // TPDF dither for the conversion to 16 bit.
    let mut rng = super::dsp::Rng::new(77);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Export cancelled".into());
        }
        engine.process_interleaved(&mut buf, 2);
        let in_tail = done >= song_frames;
        let peak = buf.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        quiet = if peak < 1e-4 { quiet + BLOCK } else { 0 };
        for s in &buf {
            let dither = (rng.unit() - rng.unit()) / 32768.0;
            let v = ((s + dither).clamp(-1.0, 1.0) * 32767.0).round() as i16;
            writer.write_sample(v).map_err(|e| e.to_string())?;
        }
        done += BLOCK;
        progress.store(
            (done as f32 / song_frames.max(1) as f32).min(1.0).to_bits(),
            Ordering::Relaxed,
        );
        if in_tail && (quiet >= sample_rate as usize / 4 || done >= song_frames + max_tail) {
            break;
        }
    }
    writer.finalize().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_demo() {
        let dir = std::env::temp_dir().join(format!("daw-test-{}", std::process::id()));
        let path = dir.join("demo.wav");
        let progress = AtomicU32::new(0);
        export_wav(
            Project::demo(),
            &path,
            44_100,
            &progress,
            &AtomicBool::new(false),
        )
        .unwrap();
        let reader = hound::WavReader::open(&path).unwrap();
        let seconds = reader.duration() as f32 / 44_100.0;
        assert!(seconds > 30.0 && seconds < 36.0, "{seconds} s");
        assert_eq!(f32::from_bits(progress.load(Ordering::Relaxed)), 1.0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
