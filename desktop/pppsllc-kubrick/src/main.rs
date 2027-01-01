//! A lightweight video editor whose projects are plain folders that sync between devices.
//! By PPPSLLC; shares its look and code (`../common`) with PPPSLLC Mozart.

// No console window behind the editor on Windows (`--export` attaches to the terminal).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod backup;
mod check;
mod decode;
mod effects;
mod engine;
mod export;
mod format;
mod library;
mod media;
mod model;
mod render;
#[cfg(test)]
mod testutil;
mod text;
mod ui;
mod upgrade;

use std::path::PathBuf;
use std::sync::atomic::Ordering;

const USAGE: &str = "\
Usage:
  pppsllc-kubrick [PROJECT.vproj | FOLDER]
  pppsllc-kubrick --export PROJECT.vproj OUTPUT [--codec NAME] [--quality high|standard|small] [--size WxH]
      [--range START-END]
  pppsllc-kubrick --check PROJECT.vproj
  pppsllc-kubrick --version

Opens the editor, optionally with a project. A folder opens the project inside it, or
becomes a project if it has none.
--export renders a project without opening a window; --range limits it to those timeline
frames. Codec names: h264, h265, av1,
prores, nvenc, hevc_nvenc, videotoolbox, amf, qsv (whichever this machine supports).
--check tells if a project opens and has all its files, without changing it.
--version names the exact build: version, commit, FFmpeg and system.";

fn main() {
    attach_console();
    // SVT-AV1 prints a banner on every encoder start unless told otherwise.
    if std::env::var_os("SVT_LOG").is_none() {
        // SAFETY: no other threads exist yet.
        unsafe { std::env::set_var("SVT_LOG", "1") };
    }
    decode::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return;
    }
    if args.iter().any(|a| a == "--version") {
        let build = format::SavedWith::current();
        println!(
            "PPPSLLC Kubrick {}\ncommit {}\nFFmpeg {}\n{}",
            build.version, build.commit, build.ffmpeg, build.platform
        );
        return;
    }
    if args.first().map(String::as_str) == Some("--check") {
        let Some(file) = args.get(1) else {
            eprintln!("{USAGE}");
            std::process::exit(1);
        };
        let report = check::check(&PathBuf::from(file));
        for line in &report.notes {
            println!("{line}");
        }
        for line in &report.problems {
            println!("! {line}");
        }
        std::process::exit(!report.problems.is_empty() as i32);
    }
    if args.first().map(String::as_str) == Some("--export") {
        std::process::exit(match cli_export(&args[1..]) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("error: {e:#}");
                1
            }
        });
    }

    let mut start = ui::StartOptions::default();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--screenshot" => start.screenshot = it.next().map(PathBuf::from),
            "--demo" => start.demo = true,
            "--show" => start.show = it.next(),
            "--config" => start.config_dir = it.next().map(PathBuf::from),
            _ => start.path = Some(PathBuf::from(a)),
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PPPSLLC Kubrick")
            .with_app_id("pppsllc-kubrick")
            .with_inner_size([1600.0, 940.0])
            .with_min_inner_size([960.0, 600.0])
            .with_drag_and_drop(true)
            .with_icon(window_icon()),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "pppsllc-kubrick",
        options,
        Box::new(|cc| Ok(Box::new(ui::EditorApp::new(cc, start)))),
    ) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// Release builds on Windows have no console of their own; borrow the terminal's when
/// started from one, so `--help` and `--export` can print.
fn attach_console() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

fn cli_export(args: &[String]) -> anyhow::Result<()> {
    use anyhow::{Context as _, anyhow};
    let mut positional = Vec::new();
    let mut codec = None;
    let mut quality = export::Quality::Standard;
    let mut size = None;
    let mut range = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--codec" => {
                let v = it.next().ok_or_else(|| anyhow!("--codec needs a value"))?;
                codec = Some(
                    export::VideoCodec::from_name(v).ok_or_else(|| anyhow!("unknown codec {v}"))?,
                );
            }
            "--quality" => {
                quality = match it.next().map(String::as_str) {
                    Some("high") => export::Quality::High,
                    Some("standard") => export::Quality::Standard,
                    Some("small") => export::Quality::Small,
                    other => return Err(anyhow!("unknown quality {other:?}")),
                }
            }
            "--size" => {
                let v = it.next().ok_or_else(|| anyhow!("--size needs WxH"))?;
                let (w, h) = v
                    .split_once('x')
                    .ok_or_else(|| anyhow!("--size needs WxH"))?;
                size = Some((w.parse()?, h.parse()?));
            }
            "--range" => {
                let v = it
                    .next()
                    .ok_or_else(|| anyhow!("--range needs START-END"))?;
                let (a, b) = v
                    .split_once('-')
                    .ok_or_else(|| anyhow!("--range needs START-END"))?;
                range = Some((a.parse()?, b.parse()?));
            }
            _ => positional.push(a.clone()),
        }
    }
    let [project_path, out] = positional.as_slice() else {
        return Err(anyhow!("{USAGE}"));
    };
    let mut project_path = PathBuf::from(project_path);
    if project_path.is_dir() {
        project_path = library::project_files_in(&project_path)
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("no project in {}", project_path.display()))?;
    }
    let project = model::Project::load(&project_path)
        .with_context(|| format!("reading {}", project_path.display()))?;
    for problem in &project.problems {
        eprintln!("warning: {problem}");
    }
    let codec = match codec {
        Some(c) => c,
        None => *export::detect_codecs()
            .iter()
            .find(|c| !c.is_hardware())
            .ok_or_else(|| anyhow!("this FFmpeg build has no usable video encoder"))?,
    };
    let (w, h) = size.unwrap_or((project.settings.width, project.settings.height));
    let settings = export::ExportSettings {
        path: PathBuf::from(out),
        codec,
        quality,
        width: w,
        height: h,
        range: range.unwrap_or_else(|| project.render_range(false)),
        audio: true,
    };
    let total = (settings.range.1 - settings.range.0).max(0) as u64;
    let progress = std::sync::Arc::new(export::ExportProgress::new(total));
    let p = progress.clone();
    let ticker = std::thread::spawn(move || {
        while p.is_running() {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let d = p.done.load(Ordering::Relaxed);
            eprint!("\r{d}/{} frames", p.total);
        }
    });
    let result = export::run(&project, &settings, &progress);
    *progress.status.lock() = export::ExportStatus::Cancelled;
    let _ = ticker.join();
    result?;
    let secs = progress.started.elapsed().as_secs_f64();
    eprintln!(
        "\rExported {total} frames to {out} in {secs:.1} s ({:.0} fps) with {}",
        total as f64 / secs.max(0.001),
        codec.label()
    );
    Ok(())
}

/// The app's icon for the title bar and task bar (`assets/icon.png`, drawn from
/// `packaging/icons`).
fn window_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default()
}
