# AGENTS.md

Guidance for agents working in `cli/pppsllc-cli/`.
Read the root `AGENTS.md` first for names, the wrappers, commands and repository-wide conventions.
`README.md` is the user-facing description.

## Layout

- `yt mp3`/`yt mp4` download via yt-dlp; `convert`, `compress`, `img`, `img-convert`, `trim`, `gif` and `lofi` transcode and mangle via ffmpeg (plus `heif.py` for heic).
- Entry point `src/pppsllc_cli/cli.py`; each subcommand's logic lives in its own module (`yt.py`, `convert.py`, `compress.py`, `img.py`, `img_convert.py`, `trim.py`, `gif.py`, `lofi.py`), sharing `ffmpeg.py` (`run_ffmpeg`, `format_args`, `probe_duration`, `probe_image`) and `paths.py` (output resolution and the overwrite guard).
- `ToolboxError` (`errors.py`) is the user-facing error type that `cli.py` turns into a clean exit.

## Conventions

- The Docker image bakes in ffmpeg, `libheif-examples` **and deno**: yt-dlp needs a JS runtime for full YouTube extraction.
  Deno is not required for local runs (yt-dlp falls back), but keep it in the image.
- `yt_dlp` is imported lazily inside `yt.download()` because the import is slow; keep it that way.
- `img`'s size estimates come from a bits-per-pixel value per preset (`img.py`), calibrated against what ffmpeg's mjpeg encoder actually writes for detailed photographic content.
  Re-measure if the presets' quality values change.
  Its jpeg output pins `-pix_fmt yuvj420p`: from RGB input mjpeg otherwise picks 4:4:4, which is bigger and less widely supported.
- `lofi`'s `--pitch` shifts with `asetrate`+`aresample`+`atempo` rather than `rubberband`, which is a build-time ffmpeg option and missing from most packages.
  It runs at a fixed 44.1 kHz working rate so the ratio is known without probing the input, and runs *before* the degradation filters so the crush artifacts land at the final pitch.
  One octave either way is the cap because that keeps the tempo correction inside a single `atempo`'s 0.5-2.0 range.
- heic is **libheif's** job, not ffmpeg's: ffmpeg cannot write heic at all, and reads tiled ones one 512x512 tile at a time, so `heif.py` wraps `heif-dec`/`heif-convert`/`heif-enc` the way `ffmpeg.py` wraps ffmpeg.
  libheif only speaks jpg and png, so `img_convert.py` bridges other formats through a temporary png.
  Keep heic out of `img.py`, whose size estimates and presets are mjpeg-specific.
- The image is on **trixie, not bookworm**, for libheif 1.19: bookworm's 1.15 fails on iPhone heic files with "Metadata not correctly assigned to image".
  libheif's codecs are separate packages there (and on CI's Ubuntu): `libheif-plugin-libde265` to read, `libheif-plugin-x265` to write; without them libheif says "No HEVC encoder available".
  The heic tests check `heif-enc --list-encoders` rather than just `which`, so a machine missing the plugins skips them instead of failing.
- **File extensions lie**: iPhone shares hand out `.HEIC` files holding a plain jpeg, so `img_convert.py` picks the decoder from `sniff_format()`'s magic bytes, not the suffix.
  When the bytes already match the target format it renames instead of re-encoding, which is both lossless and faster.
- `img-convert` is the only command that **deletes** user files (it replaces originals), so it keeps two guards: `cli.py` prints the full plan and confirms before anything runs (`--force` skips only the prompt), and `img_convert.py` encodes to a temp file in the same directory and `os.replace`s it into place, so a failed encode never leaves a stub where the original was.
  Outputs that would land on an existing file are skipped, never overwritten.
