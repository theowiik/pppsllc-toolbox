# Desktop apps

The apps people install and click on, all in Rust and built with Nix:

| App | What it's for | Like |
| --- | --- | --- |
| 🧰 **PPPSLLC Toolbox** ([`pppsllc-toolbox/`](pppsllc-toolbox/)) | Install it once: it installs, updates and opens the two apps below, and updates itself | A tiny app store |
| 🎬 **PPPSLLC Kubrick** ([`pppsllc-kubrick/`](pppsllc-kubrick/)) | Cut videos together: clips on a timeline, transitions, titles, music, keyframe animation, export | A lightweight DaVinci Resolve |
| 🎹 **PPPSLLC Mozart** ([`pppsllc-mozart/`](pppsllc-mozart/)) | Make music: beats and songs from drums, synths and samples, with a mixer | A minimal FL Studio |

PPPSLLC Mozart and PPPSLLC Kubrick are written with egui and share their look and code (`common/`), start in a second, and save their work as readable JSON.
Each has its own version and its own releases.
PPPSLLC Toolbox is a Tauri app with a release cycle of its own; [`pppsllc-toolbox/README.md`](pppsllc-toolbox/README.md) covers it.

## Download

The easiest way: install **PPPSLLC Toolbox** from the [latest release](https://github.com/theowiik/pppsllc-toolbox/releases/latest).
It installs the apps, offers their updates, and keeps older versions around if you want them.

Or download an app itself: portable builds for Windows, macOS and Linux are on the [releases page](https://github.com/theowiik/pppsllc-toolbox/releases), as `PPPSLLC Mozart <version>` and `PPPSLLC Kubrick <version>`.
Nothing to install: FFmpeg and everything else the app needs is inside.

| System | File | Then |
| --- | --- | --- |
| Windows (64-bit) | `<app>-windows-x86_64.zip` | Unzip anywhere and run `<app>.exe` |
| macOS (Apple Silicon / Intel) | `<app>-macos-aarch64.dmg` / `<app>-macos-x86_64.dmg` | Drag the app into Applications |
| Linux (x86_64 / ARM64) | `<app>-linux-<arch>.AppImage` | `chmod +x` it and run it |

`<app>` is `pppsllc-mozart` or `pppsllc-kubrick`.
The apps aren't signed, so the first start asks for a click more:
on Windows, SmartScreen's More info, then Run anyway;
on macOS, right-click the app and choose Open (or run `xattr -dr com.apple.quarantine "/Applications/PPPSLLC Mozart.app"`).
The macOS builds need the macOS version they were built on (15) or newer.

## Running

With [Nix](https://nixos.org), from this folder:

```sh
nix run .#pppsllc-kubrick
nix run .#pppsllc-mozart
```

From the repository root it's `nix run ./desktop#pppsllc-kubrick` and `nix run ./desktop#pppsllc-mozart`.
`nix build` builds both (into `result/bin`) and runs their tests.

For development:

```sh
nix develop
cargo run --release -p pppsllc-kubrick
cargo run --release -p pppsllc-mozart
```

Each app's README has the details, keyboard shortcuts included.

## Layout

```text
desktop/
  Cargo.toml             the workspace: common, pppsllc-mozart, pppsllc-kubrick
  common/                pppsllc-common: what the two apps share
  pppsllc-mozart/          PPPSLLC Mozart (a DAW)
  pppsllc-kubrick/    PPPSLLC Kubrick
  packaging/             icons and the scripts that make the downloads
  flake.nix              builds the apps, and their dev shell
  pppsllc-toolbox/       PPPSLLC Toolbox: its own Cargo project, flake and release
```

`common/` is where anything both apps need goes, so they stay alike:

- `theme`: the palette (dark, neutral greys, orange accent), the Geist fonts (sans, mono, each in two weights) and the widget style.
- `widgets`: menu items with their shortcuts, panel headers, drawn transport buttons, the level meter, the shortcuts table, window titles.
- `files`: saving without ever leaving a half-written file, file names that work on every OS, the music, videos and settings folders on Linux, macOS and Windows, and showing a file in the file manager.

Settings that belong to one computer live in the OS config folder under the app's slug (`~/.config/pppsllc-kubrick`), never next to your work.

## Releases

Each app has a workflow, `../.github/workflows/pppsllc-mozart.yml` and `pppsllc-kubrick.yml`, with the shared steps in `desktop-app.yml`.
A push to `main` that touches the app only runs its tests on Linux, so pushing often is cheap. Windows and macOS tests and the downloads run only for a release, or when you run the workflow by hand (without "release" ticked, the downloads stay on the run) (under the run's Artifacts).
To publish a release, bump `version` in the app's `Cargo.toml`, then either push a matching tag:

```sh
git tag pppsllc-kubrick-v0.3.1
git push origin pppsllc-kubrick-v0.3.1
```

or open Actions ▸ PPPSLLC Kubrick ▸ Run workflow and tick "release", which tags the current commit for you.
The release gets the app's downloads plus `SHA256SUMS.txt`.

What goes into each download, and how, is in `packaging/` (each script packages one app, named by its first argument):

| Script | Makes |
| --- | --- |
| `package-windows.ps1` | `<app>-windows-<arch>.zip`: the `.exe`, with FFmpeg's DLLs next to PPPSLLC Kubrick's |
| `package-macos.sh` | `<app>-macos-<arch>.dmg` with the `.app` (Homebrew's FFmpeg copied into PPPSLLC Kubrick's bundle and relinked), and `<app>-macos-<arch>.zip` |
| `package-linux.sh` | `<app>-linux-<arch>.AppImage`, and `<app>-linux-<arch>.zip` with the binary and FFmpeg in `lib/` |

The `.zip` files are what PPPSLLC Toolbox installs, so keep their names.
Every file follows the repository's naming rule, `<slug>-<os>-<arch>.<ext>` ([`../docs/naming.md`](../docs/naming.md)).
App releases are published with `make_latest: false`, because the latest release is PPPSLLC Toolbox's.

PPPSLLC Kubrick's README says how to build it yourself on macOS and Windows.
