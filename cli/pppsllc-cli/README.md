# PPPSLLC CLI

`pppsllc-cli` is the PPPSLLC media lab: download, convert, compress and creatively
damage media from a terminal. Built on [yt-dlp](https://github.com/yt-dlp/yt-dlp),
ffmpeg and libheif. It is deliberately a collection of focused commands, not a
wizard that hides what it is doing.

## At a glance

| Job | Command | Output |
| --- | --- | --- |
| Download audio/video | `pppsllc-cli yt mp3/mp4 <url>` | mp3 or mp4 |
| Convert formats | `pppsllc-cli convert <files> --to <format>` | Next to each input |
| Shrink video | `pppsllc-cli compress <file>` | Compressed mp4 |
| Shrink images | `pppsllc-cli img <files>` | Preset-based jpg/webp |
| Convert an image folder | `pppsllc-cli img-convert <folder> --to <format>` | Replaces originals after confirmation |
| Cut a clip | `pppsllc-cli trim <file>` | Exact start/end clip |
| Make a GIF | `pppsllc-cli gif <video>` | Looping, palette-optimized GIF |
| Ruin audio | `pppsllc-cli lofi <file-or-folder>` | Intentionally bad mp3, optionally pitch-shifted |

Every command prints a compact `[OK]` status when it finishes. Destructive
batch work starts with a `[PLAN]`, and failures stay visible as `error:` lines,
so the output has some personality without becoming noise in a script.

## Commands

```sh
pppsllc-cli yt mp3 <url>                  # download audio as mp3
pppsllc-cli yt mp4 <url>                  # download video as mp4 (default max 1080p)
pppsllc-cli yt mp4 <url> --max-height 720
pppsllc-cli convert clip.mov --to mp4     # writes clip.mp4 next to the input
pppsllc-cli convert *.wav --to mp3        # several files in one go
pppsllc-cli compress clip.mov             # writes clip.compressed.mp4
pppsllc-cli compress clip.mp4 -t 10MB     # two-pass encode to fit under 10 MB
pppsllc-cli img photo.png --estimate      # what each preset would cost, writes nothing
pppsllc-cli img photo.png                 # writes photo.compressed.jpg (medium preset)
pppsllc-cli img *.jpg -p small            # squeeze a whole folder for chat/email
pppsllc-cli img-convert photos/ --to webp # one format for a whole folder, in place
pppsllc-cli img-convert photos/ --to jpg  # e.g. a folder of iPhone .heic shots
pppsllc-cli trim song.mp3 -s 0:45 -e 1:30 # writes song.trim.mp3
pppsllc-cli gif clip.mp4 -s 2 -e 6        # writes clip.gif (480px wide, 12 fps)
pppsllc-cli lofi song.wav                 # writes lofi.song.mp3, degraded on purpose
pppsllc-cli lofi song.wav --intensity 10  # 1 = mild, 10 = barely audio
pppsllc-cli lofi voice.wav --pitch 12     # an octave up, same length (-12 = an octave down)
pppsllc-cli lofi tracks/ -r               # ruin every audio file in a folder
```

- `yt` commands take `--out/-o <dir>`; default is `$PPPSLLC_CLI_OUT` or the current
  directory. Any yt-dlp supported site works, not just YouTube.
- `convert` handles anything ffmpeg can (video → video, audio → audio, and
  video → mp3 to extract audio). It takes any number of input files; with more
  than one, `--out` must be a directory.
- `compress` shrinks a video into a widely playable mp4 (h264 + aac). Without
  a target it uses quality-based compression (`--crf`, default 28; higher =
  smaller). With `--target/-t` (`10MB`, `500KB`, `1.5GB`, ...) it probes the
  duration and runs a two-pass encode sized to land just under the cap —
  handy for upload limits.
- `img` compresses images to a preset: `pristine` (basically lossless, full
  size), `high` (full size), `medium` (default, longest edge 2048), `small`
  (1280) and `tiny` (800). `--estimate` prints the output size of every preset
  for that image so you can pick before committing; the numbers assume
  photographic content, so flat graphics land smaller. Output is jpg, or webp
  when the source has transparency — override with `--to`, and override a
  preset's own settings with `--quality/-q` and `--max-dim/-m` (`0` = full
  size). Takes any number of files, same `--out` rule as `convert`.
- `img-convert` puts a whole folder into one format (`jpg`, `webp`, `png` or
  `heic`), **replacing the originals**. It reads those plus `bmp` and `tif`, so
  `--to jpg` on a folder of iPhone `.heic` shots does what you'd expect, and
  `--to heic` goes the other way. Images already in the target format are left
  alone, and so is anything whose output name is taken. It always prints the
  list of files it will replace first and asks for confirmation; `--force/-f`
  skips the prompt. `--recursive/-r` includes subfolders, `--quality/-q` sets
  the encode quality (default 100: a format switch shouldn't also degrade the
  image). Each image is built in a scratch directory next to the target and
  moved into place, so a failed conversion leaves the original where it was.
- heic goes through **libheif** (`heif-dec`/`heif-enc`), not ffmpeg, which can't
  write it and reads tiled ones a tile at a time. The Docker image ships the
  tools and codec plugins; locally, `apt install libheif-examples
  libheif-plugin-libde265 libheif-plugin-x265` (or `brew install libheif`), else
  use `bin/pppsllc-cli`. Only `img-convert` speaks heic — `img` is ffmpeg-only.
- Formats are detected from the file's **bytes**, not its name, because phones
  hand out `.HEIC` files that hold a plain jpeg. A file already in the target
  format under the wrong extension is renamed rather than re-encoded.
- `trim` cuts out `[--start, --end]`; times are seconds or `[hh:]mm:ss(.ms)`,
  and either bound can be left off. It re-encodes, so cuts land exactly where
  you asked.
- `gif` converts video to a looping GIF with proper palette handling.
  `--width` (default 480) and `--fps` (default 12) trade size for quality;
  `--start/--end` GIF just a slice.
- `lofi` makes audio sound intentionally bad: mono, bit-crushed, muffled,
  low-sample-rate, low-bitrate mp3. Point it at a **folder** and it degrades
  every audio file in it (`--recursive/-r` for subfolders), writing the
  `lofi.<name>.mp3` files next to the originals or into `--out` — the prefix
  leads so a run's output sorts together and filters with one `lofi.*` glob.
  Video is skipped in folder mode — a single video file still works — and so
  are the `lofi.*` files from an earlier run, so re-running can't stack the damage. One bad file
  doesn't stop the rest; the run just exits non-zero at the end.
  `--pitch/-p <semitones>` (-12 to 12) shifts a voice up or down on the way
  through, keeping the original length: 12 is chipmunk, -12 is demon.
- Every command that writes a file takes `--out/-o` and refuses to overwrite
  unless you pass `--force/-f`.

## Run

Local (needs `ffmpeg` on PATH):

```sh
uv run pppsllc-cli --help
```

Docker (ffmpeg included; files land in `<repo>/data`):

```sh
./bin/pppsllc-cli yt mp3 "https://www.youtube.com/watch?v=..."   # wrapper, from the repo root
docker compose run --rm pppsllc-cli yt mp3 "https://..." # the long form
```

The container sees one folder at a time. Pass a **full** path to a file or
folder and the wrapper mounts that folder and rewrites the argument, so host
paths work as typed (`--data <dir>` says it explicitly):

```sh
./bin/pppsllc-cli img-convert ~/Pictures/game --to webp
.\bin\pppsllc-cli img-convert D:\Video\game --to png
```

## Development

```sh
uv run pytest
uv run ruff check
```
