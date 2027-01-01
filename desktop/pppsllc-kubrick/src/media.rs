//! The media pool's background work: watching the project folder for files (added here, in
//! a file manager, or by a sync tool), copying imported files into the project, and
//! probing / thumbnailing / waveforms.

use crate::decode::{self, VideoFrame};
use crate::library;
use crate::model::{MediaInfo, MediaKind};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, select, unbounded};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

pub const THUMB_W: u32 = 192;
pub const THUMB_H: u32 = 108;

const VIDEO_EXT: &[&str] = &[
    "mp4", "mov", "mkv", "webm", "avi", "m4v", "mts", "m2ts", "ts", "mpg", "mpeg", "wmv", "flv",
    "3gp", "mxf", "ogv", "gif",
];
const AUDIO_EXT: &[&str] = &[
    "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aif", "aiff",
];
const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff"];

/// Media kind guessed from the file extension (the probe has the final word).
pub fn kind_by_extension(path: &Path) -> Option<MediaKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if VIDEO_EXT.contains(&ext.as_str()) {
        Some(MediaKind::Video)
    } else if AUDIO_EXT.contains(&ext.as_str()) {
        Some(MediaKind::Audio)
    } else if IMAGE_EXT.contains(&ext.as_str()) {
        Some(MediaKind::Image)
    } else {
        None
    }
}

pub fn is_media(path: &Path) -> bool {
    kind_by_extension(path).is_some()
}

fn skip_name(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~syncthing~") || library::is_conflict_copy(name)
}

// ---------------------------------------------------------------------------------------------
// Folder scanning

/// A media file in the project folder.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    /// Path relative to the project folder, `/`-separated.
    pub rel: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// It is a link to a file elsewhere, which doesn't sync.
    pub link: bool,
}

/// Media files anywhere under `root` (a few levels deep), sorted by path. Hidden files, sync
/// tools' temporary files and the exports folder are skipped.
pub fn scan_project(root: &Path) -> Vec<FileEntry> {
    fn walk(root: &Path, dir: &Path, depth: u32, out: &mut Vec<FileEntry>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name();
            let Some(name) = name.to_str() else { continue };
            if skip_name(name) {
                continue;
            }
            let p = e.path();
            let Ok(mut meta) = e.metadata() else { continue };
            let link = meta.is_symlink();
            if link {
                // The linked file; links to folders aren't followed.
                match std::fs::metadata(&p) {
                    Ok(m) if m.is_file() => meta = m,
                    _ => continue,
                }
            }
            if meta.is_dir() {
                let exports = depth == 0 && name.eq_ignore_ascii_case(library::EXPORTS);
                if depth < 5 && !exports {
                    walk(root, &p, depth + 1, out);
                }
            } else if is_media(&p)
                && let Some(rel) = crate::model::relative_path(root, &p)
            {
                out.push(FileEntry {
                    rel,
                    size: meta.len(),
                    modified: meta.modified().ok(),
                    link,
                });
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, 0, &mut out);
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

/// What the watcher saw.
#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    pub root: PathBuf,
    pub files: Vec<FileEntry>,
    /// Size and modification time of the project file.
    pub project: Option<(u64, SystemTime)>,
    /// Sync conflict copies of the project file.
    pub conflicts: Vec<PathBuf>,
}

enum WatchCmd {
    Watch { root: PathBuf, project: PathBuf },
    Stop,
    Rescan,
}

/// Rescans the open project's folder about once a second on a background thread and sends a
/// [`Listing`] whenever something changed. Cheap enough to poll; works the same on every
/// platform and on network or synced folders where change notifications are unreliable.
pub struct Watcher {
    tx: Sender<WatchCmd>,
    pub rx: Receiver<Listing>,
}

impl Watcher {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, cmd_rx) = unbounded();
        let (out_tx, rx) = unbounded();
        std::thread::Builder::new()
            .name("folder-watch".into())
            .spawn(move || {
                let mut target: Option<(PathBuf, PathBuf)> = None;
                let mut last: Option<Listing> = None;
                loop {
                    match cmd_rx.recv_timeout(Duration::from_millis(1000)) {
                        Ok(WatchCmd::Watch { root, project }) => {
                            target = Some((root, project));
                            last = None;
                        }
                        Ok(WatchCmd::Stop) => {
                            target = None;
                            last = None;
                            continue;
                        }
                        Ok(WatchCmd::Rescan) | Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                    let Some((root, project)) = &target else {
                        continue;
                    };
                    let listing = Listing {
                        root: root.clone(),
                        files: scan_project(root),
                        project: std::fs::metadata(project)
                            .ok()
                            .and_then(|m| Some((m.len(), m.modified().ok()?))),
                        conflicts: library::conflict_copies(project),
                    };
                    if last.as_ref() != Some(&listing) {
                        last = Some(listing.clone());
                        if out_tx.send(listing).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            })
            .expect("spawn folder watcher");
        Self { tx, rx }
    }

    pub fn watch(&self, root: &Path, project: &Path) {
        let _ = self.tx.send(WatchCmd::Watch {
            root: root.to_path_buf(),
            project: project.to_path_buf(),
        });
    }

    pub fn stop(&self) {
        let _ = self.tx.send(WatchCmd::Stop);
    }

    pub fn rescan(&self) {
        let _ = self.tx.send(WatchCmd::Rescan);
    }
}

// ---------------------------------------------------------------------------------------------
// Importing (copying files into the project)

#[derive(Default, Debug)]
pub struct ImportState {
    pub queued: usize,
    pub done: usize,
    pub skipped: usize,
    pub failed: Vec<String>,
    pub current: Option<String>,
    pub bytes_total: u64,
    pub bytes_done: u64,
}

impl ImportState {
    pub fn busy(&self) -> bool {
        self.done + self.skipped + self.failed.len() < self.queued
    }
}

struct ImportJob {
    src: PathBuf,
    dest_dir: PathBuf,
    /// The project folder, which the copy has to end up in.
    root: PathBuf,
    size: u64,
    /// The file is a link in the project, to be replaced by what it links to.
    link: bool,
}

/// Copies files into the project folder one at a time on a background thread. Each copy is
/// written to a hidden `.part` file and renamed when complete, so the watcher (and sync
/// tools) never pick up half a file.
pub struct Importer {
    tx: Sender<ImportJob>,
    pub state: Arc<Mutex<ImportState>>,
}

impl Importer {
    pub fn new(ctx: egui::Context, on_done: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = unbounded::<ImportJob>();
        let state = Arc::new(Mutex::new(ImportState::default()));
        let st = state.clone();
        std::thread::Builder::new()
            .name("import".into())
            .spawn(move || {
                for job in rx {
                    let name = job
                        .src
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    st.lock().current = Some(name.clone());
                    let r = copy_into(&job, &st);
                    {
                        let mut s = st.lock();
                        match r {
                            Ok(true) => s.done += 1,
                            Ok(false) => {
                                s.skipped += 1;
                                s.bytes_done += job.size;
                            }
                            Err(e) => s.failed.push(format!("{name}: {e}")),
                        }
                        s.current = None;
                        if !s.busy() {
                            // Batch finished: start counting afresh next time.
                            s.bytes_total = 0;
                            s.bytes_done = 0;
                        }
                    }
                    on_done();
                    ctx.request_repaint();
                }
            })
            .expect("spawn importer");
        Self { tx, state }
    }

    /// Queues a copy of `src` into `dest_dir`, a folder in the project folder `root`.
    pub fn copy(&self, src: PathBuf, dest_dir: PathBuf, root: &Path) {
        self.queue(src, dest_dir, root, false);
    }

    /// Queues replacing a link in the project with a copy of the file it links to.
    pub fn replace_link(&self, link: PathBuf, root: &Path) {
        let dir = link.parent().unwrap_or(root).to_path_buf();
        self.queue(link, dir, root, true);
    }

    fn queue(&self, src: PathBuf, dest_dir: PathBuf, root: &Path, link: bool) {
        let size = std::fs::metadata(&src).map(|m| m.len()).unwrap_or(0);
        {
            let mut s = self.state.lock();
            if !s.busy() {
                *s = ImportState::default();
            }
            s.queued += 1;
            s.bytes_total += size;
        }
        let _ = self.tx.send(ImportJob {
            src,
            dest_dir,
            root: root.to_path_buf(),
            size,
            link,
        });
    }
}

/// Returns false when the file was already in the project.
fn copy_into(job: &ImportJob, st: &Mutex<ImportState>) -> anyhow::Result<bool> {
    use std::io::{Read, Write};
    std::fs::create_dir_all(&job.dest_dir)?;
    anyhow::ensure!(
        job.dest_dir
            .canonicalize()?
            .starts_with(job.root.canonicalize()?),
        "{} is a link to a folder outside the project",
        job.dest_dir.display()
    );
    let name = job
        .src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "media".into());
    let dest = if job.link {
        job.src.clone()
    } else {
        match library::copy_destination(&job.dest_dir, &name, job.size) {
            Some(dest) => dest,
            None => return Ok(false),
        }
    };
    let part = job.dest_dir.join(format!(
        ".{}.part",
        dest.file_name().unwrap_or_default().to_string_lossy()
    ));
    let result = (|| -> anyhow::Result<()> {
        let mut src = std::fs::File::open(&job.src)?;
        let mut out = std::fs::File::create(&part)?;
        let mut buf = vec![0u8; 8 << 20];
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            st.lock().bytes_done += n as u64;
        }
        out.sync_all()?;
        drop(out);
        if let Ok(t) = std::fs::metadata(&job.src).and_then(|m| m.modified()) {
            let _ = std::fs::File::options()
                .write(true)
                .open(&part)
                .and_then(|f| f.set_modified(t));
        }
        std::fs::rename(&part, &dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result.map(|()| true)
}

// ---------------------------------------------------------------------------------------------
// Analysis

pub enum Job {
    Probe {
        rel: String,
        path: PathBuf,
    },
    Thumb {
        rel: String,
        path: PathBuf,
        info: MediaInfo,
    },
    Wave {
        rel: String,
        path: PathBuf,
        duration: f64,
    },
}

pub enum JobResult {
    Probed {
        rel: String,
        path: PathBuf,
        result: Result<MediaInfo, String>,
    },
    Thumb {
        rel: String,
        path: PathBuf,
        frame: Option<VideoFrame>,
    },
    Wave {
        rel: String,
        path: PathBuf,
        peaks: Vec<f32>,
    },
}

pub struct Workers {
    hi: Sender<Job>,
    lo: Sender<Job>,
    pub results: Receiver<JobResult>,
    pending: Arc<AtomicUsize>,
}

impl Workers {
    pub fn new(ctx: egui::Context) -> Self {
        let (hi, hi_rx) = unbounded::<Job>();
        let (lo, lo_rx) = unbounded::<Job>();
        let (res_tx, results) = unbounded();
        let pending = Arc::new(AtomicUsize::new(0));
        let n = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 6))
            .unwrap_or(3);
        for i in 0..n {
            let (hi_rx, lo_rx, res_tx) = (hi_rx.clone(), lo_rx.clone(), res_tx.clone());
            let (ctx, pending) = (ctx.clone(), pending.clone());
            std::thread::Builder::new()
                .name(format!("media-{i}"))
                .spawn(move || {
                    loop {
                        // Probes and thumbnails first, waveforms when idle.
                        let job = match hi_rx.try_recv() {
                            Ok(j) => j,
                            Err(_) => select! {
                                recv(hi_rx) -> j => match j { Ok(j) => j, Err(_) => return },
                                recv(lo_rx) -> j => match j { Ok(j) => j, Err(_) => return },
                            },
                        };
                        let r = run(job);
                        pending.fetch_sub(1, Ordering::Relaxed);
                        if res_tx.send(r).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                })
                .expect("spawn media worker");
        }
        Self {
            hi,
            lo,
            results,
            pending,
        }
    }

    pub fn submit(&self, job: Job) {
        self.pending.fetch_add(1, Ordering::Relaxed);
        let _ = match job {
            Job::Wave { .. } => self.lo.send(job),
            _ => self.hi.send(job),
        };
    }

    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::Relaxed)
    }
}

fn run(job: Job) -> JobResult {
    match job {
        Job::Probe { rel, path } => {
            let result = decode::probe(&path).map_err(|e| e.to_string());
            JobResult::Probed { rel, path, result }
        }
        Job::Thumb { rel, path, info } => JobResult::Thumb {
            rel,
            frame: decode::thumbnail(&path, &info, THUMB_W, THUMB_H).ok(),
            path,
        },
        Job::Wave {
            rel,
            path,
            duration,
        } => JobResult::Wave {
            rel,
            peaks: decode::waveform(&path, duration).unwrap_or_default(),
            path,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_project_folders_and_copies_imports() {
        let root = crate::testutil::media_dir().join("scan");
        let _ = std::fs::remove_dir_all(&root);
        for d in ["Video/Day 1", "Exports", ".cache", "Audio"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in [
            "Video/Day 1/a.mp4",
            "Video/b.MOV",
            "Exports/render.mp4",
            ".cache/x.mp4",
            "Video/.c.mp4.part",
            "Video/~syncthing~d.mp4.tmp",
            "notes.txt",
            "Audio/song.flac",
        ] {
            std::fs::write(root.join(f), b"x").unwrap();
        }
        let rels: Vec<String> = scan_project(&root).into_iter().map(|e| e.rel).collect();
        assert_eq!(
            rels,
            vec!["Audio/song.flac", "Video/Day 1/a.mp4", "Video/b.MOV"]
        );

        let importer = Importer::new(egui::Context::default(), || {});
        let src = crate::testutil::tone();
        importer.copy(src.clone(), root.join("Audio"), &root);
        importer.copy(src.clone(), root.join("Audio"), &root);
        let t0 = std::time::Instant::now();
        while importer.state.lock().busy() {
            assert!(t0.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        let s = importer.state.lock();
        assert_eq!((s.done, s.skipped, s.failed.len()), (1, 1, 0), "{s:?}");
        let copied = root.join("Audio").join("tone.wav");
        assert_eq!(
            std::fs::read(&copied).unwrap(),
            std::fs::read(&src).unwrap()
        );
    }
}
