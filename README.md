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

Media tools for PPPS LLC, a monorepo of small, independent projects. 100% vibecoded.

The 10-second version (needs only [Docker](https://www.docker.com/)):

```sh
./peter yt mp3 "https://www.youtube.com/watch?v=..."   # song lands in ./data
./peter convert clip.mov --to mp4                      # clip.mov lives in ./data
docker compose up -d sfx-zzzone                        # http://localhost:8000
```

- [What's inside](#whats-inside)
- [Quick start (Docker)](#quick-start-docker)
- [Quick start (local)](#quick-start-local)
- [Cookbook](#cookbook)
- [Troubleshooting](#troubleshooting)
- [Development](#development)

## What's inside

| Project | What it does | How you run it |
| --- | --- | --- |
| 🛠️ [`peter-cli/`](peter-cli/) | CLI: YouTube → mp3/mp4, convert formats, compress videos, trim clips, make GIFs, lo-fi-ify audio | One-off commands (Docker or local) |
| 🔊 [`sfx-zzzone/`](sfx-zzzone/) | Website: one search box that fans out to many sound-effect sites | Long-running service on <http://localhost:8000> |

Each project is fully independent: its own `pyproject.toml` (managed with
[uv](https://docs.astral.sh/uv/)), its own Dockerfile, its own tests. The root
`docker-compose.yml` ties them together, and CI
([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) lints and tests each
project on every push.

## Quick start (Docker)

The only prerequisite is Docker — ffmpeg and everything else is baked into the
images, and the first run builds them automatically.

**🛠️ peter-cli** — use the `peter` wrapper (Windows: `.\peter`, elsewhere:
`./peter`). It exchanges files through `./data`: downloads land there, and
files you want to work on go there first, referred to by bare name:

```sh
./peter --help
./peter yt mp3 "https://www.youtube.com/watch?v=..."
./peter yt mp4 "https://www.youtube.com/watch?v=..." --max-height 720
./peter convert clip.mov --to mp4      # convert ./data/clip.mov
./peter compress clip.mp4 -t 10MB      # shrink to fit under 10 MB
./peter trim song.mp3 -s 0:45 -e 1:30  # cut out a slice
./peter gif clip.mp4 -s 2 -e 6         # video → looping GIF
./peter lofi song.wav --intensity 10   # degrade audio on purpose
```

The wrapper is a one-liner around
`docker compose run --rm peter-cli ...` — the long form works too.

**🔊 sfx zzzone** — long-running service on <http://localhost:8000>:

```sh
docker compose up -d sfx-zzzone   # start
docker compose down               # stop
```

## Quick start (local)

Prerequisites: [uv](https://docs.astral.sh/uv/); peter-cli also needs `ffmpeg`
on PATH (`winget install Gyan.FFmpeg` / `brew install ffmpeg` /
`apt install ffmpeg`).

**🛠️ peter-cli:**

```sh
cd peter-cli
uv run peter-cli --help
```

**🔊 sfx zzzone:**

```sh
cd sfx-zzzone
uv run sfx-zzzone        # http://127.0.0.1:8000
```

(Or skip the `cd`: `uv run --project peter-cli peter-cli --help` works from
the repo root.)

Full command references live in each project's README:
[`peter-cli/README.md`](peter-cli/README.md) ·
[`sfx-zzzone/README.md`](sfx-zzzone/README.md).

## Cookbook

Written for a local install; running through Docker instead? Swap `peter-cli`
for the `./peter` wrapper and keep the files in `./data`.

**Grab audio or video from YouTube** (any yt-dlp supported site works):

```sh
peter-cli yt mp3 "https://www.youtube.com/watch?v=..."                  # song as mp3
peter-cli yt mp4 "https://www.youtube.com/watch?v=..."                  # video as mp4 (max 1080p)
peter-cli yt mp4 "https://www.youtube.com/watch?v=..." --max-height 720 # smaller file
peter-cli yt mp3 "https://..." --out music/                             # choose the output dir
```

**Convert between formats** (anything ffmpeg can do; output lands next to the input):

```sh
peter-cli convert clip.mov --to mp4               # video → video
peter-cli convert song.wav --to mp3               # audio → audio
peter-cli convert clip.mp4 --to mp3               # extract the audio track from a video
peter-cli convert *.wav --to mp3                  # several files in one go
peter-cli convert song.wav --to mp3 --out out/    # write into a directory instead
peter-cli convert song.wav --to mp3 --force       # overwrite an existing output
```

**Compress a video** (always writes an mp4; `--target` runs a two-pass encode to land under a size):

```sh
peter-cli compress clip.mov                   # writes clip.compressed.mp4
peter-cli compress clip.mp4 --target 10MB     # fit under 10 MB (e.g. for chat uploads)
peter-cli compress clip.mp4 --crf 35          # no target: crank quality-based compression
```

**Trim a clip** (times are seconds or `[hh:]mm:ss(.ms)`; either bound is optional):

```sh
peter-cli trim song.mp3 --start 0:45 --end 1:30   # writes song.trim.mp3
peter-cli trim clip.mp4 -s 90                     # drop the first 90 seconds
peter-cli trim clip.mp4 -e 0:10                   # keep only the first 10 seconds
```

**Make a GIF** (proper palette handling, so colors don't turn to mush):

```sh
peter-cli gif clip.mp4                        # whole video, 480px wide, 12 fps
peter-cli gif clip.mp4 -s 2 -e 6              # just seconds 2-6
peter-cli gif clip.mp4 --width 320 --fps 8    # smaller file
```

**Ruin a track on purpose** (mono, bit-crushed, muffled mp3):

```sh
peter-cli lofi song.wav                  # writes song.lofi.mp3
peter-cli lofi song.wav --intensity 3    # gentle: old-radio vibes
peter-cli lofi song.wav --intensity 10   # maximum: barely audio
```

**Chain them** — download, cut the good part, degrade it:

```sh
peter-cli yt mp3 "https://www.youtube.com/watch?v=..."
peter-cli trim "Some Song.mp3" -s 0:45 -e 1:30
peter-cli lofi "Some Song.trim.mp3" --intensity 8
```

## Troubleshooting

- **`ffmpeg not found on PATH`** — you're running locally without ffmpeg.
  Install it (`winget install Gyan.FFmpeg` / `brew install ffmpeg` /
  `apt install ffmpeg`) or use the Docker wrapper, which has it baked in.
- **A command says the file doesn't exist (Docker)** — the container only sees
  `./data`. Put the input file there and pass its bare name:
  `./peter convert clip.mov --to mp4`.
- **YouTube download fails or picks a bad format** — yt-dlp needs a recent
  version and a JS runtime for full YouTube extraction. The Docker image ships
  both (deno included), so try `./peter` first; locally, update with
  `cd peter-cli && uv sync --upgrade-package yt-dlp`.
- **Port 8000 is taken** — change the mapping in `docker-compose.yml`
  (e.g. `"8080:8000"`), or locally run with `SFX_ZZZONE_PORT=8080`.
- **"Open all" only opens one tab** — allow pop-ups for the sfx zzzone page.

## Development

Everything runs **inside a project directory** (e.g. `cd peter-cli`):

```sh
uv run pytest       # tests
uv run ruff check   # lint
```

CI runs the same two commands for every project, plus a `docker compose build`
check. Conventions (Python 3.13, ruff rules, how to add a new tool) are
documented in [`CLAUDE.md`](CLAUDE.md).
