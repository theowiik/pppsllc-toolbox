```
  ____  ____  ____  ____  _     _     ____ 
 |  _ \|  _ \|  _ \/ ___|| |   | |   / ___|
 | |_) | |_) | |_) \___ \| |   | |  | |    
 |  __/|  __/|  __/ ___) | |___| |__| |___ 
 |_|   |_|   |_|   |____/|_____|_____\____|

  _____ ___   ___  _     ____   _____  __
 |_   _/ _ \ / _ \| |   | __ ) / _ \ \/ /
   | || | | | | | | |   |  _ \| | | \  / 
   | || |_| | |_| | |___| |_) | |_| /  \ 
   |_| \___/ \___/|_____|____/ \___/_/\_\
```

Media tools from **Peter Photo's Photo Services LLC** (PPPSLLC): desktop apps for making
music and videos, and a box of sharp little command-line tools for downloading,
converting and creatively damaging media. A monorepo of small, independent projects.
100% vibecoded.

- [The tools](#the-tools)
- [Get started](#get-started)
- [Feature map](#feature-map)
- [Repository layout](#repository-layout)
- [Development](#development)
- [Docs](docs/): [naming](docs/naming.md) · [cookbook](docs/cookbook.md) ·
  [troubleshooting](docs/troubleshooting.md) · [releasing](docs/releasing.md) ·
  [adding a tool](docs/adding-a-tool.md)

## The tools

Every tool has a display name and a slug that follows from it; the slug is its
folder, command, image and download name ([the naming rule](docs/naming.md)).

**Desktop apps**: for everyone; download and click.

| | Tool | What it does |
| --- | --- | --- |
| 🧰 | **PPPSLLC Toolbox** · [`desktop/pppsllc-toolbox/`](desktop/pppsllc-toolbox/) | Install it once: it installs, updates and opens the apps below, and keeps itself up to date |
| 🎬 | **PPPSLLC Kubrick** · [`desktop/pppsllc-kubrick/`](desktop/pppsllc-kubrick/) | Cut videos together, like a lightweight DaVinci Resolve, with projects that sync between devices |
| 🎹 | **PPPSLLC Mozart** · [`desktop/pppsllc-mozart/`](desktop/pppsllc-mozart/) | Make beats and songs, like a minimal FL Studio |

**Docker tools**: for the terminal; one command, one file back.

| | Tool | What it does |
| --- | --- | --- |
| 🛠️ | **PPPSLLC CLI** · [`cli/pppsllc-cli/`](cli/pppsllc-cli/) | YouTube → mp3/mp4, convert formats, compress videos and images, trim clips, make GIFs, lo-fi-ify audio |
| 🫠 | **PPPSLLC Mosh** · [`cli/pppsllc-mosh/`](cli/pppsllc-mosh/) | Datamosh videos: blank the keyframes so one scene smears into the next |
| 🔊 | **PPPSLLC SFX** · [`web/pppsllc-sfx/`](web/pppsllc-sfx/) | A website with one search box that fans out to many sound-effect sites |

## Get started

### The desktop apps

Download **PPPSLLC Toolbox** from the [latest release](https://github.com/theowiik/pppsllc-toolbox/releases/latest)
(`pppsllc-toolbox-windows-x86_64-setup.exe`, `-macos-aarch64.dmg`, `-linux-x86_64.AppImage`, …),
open it, and click Install next to PPPSLLC Mozart or PPPSLLC Kubrick.
It offers every update after that, its own included.

Prefer a portable download without the toolbox, or Nix? See [`desktop/README.md`](desktop/README.md#download).

### The Docker tools, without cloning

Any machine with [Docker](https://docs.docker.com/get-docker/) runs them with one
explicit command: no clone, no install, no account. The same line works in bash,
zsh and PowerShell; `${PWD}` mounts the folder you're standing in, and files are
read and written right there (cmd.exe: `%cd%`):

```sh
docker run --rm -it -v "${PWD}:/data" ghcr.io/theowiik/pppsllc-toolbox/pppsllc-cli --help
docker run --rm -it -v "${PWD}:/data" ghcr.io/theowiik/pppsllc-toolbox/pppsllc-cli yt mp3 "https://www.youtube.com/watch?v=..."
docker run --rm -it -v "${PWD}:/data" ghcr.io/theowiik/pppsllc-toolbox/pppsllc-mosh clip.mp4
docker run -d -p 8000:8000 --restart unless-stopped ghcr.io/theowiik/pppsllc-toolbox/pppsllc-sfx   # http://localhost:8000
```

On native Linux, add `--user "$(id -u):$(id -g)" -e HOME=/tmp` so the output
files belong to you instead of root. Update a tool with
`docker pull ghcr.io/theowiik/pppsllc-toolbox/<slug>`.

### The Docker tools, from a clone

Also only Docker: ffmpeg and everything else is baked into the images, and the
first run builds them. Each command-line tool has a wrapper in `bin/` named
after it (Windows: `.\bin\pppsllc-cli`):

```sh
./bin/pppsllc-cli yt mp3 "https://www.youtube.com/watch?v=..."   # the song lands in ./data
./bin/pppsllc-cli convert clip.mov --to mp4                      # clip.mov lives in ./data
./bin/pppsllc-mosh clip.mp4                                      # writes clip.moshed.avi
docker compose up -d pppsllc-sfx                                 # http://localhost:8000
```

Files go through `./data` and are referred to by bare name. The container sees
one folder at a time, so **pass a full path** and the wrapper mounts that folder
for you; this works as typed:

```sh
.\bin\pppsllc-cli img-convert D:\Video\game --to png   # Windows
./bin/pppsllc-cli img-convert ~/Pictures/game --to png
./bin/pppsllc-mosh ~/Videos/clip.mp4                   # a file works too
```

It prints which folder it mounted. Only full paths count (the `png` in
`--to png` is never mistaken for a folder), and every path in one command has to
live in the same folder. `--data <dir>` says it explicitly:
`./bin/pppsllc-cli --data ~/Pictures/game img-convert . --to webp`.
Each wrapper is a thin layer over `docker compose run --rm <slug> ...`, which
works too (set `TOOLBOX_DATA` to the folder).

### The Docker tools, without Docker

PPPSLLC CLI and PPPSLLC SFX need [uv](https://docs.astral.sh/uv/), and PPPSLLC CLI also
`ffmpeg` on PATH (`winget install Gyan.FFmpeg` / `brew install ffmpeg` /
`apt install ffmpeg`). PPPSLLC Mosh needs Ruby 3.4+ and an ffmpeg with libxvid
(distro, Gyan and Homebrew builds have it).

```sh
uv run --project cli/pppsllc-cli pppsllc-cli --help
uv run --project web/pppsllc-sfx pppsllc-sfx              # http://127.0.0.1:8000
cd cli/pppsllc-mosh && bundle install && bundle exec ruby bin/pppsllc-mosh clip.mp4
```

Every option of every command is in the tool's README, and recipes are in the
[cookbook](docs/cookbook.md). Something off? [Troubleshooting](docs/troubleshooting.md).

## Feature map

| I want to... | Use | What it does |
| --- | --- | --- |
| Edit a video | PPPSLLC Kubrick | Timeline, cuts, transitions, titles, keyframes, export; projects are folders you can sync |
| Make music | PPPSLLC Mozart | Channel rack, piano roll, playlist, mixer and built-in synths |
| Grab a song or video | `pppsllc-cli yt mp3/mp4` | Download anything yt-dlp supports, with an optional video height cap |
| Change a format | `pppsllc-cli convert` | Convert audio/video using ffmpeg, including extracting audio from video |
| Make a file smaller | `pppsllc-cli compress` / `pppsllc-cli img` | Hit a video size target or choose an image preset from `pristine` to `tiny` |
| Batch-normalize images | `pppsllc-cli img-convert` | Replace a folder's images with `jpg`, `webp`, `png` or `heic`, with a safety confirmation |
| Cut out a moment | `pppsllc-cli trim` | Make an exact audio/video clip with optional start and end bounds |
| Make it loop | `pppsllc-cli gif` | Produce a palette-optimized GIF with controllable width, fps and time range |
| Make audio worse on purpose | `pppsllc-cli lofi` | Bit-crush, muffle and mono-ify one file or a whole folder, and pitch a voice up or down |
| Make video worse on purpose | `pppsllc-mosh` | Datamosh scene cuts into glorious predictive-codec soup |
| Search for sound effects | PPPSLLC SFX | Fan one query out to several sound-effect sites in a tiny web UI |

A few things every command-line tool does:

- Refuses to overwrite existing output unless `--force` is explicit.
- Takes several files at once; `lofi` can recurse through folders and keeps its
  own previous output out of the next run.
- `img-convert` prints its destructive plan and asks before replacing originals.
- Image formats are detected from file bytes, not extensions, so mislabeled
  phone photos still have a fighting chance.
- The images include ffmpeg, Xvid, libheif and Deno, so the weird parts are
  ready without a local media-tool scavenger hunt.

## Repository layout

Grouped by what a thing is, and every project is independent: its own
dependency manifest and lockfile, its own build, its own tests.

```text
pppsllc-toolbox/
├── desktop/                Rust, built with Nix
│   ├── pppsllc-toolbox/    PPPSLLC Toolbox (Tauri): its own Cargo project and release
│   ├── pppsllc-mozart/       PPPSLLC Mozart: its own version and release
│   ├── pppsllc-kubrick/ PPPSLLC Kubrick: its own version and release
│   ├── common/             pppsllc-common, the code the two apps share (one Cargo workspace)
│   └── packaging/          icons and the scripts that make the downloads
├── cli/                    command-line tools, run with Docker
│   ├── pppsllc-cli/          Python (uv)
│   └── pppsllc-mosh/         Ruby (Bundler)
├── web/                    long-running websites, run with Docker
│   └── pppsllc-sfx/          Python (uv)
├── bin/                    a wrapper per command-line tool (sh + Windows .cmd)
├── docs/                   naming, cookbook, troubleshooting, releasing, adding a tool
├── .github/workflows/      one workflow per thing that ships (see docs/releasing.md)
└── docker-compose.yml      the Docker tools, tied together
```

## Development

Run the checks inside the project's folder:

```sh
cd cli/pppsllc-cli && uv run pytest && uv run ruff check     # same for web/pppsllc-sfx
cd cli/pppsllc-mosh && bundle exec rake test
cd desktop && nix develop -c cargo test --workspace         # PPPSLLC Mozart, PPPSLLC Kubrick
cd desktop/pppsllc-toolbox && nix develop -c cargo test             # PPPSLLC Toolbox
```

CI runs the same for every project, on Linux, and on Windows and macOS for the
desktop apps. Conventions for contributors and agents are in
[`AGENTS.md`](AGENTS.md); new tools start at [adding a tool](docs/adding-a-tool.md).
