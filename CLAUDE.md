# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Repository structure

A monorepo of **independent** projects — deliberately *not* a uv workspace. Each top-level directory (`peter-cli/`, `sfx-zzzone/`, `datamosh/`) has its own dependency manifest + lockfile (`pyproject.toml`/`uv.lock` for the Python projects, `Gemfile`/`Gemfile.lock` for the Ruby one) and its own Dockerfile, so projects stay separable. The root `docker-compose.yml` ties them together.

- `peter-cli/` — the toolbox CLI (Typer): `yt mp3`/`yt mp4` download via yt-dlp; `convert`, `compress`, `img`, `img-convert`, `trim`, `gif` and `lofi` transcode/mangle via ffmpeg (plus `heif.py` for heic). Entry point: `src/peter_cli/cli.py`; each subcommand's logic lives in its own module (`yt.py`, `convert.py`, `compress.py`, `img.py`, `img_convert.py`, `trim.py`, `gif.py`, `lofi.py`), sharing `ffmpeg.py` (`run_ffmpeg`, `format_args`, `probe_duration`, `probe_image`) and `paths.py` (output resolution + overwrite guard). `ToolboxError` (`errors.py`) is the user-facing error type that `cli.py` turns into a clean exit.
- `sfx-zzzone/` — FastAPI + Jinja2 site (`src/sfx_zzzone/app.py`), branded "sfx zzzone"; a search query fans out to the sites listed in `sites.py`.
- `datamosh/` — the one Ruby project: datamoshing CLI (blanks I-frames so scenes smear into each other). Entry point `bin/datamosh` → `lib/datamosh/cli.rb` (OptionParser); `converter.rb` turns any input into a mosh-ready AVI/Xvid via ffmpeg, `mosher.rb` does the frame surgery via the AviGlitch gem, and `ffmpeg.rb`/`paths.rb`/`errors.rb` (`Datamosh::Error`) mirror peter-cli's helpers.
- `peter` / `peter.cmd`, `mosh` / `mosh.cmd` — thin root wrappers around `docker compose run --rm <peter-cli|datamosh>`; keep each pair in sync with each other. Both auto-mount: any argument that is a **full** path to an existing file or folder sets `TOOLBOX_DATA` to that folder (which `docker-compose.yml` interpolates as the `/data` mount, `${TOOLBOX_DATA:-./data}`) and is rewritten to `.` or its basename, so `./peter img-convert D:\Video\game --to png` works as typed. `--data <dir>` does it explicitly. Only absolute paths qualify — a relative one would make `--to png` mean a `png` folder in the cwd — and two paths in different folders is an error, since there is one mount. Batch gotchas the `.cmd` pair depends on: `%*` ignores `shift` so the argument list is rebuilt by hand, appended with `set ARGS=%ARGS% "%~1"` and **not** `set "ARGS=..."` (whose quote pairing lets an `&` in a URL split the line); values a `call` sets can't be read inside the same `( block )` because cmd expands them while parsing, hence the label-and-goto style; and the files **must** stay CRLF (`.gitattributes` enforces it) or cmd fails to find its own labels.

## Commands

All commands run **inside a project directory** (e.g. `cd peter-cli`):

```sh
uv run pytest                     # tests
uv run pytest tests/test_yt.py -k name   # single test
uv run ruff check                 # lint
uv run peter-cli --help           # run the CLI (needs ffmpeg on PATH)
uv run sfx-zzzone                  # run the site: http://127.0.0.1:8000
```

datamosh is Ruby, so inside `datamosh/` it's bundler instead of uv:

```sh
bundle install                        # once (and after Gemfile changes)
bundle exec rake test                 # tests (integration tests skip without ffmpeg)
bundle exec rake test TEST=test/test_mosher.rb   # single file
bundle exec ruby bin/datamosh --help  # run the CLI (needs ffmpeg with libxvid)
```

Docker (from the repo root):

```sh
./peter <args>                             # wrapper for the line below (Windows: .\peter)
docker compose run --rm peter-cli <args>   # one-off CLI runs; files land in ./data
./mosh <args>                              # same idea for datamosh (Windows: .\mosh)
docker compose up -d sfx-zzzone             # long-running service on :8000
docker compose watch sfx-zzzone             # dev loop: syncs src/ + restarts on save
```

The `peter-cli` and `datamosh` compose services use the `cli` profile so plain `docker compose up` only starts web services.

Distribution: the `publish` job in `.github/workflows/ci.yml` pushes multi-arch (amd64 + arm64, via QEMU) images of all three projects to `ghcr.io/theowiik/pppsllc-toolbox/<project>` (`:latest` + `:sha-<sha>`) on every push to main, gated on the test jobs. Each package must be flipped to **Public** once in the GitHub UI after its first push, or anonymous pulls 404. The no-clone story is deliberately nothing more than the plain `docker run` one-liners in README's "Run anywhere" section — no install scripts, no wrapper distribution; the owner prefers one explicit command that is identical across OSes.

## Adding a new tool

- Small and command-shaped → new subcommand in `peter-cli/src/peter_cli/cli.py` with its logic in a new module; raise `ToolboxError` for user-facing failures and reuse the `paths.py`/`ffmpeg.py` helpers.
- Bigger, long-running, or has a UI → its own top-level project: `uv init --package <name>`, add a Dockerfile (copy the existing two-step `uv sync --no-install-project` pattern), wire it into `docker-compose.yml`, and add it to the matrix in `.github/workflows/ci.yml`.
- Non-Python is fine when a dependency demands it (datamosh is Ruby for the AviGlitch gem): same shape — own lockfile, same two-step Dockerfile pattern, own CI job when the uv matrix doesn't fit.

## Conventions

- Python 3.13, `uv_build` backend, ruff with `E,F,I,UP,B,SIM` at line length 100, pytest — replicate this config in any new project's `pyproject.toml`.
- The peter-cli Docker image bakes in ffmpeg, `libheif-examples` **and deno**: yt-dlp needs a JS runtime for full YouTube extraction. Deno is not required for local runs (yt-dlp falls back), but keep it in the image.
- `yt_dlp` is imported lazily inside `yt.download()` because the import is slow — keep it that way. Same idea in datamosh: `aviglitch` is required lazily inside `CLI#mosh`.
- `img`'s size estimates come from a bits-per-pixel value per preset (`img.py`), calibrated against what ffmpeg's mjpeg encoder actually writes for detailed photographic content. Re-measure if the presets' quality values change. Its jpeg output pins `-pix_fmt yuvj420p`: from RGB input mjpeg otherwise picks 4:4:4, which is bigger and less widely supported.
- `lofi`'s `--pitch` shifts with `asetrate`+`aresample`+`atempo` rather than `rubberband`, which is a build-time ffmpeg option and missing from most packages. It runs at a fixed 44.1 kHz working rate so the ratio is known without probing the input, and runs *before* the degradation filters so the crush artifacts land at the final pitch. One octave either way is the cap because that keeps the tempo correction inside a single `atempo`'s 0.5-2.0 range.
- heic is **libheif's** job, not ffmpeg's: ffmpeg cannot write heic at all, and reads tiled ones one 512x512 tile at a time, so `heif.py` wraps `heif-dec`/`heif-convert`/`heif-enc` the way `ffmpeg.py` wraps ffmpeg. libheif only speaks jpg and png, so `img_convert.py` bridges other formats through a temporary png. Keep heic out of `img.py`, whose size estimates and presets are mjpeg-specific.
- The peter-cli image is on **trixie, not bookworm**, for libheif 1.19: bookworm's 1.15 fails on iPhone heic files with "Metadata not correctly assigned to image". libheif's codecs are separate packages there (and on CI's Ubuntu) — `libheif-plugin-libde265` to read, `libheif-plugin-x265` to write — and without them libheif says "No HEVC encoder available". The heic tests check `heif-enc --list-encoders` rather than just `which`, so a machine missing the plugins skips them instead of failing.
- **File extensions lie**: iPhone shares hand out `.HEIC` files holding a plain jpeg, so `img_convert.py` picks the decoder from `sniff_format()`'s magic bytes, not the suffix. When the bytes already match the target format it renames instead of re-encoding, which is both lossless and faster.
- `img-convert` is the only command that **deletes** user files (it replaces originals), so it keeps two guards: `cli.py` prints the full plan and confirms before anything runs (`--force` skips only the prompt), and `img_convert.py` encodes to a temp file in the same directory and `os.replace`s it into place, so a failed encode never leaves a stub where the original was. Outputs that would land on an existing file are skipped, never overwritten.
- datamosh's conversion must encode with **libxvid**, not ffmpeg's native `mpeg4` encoder: with B-frames off the native encoder never emits scene-cut I-frames (only fixed-GOP ones), and scene-cut I-frames are exactly what the mosh blanks — with the native encoder cuts just repaint cleanly and nothing smears. Xvid runs its own scene detection. Ruby style there: 3.4, minitest + rake, frozen string literals, no linter.
