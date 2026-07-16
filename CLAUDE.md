# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Repository structure

A monorepo of **independent** uv projects — deliberately *not* a uv workspace. Each top-level directory (`peter-cli/`, `sfx-zzzone/`) has its own `pyproject.toml`, `uv.lock`, `.venv`, and Dockerfile, so projects stay separable. The root `docker-compose.yml` ties them together.

- `peter-cli/` — the toolbox CLI (Typer): `yt mp3`/`yt mp4` download via yt-dlp; `convert`, `compress`, `trim`, `gif` and `lofi` transcode/mangle via ffmpeg. Entry point: `src/peter_cli/cli.py`; each subcommand's logic lives in its own module (`yt.py`, `convert.py`, `compress.py`, `trim.py`, `gif.py`, `lofi.py`), sharing `ffmpeg.py` (`run_ffmpeg`, `format_args`, `probe_duration`) and `paths.py` (output resolution + overwrite guard). `ToolboxError` (`errors.py`) is the user-facing error type that `cli.py` turns into a clean exit.
- `sfx-zzzone/` — FastAPI + Jinja2 site (`src/sfx_zzzone/app.py`), branded "sfx zzzone"; a search query fans out to the sites listed in `sites.py`.
- `peter` / `peter.cmd` — thin root wrappers around `docker compose run --rm peter-cli`; keep them in sync with each other.

## Commands

All commands run **inside a project directory** (e.g. `cd peter-cli`):

```sh
uv run pytest                     # tests
uv run pytest tests/test_yt.py -k name   # single test
uv run ruff check                 # lint
uv run peter-cli --help           # run the CLI (needs ffmpeg on PATH)
uv run sfx-zzzone                  # run the site: http://127.0.0.1:8000
```

Docker (from the repo root):

```sh
./peter <args>                             # wrapper for the line below (Windows: .\peter)
docker compose run --rm peter-cli <args>   # one-off CLI runs; files land in ./data
docker compose up -d sfx-zzzone             # long-running service on :8000
docker compose watch sfx-zzzone             # dev loop: syncs src/ + restarts on save
```

The `peter-cli` compose service uses the `cli` profile so plain `docker compose up` only starts web services.

## Adding a new tool

- Small and command-shaped → new subcommand in `peter-cli/src/peter_cli/cli.py` with its logic in a new module; raise `ToolboxError` for user-facing failures and reuse the `paths.py`/`ffmpeg.py` helpers.
- Bigger, long-running, or has a UI → its own top-level project: `uv init --package <name>`, add a Dockerfile (copy the existing two-step `uv sync --no-install-project` pattern), wire it into `docker-compose.yml`, and add it to the matrix in `.github/workflows/ci.yml`.

## Conventions

- Python 3.13, `uv_build` backend, ruff with `E,F,I,UP,B,SIM` at line length 100, pytest — replicate this config in any new project's `pyproject.toml`.
- The peter-cli Docker image bakes in ffmpeg **and deno**: yt-dlp needs a JS runtime for full YouTube extraction. Deno is not required for local runs (yt-dlp falls back), but keep it in the image.
- `yt_dlp` is imported lazily inside `yt.download()` because the import is slow — keep it that way.
