# AGENTS.md

Guidance for agents working in `desktop/`: a Cargo workspace with two desktop apps, PPPSLLC Mozart and PPPSLLC Kubrick, and the crate they share; PPPSLLC Toolbox sits next to it in `pppsllc-toolbox/`.
The two apps are separate products that share code: each has its own version, workflow, releases and downloads. Never call them a suite.
Each app has its own notes: `pppsllc-mozart/AGENTS.md` and `pppsllc-kubrick/AGENTS.md`.
PPPSLLC Toolbox has `pppsllc-toolbox/AGENTS.md`. The repository-wide notes are in the root `AGENTS.md`, but most of them (uv, Docker, ruff) don't apply here.

## Layout

| Path | What's there |
| --- | --- |
| `common/` | `pppsllc-common`: the theme, shared widgets and file helpers |
| `pppsllc-mozart/` | PPPSLLC Mozart, a DAW (FL Studio style) |
| `pppsllc-kubrick/` | PPPSLLC Kubrick (DaVinci Resolve style) |
| `packaging/` | App icons and the scripts that turn release builds into the Windows, macOS and Linux downloads |
| `flake.nix` | A package per app (`pppsllc-mozart`, `pppsllc-kubrick`, for `nix run`), `default` with both, and the dev shell |
| `Cargo.toml` | Workspace members, shared dependency versions, build profiles; `pppsllc-toolbox` is excluded. Versions are per app, in each crate's `Cargo.toml` |
| `pppsllc-toolbox/` | PPPSLLC Toolbox, a Tauri app: its own Cargo project, lockfile, flake and workflow |

## Nix, not Docker

GUIs with real-time audio need the host's display and sound card, which containers are bad at, so the desktop apps build with Nix.
Don't add Dockerfiles or `docker-compose.yml` services for it.
Run the checks yourself before pushing (CI runs them too, see Releases below):

```sh
nix develop                                # cargo, clippy, rustfmt, rust-analyzer, FFmpeg, ALSA and GL libraries
cargo test --workspace                     # everything; `-p pppsllc-mozart` or `-p pppsllc-kubrick` for one app
cargo clippy --workspace --all-targets     # keep it free of warnings
cargo fmt --all                            # default rustfmt settings
nix build                                  # sandboxed release builds of both apps, also runs their tests
```

- The flake sits inside the repository, so `nix build` and `nix run` only see files git tracks.
  `git add` new files first.
- `flake.lock` pins nixpkgs (nixos-26.11); the build takes crate versions and hashes from `Cargo.lock`.
- winit, glow and cpal load libGL, libxkbcommon, Wayland, X11 and ALSA with `dlopen`: the dev shell puts them on `LD_LIBRARY_PATH` and the package wraps both binaries with them.
- Even debug builds are optimized, because the audio and video code is too slow without it.

## Releases and portable builds

Each app has a workflow at the repository root, `.github/workflows/pppsllc-mozart.yml` and `pppsllc-kubrick.yml`, which both call `desktop-app.yml` with the app's slug.
It runs on pushes and pull requests that touch the app, `common/`, `packaging/` or the workspace files:

- `test`: `cargo fmt --check` and clippy with `-D warnings` on Linux, `cargo test` on Linux, each for the app and `pppsllc-common`; Windows and macOS are tested too, but only for a release or a manual run.
  Only the Linux leg blocks a release; the others are `continue-on-error`, so read their results.
- `build`: only for a release or a manual run (pushes and pull requests stop after `test`). Release builds on `ubuntu-22.04` (x86_64) and `ubuntu-22.04-arm`, `windows-2025` and `macos-15` (arm64; no Intel Mac builds, since Homebrew compiles FFmpeg from source there, which takes hours), packaged by the scripts in `packaging/` and uploaded as artifacts.
- `release`: only for an `<app>-vX.Y.Z` tag, or a manual run with "release" ticked; the version must equal `version` in the app's own `Cargo.toml`.

The build tools are pinned, so an old commit still builds the same way: Rust (`RUST_VERSION`) and appimagetool with its runtime in `desktop-app.yml`, FFmpeg in `setup-ffmpeg`.
Nothing raises them automatically.
The exception is macOS, where FFmpeg is whatever Homebrew has that day; the runner images and their system packages aren't pinned either.

How the downloads stay portable:

- The video editor links FFmpeg's shared libraries, so each download carries them.
  Windows and Linux use BtbN's FFmpeg builds (`FFMPEG_VERSION`/`FFMPEG_LICENSE` at the top of the workflow).
  `.github/actions/setup-ffmpeg` pins one exact build with its checksums. Take the last build of a month when raising it, since BtbN keeps those for two years and the others for two weeks.
  The gpl builds include x264 and x265, which makes those downloads GPL.
- Linux: binaries get an rpath (`$ORIGIN/lib`, `$ORIGIN/../lib` in the AppImage) and the FFmpeg libraries `$ORIGIN`, set with patchelf.
  libGL, X11, Wayland and xkbcommon are loaded from the system with `dlopen`, and ALSA is linked; every desktop has them.
  Building on Ubuntu 22.04 sets the oldest glibc the downloads run on.
- macOS: Homebrew's FFmpeg and its whole dependency tree are copied into `Contents/Frameworks` and relinked with `install_name_tool` by `package-macos.sh` (its own small bundler; dylibbundler can stop and prompt).
  `RUSTFLAGS=-Wl,-headerpad_max_install_names` leaves room for the longer names.
  The apps are signed ad hoc and not notarized; they need the runner's macOS version or newer.
- Windows: FFmpeg's DLLs sit next to the `.exe`, where Windows looks first; release builds use the GUI subsystem.
- Every package script starts the packaged binaries with `--help` (printed before any window opens) with the build's FFmpeg hidden, so a library left out fails the build.
- Every download is named `<slug>-<os>-<arch>.<ext>` with Rust's OS and arch names (`../docs/naming.md`); no version, since the release has it.
- Each package script packages one app (`packaging/apps.sh` has their names and descriptions), and every one writes `<app>-<os>-<arch>.zip`: what PPPSLLC Toolbox (`pppsllc-toolbox/`) downloads and unpacks. On Windows that zip is also the download.
  The toolbox looks for exactly these names and refuses zips with symbolic links (hence real files under each soname on Linux); change both sides together.
  Releases use `make_latest: false`, since PPPSLLC Toolbox reads its own updates from the latest release.
- `packaging/icons/*.svg` are the app icons; the PNGs next to them (1024 px) and each app's `assets/icon.png` (256 px, the window icon) are rendered from them with `rsvg-convert`.

`package-linux.sh` can be tried locally in an `ubuntu:22.04` container (Rust from rustup, FFmpeg from BtbN, then `cargo build --release` and the script).

## Keeping the apps alike

- Anything both apps need goes in `common/`, not into one app with a copy in the other.
  Colours come from `pppsllc_common::theme`; an app only adds colours that mean something there (the DAW's grid and green playhead, PPPSLLC Kubrick's clip colours and red playhead).
- PPPSLLC Toolbox must always look like the apps: its `pppsllc-toolbox/ui/style.css` mirrors `theme.rs` as CSS variables, so a theme change goes there too.
- Menus use `widgets::menu_item` (Title Case labels, shortcut on the right, `…` for items that ask for more), transport buttons use `widgets::transport_button`, help tables `widgets::shortcuts_grid`, window titles `widgets::window_title`.
- Files are saved with `files::write_atomic` or `files::save_json` and named with `files::sanitize_file_name`; folders come from `files::music_dir`, `videos_dir` and `config_dir`, which work on Linux, macOS and Windows.
- `pppsllc-common` only depends on egui, serde and serde_json, which both apps already use.
  The DAW's owner wants to be asked before it gains a dependency, so keep `common/` that way.
- Docs: one sentence per line, plain words a beginner understands.

## Screenshots

Don't start a GUI on the real display from an automated session: the window pops up in front of the owner.
Use a virtual X server with software OpenGL; `pppsllc-mozart/AGENTS.md` has the full recipe.
Capture the virtual display with `xwd -root | magick xwd:- shot.png` a few seconds after starting an app; the DAW is driven with `xdotool`.
