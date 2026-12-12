//! The editor window: the project browser, layout, shortcuts, undo/redo, saving, and
//! keeping the project in step with its folder (files that appear, edits synced from
//! another device, sync conflicts).

mod browser;
mod panels;
#[cfg(test)]
mod tests;
pub mod theme;
mod timeline;

use crate::engine::Engine;
use crate::export::VideoCodec;
use crate::library::{self, Settings};
use crate::media::{self, Importer, Job, JobResult, Listing, Watcher, Workers};
use crate::model::*;
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{Event, Key, Modifiers};
use parking_lot::Mutex;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// Things that can be dragged onto the timeline.
#[derive(Clone, Debug)]
pub enum DragPayload {
    /// A media pool file, by project-relative path.
    Media(String),
    Transition(TransitionKind),
    Title(usize),
    Solid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Blade,
}

#[derive(Default, Clone, Debug)]
pub struct Selection {
    pub clips: BTreeSet<Id>,
    /// A selected transition, by the id of its incoming clip.
    pub transition: Option<Id>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftTab {
    Timelines,
    Media,
    Effects,
}

/// A media file in the project folder.
#[derive(Clone, Debug)]
pub struct PoolItem {
    pub rel: String,
    pub name: String,
    /// The top-level folder it is in ("" for the project folder itself).
    pub bin: String,
    size: u64,
    modified: Option<SystemTime>,
    pub state: PoolState,
}

#[derive(Clone, Debug)]
pub enum PoolState {
    Probing,
    Ready(MediaInfo),
    Failed(String),
}

impl PoolItem {
    pub fn info(&self) -> Option<&MediaInfo> {
        match &self.state {
            PoolState::Ready(i) => Some(i),
            _ => None,
        }
    }
}

enum DialogResult {
    ImportFiles(Vec<PathBuf>),
    ImportFolder(PathBuf),
    OpenProject(PathBuf),
    OpenFolder(PathBuf),
    ProjectsFolder(PathBuf),
    ExportPath(PathBuf),
}

/// What to do once the user has dealt with unsaved changes.
#[derive(Clone, PartialEq, Eq)]
enum Pending {
    Close,
    Open(PathBuf),
    Quit,
}

#[derive(Default)]
pub struct StartOptions {
    /// A project file, or a folder to open as a project.
    pub path: Option<PathBuf>,
    /// Where `settings.json` lives (default: the OS config folder). Tests point it elsewhere.
    pub config_dir: Option<PathBuf>,
    /// Development aid: save a PNG of the window and exit.
    pub screenshot: Option<PathBuf>,
    /// Development aid: build a small timeline from the media pool.
    pub demo: bool,
    /// Development aid: open a panel or window for screenshots (effects, export, settings, shortcuts).
    pub show: Option<String>,
}

pub struct EditorApp {
    ctx: egui::Context,
    settings: Settings,
    project: Project,
    /// The open project file; `None` shows the project browser.
    project_path: Option<PathBuf>,
    /// The project as last written to or read from disk (normalised JSON).
    saved_json: String,
    /// Size and time of the project file after our last read or write.
    disk_meta: Option<(u64, SystemTime)>,
    unsaved: bool,
    last_edit: Instant,
    /// The project file changed on disk while there were unsaved edits here.
    external: Option<Project>,
    conflicts: Vec<PathBuf>,
    engine: Engine,
    workers: Workers,
    watcher: Watcher,
    importer: Importer,
    pool: Vec<PoolItem>,
    /// The watcher has listed the folder at least once (until then nothing is "offline").
    scanned: bool,
    thumbs: HashMap<String, egui::TextureHandle>,
    waves: HashMap<String, Arc<Vec<f32>>>,
    viewer_tex: Option<egui::TextureHandle>,
    viewer_frame: i64,
    render_ms: f32,
    preview_size: (u32, u32),
    last_seek: i64,
    playhead: i64,
    playing: bool,
    selection: Selection,
    tool: Tool,
    snapping: bool,
    linked_selection: bool,
    tl: timeline::TimelineView,
    undo: Vec<EditState>,
    redo: Vec<EditState>,
    checkpoint: Option<EditState>,
    interacting: bool,
    edited: bool,
    engine_dirty: bool,
    clipboard: Vec<(usize, Clip)>,
    left_tab: LeftTab,
    rename_timeline: Option<(Id, String)>,
    pool_selected: Option<String>,
    tile_rects: HashMap<String, egui::Rect>,
    effect_rects: HashMap<String, egui::Rect>,
    /// Inspector keyframe buttons and the viewer image, as laid out last frame (for tests).
    key_rects: HashMap<(Id, Param), egui::Rect>,
    viewer_rect: egui::Rect,
    dialog_tx: Sender<DialogResult>,
    dialog_rx: Receiver<DialogResult>,
    export_ui: panels::ExportUi,
    browser: browser::BrowserUi,
    show_settings: bool,
    show_shortcuts: bool,
    show_about: bool,
    copy_as: Option<String>,
    pending: Option<Pending>,
    close_ok: bool,
    status: Option<(String, Instant)>,
    codecs: Arc<Mutex<Option<Vec<VideoCodec>>>>,
    start: StartOptions,
    frame_no: u64,
    demo_stage: u32,
}

pub fn default_transition_frames(fps: Fps) -> i64 {
    fps.nominal()
}

fn file_meta(p: &Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Sort order of media pool folders: the standard ones first.
fn bin_order(bin: &str) -> (usize, String) {
    let i = library::BINS
        .iter()
        .position(|(b, _)| b.eq_ignore_ascii_case(bin))
        .unwrap_or(if bin.is_empty() { 4 } else { 3 });
    (i, bin.to_lowercase())
}

impl EditorApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start: StartOptions) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::apply(&ctx);
        let engine = Engine::new(ctx.clone());
        let workers = Workers::new(ctx.clone());
        let watcher = Watcher::new(ctx.clone());
        let (dialog_tx, dialog_rx) = unbounded();
        let codecs = Arc::new(Mutex::new(None));
        {
            let codecs = codecs.clone();
            std::thread::spawn(move || *codecs.lock() = Some(crate::export::detect_codecs()));
        }
        let config = start
            .config_dir
            .clone()
            .or_else(library::default_config_dir);
        let settings = Settings::load(config);
        let importer = Importer::new(ctx.clone(), || {});
        let mut app = Self {
            ctx,
            settings,
            project: Project::new(),
            project_path: None,
            saved_json: String::new(),
            disk_meta: None,
            unsaved: false,
            last_edit: Instant::now(),
            external: None,
            conflicts: Vec::new(),
            engine,
            workers,
            watcher,
            importer,
            pool: Vec::new(),
            scanned: false,
            thumbs: HashMap::new(),
            waves: HashMap::new(),
            viewer_tex: None,
            viewer_frame: 0,
            render_ms: 0.0,
            preview_size: (0, 0),
            last_seek: -1,
            playhead: 0,
            playing: false,
            selection: Selection::default(),
            tool: Tool::Select,
            snapping: true,
            linked_selection: true,
            tl: timeline::TimelineView::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            checkpoint: None,
            interacting: false,
            edited: false,
            engine_dirty: true,
            clipboard: Vec::new(),
            left_tab: LeftTab::Media,
            rename_timeline: None,
            pool_selected: None,
            tile_rects: HashMap::new(),
            effect_rects: HashMap::new(),
            key_rects: HashMap::new(),
            viewer_rect: egui::Rect::NOTHING,
            dialog_tx,
            dialog_rx,
            export_ui: panels::ExportUi::default(),
            browser: browser::BrowserUi::default(),
            show_settings: false,
            show_shortcuts: false,
            show_about: false,
            copy_as: None,
            pending: None,
            close_ok: false,
            status: None,
            codecs,
            start,
            frame_no: 0,
            demo_stage: 0,
        };
        if let Some(e) = &app.engine.audio_error {
            app.set_status(format!("No audio output: {e}"));
        }
        if let Some(path) = app.start.path.clone() {
            if path.is_dir() {
                app.open_folder(&path);
            } else {
                app.open_project(&path);
            }
        }
        match app.start.show.as_deref() {
            Some("effects") => app.left_tab = LeftTab::Effects,
            Some("export") => app.export_ui.open = true,
            Some("settings") => app.show_settings = true,
            Some("shortcuts") => app.show_shortcuts = true,
            _ => {}
        }
        app
    }

    fn fps(&self) -> Fps {
        self.project.fps()
    }

    fn set_status(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), Instant::now()));
    }

    /// Records that the timeline changed: undo step, engine refresh, autosave.
    fn mark_edit(&mut self) {
        self.edited = true;
        self.engine_dirty = true;
        self.unsaved = true;
        self.last_edit = Instant::now();
    }

    // -----------------------------------------------------------------------------------------
    // Undo

    fn begin_interaction(&mut self, ctx: &egui::Context) {
        let started = ctx.input(|i| {
            i.pointer.any_pressed()
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::Key { pressed: true, .. }
                            | Event::Paste(_)
                            | Event::Cut
                            | Event::Text(_)
                    )
                })
        });
        if started && !self.interacting {
            self.interacting = true;
            self.checkpoint = Some(self.project.edit_state());
        }
    }

    fn end_interaction(&mut self, ctx: &egui::Context) {
        if self.edited {
            self.edited = false;
            if let Some(cp) = self.checkpoint.take() {
                let same = cp.timeline_names == self.project.timeline_names
                    && cp.timelines == self.project.timelines
                    && cp.active == self.project.active
                    && cp.tracks == self.project.tracks
                    && cp.settings == self.project.settings
                    && cp.mark_in == self.project.mark_in
                    && cp.mark_out == self.project.mark_out;
                if !same {
                    self.push_undo(cp);
                }
            }
        }
        let idle = ctx.input(|i| !i.pointer.any_down() && i.keys_down.is_empty())
            && !ctx.egui_wants_keyboard_input();
        if idle {
            self.interacting = false;
            self.checkpoint = None;
        }
    }

    fn push_undo(&mut self, s: EditState) {
        self.undo.push(s);
        if self.undo.len() > 300 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(self.project.edit_state());
            self.project.restore(s);
            self.after_restore();
            self.set_status("Undo");
        }
    }

    fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(self.project.edit_state());
            self.project.restore(s);
            self.after_restore();
            self.set_status("Redo");
        }
    }

    fn after_restore(&mut self) {
        self.rename_timeline = None;
        self.checkpoint = None;
        self.engine_dirty = true;
        self.unsaved = true;
        self.last_edit = Instant::now();
        let project = &self.project;
        self.selection
            .clips
            .retain(|id| project.clip(*id).is_some());
        if self
            .selection
            .transition
            .is_some_and(|id| project.clip(id).is_none_or(|c| c.transition_in.is_none()))
        {
            self.selection.transition = None;
        }
    }

    // -----------------------------------------------------------------------------------------
    // Playback

    fn preview_frame(&self) -> i64 {
        self.tl.trim_preview.unwrap_or(self.playhead)
    }

    fn sync_engine(&mut self) {
        if self.engine_dirty {
            self.engine_dirty = false;
            self.engine.set_project(Arc::new(self.project.clone()));
            if !self.playing {
                self.last_seek = self.preview_frame();
                self.engine.seek(self.last_seek);
            }
        } else if !self.playing && self.preview_frame() != self.last_seek {
            self.last_seek = self.preview_frame();
            self.engine.seek(self.last_seek);
        }
    }

    fn toggle_play(&mut self) {
        if self.playing {
            self.stop_playback();
        } else {
            self.start_playback();
        }
    }

    fn start_playback(&mut self) {
        let end = self.project.duration();
        if end == 0 {
            return;
        }
        if self.playhead >= end {
            self.playhead = 0;
        }
        self.sync_engine();
        self.engine.play(self.playhead);
        self.playing = true;
    }

    fn stop_playback(&mut self) {
        if !self.playing {
            return;
        }
        if self.engine.clock.is_playing() {
            self.playhead = self
                .engine
                .clock
                .frame(self.fps())
                .clamp(0, self.project.duration().max(0));
        }
        self.engine.stop();
        self.playing = false;
        self.last_seek = -1;
    }

    fn nesting_menu(&mut self, ui: &mut egui::Ui) {
        if menu_item(ui, "Nest Selected Clips", "") {
            match self.project.nest(&self.selection.clips) {
                Ok(ids) => {
                    self.select_only(ids);
                    self.mark_edit();
                }
                Err(e) => self.set_status(e),
            }
        }
        if let Some(id) = self.single_selected()
            && let Some(ClipSource::Timeline { id }) = self.project.clip(id).map(|c| &c.source)
            && menu_item(ui, "Open Selected Timeline", "")
        {
            self.open_timeline(*id);
        }
    }

    fn open_timeline(&mut self, id: Id) {
        self.rename_timeline = None;
        self.stop_playback();
        self.project.switch_timeline(id);
        self.selection = Selection::default();
        self.tl = Default::default();
        self.tl.fit_pending = true;
        self.playhead = 0;
        self.last_seek = -1;
        self.engine_dirty = true;
        self.checkpoint = None;
    }

    fn set_playhead(&mut self, f: i64) {
        let f = f.max(0);
        if self.playing {
            self.playhead = f;
            self.engine.play(f);
        } else {
            self.playhead = f;
        }
    }

    fn step(&mut self, frames: i64) {
        if self.playing {
            self.stop_playback();
        }
        self.set_playhead(self.playhead + frames);
    }

    fn jump_edit(&mut self, forward: bool) {
        let pts = self.project.edit_points();
        let p = self.playhead;
        let target = if forward {
            pts.into_iter().find(|&f| f > p)
        } else {
            pts.into_iter().rev().find(|&f| f < p)
        };
        if let Some(t) = target {
            if self.playing {
                self.stop_playback();
            }
            self.set_playhead(t);
        }
    }

    /// Moves the playhead to the previous or next keyframe of the selected clip.
    fn jump_keyframe(&mut self, forward: bool) {
        let Some(c) = self.single_selected().and_then(|id| self.project.clip(id)) else {
            return;
        };
        let p = self.playhead;
        let frames: Vec<i64> = c
            .props
            .key_frames()
            .into_iter()
            .map(|k| c.timeline_frame(k))
            .filter(|&f| c.contains(f))
            .collect();
        let target = if forward {
            frames.into_iter().find(|&f| f > p)
        } else {
            frames.into_iter().rev().find(|&f| f < p)
        };
        if let Some(t) = target {
            self.stop_playback();
            self.set_playhead(t);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Edit commands

    fn select_only(&mut self, ids: impl IntoIterator<Item = Id>) {
        self.selection.clips = ids.into_iter().collect();
        self.selection.transition = None;
    }

    fn selected_ids(&self) -> Vec<Id> {
        self.selection.clips.iter().copied().collect()
    }

    /// The selected clip when exactly one is selected (a linked pair counts as its video).
    fn single_selected(&self) -> Option<Id> {
        let ids = self.selected_ids();
        match ids.len() {
            1 => Some(ids[0]),
            2 if self.project.linked_group(ids[0]).contains(&ids[1]) => {
                ids.iter().copied().find(|&id| {
                    self.project
                        .clip_track(id)
                        .is_some_and(|t| self.project.tracks[t].kind == TrackKind::Video)
                })
            }
            _ => None,
        }
    }

    fn delete_selection(&mut self, ripple: bool) {
        if let Some(id) = self.selection.transition.take() {
            if let Some(c) = self.project.clip_mut(id) {
                c.transition_in = None;
                self.mark_edit();
            }
            return;
        }
        if self.selection.clips.is_empty() {
            return;
        }
        let ids: HashSet<Id> = self.selection.clips.iter().copied().collect();
        if ripple {
            self.project.ripple_delete(&ids);
        } else {
            self.project.remove_clips(&ids);
        }
        self.selection.clips.clear();
        self.mark_edit();
    }

    fn split_at_playhead(&mut self) {
        let f = self.playhead;
        let mut targets: Vec<Id> = self
            .selection
            .clips
            .iter()
            .copied()
            .filter(|&id| {
                self.project
                    .clip(id)
                    .is_some_and(|c| c.contains(f) && c.start != f)
            })
            .collect();
        if targets.is_empty() {
            targets = self.project.clips_at(f);
        }
        if self.linked_selection {
            let mut all = Vec::new();
            for id in &targets {
                for l in self.project.linked_group(*id) {
                    if !all.contains(&l) {
                        all.push(l);
                    }
                }
            }
            targets = all;
        }
        let made = self.project.split_clips(&targets, f);
        if !made.is_empty() {
            self.mark_edit();
        }
    }

    fn add_transition_near_playhead(&mut self, kind: TransitionKind) {
        let fps = self.fps();
        let mut best: Option<(i64, Id)> = None;
        for ti in self.project.tracks_of(TrackKind::Video) {
            if self.project.tracks[ti].locked {
                continue;
            }
            if let Some(id) =
                self.project
                    .cut_near(ti, self.playhead as f64, (fps.nominal() * 2) as f64)
            {
                let d = (self.project.clip(id).unwrap().start - self.playhead).abs();
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, id));
                }
            }
        }
        match best {
            Some((_, id)) => {
                self.project
                    .add_transition_at_cut(id, kind, default_transition_frames(fps));
                self.selection.transition = Some(id);
                self.selection.clips.clear();
                self.mark_edit();
            }
            None => self.set_status("No cut between two clips near the playhead"),
        }
    }

    /// Adds a title at the playhead on a free video track above V1 (adding one if needed).
    fn add_title_at_playhead(&mut self, preset: usize) {
        let start = self.playhead;
        let dur = self.fps().frames_round(DEFAULT_TEXT_SECS);
        let vids = self.project.tracks_of(TrackKind::Video);
        let free = vids.iter().skip(1).copied().find(|&t| {
            let tr = &self.project.tracks[t];
            !tr.locked
                && tr
                    .clips
                    .iter()
                    .all(|c| c.end() <= start || c.start >= start + dur)
        });
        let track = match free {
            Some(t) => t,
            None => self.project.add_track(TrackKind::Video),
        };
        self.place_title(track, start, preset);
    }

    fn place_title(&mut self, track: usize, start: i64, preset: usize) {
        let presets = panels::title_presets();
        let (_, style, (fx, fy)) = presets[preset.min(presets.len() - 1)].clone();
        let id = self
            .project
            .place_generator(track, start, ClipSource::Text(style));
        let (w, h) = (
            self.project.settings.width as f32,
            self.project.settings.height as f32,
        );
        if let Some(c) = self.project.clip_mut(id) {
            c.props.x = Anim::constant(fx * w);
            c.props.y = Anim::constant(fy * h);
        }
        self.select_only([id]);
        self.mark_edit();
    }

    /// Places media on the timeline. The first video on an empty timeline sets the project
    /// resolution and frame rate.
    fn place_media(&mut self, rel: &str, start: i64, vt: Option<usize>, at: Option<usize>) {
        let Some(info) = self.project.media_info(rel).cloned() else {
            return;
        };
        if self.project.timelines.is_empty()
            && self.project.is_empty()
            && info.has_video
            && info.kind == MediaKind::Video
        {
            let fps = Fps::from_f64(info.fps);
            let (w, h) = (info.width.max(2) & !1, info.height.max(2) & !1);
            if fps != self.project.settings.fps
                || (w, h) != (self.project.settings.width, self.project.settings.height)
            {
                self.project.settings.fps = fps;
                self.project.settings.width = w;
                self.project.settings.height = h;
                self.set_status(format!(
                    "Project set to {w}×{h} at {} fps to match {}",
                    fps.label(),
                    file_name(rel)
                ));
                self.tl.fit_pending = true;
            }
        }
        let ids = self.project.place_media(rel, start, vt, at);
        if !ids.is_empty() {
            self.select_only(ids);
            self.mark_edit();
        }
    }

    fn append_media(&mut self, rel: &str) {
        let vids = self.project.tracks_of(TrackKind::Video);
        let auds = self.project.tracks_of(TrackKind::Audio);
        let start = self.project.duration();
        self.place_media(rel, start, vids.first().copied(), auds.first().copied());
        self.tl.fit_pending = true;
    }

    fn copy_selection(&mut self) {
        self.clipboard = self
            .selection
            .clips
            .iter()
            .filter_map(|&id| {
                let t = self.project.clip_track(id)?;
                Some((t, self.project.clip(id)?.clone()))
            })
            .collect();
        if !self.clipboard.is_empty() {
            self.set_status(format!("Copied {} clip(s)", self.clipboard.len()));
        }
    }

    fn paste(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        let min = self
            .clipboard
            .iter()
            .map(|(_, c)| c.start)
            .min()
            .unwrap_or(0);
        let before = self.project.edit_state();
        let mut links: HashMap<Id, Id> = HashMap::new();
        let mut new_ids = Vec::new();
        let mut end = self.playhead;
        for (track, clip) in self.clipboard.clone() {
            if track >= self.project.tracks.len() {
                continue;
            }
            let mut c = clip;
            c.id = self.project.alloc_id();
            c.start = self.playhead + (c.start - min);
            c.transition_in = None;
            if let Some(l) = c.link {
                let nl = *links.entry(l).or_insert_with(|| self.project.next_id);
                if nl == self.project.next_id {
                    self.project.alloc_id();
                }
                c.link = Some(nl);
            }
            end = end.max(c.end());
            new_ids.push(c.id);
            self.project.insert_clip(track, c);
        }
        if !self.project.valid_timelines() {
            self.project.restore(before);
            self.set_status("Cannot paste a missing or circular timeline");
            return;
        }
        self.project.validate();
        self.select_only(new_ids);
        self.playhead = end;
        self.mark_edit();
    }

    fn set_link(&mut self, link: bool) {
        let ids = self.selected_ids();
        let new = if link {
            Some(self.project.alloc_id())
        } else {
            None
        };
        let mut all = Vec::new();
        for id in &ids {
            if link {
                all.push(*id);
            } else {
                all.extend(self.project.linked_group(*id));
            }
        }
        for id in all {
            if let Some(c) = self.project.clip_mut(id) {
                c.link = new;
            }
        }
        self.mark_edit();
    }

    // -----------------------------------------------------------------------------------------
    // Projects

    fn spawn_dialog(&self, f: impl FnOnce() -> Option<DialogResult> + Send + 'static) {
        let tx = self.dialog_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            if let Some(r) = f() {
                let _ = tx.send(r);
            }
            ctx.request_repaint();
        });
    }

    fn pick_import_files(&self) {
        self.spawn_dialog(|| {
            rfd::FileDialog::new()
                .set_title("Import media (copied into the project)")
                .pick_files()
                .map(DialogResult::ImportFiles)
        });
    }

    fn pick_import_folder(&self) {
        self.spawn_dialog(|| {
            rfd::FileDialog::new()
                .set_title("Import a folder of media (copied into the project)")
                .pick_folder()
                .map(DialogResult::ImportFolder)
        });
    }

    fn pick_open_project(&self) {
        let dir = self.settings.projects_folder.clone();
        self.spawn_dialog(move || {
            let mut d = rfd::FileDialog::new()
                .set_title("Open project")
                .add_filter("PPPSLLC Kubrick project", &[EXTENSION]);
            if dir.is_dir() {
                d = d.set_directory(dir);
            }
            d.pick_file().map(DialogResult::OpenProject)
        });
    }

    fn pick_open_folder(&self) {
        let dir = self.settings.projects_folder.clone();
        self.spawn_dialog(move || {
            let mut d = rfd::FileDialog::new().set_title("Open a folder as a project");
            if dir.is_dir() {
                d = d.set_directory(dir);
            }
            d.pick_folder().map(DialogResult::OpenFolder)
        });
    }

    fn pick_projects_folder(&self) {
        let dir = self.settings.projects_folder.clone();
        self.spawn_dialog(move || {
            let mut d = rfd::FileDialog::new().set_title("Projects folder");
            if dir.is_dir() {
                d = d.set_directory(dir);
            }
            d.pick_folder().map(DialogResult::ProjectsFolder)
        });
    }

    fn pick_export_path(&self, ext: &'static str) {
        let current = PathBuf::from(&self.export_ui.path);
        self.spawn_dialog(move || {
            let mut d = rfd::FileDialog::new()
                .set_title("Export to")
                .add_filter(ext, &[ext]);
            if let Some(dir) = current.parent().filter(|p| p.is_dir()) {
                d = d.set_directory(dir);
            }
            if let Some(name) = current.file_name() {
                d = d.set_file_name(name.to_string_lossy());
            }
            d.save_file().map(DialogResult::ExportPath)
        });
    }

    /// Creates a project in the projects folder and opens it.
    fn create_project(&mut self, name: &str) -> bool {
        let folder = self.settings.projects_folder.clone();
        if let Err(e) = std::fs::create_dir_all(&folder) {
            self.browser.error = Some(format!("Can't create {}: {e}", folder.display()));
            return false;
        }
        match library::create_project(&folder, name) {
            Ok(path) => {
                self.open_project(&path);
                true
            }
            Err(e) => {
                self.browser.error = Some(format!("{e:#}"));
                false
            }
        }
    }

    /// Opens the project in a folder, making the folder a project if it has none yet.
    fn open_folder(&mut self, dir: &Path) {
        match library::project_for_folder(dir) {
            Ok(p) => self.open_project(&p),
            Err(e) => self.browser.error = Some(format!("{e:#}")),
        }
    }

    fn open_project(&mut self, path: &Path) {
        self.rename_timeline = None;
        match Project::load(path) {
            Ok(p) => {
                self.close_project();
                self.saved_json = p.to_json();
                self.disk_meta = file_meta(path);
                self.project = p;
                self.project_path = Some(path.to_path_buf());
                self.watcher.watch(&self.project.root, path);
                self.settings.add_recent(path);
                self.settings.save();
                self.browser.error = None;
                self.tl.fit_pending = true;
                self.engine_dirty = true;
                let name = self.project.name.clone();
                self.set_status(format!("Opened {name}"));
            }
            Err(e) => {
                let msg = format!("Could not open {}: {e:#}", path.display());
                self.browser.error = Some(msg.clone());
                self.set_status(msg);
            }
        }
    }

    /// Back to the project browser (call `request(Pending::Close)` to save first).
    fn close_project(&mut self) {
        self.rename_timeline = None;
        self.stop_playback();
        self.watcher.stop();
        self.project = Project::new();
        self.project_path = None;
        self.saved_json.clear();
        self.disk_meta = None;
        self.unsaved = false;
        self.external = None;
        self.conflicts.clear();
        self.clipboard.clear();
        self.pool.clear();
        self.scanned = false;
        self.thumbs.clear();
        self.waves.clear();
        self.undo.clear();
        self.redo.clear();
        self.selection = Selection::default();
        self.pool_selected = None;
        self.playhead = 0;
        self.engine_dirty = true;
        self.tl.fit_pending = true;
        self.export_ui = panels::ExportUi::default();
        self.browser.refresh_now();
    }

    /// Writes the project file if it changed. Returns false on failure.
    fn save(&mut self) -> bool {
        let Some(path) = self.project_path.clone() else {
            return false;
        };
        let json = self.project.to_json();
        if json == self.saved_json && path.exists() {
            self.unsaved = false;
            return true;
        }
        match library::write_atomic(&path, json.as_bytes()) {
            Ok(()) => {
                self.saved_json = json;
                self.unsaved = false;
                self.disk_meta = file_meta(&path);
                true
            }
            Err(e) => {
                self.set_status(format!("Could not save: {e:#}"));
                false
            }
        }
    }

    /// Saves a copy of the timeline under a new name next to the current one (sharing the
    /// project's media) and switches to it.
    fn save_copy_as(&mut self, name: &str) {
        let Some(dir) = self
            .project_path
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
        else {
            return;
        };
        let file = dir.join(format!("{}.{EXTENSION}", library::sanitize_file_name(name)));
        if file.exists() {
            self.set_status(format!("{} already exists", file.display()));
            return;
        }
        let mut copy = self.project.clone();
        copy.name = name.trim().to_string();
        match library::write_atomic(&file, copy.to_json().as_bytes()) {
            Ok(()) => {
                self.save();
                self.open_project(&file);
            }
            Err(e) => self.set_status(format!("Could not save: {e:#}")),
        }
    }

    fn request(&mut self, what: Pending) {
        if self.unsaved && !self.settings.autosave {
            self.pending = Some(what);
        } else {
            if self.unsaved {
                self.save();
            }
            self.run_pending(what);
        }
    }

    fn run_pending(&mut self, what: Pending) {
        match what {
            Pending::Close => self.close_project(),
            Pending::Open(p) => self.open_project(&p),
            Pending::Quit => {
                self.close_ok = true;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // The project folder

    /// Copies files and folders into the project's media folders. Files that are already
    /// inside the project folder just show up in the media pool.
    fn import_paths(&mut self, paths: Vec<PathBuf>) {
        if self.project_path.is_none() {
            return;
        }
        let root = self.project.root.clone();
        let mut queued = 0;
        let mut skipped = 0;
        for p in paths {
            if p.starts_with(&root) {
                continue;
            }
            if p.is_dir() {
                let base = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let base = library::folder_name(&base);
                for (file, sub) in media_files_under(&p) {
                    let kind = media::kind_by_extension(&file).unwrap_or(MediaKind::Video);
                    let mut dest = root.join(library::bin_for(kind)).join(&base);
                    for part in &sub {
                        dest.push(library::folder_name(part));
                    }
                    self.importer.copy(file, dest);
                    queued += 1;
                }
            } else if let Some(kind) = media::kind_by_extension(&p) {
                self.importer.copy(p, root.join(library::bin_for(kind)));
                queued += 1;
            } else {
                skipped += 1;
            }
        }
        if queued > 0 {
            self.set_status(format!("Copying {queued} file(s) into the project…"));
        } else if skipped > 0 {
            self.set_status("Those files aren't video, audio or images");
        }
        self.watcher.rescan();
    }

    fn apply_listing(&mut self, l: Listing) {
        if self.project_path.is_none() || l.root != self.project.root {
            return;
        }
        self.scanned = true;
        let mut old: HashMap<String, PoolItem> =
            self.pool.drain(..).map(|p| (p.rel.clone(), p)).collect();
        for f in l.files {
            match old.remove(&f.rel) {
                Some(item) if item.size == f.size && item.modified == f.modified => {
                    self.pool.push(item)
                }
                _ => {
                    let bin = f
                        .rel
                        .split_once('/')
                        .map(|(b, _)| b.to_string())
                        .unwrap_or_default();
                    self.workers.submit(Job::Probe {
                        rel: f.rel.clone(),
                        path: self.project.media_path(&f.rel),
                    });
                    self.pool.push(PoolItem {
                        name: file_name(&f.rel).to_string(),
                        bin,
                        rel: f.rel,
                        size: f.size,
                        modified: f.modified,
                        state: PoolState::Probing,
                    });
                }
            }
        }
        for gone in old.keys() {
            self.thumbs.remove(gone);
            self.waves.remove(gone);
        }
        if !old.is_empty() {
            // Clips of removed files show as offline.
            self.engine_dirty = true;
        }
        self.pool.sort_by(|a, b| {
            bin_order(&a.bin)
                .cmp(&bin_order(&b.bin))
                .then_with(|| a.rel.to_lowercase().cmp(&b.rel.to_lowercase()))
        });
        if l.project != self.disk_meta {
            self.check_external_change();
        }
        self.conflicts = l.conflicts;
    }

    /// The project file changed on disk: another device (through a sync tool) or another
    /// program saved it. Reload it, or ask when there are unsaved edits here.
    fn check_external_change(&mut self) {
        let Some(path) = self.project_path.clone() else {
            return;
        };
        let meta = file_meta(&path);
        if meta.is_none() || meta == self.disk_meta {
            return;
        }
        self.disk_meta = meta;
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(theirs) = Project::from_json(&text, &self.project.root) else {
            // Half written or not a project: wait for the next change.
            return;
        };
        if theirs.to_json() == self.saved_json {
            return;
        }
        if self.unsaved {
            self.external = Some(theirs);
        } else {
            self.apply_external(theirs, "Updated with changes from another device");
        }
    }

    /// Replaces the timeline with `theirs`, as an undoable step.
    fn apply_external(&mut self, theirs: Project, msg: &str) {
        self.push_undo(self.project.edit_state());
        for (k, v) in theirs.media {
            self.project.media.entry(k).or_insert(v);
        }
        self.project.name = theirs.name;
        self.project.restore(EditState {
            active: theirs.active,
            timelines: theirs.timelines,
            timeline_names: theirs.timeline_names,
            settings: theirs.settings,
            tracks: theirs.tracks,
            mark_in: theirs.mark_in,
            mark_out: theirs.mark_out,
        });
        self.project.validate();
        self.saved_json = self.project.to_json();
        self.unsaved = false;
        self.external = None;
        self.after_restore();
        self.unsaved = false;
        self.set_status(msg);
    }

    /// Switches to the version Syncthing kept as a conflict copy, then removes the copy.
    fn use_conflict_copy(&mut self, copy: &Path) {
        match std::fs::read_to_string(copy)
            .map_err(anyhow::Error::from)
            .and_then(|t| Project::from_json(&t, &self.project.root))
        {
            Ok(theirs) => {
                self.apply_external(
                    theirs,
                    "Switched to the other device's version (Ctrl+Z undoes it)",
                );
                self.unsaved = true;
                if self.save() {
                    let _ = std::fs::remove_file(copy);
                }
            }
            Err(e) => self.set_status(format!("Could not read {}: {e:#}", copy.display())),
        }
        self.conflicts.retain(|c| c != copy);
    }

    fn discard_conflict_copy(&mut self, copy: &Path) {
        if let Err(e) = std::fs::remove_file(copy) {
            self.set_status(format!("Could not remove {}: {e}", copy.display()));
        }
        self.conflicts.retain(|c| c != copy);
    }

    fn request_previews(&mut self, rel: &str, info: &MediaInfo) {
        let path = self.project.media_path(rel);
        if info.has_video {
            self.workers.submit(Job::Thumb {
                rel: rel.to_string(),
                path: path.clone(),
                info: info.clone(),
            });
        }
        if info.has_audio {
            self.workers.submit(Job::Wave {
                rel: rel.to_string(),
                path,
                duration: info.duration,
            });
        }
    }

    /// True when a clip's file isn't in the project folder (yet).
    pub fn is_offline(&self, rel: &str) -> bool {
        self.scanned && !self.pool.iter().any(|p| p.rel == rel)
    }

    // -----------------------------------------------------------------------------------------
    // Per-frame plumbing

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(f) = self.engine.take_frame() {
            match &mut self.viewer_tex {
                Some(t) => t.set(f.image, egui::TextureOptions::LINEAR),
                None => {
                    self.viewer_tex =
                        Some(ctx.load_texture("viewer", f.image, egui::TextureOptions::LINEAR))
                }
            }
            self.viewer_frame = f.frame;
            self.render_ms = f.ms;
        }
        if self.playing {
            if self.engine.clock.is_playing() {
                self.playhead = self.engine.clock.frame(self.fps());
            }
            let end = self.project.duration();
            if self.playhead >= end {
                self.stop_playback();
                self.playhead = end;
            }
        }
        while let Ok(l) = self.watcher.rx.try_recv() {
            self.apply_listing(l);
        }
        while let Ok(r) = self.workers.results.try_recv() {
            match r {
                JobResult::Probed { rel, path, result } => {
                    if path != self.project.media_path(&rel) {
                        continue;
                    }
                    let Some(i) = self.pool.iter().position(|p| p.rel == rel) else {
                        continue;
                    };
                    match result {
                        Ok(info) => {
                            self.request_previews(&rel, &info);
                            if self.project.media.get(&rel) != Some(&info) {
                                self.project.media.insert(rel.clone(), info.clone());
                                self.engine_dirty = true;
                            }
                            self.pool[i].state = PoolState::Ready(info);
                        }
                        Err(e) => self.pool[i].state = PoolState::Failed(e),
                    }
                }
                JobResult::Thumb { rel, path, frame } => {
                    if let Some(f) = frame
                        && path == self.project.media_path(&rel)
                    {
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [f.width as usize, f.height as usize],
                            &f.data,
                        );
                        let tex = ctx.load_texture(
                            format!("thumb-{rel}"),
                            img,
                            egui::TextureOptions::LINEAR,
                        );
                        self.thumbs.insert(rel, tex);
                    }
                }
                JobResult::Wave { rel, path, peaks } => {
                    if path == self.project.media_path(&rel) {
                        self.waves.insert(rel, Arc::new(peaks));
                    }
                }
            }
        }
        while let Ok(d) = self.dialog_rx.try_recv() {
            match d {
                DialogResult::ImportFiles(v) => self.import_paths(v),
                DialogResult::ImportFolder(p) => self.import_paths(vec![p]),
                DialogResult::OpenProject(p) => self.request(Pending::Open(p)),
                DialogResult::OpenFolder(dir) => match library::project_for_folder(&dir) {
                    Ok(p) => self.request(Pending::Open(p)),
                    Err(e) => self.browser.error = Some(format!("{e:#}")),
                },
                DialogResult::ProjectsFolder(p) => {
                    self.settings.projects_folder = p;
                    self.settings.save();
                    self.browser.refresh_now();
                }
                DialogResult::ExportPath(p) => {
                    self.export_ui.path = p.to_string_lossy().into_owned()
                }
            }
        }
        if self.unsaved
            && self.settings.autosave
            && !self.interacting
            && self.pending.is_none()
            && self.last_edit.elapsed() > Duration::from_millis(800)
        {
            self.save();
        }
    }

    fn handle_file_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        if let Some(p) = dropped
            .iter()
            .find(|p| p.extension().is_some_and(|e| e == EXTENSION))
        {
            self.request(Pending::Open(p.clone()));
            return;
        }
        if self.project_path.is_none() {
            // Dropping a folder on the project browser opens it as a project.
            if let Some(dir) = dropped.iter().find(|p| p.is_dir()) {
                let dir = dir.clone();
                self.open_folder(&dir);
            }
            return;
        }
        self.import_paths(dropped);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            match e {
                Event::Copy => self.copy_selection(),
                Event::Cut => {
                    self.copy_selection();
                    self.delete_selection(false);
                }
                Event::Paste(_) => self.paste(),
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } => self.on_key(key, modifiers, repeat),
                _ => {}
            }
        }
        // Keys used by the editor must not also press a focused button or move focus.
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    Event::Key {
                        key: Key::Space
                            | Key::ArrowLeft
                            | Key::ArrowRight
                            | Key::ArrowUp
                            | Key::ArrowDown
                            | Key::Home
                            | Key::End,
                        ..
                    }
                )
            })
        });
    }

    fn on_key(&mut self, key: Key, m: Modifiers, repeat: bool) {
        let cmd = m.command || m.ctrl;
        if self.project_path.is_none() {
            match key {
                Key::O if cmd => self.pick_open_project(),
                Key::Q if cmd => self.request(Pending::Quit),
                _ => {}
            }
            return;
        }
        let fps = self.fps();
        match key {
            Key::Space if !repeat => self.toggle_play(),
            Key::K => self.stop_playback(),
            Key::L if cmd && m.shift => self.linked_selection = !self.linked_selection,
            Key::L if !repeat && !cmd => {
                if !self.playing {
                    self.start_playback();
                }
            }
            Key::J if !cmd => self.step(-fps.nominal()),
            Key::ArrowLeft => self.step(if m.shift { -fps.nominal() } else { -1 }),
            Key::ArrowRight => self.step(if m.shift { fps.nominal() } else { 1 }),
            Key::ArrowUp => self.jump_edit(false),
            Key::ArrowDown => self.jump_edit(true),
            Key::OpenBracket => self.jump_keyframe(false),
            Key::CloseBracket => self.jump_keyframe(true),
            Key::Home => {
                self.stop_playback();
                self.set_playhead(0);
            }
            Key::End => {
                self.stop_playback();
                self.set_playhead(self.project.duration());
            }
            Key::I if cmd => self.pick_import_files(),
            Key::I if m.alt => {
                self.project.mark_in = None;
                self.mark_edit();
            }
            Key::I => {
                self.project.mark_in = Some(self.playhead);
                self.mark_edit();
            }
            Key::O if cmd => self.pick_open_project(),
            Key::O if m.alt => {
                self.project.mark_out = None;
                self.mark_edit();
            }
            Key::O => {
                self.project.mark_out = Some(self.playhead);
                self.mark_edit();
            }
            Key::X if m.alt => {
                self.project.mark_in = None;
                self.project.mark_out = None;
                self.mark_edit();
            }
            Key::A if cmd => {
                let all: Vec<Id> = self
                    .project
                    .tracks
                    .iter()
                    .filter(|t| !t.locked)
                    .flat_map(|t| t.clips.iter().map(|c| c.id))
                    .collect();
                self.select_only(all);
            }
            Key::A => self.tool = Tool::Select,
            Key::B if cmd => self.split_at_playhead(),
            Key::Backslash if cmd => self.split_at_playhead(),
            Key::B => self.tool = Tool::Blade,
            Key::Delete | Key::Backspace => self.delete_selection(m.shift),
            Key::T if cmd && m.shift => self.add_title_at_playhead(0),
            Key::T if cmd => self.add_transition_near_playhead(TransitionKind::CrossDissolve),
            Key::Z if cmd && m.shift => self.redo(),
            Key::Z if cmd => self.undo(),
            Key::Y if cmd => self.redo(),
            Key::Z if m.shift => self.tl.fit_pending = true,
            Key::N if cmd => self.request(Pending::Close),
            Key::N => {
                self.snapping = !self.snapping;
                self.set_status(if self.snapping {
                    "Snapping on"
                } else {
                    "Snapping off"
                });
            }
            Key::Equals | Key::Plus => self.tl.zoom_by(1.5),
            Key::Minus => self.tl.zoom_by(1.0 / 1.5),
            Key::S if cmd => {
                if self.save() {
                    self.set_status("Saved");
                }
            }
            Key::E if cmd => self.export_ui.open = true,
            Key::M if cmd => self.export_ui.open = true,
            Key::Q if cmd => self.request(Pending::Quit),
            Key::Escape => {
                self.selection = Selection::default();
                self.tool = Tool::Select;
            }
            _ => {}
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let open = self.project_path.is_some();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if menu_item(ui, "New Project…", "Ctrl+N") {
                    self.request(Pending::Close);
                    self.browser.focus_name = true;
                }
                if menu_item(ui, "Open Project…", "Ctrl+O") {
                    self.pick_open_project();
                }
                if menu_item(ui, "Open Folder as Project…", "") {
                    self.pick_open_folder();
                }
                if open {
                    if menu_item(ui, "Close Project", "") {
                        self.request(Pending::Close);
                    }
                    ui.separator();
                    if menu_item(ui, "Save", "Ctrl+S") && self.save() {
                        self.set_status("Saved");
                    }
                    if menu_item(ui, "Save a Copy As…", "") {
                        self.copy_as = Some(format!("{} copy", self.project.name));
                    }
                    ui.checkbox(&mut self.settings.autosave, "Save Automatically")
                        .on_hover_text("Saves a moment after every change, so the project is always ready to sync");
                    ui.separator();
                    if menu_item(ui, "Import Media…", "Ctrl+I") {
                        self.pick_import_files();
                    }
                    if menu_item(ui, "Import Folder…", "") {
                        self.pick_import_folder();
                    }
                    if menu_item(ui, "Show Project Folder", "") {
                        library::open_path(&self.project.root);
                    }
                    ui.separator();
                    if menu_item(ui, "Export…", "Ctrl+E") {
                        self.export_ui.open = true;
                    }
                }
                ui.separator();
                if menu_item(ui, "Quit", "Ctrl+Q") {
                    self.request(Pending::Quit);
                }
            });
            if open {
                ui.menu_button("Edit", |ui| {
                    if menu_item(ui, "Undo", "Ctrl+Z") {
                        self.undo();
                    }
                    if menu_item(ui, "Redo", "Ctrl+Shift+Z") {
                        self.redo();
                    }
                    ui.separator();
                    if menu_item(ui, "Cut", "Ctrl+X") {
                        self.copy_selection();
                        self.delete_selection(false);
                    }
                    if menu_item(ui, "Copy", "Ctrl+C") {
                        self.copy_selection();
                    }
                    if menu_item(ui, "Paste", "Ctrl+V") {
                        self.paste();
                    }
                    if menu_item(ui, "Delete", "Del") {
                        self.delete_selection(false);
                    }
                    if menu_item(ui, "Ripple Delete", "Shift+Del") {
                        self.delete_selection(true);
                    }
                    ui.separator();
                    if menu_item(ui, "Select All", "Ctrl+A") {
                        self.on_key(Key::A, Modifiers::CTRL, false);
                    }
                    if menu_item(ui, "Deselect All", "Esc") {
                        self.selection = Selection::default();
                    }
                    ui.separator();
                    if menu_item(ui, "Link Clips", "") {
                        self.set_link(true);
                    }
                    if menu_item(ui, "Unlink Clips", "") {
                        self.set_link(false);
                    }
                });
                ui.menu_button("Timeline", |ui| {
                    self.nesting_menu(ui);
                    for id in self.project.timelines.keys().copied().collect::<Vec<_>>() {
                        let name = self.project.timeline_name(id);
                        if menu_item(ui, &name, "") {
                            self.open_timeline(id);
                        }
                    }
                    ui.separator();
                    if menu_item(ui, "Split Clip at Playhead", "Ctrl+B") {
                        self.split_at_playhead();
                    }
                    if menu_item(ui, "Add Cross Dissolve", "Ctrl+T") {
                        self.add_transition_near_playhead(TransitionKind::CrossDissolve);
                    }
                    if menu_item(ui, "Add Text", "Ctrl+Shift+T") {
                        self.add_title_at_playhead(0);
                    }
                    ui.separator();
                    if menu_item(ui, "Previous Keyframe", "[") {
                        self.jump_keyframe(false);
                    }
                    if menu_item(ui, "Next Keyframe", "]") {
                        self.jump_keyframe(true);
                    }
                    ui.separator();
                    if menu_item(ui, "Add Video Track", "") {
                        self.project.add_track(TrackKind::Video);
                        self.mark_edit();
                    }
                    if menu_item(ui, "Add Audio Track", "") {
                        self.project.add_track(TrackKind::Audio);
                        self.mark_edit();
                    }
                    ui.separator();
                    ui.checkbox(&mut self.snapping, "Snapping (N)");
                    ui.checkbox(&mut self.linked_selection, "Linked Selection (Ctrl+Shift+L)");
                    ui.separator();
                    if menu_item(ui, "Mark In", "I") {
                        self.on_key(Key::I, Modifiers::NONE, false);
                    }
                    if menu_item(ui, "Mark Out", "O") {
                        self.on_key(Key::O, Modifiers::NONE, false);
                    }
                    if menu_item(ui, "Clear In and Out", "Alt+X") {
                        self.on_key(Key::X, Modifiers::ALT, false);
                    }
                    ui.separator();
                    if menu_item(ui, "Zoom In", "=") {
                        self.tl.zoom_by(1.5);
                    }
                    if menu_item(ui, "Zoom Out", "-") {
                        self.tl.zoom_by(1.0 / 1.5);
                    }
                    if menu_item(ui, "Zoom to Fit", "Shift+Z") {
                        self.tl.fit_pending = true;
                    }
                });
                if self.project.active != 0 {
                    ui.label(truncate(&self.project.timeline_name(self.project.active),24));
                    if ui.button("Back to Main").clicked() {
                        self.open_timeline(0);
                    }
                }
                ui.menu_button("Project", |ui| {
                    if menu_item(ui, "Project Settings…", "") {
                        self.show_settings = true;
                    }
                    if menu_item(ui, "Show Project Folder", "") {
                        library::open_path(&self.project.root);
                    }
                });
            }
            ui.menu_button("Help", |ui| {
                if menu_item(ui, "Keyboard Shortcuts", "") {
                    self.show_shortcuts = true;
                }
                if menu_item(ui, "About", "") {
                    self.show_about = true;
                }
            });
            if open {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    let deliver = ui.add(
                        egui::Button::new(egui::RichText::new("⮩ Export").color(theme::TEXT))
                            .fill(egui::Color32::from_rgb(0x3a, 0x3a, 0x42)),
                    );
                    if deliver.on_hover_text("Render the timeline to a file (Ctrl+E)").clicked() {
                        self.export_ui.open = true;
                    }
                    ui.add_space(12.0);
                    let (state, tip) = if self.unsaved {
                        ("•", "Unsaved changes")
                    } else {
                        ("✔", "Saved")
                    };
                    ui.label(egui::RichText::new(state).color(theme::TEXT_DIM)).on_hover_text(tip);
                    ui.label(egui::RichText::new(&self.project.name).color(theme::TEXT_DIM))
                        .on_hover_text(self.project_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default());
                });
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            let msg = match &self.status {
                Some((m, t)) if t.elapsed() < Duration::from_secs(6) => m.clone(),
                _ if self.project_path.is_none() => {
                    "Projects are plain folders: keep them in a synced folder to work on any device".into()
                }
                _ => {
                    if self.pool.is_empty() {
                        "Import media to start (File ▸ Import Media, or drop files on the window)".into()
                    } else if self.project.is_empty() {
                        "Drag clips from the media pool onto the timeline, or double-click to append".into()
                    } else {
                        "Space play · B blade · Ctrl+B split · Ctrl+T dissolve · Del delete · Ctrl+Z undo".into()
                    }
                }
            };
            ui.label(egui::RichText::new(msg).small().color(theme::TEXT_DIM));
            if self.project_path.is_none() {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let s = &self.project.settings;
                let pending = self.workers.pending();
                let info = format!(
                    "{}×{} · {} fps · preview {}×{} · {:.1} ms{}",
                    s.width,
                    s.height,
                    s.fps.label(),
                    self.preview_size.0,
                    self.preview_size.1,
                    self.render_ms,
                    if pending > 0 { format!(" · analysing {pending} files") } else { String::new() }
                );
                ui.label(egui::RichText::new(info).small().color(theme::TEXT_DIM));
                if let Some(job) = &self.export_ui.job
                    && job.is_running()
                {
                    let done = job.done.load(std::sync::atomic::Ordering::Relaxed);
                    let frac = done as f32 / job.total.max(1) as f32;
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .desired_width(140.0)
                            .text(format!("Exporting {:.0}%", frac * 100.0)),
                    );
                }
            });
        });
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        if self.frame_no % 30 == 1 {
            let title = match &self.project_path {
                Some(_) => pppsllc_common::widgets::window_title(
                    &self.project.name,
                    self.unsaved,
                    "PPPSLLC Kubrick",
                ),
                None => "PPPSLLC Kubrick".into(),
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_ok && self.unsaved {
            if self.settings.autosave && self.save() {
                return;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
    }

    fn pending_dialog(&mut self, ctx: &egui::Context) {
        let Some(what) = self.pending.clone() else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading("Unsaved changes");
            ui.add_space(6.0);
            ui.label("The project has changes that are not saved.");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    choice = Some(1);
                }
                if ui.button("Don't Save").clicked() {
                    choice = Some(2);
                }
                if ui.button("Cancel").clicked() {
                    choice = Some(0);
                }
            });
        });
        match choice {
            Some(1) => {
                self.pending = None;
                if self.save() {
                    self.run_pending(what);
                }
            }
            Some(2) => {
                self.pending = None;
                self.unsaved = false;
                self.run_pending(what);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }

    /// "Save a Copy As" name prompt.
    fn copy_as_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.copy_as.take() else {
            return;
        };
        let mut done = None;
        egui::Modal::new(egui::Id::unique("copy-as")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Save a copy of this timeline");
            ui.add_space(6.0);
            ui.label("The copy is saved next to this one and uses the same media.");
            ui.add_space(8.0);
            let r = ui.text_edit_singleline(&mut name);
            r.request_focus();
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save Copy").clicked() || enter {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
        });
        match done {
            Some(true) if !name.trim().is_empty() => self.save_copy_as(&name),
            Some(_) => {}
            None => self.copy_as = Some(name),
        }
    }

    /// Floating preview under the cursor while dragging from the media pool or effects.
    fn drag_preview(&self, ctx: &egui::Context) {
        let Some(payload) = egui::DragAndDrop::payload::<DragPayload>(ctx) else {
            return;
        };
        let Some(pos) = ctx.pointer_latest_pos() else {
            return;
        };
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("dnd-preview"),
        ));
        let label = match &*payload {
            DragPayload::Media(rel) => file_name(rel).to_string(),
            DragPayload::Transition(k) => k.name().to_string(),
            DragPayload::Title(i) => panels::title_presets()[*i].0.to_string(),
            DragPayload::Solid => "Solid Color".into(),
        };
        let mut rect =
            egui::Rect::from_min_size(pos + egui::vec2(14.0, 10.0), egui::vec2(150.0, 24.0));
        if let DragPayload::Media(rel) = &*payload
            && let Some(t) = self.thumbs.get(rel)
        {
            rect = egui::Rect::from_min_size(rect.min, egui::vec2(112.0, 63.0 + 20.0));
            painter.rect_filled(rect, 4.0, theme::PANEL_HI.gamma_multiply(0.95));
            let img =
                egui::Rect::from_min_size(rect.min + egui::vec2(4.0, 4.0), egui::vec2(104.0, 58.5));
            painter.image(
                t.id(),
                img,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE.gamma_multiply(0.9),
            );
        } else {
            painter.rect_filled(rect, 4.0, theme::PANEL_HI.gamma_multiply(0.95));
        }
        painter.text(
            egui::pos2(rect.left() + 6.0, rect.bottom() - 11.0),
            egui::Align2::LEFT_CENTER,
            truncate(&label, 22),
            egui::FontId::proportional(11.5),
            theme::TEXT,
        );
    }

    /// Banners for sync events: the file changed elsewhere while there are local edits, or
    /// Syncthing kept a conflicting copy.
    fn sync_banner(&mut self, ui: &mut egui::Ui) {
        if self.external.is_some() {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("⚠").color(theme::ACCENT));
                ui.label("This project was changed on another device while you were editing here.");
                if ui.button("Load Their Version").clicked()
                    && let Some(theirs) = self.external.take()
                {
                    self.apply_external(
                        theirs,
                        "Loaded the other device's version (Ctrl+Z undoes it)",
                    );
                }
                if ui.button("Keep Mine").clicked() {
                    self.external = None;
                    self.unsaved = true;
                    self.save();
                }
            });
        }
        for copy in self.conflicts.clone() {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("⚠").color(theme::ACCENT));
                let name = copy
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.label(format!("Your sync tool kept a conflicting version: {name}"));
                if ui
                    .button("Use That Version")
                    .on_hover_text("Undo (Ctrl+Z) brings this one back")
                    .clicked()
                {
                    self.use_conflict_copy(&copy);
                }
                if ui
                    .button("Keep This One")
                    .on_hover_text("Deletes the conflicting copy")
                    .clicked()
                {
                    self.discard_conflict_copy(&copy);
                }
                if ui.button("Show").clicked() {
                    library::reveal(&copy);
                }
            });
        }
    }

    /// Development aid used for screenshots: builds a small edit from the media pool.
    fn dev_automation(&mut self, ctx: &egui::Context) {
        let pool_ready = self.scanned
            && !self.pool.is_empty()
            && self
                .pool
                .iter()
                .all(|p| !matches!(p.state, PoolState::Probing));
        if self.start.demo && self.demo_stage == 0 && pool_ready {
            self.demo_stage = 1;
            let vids: Vec<String> = self
                .pool
                .iter()
                .filter(|p| p.info().is_some_and(|i| i.kind == MediaKind::Video))
                .map(|p| p.rel.clone())
                .take(3)
                .collect();
            for v in &vids {
                self.append_media(v);
            }
            let v1 = self.project.tracks_of(TrackKind::Video)[0];
            if let Some(first) = self.project.tracks[v1].clips.first().map(|c| c.id)
                && let Some(c) = self.project.clip_mut(first)
            {
                // A slow push-in, to show keyframes on the timeline.
                let end = c.duration - 1;
                c.props.zoom.toggle_key(0);
                c.props.zoom.toggle_key(end);
                c.props.zoom.set(end, 1.25);
                c.props.x.toggle_key(0);
                c.props.x.toggle_key(end);
                c.props.x.set(end, -80.0);
            }
            if let Some(second) = self.project.tracks[v1].clips.get(1).map(|c| c.id) {
                let d = default_transition_frames(self.fps());
                self.project
                    .add_transition_at_cut(second, TransitionKind::CrossDissolve, d);
            }
            let fps = self.fps();
            self.playhead = fps.nominal() * 2;
            self.add_title_at_playhead(1);
            self.playhead = fps.nominal() * 3;
            if let Some(first) = self.project.tracks[v1].clips.first().map(|c| c.id) {
                self.select_only([first]);
            }
            self.mark_edit();
            self.tl.fit_pending = true;
        }
        if let Some(path) = self.start.screenshot.clone() {
            let ready = self.frame_no > 20
                && self.workers.pending() == 0
                && (self.project_path.is_none()
                    || pool_ready
                    || self.scanned && self.pool.is_empty())
                && (!self.start.demo || self.demo_stage >= 1);
            if ready {
                self.demo_stage += 1;
                if self.demo_stage == 30 {
                    ctx.request_screenshot(move |img| {
                        let [w, h] = img.resolution();
                        let bytes: &[u8] = bytemuck::cast_slice(img.pixels());
                        if let Err(e) = crate::export::save_png(bytes, w as u32, h as u32, &path) {
                            eprintln!("screenshot failed: {e:#}");
                        }
                        std::process::exit(0);
                    });
                }
            }
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }
}

/// Media files under `dir` (a few levels deep) with their subfolder path relative to it.
fn media_files_under(dir: &Path) -> Vec<(PathBuf, Vec<String>)> {
    fn walk(dir: &Path, sub: &mut Vec<String>, depth: u32, out: &mut Vec<(PathBuf, Vec<String>)>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let Some(name) = p.file_name().and_then(|n| n.to_str()).map(String::from) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            if p.is_dir() {
                if depth < 3 {
                    sub.push(name);
                    walk(&p, sub, depth + 1, out);
                    sub.pop();
                }
            } else if media::is_media(&p) {
                out.push((p, sub.clone()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut Vec::new(), 0, &mut out);
    out
}

pub use pppsllc_common::widgets::{menu_item, truncate};

impl eframe::App for EditorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frame_no += 1;
        self.poll(&ctx);
        self.begin_interaction(&ctx);
        if !ctx.egui_wants_keyboard_input() {
            self.shortcuts(&ctx);
        }
        self.handle_file_drops(&ctx);
        self.handle_close(&ctx);

        egui::Panel::top("menu")
            .frame(
                egui::Frame::new()
                    .fill(theme::HEADER)
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status")
            .exact_size(24.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::HEADER)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(ui, |ui| self.status_bar(ui));
        if self.project_path.is_none() {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::BG))
                .show(ui, |ui| self.browser_ui(ui));
        } else {
            if self.external.is_some() || !self.conflicts.is_empty() {
                egui::Panel::top("sync")
                    .frame(
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgb(0x3a, 0x2c, 0x1c))
                            .inner_margin(egui::Margin::symmetric(10, 4)),
                    )
                    .show(ui, |ui| self.sync_banner(ui));
            }
            egui::Panel::bottom("timeline")
                .resizable(true)
                .default_size(340.0)
                .size_range(200.0..=900.0)
                .frame(egui::Frame::new().fill(theme::BG))
                .show(ui, |ui| self.timeline_ui(ui));
            egui::Panel::left("left")
                .resizable(true)
                .default_size(310.0)
                .size_range(220.0..=700.0)
                .frame(egui::Frame::new().fill(theme::PANEL))
                .show(ui, |ui| self.left_panel(ui));
            egui::Panel::right("inspector")
                .resizable(true)
                .default_size(300.0)
                .size_range(240.0..=600.0)
                .frame(egui::Frame::new().fill(theme::PANEL))
                .show(ui, |ui| self.inspector(ui));
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::BG))
                .show(ui, |ui| self.viewer(ui));
        }

        self.windows(&ctx);
        self.pending_dialog(&ctx);
        self.copy_as_dialog(&ctx);
        self.drag_preview(&ctx);
        self.end_interaction(&ctx);
        self.sync_engine();
        if self.playing || self.workers.pending() > 0 || self.importer.state.lock().busy() {
            ctx.request_repaint();
        }
        if self.unsaved {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if self.export_ui.job.as_ref().is_some_and(|j| j.is_running()) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.update_title(&ctx);
        self.dev_automation(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.unsaved && self.settings.autosave {
            self.save();
        }
        self.settings.save();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }
}
