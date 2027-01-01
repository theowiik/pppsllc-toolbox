//! Project folders on disk, the per-device settings file, and small cross-platform file
//! helpers.
//!
//! A project is a plain folder that holds one or more `.vproj` files plus its media:
//!
//! ```text
//! holiday/
//!   Holiday.vproj    the timeline (JSON)
//!   videos/  images/  audio/  fonts/
//!   exports/         renders (not shown in the media pool)
//!   .kubrick/        backups of the project file (see `backup.rs`)
//! ```
//!
//! Everything the project needs is inside the folder and every path in the project file
//! is relative, so the folder can be synced (Syncthing, Dropbox, a USB stick) and opened
//! on any computer. Caches and per-device settings live outside it.

use crate::model::{EXTENSION, MediaKind, Project};
use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub use pppsllc_common::files::{
    display_path, folder_name, open_path, reveal, sanitize_file_name, write_atomic,
};

/// Media folders created in every new project, and the kind of file each one gets on import.
pub const BINS: [(&str, MediaKind); 3] = [
    ("videos", MediaKind::Video),
    ("images", MediaKind::Image),
    ("audio", MediaKind::Audio),
];
/// What those were called before. Projects that still have them keep using them (see
/// `upgrade.rs`).
const OLD_BINS: [(&str, MediaKind); 2] =
    [("video", MediaKind::Video), ("photos", MediaKind::Image)];
/// Where a project's own fonts go.
pub const FONTS: &str = "fonts";
/// Where exports go by default. Not part of the media pool.
pub const EXPORTS: &str = "exports";

/// The folder in `root` that files of this kind go to: the one it has, whether named the new or
/// the old way and in whatever capitals, or else today's name.
pub fn bin_for(root: &Path, kind: MediaKind) -> String {
    let names = || BINS.iter().chain(&OLD_BINS).filter(|(_, k)| *k == kind);
    names()
        .find_map(|(n, _)| find_dir(root, n))
        .or_else(|| names().next().map(|(n, _)| n.to_string()))
        .unwrap_or_else(|| "videos".into())
}

/// The kind of media a top-level folder is for, as its position in [`BINS`].
pub fn bin_index(name: &str) -> Option<usize> {
    let (_, kind) = BINS
        .iter()
        .chain(&OLD_BINS)
        .find(|(n, _)| n.eq_ignore_ascii_case(name))?;
    BINS.iter().position(|(_, k)| k == kind)
}

/// The project's exports folder.
pub fn exports_dir(root: &Path) -> PathBuf {
    root.join(find_dir(root, EXPORTS).unwrap_or_else(|| EXPORTS.into()))
}

/// Folders directly in `root` with this name in any capitals, the exact one first. Links to
/// folders elsewhere don't count.
pub fn find_dirs(root: &Path, name: &str) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.eq_ignore_ascii_case(name))
        .collect();
    found.sort_by_key(|n| (n != name, n.clone()));
    found
}

pub fn find_dir(root: &Path, name: &str) -> Option<String> {
    find_dirs(root, name).into_iter().next()
}

/// Creates `<parent>/<name>/` with the media folders and an empty `<name>.vproj`.
/// Returns the path of the project file.
pub fn create_project(parent: &Path, name: &str) -> Result<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        bail!("the project needs a name");
    }
    let dir = parent.join(folder_name(name));
    if !project_files_in(&dir).is_empty() {
        bail!("{} already contains a project", dir.display());
    }
    for (bin, _) in BINS {
        std::fs::create_dir_all(dir.join(bin))
            .with_context(|| format!("creating {}", dir.display()))?;
    }
    std::fs::create_dir_all(dir.join(FONTS))?;
    std::fs::create_dir_all(dir.join(EXPORTS))?;
    let file = dir.join(format!("{}.{EXTENSION}", sanitize_file_name(name)));
    let mut p = Project::new();
    p.name = name.to_string();
    p.root = dir.clone();
    write_atomic(&file, p.to_file().as_bytes())?;
    Ok(file)
}

/// The project to open for a folder: its newest `.vproj` file, or a new one named after the
/// folder, which turns an existing folder of clips into a project without copying anything.
pub fn project_for_folder(dir: &Path) -> Result<PathBuf> {
    if let Some(newest) = newest(project_files_in(dir)) {
        return Ok(newest);
    }
    if !dir.is_dir() {
        bail!("{} is not a folder", dir.display());
    }
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Project".into());
    let file = dir.join(format!("{}.{EXTENSION}", sanitize_file_name(&name)));
    let mut p = Project::new();
    p.name = name;
    p.root = dir.to_path_buf();
    write_atomic(&file, p.to_file().as_bytes())?;
    Ok(file)
}

fn newest(files: Vec<PathBuf>) -> Option<PathBuf> {
    files.into_iter().max_by_key(|p| modified(p))
}

pub fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~syncthing~")
}

/// Syncthing names the losing side of a conflict `name.sync-conflict-<date>-<device>.ext`.
pub fn is_conflict_copy(name: &str) -> bool {
    name.contains(".sync-conflict-")
}

/// Project files directly inside `dir` (not conflict copies).
pub fn project_files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
                && !is_hidden(name)
                && !is_conflict_copy(name)
                && p.is_file()
        })
        .collect();
    v.sort();
    v
}

/// Conflict copies Syncthing made of `project_file`.
pub fn conflict_copies(project_file: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (
        project_file.parent(),
        project_file.file_stem().and_then(|s| s.to_str()),
    ) else {
        return Vec::new();
    };
    let prefix = format!("{stem}.sync-conflict-");
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(&format!(".{EXTENSION}")))
        })
        .collect();
    v.sort();
    v
}

#[derive(Clone, Debug)]
pub struct ProjectEntry {
    pub path: PathBuf,
    pub name: String,
    pub modified: Option<SystemTime>,
}

impl ProjectEntry {
    fn new(path: PathBuf) -> Self {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let modified = modified(&path);
        ProjectEntry {
            path,
            name,
            modified,
        }
    }
}

/// Projects in the projects folder (`<folder>/<project>/<name>.vproj`, or directly inside it)
/// plus recently opened ones elsewhere, newest first.
pub fn list_projects(library: &Path, recent: &[PathBuf]) -> Vec<ProjectEntry> {
    let mut found: Vec<PathBuf> = project_files_in(library);
    if let Ok(rd) = std::fs::read_dir(library) {
        for e in rd.flatten() {
            let p = e.path();
            let hidden = p.file_name().and_then(|n| n.to_str()).is_none_or(is_hidden);
            if !hidden && p.is_dir() {
                found.extend(project_files_in(&p));
            }
        }
    }
    for r in recent {
        let is_project = r
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION));
        if is_project && r.is_file() && !found.contains(r) {
            found.push(r.clone());
        }
    }
    let mut v: Vec<ProjectEntry> = found.into_iter().map(ProjectEntry::new).collect();
    v.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.name.cmp(&b.name))
    });
    v
}

// ---------------------------------------------------------------------------------------------
// Files

/// Where a file called `name` should be copied in `dir`: the same name if it is free,
/// `None` if an identical-looking file (same name, case-insensitively, and size) is already
/// there, otherwise `name (2).ext`, `name (3).ext`, ….
pub fn copy_destination(dir: &Path, name: &str, size: u64) -> Option<PathBuf> {
    let name = sanitize_file_name(name);
    let existing: Vec<(String, u64)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_lowercase();
                    Some((n, e.metadata().ok()?.len()))
                })
                .collect()
        })
        .unwrap_or_default();
    let taken = |n: &str| existing.iter().find(|(e, _)| *e == n.to_lowercase());
    if let Some((_, s)) = taken(&name) {
        if *s == size {
            return None;
        }
    } else {
        return Some(dir.join(name));
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    for i in 2.. {
        let candidate = format!("{stem} ({i}){ext}");
        match taken(&candidate) {
            None => return Some(dir.join(candidate)),
            Some((_, s)) if *s == size => return None,
            Some(_) => {}
        }
    }
    unreachable!()
}

// ---------------------------------------------------------------------------------------------
// Per-device settings

/// Settings that belong to this computer, not to a project: kept as JSON in the OS config
/// folder (see [`pppsllc_common::files::config_dir`]).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Where new projects go and where the project list looks. Point it at a synced folder
    /// to see the same projects on every device.
    pub projects_folder: PathBuf,
    /// Recently opened project files, newest first.
    pub recent: Vec<PathBuf>,
    /// Save the project a moment after every change.
    pub autosave: bool,
    /// Project folders that should keep their old folder names, without being asked again.
    pub keep_folder_names: Vec<PathBuf>,
    #[serde(skip)]
    pub dir: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            projects_folder: default_projects_folder(),
            recent: Vec::new(),
            autosave: true,
            keep_folder_names: Vec::new(),
            dir: None,
        }
    }
}

/// `<Videos>/pppsllc-kubrick`, like PPPSLLC Mozart's `<Music>/pppsllc-mozart`; the folder used
/// before the rename, `video-projects`, as long as only it exists. It isn't moved, because
/// saved settings and recent-file lists point into it.
pub fn default_projects_folder() -> PathBuf {
    let videos = pppsllc_common::files::videos_dir();
    let folder = videos.join("pppsllc-kubrick");
    let old = videos.join("video-projects");
    if !folder.exists() && old.is_dir() {
        return old;
    }
    folder
}

pub fn default_config_dir() -> Option<PathBuf> {
    use pppsllc_common::files::{adopt_old_dir, config_dir, legacy_config_dir};
    let dir = config_dir("pppsllc-kubrick");
    // Settings from before the rename, when the app was "video-editor" in a shared
    // `peter-suite` folder.
    adopt_old_dir(&legacy_config_dir("video-editor"), &dir);
    Some(dir)
}

impl Settings {
    /// Reads `settings.json` from `dir`; defaults when it doesn't exist yet.
    pub fn load(dir: Option<PathBuf>) -> Settings {
        let mut s = dir
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok())
            .and_then(|t| serde_json::from_str::<Settings>(&t).ok())
            .unwrap_or_default();
        s.dir = dir;
        s
    }

    pub fn save(&self) {
        let Some(dir) = &self.dir else { return };
        if let Err(e) = pppsllc_common::files::save_json(&dir.join("settings.json"), self) {
            eprintln!("could not save settings: {e}");
        }
    }

    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(20);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = crate::testutil::media_dir().join("library").join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn creates_lists_and_adopts_projects() {
        let lib = temp_dir("lib");
        let file = create_project(&lib, "Holiday: Rome").unwrap();
        assert_eq!(file, lib.join("holiday-rome").join("Holiday_ Rome.vproj"));
        for bin in ["videos", "images", "audio", "fonts", "exports"] {
            assert!(lib.join("holiday-rome").join(bin).is_dir(), "{bin}");
        }
        // Folders an older project already has are used as they are.
        assert_eq!(bin_for(file.parent().unwrap(), MediaKind::Image), "images");
        let old = lib.join("old");
        std::fs::create_dir_all(old.join("Video")).unwrap();
        assert_eq!(bin_for(&old, MediaKind::Video), "Video");
        assert_eq!(bin_for(&old, MediaKind::Image), "images");
        let p = Project::load(&file).unwrap();
        assert_eq!(p.name, "Holiday: Rome");
        assert_eq!(p.root, lib.join("holiday-rome"));
        assert!(
            create_project(&lib, "Holiday: Rome").is_err(),
            "no overwriting"
        );
        // A plain folder of clips becomes a project in place.
        let clips = lib.join("Clips");
        std::fs::create_dir_all(&clips).unwrap();
        let adopted = project_for_folder(&clips).unwrap();
        assert_eq!(adopted, clips.join("Clips.vproj"));
        assert_eq!(
            project_for_folder(&clips).unwrap(),
            adopted,
            "reopens the same file"
        );
        // Conflict copies are found but not listed as projects.
        let conflict = clips.join("Clips.sync-conflict-20261211-120000-ABCDEFG.vproj");
        std::fs::write(&conflict, "{}").unwrap();
        assert_eq!(conflict_copies(&adopted), vec![conflict]);
        let names: Vec<String> = list_projects(&lib, &[])
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names.contains(&"Clips".to_string()));
    }

    #[test]
    fn copies_get_free_names() {
        let dir = temp_dir("dest");
        std::fs::write(dir.join("Clip.mp4"), b"12345").unwrap();
        assert_eq!(
            copy_destination(&dir, "clip.MP4", 5),
            None,
            "same file already there"
        );
        assert_eq!(
            copy_destination(&dir, "clip.mp4", 6),
            Some(dir.join("clip (2).mp4"))
        );
        assert_eq!(
            copy_destination(&dir, "new.mov", 6),
            Some(dir.join("new.mov"))
        );
    }

    #[test]
    fn settings_round_trip() {
        let dir = temp_dir("settings");
        let mut s = Settings::load(Some(dir.clone()));
        assert!(s.autosave);
        s.add_recent(Path::new("/a.vproj"));
        s.add_recent(Path::new("/b.vproj"));
        s.add_recent(Path::new("/a.vproj"));
        s.save();
        let back = Settings::load(Some(dir));
        assert_eq!(
            back.recent,
            vec![PathBuf::from("/a.vproj"), PathBuf::from("/b.vproj")]
        );
    }
}
