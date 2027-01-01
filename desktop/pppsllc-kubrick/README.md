# PPPSLLC Kubrick

Cut videos together: put clips on a timeline, trim them, add transitions, titles and music, animate things with keyframes, and export a finished video.
It works like a lightweight DaVinci Resolve (what's called a non-linear editor), is written in Rust, and is one of the [desktop apps](../README.md) by PPPSLLC, so it looks and works like PPPSLLC Mozart next to it.

Its projects are plain folders, so you can keep them in a synced folder (Syncthing, Dropbox, a USB stick) and carry on editing on another computer.

## Projects are folders

```text
holiday/
  Holiday.vproj    the edit: readable JSON (see FORMAT.md)
  videos/          your clips
  images/          photos, logos and other still images
  audio/           music and sound
  fonts/           fonts the project brings along
  exports/         finished videos
  .kubrick/        backups of the edit
```

- When it starts you get a list of your projects; New project makes the folder above.
  New projects go to `pppsllc-kubrick` in your videos folder (`video-projects` if you have that from an older version).
  Click Change Folder… and pick a synced folder to see the same projects on every computer.
- Import (Ctrl+I, or drop files and folders on the window) copies files into the project, sorted into `videos`, `images` and `audio`.
  Files you put in the folder yourself, or that arrive by sync, show up in the media pool on their own.
- Every path in the project file is relative to the folder, so it opens anywhere, on Linux, macOS or Windows.
- Changes save automatically a moment after you make them (File ▸ Save Automatically turns it off).
- When the project is changed on another computer and the sync comes in, the open editor loads the new version, and Ctrl+Z goes back.
  If both sides were edited at the same time, Syncthing keeps a conflict copy; the editor shows it and lets you switch to it or delete it.
- A clip whose file hasn't synced yet shows as Media Offline (red) until the file arrives, and export waits for it.
- Opening a plain folder of clips (Open Folder…, or `pppsllc-kubrick ~/Videos/trip`) makes it a project in place, without copying anything.
- Thumbnails, waveforms and your settings stay on each computer, outside the project folder.
- Save a Copy As… makes a second edit in the same folder that uses the same media.

## Old projects and backups

Projects from every older version open, and nothing is written until you change something.

- **Converting**: the first time you save an older project, it's converted to the newest format.
  The original is kept in `.kubrick/backups/originals/` and never deleted.
- **Backups**: while you edit, earlier versions are kept too: the 20 newest, and one a day for 30 days.
  **Project → Restore Backup…** goes back to one, and Ctrl+Z undoes that.
  Backups hold the edit, not your media files.
- **No backup, no save**: if the backup can't be written, or the project file changed in a way Kubrick can't read, it doesn't save over it and tells you why.
- **Folder names**: older projects have `video` and `photos` instead of `videos` and `images`.
  They keep working as they are.
  **Upgrade Project** renames the folders and updates every project in them; do it on one computer, after your sync tool is done.
- **Check Project**: **Project → Check Project…** tells if something is missing, or wouldn't work on another computer.
  Media that is only a link to a file elsewhere gets a warning, with a button that copies the file in.

Every project remembers the exact build that saved it: see **Project → Project Settings…**.
To open one with the version that made it, click **Copy Out** in Restore Backup, then pick the copy under **Projects** in PPPSLLC Toolbox, which installs that version if needed.
Projects from before 0.4.0 don't say which version made them: for those, install it yourself under **Versions**.

Kubrick 0.3.0 doesn't have these protections, so update it on every computer that shares the project.

## Features

- **Timeline** in the style of Resolve's Edit page: video tracks above audio tracks, and a clip with sound lands on both as a linked pair.
  Drag clips in from the media pool, move them between tracks, trim either edge, cut with the blade (B) or at the playhead (Ctrl+B), ripple delete, copy and paste, snapping, track hide, mute and lock, in and out marks, and unlimited undo.
- **Transitions**: cross dissolve, dip to black or white, four wipes, two pushes, a zoom, heart, star, flip, glitch, and additive and non-additive dissolves.
  Drop one on a cut; linked audio gets a matching cross-fade.
  Every clip also has fade handles on its top corners.
- **Titles** with six fonts, outline, drop shadow and background box, and presets (title, lower third, subtitle, headline).
- **Keyframes** for zoom, position, rotation, opacity and volume (a slow push-in, a title that slides in, music that ducks under a voice).
  The diamond next to a value in the inspector adds a keyframe at the playhead; change the value at another frame and it animates between them.
  Keyframes show as diamonds along the bottom of a clip: click one to jump to it, drag it to move it, right-click it for linear, smooth or hold easing.
  [ and ] jump between keyframes, and dragging the picture in the viewer moves the clip (adding a keyframe when it is animated).
- **Effects** that can be keyframed: blur, glitch, invert, kaleidoscope, mirror, noise, pixelate, posterize, RGB split, shake, VHS and wave.
  Clips also have blend modes and colour correction, and sound has a low-pass filter.
- **Speed**: play a clip faster, slower or backwards, picture and sound together.
- **Playback** in real time with audio, which drives the clock so picture and sound stay in sync.
- **Export** with FFmpeg's libraries, built in (no separate ffmpeg program needed): H.264 or H.265 on the graphics card when there is one (NVIDIA NVENC, Apple VideoToolbox, AMD AMF, Intel Quick Sync), x264, x265, AV1 or ProRes, in three quality levels, at several sizes, for the whole timeline or the in/out range.
  Only the encoders that work on your computer are offered.

## Nested timelines

Open **Timelines** next to **Media Pool** to see every timeline in the project, its duration and which one you're editing.
Click a name to open that timeline.
Click **Rename**, type a name and press Enter or click **Save**.
Renaming a timeline updates every clip that uses it.

Select clips and choose **Timeline → Nest Selected Clips** to move them into a timeline inside the same project.
The group keeps its timing and appears in the parent as a video clip, an audio clip or a linked pair, depending on what you selected.
Kubrick leaves the selection alone if grouping it would overwrite other clips.

Right-click the group and choose **Open Selected Timeline** to edit its contents.
Use **Back to Main** or pick a timeline from the **Timeline** menu to switch views.
Copies of a group share the same timeline.
The parent clip keeps its original length, so drag its right edge out to show a longer edit.
Export renders the timeline you have open.
Saving always keeps all timelines in the same `.vproj` file.
Projects with nested timelines require a version of Kubrick that supports them.

## Running

The easiest way is a download from the releases page: see the [desktop README](../README.md#download).

With Nix, from `desktop/`:

```sh
nix run .#pppsllc-kubrick                      # from the repository root: nix run ./desktop#pppsllc-kubrick
nix run .#pppsllc-kubrick -- ~/Videos/trip     # open a folder as a project
```

Or in the development shell:

```sh
nix develop
cargo run --release -p pppsllc-kubrick
```

Command line:

```text
pppsllc-kubrick [PROJECT.vproj | FOLDER]
pppsllc-kubrick --export PROJECT.vproj OUTPUT [--codec NAME] [--quality high|standard|small] [--size WxH] [--range START-END]
pppsllc-kubrick --check PROJECT.vproj
pppsllc-kubrick --version
```

`--export` renders a project without opening a window.
`--range` exports only those timeline frames.
`--check` tells if a project opens and has all its files, without changing anything.
`--version` names the exact build.

## Importing from DaVinci Resolve

```text
python3 tools/resolve_import.py Project.db PROJECT_FOLDER OUTPUT.vproj
```

It reads a copy of Resolve's `Project.db` and writes a Kubrick project.
The media has to be inside the project folder (fonts in `fonts/`), and `ffprobe` and `zstd` on the `PATH`.
It prints what it could not carry over exactly.
Resolve's format is undocumented, so check the result.

## Windows and macOS

Everything it uses works on all three: egui for the window, cpal for sound, FFmpeg for video, the system's own file dialogs, and folder lookups for each OS.
Ready-made portable builds for all three are on the releases page (see the [desktop README](../README.md#download)); CI tests it on all three too.
To build it yourself elsewhere you need Rust, LLVM's libclang (for the FFmpeg bindings) and FFmpeg 8.0 or newer with its development files:

- **macOS**: `brew install rust ffmpeg pkg-config llvm`, then `cargo build --release -p pppsllc-kubrick`.
- **Windows**: install Rust and LLVM, download a "shared" FFmpeg build (for example from gyan.dev or BtbN's FFmpeg-Builds), set `FFMPEG_DIR` to the folder it unpacks to, then `cargo build --release -p pppsllc-kubrick`.
  Copy the DLLs from FFmpeg's `bin` folder next to `pppsllc-kubrick.exe`.

## Keyboard

| Key | Does |
| --- | --- |
| Space | Play or pause |
| L / K / J | Play / stop / back one second |
| ← / → | Previous / next frame (Shift: one second) |
| ↑ / ↓ | Previous / next edit point |
| [ / ] | Previous / next keyframe of the selected clip |
| Home / End | Start / end of the timeline |
| A / B | Selection tool / blade tool |
| Ctrl + B | Split clips at the playhead |
| Ctrl + T | Cross dissolve at the nearest cut |
| Ctrl + Shift + T | Add a title at the playhead |
| Del / Shift + Del | Delete / ripple delete |
| Ctrl + C / X / V | Copy / cut / paste clips |
| I / O, Alt + X | Mark in / out, clear marks |
| N | Snapping on or off |
| = / -, Shift + Z | Zoom in / out, zoom to fit |
| Ctrl + Z / Ctrl + Shift + Z | Undo / redo |
| Ctrl + I | Import media into the project |
| Ctrl + S, Ctrl + O, Ctrl + E | Save, open, export |
| Ctrl + N | Back to the project list |

On macOS, Ctrl is Cmd.

## How it works

| File | What's there |
| --- | --- |
| `src/model.rs` | The edit as plain data, every edit operation, keyframes, and the `.vproj` format |
| `src/format.rs` | Bringing older project files up to date, and the record of which build saved one |
| `src/backup.rs`, `src/upgrade.rs`, `src/check.rs` | Backups, renaming old folders, Check Project |
| `src/library.rs` | Project folders, the project list, sync conflict copies, this computer's settings |
| `src/media.rs` | Watching the project folder, copying imports in, probing, thumbnails and waveforms |
| `src/decode.rs` | FFmpeg decoding: frame-accurate seeking, colour conversion, rotation, audio resampling |
| `src/render.rs`, `src/text.rs` | The compositor and the title renderer, shared by preview and export |
| `src/effects.rs` | Colour correction, blend modes, picture effects and transition shapes |
| `src/audio.rs` | The mixer (volume keyframes, fades, cross-fades) and the sound output |
| `src/engine.rs` | Preview: a render thread and an audio thread that drives the clock |
| `src/export.rs` | Encoding and muxing with FFmpeg's libraries |
| `src/ui/` | The interface: project list, media pool, viewer, inspector, timeline |

The look, the menu items, the transport buttons and the file helpers come from the shared crate in `../common`.

Measured on a 16-thread Ryzen with an RTX 3070, 1080p30 test footage:

| | |
| --- | --- |
| Preview frame at viewer size (960×540) | ~0.7 ms (still clips), ~2 ms (animated) |
| Random seek while scrubbing | ~13 ms |
| Export render at 1080p | ~0.7 ms per frame, ~4.5 ms when zooming or rotating |
| Export at 1080p: NVENC H.264 / x264 / NVENC HEVC / x265 / ProRes | 363 / 365 / 339 / 148 / 89 fps |

Tests: `cargo test -p pppsllc-kubrick` (they make their test media with the `ffmpeg` command-line tool, which the dev shell has).
The UI tests drive the real editor with simulated mouse and keyboard input.
