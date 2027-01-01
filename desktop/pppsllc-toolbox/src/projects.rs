//! A tool's projects on this computer, and the version that last saved each one.
//! Only reads what the tool itself writes: its `settings.json` and its project files.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;

/// The parts of the tool's settings that say where projects are.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Settings {
    projects_folder: PathBuf,
    recent: Vec<PathBuf>,
}

/// The build that last saved a project, as the project file records it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SavedWith {
    pub version: String,
    /// The git commit, ending in `-dirty` if the build had uncommitted changes.
    pub commit: String,
}

#[derive(Deserialize)]
struct ProjectFile {
    saved_with: Option<SavedWith>,
}

pub struct Project {
    pub path: PathBuf,
    /// `None` when the file doesn't say, as in those from before PPPSLLC Kubrick 0.4.0.
    pub saved_with: Option<SavedWith>,
}

/// Which build last saved the project in `path`.
pub fn saved_with(path: &Path) -> Result<Option<SavedWith>, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let file: ProjectFile = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    Ok(file.saved_with)
}

fn project_files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let is_project = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        path.extension()
            .is_some_and(|found| found.eq_ignore_ascii_case(extension))
            && !name.starts_with('.')
            && !name.contains(".sync-conflict-")
            && path.is_file()
    };
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .map(|entry| entry.path())
        .filter(is_project)
        .collect()
}

/// The projects in the tool's projects folder and next to recently opened ones, last changed
/// first. `config_dir` is the folder with the tool's `settings.json`.
pub fn list(config_dir: &Path, extension: &str) -> Vec<Project> {
    let settings: Settings = fs::read(config_dir.join("settings.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut dirs = vec![settings.projects_folder.clone()];
    let entries = fs::read_dir(&settings.projects_folder);
    dirs.extend(entries.into_iter().flatten().flatten().map(|e| e.path()));
    dirs.extend(
        settings
            .recent
            .iter()
            .filter_map(|file| Some(file.parent()?.to_path_buf())),
    );
    dirs.sort();
    dirs.dedup();

    let mut found: Vec<(SystemTime, Project)> = dirs
        .iter()
        .flat_map(|dir| project_files(dir, extension))
        .filter_map(|path| {
            let changed = fs::metadata(&path).and_then(|file| file.modified()).ok()?;
            let saved_with = saved_with(&path).ok()?;
            Some((changed, Project { path, saved_with }))
        })
        .collect();
    found.sort_by(|(a, _), (b, _)| b.cmp(a));
    found.into_iter().map(|(_, project)| project).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_projects_with_the_version_that_saved_them() {
        let dir =
            std::env::temp_dir().join(format!("pppsllc_toolbox_projects_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(list(&dir, "vproj").is_empty());

        let (library, elsewhere) = (dir.join("library"), dir.join("elsewhere"));
        fs::create_dir_all(library.join("rome")).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        let stamped = r#"{"version": 3, "saved_with": {"version": "0.4.1", "commit": "abc", "ffmpeg": "n9.1"}}"#;
        fs::write(library.join("rome/Rome.vproj"), stamped).unwrap();
        fs::write(elsewhere.join("Old.vproj"), r#"{"version": 1}"#).unwrap();
        // Copied out of the backups, so never opened itself.
        fs::write(elsewhere.join("Old (2).vproj"), stamped).unwrap();
        for ignored in [
            ".Old.vproj",
            "Old.sync-conflict-1.vproj",
            "notes.txt",
            "broken.vproj",
        ] {
            fs::write(elsewhere.join(ignored), "not a project").unwrap();
        }
        let settings = serde_json::json!({
            "projects_folder": library,
            "recent": [elsewhere.join("Old.vproj"), library.join("rome/Rome.vproj")],
            "autosave": true,
        });
        fs::write(dir.join("settings.json"), settings.to_string()).unwrap();

        let mut found: Vec<_> = list(&dir, "vproj")
            .into_iter()
            .map(|project| {
                let name = project
                    .path
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned();
                (name, project.saved_with.map(|build| build.version))
            })
            .collect();
        found.sort();
        let version = Some("0.4.1".to_string());
        assert_eq!(
            found,
            [
                ("Old (2).vproj".to_string(), version.clone()),
                ("Old.vproj".to_string(), None),
                ("Rome.vproj".to_string(), version),
            ]
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
