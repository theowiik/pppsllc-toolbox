//! Renames the media folders of older projects (`video` and `photos`) to today's names, and the
//! paths in every project file in the folder with them.
//!
//! It either happens completely or not at all: an error puts everything back, and a journal on
//! this computer lets the next start finish one that was cut off. Nothing is ever overwritten.

use crate::backup;
use crate::library::{self, write_atomic};
use crate::model::Project;
use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const RENAMES: [(&str, &str); 2] = [("video", "videos"), ("photos", "images")];

/// Files and folders that moved, as paths in the project folder.
type Moves = Vec<(String, String)>;

#[derive(Serialize, Deserialize)]
struct Journal {
    root: PathBuf,
    moves: Moves,
}

/// True when the project still has folders with the old names.
pub fn is_needed(root: &Path) -> bool {
    RENAMES
        .iter()
        .any(|(old, _)| library::find_dir(root, old).is_some())
}

fn exists(p: &Path) -> bool {
    // Also true for a link whose target is gone.
    std::fs::symlink_metadata(p).is_ok()
}

fn journal_file(config: &Path, root: &Path) -> PathBuf {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let hash = backup::hash(root.to_string_lossy().as_bytes());
    config.join(format!("upgrade-{hash:016x}.json"))
}

/// Renames the folders and updates every project in `root`. `config` is where the journal goes.
pub fn run(root: &Path, config: &Path) -> Result<()> {
    let conflict = std::fs::read_dir(root)?
        .flatten()
        .any(|e| library::is_conflict_copy(&e.file_name().to_string_lossy()));
    ensure!(!conflict, "deal with the sync conflict in the folder first");
    let mut before = Vec::new();
    for file in library::project_files_in(root) {
        let bytes = std::fs::read(&file)?;
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let p = std::str::from_utf8(&bytes)
            .map_err(anyhow::Error::from)
            .and_then(|t| Project::from_json(t, root))
            .with_context(|| format!("{name} can't be updated"))?;
        if let Some(problem) = p.problems.first() {
            bail!("{name} can't be updated: {problem}");
        }
        before.push((file, bytes));
    }
    let moves = plan(root)?;
    for (file, bytes) in &before {
        backup::keep_original(file, bytes)?;
    }
    let journal = Journal {
        root: root.to_path_buf(),
        moves,
    };
    let journal_file = journal_file(config, root);
    pppsllc_common::files::save_json(&journal_file, &journal)?;
    if let Err(e) = finish(&journal) {
        // Put everything back, newest first.
        let mut undone = true;
        for (from, to) in journal.moves.iter().rev() {
            let (from, to) = (root.join(from), root.join(to));
            if exists(&to) && !exists(&from) {
                let parent = from.parent().map(std::fs::create_dir_all);
                undone &= parent.is_none_or(|r| r.is_ok()) && rename(&to, &from).is_ok();
            }
        }
        for (file, bytes) in &before {
            undone &= write_atomic(file, bytes).is_ok();
        }
        if undone {
            let _ = std::fs::remove_file(&journal_file);
            return Err(e.context("nothing was changed"));
        }
        return Err(e.context("it was cut off; open the project again to finish it"));
    }
    let _ = std::fs::remove_file(&journal_file);
    Ok(())
}

/// Finishes an upgrade of this folder that was cut off, if there is one.
pub fn resume(root: &Path, config: &Path) -> Result<()> {
    let file = journal_file(config, root);
    if !file.exists() {
        return Ok(());
    }
    let mut journal: Journal = pppsllc_common::files::load_json(&file)?;
    journal.root = root.to_path_buf();
    finish(&journal)?;
    std::fs::remove_file(&file)?;
    Ok(())
}

/// What to move. A folder is renamed whole, unless the new one exists too: then its files move
/// over one by one, under a free name where one is taken.
fn plan(root: &Path) -> Result<Moves> {
    let mut moves = Moves::new();
    for (old, new) in RENAMES {
        let sources = library::find_dirs(root, old);
        let target = library::find_dir(root, new);
        for dir in &sources {
            for rel in all_files(root, dir)? {
                let name = rel.rsplit('/').next().unwrap_or_default();
                let syncing = name.starts_with(".syncthing.")
                    || name.starts_with("~syncthing~")
                    || name.ends_with(".part");
                ensure!(!syncing, "{rel} is still being copied; try again later");
            }
        }
        match (&sources[..], target) {
            ([], _) => {}
            ([dir], None) => {
                ensure!(
                    !exists(&root.join(new)),
                    "{new} is in the way: it isn't a normal folder"
                );
                moves.push((dir.clone(), new.to_string()));
            }
            (_, target) => {
                let target = target.unwrap_or_else(|| new.to_string());
                let mut taken: HashSet<String> = HashSet::new();
                if root.join(&target).is_dir() {
                    taken.extend(all_files(root, &target)?.iter().map(|f| f.to_lowercase()));
                }
                for dir in sources {
                    for from in all_files(root, &dir)? {
                        let wanted = format!("{target}{}", &from[dir.len()..]);
                        let to = free_name(&wanted, &taken);
                        taken.insert(to.to_lowercase());
                        moves.push((from, to));
                    }
                }
            }
        }
    }
    Ok(moves)
}

fn free_name(wanted: &str, taken: &HashSet<String>) -> String {
    let name_at = wanted.rfind('/').map_or(0, |i| i + 1);
    let dot = match wanted[name_at..].rfind('.') {
        Some(i) if i > 0 => name_at + i,
        _ => wanted.len(),
    };
    let (start, ext) = wanted.split_at(dot);
    std::iter::once(wanted.to_string())
        .chain((2..).map(|i| format!("{start} ({i}){ext}")))
        .find(|n| !taken.contains(&n.to_lowercase()))
        .expect("endless names")
}

/// Every file under `dir` (links count as files), as paths in `root`.
fn all_files(root: &Path, dir: &str) -> Result<Vec<String>> {
    let mut files = Vec::new();
    for e in std::fs::read_dir(root.join(dir)).with_context(|| format!("reading {dir}"))? {
        let e = e?;
        let Ok(name) = e.file_name().into_string() else {
            bail!("{dir} has a file whose name can't be read");
        };
        let rel = format!("{dir}/{name}");
        if e.file_type()?.is_dir() {
            files.extend(all_files(root, &rel)?);
        } else {
            files.push(rel);
        }
    }
    files.sort();
    Ok(files)
}

fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    // Windows refuses while another program has a file open, so retry for a moment.
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(_) if cfg!(windows) && tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            r => return r,
        }
    }
}

/// Does what is left of the journal's work; harmless to repeat.
fn finish(journal: &Journal) -> Result<()> {
    let Journal { root, moves } = journal;
    for (from, to) in moves {
        let (a, b) = (root.join(from), root.join(to));
        match (exists(&a), exists(&b)) {
            (true, false) => {
                if let Some(dir) = b.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                rename(&a, &b).with_context(|| format!("moving {from} to {to}"))?;
            }
            (true, true) => bail!("both {from} and {to} exist"),
            (false, _) => {}
        }
    }
    for file in library::project_files_in(root) {
        let mut p = Project::load(&file)?;
        let before = p.to_json();
        p.map_files(|rel| new_path(rel, moves));
        if p.to_json() != before {
            write_atomic(&file, p.to_file().as_bytes())?;
        }
    }
    // Lets backups from before the upgrade find their files.
    let record = root
        .join(backup::FOLDER)
        .join("renames")
        .join(format!("{}.json", backup::stamp(SystemTime::now())));
    pppsllc_common::files::save_json(&record, moves)?;
    for (from, _) in moves {
        // Folders whose files moved out one by one.
        let mut dir = Path::new(from).parent();
        while let Some(d) = dir.filter(|d| !d.as_os_str().is_empty()) {
            if std::fs::remove_dir(root.join(d)).is_err() {
                break;
            }
            dir = d.parent();
        }
    }
    Ok(())
}

/// Where a file is after the moves.
fn new_path(rel: &str, moves: &Moves) -> String {
    let moved = |same: fn(&str, &str) -> bool| {
        moves.iter().find_map(|(from, to)| {
            let (start, rest) = rel.split_at_checked(from.len())?;
            (same(start, from) && (rest.is_empty() || rest.starts_with('/')))
                .then(|| format!("{to}{rest}"))
        })
    };
    // Windows and macOS also find files written with other capitals.
    moved(|a, b| a == b)
        .or_else(|| moved(|a, b| a.eq_ignore_ascii_case(b)))
        .unwrap_or_else(|| rel.to_string())
}

/// Where a file named in a backup is now: where the backup says, or where upgrades moved it.
pub fn current_path(root: &Path, rel: &str) -> String {
    let mut records: Vec<PathBuf> = std::fs::read_dir(root.join(backup::FOLDER).join("renames"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    records.sort();
    let mut path = rel.to_string();
    for record in records {
        if crate::model::join_relative(root, &path).exists() {
            break;
        }
        if let Ok(moves) = pppsllc_common::files::load_json::<Moves>(&record) {
            path = new_path(&path, &moves);
        }
    }
    path
}

/// Updates the paths in a project file of any version the same way, leaving the rest alone.
pub fn update_paths(root: &Path, file: &mut serde_json::Value) {
    use serde_json::Value;
    match file {
        Value::Object(o) => {
            for (key, v) in o.iter_mut() {
                match v {
                    Value::String(path) if key == "path" || key == "font_file" => {
                        *path = current_path(root, path);
                    }
                    Value::Object(media) if key == "media" => {
                        *media = std::mem::take(media)
                            .into_iter()
                            .map(|(path, info)| (current_path(root, &path), info))
                            .collect();
                    }
                    _ => update_paths(root, v),
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|v| update_paths(root, v)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ClipSource, MediaInfo, TrackKind};

    fn project(name: &str, files: &[&str]) -> (PathBuf, PathBuf) {
        let base = crate::testutil::media_dir().join("upgrade").join(name);
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("project");
        for f in files {
            let f = root.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, f.to_string_lossy().as_bytes()).unwrap();
        }
        (root, base.join("config"))
    }

    /// Writes an old project that uses `files`, one after the other.
    fn edit(root: &Path, name: &str, files: &[&str]) -> PathBuf {
        let mut p = Project::new();
        let v1 = p.tracks_of(TrackKind::Video)[0];
        for (i, f) in files.iter().enumerate() {
            let info: MediaInfo = serde_json::from_str(
                r#"{"kind":"video","duration":10.0,"width":16,"height":9,"fps":30.0,"has_video":true,"has_audio":false}"#,
            )
            .unwrap();
            p.media.insert(f.to_string(), info);
            p.place_generator(
                v1,
                i as i64 * 1000,
                ClipSource::Media {
                    path: f.to_string(),
                },
            );
        }
        let file = root.join(name);
        let old = p.to_json().replace("\"version\": 3", "\"version\": 1");
        std::fs::write(&file, old).unwrap();
        file
    }

    fn files_of(file: &Path) -> Vec<String> {
        Project::load(file).unwrap().files().into_iter().collect()
    }

    #[test]
    fn renames_folders_in_every_project() {
        let (root, config) = project(
            "rename",
            &["Video/a.mp4", "Video/gopro/b.mp4", "photos/c.png"],
        );
        let one = edit(&root, "One.vproj", &["Video/a.mp4", "photos/c.png"]);
        let two = edit(&root, "Two.vproj", &["Video/gopro/b.mp4"]);
        let original = std::fs::read(&one).unwrap();
        assert!(is_needed(&root));
        run(&root, &config).unwrap();
        assert!(!is_needed(&root));
        assert_eq!(files_of(&one), ["images/c.png", "videos/a.mp4"]);
        assert_eq!(files_of(&two), ["videos/gopro/b.mp4"]);
        for f in files_of(&one).iter().chain(&files_of(&two)) {
            assert!(root.join(f).is_file(), "{f}");
        }
        // The original is kept, and its paths still lead to the files.
        let backups = backup::list(&one);
        assert_eq!(std::fs::read(&backups[0].path).unwrap(), original);
        assert_eq!(current_path(&root, "Video/a.mp4"), "videos/a.mp4");
        assert_eq!(std::fs::read_dir(&config).unwrap().count(), 0);
    }

    #[test]
    fn merges_without_overwriting() {
        let (root, config) = project("merge", &["video/a.mp4", "video/b.mp4", "videos/A.mp4"]);
        let file = edit(&root, "P.vproj", &["video/a.mp4", "videos/A.mp4"]);
        run(&root, &config).unwrap();
        assert_eq!(files_of(&file), ["videos/A.mp4", "videos/a (2).mp4"]);
        let text = |f: &str| std::fs::read_to_string(root.join(f)).unwrap();
        assert!(text("videos/a (2).mp4").ends_with("video/a.mp4"));
        assert!(text("videos/A.mp4").ends_with("videos/A.mp4"));
        assert!(root.join("videos/b.mp4").is_file());
        assert!(!root.join("video").exists());
        assert_eq!(current_path(&root, "video/a.mp4"), "videos/a (2).mp4");
    }

    #[test]
    fn finishes_after_being_cut_off() {
        let (root, config) = project("resume", &["video/a.mp4", "photos/b.png"]);
        let file = edit(&root, "P.vproj", &["video/a.mp4", "photos/b.png"]);
        let journal = Journal {
            root: root.clone(),
            moves: plan(&root).unwrap(),
        };
        pppsllc_common::files::save_json(&journal_file(&config, &root), &journal).unwrap();
        // The power went out after the first folder.
        std::fs::rename(root.join("video"), root.join("videos")).unwrap();
        resume(&root, &config).unwrap();
        assert_eq!(files_of(&file), ["images/b.png", "videos/a.mp4"]);
        assert!(root.join("images/b.png").is_file());
        resume(&root, &config).unwrap();
    }

    #[test]
    fn puts_everything_back_on_an_error() {
        let (root, config) = project("error", &["video/a.mp4", "photos/b.png"]);
        let file = edit(&root, "P.vproj", &["video/a.mp4"]);
        let before = std::fs::read(&file).unwrap();
        // The record of the renames can't be written.
        std::fs::create_dir_all(root.join(backup::FOLDER)).unwrap();
        std::fs::write(root.join(backup::FOLDER).join("renames"), "").unwrap();
        assert!(run(&root, &config).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(root.join("video/a.mp4").is_file() && root.join("photos/b.png").is_file());
        assert_eq!(std::fs::read_dir(&config).unwrap().count(), 0);
    }

    #[test]
    fn refuses_what_it_cannot_do_safely() {
        let (root, config) = project("refuse", &["video/a.mp4", "video/.syncthing.b.mp4.tmp"]);
        edit(&root, "P.vproj", &["video/a.mp4"]);
        assert!(run(&root, &config).is_err(), "still syncing");
        std::fs::remove_file(root.join("video/.syncthing.b.mp4.tmp")).unwrap();
        std::fs::write(root.join("Broken.vproj"), "{").unwrap();
        assert!(run(&root, &config).is_err(), "a project it can't read");
        assert!(root.join("video/a.mp4").is_file());
    }
}
