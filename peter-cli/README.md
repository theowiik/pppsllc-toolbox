# peter-cli

The PPPS LLC toolbox CLI: download YouTube as mp3/mp4, convert audio/video
between formats, compress videos, trim clips, make GIFs, and lo-fi-ify audio.
Built on [yt-dlp](https://github.com/yt-dlp/yt-dlp) and ffmpeg.

## Commands

```sh
peter-cli yt mp3 <url>                  # download audio as mp3
peter-cli yt mp4 <url>                  # download video as mp4 (default max 1080p)
peter-cli yt mp4 <url> --max-height 720
peter-cli convert clip.mov --to mp4     # writes clip.mp4 next to the input
peter-cli convert *.wav --to mp3        # several files in one go
peter-cli compress clip.mov             # writes clip.compressed.mp4
peter-cli compress clip.mp4 -t 10MB     # two-pass encode to fit under 10 MB
peter-cli trim song.mp3 -s 0:45 -e 1:30 # writes song.trim.mp3
peter-cli gif clip.mp4 -s 2 -e 6        # writes clip.gif (480px wide, 12 fps)
peter-cli lofi song.wav                 # writes song.lofi.mp3, degraded on purpose
peter-cli lofi song.wav --intensity 10  # 1 = mild, 10 = barely audio
```

- `yt` commands take `--out/-o <dir>`; default is `$PETER_CLI_OUT` or the current
  directory. Any yt-dlp supported site works, not just YouTube.
- `convert` handles anything ffmpeg can (video → video, audio → audio, and
  video → mp3 to extract audio). It takes any number of input files; with more
  than one, `--out` must be a directory.
- `compress` shrinks a video into a widely playable mp4 (h264 + aac). Without
  a target it uses quality-based compression (`--crf`, default 28; higher =
  smaller). With `--target/-t` (`10MB`, `500KB`, `1.5GB`, ...) it probes the
  duration and runs a two-pass encode sized to land just under the cap —
  handy for upload limits.
- `trim` cuts out `[--start, --end]`; times are seconds or `[hh:]mm:ss(.ms)`,
  and either bound can be left off. It re-encodes, so cuts land exactly where
  you asked.
- `gif` converts video to a looping GIF with proper palette handling.
  `--width` (default 480) and `--fps` (default 12) trade size for quality;
  `--start/--end` GIF just a slice.
- `lofi` makes audio sound intentionally bad: mono, bit-crushed, muffled,
  low-sample-rate, low-bitrate mp3.
- Every command that writes a file takes `--out/-o` and refuses to overwrite
  unless you pass `--force/-f`.

## Run

Local (needs `ffmpeg` on PATH):

```sh
uv run peter-cli --help
```

Docker (ffmpeg included; files land in `<repo>/data`):

```sh
./peter yt mp3 "https://www.youtube.com/watch?v=..."   # wrapper at the repo root
docker compose run --rm peter-cli yt mp3 "https://..." # the long form
```

## Develop

```sh
uv run pytest
uv run ruff check
```
