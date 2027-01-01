//! The tools on this computer: which versions exist on GitHub, which are installed, and installing them.
//! Nothing here depends on the window, so the tests drive it against a local stand-in for GitHub.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::projects::SavedWith;

const DOWNLOAD_ATTEMPTS: u32 = 3;
const RELEASE_PAGES: u32 = 10;
const RELEASES_PER_PAGE: usize = 100;
const FILE_ATTEMPTS: u32 = 10;

/// The repository whose releases carry the tools, and the toolbox's own updates.
pub const REPOSITORY: &str = "theowiik/pppsllc-toolbox";

/// A tool the toolbox offers.
/// Its versions are the releases of `repository` tagged `<tag_prefix><version>` that carry a
/// `<id>-<os>-<arch>.zip` asset, a portable build with `executable` inside; the newest is the latest.
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// The famous artist the tool is named after, as the toolbox shows it.
    pub namesake: &'static str,
    pub repository: &'static str,
    pub tag_prefix: &'static str,
    pub executable: &'static str,
    /// The file extension of its projects, if they record the version that saved them.
    pub project_extension: Option<&'static str>,
}

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "pppsllc-mozart",
        name: "PPPSLLC Mozart",
        description: "Make music: beats and songs from drums, synths and samples.",
        namesake: "Wolfgang Amadeus Mozart",
        repository: REPOSITORY,
        tag_prefix: "pppsllc-mozart-v",
        #[cfg(target_os = "windows")]
        executable: "pppsllc-mozart.exe",
        #[cfg(target_os = "linux")]
        executable: "pppsllc-mozart",
        #[cfg(target_os = "macos")]
        executable: "PPPSLLC Mozart.app/Contents/MacOS/pppsllc-mozart",
        project_extension: None,
    },
    Tool {
        id: "pppsllc-kubrick",
        name: "PPPSLLC Kubrick",
        description: "Cut videos together: timeline, transitions, titles, keyframes, export.",
        namesake: "Stanley Kubrick",
        repository: REPOSITORY,
        tag_prefix: "pppsllc-kubrick-v",
        #[cfg(target_os = "windows")]
        executable: "pppsllc-kubrick.exe",
        #[cfg(target_os = "linux")]
        executable: "pppsllc-kubrick",
        #[cfg(target_os = "macos")]
        executable: "PPPSLLC Kubrick.app/Contents/MacOS/pppsllc-kubrick",
        project_extension: Some("vproj"),
    },
];

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    /// The commit it was built from: the release workflow always fills in the full hash.
    #[serde(default)]
    target_commitish: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

struct DownloadError {
    message: String,
    worth_retrying: bool,
}

/// The installed tools in `data_dir`, and the GitHub API at `api_origin` that offers more versions.
///
/// - `tools/<tool id>/<version>/` holds an installed version, which is complete once the folder exists.
/// - `tools/<tool id>/current` names the version that was last installed or started.
/// - `staging/` holds downloads in progress, and is emptied when the toolbox starts.
pub struct Library {
    pub data_dir: PathBuf,
    pub api_origin: String,
}

fn text(error: impl ToString) -> String {
    error.to_string()
}

fn describe(error: reqwest::Error) -> String {
    if let Some(status) = error.status() {
        return match status.as_u16() {
            403 | 429 => {
                "GitHub is limiting requests from this network. Try again in a few minutes.".into()
            }
            404 => "GitHub does not have it (404).".into(),
            code => format!("GitHub answered with an error ({code})."),
        };
    }
    if error.is_timeout() {
        return "The connection to GitHub timed out.".into();
    }
    if error.is_connect() {
        return "Could not connect to GitHub. Check the internet connection.".into();
    }
    error.to_string()
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("pppsllc-toolbox")
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(text)
}

pub fn find_tool(tool_id: &str) -> Result<&'static Tool, String> {
    TOOLS
        .iter()
        .find(|tool| tool.id == tool_id)
        .ok_or(format!("Unknown tool {tool_id}"))
}

/// The build for this computer, such as `pppsllc-mozart-windows-x86_64.zip`.
fn asset_name(tool: &Tool) -> String {
    format!(
        "{}-{}-{}.zip",
        tool.id,
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// Versions become folder names, and they come from the network.
pub fn is_version_name(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 64
        && ![
            "current", "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6",
            "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8",
            "lpt9",
        ]
        .contains(
            &version
                .split('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
        )
        && !version.starts_with('.')
        && !version.ends_with('.')
        && version
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._-+".contains(character))
}

/// Says how to get a development build back.
fn never_released(tool: &Tool, build: &SavedWith) -> String {
    let what = format!(
        "It was saved by a development build of {} that was never released",
        build.version
    );
    let (commit, source) = match build.commit.strip_suffix("-dirty") {
        Some(commit) => (
            commit,
            "It also had changes that were never committed, so its commit is the closest there is",
        ),
        None => (build.commit.as_str(), "Build it from its commit"),
    };
    // The text comes from a file and may end up in a terminal.
    if commit.is_empty() || !commit.chars().all(|c| c.is_ascii_hexdigit()) {
        return format!("{what}, and doesn't say which.");
    }
    if cfg!(target_os = "linux") {
        format!(
            "{what}. {source}: nix run 'github:{}/{commit}?dir=desktop#{}'",
            tool.repository, tool.id
        )
    } else {
        format!("{what}. {source}: {commit}")
    }
}

/// The numbers in a version, so that 0.10 sorts after 0.9.
fn numbers(version: &str) -> Vec<u64> {
    version
        .split(|character: char| !character.is_ascii_digit())
        .filter_map(|digits| digits.parse().ok())
        .collect()
}

/// Antivirus scanners briefly lock freshly written files on Windows, so file moves get a few tries.
fn retry<T>(mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut attempt = 1;
    loop {
        match operation() {
            Err(_) if attempt < FILE_ATTEMPTS => {
                attempt += 1;
                thread::sleep(Duration::from_millis(200));
            }
            result => return result,
        }
    }
}

fn remove_dir(dir: &Path) -> Result<(), String> {
    match retry(|| fs::remove_dir_all(dir)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(format!("Could not remove {}: {error}", dir.display()))
        }
        _ => Ok(()),
    }
}

async fn download_once(
    asset: &Asset,
    archive_path: &Path,
    progress: &impl Fn(u64, u64),
) -> Result<(), DownloadError> {
    let temporary = |message: String| DownloadError {
        message,
        worth_retrying: true,
    };
    let permanent = |message: String| DownloadError {
        message,
        worth_retrying: false,
    };

    let response = http_client()
        .map_err(permanent)?
        .get(&asset.browser_download_url)
        .send()
        .await
        .map_err(|error| temporary(describe(error)))?;
    let mut response = response.error_for_status().map_err(|error| DownloadError {
        worth_retrying: !error
            .status()
            .is_some_and(|status| status.is_client_error()),
        message: describe(error),
    })?;

    let mut archive = File::create(archive_path).map_err(|error| permanent(text(error)))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| temporary(describe(error)))?
    {
        archive
            .write_all(&chunk)
            .map_err(|error| permanent(text(error)))?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;
        if downloaded > asset.size || downloaded > 2 * 1024 * 1024 * 1024 {
            return Err(permanent(
                "The download exceeds its expected size or 2 GiB.".into(),
            ));
        }
        progress(downloaded, asset.size);
    }
    archive.sync_all().map_err(|error| permanent(text(error)))?;

    if downloaded != asset.size {
        return Err(temporary("The download was cut short.".into()));
    }
    let checksum: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let expected = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"));
    if expected.is_some_and(|expected| expected != checksum) {
        return Err(temporary("The download was damaged on the way.".into()));
    }
    Ok(())
}

async fn download(
    asset: &Asset,
    archive_path: &Path,
    progress: &impl Fn(u64, u64),
) -> Result<(), String> {
    let mut attempt = 1;
    loop {
        match download_once(asset, archive_path, progress).await {
            Err(error) if error.worth_retrying && attempt < DOWNLOAD_ATTEMPTS => {
                tokio::time::sleep(Duration::from_secs(u64::from(attempt))).await;
                attempt += 1;
            }
            Err(error) => return Err(error.message),
            Ok(()) => return Ok(()),
        }
    }
}

/// Unpacks into `unpacked_dir` and moves that into place in one step,
/// so a version folder is always a whole build.
fn unpack(
    archive_path: &Path,
    unpacked_dir: &Path,
    version_dir: &Path,
    executable: &str,
) -> Result<(), String> {
    remove_dir(unpacked_dir)?;
    let archive = File::open(archive_path).map_err(text)?;
    let mut archive = ZipArchive::new(archive).map_err(text)?;
    let mut unpacked_size = 0u64;
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(text)?;
        if file.enclosed_name().is_none()
            || file
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("The downloaded build contains an unsafe path or symbolic link.".into());
        }
        unpacked_size = unpacked_size
            .checked_add(file.size())
            .ok_or("Build is too large")?;
        if unpacked_size > 8 * 1024 * 1024 * 1024 {
            return Err("The unpacked build exceeds 8 GiB.".into());
        }
    }
    archive.extract(unpacked_dir).map_err(text)?;

    let unpacked_executable = unpacked_dir.join(executable);
    if !unpacked_executable.is_file() {
        return Err(format!("The downloaded build is missing {executable}."));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&unpacked_executable, fs::Permissions::from_mode(0o755))
            .map_err(text)?;
    }

    remove_dir(version_dir)?;
    retry(|| fs::rename(unpacked_dir, version_dir))
        .map_err(|error| format!("Could not move the build into place: {error}"))
}

impl Library {
    fn tool_dir(&self, tool: &Tool) -> PathBuf {
        self.data_dir.join("tools").join(tool.id)
    }

    fn staging_dir(&self) -> PathBuf {
        self.data_dir.join("staging")
    }

    pub fn version_dir(&self, tool: &Tool, version: &str) -> Result<PathBuf, String> {
        if !is_version_name(version) {
            return Err(format!("{version} is not a valid version name."));
        }
        Ok(self.tool_dir(tool).join(version))
    }

    /// The executable of an installed version.
    pub fn executable(&self, tool: &Tool, version: &str) -> Result<PathBuf, String> {
        let executable = self.version_dir(tool, version)?.join(tool.executable);
        if !executable.is_file() {
            return Err(format!("{version} is not installed."));
        }
        Ok(executable)
    }

    /// Removes what an interrupted install left behind.
    pub fn clear_staging(&self) {
        let _ = fs::remove_dir_all(self.staging_dir());
    }

    /// Installed versions, newest first.
    pub fn installed_versions(&self, tool: &Tool) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.tool_dir(tool)) else {
            return Vec::new();
        };
        let mut versions: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|version| self.executable(tool, version).is_ok())
            .collect();
        versions.sort_by(|a, b| numbers(b).cmp(&numbers(a)).then(b.cmp(a)));
        versions
    }

    /// The version that was last installed or started, if it is still installed.
    pub fn current(&self, tool: &Tool) -> Option<String> {
        let version = fs::read_to_string(self.tool_dir(tool).join("current")).ok()?;
        self.executable(tool, &version).is_ok().then_some(version)
    }

    pub fn set_current(&self, tool: &Tool, version: &str) -> Result<(), String> {
        let tool_dir = self.tool_dir(tool);
        let unfinished = tool_dir.join("current.new");
        fs::write(&unfinished, version).map_err(text)?;
        retry(|| fs::rename(&unfinished, tool_dir.join("current"))).map_err(text)
    }

    async fn releases(&self, tool: &Tool) -> Result<Vec<Release>, String> {
        let client = http_client()?;
        let mut releases = Vec::new();
        for page in 1..=RELEASE_PAGES {
            let url = format!(
                "{}/repos/{}/releases?per_page={RELEASES_PER_PAGE}&page={page}",
                self.api_origin, tool.repository
            );
            let response = client.get(url).send().await.map_err(describe)?;
            let batch: Vec<Release> = response
                .error_for_status()
                .map_err(describe)?
                .json()
                .await
                .map_err(describe)?;
            let was_last_page = batch.len() < RELEASES_PER_PAGE;
            releases.extend(batch);
            if was_last_page {
                break;
            }
        }
        Ok(releases)
    }

    /// Versions that can be installed on this computer, newest first.
    pub async fn available_versions(&self, tool: &Tool) -> Result<Vec<String>, String> {
        let asset_name = asset_name(tool);
        Ok(self
            .releases(tool)
            .await?
            .into_iter()
            .filter(|release| release.assets.iter().any(|asset| asset.name == asset_name))
            .filter_map(|release| {
                release
                    .tag_name
                    .strip_prefix(tool.tag_prefix)
                    .map(str::to_owned)
            })
            .filter(|version| is_version_name(version))
            .collect())
    }

    /// The release of a version, or `None` if there is no such release.
    async fn release(&self, tool: &Tool, version: &str) -> Result<Option<Release>, String> {
        let url = format!(
            "{}/repos/{}/releases/tags/{}{version}",
            self.api_origin, tool.repository, tool.tag_prefix
        );
        let response = http_client()?.get(url).send().await.map_err(describe)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let response = response.error_for_status().map_err(describe)?;
        response.json().await.map(Some).map_err(describe)
    }

    async fn asset(&self, tool: &Tool, version: &str) -> Result<Asset, String> {
        let release = self
            .release(tool, version)
            .await?
            .ok_or("GitHub does not have it (404).")?;
        let asset_name = asset_name(tool);
        release
            .assets
            .into_iter()
            .find(|asset| asset.name == asset_name)
            .ok_or(format!("{version} has no build for this computer."))
    }

    /// Installs a version next to the ones already installed, and makes it the current one.
    /// A failed install leaves every installed version as it was.
    pub async fn install(
        &self,
        tool: &Tool,
        version: &str,
        progress: impl Fn(u64, u64),
    ) -> Result<(), String> {
        self.fetch(tool, version, progress).await?;
        self.set_current(tool, version)
    }

    /// Installs the exact build that saved a project, if it isn't already, without making it
    /// the current one. Fails when that build was never released.
    pub async fn install_build(
        &self,
        tool: &Tool,
        build: &SavedWith,
        progress: impl Fn(u64, u64),
    ) -> Result<(), String> {
        // Also refuses anything in the project file that couldn't be a version.
        self.version_dir(tool, &build.version)?;
        let installed = self.executable(tool, &build.version).is_ok();
        match self.release(tool, &build.version).await {
            Ok(Some(release)) if release.target_commitish == build.commit => {}
            Ok(_) => return Err(never_released(tool, build)),
            // Without a connection there's no telling a release from a development build with
            // the same number; the installed version is the best there is.
            Err(_) if installed => {}
            Err(error) => return Err(error),
        }
        self.fetch(tool, &build.version, progress).await
    }

    async fn fetch(
        &self,
        tool: &Tool,
        version: &str,
        progress: impl Fn(u64, u64),
    ) -> Result<(), String> {
        let version_dir = self.version_dir(tool, version)?;
        if self.executable(tool, version).is_err() {
            let asset = self.asset(tool, version).await?;
            let staging_dir = self.staging_dir();
            fs::create_dir_all(&staging_dir).map_err(text)?;
            fs::create_dir_all(self.tool_dir(tool)).map_err(text)?;
            let archive_path = staging_dir.join(format!("{}-{version}.zip", tool.id));
            let unpacked_dir = staging_dir.join(format!("{}-{version}", tool.id));

            let downloaded = download(&asset, &archive_path, &progress).await;
            let unpacked = match downloaded {
                Ok(()) => {
                    let (archive_path, unpacked_dir) = (archive_path.clone(), unpacked_dir.clone());
                    let executable = tool.executable;
                    tokio::task::spawn_blocking(move || {
                        unpack(&archive_path, &unpacked_dir, &version_dir, executable)
                    })
                    .await
                    .map_err(text)
                    .and_then(|unpacked| unpacked)
                }
                Err(error) => Err(error),
            };
            let _ = fs::remove_file(&archive_path);
            let _ = fs::remove_dir_all(&unpacked_dir);
            unpacked?;
        }
        Ok(())
    }

    /// Removes an installed version, or what is left of a broken one.
    pub fn remove(&self, tool: &Tool, version: &str) -> Result<(), String> {
        remove_dir(&self.version_dir(tool, version)?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::{Cursor, Read};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    const TOOL: &Tool = &TOOLS[0];

    /// What the stand-in for GitHub answers to one request.
    #[derive(Clone)]
    struct Answer {
        status: u16,
        body: Vec<u8>,
        /// Announces the whole body but closes the connection halfway.
        cut_short: bool,
    }

    /// A stand-in for GitHub that answers each path with its queued answers, repeating the last one.
    struct FakeGithub {
        origin: String,
        answers: Arc<Mutex<HashMap<String, Vec<Answer>>>>,
    }

    impl FakeGithub {
        fn start() -> FakeGithub {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let answers: Arc<Mutex<HashMap<String, Vec<Answer>>>> = Arc::default();
            let served = answers.clone();
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut request = [0; 4096];
                    let length = stream.read(&mut request).unwrap();
                    let request = String::from_utf8_lossy(&request[..length]).into_owned();
                    let path = request.split(' ').nth(1).unwrap().to_string();
                    let answer = {
                        let mut served = served.lock().unwrap();
                        match served.get_mut(&path) {
                            Some(queue) if queue.len() > 1 => queue.remove(0),
                            Some(queue) => queue[0].clone(),
                            None => Answer {
                                status: 404,
                                body: Vec::new(),
                                cut_short: false,
                            },
                        }
                    };
                    let header = format!(
                        "HTTP/1.1 {} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        answer.status,
                        answer.body.len()
                    );
                    let sent = if answer.cut_short {
                        answer.body.len() / 2
                    } else {
                        answer.body.len()
                    };
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(&answer.body[..sent]);
                }
            });
            FakeGithub { origin, answers }
        }

        fn answer(&self, path: &str, answers: Vec<Answer>) {
            self.answers.lock().unwrap().insert(path.into(), answers);
        }

        fn ok(body: impl Into<Vec<u8>>) -> Answer {
            Answer {
                status: 200,
                body: body.into(),
                cut_short: false,
            }
        }

        /// Publishes releases, newest first, each with this computer's build answered by `downloads`,
        /// among a toolbox release and a release for another computer that must be ignored.
        fn publish(&self, releases: &[(&str, &[u8], Vec<Answer>)]) {
            let mut listed = vec![serde_json::json!({
                "tag_name": "pppsllc-toolbox-2026-12-12-7",
                "assets": [{
                    "name": "latest.json",
                    "browser_download_url": "",
                    "size": 0,
                    "digest": null,
                }],
            })];
            for (version, build, downloads) in releases {
                let tag = format!("{}{version}", TOOL.tag_prefix);
                let download_path = format!("/download/{version}.zip");
                let checksum: String = Sha256::digest(build)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                let release = serde_json::json!({
                    "tag_name": tag,
                    "target_commitish": format!("c0{}", version.replace('.', "")),
                    "assets": [{
                        "name": asset_name(TOOL),
                        "browser_download_url": format!("{}{download_path}", self.origin),
                        "size": build.len(),
                        "digest": format!("sha256:{checksum}"),
                    }],
                });
                self.answer(
                    &format!("/repos/{}/releases/tags/{tag}", TOOL.repository),
                    vec![FakeGithub::ok(release.to_string())],
                );
                self.answer(&download_path, downloads.clone());
                listed.push(release);
            }
            listed.push(serde_json::json!({
                "tag_name": format!("{}0.0.1", TOOL.tag_prefix),
                "assets": [{
                    "name": format!("{}-plan9-mips.zip", TOOL.id),
                    "browser_download_url": "",
                    "size": 0,
                    "digest": null,
                }],
            }));
            self.answer(
                &format!(
                    "/repos/{}/releases?per_page={RELEASES_PER_PAGE}&page=1",
                    TOOL.repository
                ),
                vec![FakeGithub::ok(serde_json::Value::from(listed).to_string())],
            );
        }
    }

    fn build(contents: &str) -> Vec<u8> {
        build_with(&[(TOOL.executable, contents)])
    }

    fn build_with(files: &[(&str, &str)]) -> Vec<u8> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in files {
            archive
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            archive.write_all(contents.as_bytes()).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    fn library(github: &FakeGithub, name: &str) -> Library {
        let data_dir =
            std::env::temp_dir().join(format!("pppsllc_toolbox_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&data_dir);
        Library {
            data_dir,
            api_origin: github.origin.clone(),
        }
    }

    fn install(library: &Library, version: &str) -> Result<(), String> {
        tauri::async_runtime::block_on(library.install(TOOL, version, |_, _| {}))
    }

    fn installed_build(library: &Library, version: &str) -> String {
        fs::read_to_string(library.executable(TOOL, version).unwrap()).unwrap()
    }

    fn staging_is_empty(library: &Library) -> bool {
        fs::read_dir(library.staging_dir()).map_or(true, |mut entries| entries.next().is_none())
    }

    #[test]
    fn rejects_version_names_that_are_unsafe_as_folders() {
        for version in [
            "", "current", ".", "..", "../v1", "v1/v2", "v1\\v2", "v1.", "v 1", "C:", "CON",
            "nul.zip", "COM1",
        ] {
            assert!(!is_version_name(version), "accepted {version:?}");
        }
        for version in ["v1", "1.2.3", "2026-11-12_b", "0.3.0+hotfix"] {
            assert!(is_version_name(version), "rejected {version:?}");
        }
    }

    #[test]
    fn asset_names_say_which_computer_they_are_for() {
        let name = asset_name(TOOL);
        assert!(name.starts_with("pppsllc-mozart-"), "{name}");
        assert!(
            name.ends_with(&format!("-{}.zip", std::env::consts::ARCH)),
            "{name}"
        );
    }

    #[test]
    fn installs_updates_and_keeps_older_versions() {
        let github = FakeGithub::start();
        let library = library(&github, "update");
        let (first, second) = (build("first"), build("second"));
        github.publish(&[("0.3.0", &first, vec![FakeGithub::ok(first.clone())])]);

        assert!(library.installed_versions(TOOL).is_empty());
        assert_eq!(library.current(TOOL), None);
        let available = tauri::async_runtime::block_on(library.available_versions(TOOL)).unwrap();
        assert_eq!(available, ["0.3.0"]);
        install(&library, "0.3.0").unwrap();
        assert_eq!(library.current(TOOL).as_deref(), Some("0.3.0"));

        github.publish(&[
            ("0.10.0", &second, vec![FakeGithub::ok(second.clone())]),
            ("0.3.0", &first, vec![FakeGithub::ok(first.clone())]),
        ]);
        let available = tauri::async_runtime::block_on(library.available_versions(TOOL)).unwrap();
        assert_eq!(available, ["0.10.0", "0.3.0"]);
        install(&library, "0.10.0").unwrap();

        assert_eq!(library.installed_versions(TOOL), ["0.10.0", "0.3.0"]);
        assert_eq!(library.current(TOOL).as_deref(), Some("0.10.0"));
        assert_eq!(installed_build(&library, "0.3.0"), "first");
        assert_eq!(installed_build(&library, "0.10.0"), "second");
        assert!(staging_is_empty(&library));

        install(&library, "0.3.0").unwrap();
        assert_eq!(library.current(TOOL).as_deref(), Some("0.3.0"));
        fs::remove_dir_all(&library.data_dir).unwrap();
    }

    #[test]
    fn installs_the_exact_build_that_saved_a_project() {
        let github = FakeGithub::start();
        let library = library(&github, "exact");
        let (old, new) = (build("old"), build("new"));
        github.publish(&[
            ("0.5.0", &new, vec![FakeGithub::ok(new.clone())]),
            ("0.4.1", &old, vec![FakeGithub::ok(old.clone())]),
        ]);
        install(&library, "0.5.0").unwrap();
        let install_build = |library: &Library, version: &str, commit: &str| {
            let build = SavedWith {
                version: version.into(),
                commit: commit.into(),
            };
            tauri::async_runtime::block_on(library.install_build(TOOL, &build, |_, _| {}))
        };

        // Development builds: another commit, uncommitted changes, a version never released.
        for (version, commit) in [
            ("0.4.1", "abcdef"),
            ("0.4.1", "c0041-dirty"),
            ("0.6.0", "abcdef"),
        ] {
            let error = install_build(&library, version, commit).unwrap_err();
            let commit = commit.trim_end_matches("-dirty");
            assert!(error.contains(commit), "{error}");
        }
        let error = install_build(&library, "0.4.1", "'; rm -rf '").unwrap_err();
        assert!(!error.contains("rm"), "{error}");
        assert!(install_build(&library, "../0.5.0", "c0050").is_err());
        assert_eq!(library.installed_versions(TOOL), ["0.5.0"]);

        install_build(&library, "0.4.1", "c0041").unwrap();
        assert_eq!(installed_build(&library, "0.4.1"), "old");
        // The version people chose for everything else stays.
        assert_eq!(library.current(TOOL).as_deref(), Some("0.5.0"));

        // Once installed it also works offline; what isn't installed doesn't.
        let offline = Library {
            data_dir: library.data_dir.clone(),
            api_origin: "http://127.0.0.1:1".into(),
        };
        install_build(&offline, "0.4.1", "c0041").unwrap();
        assert!(install_build(&offline, "0.4.0", "c0040").is_err());
        fs::remove_dir_all(&library.data_dir).unwrap();
    }

    #[test]
    fn retries_a_download_that_is_cut_short_or_damaged() {
        let github = FakeGithub::start();
        let library = library(&github, "retry");
        let good = build("good");
        let mut damaged = good.clone();
        damaged[10] ^= 0xff;
        let cut_short = Answer {
            cut_short: true,
            ..FakeGithub::ok(good.clone())
        };
        github.publish(&[(
            "1.0.0",
            &good,
            vec![
                cut_short,
                FakeGithub::ok(damaged),
                FakeGithub::ok(good.clone()),
            ],
        )]);

        install(&library, "1.0.0").unwrap();

        assert_eq!(installed_build(&library, "1.0.0"), "good");
        fs::remove_dir_all(&library.data_dir).unwrap();
    }

    #[test]
    fn a_failed_install_leaves_installed_versions_alone() {
        let github = FakeGithub::start();
        let library = library(&github, "failed");
        let (working, without_executable) = (build("working"), build_with(&[("readme.txt", "")]));
        let not_a_build = b"not a zip".to_vec();
        github.publish(&[("1.0.0", &working, vec![FakeGithub::ok(working.clone())])]);
        install(&library, "1.0.0").unwrap();

        let server_error = Answer {
            status: 500,
            ..FakeGithub::ok("")
        };
        github.publish(&[
            ("4.0.0", &working, vec![server_error]),
            (
                "3.0.0",
                &without_executable,
                vec![FakeGithub::ok(without_executable.clone())],
            ),
            (
                "2.0.0",
                &not_a_build,
                vec![FakeGithub::ok(not_a_build.clone())],
            ),
        ]);
        for version in ["2.0.0", "3.0.0", "4.0.0", "5.0.0", "../1.0.0", "0.0.1"] {
            assert!(install(&library, version).is_err(), "installed {version}");
        }

        assert_eq!(library.installed_versions(TOOL), ["1.0.0"]);
        assert_eq!(library.current(TOOL).as_deref(), Some("1.0.0"));
        assert_eq!(installed_build(&library, "1.0.0"), "working");
        assert!(staging_is_empty(&library));
        fs::remove_dir_all(&library.data_dir).unwrap();
    }

    #[test]
    fn replaces_a_broken_version_folder_and_removes_versions() {
        let github = FakeGithub::start();
        let library = library(&github, "repair");
        let good = build("good");
        github.publish(&[("1.0.0", &good, vec![FakeGithub::ok(good.clone())])]);
        let broken_dir = library.version_dir(TOOL, "1.0.0").unwrap();
        fs::create_dir_all(&broken_dir).unwrap();
        fs::write(broken_dir.join("leftover.txt"), "half a build").unwrap();
        fs::create_dir_all(library.staging_dir().join("pppsllc-mozart-1.0.0")).unwrap();

        assert!(library.installed_versions(TOOL).is_empty());
        install(&library, "1.0.0").unwrap();
        assert_eq!(installed_build(&library, "1.0.0"), "good");
        assert!(!broken_dir.join("leftover.txt").exists());

        library.remove(TOOL, "1.0.0").unwrap();
        library.remove(TOOL, "1.0.0").unwrap();
        assert!(library.installed_versions(TOOL).is_empty());
        assert_eq!(library.current(TOOL), None);
        fs::remove_dir_all(&library.data_dir).unwrap();
    }

    #[test]
    fn tools_keep_their_versions_apart() {
        let github = FakeGithub::start();
        let library = library(&github, "apart");
        let studio = build("studio");
        github.publish(&[("1.0.0", &studio, vec![FakeGithub::ok(studio.clone())])]);
        install(&library, "1.0.0").unwrap();

        let editor = &TOOLS[1];
        assert!(library.installed_versions(editor).is_empty());
        assert_eq!(library.current(editor), None);
        fs::remove_dir_all(&library.data_dir).unwrap();
    }

    /// Installs a real release zip (`PPPSLLC_TOOLBOX_TEST_ZIP`, made by the packaging scripts for
    /// this computer) into `PPPSLLC_TOOLBOX_TEST_DIR`, to try the extracted build by hand:
    /// `cargo test real_build -- --ignored`.
    #[test]
    #[ignore]
    fn installs_a_real_build() {
        let (Ok(zip), Ok(dir)) = (
            std::env::var("PPPSLLC_TOOLBOX_TEST_ZIP"),
            std::env::var("PPPSLLC_TOOLBOX_TEST_DIR"),
        ) else {
            panic!("set PPPSLLC_TOOLBOX_TEST_ZIP and PPPSLLC_TOOLBOX_TEST_DIR");
        };
        let tool = TOOLS
            .iter()
            .find(|tool| Path::new(&zip).file_name().unwrap().to_string_lossy() == asset_name(tool))
            .expect("the zip is named <tool>-<os>-<arch>.zip for this computer");
        let build = fs::read(&zip).unwrap();
        let github = FakeGithub::start();
        let checksum: String = Sha256::digest(&build)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let release = serde_json::json!({
            "tag_name": format!("{}1.0.0", tool.tag_prefix),
            "assets": [{
                "name": asset_name(tool),
                "browser_download_url": format!("{}/download", github.origin),
                "size": build.len(),
                "digest": format!("sha256:{checksum}"),
            }],
        });
        github.answer(
            &format!(
                "/repos/{}/releases/tags/{}1.0.0",
                tool.repository, tool.tag_prefix
            ),
            vec![FakeGithub::ok(release.to_string())],
        );
        github.answer("/download", vec![FakeGithub::ok(build)]);
        let library = Library {
            data_dir: PathBuf::from(dir),
            api_origin: github.origin.clone(),
        };
        tauri::async_runtime::block_on(library.install(tool, "1.0.0", |_, _| {})).unwrap();
        println!("{}", library.executable(tool, "1.0.0").unwrap().display());
    }

    #[test]
    fn sorts_installed_versions_by_their_numbers() {
        let github = FakeGithub::start();
        let library = library(&github, "sort");
        for version in ["0.9.0", "0.10.0", "0.2.0"] {
            let version_dir = library.version_dir(TOOL, version).unwrap();
            let executable = version_dir.join(TOOL.executable);
            fs::create_dir_all(executable.parent().unwrap()).unwrap();
            fs::write(executable, "").unwrap();
        }

        assert_eq!(
            library.installed_versions(TOOL),
            ["0.10.0", "0.9.0", "0.2.0"]
        );
        fs::remove_dir_all(&library.data_dir).unwrap();
    }
}
