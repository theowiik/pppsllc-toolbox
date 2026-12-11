//! Music Maker: a minimal FL Studio style digital audio workstation (DAW) for making music.
//! Part of the peter suite.

mod audio;
mod presets;
mod project;
mod sample;
mod ui;

use std::path::PathBuf;

use eframe::egui;

const USAGE: &str = "\
Usage:
  music-maker [SONG.json]

Opens the music maker with the demo song, or with a saved song.";

fn main() -> eframe::Result {
    let arg = std::env::args().nth(1);
    if matches!(arg.as_deref(), Some("-h" | "--help")) {
        println!("{USAGE}");
        return Ok(());
    }
    let path = arg.map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Music Maker")
            .with_app_id("music-maker")
            .with_inner_size([1480.0, 920.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "music-maker",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, path)))),
    )
}
