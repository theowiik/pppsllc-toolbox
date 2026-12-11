# AGENTS.md

Guidance for agents working in `peter-suite/`: a Cargo workspace with two desktop apps and the crate they share.
Each app has its own notes: `music-maker/AGENTS.md` and `video-editor/AGENTS.md`.
The toolbox-wide notes are in the root `AGENTS.md`, but most of them (uv, Docker, ruff) don't apply here.

## Layout

| Path | What's there |
| --- | --- |
| `common/` | `peter-common`: the theme, shared widgets and file helpers |
| `music-maker/` | The music maker, a DAW (FL Studio style) |
| `video-editor/` | The video editor (DaVinci Resolve style) |
| `flake.nix` | One build of the whole workspace (`default`), `music-maker` and `video-editor` for `nix run`, and the dev shell |
| `Cargo.toml` | Workspace members, shared dependency versions, build profiles |

## Nix, not Docker

GUIs with real-time audio need the host's display and sound card, which containers are bad at, so the suite builds with Nix.
Don't add Dockerfiles or `docker-compose.yml` services for it.
CI (`.github/workflows/ci.yml`) does not build or test it, so run the checks yourself:

```sh
nix develop                                # cargo, clippy, rustfmt, rust-analyzer, FFmpeg, ALSA and GL libraries
cargo test --workspace                     # everything; `-p music-maker` or `-p video-editor` for one app
cargo clippy --workspace --all-targets     # keep it free of warnings
cargo fmt --all                            # default rustfmt settings
nix build                                  # sandboxed release build, also runs every test
```

- The flake sits inside the toolbox's git repository, so `nix build` and `nix run` only see files git tracks.
  `git add` new files first.
- `flake.lock` pins nixpkgs (nixos-26.11); the build takes crate versions and hashes from `Cargo.lock`.
- winit, glow and cpal load libGL, libxkbcommon, Wayland, X11 and ALSA with `dlopen`: the dev shell puts them on `LD_LIBRARY_PATH` and the package wraps both binaries with them.
- Even debug builds are optimized, because the audio and video code is too slow without it.

## Keeping the apps alike

- Anything both apps need goes in `common/`, not into one app with a copy in the other.
  Colours come from `peter_common::theme`; an app only adds colours that mean something there (the DAW's grid and green playhead, the video editor's clip colours and red playhead).
- Menus use `widgets::menu_item` (Title Case labels, shortcut on the right, `…` for items that ask for more), transport buttons use `widgets::transport_button`, help tables `widgets::shortcuts_grid`, window titles `widgets::window_title`.
- Files are saved with `files::write_atomic` or `files::save_json` and named with `files::sanitize_file_name`; folders come from `files::music_dir`, `videos_dir` and `config_dir`, which work on Linux, macOS and Windows.
- `peter-common` only depends on egui, serde and serde_json, which both apps already use.
  The DAW's owner wants to be asked before it gains a dependency, so keep `common/` that way.
- Docs: one sentence per line, plain words a beginner understands.

## Screenshots

Don't start a GUI on the real display from an automated session: the window pops up in front of the owner.
Use a virtual X server with software OpenGL; `music-maker/AGENTS.md` has the full recipe.
The video editor can save its own screenshot (`--screenshot FILE.png`, with `--demo` to build a small edit first); the DAW is driven with `xdotool`.
