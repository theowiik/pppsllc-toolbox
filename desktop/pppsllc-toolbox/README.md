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
**Projects**, on PPPSLLC Kubrick, lists your projects with the version that last saved each one.
Click one to open it in exactly that version, which is installed first if needed; the version you normally use stays the same.
A project saved by a development build gives the commit to build instead.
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

See [`../../docs/releasing.md`](../../docs/releasing.md#pppsllc-toolbox).
