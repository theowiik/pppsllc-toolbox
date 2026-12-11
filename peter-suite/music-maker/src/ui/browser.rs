//! The browser on the left: instruments, projects and the sample folders.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Id, Order, RichText, Sense, Ui, vec2};

use super::widgets::*;
use super::{App, Pending, home_dir, load_sample_cached, projects_dir};
use crate::project::InstrumentKind;
use crate::sample::{SampleData, is_audio_file};

/// Drag and drop payload: a sample file dragged from the browser.
pub struct SamplePayload(pub PathBuf);

struct Entry {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

pub struct BrowserState {
    root: PathBuf,
    root_text: String,
    listings: HashMap<PathBuf, Vec<Entry>>,
    samples: Vec<(PathBuf, Arc<SampleData>)>,
    projects: Option<Vec<PathBuf>>,
}

impl BrowserState {
    pub fn new() -> Self {
        let music = home_dir().join("Music");
        let root = if music.is_dir() { music } else { home_dir() };
        BrowserState {
            root_text: root.to_string_lossy().into_owned(),
            root,
            listings: HashMap::new(),
            samples: Vec::new(),
            projects: None,
        }
    }

    pub fn refresh(&mut self) {
        self.listings.clear();
        self.projects = None;
    }

    pub fn load_sample(&mut self, path: &Path) -> Result<Arc<SampleData>, String> {
        load_sample_cached(&mut self.samples, path)
    }

    fn listing(&mut self, dir: &Path) -> &[Entry] {
        self.listings.entry(dir.to_path_buf()).or_insert_with(|| {
            let mut entries: Vec<Entry> = std::fs::read_dir(dir)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .filter_map(|e| {
                            let path = e.path();
                            let name = e.file_name().to_string_lossy().into_owned();
                            if name.starts_with('.') {
                                return None;
                            }
                            let is_dir = path.is_dir();
                            (is_dir || is_audio_file(&path)).then_some(Entry { path, name, is_dir })
                        })
                        .collect()
                })
                .unwrap_or_default();
            entries.sort_by(|a, b| {
                b.is_dir
                    .cmp(&a.is_dir)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            entries
        })
    }
}

pub fn list_projects(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

enum BrowserAction {
    AddChannel(InstrumentKind),
    Open(PathBuf),
    Preview(PathBuf),
    AddSample(PathBuf),
    SetRoot(PathBuf),
}

impl App {
    pub(super) fn browser_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Browser").strong().size(14.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Refresh").clicked() {
                    self.browser.refresh();
                }
            });
        });
        ui.separator();
        let mut actions = Vec::new();
        egui::ScrollArea::vertical()
            .id_salt("browser")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::CollapsingHeader::new(RichText::new("Instruments").color(ACCENT))
                    .default_open(true)
                    .show(ui, |ui| {
                        for kind in InstrumentKind::ALL {
                            let r = ui.add(egui::Label::new(kind.name()).sense(Sense::click()));
                            let r =
                                r.on_hover_text(format!("{} (click to add)", kind.description()));
                            if r.clicked() {
                                actions.push(BrowserAction::AddChannel(kind));
                            }
                        }
                    });
                egui::CollapsingHeader::new(RichText::new("Projects").color(ACCENT))
                    .default_open(true)
                    .show(ui, |ui| {
                        let dir = projects_dir();
                        let projects = self
                            .browser
                            .projects
                            .get_or_insert_with(|| list_projects(&dir));
                        if projects.is_empty() {
                            ui.label(
                                RichText::new(format!("Saved projects go in {}", dir.display()))
                                    .small()
                                    .color(TEXT_DIM),
                            );
                        }
                        for p in projects.iter() {
                            let name = p
                                .file_stem()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let current = self.path.as_deref() == Some(p.as_path());
                            let r = ui
                                .selectable_label(current, name)
                                .on_hover_text("Double click to open");
                            if r.double_clicked() {
                                actions.push(BrowserAction::Open(p.clone()));
                            }
                        }
                    });
                egui::CollapsingHeader::new(RichText::new("Samples").color(ACCENT))
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("Up")
                                .on_hover_text("Parent folder")
                                .clicked()
                                && let Some(parent) = self.browser.root.parent()
                            {
                                actions.push(BrowserAction::SetRoot(parent.to_path_buf()));
                            }
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut self.browser.root_text)
                                    .desired_width(ui.available_width()),
                            );
                            if r.lost_focus() {
                                actions.push(BrowserAction::SetRoot(PathBuf::from(
                                    self.browser.root_text.trim(),
                                )));
                            }
                        });
                        ui.label(
                            RichText::new(
                                "Click: preview · Double click: new channel · Drag onto a channel",
                            )
                            .small()
                            .color(TEXT_DIM),
                        );
                        let root = self.browser.root.clone();
                        self.sample_tree(ui, &root, 0, &mut actions);
                    });
            });
        for a in actions {
            match a {
                BrowserAction::AddChannel(kind) => {
                    self.add_channel(kind);
                    self.show_rack = true;
                }
                BrowserAction::Open(path) => self.request(Pending::Open(path)),
                BrowserAction::Preview(path) => self.preview_sample(&path),
                BrowserAction::AddSample(path) => {
                    self.add_sample_channel(&path);
                    self.show_rack = true;
                }
                BrowserAction::SetRoot(path) => {
                    if path.is_dir() {
                        self.browser.root_text = path.to_string_lossy().into_owned();
                        self.browser.root = path;
                    } else {
                        self.set_status(format!("Not a folder: {}", path.display()));
                    }
                }
            }
        }
    }

    fn sample_tree(
        &mut self,
        ui: &mut Ui,
        dir: &Path,
        depth: usize,
        actions: &mut Vec<BrowserAction>,
    ) {
        if depth > 12 {
            return;
        }
        let entries: Vec<(PathBuf, String, bool)> = self
            .browser
            .listing(dir)
            .iter()
            .map(|e| (e.path.clone(), e.name.clone(), e.is_dir))
            .collect();
        if entries.is_empty() && depth == 0 {
            ui.label(
                RichText::new("No WAV files or folders here")
                    .small()
                    .color(TEXT_DIM),
            );
        }
        for (path, name, is_dir) in entries {
            if is_dir {
                egui::CollapsingHeader::new(&name)
                    .id_salt(&path)
                    .default_open(false)
                    .show(ui, |ui| {
                        self.sample_tree(ui, &path, depth + 1, actions);
                    });
            } else {
                let r = ui.add(
                    egui::Label::new(RichText::new(&name).color(TEXT))
                        .truncate()
                        .sense(Sense::click_and_drag()),
                );
                if r.drag_started() {
                    r.dnd_set_drag_payload(SamplePayload(path.clone()));
                }
                if r.dragged()
                    && let Some(p) = ui.ctx().pointer_interact_pos()
                {
                    egui::Area::new(Id::unique("sample_drag_label"))
                        .order(Order::Tooltip)
                        .fixed_pos(p + vec2(12.0, 4.0))
                        .interactable(false)
                        .show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(&name));
                        });
                }
                if r.double_clicked() {
                    actions.push(BrowserAction::AddSample(path.clone()));
                } else if r.clicked() {
                    actions.push(BrowserAction::Preview(path.clone()));
                }
            }
        }
    }
}
