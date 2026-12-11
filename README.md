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
./mosh clip.mp4                                        # datamosh it: clip.moshed.avi
docker compose up -d sfx-zzzone                        # http://localhost:8000
```

No repo at all? The images are public — one `docker run` line works on any
machine, see [Quick start (Docker)](#quick-start-docker).

- [What's inside](#whats-inside)
- [Feature map](#feature-map)
- [Quick start (Docker)](#quick-start-docker)
- [Quick start (local)](#quick-start-local)
- [Cookbook](#cookbook)
- [Troubleshooting](#troubleshooting)
- [Development](#development)

## What's inside

| Project | What it does | How you run it |
| --- | --- | --- |
| 🛠️ [`peter-cli/`](peter-cli/) | CLI: YouTube → mp3/mp4, convert formats, compress videos and images, trim clips, make GIFs, lo-fi-ify audio | One-off commands (Docker or local) |
| 🔊 [`sfx-zzzone/`](sfx-zzzone/) | Website: one search box that fans out to many sound-effect sites | Long-running service on <http://localhost:8000> |
| 🫠 [`datamosh/`](datamosh/) | CLI: datamosh videos — blank I-frames so one scene smears into the next | One-off commands (Docker or local) |
| 🎬🎹 [`peter-suite/`](peter-suite/) | Desktop apps: Video Editor (cut videos together, like a lightweight DaVinci Resolve, with projects that sync between devices) and Music Maker (make beats and songs, like a minimal FL Studio) | `nix run ./peter-suite#video-editor` or `#music-maker` (Nix) |

Each project is fully independent: its own dependency manifest + lockfile
(Python projects use [uv](https://docs.astral.sh/uv/), datamosh is Ruby with
Bundler), its own Dockerfile, its own tests. The root `docker-compose.yml`
ties them together, and CI
([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) lints and tests each
project on every push.

## Feature map

The toolbox is intentionally a box of sharp little instruments rather than one
giant media suite. Pick a job, run one command, get a file back:

| I want to... | Use | What it does |
| --- | --- | --- |
| Grab a song or video | `peter yt mp3/mp4` | Download anything yt-dlp supports, with an optional video height cap |
| Change a format | `peter convert` | Convert audio/video using ffmpeg, including extracting audio from video |
| Make a file smaller | `peter compress` / `peter img` | Hit a video size target or choose an image preset from `pristine` to `tiny` |
| Batch-normalize images | `peter img-convert` | Replace a folder's images with `jpg`, `webp`, `png` or `heic`, with a safety confirmation |
| Cut out a moment | `peter trim` | Make an exact audio/video clip with optional start and end bounds |
| Make it loop | `peter gif` | Produce a palette-optimized GIF with controllable width, fps and time range |
| Make audio worse on purpose | `peter lofi` | Bit-crush, muffle and mono-ify one file or a whole folder, and pitch a voice up or down |
| Make video worse on purpose | `mosh` | Datamosh scene cuts into glorious predictive-codec soup |
| Search for sound effects | `sfx zzzone` | Fan one query out to several sound-effect sites in a tiny web UI |
| Edit a video | Video Editor (`peter-suite/`) | Timeline, cuts, transitions, titles, keyframes, export; projects are folders you can sync |
| Make music | Music Maker (`peter-suite/`) | Channel rack, piano roll, playlist, mixer and built-in synths |

### Small-tool superpowers

- Docker wrappers mount the folder from a full host path automatically, so the
  command works the same from Windows, macOS and Linux.
- Commands refuse to overwrite existing output unless `--force` is explicit.
- Batch commands accept multiple files; `lofi` can recurse through folders and
  keeps its own previous output out of the next run.
- `img-convert` prints its destructive plan and asks before replacing originals.
- Image formats are detected from file bytes, not extensions, so mislabeled
  phone photos still have a fighting chance.
- The Docker image includes ffmpeg, Xvid, libheif and Deno, so the weird parts
  are ready without a local media-tool scavenger hunt.

## Quick start (Docker)

### Run anywhere (no clone)

CI publishes the images to public GHCR packages on every merge to main, so
any machine with [Docker](https://docs.docker.com/get-docker/) runs the tools
with one explicit command — no clone, no install, no account. The same line
works in bash, zsh and PowerShell; `${PWD}` mounts the folder you're standing
in, and files are read and written right there (cmd.exe users: `%cd%`):

```sh
docker run --rm -it -v "${PWD}:/data" ghcr.io/theowiik/pppsllc-toolbox/peter-cli --help
docker run --rm -it -v "${PWD}:/data" ghcr.io/theowiik/pppsllc-toolbox/peter-cli yt mp3 "https://www.youtube.com/watch?v=..."
docker run --rm -it -v "${PWD}:/data" ghcr.io/theowiik/pppsllc-toolbox/peter-cli convert clip.mov --to mp4
docker run --rm -it -v "${PWD}:/data" ghcr.io/theowiik/pppsllc-toolbox/datamosh clip.mp4
docker run -d -p 8000:8000 --restart unless-stopped ghcr.io/theowiik/pppsllc-toolbox/sfx-zzzone   # http://localhost:8000
```

On native Linux, add `--user "$(id -u):$(id -g)" -e HOME=/tmp` so the output
files belong to you instead of root. Update a tool with
`docker pull ghcr.io/theowiik/pppsllc-toolbox/<name>`.

### From a clone

Also only Docker — ffmpeg and everything else is baked into the images, and
the first run builds them automatically.

**🛠️ peter-cli** — use the `peter` wrapper (Windows: `.\peter`, elsewhere:
`./peter`). It exchanges files through `./data`: downloads land there, and
files you want to work on go there first, referred to by bare name:

```sh
./peter --help
./peter yt mp3 "https://www.youtube.com/watch?v=..."
./peter yt mp4 "https://www.youtube.com/watch?v=..." --max-height 720
./peter convert clip.mov --to mp4      # convert ./data/clip.mov
./peter compress clip.mp4 -t 10MB      # shrink to fit under 10 MB
./peter img photo.png -p small         # shrink an image (--estimate to compare presets)
./peter img-convert . --to webp        # put all of ./data into one format (asks first)
./peter trim song.mp3 -s 0:45 -e 1:30  # cut out a slice
./peter gif clip.mp4 -s 2 -e 6         # video → looping GIF
./peter lofi song.wav --intensity 10   # degrade audio on purpose (a folder works too)
./peter lofi voice.wav --pitch -5      # same length, five semitones lower
```

The container can only see one folder at a time. **Pass a full path** to a file
or folder and the wrapper mounts that folder for you, so this works as typed:

```sh
.\peter img-convert D:\Video\game --to png   # Windows
./peter img-convert ~/Pictures/game --to png
./peter compress ~/Videos/clip.mp4 -t 10MB   # a file works too
./mosh ~/Videos/clip.mp4                     # datamosh does the same
```

It prints which folder it mounted. Only full paths count — a bare word like
the `png` in `--to png` is never mistaken for a folder — and every path in one
command has to live in the same folder, since there is just the one mount.
`--data <dir>` says it explicitly when there is no path to go on:

```sh
./peter --data ~/Pictures/game img-convert . --to webp
```

The wrapper is a one-liner around
`docker compose run --rm peter-cli ...` — the long form works too (set
`TOOLBOX_DATA` to the folder for the same effect).

**🫠 datamosh** — same deal, with the `mosh` wrapper (Windows: `.\mosh`).
Any video format works as input; the output is always `<name>.moshed.avi`:

```sh
./mosh clip.mp4                       # blank every I-frame except the first
./mosh clip.mp4 --range 120..480      # only smear cuts inside that frame window
./mosh clip.mp4 --keep-avi            # also keep the clean AVI/Xvid intermediate
```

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

**🫠 datamosh** (Ruby 3.4+ and Bundler instead of uv; its ffmpeg must include
libxvid — distro/Gyan/Homebrew builds do):

```sh
cd datamosh
bundle install
bundle exec ruby bin/datamosh clip.mp4
```

Full command references live in each project's README:
[`peter-cli/README.md`](peter-cli/README.md) ·
[`sfx-zzzone/README.md`](sfx-zzzone/README.md) ·
[`datamosh/README.md`](datamosh/README.md).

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

**Compress an image** (presets from `pristine` to `tiny`; writes jpg, or webp
when the source has transparency):

```sh
peter-cli img photo.png --estimate          # size of every preset, writes nothing
peter-cli img photo.png                     # medium: writes photo.compressed.jpg
peter-cli img photo.jpg -p tiny             # thumbnail-sized
peter-cli img shot.png -p high --to webp    # keep full resolution, smaller file
peter-cli img *.jpg -p small --out shrunk/  # batch, into a directory
peter-cli img photo.jpg -q 90 -m 0          # own quality, no resizing
```

`--estimate` prints something like:

```
photo.png  4032x3024, 32.4 MB → jpg
  pristine  4032x3024      ~2.4 MB  basically lossless: full size, no visible change
  high      4032x3024      ~1.2 MB  full size, hard to tell from the original
  medium    2048x1536    ~176.9 KB  web and sharing: still sharp on any screen
  small     1280x960      ~49.2 KB  chat and email attachments
  tiny      800x600       ~14.4 KB  thumbnails and previews; artifacts visible
  estimates assume a photo; flat graphics come out smaller.
```

**Put a folder of images into one format** — `jpg`, `webp`, `png` or `heic`,
reading those plus `bmp` and `tif`. `img-convert` **replaces** the originals,
so it lists what it will touch and asks first:

```sh
peter-cli img-convert photos/ --to webp        # everything that isn't webp yet
peter-cli img-convert photos/ --to jpg         # e.g. a folder of iPhone .heic shots
peter-cli img-convert photos/ --to heic -r     # the other way, subfolders too
peter-cli img-convert photos/ --to webp -f     # skip the confirmation
.\peter img-convert D:\Video\game --to webp    # Docker: full path, mounted for you
```

```
This replaces 3 image(s) in photos with webp versions - the originals are deleted:
  holiday.png
  portrait.jpg
  scan.bmp
  skipping a.png: a.webp already exists
  1 file(s) already webp, left alone
Replace them? [y/N]:
```

heic is handled by libheif rather than ffmpeg, which can't write it. The Docker
image ships the tools; locally, `apt install libheif-examples
libheif-plugin-libde265 libheif-plugin-x265` or `brew install libheif`. Formats
are read from each file's bytes rather than its name, so the `.HEIC` files that
phones hand out holding a plain jpeg convert fine too.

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
peter-cli lofi song.wav                  # writes lofi.song.mp3
peter-cli lofi song.wav --intensity 3    # gentle: old-radio vibes
peter-cli lofi song.wav --intensity 10   # maximum: barely audio
peter-cli lofi tracks/                   # every audio file in the folder
peter-cli lofi tracks/ -r -o ruined/     # subfolders too, all output in one place
```

**Pitch a voice** with `--pitch/-p`, in semitones from -12 to 12. The clip keeps
its original length — only the pitch moves — so it stacks with `--intensity`:

```sh
peter-cli lofi voice.wav --pitch 12      # an octave up: chipmunk
peter-cli lofi voice.wav --pitch -12     # an octave down: demon
peter-cli lofi voice.wav -p -3 -i 2      # slightly lower, barely degraded
```

A folder run writes `lofi.<name>.mp3` beside each original — the prefix leads
so everything a run produced sorts together and `lofi.*` selects it — and leaves
the `lofi.*` files from an earlier run alone, so a second pass doesn't degrade
its own output.

**Ruin a video on purpose** (datamosh: blank the keyframes so every cut
smears the old scene into the new one; run through `./mosh` when using Docker):

```sh
./mosh clip.mp4                          # writes clip.moshed.avi
./mosh clip.mp4 --range 120..480         # only mosh cuts between frames 120-480
./mosh clip.mp4 --all                    # blank the first keyframe too: open on garbage
./mosh clip.mp4 -q 3 --gop 100           # lighter intermediate, more keyframes to blank
./mosh a.mp4 b.mov --out moshed/         # batch, into a directory
./peter convert clip.moshed.avi --to mp4 # bake the glitch into a shareable H.264
```

**Chain them** — download, cut the good part, degrade it:

```sh
peter-cli yt mp3 "https://www.youtube.com/watch?v=..."
peter-cli trim "Some Song.mp3" -s 0:45 -e 1:30
peter-cli lofi "Some Song.trim.mp3" --intensity 8   # writes lofi.Some Song.trim.mp3
```

## Troubleshooting

- **`ffmpeg not found on PATH`** — you're running locally without ffmpeg.
  Install it (`winget install Gyan.FFmpeg` / `brew install ffmpeg` /
  `apt install ffmpeg`) or use the Docker wrapper, which has it baked in.
- **A command says the file or directory doesn't exist (Docker)** — the
  container only sees one mounted folder, `./data` by default. Pass the **full**
  path (`.\peter img-convert D:\Video\game --to png`) and the wrapper mounts
  that folder; a relative path like `game\` is not enough to go on. Failing
  that, put the files in `./data` and use bare names, or say
  `--data <folder>` explicitly.
- **YouTube download fails or picks a bad format** — yt-dlp needs a recent
  version and a JS runtime for full YouTube extraction. The Docker image ships
  both (deno included), so try `./peter` first; locally, update with
  `cd peter-cli && uv sync --upgrade-package yt-dlp`.
- **Port 8000 is taken** — change the mapping in `docker-compose.yml`
  (e.g. `"8080:8000"`), or locally run with `SFX_ZZZONE_PORT=8080`.
- **"Open all" only opens one tab** — allow pop-ups for the sfx zzzone page.
- **The moshed file looks normal** — the source probably has no hard cuts, so
  the converted stream only ever had its opening keyframe (`datamosh` prints
  how many it blanked). Force extra keyframes with a smaller `--gop`, or check
  your `--range` actually contains a cut.
- **`Unknown encoder 'libxvid'` (local runs)** — your ffmpeg build lacks Xvid,
  which datamosh needs for scene-cut keyframes. Use `./mosh` (the image has
  it) or install a full ffmpeg build.
- **The moshed AVI plays weirdly outside mpv/VLC** — expected: the file is
  deliberately broken and has almost no keyframes to seek to. To share it,
  bake the look into clean H.264: `./peter convert clip.moshed.avi --to mp4`.

## Development

Everything runs **inside a project directory** (e.g. `cd peter-cli`):

```sh
uv run pytest       # tests
uv run ruff check   # lint
```

For the Ruby project it's Bundler instead:

```sh
cd datamosh
bundle exec rake test
```

CI runs the same checks for every project, plus a `docker compose build`
check. Conventions (Python 3.13, ruff rules, how to add a new tool) are
documented in [`CLAUDE.md`](CLAUDE.md).
