# PPPSLLC Toolbox

The toolbox, for people who'd rather not use a terminal: install it once, and it installs, updates and opens **PPPSLLC Mozart** and **PPPSLLC Kubrick** for you, and keeps itself up to date.
Its slug, used for the binary, the packages and the downloads, is `pppsllc-toolbox`, the same as the repository's: this app *is* the toolbox.

It is a [Tauri](https://tauri.app) app: Rust for the work, and a window of plain HTML, CSS and JavaScript (`ui/`, no build step).

## Getting it

Download it from the [latest release](https://github.com/theowiik/pppsllc-toolbox/releases/latest):

| System | File |
| --- | --- |
| Windows | `pppsllc-toolbox-windows-x86_64-setup.exe` |
| macOS (Apple Silicon / Intel) | `pppsllc-toolbox-macos-aarch64.dmg` / `pppsllc-toolbox-macos-x86_64.dmg` |
| Linux (x86_64 / ARM64) | `pppsllc-toolbox-linux-x86_64.AppImage` / `pppsllc-toolbox-linux-aarch64.AppImage` |

It isn't signed: Windows SmartScreen wants More info, then Run anyway; on macOS right-click the app and choose Open the first time.
The apps it installs need no such click, since they don't come through a browser.

## Using it

The tools are the icons on the left.
The big button says what the selected tool needs next: Install, Update or Open.
Opening a tool closes the toolbox.
Everything else is behind `...`: older versions to switch to, install or remove, and checking for updates.
When a new version of the toolbox itself is ready, a button at the bottom restarts into it.

## Development

On NixOS (or anywhere with Nix), from this folder:

```sh
nix develop                                   # Rust, the Tauri CLI, WebKitGTK and friends
cargo run                                     # start it
cargo test                                    # the install logic, against a stand-in for GitHub
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Elsewhere, install Rust and Tauri's [system prerequisites](https://tauri.app/start/prerequisites/), then the same cargo commands.
`cargo tauri build` makes the installers for the system it runs on.

The Windows installer can be built on Linux in Docker, with no Windows tools:

```sh
docker build -t pppsllc-toolbox-windows -f windows.dockerfile .
docker run --rm -v ./:/toolbox -v ./dist:/out -v pppsllc-toolbox-windows-target:/target \
  -v pppsllc-toolbox-windows-cargo:/usr/local/cargo/registry \
  -v pppsllc-toolbox-windows-xwin:/root/.cache/cargo-xwin pppsllc-toolbox-windows
```

## Releasing

Run the PPPSLLC Toolbox workflow by hand (Actions ▸ PPPSLLC Toolbox ▸ Run workflow) with "release" ticked.
It tests, builds all five downloads with signed updates, and publishes them as the repository's latest release, where every installed toolbox finds its update.
No version bump is needed: each release is `0.1.<run number>`, tagged `pppsllc-toolbox-<date>-<run number>`.

One-time setup: the updater's signing key.
Its public half is in `tauri.conf.json`; the private half must be the repository secret `PPPSLLC_TOOLBOX_SIGNING_PRIVATE_KEY`, or the release builds stop.
A new pair comes from `cargo tauri signer generate -w ~/.tauri/pppsllc-toolbox.key`; installed copies only accept updates signed with the key whose public half they shipped with, so keep the private key backed up.
