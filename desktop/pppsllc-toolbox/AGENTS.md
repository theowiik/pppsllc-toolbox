# AGENTS.md

Guidance for agents working in `desktop/pppsllc-toolbox/`: PPPSLLC Toolbox, the app people install once to get, update and open PPPSLLC Mozart and PPPSLLC Kubrick.
`README.md` is the user-facing description; `../AGENTS.md` covers the apps' workspace next door, and the repository-wide notes (naming included) are in the root `AGENTS.md`.

## Names

- People see "PPPSLLC Toolbox": `productName`, the window title, the installer, the Start menu, the Mac app, the UI text.
- Everything technical is its slug, `pppsllc-toolbox`, the repository's name: the crate, the binary (`mainBinaryName`), the identifier `com.pppsllc.pppsllc-toolbox`, release tags and assets, the user agent, the signing secret.
- In code it's "the toolbox", never "the launcher": `check_toolbox_update`, `#toolbox-version`.
- Tauri names its bundle files after `productName` ("PPPSLLC Toolbox_0.1.7_x64-setup.exe"); the workflow renames the release assets to `pppsllc-toolbox-<os>-<arch>…`, like every download in the repository (`../../docs/naming.md`).
- If `productName` ever gains an apostrophe, use the typographic ’ (U+2019): Tauri's NSIS template puts the name inside single quotes, and a straight `'` breaks the Windows installer build.

## How it works

- The install logic started from the launcher of `theowiik/photon-phighters-phorever`, but the look is not that launcher's: never copy its UI.
- Its own Cargo project (the apps' workspace in `../Cargo.toml` excludes it): it releases on its own and builds against WebKit, which the apps never need.
- `src/library.rs` holds everything that doesn't need the window: `TOOLS`, listing versions, installing, removing.
  A new tool goes in `TOOLS`.
- A version of a tool is a GitHub release of `REPOSITORY` tagged `<tag_prefix><version>` (`pppsllc-mozart-v0.3.0` is PPPSLLC Mozart 0.3.0) with an asset named `<tool id>-<os>-<arch>.zip`, using Rust's names (`std::env::consts`): `pppsllc-mozart-windows-x86_64.zip`, `pppsllc-kubrick-macos-aarch64.zip`, `pppsllc-mozart-linux-aarch64.zip`.
  Those zips are made by `../packaging/package-*.{sh,ps1}`; change the names there and here together.
  The zip holds the portable build with `Tool::executable` inside (the `.app` on macOS); symbolic links are refused, so the Linux packaging copies FFmpeg's libraries as real files.
- Installed versions sit side by side in `tools/<tool id>/<version>/` of the app data folder, with the selected one named in `tools/<tool id>/current`.
  An install downloads into `staging/`, checks size and GitHub's sha256 digest, unpacks, and moves the folder into place in one step, so a version folder is always whole.
- `src/projects.rs` finds a tool's projects and the build that saved each (`Tool::project_extension`; only PPPSLLC Kubrick records it, see its `FORMAT.md`).
  `Library::install_build` only accepts the release whose commit (`target_commitish`) is the one in the project, and leaves `current` alone.
- `src/main.rs` turns that into Tauri commands, and opening a tool starts it as an independent process (working directory: its version folder) and closes the toolbox.
- `ui/` is plain HTML, CSS and JavaScript calling the commands through `window.__TAURI__`. It must always look like PPPSLLC Mozart and PPPSLLC Kubrick: dark and minimal, with the colours, 3 px corners, 13 px Geist (Geist Mono for versions) and egui-style buttons of `../common/src/theme.rs`, mirrored as CSS variables at the top of `ui/style.css`. Change the theme, change both. One panel per tool (`<template id="tool">`) with its namesake (`Tool::namesake`), an orange action button and a versions row; `ui/logo.png` is a copy of `icons/128x128@2x.png`.
  The tool icons in `ui/icons/` are rendered from `../packaging/icons/*.svg`; the toolbox's own icon is `icons/icon-source.png` (2000 px), and `cargo tauri icon icons/icon-source.png -o icons` makes every other size from it.
- The repository is public, so there is no GitHub token (the photon launcher has one for its private repository).

## Updates of the toolbox itself

- tauri-plugin-updater reads `https://github.com/theowiik/pppsllc-toolbox/releases/latest/download/latest.json`.
  So the toolbox's release must be the repository's latest: the app releases are published with `make_latest: false`, and nothing else may take that place.
- The updater public key is in `tauri.conf.json`; the private key is the `PPPSLLC_TOOLBOX_SIGNING_PRIVATE_KEY` secret (empty password).
  Replacing the key strands every installed copy on its current version.
- Release versions are `0.1.<run number>`, injected through `release.conf.json` by the workflow; `Cargo.toml`'s version doesn't matter for releases.

## Checks

```sh
nix develop -c cargo fmt --check
nix develop -c cargo clippy --all-targets --locked -- -D warnings
nix develop -c cargo test --locked
```

`.github/workflows/pppsllc-toolbox.yml` runs the same on Linux for every push; manual runs add the tests on Windows and macOS.
Don't start the window on the real display from an automated session; use `xvfb-run` with `LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_COMPOSITING_MODE=1` (see `../pppsllc-mozart/AGENTS.md` for the Mesa setup).
