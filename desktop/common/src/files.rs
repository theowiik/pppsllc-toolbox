//! Files and folders, the same way on Linux, macOS and Windows: saving without ever
//! leaving a half-written file, file names that are valid everywhere, the user's standard
//! folders, and showing a file in the system's file manager.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io;
use std::path::{Path, PathBuf};

/// Writes a file so that readers, and sync tools like Syncthing or Dropbox, only ever see the
/// old or the new contents: the data goes to a hidden temporary file next to it first, which
/// then replaces the target in one step.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    // On Windows the rename fails while another program (a sync tool hashing the file, a
    // virus scanner) has the target open, so retry for a moment.
    let mut last = None;
    for _ in 0..20 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err(last.unwrap_or_else(|| io::Error::other("rename failed")))
}

/// Saves `value` as pretty-printed JSON with a final newline (creating the folder), atomically.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    text.push('\n');
    write_atomic(path, text.as_bytes())
}

/// Reads JSON written by [`save_json`] (or by hand).
pub fn load_json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let text = std::fs::read_to_string(path)?;
    serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// A file name that is valid on Windows, macOS and Linux alike, so files made on one can be
/// opened (and synced) on the others.
pub fn sanitize_file_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    while s.ends_with('.') || s.ends_with(' ') {
        s.pop();
    }
    let s = s.trim_start().to_string();
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if s.is_empty() {
        "Untitled".into()
    } else if reserved {
        format!("{s}_")
    } else {
        s
    }
}

/// A lowercase, hyphen-separated name for a generated directory.
pub fn folder_name(name: &str) -> String {
    let lowercase = name.to_lowercase();
    let slug = lowercase
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() {
        "untitled".into()
    } else if sanitize_file_name(&slug) != slug {
        format!("{slug}-folder")
    } else {
        slug
    }
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// The user's home folder.
pub fn home_dir() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env_dir(var).unwrap_or_else(|| PathBuf::from("."))
}

/// Where an app keeps its own settings: `~/.config/<app>` on Linux, `%APPDATA%\<app>` on
/// Windows, `~/Library/Application Support/<app>` on macOS. Per computer: never put it in a
/// synced folder.
pub fn config_dir(app: &str) -> PathBuf {
    config_base().join(app)
}

/// Where settings of an app named `old_app` lived before the apps had folders of their own: in
/// one shared `peter-suite` folder. Only for moving them with [`adopt_old_dir`].
pub fn legacy_config_dir(old_app: &str) -> PathBuf {
    config_base().join("peter-suite").join(old_app)
}

fn config_base() -> PathBuf {
    if cfg!(windows) {
        env_dir("APPDATA").unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
    } else if cfg!(target_os = "macos") {
        home_dir().join("Library").join("Application Support")
    } else {
        env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home_dir().join(".config"))
    }
}

/// Moves the folder `old` to `new` when only `old` exists: picks up settings and work left
/// under an app's earlier name. Does nothing otherwise, and a failed move is not an error.
pub fn adopt_old_dir(old: &Path, new: &Path) {
    if !old.is_dir() || new.exists() {
        return;
    }
    if let Some(parent) = new.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::rename(old, new);
}

/// The user's videos folder (Videos, or Movies on macOS).
pub fn videos_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        return home_dir().join("Movies");
    }
    xdg_user_dir("XDG_VIDEOS_DIR").unwrap_or_else(|| home_dir().join("Videos"))
}

/// The user's music folder.
pub fn music_dir() -> PathBuf {
    xdg_user_dir("XDG_MUSIC_DIR").unwrap_or_else(|| home_dir().join("Music"))
}

/// A folder from `~/.config/user-dirs.dirs` on Linux and the BSDs (translated names such as
/// `~/Vidéos` live there).
fn xdg_user_dir(key: &str) -> Option<PathBuf> {
    if cfg!(any(windows, target_os = "macos")) {
        return None;
    }
    let config = env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home_dir().join(".config"));
    let text = std::fs::read_to_string(config.join("user-dirs.dirs")).ok()?;
    parse_user_dirs(&text, key, &home_dir())
}

fn parse_user_dirs(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let line = text.lines().map(str::trim).find(|l| {
        l.strip_prefix(key)
            .is_some_and(|r| r.trim_start().starts_with('='))
    })?;
    let value = line.split_once('=')?.1.trim().trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    // A user dir set to the home folder itself means "not set up".
    (path.is_absolute() && path != home).then_some(path)
}

/// Opens a file or folder with the system's default application.
pub fn open_path(path: &Path) {
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(path).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(path).spawn();
    if let Err(e) = r {
        eprintln!("could not open {}: {e}", path.display());
    }
}

/// Shows a file in the file manager (selected where the platform supports it).
pub fn reveal(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path);
        let _ = std::process::Command::new("explorer").arg(arg).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        open_path(dir);
    }
}

/// `~/…` for paths in the home folder, for display.
pub fn display_path(p: &Path) -> String {
    let home = home_dir();
    if home.as_os_str() != "."
        && let Ok(rest) = p.strip_prefix(&home)
    {
        let sep = std::path::MAIN_SEPARATOR;
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~{sep}{}", rest.display())
        };
    }
    p.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("pppsllc-common-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn portable_names() {
        assert_eq!(sanitize_file_name("a/b\\c:d*e?.mp4"), "a_b_c_d_e_.mp4");
        assert_eq!(sanitize_file_name("CON.txt"), "CON.txt_");
        assert_eq!(sanitize_file_name("trailing. "), "trailing");
        assert_eq!(sanitize_file_name("  "), "Untitled");
        assert_eq!(sanitize_file_name("Dad's 60th"), "Dad's 60th");
    }

    #[test]
    fn atomic_json() {
        let d = temp("json");
        let f = d.join("sub").join("x.json");
        save_json(&f, &vec![1, 2, 3]).unwrap();
        save_json(&f, &vec![4]).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "[\n  4\n]\n");
        assert_eq!(load_json::<Vec<i32>>(&f).unwrap(), vec![4]);
        assert_eq!(
            std::fs::read_dir(d.join("sub")).unwrap().count(),
            1,
            "no temp files left"
        );
        assert_eq!(
            load_json::<Vec<i32>>(&d.join("missing"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    // user-dirs.dirs only exists on Linux and the BSDs, and its Unix paths aren't absolute on Windows.
    #[cfg(not(windows))]
    #[test]
    fn user_dirs_file() {
        let home = Path::new("/home/u");
        let text = "# comment\nXDG_MUSIC_DIR=\"$HOME/Musik\"\nXDG_VIDEOS_DIR=\"$HOME/\"\nXDG_DOWNLOAD_DIR=\"/data/dl\"\n";
        assert_eq!(
            parse_user_dirs(text, "XDG_MUSIC_DIR", home),
            Some(home.join("Musik"))
        );
        assert_eq!(
            parse_user_dirs(text, "XDG_VIDEOS_DIR", home),
            None,
            "home itself means unset"
        );
        assert_eq!(
            parse_user_dirs(text, "XDG_DOWNLOAD_DIR", home),
            Some(PathBuf::from("/data/dl"))
        );
        assert_eq!(parse_user_dirs(text, "XDG_PICTURES_DIR", home), None);
    }

    #[test]
    fn old_folder_is_adopted_once() {
        let d = temp("adopt");
        let (old, new) = (d.join("old"), d.join("deep").join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.json"), "{}").unwrap();
        adopt_old_dir(&old, &new);
        assert!(new.join("settings.json").is_file() && !old.exists());
        // Once the new folder exists, a stray old one is left alone.
        std::fs::create_dir_all(&old).unwrap();
        adopt_old_dir(&old, &new);
        assert!(old.exists() && new.join("settings.json").is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn folders() {
        assert!(config_dir("x").ends_with("x"));
        assert!(legacy_config_dir("x").ends_with(Path::new("peter-suite").join("x")));
        let home = home_dir();
        assert_eq!(
            display_path(&home.join("a")),
            format!("~{}a", std::path::MAIN_SEPARATOR)
        );
    }
}
