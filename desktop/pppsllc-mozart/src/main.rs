//! PPPSLLC Mozart: a minimal FL Studio style digital audio workstation (DAW) for making music.
//! By PPPSLLC; shares its look and code (`../common`) with PPPSLLC Kubrick.

// No console window behind the app on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod presets;
mod project;
mod sample;
mod ui;

use std::path::PathBuf;

use eframe::egui;

const USAGE: &str = "\
Usage:
  pppsllc-mozart [SONG.json]

Opens PPPSLLC Mozart with the demo song, or with a saved song.";

fn main() -> eframe::Result {
    let arg = std::env::args().nth(1);
    if matches!(arg.as_deref(), Some("-h" | "--help")) {
        println!("{USAGE}");
        return Ok(());
    }
    // Songs saved before the app was renamed from "music-maker".
    pppsllc_common::files::adopt_old_dir(
        &pppsllc_common::files::music_dir().join("music-maker"),
        &ui::projects_dir(),
    );
    let path = arg.map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PPPSLLC Mozart")
            .with_app_id("pppsllc-mozart")
            .with_inner_size([1480.0, 920.0])
            .with_min_inner_size([960.0, 600.0])
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "pppsllc-mozart",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, path)))),
    )
}

/// The app's icon for the title bar and task bar (`assets/icon.png`, drawn from
/// `packaging/icons`).
fn window_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default()
}
