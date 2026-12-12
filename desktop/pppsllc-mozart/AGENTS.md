# AGENTS.md

Guidance for agents working in `pppsllc-mozart/`.
It is one of the two desktop apps, next to PPPSLLC Kubrick: read `../AGENTS.md` first for the workspace, the shared `pppsllc-common` crate and the commands.
The toolbox-wide notes are in the root `AGENTS.md`, but most of them (uv, Docker, ruff) don't apply here.

## What it is

A minimal FL Studio style DAW written in Rust: a channel rack with a step sequencer, piano roll, playlist, mixer with effects, browser, and built-in instruments (synth, FM synth, pluck, kick, snare, hi-hat, clap and a WAV sampler).
It is a desktop app: the GUI is eframe/egui, and audio goes out through cpal and ALSA (PipeWire works through its ALSA plugin).
`README.md` is the user-facing description.

## Commands

The build, the Nix setup and the checks are in `../AGENTS.md`. For this app:

```sh
# in desktop/, inside nix develop
cargo run --release -p pppsllc-mozart      # opens the demo song; add `-- song.json` to open a project
cargo test -p pppsllc-mozart               # offline audio tests, no sound card needed
nix run .#pppsllc-mozart                   # build and start it
```

- Only Linux is tried by hand; the workflow runs the tests on Windows and macOS.
- The dependencies are cpal, eframe, hound, serde and serde_json, plus the shared `pppsllc-common` (`../common`), which only uses egui, serde and serde_json.
  Ask the owner before adding another.

## Layout

| Path | What's there |
| --- | --- |
| `src/main.rs` | Window setup; the optional argument is a project file |
| `src/project.rs` | The song as plain data (channels, patterns, playlist, mixer), JSON save and load, the demo song |
| `src/presets.rs` | Presets for the synth, FM synth and pluck |
| `src/sample.rs` | WAV loading |
| `src/audio/mod.rs` | The cpal stream and `AudioHandle`, the GUI's end of the engine |
| `src/audio/engine.rs` | Sequencer, voices and mixer, run inside the audio callback; most tests live here |
| `src/audio/instruments.rs` | Instrument voices |
| `src/audio/effects.rs` | Mixer effects |
| `src/audio/dsp.rs` | Oscillators, envelopes, filters, denormal handling |
| `src/audio/render.rs` | Offline render to WAV (export) |
| `src/ui/mod.rs` | `App`: menus, transport, shortcuts, dialogs, undo, keeping the engine in sync |
| `src/ui/widgets.rs` | The DAW's own colours on top of the shared palette, and its widgets (knobs, LEDs, meters, `press_event`) |
| `../common` | Shared with PPPSLLC Kubrick: the theme, menu items, transport buttons, the level meter, the help table, file helpers (`pppsllc-common`) |
| `src/ui/*.rs` | One file per window: channel rack, piano roll, playlist, mixer, instrument editor, browser |

## How it works

- The engine runs inside the cpal callback.
  It must never lock, block, allocate, free or do I/O there, or the sound crackles.
  Everything it needs is allocated up front (`MAX_VOICES`, `MAX_BLOCK` and `MAX_EVENTS` in `engine.rs`).
- After every edit the GUI sends a complete copy of the project to the engine (`Command::Project`) through a bounded channel with `try_send`.
  The engine sends the copy it replaced back as `Garbage`, and the GUI thread frees it.
  Anything else the engine needs from the GUI also goes through `Command`.
- The engine reports the transport position, meter peaks and CPU load through atomics in `Shared`.
- Notes start on their exact sample: the engine splits each buffer at event times.
  Positions are in ticks: 96 per quarter note (`PPQ`), 24 per step, 384 per bar.
  Only 4/4 exists.
- Each callback, and the WAV export, starts with `dsp::flush_denormals_to_zero()`.
  Without it, decaying filters and reverbs eat the CPU.
- Undo needs no bookkeeping: every frame, `sync_project` in `ui/mod.rs` compares the project with last frame's copy.
  Any difference becomes an undo step, marks the file modified and goes to the engine.
  Changes made while a mouse button is held or a text field has focus merge into one step.
  So everything that belongs in the saved song must live in `Project`, and view state (selection, zoom, scroll, open windows) must stay outside it.
  Sampler audio (`SampleRef`) compares by pointer to keep that comparison cheap.
- Project files are pretty-printed JSON through serde, and `Instrument` is tagged with `"type"`.
  Give new fields a default (`#[serde(default)]` on the struct, like the parameter structs and `Project`), so files saved before the change still load.
  Sampler audio isn't stored, only its path, and `Project::load_samples` reads it back.
  `Project::sanitize` repairs what a loaded file might get wrong (tempo, mixer size, at least one pattern); put new invariants there.
- The mixer has 16 tracks: 0 is the master, 1 to 15 are inserts.
  Every track has the same effects in a fixed order: drive, EQ, filter, compressor, chorus, delay, reverb, limiter (`FxChain` in `project.rs`, DSP in `audio/effects.rs`, controls in `ui/mixer.rs`).
- To add an instrument, add its parameters and a variant to `Instrument` and `InstrumentKind` (including `InstrumentKind::ALL`) in `project.rs`.
  The compiler's exhaustive `match`es then lead to the voice (`audio/instruments.rs`, `audio/engine.rs`) and the editor (`ui/instrument.rs`).
- egui's response flags can miss a press and release that arrive in the same frame, which fast clicks and every `xdotool click` do.
  So the channel rack, piano roll and playlist read raw presses with `widgets::press_event`, which also ignores presses meant for a window on top.
  Use it for new click-to-draw areas.

## FL Studio conventions

The point is to feel like FL Studio, so match how FL does things unless told otherwise:

- F5 playlist, F6 channel rack, F7 piano roll, F8 browser, F9 mixer, F1 help, Space play and stop.
- Left click draws (drag to move, drag the right edge to resize), right click deletes, Ctrl + drag selects, Ctrl + B duplicates, Ctrl + Q quantizes.
- Middle C (MIDI 60) is called C5.
- PAT and SONG modes, and channels route to mixer inserts.
- The computer keyboard plays the selected channel like FL's typing keyboard: Z S X D C ... and Q 2 W 3 E ..., by physical key position.

New shortcuts go in the `HELP` table in `ui/mod.rs` (the F1 dialog) and in the README's table.

## Testing

- `cargo test` drives the engine offline: the demo song, every instrument and preset (audible, no NaNs, voices stop), note timing to the sample, tuning, glide, sampler pitch, WAV export and JSON round trips.
  The loops in `every_instrument_makes_sound` and `presets_play_cleanly_and_stop` pick up new instruments and presets; add a test for other engine changes.
- No automated check can listen to the result, so say so when a change affects the sound.
- Don't start the GUI on the real display from an automated session: the window pops up in front of the owner, and the display may be off or locked (screenshots come out black).
  Run it in a virtual X server with software OpenGL and a null sound device instead:

```sh
# in desktop/, inside nix develop, after cargo build --release -p pppsllc-mozart
mesa=$(nix build --no-link --print-out-paths nixpkgs#mesa)
printf 'pcm.!default { type null }\n' > /tmp/daw-null-alsa.conf
nix shell nixpkgs#xvfb-run nixpkgs#xdotool nixpkgs#xwd nixpkgs#imagemagick -c \
  env -u WAYLAND_DISPLAY LIBGL_ALWAYS_SOFTWARE=1 __GLX_VENDOR_LIBRARY_NAME=mesa \
  __EGL_VENDOR_LIBRARY_FILENAMES="$mesa/share/glvnd/egl_vendor.d/50_mesa.json" \
  LD_LIBRARY_PATH="$mesa/lib:$LD_LIBRARY_PATH" ALSA_CONFIG_PATH=/tmp/daw-null-alsa.conf \
  xvfb-run -a -s '-screen 0 1600x1000x24' sh -c '
    ./target/release/pppsllc-mozart & pid=$!
    sleep 5
    xdotool windowfocus --sync "$(xdotool search --name "PPPSLLC Mozart" | head -1)"
    xdotool key F9
    sleep 1
    xwd -root -silent | magick xwd:- /tmp/daw-shot.png
    kill $pid'
```

- There is no window manager, so focus the window (`windowfocus --sync`) before sending keys.
- Drags need several `mousemove` steps with short sleeps between `mousedown` and `mouseup`.
- With the null sound device, playback runs faster than real time.
