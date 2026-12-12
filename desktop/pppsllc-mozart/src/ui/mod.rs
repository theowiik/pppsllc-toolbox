//! The GUI: a playlist in the middle, with the channel rack, piano roll, mixer and
//! instrument windows floating on top, as in FL Studio.

mod browser;
mod channel_rack;
mod instrument;
mod mixer;
mod piano_roll;
mod playlist;
pub mod widgets;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;

use eframe::egui::{
    self, Align, Color32, Event, Key, Layout, Modal, RichText, Sense, Ui, ViewportCommand, pos2,
    vec2,
};

use crate::audio::engine::MAX_CHANNEL_METERS;
use crate::audio::{AudioHandle, Command, PlayMode, Shared};
use crate::project::*;
use crate::sample::{SampleData, is_audio_file};
use pppsllc_common::files::sanitize_file_name;
use pppsllc_common::theme::{BUTTON, PANEL_DARK};
use pppsllc_common::widgets::{
    TransportIcon, hmeter, menu_item, menu_item_enabled, shortcuts_grid, transport_button,
    window_title,
};
use widgets::*;

const UNDO_LIMIT: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    None,
    Playlist,
    Rack,
    PianoRoll,
    Mixer,
}

/// Keyboard commands that act on the focused editor.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EditCommand {
    Delete,
    SelectAll,
    Deselect,
    Duplicate,
    Quantize,
    Copy,
    Cut,
    Paste,
    /// Move the selection by steps (x, as snap units) and keys (y).
    Nudge(i32, i32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PathKind {
    Open,
    SaveAs,
    Export,
}

enum Pending {
    New,
    Demo,
    Open(PathBuf),
    Quit,
}

enum Dialog {
    Record {
        inputs: Vec<crate::audio::recording::Input>,
        selected: usize,
        mono: Option<usize>,
        channels: Result<usize, String>,
        error: Option<String>,
    },
    Path {
        kind: PathKind,
        text: String,
        error: Option<String>,
    },
    Discard(Pending),
    Help,
}

struct ExportJob {
    path: PathBuf,
    progress: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
    handle: Option<JoinHandle<Result<(), String>>>,
}

struct Levels {
    mixer: [[f32; 2]; MIXER_TRACKS],
    channels: Vec<f32>,
}

pub struct App {
    pub project: Project,
    /// The project as it was at the end of the last frame, to detect changes.
    last: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    /// While a mouse button is held, all changes are one undo step.
    undo_locked: bool,
    pending_send: bool,
    audio: AudioHandle,
    recording: Option<crate::audio::recording::Recording>,
    path: Option<PathBuf>,
    modified: bool,
    title: String,

    mode: PlayMode,
    pattern: Id,
    channel: Id,
    metronome: bool,
    sent: (PlayMode, Id, bool),
    playing: bool,
    position: f64,

    show_rack: bool,
    show_piano: bool,
    show_mixer: bool,
    show_browser: bool,
    instrument_windows: Vec<Id>,
    focus: Focus,

    rack: channel_rack::RackState,
    piano: piano_roll::PianoState,
    playlist: playlist::PlaylistState,
    mixer: mixer::MixerState,
    browser: browser::BrowserState,

    typing_keyboard: bool,
    octave: i32,
    held: Vec<(Key, Id, u8)>,
    preview: Option<(Id, u8)>,

    dialog: Option<Dialog>,
    allow_close: bool,
    status: String,
    export: Option<ExportJob>,
    levels: Levels,
    ctx: egui::Context,
}

/// Where songs are saved by default: `pppsllc-mozart` in the music folder, on every OS.
pub fn projects_dir() -> PathBuf {
    pppsllc_common::files::music_dir().join("pppsllc-mozart")
}

pub fn home_dir() -> PathBuf {
    pppsllc_common::files::home_dir()
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Self {
        setup_theme(&cc.egui_ctx);
        let mut status = "Space plays, F6/F7/F9 open the channel rack, piano roll and mixer. Right-click deletes.".to_string();
        let (project, path) = match path {
            Some(p) => match Project::load(&p) {
                Ok((project, errors)) => {
                    if !errors.is_empty() {
                        status = errors.join("; ");
                    }
                    (project, Some(p))
                }
                Err(e) => {
                    status = e;
                    (Project::demo(), None)
                }
            },
            None => (Project::demo(), None),
        };
        let audio = AudioHandle::start(&project);
        if !audio.is_running() {
            status = audio.status.clone();
        }
        let pattern = project.patterns[0].id;
        let channel = project.channels.first().map(|c| c.id).unwrap_or(0);
        let app = App {
            last: project.clone(),
            project,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_locked: false,
            pending_send: false,
            audio,
            recording: None,
            path,
            modified: false,
            title: String::new(),
            mode: PlayMode::Song,
            pattern,
            channel,
            metronome: false,
            sent: (PlayMode::Song, pattern, false),
            playing: false,
            position: 0.0,
            show_rack: true,
            show_piano: false,
            show_mixer: false,
            show_browser: true,
            instrument_windows: Vec::new(),
            focus: Focus::None,
            rack: Default::default(),
            piano: Default::default(),
            playlist: Default::default(),
            mixer: Default::default(),
            browser: browser::BrowserState::new(),
            typing_keyboard: true,
            octave: 5,
            held: Vec::new(),
            preview: None,
            dialog: None,
            allow_close: false,
            status,
            export: None,
            levels: Levels {
                mixer: [[0.0; 2]; MIXER_TRACKS],
                channels: vec![0.0; MAX_CHANNEL_METERS],
            },
            ctx: cc.egui_ctx.clone(),
        };
        app.audio.send(Command::SetMode(app.mode));
        app.audio.send(Command::SetPattern(app.pattern));
        app
    }

    pub fn set_status(&mut self, text: impl Into<String>) {
        self.status = text.into();
    }

    fn send_project(&mut self) {
        if self.audio.is_running() {
            self.pending_send = !self
                .audio
                .send(Command::Project(Box::new(self.project.clone())));
        }
    }

    /// Replaces the whole project (open, new, undo) without making an undo step.
    fn replace_project(&mut self, project: Project) {
        self.project = project;
        self.last = self.project.clone();
        self.send_project();
        self.validate_selection();
        self.piano.clear_selection();
        self.playlist.clear_selection();
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            let current = std::mem::replace(&mut self.project, prev);
            self.redo.push(current);
            let p = self.project.clone();
            self.replace_project(p);
            self.modified = true;
            self.set_status("Undo");
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let current = std::mem::replace(&mut self.project, next);
            self.undo.push(current);
            let p = self.project.clone();
            self.replace_project(p);
            self.modified = true;
            self.set_status("Redo");
        }
    }

    /// Detects edits made this frame: records undo, marks the file modified and sends
    /// the new project to the audio thread.
    fn sync_project(&mut self, ctx: &egui::Context) {
        let hold = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input();
        if self.project != self.last {
            if !self.undo_locked {
                self.undo.push(self.last.clone());
                if self.undo.len() > UNDO_LIMIT {
                    self.undo.remove(0);
                }
                self.redo.clear();
            }
            self.last = self.project.clone();
            self.modified = true;
            self.send_project();
            if hold {
                self.undo_locked = true;
            }
        } else if self.pending_send {
            self.send_project();
        }
        if !hold {
            self.undo_locked = false;
        }
    }

    fn sync_transport(&mut self) {
        let now = (self.mode, self.pattern, self.metronome);
        if now.0 != self.sent.0 {
            self.audio.send(Command::SetMode(now.0));
        }
        if now.1 != self.sent.1 {
            self.audio.send(Command::SetPattern(now.1));
        }
        if now.2 != self.sent.2 {
            self.audio.send(Command::SetMetronome(now.2));
        }
        self.sent = now;
    }

    fn validate_selection(&mut self) {
        if self.project.pattern(self.pattern).is_none() {
            self.pattern = self.project.patterns[0].id;
        }
        if self.project.channel(self.channel).is_none() {
            self.channel = self.project.channels.first().map(|c| c.id).unwrap_or(0);
        }
        let project = &self.project;
        self.instrument_windows
            .retain(|id| project.channel(*id).is_some());
    }

    fn read_engine_state(&mut self, ctx: &egui::Context) {
        let shared = &self.audio.shared;
        self.playing = shared.playing.load(Ordering::Relaxed);
        self.position = shared.position();
        let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1);
        // Meters fall by about 26 dB per second.
        let fall = 10f32.powf(-1.3 * dt);
        for (level, peak) in self.levels.mixer.iter_mut().zip(&shared.mixer_peaks) {
            for c in 0..2 {
                level[c] = (level[c] * fall).max(Shared::take_peak(&peak[c]));
            }
        }
        for (level, peak) in self.levels.channels.iter_mut().zip(&shared.channel_peaks) {
            *level = (*level * fall).max(Shared::take_peak(peak));
        }
    }

    fn levels_active(&self) -> bool {
        self.levels.mixer.iter().any(|l| l[0] > 1e-3 || l[1] > 1e-3)
    }

    pub fn toggle_play(&mut self) {
        if self.playing {
            self.audio.send(Command::Stop);
        } else {
            self.audio.send(Command::Play);
        }
    }

    pub fn stop(&mut self) {
        self.audio.send(Command::Stop);
        if !self.playing {
            // Stop while stopped rewinds to the start.
            self.audio.send(Command::Seek(0.0));
        }
    }

    pub fn seek(&mut self, tick: f64) {
        self.audio.send(Command::Seek(tick.max(0.0)));
    }

    /// Starts a note from the GUI (piano keys, step clicks); stops the previous one.
    pub fn preview_on(&mut self, channel: Id, key: u8, vel: f32) {
        if self.preview == Some((channel, key)) {
            return;
        }
        self.preview_off();
        self.audio.send(Command::NoteOn { channel, key, vel });
        self.preview = Some((channel, key));
    }

    pub fn preview_off(&mut self) {
        if let Some((channel, key)) = self.preview.take() {
            self.audio.send(Command::NoteOff { channel, key });
        }
    }

    pub fn toggle_instrument(&mut self, id: Id) {
        if let Some(i) = self.instrument_windows.iter().position(|w| *w == id) {
            self.instrument_windows.remove(i);
        } else {
            self.instrument_windows.push(id);
        }
    }

    pub fn open_piano_roll(&mut self, channel: Id) {
        self.channel = channel;
        self.show_piano = true;
        self.piano.reveal = true;
        self.focus = Focus::PianoRoll;
    }

    pub fn add_channel(&mut self, kind: InstrumentKind) -> Id {
        let id = self
            .project
            .add_channel(kind.default_instrument(), kind.name());
        self.channel = id;
        self.set_status(format!("Added {}", kind.name()));
        id
    }

    /// Adds a sampler channel playing `path`.
    pub fn add_sample_channel(&mut self, path: &Path) {
        match self.browser.load_sample(path) {
            Ok(sample) => {
                let name = sample.name.clone();
                let params = SamplerParams {
                    path: Some(path.to_path_buf()),
                    sample: Some(SampleRef(sample)),
                    ..Default::default()
                };
                let id = self.project.add_channel(Instrument::Sampler(params), &name);
                self.channel = id;
                self.set_status(format!("Added sample {name}"));
            }
            Err(e) => self.set_status(e),
        }
    }

    /// Makes `channel` a sampler playing `path`.
    pub fn load_sample_into(&mut self, channel: Id, path: &Path) {
        match self.browser.load_sample(path) {
            Ok(sample) => {
                let name = sample.name.clone();
                if let Some(ch) = self.project.channel_mut(channel) {
                    let mut params = match &ch.instrument {
                        Instrument::Sampler(p) => p.clone(),
                        _ => SamplerParams::default(),
                    };
                    params.path = Some(path.to_path_buf());
                    params.sample = Some(SampleRef(sample));
                    ch.instrument = Instrument::Sampler(params);
                    ch.name = name.clone();
                }
                self.set_status(format!("Loaded {name}"));
            }
            Err(e) => self.set_status(e),
        }
    }

    pub fn preview_sample(&mut self, path: &Path) {
        match self.browser.load_sample(path) {
            Ok(sample) => {
                self.set_status(format!(
                    "{} · {:.2} s · {} Hz",
                    sample.name,
                    sample.duration_secs(),
                    sample.sample_rate
                ));
                self.audio.send(Command::PreviewSample(sample));
            }
            Err(e) => self.set_status(e),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Files

    fn file_name(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => self.project.name.clone(),
        }
    }

    fn default_path(&self, ext: &str) -> String {
        let base = match &self.path {
            Some(p) => p.with_extension(ext),
            None => {
                projects_dir().join(format!("{}.{ext}", sanitize_file_name(&self.project.name)))
            }
        };
        base.to_string_lossy().into_owned()
    }

    fn save(&mut self) {
        match self.path.clone() {
            Some(path) => self.save_to(&path),
            None => self.open_path_dialog(PathKind::SaveAs),
        }
    }

    fn save_to(&mut self, path: &Path) {
        if let Some(stem) = path.file_stem() {
            let stem = stem.to_string_lossy().into_owned();
            if self.project.name != stem {
                self.project.name = stem;
            }
        }
        match self.project.save(path) {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.modified = false;
                // The rename above is part of the save, not an edit.
                self.last = self.project.clone();
                self.send_project();
                self.browser.refresh();
                self.set_status(format!("Saved {}", path.display()));
            }
            Err(e) => self.set_status(format!("Save failed: {e}")),
        }
    }

    fn open_path_dialog(&mut self, kind: PathKind) {
        let text = match kind {
            PathKind::Open => projects_dir().to_string_lossy().into_owned() + "/",
            PathKind::SaveAs => self.default_path("json"),
            PathKind::Export => self.default_path("wav"),
        };
        self.dialog = Some(Dialog::Path {
            kind,
            text,
            error: None,
        });
    }

    /// Runs `action` now, or asks first if there are unsaved changes.
    fn request(&mut self, action: Pending) {
        if self.modified {
            self.dialog = Some(Dialog::Discard(action));
        } else {
            self.run(action);
        }
    }

    fn run(&mut self, action: Pending) {
        match action {
            Pending::New => {
                self.stop_transport();
                self.replace_project(Project::empty());
                self.path = None;
                self.modified = false;
                self.undo.clear();
                self.redo.clear();
                self.set_status("New project");
            }
            Pending::Demo => {
                self.stop_transport();
                self.replace_project(Project::demo());
                self.path = None;
                self.modified = false;
                self.undo.clear();
                self.redo.clear();
                self.set_status("Demo song loaded");
            }
            Pending::Open(path) => self.open(&path),
            Pending::Quit => {
                self.allow_close = true;
                self.export_cancel();
            }
        }
    }

    fn stop_transport(&mut self) {
        self.audio.send(Command::Stop);
        self.audio.send(Command::Seek(0.0));
        self.audio.send(Command::AllNotesOff);
    }

    fn open(&mut self, path: &Path) {
        match Project::load(path) {
            Ok((project, errors)) => {
                self.stop_transport();
                self.replace_project(project);
                self.path = Some(path.to_path_buf());
                self.modified = false;
                self.undo.clear();
                self.redo.clear();
                self.instrument_windows.clear();
                if errors.is_empty() {
                    self.set_status(format!("Opened {}", path.display()));
                } else {
                    self.set_status(format!("Opened with errors: {}", errors.join("; ")));
                }
            }
            Err(e) => self.set_status(format!("Open failed: {e}")),
        }
    }

    fn start_export(&mut self, path: PathBuf) {
        if self.project.playlist.clips.is_empty() {
            self.set_status("Nothing to export: the playlist is empty");
            return;
        }
        let progress = Arc::new(AtomicU32::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let project = self.project.clone();
        let sr = self.audio.sample_rate.max(44_100);
        let (p, c, out) = (progress.clone(), cancel.clone(), path.clone());
        let handle =
            std::thread::spawn(move || crate::audio::render::export_wav(project, &out, sr, &p, &c));
        self.export = Some(ExportJob {
            path,
            progress,
            cancel,
            handle: Some(handle),
        });
    }

    fn export_cancel(&mut self) {
        if let Some(job) = &self.export {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn poll_export(&mut self) {
        let Some(job) = &mut self.export else {
            return;
        };
        if job.handle.as_ref().is_some_and(|h| h.is_finished()) {
            let result = job.handle.take().unwrap().join();
            let path = job.path.clone();
            self.export = None;
            match result {
                Ok(Ok(())) => self.set_status(format!("Exported {}", path.display())),
                Ok(Err(e)) => self.set_status(format!("Export failed: {e}")),
                Err(_) => self.set_status("Export crashed"),
            }
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.modified {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Discard(Pending::Quit));
        }
        if self.allow_close && self.export.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        for path in files {
            if is_audio_file(&path) {
                self.add_sample_channel(&path);
            } else if path.extension().is_some_and(|e| e == "json") {
                self.request(Pending::Open(path));
            }
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = window_title(&self.file_name(), self.modified, "PPPSLLC Mozart");
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    // -----------------------------------------------------------------------------------------
    // Keyboard

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let (events, focused) = ctx.input(|i| (i.events.clone(), i.focused));
        if !focused {
            self.release_held_keys();
        }
        for ev in events {
            match ev {
                Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers,
                    ..
                } => {
                    let pkey = physical_key.unwrap_or(key);
                    if !pressed {
                        if let Some(i) = self.held.iter().position(|(k, _, _)| *k == pkey) {
                            let (_, channel, note) = self.held.remove(i);
                            self.audio.send(Command::NoteOff { channel, key: note });
                        }
                        continue;
                    }
                    if typing
                        || repeat
                            && !matches!(
                                key,
                                Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
                            )
                    {
                        continue;
                    }
                    if self.dialog.is_some() {
                        if key == Key::Escape {
                            self.dialog = None;
                        }
                        continue;
                    }
                    if modifiers.command {
                        match key {
                            Key::Z if modifiers.shift => self.redo(),
                            Key::Z => self.undo(),
                            Key::Y => self.redo(),
                            Key::S if modifiers.shift => self.open_path_dialog(PathKind::SaveAs),
                            Key::S => self.save(),
                            Key::O => self.open_path_dialog(PathKind::Open),
                            Key::N => self.request(Pending::New),
                            Key::R => self.open_path_dialog(PathKind::Export),
                            Key::A => self.edit(EditCommand::SelectAll),
                            Key::D => self.edit(EditCommand::Deselect),
                            Key::B => self.edit(EditCommand::Duplicate),
                            Key::Q => self.edit(EditCommand::Quantize),
                            _ => {}
                        }
                        continue;
                    }
                    let big = modifiers.shift;
                    match key {
                        Key::Space => self.toggle_play(),
                        Key::F5 => self.focus = Focus::Playlist,
                        Key::F6 => self.show_rack = !self.show_rack,
                        Key::F7 => self.show_piano = !self.show_piano,
                        Key::F8 => self.show_browser = !self.show_browser,
                        Key::F9 => self.show_mixer = !self.show_mixer,
                        Key::F1 => self.dialog = Some(Dialog::Help),
                        Key::Delete | Key::Backspace => self.edit(EditCommand::Delete),
                        Key::Escape => self.edit(EditCommand::Deselect),
                        Key::ArrowUp => self.edit(EditCommand::Nudge(0, if big { 12 } else { 1 })),
                        Key::ArrowDown => {
                            self.edit(EditCommand::Nudge(0, if big { -12 } else { -1 }))
                        }
                        Key::ArrowLeft => {
                            self.edit(EditCommand::Nudge(if big { -4 } else { -1 }, 0))
                        }
                        Key::ArrowRight => {
                            self.edit(EditCommand::Nudge(if big { 4 } else { 1 }, 0))
                        }
                        _ => {
                            if self.typing_keyboard
                                && !modifiers.alt
                                && let Some(semi) = typing_key_semitone(pkey)
                                && !self.held.iter().any(|(k, _, _)| *k == pkey)
                            {
                                let note = (self.octave * 12 + semi).clamp(0, 127) as u8;
                                let channel = self.channel;
                                self.audio.send(Command::NoteOn {
                                    channel,
                                    key: note,
                                    vel: DEFAULT_VELOCITY,
                                });
                                self.held.push((pkey, channel, note));
                            }
                        }
                    }
                }
                Event::Copy if !typing => self.edit(EditCommand::Copy),
                Event::Cut if !typing => self.edit(EditCommand::Cut),
                Event::Paste(_) if !typing => self.edit(EditCommand::Paste),
                _ => {}
            }
        }
    }

    fn release_held_keys(&mut self) {
        for (_, channel, key) in std::mem::take(&mut self.held) {
            self.audio.send(Command::NoteOff { channel, key });
        }
    }

    fn edit(&mut self, cmd: EditCommand) {
        match self.focus {
            Focus::PianoRoll => self.piano_command(cmd),
            Focus::Playlist => self.playlist_command(cmd),
            Focus::Rack if cmd == EditCommand::Delete => {
                let id = self.channel;
                if self.project.channels.len() > 1 {
                    self.project.remove_channel(id);
                    self.validate_selection();
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------------------------
    // Top bars

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if menu_item(ui, "New", "Ctrl+N") {
                    self.request(Pending::New);
                }
                if menu_item(ui, "Open Demo Song", "") {
                    self.request(Pending::Demo);
                }
                if menu_item(ui, "Open…", "Ctrl+O") {
                    self.open_path_dialog(PathKind::Open);
                }
                ui.separator();
                if menu_item(ui, "Save", "Ctrl+S") {
                    self.save();
                }
                if menu_item(ui, "Save As…", "Ctrl+Shift+S") {
                    self.open_path_dialog(PathKind::SaveAs);
                }
                ui.separator();
                if menu_item(ui, "Export WAV…", "Ctrl+R") {
                    self.open_path_dialog(PathKind::Export);
                }
                ui.separator();
                if menu_item(ui, "Quit", "") {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if menu_item_enabled(ui, !self.undo.is_empty(), "Undo", "Ctrl+Z") {
                    self.undo();
                }
                if menu_item_enabled(ui, !self.redo.is_empty(), "Redo", "Ctrl+Y") {
                    self.redo();
                }
            });
            ui.menu_button("Add", |ui| {
                for kind in InstrumentKind::ALL {
                    if ui
                        .button(kind.name())
                        .on_hover_text(kind.description())
                        .clicked()
                    {
                        self.add_channel(kind);
                        self.show_rack = true;
                    }
                }
            });
            ui.menu_button("View", |ui| {
                ui.checkbox(&mut self.show_rack, "Channel Rack (F6)");
                ui.checkbox(&mut self.show_piano, "Piano Roll (F7)");
                ui.checkbox(&mut self.show_browser, "Browser (F8)");
                ui.checkbox(&mut self.show_mixer, "Mixer (F9)");
            });
            ui.menu_button("Options", |ui| {
                ui.checkbox(&mut self.typing_keyboard, "Typing Keyboard to Piano");
                ui.checkbox(&mut self.metronome, "Metronome");
            });
            ui.menu_button("Help", |ui| {
                if menu_item(ui, "Keyboard and Mouse", "F1") {
                    self.dialog = Some(Dialog::Help);
                }
            });
        });
    }

    fn transport_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui
                .button("Rec…")
                .on_hover_text("Choose an audio input before recording")
                .clicked()
            {
                match crate::audio::recording::inputs() {
                    Ok(inputs) => {
                        let channels = inputs[0].channels();
                        self.dialog = Some(Dialog::Record {
                            inputs,
                            selected: 0,
                            mono: None,
                            channels,
                            error: None,
                        });
                    }
                    Err(e) => self.set_status(e),
                }
            }
            // PAT / SONG
            for (mode, label) in [(PlayMode::Pattern, "PAT"), (PlayMode::Song, "SONG")] {
                let on = self.mode == mode;
                let button = egui::Button::new(RichText::new(label).strong().color(if on {
                    Color32::BLACK
                } else {
                    TEXT
                }))
                .fill(if on { ACCENT } else { BUTTON })
                .min_size(vec2(44.0, 24.0));
                if ui
                    .add(button)
                    .on_hover_text("Play the current pattern or the whole song")
                    .clicked()
                {
                    self.mode = mode;
                }
            }
            if transport_button(ui, TransportIcon::Play, self.playing)
                .on_hover_text("Play / stop (Space)")
                .clicked()
            {
                self.toggle_play();
            }
            if transport_button(ui, TransportIcon::Stop, false)
                .on_hover_text("Stop")
                .clicked()
            {
                self.stop();
            }
            if transport_button(ui, TransportIcon::Metronome, self.metronome)
                .on_hover_text("Metronome")
                .clicked()
            {
                self.metronome = !self.metronome;
            }

            ui.separator();
            ui.label(RichText::new("BPM").color(TEXT_DIM));
            ui.add(
                egui::DragValue::new(&mut self.project.bpm)
                    .range(40.0..=300.0)
                    .speed(0.2)
                    .fixed_decimals(1),
            );
            self.time_display(ui);

            ui.separator();
            ui.label(RichText::new("Pattern").color(TEXT_DIM));
            self.pattern_picker(ui);

            ui.separator();
            let mut vol = self.project.mixer[0].volume;
            if ui
                .add(
                    Knob::new(&mut vol, 0.0, 1.0, FADER_UNITY)
                        .small()
                        .format(|v| fmt_db(gain_to_db(fader_gain(v)))),
                )
                .changed()
            {
                self.project.mixer[0].volume = vol;
            }
            let peak = self.levels.mixer[0][0].max(self.levels.mixer[0][1]);
            let (r, _) = ui.allocate_exact_size(vec2(60.0, 10.0), Sense::hover());
            hmeter(ui, r, peak);

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.toggle_value(&mut self.show_mixer, "Mixer")
                    .on_hover_text("F9");
                ui.toggle_value(&mut self.show_piano, "Piano roll")
                    .on_hover_text("F7");
                ui.toggle_value(&mut self.show_rack, "Channel rack")
                    .on_hover_text("F6");
                ui.toggle_value(&mut self.show_browser, "Browser")
                    .on_hover_text("F8");
                ui.separator();
                let cpu = f32::from_bits(self.audio.shared.cpu.load(Ordering::Relaxed));
                ui.label(
                    RichText::new(format!("CPU {:>3.0}%", cpu * 100.0))
                        .monospace()
                        .color(TEXT_DIM),
                );
            });
        });
    }

    fn time_display(&mut self, ui: &mut Ui) {
        let ticks = self.position.max(0.0) as u64;
        let bar = ticks / BAR as u64 + 1;
        let beat = ticks % BAR as u64 / PPQ as u64 + 1;
        let step = ticks % PPQ as u64 / STEP as u64 + 1;
        let text = format!("{bar:3}:{beat:02}:{step:02}");
        egui::Frame::new()
            .fill(PANEL_DARK)
            .corner_radius(3)
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(text)
                        .monospace()
                        .size(16.0)
                        .color(if self.playing { PLAYHEAD } else { ACCENT }),
                );
            })
            .response
            .on_hover_text("Bar : beat : step");
    }

    fn pattern_picker(&mut self, ui: &mut Ui) {
        let index = self
            .project
            .patterns
            .iter()
            .position(|p| p.id == self.pattern)
            .unwrap_or(0);
        if ui.small_button("<").clicked() && index > 0 {
            self.pattern = self.project.patterns[index - 1].id;
        }
        let current = &self.project.patterns[index];
        egui::ComboBox::from_id_salt("pattern_picker")
            .width(130.0)
            .selected_text(RichText::new(&current.name).color(rgb(current.color)))
            .show_ui(ui, |ui| {
                for p in &self.project.patterns {
                    ui.selectable_value(
                        &mut self.pattern,
                        p.id,
                        RichText::new(&p.name).color(rgb(p.color)),
                    );
                }
            });
        if ui.small_button(">").clicked() {
            if index + 1 < self.project.patterns.len() {
                self.pattern = self.project.patterns[index + 1].id;
            } else if !self.project.patterns[index].is_empty() {
                // Like FL Studio: stepping past the last pattern makes a new one.
                self.pattern = self.project.add_pattern();
            }
        }
        if ui.small_button("+").on_hover_text("New pattern").clicked() {
            self.pattern = self.project.add_pattern();
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&self.status).color(TEXT_DIM));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(&self.audio.status).color(TEXT_DIM).small());
                ui.separator();
                if self.typing_keyboard {
                    if ui.small_button("+").clicked() {
                        self.octave = (self.octave + 1).min(9);
                    }
                    ui.label(
                        RichText::new(format!("Keyboard: Z = C{}", self.octave))
                            .color(TEXT_DIM)
                            .small(),
                    );
                    if ui.small_button("-").clicked() {
                        self.octave = (self.octave - 1).max(0);
                    }
                }
                if let Some(job) = &self.export {
                    let p = f32::from_bits(job.progress.load(Ordering::Relaxed));
                    if ui.small_button("Cancel").clicked() {
                        job.cancel.store(true, Ordering::Relaxed);
                    }
                    ui.add(
                        egui::ProgressBar::new(p)
                            .desired_width(120.0)
                            .text(format!("Export {:.0}%", p * 100.0)),
                    );
                }
            });
        });
    }

    // -----------------------------------------------------------------------------------------
    // Windows and dialogs

    fn windows(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let left = if self.show_browser { 250.0 } else { 20.0 };

        if self.show_rack {
            let mut open = true;
            egui::Window::new("Channel rack")
                .id(egui::Id::unique("rack_window"))
                .open(&mut open)
                .default_pos(pos2(screen.left() + left + 30.0, screen.top() + 110.0))
                .default_width(700.0)
                .vscroll(false)
                .show(ctx, |ui| self.channel_rack(ui));
            self.show_rack &= open;
        }
        if self.show_piano {
            let mut open = true;
            let title = match self.project.channel(self.channel) {
                Some(c) => format!("Piano roll - {}", c.name),
                None => "Piano roll".into(),
            };
            egui::Window::new(title)
                .id(egui::Id::unique("piano_window"))
                .open(&mut open)
                .default_pos(pos2(screen.left() + left + 120.0, screen.top() + 170.0))
                .default_size([920.0, 520.0])
                .min_size([420.0, 260.0])
                .vscroll(false)
                .hscroll(false)
                .show(ctx, |ui| self.piano_roll(ui));
            if !open {
                self.show_piano = false;
                self.preview_off();
            }
        }
        if self.show_mixer {
            let mut open = true;
            egui::Window::new("Mixer")
                .id(egui::Id::unique("mixer_window"))
                .open(&mut open)
                .default_pos(pos2(screen.left() + left + 60.0, screen.bottom() - 420.0))
                .default_size([1060.0, 360.0])
                .vscroll(false)
                .show(ctx, |ui| self.mixer_window(ui));
            self.show_mixer &= open;
        }
        let windows = self.instrument_windows.clone();
        for (i, id) in windows.into_iter().enumerate() {
            let Some(ch) = self.project.channel(id) else {
                continue;
            };
            let mut open = true;
            let title = format!("{} ({})", ch.name, ch.instrument.kind().name());
            egui::Window::new(title)
                .id(egui::Id::unique(("instrument_window", id)))
                .open(&mut open)
                .default_pos(pos2(
                    screen.center().x - 200.0 + i as f32 * 24.0,
                    screen.top() + 120.0 + i as f32 * 24.0,
                ))
                .resizable(false)
                .show(ctx, |ui| self.instrument_window(ui, id));
            if !open {
                self.instrument_windows.retain(|w| *w != id);
            }
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        let mut action: Option<DialogAction> = None;
        let response = Modal::new(egui::Id::unique("dialog")).show(ctx, |ui| {
            ui.set_width(460.0);
            match &mut dialog {
                Dialog::Record {
                    inputs,
                    selected,
                    mono,
                    channels,
                    error,
                } => {
                    ui.heading("Record audio");
                    ui.label("Input device");
                    let previous = *selected;
                    egui::ComboBox::from_id_salt("record_device")
                        .width(ui.available_width())
                        .selected_text(&inputs[*selected].name)
                        .show_ui(ui, |ui| {
                            for (i, input) in inputs.iter().enumerate() {
                                ui.selectable_value(selected, i, &input.name);
                            }
                        });
                    let input = &inputs[*selected];
                    if *selected != previous {
                        *channels = input.channels();
                        *mono = None;
                        *error = None;
                    }
                    match channels {
                        Ok(n) if *n > 1 => {
                            ui.label("Input channels");
                            egui::ComboBox::from_id_salt("record_channels")
                                .selected_text(mono.map_or_else(
                                    || "Stereo 1 + 2".into(),
                                    |i| format!("Mono {}", i + 1),
                                ))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(mono, None, "Stereo 1 + 2");
                                    for i in 0..*n {
                                        ui.selectable_value(
                                            mono,
                                            Some(i),
                                            format!("Mono {}", i + 1),
                                        );
                                    }
                                });
                        }
                        Ok(_) => {
                            ui.label("Mono input");
                        }
                        Err(e) => {
                            ui.colored_label(Color32::LIGHT_RED, e.as_str());
                        }
                    }
                    ui.add_space(8.);
                    ui.label(if self.mode == PlayMode::Song {
                        "Start at the song playhead on an empty track."
                    } else {
                        "Switch to Song mode and record from the beginning."
                    });
                    if let Some(e) = error {
                        ui.colored_label(Color32::LIGHT_RED, e.as_str());
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                        if ui
                            .add_enabled(channels.is_ok(), egui::Button::new("Start Recording"))
                            .clicked()
                        {
                            let start = if self.mode == PlayMode::Song {
                                self.position.round() as u32
                            } else {
                                0
                            };
                            match crate::audio::recording::Recording::start(
                                projects_dir().join("Recordings"),
                                start,
                                &input.device,
                                *mono,
                            ) {
                                Err(e) => *error = Some(e),
                                Ok(take) => {
                                    self.mode = PlayMode::Song;
                                    self.sync_transport();
                                    self.audio.send(Command::Recording(true));
                                    self.seek(start as f64);
                                    self.audio.send(Command::Play);
                                    self.recording = Some(take);
                                    keep = false;
                                }
                            }
                        }
                    });
                }
                Dialog::Path { kind, text, error } => {
                    let title = match kind {
                        PathKind::Open => "Open project",
                        PathKind::SaveAs => "Save project as",
                        PathKind::Export => "Export song to WAV",
                    };
                    ui.heading(title);
                    ui.add_space(4.0);
                    let edit =
                        ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    edit.request_focus();
                    if *kind == PathKind::Open {
                        let dir = Path::new(text.as_str());
                        let dir = if dir.is_dir() {
                            dir.to_path_buf()
                        } else {
                            dir.parent().map(Path::to_path_buf).unwrap_or_default()
                        };
                        let files = browser::list_projects(&dir);
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .show(ui, |ui| {
                                if files.is_empty() {
                                    ui.label(
                                        RichText::new("No projects in this folder").color(TEXT_DIM),
                                    );
                                }
                                for f in files {
                                    let name = f
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    let r = ui.selectable_label(
                                        text.as_str() == f.to_string_lossy(),
                                        name,
                                    );
                                    if r.clicked() {
                                        *text = f.to_string_lossy().into_owned();
                                    }
                                    if r.double_clicked() {
                                        let path = f.clone();
                                        action = Some(Box::new(move |app: &mut App| {
                                            app.request(Pending::Open(path))
                                        }));
                                        keep = false;
                                    }
                                }
                            });
                    }
                    if let Some(e) = error {
                        ui.colored_label(RED, e.as_str());
                    }
                    ui.add_space(6.0);
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        let ok = ui.button(match kind {
                            PathKind::Open => "Open",
                            PathKind::SaveAs => "Save",
                            PathKind::Export => "Export",
                        });
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                        if ok.clicked() || enter {
                            let path = PathBuf::from(text.trim());
                            match kind {
                                PathKind::Open => {
                                    if path.is_file() {
                                        action = Some(Box::new(move |app: &mut App| {
                                            app.request(Pending::Open(path))
                                        }));
                                        keep = false;
                                    } else {
                                        *error = Some("Pick a project file".into());
                                    }
                                }
                                PathKind::SaveAs => {
                                    let path = if path.extension().is_none() {
                                        path.with_extension("json")
                                    } else {
                                        path
                                    };
                                    action =
                                        Some(Box::new(move |app: &mut App| app.save_to(&path)));
                                    keep = false;
                                }
                                PathKind::Export => {
                                    let path = if path.extension().is_none() {
                                        path.with_extension("wav")
                                    } else {
                                        path
                                    };
                                    action =
                                        Some(Box::new(move |app: &mut App| app.start_export(path)));
                                    keep = false;
                                }
                            }
                        }
                    });
                }
                Dialog::Discard(_) => {
                    ui.heading("Unsaved changes");
                    ui.label("The project has changes that are not saved.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            keep = false;
                            action = Some(Box::new(|app: &mut App| app.save()));
                        }
                        if ui.button("Discard changes").clicked() {
                            keep = false;
                            action = Some(Box::new(|app: &mut App| app.modified = false));
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Help => {
                    ui.heading("Keyboard and mouse");
                    shortcuts_grid(ui, "help", HELP);
                    ui.add_space(6.0);
                    if ui.button("Close").clicked() {
                        keep = false;
                    }
                }
            }
        });
        if response.should_close() {
            keep = false;
        }
        // After "Save" or "Discard changes", run what was asked for. If saving did not
        // happen (no file name yet: the save-as dialog opened instead), it is dropped.
        if let Dialog::Discard(pending) = dialog {
            if let Some(a) = action {
                a(self);
                if !self.modified {
                    self.run(pending);
                }
            } else if keep {
                self.dialog = Some(Dialog::Discard(pending));
            }
            return;
        }
        if keep {
            self.dialog = Some(dialog);
        }
        if let Some(a) = action {
            a(self);
        }
    }
}

/// What a dialog button does, run after the dialog is drawn.
type DialogAction = Box<dyn FnOnce(&mut App)>;

const HELP: &[(&str, &str)] = &[
    ("Space", "Play / stop"),
    (
        "F6 / F7 / F8 / F9",
        "Channel rack / piano roll / browser / mixer",
    ),
    (
        "Left click",
        "Draw a note or clip, drag to move, drag the right edge to resize",
    ),
    ("Right click", "Delete (drag to delete several)"),
    ("Ctrl + drag", "Select with a rectangle"),
    ("Shift + click", "Add to the selection"),
    ("Middle drag", "Scroll the view"),
    ("Wheel / Shift + wheel", "Scroll vertically / horizontally"),
    ("Ctrl + wheel", "Zoom"),
    ("Delete", "Delete the selection"),
    (
        "Arrows",
        "Move the selection (Shift: octave or 4 snap steps)",
    ),
    ("Ctrl + A / D", "Select all / deselect"),
    ("Ctrl + C / X / V", "Copy / cut / paste notes or clips"),
    ("Ctrl + B", "Duplicate the selection"),
    ("Ctrl + Q", "Quantize notes"),
    ("Ctrl + Z / Y", "Undo / redo"),
    ("Ctrl + S / O / N", "Save / open / new"),
    ("Ctrl + R", "Export to WAV"),
    (
        "Z S X D C ... / Q 2 W 3 E ...",
        "Play the selected channel from the computer keyboard",
    ),
    ("Double click a knob", "Reset it"),
    ("Shift + drag a knob", "Fine adjustment"),
];

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.audio.collect_garbage();
        self.read_engine_state(&ctx);
        if let Some(take) = &self.recording {
            let close = ctx.input(|i| i.viewport().close_requested());
            if close {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            let stop = Modal::new(egui::Id::unique("recording"))
                .show(&ctx, |ui| {
                    let elapsed = take.started.elapsed().as_secs();
                    ui.heading(format!(
                        "Recording audio  {:02}:{:02}",
                        elapsed / 60,
                        elapsed % 60
                    ));
                    ui.label(take.path.display().to_string());
                    ui.button("Stop Recording (Space)").clicked()
                })
                .inner;
            ctx.request_repaint();
            if stop || close || take.failed() || ctx.input(|i| i.key_pressed(Key::Space)) {
                let take = self.recording.take().unwrap();
                self.audio.send(Command::Stop);
                self.audio.send(Command::Recording(false));
                let (path, start) = (take.path.clone(), take.start);
                match take
                    .finish()
                    .and_then(|_| self.project.add_recording(path.clone(), start))
                {
                    Ok(id) => {
                        self.pattern = id;
                        self.set_status(format!("Recorded {}", path.display()));
                    }
                    Err(e) => self.set_status(format!("{}: {e}", path.display())),
                }
                self.sync_project(&ctx);
            }
            return;
        }
        self.handle_close(&ctx);
        self.handle_dropped_files(&ctx);
        self.handle_keys(&ctx);

        egui::Panel::top("menu_bar")
            .frame(
                egui::Frame::new()
                    .fill(PANEL_DARK)
                    .inner_margin(egui::Margin::symmetric(6, 2)),
            )
            .show(ui, |ui| self.menu_bar(ui));
        egui::Panel::top("transport")
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(8, 5)),
            )
            .show(ui, |ui| self.transport_bar(ui));
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(PANEL_DARK)
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ui, |ui| self.status_bar(ui));
        if self.show_browser {
            egui::Panel::left("browser")
                .resizable(true)
                .default_size(230.0)
                .size_range(160.0..=480.0)
                .frame(
                    egui::Frame::new()
                        .fill(PANEL)
                        .inner_margin(egui::Margin::same(6)),
                )
                .show(ui, |ui| self.browser_panel(ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| self.playlist_view(ui));

        self.windows(&ctx);
        self.dialogs(&ctx);
        self.poll_export();
        self.validate_selection();
        self.sync_project(&ctx);
        self.sync_transport();
        self.update_title(&ctx);
        if self.playing
            || self.levels_active()
            || self.export.is_some()
            || self.preview.is_some()
            || !self.held.is_empty()
        {
            ctx.request_repaint();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.audio.send(Command::AllNotesOff);
    }
}

/// Computer keyboard to piano: two rows of keys like FL Studio's typing keyboard.
fn typing_key_semitone(key: Key) -> Option<i32> {
    use Key::*;
    Some(match key {
        Z => 0,
        S => 1,
        X => 2,
        D => 3,
        C => 4,
        V => 5,
        G => 6,
        B => 7,
        H => 8,
        N => 9,
        J => 10,
        M => 11,
        Comma => 12,
        L => 13,
        Period => 14,
        Semicolon => 15,
        Slash => 16,
        Q => 12,
        Num2 => 13,
        W => 14,
        Num3 => 15,
        E => 16,
        R => 17,
        Num5 => 18,
        T => 19,
        Num6 => 20,
        Y => 21,
        Num7 => 22,
        U => 23,
        I => 24,
        Num9 => 25,
        O => 26,
        Num0 => 27,
        P => 28,
        OpenBracket => 29,
        Equals => 30,
        CloseBracket => 31,
        _ => return None,
    })
}

/// Loads a sample, keeping recently used ones in memory.
pub fn load_sample_cached(
    cache: &mut Vec<(PathBuf, Arc<SampleData>)>,
    path: &Path,
) -> Result<Arc<SampleData>, String> {
    if let Some((_, s)) = cache.iter().find(|(p, _)| p == path) {
        return Ok(s.clone());
    }
    let s = SampleData::load_wav(path)?;
    cache.push((path.to_path_buf(), s.clone()));
    if cache.len() > 32 {
        cache.remove(0);
    }
    Ok(s)
}
