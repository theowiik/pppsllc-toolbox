//! Check Project (also `--check`): is everything the project needs in its folder, and will it
//! work on every computer it syncs to? Only looks, never changes anything.

use crate::format;
use crate::media;
use crate::model::{FORMAT_VERSION, Project, join_relative};
use std::collections::BTreeMap;
use std::path::Path;

pub struct Report {
    /// What to fix.
    pub problems: Vec<String>,
    pub notes: Vec<String>,
}

pub fn check(file: &Path) -> Report {
    let mut r = Report {
        problems: Vec::new(),
        notes: Vec::new(),
    };
    let root = file.parent().unwrap_or(Path::new("."));
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) => {
            r.problems.push(format!("It can't be read: {e}"));
            return r;
        }
    };
    let p = match Project::from_json(&text, root) {
        Ok(p) => p,
        Err(e) => {
            r.problems.push(format!("It can't be opened: {e:#}"));
            return r;
        }
    };
    let version = serde_json::from_str(&text).map_or(0, |v| format::version(&v));
    r.notes.push(if version < FORMAT_VERSION as u64 {
        format!(
            "Format version {version}: opens fine, and becomes version {FORMAT_VERSION} when you save a change (the original is kept)"
        )
    } else {
        format!("Format version {version}, the newest")
    });
    if let Some(s) = &p.saved_with {
        r.notes.push(format!(
            "Last saved with PPPSLLC Kubrick {} on {}, FFmpeg {}",
            s.label(),
            s.platform,
            s.ffmpeg
        ));
    }
    for problem in &p.problems {
        r.problems.push(format!("Opens read-only: {problem}"));
    }
    let files = p.files();
    for f in &files {
        if !join_relative(root, f).is_file() {
            r.problems.push(format!("{f} is missing"));
        }
    }
    let found = media::scan_project(root);
    for f in found.iter().filter(|f| f.link) {
        r.problems.push(format!(
            "{} is a link to another file, so it may not work on other computers",
            f.rel
        ));
    }
    // Every folder and file, by its name in lowercase.
    let mut names: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for f in &found {
        let ends = f.rel.match_indices('/').map(|(i, _)| i);
        for end in ends.chain([f.rel.len()]) {
            let same = names.entry(f.rel[..end].to_lowercase()).or_default();
            if !same.contains(&&f.rel[..end]) {
                same.push(&f.rel[..end]);
            }
        }
    }
    for same in names.values().filter(|n| n.len() > 1) {
        r.problems.push(format!(
            "{} only differ in capitals, which Windows and macOS can't keep apart",
            same.join(" and ")
        ));
    }
    r.notes.push(format!("It uses {} files", files.len()));
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_would_not_sync() {
        let dir = crate::testutil::media_dir().join("check");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Video")).unwrap();
        std::fs::create_dir_all(dir.join("Photos")).unwrap();
        let file = dir.join("P.vproj");
        std::fs::write(&file, include_str!("../tests/projects/v1.vproj")).unwrap();
        std::fs::write(dir.join("Video/beach.mp4"), "").unwrap();
        let r = check(&file);
        assert_eq!(r.problems, ["Photos/sunset.jpg is missing"]);
        std::fs::write(dir.join("Photos/sunset.jpg"), "").unwrap();
        assert!(check(&file).problems.is_empty());
        #[cfg(target_os = "linux")]
        {
            let outside = crate::testutil::tone();
            std::os::unix::fs::symlink(outside, dir.join("Video/tone.wav")).unwrap();
            std::fs::write(dir.join("Video/Beach.mp4"), "").unwrap();
            let r = check(&file);
            assert_eq!(r.problems.len(), 2, "{:?}", r.problems);
        }
        // Looking never changes anything.
        assert!(!dir.join(crate::backup::FOLDER).exists());
    }
}
