//! Test media generated with the ffmpeg CLI and cached in `target/test-media`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

pub fn media_dir() -> PathBuf {
    // The workspace's target folder, next to the crates.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("target")
        .join("test-media")
}

fn make(path: &Path, args: &[&str]) {
    if path.exists() {
        return;
    }
    let tmp = path.with_extension(format!(
        "tmp.{}",
        path.extension().unwrap().to_string_lossy()
    ));
    let status = Command::new("ffmpeg")
        .args(["-y", "-hide_banner", "-loglevel", "error"])
        .args(args)
        .arg(&tmp)
        .status()
        .expect("ffmpeg must be on PATH for tests");
    assert!(status.success(), "ffmpeg failed for {path:?}");
    std::fs::rename(&tmp, path).unwrap();
}

/// Frame `n` of counter.mp4 has red = 2n, green = 128, blue = 64 (30 fps, 3 s, 440 Hz tone).
pub fn counter() -> PathBuf {
    ensure();
    media_dir().join("counter.mp4")
}

/// 320x240 colour bars, 25 fps, 2 s, 880 Hz tone.
pub fn bars() -> PathBuf {
    ensure();
    media_dir().join("bars.mov")
}

/// 2 s, 1 kHz sine at 48 kHz, amplitude 1/8.
pub fn tone() -> PathBuf {
    ensure();
    media_dir().join("tone.wav")
}

/// 200x100 solid blue PNG.
pub fn still() -> PathBuf {
    ensure();
    media_dir().join("still.png")
}

pub fn ensure() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = media_dir();
    std::fs::create_dir_all(&dir).unwrap();
    make(
        &dir.join("counter.mp4"),
        &[
            "-f",
            "lavfi",
            "-i",
            "nullsrc=s=160x120:r=30:d=3,format=rgb24,geq=r='2*N':g=128:b=64",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=44100:duration=3",
            "-c:v",
            "libx264",
            "-g",
            "30",
            "-bf",
            "2",
            "-crf",
            "10",
            "-pix_fmt",
            "yuv420p",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-vf",
            "scale=out_color_matrix=bt709",
            "-c:a",
            "aac",
            "-shortest",
        ],
    );
    make(
        &dir.join("bars.mov"),
        &[
            "-f",
            "lavfi",
            "-i",
            "smptebars=s=320x240:r=25:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=880:sample_rate=48000:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
    );
    make(
        &dir.join("tone.wav"),
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=2",
            "-c:a",
            "pcm_s16le",
        ],
    );
    make(
        &dir.join("still.png"),
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=0x2040C0:s=200x100:d=1",
            "-frames:v",
            "1",
        ],
    );
}

/// 1920x1080 test pattern, 30 fps, 5 s, x264 with a 2 s GOP.
pub fn hd() -> PathBuf {
    ensure();
    let p = media_dir().join("hd.mp4");
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    make(
        &p,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=1920x1080:r=30:d=5",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=500:sample_rate=48000:duration=5",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-g",
            "60",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
    );
    p
}

/// 160x120 black frame with a red top-left quadrant, tagged to display rotated 90° CCW.
pub fn rotated() -> PathBuf {
    ensure();
    let dir = media_dir();
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let plain = dir.join("quadrant.mp4");
    make(
        &plain,
        &[
            "-f",
            "lavfi",
            "-i",
            "color=black:s=160x120:r=30:d=1,drawbox=x=0:y=0:w=80:h=60:color=red:t=fill",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ],
    );
    let out = dir.join("rotated.mp4");
    make(
        &out,
        &[
            "-display_rotation:v:0",
            "90",
            "-i",
            plain.to_str().unwrap(),
            "-c",
            "copy",
        ],
    );
    out
}

/// 20 s, noise and then a 1 kHz sine, as a variable bitrate MP3 without a seek table.
pub fn vbr() -> PathBuf {
    ensure();
    let p = media_dir().join("vbr.mp3");
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    make(
        &p,
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=10",
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=r=48000:a=0.5:d=10:s=1",
            "-filter_complex",
            "[1][0]concat=n=2:v=0:a=1",
            "-c:a",
            "libmp3lame",
            "-q:a",
            "0",
            "-write_xing",
            "0",
        ],
    );
    p
}

/// A project rooted at the test media folder with the given files in its media table.
/// Returns the project and each file's project-relative path.
pub fn project_with(files: &[PathBuf]) -> (crate::model::Project, Vec<String>) {
    crate::decode::init();
    let mut p = crate::model::Project::new();
    p.root = media_dir();
    let mut rels = Vec::new();
    for f in files {
        let rel = crate::model::relative_path(&p.root, f).expect("file in the test media folder");
        p.media
            .insert(rel.clone(), crate::decode::probe(f).unwrap());
        rels.push(rel);
    }
    (p, rels)
}
