//! Never losing a project: what stops a save, backups, and the banners and windows about them.

use super::*;
use crate::{backup, check, upgrade};

/// How often the previous save is kept while editing.
const BACKUP_EVERY: Duration = Duration::from_secs(300);

/// What is known about the project file on disk.
#[derive(Default)]
pub(super) struct DiskState {
    /// Its exact contents when it was last read or written.
    pub bytes: Option<Vec<u8>>,
    /// It changed into something that can't be read. Cleared when it can be again.
    pub broken: Option<String>,
    /// Why it must not be overwritten (see [`Project::problems`]).
    pub read_only: Vec<String>,
    pub last_backup: Option<Instant>,
    /// Media that is only a link to a file elsewhere.
    pub links: Vec<String>,
    /// The project has folders with the old names, and the user may want to rename them.
    pub offer_upgrade: bool,
}

impl EditorApp {
    /// Why the project can't be saved right now.
    pub(super) fn save_blocked(&self) -> Option<String> {
        if let Some(why) = self.disk.read_only.first() {
            Some(format!(
                "Not saved: the project is read-only, because {why}"
            ))
        } else if self.disk.broken.is_some() {
            Some("Not saved: the project file on disk can't be read".into())
        } else if self.external.is_some() {
            Some("Not saved: choose which version to keep first".into())
        } else {
            None
        }
    }

    /// Writes the project file if it changed. Returns false on failure.
    pub(super) fn save(&mut self) -> bool {
        let Some(path) = self.project_path.clone() else {
            return false;
        };
        let json = self.project.to_json();
        if self.save_blocked().is_none() && json == self.saved_json && path.exists() {
            self.unsaved = false;
            return true;
        }
        match self.write_project(&path) {
            Ok(()) => {
                self.saved_json = json;
                self.unsaved = false;
                true
            }
            Err(e) => {
                self.set_status(e);
                // Autosave tries again in a moment, not on every frame.
                self.last_edit = Instant::now();
                false
            }
        }
    }

    /// Replaces the file, after making sure that loses nothing: it must still be what we last
    /// read or wrote, and there has to be a backup of it.
    fn write_project(&mut self, path: &Path) -> Result<(), String> {
        let failed = |e: &dyn std::fmt::Display| format!("Could not save: {e:#}");
        let blocked = |s: &Self| s.save_blocked().map_or(Ok(()), Err);
        blocked(self)?;
        match std::fs::read(path) {
            Ok(on_disk) => {
                if self.disk.bytes.as_ref() != Some(&on_disk) {
                    // Changed since the last scan: ask, as for any change from elsewhere.
                    self.unsaved = true;
                    self.reload_from_disk(path);
                    blocked(self)?;
                    if self.disk.bytes.as_ref() != Some(&on_disk) {
                        return Err("Not saved yet: the project file is changing".into());
                    }
                }
                if backup::is_old_format(&on_disk) {
                    backup::keep_original(path, &on_disk).map_err(|e| failed(&e))?;
                }
                if self
                    .disk
                    .last_backup
                    .is_none_or(|t| t.elapsed() > BACKUP_EVERY)
                {
                    backup::keep(path, &on_disk).map_err(|e| failed(&e))?;
                    self.disk.last_backup = Some(Instant::now());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(failed(&e)),
        }
        let file = self.project.to_file();
        library::write_atomic(path, file.as_bytes()).map_err(|e| failed(&e))?;
        self.disk.bytes = Some(file.into_bytes());
        self.disk_meta = file_meta(path);
        self.project.saved_with = Some(crate::format::SavedWith::current());
        Ok(())
    }

    /// Saves over whatever is on disk now, which is kept as a backup.
    pub(super) fn save_mine(&mut self) {
        self.external = None;
        self.disk.broken = None;
        self.disk.last_backup = None;
        self.unsaved = true;
        self.save();
    }

    /// The project file changed on disk: another device (through a sync tool) or another
    /// program saved it. Reload it, or ask when there are unsaved edits here.
    pub(super) fn check_external_change(&mut self) {
        let Some(path) = self.project_path.clone() else {
            return;
        };
        let meta = file_meta(&path);
        if meta.is_none() || meta == self.disk_meta {
            return;
        }
        self.disk_meta = meta;
        self.reload_from_disk(&path);
    }

    fn reload_from_disk(&mut self, path: &Path) {
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        if self.disk.bytes.as_ref() == Some(&bytes) {
            return;
        }
        let theirs = std::str::from_utf8(&bytes)
            .map_err(anyhow::Error::from)
            .and_then(|t| Project::from_json(t, &self.project.root));
        self.disk.bytes = Some(bytes);
        let theirs = match theirs {
            Ok(p) => p,
            Err(e) => {
                // Half written (then it changes again in a moment), damaged, or from a newer
                // version. Saving over it would lose it.
                self.external = None;
                self.disk.broken = Some(format!("{e:#}"));
                return;
            }
        };
        self.disk.broken = None;
        if theirs.problems.is_empty() && theirs.to_json() == self.saved_json {
            self.external = None;
        } else if self.unsaved {
            self.external = Some(theirs);
        } else {
            self.apply_external(theirs, "Updated with changes from another device");
        }
    }

    /// Switches to the version Syncthing kept as a conflict copy, then removes the copy. Both
    /// versions stay as backups.
    pub(super) fn use_conflict_copy(&mut self, copy: &Path) {
        let theirs = std::fs::read_to_string(copy)
            .map_err(anyhow::Error::from)
            .and_then(|t| Project::from_json(&t, &self.project.root));
        match theirs {
            Ok(p) if p.problems.is_empty() => {
                if let Some(why) = self.save_blocked() {
                    self.set_status(why);
                    return;
                }
                self.apply_external(
                    p,
                    "Switched to the other device's version (Ctrl+Z undoes it)",
                );
                self.disk.last_backup = None;
                self.saved_json.clear();
                self.unsaved = true;
                if self.save() {
                    self.discard_conflict_copy(copy);
                }
            }
            Ok(p) => self.set_status(format!("Can't use that version: {}", p.problems[0])),
            Err(e) => self.set_status(format!("Could not read {}: {e:#}", copy.display())),
        }
    }

    pub(super) fn discard_conflict_copy(&mut self, copy: &Path) {
        let Some(path) = &self.project_path else {
            return;
        };
        let result = std::fs::read(copy)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| backup::keep(path, &bytes))
            .and_then(|()| Ok(std::fs::remove_file(copy)?));
        match result {
            Ok(()) => self.conflicts.retain(|c| c != copy),
            Err(e) => self.set_status(format!("Could not remove {}: {e:#}", copy.display())),
        }
    }

    /// Goes back to a backup, as an undoable step.
    pub(super) fn restore_backup(&mut self, file: &Path) {
        if let Some(why) = self.save_blocked().filter(|_| self.disk.broken.is_none()) {
            self.set_status(why);
            return;
        }
        let root = self.project.root.clone();
        let old = std::fs::read_to_string(file)
            .map_err(anyhow::Error::from)
            .and_then(|t| Project::from_json(&t, &root));
        match old {
            Ok(mut p) if p.problems.is_empty() => {
                p.map_files(|rel| upgrade::current_path(&root, rel));
                self.apply_external(p, "Restored the backup (Ctrl+Z undoes it)");
                self.saved_json.clear();
                self.save_mine();
            }
            Ok(p) => self.set_status(format!("Can't restore it: {}", p.problems[0])),
            Err(e) => self.set_status(format!("Can't restore it: {e:#}")),
        }
    }

    /// Puts an unchanged backup next to the project, for opening with the version that made it.
    pub(super) fn extract_backup(&mut self, b: &backup::Backup) {
        let result = (|| -> anyhow::Result<PathBuf> {
            let root = &self.project.root;
            let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(&b.path)?)?;
            upgrade::update_paths(root, &mut file);
            let name = b.path.file_stem().unwrap_or_default().to_string_lossy();
            let dest = root.join(format!("{name}.{EXTENSION}"));
            anyhow::ensure!(!dest.exists(), "{} already exists", dest.display());
            let text = serde_json::to_string_pretty(&file)? + "\n";
            library::write_atomic(&dest, text.as_bytes())?;
            Ok(dest)
        })();
        match result {
            Ok(dest) => {
                self.set_status(format!("Saved {}", dest.display()));
                library::reveal(&dest);
            }
            Err(e) => self.set_status(format!("Could not copy the backup: {e:#}")),
        }
    }

    /// Renames the project's old folders to today's names.
    pub(super) fn upgrade_folders(&mut self) {
        let (Some(path), Some(config)) = (self.project_path.clone(), self.settings.dir.clone())
        else {
            return;
        };
        let busy = self.importer.state.lock().busy()
            || self.workers.pending() > 0
            || self.export_ui.job.as_ref().is_some_and(|j| j.is_running());
        if busy {
            self.set_status("Try again when the import, export or analysis is done");
            return;
        }
        if self.unsaved && !self.save() {
            return;
        }
        if let Some(why) = self.save_blocked() {
            self.set_status(why);
            return;
        }
        let root = self.project.root.clone();
        // Let go of the files first.
        self.close_project();
        self.engine.release_files();
        let result = upgrade::run(&root, &config);
        self.open_project(&path);
        match result {
            Ok(()) => self.set_status("The folders are now called videos and images"),
            Err(e) => self.set_status(format!("Could not rename the folders: {e:#}")),
        }
    }

    pub(super) fn has_banner(&self) -> bool {
        self.external.is_some()
            || !self.conflicts.is_empty()
            || self.disk.broken.is_some()
            || !self.disk.read_only.is_empty()
            || !self.disk.links.is_empty()
            || self.disk.offer_upgrade
    }

    /// Banners for everything that needs a decision: changes from other devices, a project that
    /// can't be saved, media that won't sync, old folder names.
    pub(super) fn banners(&mut self, ui: &mut egui::Ui) {
        let warning = |ui: &mut egui::Ui, text: &str| {
            ui.label(egui::RichText::new("⚠").color(theme::ACCENT));
            ui.label(text);
        };
        let copy_name = format!("{} copy", self.project.name);
        if let Some(why) = self.disk.read_only.first().cloned() {
            ui.horizontal_wrapped(|ui| {
                warning(ui, &format!("Read-only, so nothing gets lost: {why}."));
                if ui.button("Save a Copy As…").clicked() {
                    self.copy_as = Some(copy_name.clone());
                }
            });
        }
        if let Some(why) = self.disk.broken.clone() {
            ui.horizontal_wrapped(|ui| {
                warning(
                    ui,
                    &format!("The project file on disk can't be read, so your changes aren't being saved: {why}."),
                );
                if ui.button("Save a Copy As…").clicked() {
                    self.copy_as = Some(copy_name.clone());
                }
                if ui
                    .button("Replace It with Mine")
                    .on_hover_text("The file on disk is kept as a backup")
                    .clicked()
                {
                    self.save_mine();
                }
            });
        }
        if self.external.is_some() {
            ui.horizontal_wrapped(|ui| {
                warning(
                    ui,
                    "This project was changed on another device while you were editing here.",
                );
                if ui.button("Load Their Version").clicked()
                    && let Some(theirs) = self.external.take()
                {
                    self.apply_external(
                        theirs,
                        "Loaded the other device's version (Ctrl+Z undoes it)",
                    );
                }
                if ui
                    .button("Keep Mine")
                    .on_hover_text("Their version is kept as a backup")
                    .clicked()
                {
                    self.save_mine();
                }
            });
        }
        for copy in self.conflicts.clone() {
            ui.horizontal_wrapped(|ui| {
                let name = copy
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                warning(
                    ui,
                    &format!("Your sync tool kept a conflicting version: {name}"),
                );
                if ui
                    .button("Use That Version")
                    .on_hover_text("Undo (Ctrl+Z) brings this one back")
                    .clicked()
                {
                    self.use_conflict_copy(&copy);
                }
                if ui
                    .button("Keep This One")
                    .on_hover_text("Moves the conflicting copy to the backups")
                    .clicked()
                {
                    self.discard_conflict_copy(&copy);
                }
                if ui.button("Show").clicked() {
                    library::reveal(&copy);
                }
            });
        }
        if !self.disk.links.is_empty() {
            ui.horizontal_wrapped(|ui| {
                warning(
                    ui,
                    &format!(
                        "{} media file(s) are only links to files elsewhere, so they won't sync.",
                        self.disk.links.len()
                    ),
                );
                let busy = self.importer.state.lock().busy();
                if ui
                    .add_enabled(!busy, egui::Button::new("Copy into Project"))
                    .on_hover_text(self.disk.links.join("\n"))
                    .clicked()
                {
                    let root = self.project.root.clone();
                    for rel in &self.disk.links {
                        self.importer.replace_link(join_relative(&root, rel), &root);
                    }
                    self.watcher.rescan();
                }
            });
        }
        if self.disk.offer_upgrade {
            ui.horizontal_wrapped(|ui| {
                ui.label("This project uses the old folder names.");
                if ui
                    .button("Upgrade Project")
                    .on_hover_text(
                        "Renames video to videos and photos to images, and updates every project in the folder. Let your sync tool finish first.",
                    )
                    .clicked()
                {
                    self.upgrade_folders();
                }
                if ui
                    .button("Not Now")
                    .on_hover_text("Everything keeps working. It's also in the Project menu.")
                    .clicked()
                {
                    self.disk.offer_upgrade = false;
                    self.settings.keep_folder_names.push(self.project.root.clone());
                    self.settings.save();
                }
            });
        }
    }

    pub(super) fn safety_menu(&mut self, ui: &mut egui::Ui) {
        let Some(path) = self.project_path.clone() else {
            return;
        };
        if menu_item(ui, "Check Project…", "") {
            self.report = Some(check::check(&path));
        }
        if menu_item(ui, "Restore Backup…", "") {
            self.backups = Some(backup::list(&path));
        }
        if upgrade::is_needed(&self.project.root) && menu_item(ui, "Upgrade Folder Names", "") {
            self.upgrade_folders();
        }
    }

    pub(super) fn safety_windows(&mut self, ctx: &egui::Context) {
        let window = |title: &'static str| {
            egui::Window::new(title)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center() - egui::vec2(0.0, 80.0))
                .collapsible(false)
                .resizable(false)
        };
        if let Some(report) = self.report.take() {
            let mut open = true;
            window("Check Project").open(&mut open).show(ctx, |ui| {
                ui.set_width(520.0);
                if report.problems.is_empty() {
                    ui.label("✔ Everything is in the project folder and ready to sync.");
                }
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for line in &report.problems {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(egui::RichText::new("⚠").color(theme::ACCENT));
                                ui.label(line);
                            });
                        }
                    });
                ui.add_space(6.0);
                for line in &report.notes {
                    ui.label(egui::RichText::new(line).small().color(theme::TEXT_DIM));
                }
            });
            self.report = open.then_some(report);
        }
        if let Some(backups) = self.backups.take() {
            let mut open = true;
            let mut restore = None;
            let mut extract = None;
            window("Restore Backup").open(&mut open).show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label("Earlier versions of this project. Restoring one keeps what you have now as a backup.");
                ui.add_space(6.0);
                if backups.is_empty() {
                    ui.label("No backups yet. The first one is made when you save a change.");
                }
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for b in &backups {
                            ui.horizontal(|ui| {
                                if ui.button("Restore").clicked() {
                                    restore = Some(b.path.clone());
                                }
                                if ui
                                    .button("Copy Out")
                                    .on_hover_text("Puts it next to the project, unconverted, to open with the version that made it")
                                    .clicked()
                                {
                                    extract = Some(b.clone());
                                }
                                let mut text = browser::ago(b.modified);
                                if let Some(v) = b.original {
                                    text = format!("Before an upgrade (format {v}), {text}");
                                }
                                ui.label(text);
                                if let Some(s) = &b.saved_with {
                                    ui.label(
                                        egui::RichText::new(format!("saved with {s}"))
                                            .small()
                                            .color(theme::TEXT_DIM),
                                    );
                                }
                            });
                        }
                    });
            });
            if let Some(b) = &extract {
                self.extract_backup(b);
            }
            match restore {
                Some(file) => self.restore_backup(&file),
                None => self.backups = open.then_some(backups),
            }
        }
    }
}
