//! Copies of project files, kept before anything overwrites them, in the project folder:
//!
//! ```text
//! .kubrick/backups/Holiday.20270101-120000.<hash>.vproj   earlier saves, thinned out over time
//! .kubrick/backups/originals/Holiday.v1.<hash>.vproj      from before an upgrade, never deleted
//! ```

use crate::format;
use crate::library::write_atomic;
use crate::model::{EXTENSION, FORMAT_VERSION};
use anyhow::{Context as _, Result, ensure};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The app's own folder in a project. Hidden, so the media pool skips it.
pub const FOLDER: &str = ".kubrick";
const NEWEST_KEPT: usize = 20;
const DAYS_KEPT: u64 = 30;

/// FNV-1a: names files by their content, the same on every computer and in every version.
pub fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// UTC time as `20270101-120000`, which sorts by age.
pub fn stamp(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    // Days to a date, with years that start in March so the leap day comes last.
    let z = secs / 86400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as u64;
    let s = secs % 86400;
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

fn folder(project: &Path) -> PathBuf {
    project
        .parent()
        .unwrap_or(Path::new("."))
        .join(FOLDER)
        .join("backups")
}

fn stem(project: &Path) -> String {
    project
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn write(file: &Path, bytes: &[u8]) -> Result<()> {
    let dir = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    write_atomic(file, bytes).with_context(|| format!("writing {}", file.display()))?;
    ensure!(
        std::fs::read(file)? == bytes,
        "{} was not written correctly",
        file.display()
    );
    Ok(())
}

/// Keeps `bytes`, the contents of `project` that are about to be replaced. Does nothing when
/// the newest backup is the same.
pub fn keep(project: &Path, bytes: &[u8]) -> Result<()> {
    let (dir, stem) = (folder(project), stem(project));
    let end = format!(".{:016x}.{EXTENSION}", hash(bytes));
    if rolling(&dir, &stem)
        .last()
        .is_some_and(|n| n.ends_with(&end))
    {
        return Ok(());
    }
    let now = SystemTime::now();
    write(&dir.join(format!("{stem}.{}{end}", stamp(now))), bytes)?;
    for name in outdated(&rolling(&dir, &stem), &stem, now) {
        let _ = std::fs::remove_file(dir.join(name));
    }
    Ok(())
}

/// Keeps `bytes` forever, as the project was before an upgrade.
pub fn keep_original(project: &Path, bytes: &[u8]) -> Result<()> {
    let version = serde_json::from_slice(bytes).map_or(0, |v| format::version(&v));
    let name = format!(
        "{}.v{version}.{:016x}.{EXTENSION}",
        stem(project),
        hash(bytes)
    );
    let file = folder(project).join("originals").join(name);
    if std::fs::read(&file).is_ok_and(|b| b == bytes) {
        return Ok(());
    }
    write(&file, bytes)
}

/// True when saving turns `bytes` into a newer format.
pub fn is_old_format(bytes: &[u8]) -> bool {
    serde_json::from_slice(bytes).is_ok_and(|v| format::version(&v) < FORMAT_VERSION as u64)
}

/// Names of the earlier saves of a project, oldest first. Only names [`keep`] makes.
fn rolling(dir: &Path, stem: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| time_of(n, stem).is_some())
        .collect();
    names.sort();
    names
}

/// The `20270101-120000` in a backup's name.
fn time_of<'a>(name: &'a str, stem: &str) -> Option<&'a str> {
    let rest = name.strip_prefix(stem)?.strip_prefix('.')?;
    let parts: Vec<&str> = rest.split('.').collect();
    let [time, hash, EXTENSION] = parts[..] else {
        return None;
    };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let (day, clock) = time.split_once('-')?;
    let ok = day.len() == 8
        && clock.len() == 6
        && digits(day)
        && digits(clock)
        && hash.len() == 16
        && hash.bytes().all(|b| b.is_ascii_hexdigit());
    ok.then_some(time)
}

/// The backups to delete: all but the newest ones and the last of each recent day.
fn outdated(names: &[String], stem: &str, now: SystemTime) -> Vec<String> {
    let oldest = stamp(now - Duration::from_secs(DAYS_KEPT * 86400));
    let mut days = HashSet::new();
    names
        .iter()
        .rev()
        .enumerate()
        .filter(|(i, name)| {
            let time = time_of(name, stem).unwrap_or_default();
            let last_of_day = days.insert(time.get(..8).unwrap_or_default().to_string());
            *i >= NEWEST_KEPT && !(last_of_day && time >= oldest.as_str())
        })
        .map(|(_, name)| name.clone())
        .collect()
}

/// A backup, for the Restore Backup window.
#[derive(Clone, Debug)]
pub struct Backup {
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
    /// The build that saved it, if it says.
    pub saved_with: Option<String>,
    /// The format version, for one from before an upgrade.
    pub original: Option<u64>,
}

/// The backups of a project: originals first, then the newest.
pub fn list(project: &Path) -> Vec<Backup> {
    let (dir, stem) = (folder(project), stem(project));
    let entry = |path: PathBuf, original: bool| {
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
        let saved_with = serde_json::from_value(file["saved_with"].clone())
            .ok()
            .map(|s: format::SavedWith| s.label());
        Some(Backup {
            modified: crate::library::modified(&path),
            saved_with,
            original: original.then(|| format::version(&file)),
            path,
        })
    };
    let originals = dir.join("originals");
    let mut names: Vec<String> = std::fs::read_dir(&originals)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(&format!("{stem}.v")))
        .collect();
    names.sort();
    let mut all: Vec<Backup> = names
        .iter()
        .filter_map(|n| entry(originals.join(n), true))
        .collect();
    let newest_first = rolling(&dir, &stem).into_iter().rev();
    all.extend(newest_first.filter_map(|n| entry(dir.join(n), false)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        let at = |s| stamp(UNIX_EPOCH + Duration::from_secs(s));
        assert_eq!(at(0), "19700101-000000");
        assert_eq!(at(951_827_696), "20000229-123456");
        assert_eq!(at(1_798_761_599), "20261231-235959");
        assert_eq!(at(1_798_761_600), "20270101-000000");
    }

    #[test]
    fn thins_out_but_never_touches_originals() {
        let dir = crate::testutil::media_dir().join("backup");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let project = dir.join("My. Film.vproj");
        keep_original(&project, b"{\"version\": 1}").unwrap();
        keep_original(&project, b"{\"version\": 1}").unwrap();
        keep_original(&project, b"{\"version\": 2}").unwrap();
        let other = folder(&project).join("notes.txt");
        std::fs::create_dir_all(folder(&project)).unwrap();
        std::fs::write(&other, "mine").unwrap();
        for i in 0..30 {
            keep(&project, format!("{{\"i\": {i}}}").as_bytes()).unwrap();
        }
        keep(&project, b"{\"i\": 29}").unwrap();
        let all = list(&project);
        assert_eq!(all.iter().filter(|b| b.original.is_some()).count(), 2);
        let saves = all.len() - 2;
        assert!((NEWEST_KEPT..=NEWEST_KEPT + 1).contains(&saves), "{saves}");
        assert!(other.exists());
    }

    #[test]
    fn keeps_the_last_of_each_recent_day() {
        let now = UNIX_EPOCH + Duration::from_secs(1_798_761_600);
        let names: Vec<String> = (0..50 * 4)
            .rev()
            .map(|i| {
                let t = now - Duration::from_secs(i * 6 * 3600);
                format!("A.{}.0123456789abcdef.vproj", stamp(t))
            })
            .collect();
        let gone = outdated(&names, "A", now);
        let kept: Vec<_> = names.iter().filter(|n| !gone.contains(n)).collect();
        // Five days' worth in full, then one a day back to 30 days ago.
        assert!((44..=47).contains(&kept.len()), "{}", kept.len());
        assert!(kept.contains(&names.last().unwrap()));
        assert!(time_of("A.v1.0123456789abcdef.vproj", "A").is_none());
        assert!(time_of("A.b.20270101-000000.0123456789abcdef.vproj", "A").is_none());
    }
}
