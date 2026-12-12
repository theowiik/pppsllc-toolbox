//! Drives the real editor UI with synthetic mouse and keyboard input.

use super::*;
use crate::testutil;
use egui::{Modifiers, Pos2, pos2, vec2};
use egui_kittest::Harness;

/// A fresh folder for one test: `<name>/` and a separate settings folder.
fn fresh_dirs(name: &str) -> (PathBuf, PathBuf) {
    let dir = testutil::media_dir().join("ui").join(name);
    let config = testutil::media_dir()
        .join("ui")
        .join(format!("{name}-config"));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&config);
    std::fs::create_dir_all(&dir).unwrap();
    (dir, config)
}

fn harness(start: StartOptions) -> Harness<'static, EditorApp> {
    crate::decode::init();
    Harness::builder()
        .with_size(vec2(1600.0, 940.0))
        .build_eframe(|cc| EditorApp::new(cc, start))
}

/// Steps until `done` holds (or fails after a few seconds).
fn wait_for(h: &mut Harness<'static, EditorApp>, what: &str, done: impl Fn(&EditorApp) -> bool) {
    for _ in 0..1500 {
        h.step();
        if done(h.state()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

/// The editor with a project folder holding counter.mp4 and bars.mov in Video/ and tone.wav
/// in Audio/, opened the way `pppsllc-kubrick <folder>` opens it.
fn editor(name: &str) -> Harness<'static, EditorApp> {
    let (dir, config) = fresh_dirs(name);
    for (src, bin) in [
        (testutil::counter(), "Video"),
        (testutil::bars(), "Video"),
        (testutil::tone(), "Audio"),
    ] {
        std::fs::create_dir_all(dir.join(bin)).unwrap();
        std::fs::copy(&src, dir.join(bin).join(src.file_name().unwrap())).unwrap();
    }
    let mut h = harness(StartOptions {
        path: Some(dir),
        config_dir: Some(config),
        ..Default::default()
    });
    wait_for(&mut h, "the media pool", |s| {
        s.pool.len() == 3 && s.pool.iter().all(|p| p.info().is_some()) && s.workers.pending() == 0
    });
    h.run_steps(4);
    h
}

fn drag(h: &mut Harness<'static, EditorApp>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for i in 1..=10 {
        h.hover_at(from + (to - from) * (i as f32 / 10.0));
        h.step();
    }
    h.drop_at(to);
    h.step();
    h.step();
}

fn click(h: &mut Harness<'static, EditorApp>, p: Pos2) {
    h.hover_at(p);
    h.step();
    h.drag_at(p);
    h.step();
    h.drop_at(p);
    h.step();
    // Let the double-click window pass.
    for _ in 0..30 {
        h.step();
    }
}

fn row(h: &Harness<'static, EditorApp>, kind: TrackKind, n: usize) -> egui::Rect {
    let s = h.state();
    let t = s.project.tracks_of(kind)[n];
    s.tl.row_rects.iter().find(|(tr, _)| *tr == t).unwrap().1
}

fn x_of(h: &Harness<'static, EditorApp>, frame: f64) -> f32 {
    let s = h.state();
    s.tl.x(s.tl.lanes, frame)
}

fn clips(h: &Harness<'static, EditorApp>, kind: TrackKind, n: usize) -> Vec<Clip> {
    let s = h.state();
    s.project.tracks[s.project.tracks_of(kind)[n]].clips.clone()
}

#[test]
fn rename_in_timeline_browser() {
    use egui_kittest::kittest::Queryable;
    let mut h = editor("timeline-rename");
    h.get_by_label("Timelines").click();
    h.run_steps(4);
    h.get_by_label("Rename").click();
    h.run_steps(4);
    h.state_mut().rename_timeline.as_mut().unwrap().1 = "Final cut".into();
    h.get_by_label("Save").click();
    h.run_steps(4);
    assert_eq!(h.state().project.timeline_name(0), "Final cut");
    h.state_mut().undo();
    assert_eq!(h.state().project.timeline_name(0), "Main Timeline");
}

#[test]
fn open_nested_timeline_and_undo_child_edit() {
    let mut h = editor("nested");
    let s = h.state_mut();
    s.append_media("Video/counter.mp4");
    let ids = s
        .project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(|c| c.id))
        .collect();
    let made = s.project.nest(&ids).unwrap();
    assert_eq!(made.len(), 2);
    let ClipSource::Timeline { id } = s.project.clip(made[0]).unwrap().source else {
        panic!()
    };
    s.open_timeline(id);
    h.run_steps(3);
    h.state_mut().playhead = 30;
    h.key_press_modifiers(Modifiers::CTRL, Key::B);
    h.run_steps(3);
    assert_eq!(clips(&h, TrackKind::Video, 0).len(), 2);
    h.state_mut().open_timeline(0);
    h.run_steps(3);
    h.state_mut().undo();
    assert_eq!(h.state().project.active, id);
    assert_eq!(clips(&h, TrackKind::Video, 0).len(), 1);
}

#[test]
fn edit_with_the_mouse() {
    let mut h = editor("mouse");
    // Opening a plain folder made it a project.
    let path = h.state().project_path.clone().expect("project open");
    assert_eq!(path.file_name().unwrap(), "mouse.vproj");

    // Drag counter.mp4 from the media pool to the start of V1.
    let tile = h.state().tile_rects["Video/counter.mp4"];
    let v1 = row(&h, TrackKind::Video, 0);
    let to = pos2(x_of(&h, 0.0) + 2.0, v1.center().y);
    drag(&mut h, tile.center(), to);
    let v = clips(&h, TrackKind::Video, 0);
    let a = clips(&h, TrackKind::Audio, 0);
    assert_eq!(v.len(), 1, "video clip placed");
    assert_eq!(a.len(), 1, "linked audio placed");
    assert_eq!(v[0].start, 0);
    assert_eq!(v[0].link, a[0].link);
    assert_eq!(v[0].media(), Some("Video/counter.mp4"));
    // The first clip sets the project format.
    assert_eq!(h.state().project.settings.width, 160);
    assert_eq!(h.state().project.settings.fps, Fps::new(30, 1));
    let dur = v[0].duration;
    assert_eq!(dur, 90);

    // Zoom to fit so the clip is wide on screen.
    h.key_press_modifiers(Modifiers::SHIFT, Key::Z);
    h.run_steps(3);

    // Blade (B) the clip in the middle; the linked audio is cut too.
    h.key_press(Key::B);
    h.step();
    let v1 = row(&h, TrackKind::Video, 0);
    let at = pos2(x_of(&h, 45.3), v1.center().y);
    click(&mut h, at);
    assert_eq!(
        clips(&h, TrackKind::Video, 0).len(),
        2,
        "blade splits video"
    );
    assert_eq!(
        clips(&h, TrackKind::Audio, 0).len(),
        2,
        "blade splits audio"
    );
    let right = &clips(&h, TrackKind::Video, 0)[1];
    assert_eq!(right.start, 45);
    assert_eq!(right.offset, 45);

    // Undo, redo.
    h.key_press_modifiers(Modifiers::CTRL, Key::Z);
    h.step();
    assert_eq!(
        clips(&h, TrackKind::Video, 0).len(),
        1,
        "undo restores the clip"
    );
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::Z);
    h.step();
    assert_eq!(
        clips(&h, TrackKind::Video, 0).len(),
        2,
        "redo cuts it again"
    );

    // Back to the selection tool; drag the right half 15 frames later (no snapping).
    h.key_press(Key::A);
    h.key_press(Key::N);
    h.step();
    let v1 = row(&h, TrackKind::Video, 0);
    let from = pos2(x_of(&h, 67.0), v1.center().y);
    let to = pos2(x_of(&h, 82.0), v1.center().y);
    drag(&mut h, from, to);
    let v = clips(&h, TrackKind::Video, 0);
    assert_eq!(v[1].start, 60, "moved right by 15 frames");
    let a = clips(&h, TrackKind::Audio, 0);
    assert_eq!(a[1].start, 60, "linked audio moved along");

    // Trim the right edge of the moved clip 10 frames shorter.
    let end = v[1].end() as f64;
    let v1 = row(&h, TrackKind::Video, 0);
    let from = pos2(x_of(&h, end) - 2.0, v1.center().y);
    let to = pos2(x_of(&h, end - 10.0) - 2.0, v1.center().y);
    drag(&mut h, from, to);
    let v = clips(&h, TrackKind::Video, 0);
    assert_eq!(v[1].end() as f64, end - 10.0, "trimmed right edge");

    // Ripple delete the moved clip (selected by the trim) and its audio.
    h.key_press_modifiers(Modifiers::SHIFT, Key::Delete);
    h.step();
    assert_eq!(clips(&h, TrackKind::Video, 0).len(), 1);
    assert_eq!(clips(&h, TrackKind::Audio, 0).len(), 1);

    // Everything was saved automatically, with paths relative to the project folder.
    wait_for(&mut h, "autosave", |s| !s.unsaved);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"path\": \"Video/counter.mp4\""), "{text}");
    let on_disk = Project::load(&path).unwrap();
    assert_eq!(on_disk.tracks, h.state().project.tracks);
}

#[test]
fn transitions_titles_and_keyboard() {
    let mut h = editor("keyboard");
    // Double-click appends to the end of the timeline.
    {
        let s = h.state_mut();
        s.append_media("Video/counter.mp4");
        s.append_media("Video/bars.mov");
    }
    h.run_steps(4);
    let v = clips(&h, TrackKind::Video, 0);
    assert_eq!(v.len(), 2);
    let cut = v[1].start;
    assert_eq!(cut, v[0].end());

    // Drag "Cross Dissolve" from the Effects tab onto the cut.
    h.state_mut().left_tab = LeftTab::Effects;
    h.run_steps(3);
    let item = h.state().effect_rects["Cross Dissolve"];
    let v1 = row(&h, TrackKind::Video, 0);
    let to = pos2(x_of(&h, cut as f64) + 1.0, v1.center().y);
    drag(&mut h, item.center(), to);
    let v = clips(&h, TrackKind::Video, 0);
    let tr = v[1].transition_in.expect("transition added at the cut");
    assert_eq!(tr.kind, TransitionKind::CrossDissolve);
    assert!(
        clips(&h, TrackKind::Audio, 0)[1].transition_in.is_some(),
        "linked audio gets a cross-fade"
    );

    // Ctrl+Shift+T adds a title on a free track above V1.
    h.state_mut().playhead = 10;
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::T);
    h.step();
    let titles = clips(&h, TrackKind::Video, 1);
    assert_eq!(titles.len(), 1);
    assert!(matches!(titles[0].source, ClipSource::Text(_)));
    assert_eq!(titles[0].start, 10);

    // Arrow keys move the playhead; Up/Down jump between edit points.
    h.state_mut().selection = Selection::default();
    h.key_press(Key::ArrowRight);
    h.step();
    assert_eq!(h.state().playhead, 11);
    h.key_press(Key::ArrowDown);
    h.step();
    assert!(h.state().playhead > 11);
    h.key_press(Key::Home);
    h.step();
    assert_eq!(h.state().playhead, 0);

    // Ctrl+B splits everything under the playhead; I/O set marks.
    h.state_mut().playhead = 20;
    h.key_press_modifiers(Modifiers::CTRL, Key::B);
    h.step();
    assert_eq!(clips(&h, TrackKind::Video, 0).len(), 3);
    assert_eq!(
        clips(&h, TrackKind::Video, 1).len(),
        2,
        "the title is split too"
    );
    h.key_press(Key::I);
    h.step();
    h.state_mut().playhead = 40;
    h.key_press(Key::O);
    h.step();
    assert_eq!(h.state().project.render_range(true), (20, 40));

    // Save, reopen, and the timeline is the same.
    let path = h.state().project_path.clone().unwrap();
    assert!(h.state_mut().save());
    let before = h.state().project.tracks.clone();
    h.state_mut().open_project(&path);
    assert_eq!(h.state().project.tracks, before);
}

#[test]
fn keyframes_in_the_inspector_viewer_and_timeline() {
    let mut h = editor("keyframes");
    h.state_mut().append_media("Video/counter.mp4");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Z);
    h.run_steps(4);
    let id = clips(&h, TrackKind::Video, 0)[0].id;

    // Select the clip, go to frame 0 and click Position X's keyframe button.
    let v1 = row(&h, TrackKind::Video, 0);
    let at = pos2(x_of(&h, 30.0), v1.center().y);
    click(&mut h, at);
    assert!(h.state().selection.clips.contains(&id));
    h.key_press(Key::Home);
    h.run_steps(2);
    let key_x = h.state().key_rects[&(id, Param::X)];
    click(&mut h, key_x.center());
    let c = h.state().project.clip(id).unwrap().clone();
    assert_eq!(c.props.x.keys.len(), 1, "keyframe added at frame 0");

    // At frame 60, dragging the picture in the viewer adds a second keyframe.
    h.state_mut().set_playhead(60);
    h.run_steps(2);
    let view = h.state().viewer_rect;
    let scale = view.width() / h.state().project.settings.width as f32;
    drag(&mut h, view.center(), view.center() + vec2(40.0, 0.0));
    let c = h.state().project.clip(id).unwrap().clone();
    assert_eq!(
        c.props.x.keys.iter().map(|k| k.frame).collect::<Vec<_>>(),
        vec![0, 60]
    );
    // egui starts a drag after a few pixels, so not quite all 40 count.
    let moved = 40.0 / scale;
    let x60 = c.props.x.at(60.0);
    assert!(x60 > moved * 0.8 && x60 <= moved + 0.5, "{x60} vs {moved}");
    assert!(
        (c.props.x.at(30.0) - x60 / 2.0).abs() < 0.01,
        "halfway in between"
    );

    // Drag the second keyframe's marker along the clip from frame 60 to 75.
    let v1 = row(&h, TrackKind::Video, 0);
    let y = v1.bottom() - 7.0;
    let (from, to) = (pos2(x_of(&h, 60.0), y), pos2(x_of(&h, 75.0), y));
    drag(&mut h, from, to);
    let c = h.state().project.clip(id).unwrap().clone();
    assert_eq!(
        c.props.x.keys.iter().map(|k| k.frame).collect::<Vec<_>>(),
        vec![0, 75]
    );

    // [ and ] jump between keyframes.
    h.key_press(Key::Home);
    h.step();
    h.key_press(Key::CloseBracket);
    h.step();
    assert_eq!(h.state().playhead, 75);
    h.key_press(Key::OpenBracket);
    h.step();
    assert_eq!(h.state().playhead, 0);

    // The animation is in the file and survives a reload.
    let path = h.state().project_path.clone().unwrap();
    assert!(h.state_mut().save());
    assert!(std::fs::read_to_string(&path).unwrap().contains("\"keys\""));
    h.state_mut().open_project(&path);
    let c2 = h.state().project.clip(id).unwrap();
    assert_eq!(c2.props.x, c.props.x);
}

#[test]
fn projects_import_copies_and_sync() {
    let (lib, config) = fresh_dirs("library");
    let alpha = library::create_project(&lib, "Alpha").unwrap();
    let beta = library::create_project(&lib, "Beta").unwrap();
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("settings.json"),
        serde_json::json!({ "projects_folder": lib }).to_string(),
    )
    .unwrap();
    let mut h = harness(StartOptions {
        config_dir: Some(config),
        ..Default::default()
    });
    // The project browser lists both projects; clicking one opens it.
    wait_for(&mut h, "the project list", |s| s.browser.rows.len() == 2);
    let row = h
        .state()
        .browser
        .rows
        .iter()
        .find(|(p, _)| *p == beta)
        .unwrap()
        .1;
    click(&mut h, row.center());
    assert_eq!(h.state().project_path.as_deref(), Some(beta.as_path()));
    assert_eq!(h.state().project.name, "Beta");
    assert!(alpha.exists());

    // Importing (as when dropping a file on the window) copies the file into audio/.
    let src = testutil::tone();
    h.state_mut().import_paths(vec![src.clone()]);
    wait_for(&mut h, "the copied file in the pool", |s| {
        s.pool
            .iter()
            .any(|p| p.rel == "audio/tone.wav" && p.info().is_some())
    });
    let copied = beta.parent().unwrap().join("audio").join("tone.wav");
    assert_eq!(
        std::fs::read(&copied).unwrap(),
        std::fs::read(&src).unwrap()
    );
    h.state_mut().append_media("audio/tone.wav");
    wait_for(&mut h, "autosave", |s| !s.unsaved);

    // Another device edits the project (a sync tool replaces the file): it reloads.
    let mut theirs = Project::load(&beta).unwrap();
    let a1 = theirs.tracks_of(TrackKind::Audio)[0];
    theirs.tracks[a1].clips[0].start = 50;
    library::write_atomic(&beta, theirs.to_json().as_bytes()).unwrap();
    wait_for(&mut h, "the reload", |s| {
        clips_of(s, a1).first().is_some_and(|c| c.start == 50)
    });
    // Undo goes back to this device's version.
    h.key_press_modifiers(Modifiers::CTRL, Key::Z);
    h.step();
    assert_eq!(clips_of(h.state(), a1)[0].start, 0);

    // A sync conflict copy shows up; keeping this version deletes it.
    let conflict = beta.with_file_name("Beta.sync-conflict-20261211-101010-ABCDEFG.vproj");
    std::fs::write(&conflict, theirs.to_json()).unwrap();
    wait_for(&mut h, "the conflict banner", |s| {
        s.conflicts == vec![conflict.clone()]
    });
    h.state_mut().discard_conflict_copy(&conflict);
    assert!(!conflict.exists());

    // Media that hasn't synced yet shows as offline, and appears when it arrives.
    std::fs::rename(&copied, copied.with_extension("bak")).unwrap();
    wait_for(&mut h, "offline media", |s| s.is_offline("audio/tone.wav"));
    std::fs::rename(copied.with_extension("bak"), &copied).unwrap();
    wait_for(&mut h, "media back online", |s| {
        !s.is_offline("audio/tone.wav")
    });
}

fn clips_of(s: &EditorApp, track: usize) -> Vec<Clip> {
    s.project.tracks[track].clips.clone()
}
