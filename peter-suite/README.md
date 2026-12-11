# peter suite

Desktop apps for making things, that look and work alike and share their code:

| App | What it's for | Like |
| --- | --- | --- |
| 🎬 [`video-editor/`](video-editor/) | Cut videos together: clips on a timeline, transitions, titles, music, keyframe animation, export | A lightweight DaVinci Resolve |
| 🎹 [`music-maker/`](music-maker/) | Make music: beats and songs from drums, synths and samples, with a mixer | A minimal FL Studio |

Both are written in Rust with egui, start in a second, and save their work as readable JSON.

## Running

With [Nix](https://nixos.org), from this folder:

```sh
nix run .#video-editor
nix run .#music-maker
```

From the toolbox root it's `nix run ./peter-suite#video-editor` and `nix run ./peter-suite#music-maker`.
`nix build` builds both (into `result/bin`) and runs all the tests.

For development:

```sh
nix develop
cargo run --release -p video-editor
cargo run --release -p music-maker
```

Each app's README has the details, keyboard shortcuts included.

## One look, one code base

The apps are one Cargo workspace:

```text
peter-suite/
  common/          peter-common: what the apps share
  music-maker/     the music maker (a DAW)
  video-editor/    the video editor
  flake.nix        builds both, and the dev shell
```

`common/` is where anything both apps need goes, so they stay alike:

- `theme`: the palette (dark, neutral greys, orange accent), the Roboto font and the widget style.
- `widgets`: menu items with their shortcuts, panel headers, drawn transport buttons, the level meter, the shortcuts table, window titles.
- `files`: saving without ever leaving a half-written file, file names that work on every OS, the music, videos and settings folders on Linux, macOS and Windows, and showing a file in the file manager.

Settings that belong to one computer live in the OS config folder under `peter-suite/<app>`, never next to your work.

## Other platforms

Everything the apps use runs on Linux, macOS and Windows, but only Linux is packaged and tested so far.
The video editor's README says how to build it on macOS and Windows.
