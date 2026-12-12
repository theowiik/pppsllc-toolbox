# AGENTS.md

Guidance for agents working in `pppsllc-kubrick/`.
It is one of the two desktop apps, next to PPPSLLC Mozart: read `../AGENTS.md` first for the workspace, the shared `pppsllc-common` crate and the commands.
`README.md` is the user-facing description and `FORMAT.md` documents the project file.

## What it is

A lightweight video editor laid out like DaVinci Resolve's Edit page: media pool and effects on the left, viewer in the middle, inspector on the right, timeline at the bottom.
Its selling point is that projects are plain folders with readable files, so they sync between computers.

```sh
# in desktop/
cargo run --release -p pppsllc-kubrick                    # project list
cargo run --release -p pppsllc-kubrick -- ~/Videos/trip   # a folder: its project, or it becomes one
cargo test -p pppsllc-kubrick                             # needs the ffmpeg CLI (the dev shell has it)
cargo test --release -p pppsllc-kubrick bench -- --ignored --nocapture --test-threads=1   # benchmarks
```

## How it works

- `model.rs` is the edit as plain data.
  Positions are whole frames at the project rate.
  A clip's `offset` is where it starts inside its content, and keyframe frames count in the content too, so trimming or splitting never moves an animation.
  Every edit operation lives there and ends with `validate()`.
- Media is referenced by a `/`-separated path relative to the project file (`Project::media_path` makes it absolute).
  `Project::media` holds probe results for every file seen in the folder; `to_json` writes only the ones the timeline uses.
- The project file format is documented in `FORMAT.md`, and the test `format_doc_example_loads` checks its example against what the editor writes.
  New fields need `#[serde(default)]` and `skip_serializing_if` for their default, so old files load and unchanged files stay byte-identical (quiet for sync tools and diffs).
  Bump `FORMAT_VERSION` only for changes old readers would misread.
- The format id is still `video-editor-project`, from before the app was called PPPSLLC Kubrick: leave it, or every existing project stops loading.
  Old settings folders (`peter-suite/video-editor`) are moved to `<config>/pppsllc-kubrick` on start (`files::adopt_old_dir`); PPPSLLC Mozart does the same for `~/Music/music-maker`.
- The media pool is the project folder.
  `media::Watcher` rescans it about once a second on a thread (also catching files a sync tool drops in), and `Importer` copies files in through hidden `.part` files.
  The same scan watches the project file: a change from another computer is reloaded as an undoable step (`apply_external`), and Syncthing's `*.sync-conflict-*` copies get a banner.
- Saving is atomic (`pppsllc_common::files::write_atomic`) and automatic: 0.8 s after the last edit, never mid-drag.
- `render.rs` composites a frame for both the preview and the export.
  Still clips are decoded at their exact size and copied; moving, zooming or rotated clips are decoded at a √2 size step and drawn by a bilinear sampler (`draw_transformed`).
  Missing files draw a red Media Offline placeholder.
- `export.rs` encodes in-process with FFmpeg's libraries.
  `detect_codecs` test-encodes a few frames with every encoder this FFmpeg has, so only working ones (GPU ones included) are offered.
- Undo snapshots `EditState` when an interaction (mouse press, key) starts and stores it when the interaction changed something.
- The UI tests (`ui/tests.rs`) drive the real app with egui_kittest, which panics on characters the fonts can't draw.
  Glyphs that aren't in Geist or egui's fonts (◆, ⌘, …) are drawn with shapes instead.

## Platforms

The code avoids anything Linux-only: folders come from `pppsllc_common::files`, files open with `open_path`/`reveal`, file names are made portable on import, and release builds on Windows use the GUI subsystem and attach to the parent console for `--export`.
Its workflow (`.github/workflows/pppsllc-kubrick.yml`) runs the tests on Windows and macOS too and builds the downloads there, but only Linux is tried by hand: say so when a change can't be checked on macOS or Windows locally, and check the workflow run.
