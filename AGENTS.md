# AGENTS.md

Guidance for agents (Claude Code and others) working in this repository.
`README.md` is the user-facing overview; `docs/` holds the longer guides.

## Scope of work

- Implement only the features the user explicitly requests in the tools they specify.
  Limit supporting changes, tests and documentation to what the request needs.
- [TODO.md](TODO.md) lists optional ideas.
  A checklist entry, its position in the list or a similar feature in another app never grants permission to implement it.
- Leave unrelated fixes, refactors and extra features alone.
  If you spot something worth doing, mention it separately and wait for the user to request it.
- If the requested feature is ambiguous or cannot be implemented as requested, ask before choosing a substitute or expanding the scope.

## Names

Read [`docs/naming.md`](docs/naming.md) before naming anything. In short:

- Every tool has a Title Case **display name** and a **slug** that follows from it (lowercase, spaces → hyphens): PPPSLLC Kubrick → `pppsllc-kubrick`.
  The slug is the folder, package, binary or command, Docker image and compose service, wrapper, workflow, app id `com.pppsllc.<slug>` and download name.
- The company is "Peter Photo's Photo Services LLC", short form **PPPSLLC**: one word, never "PPPS LLC".
- Downloads are `<slug>-<os>-<arch>.<ext>` with Rust's OS and arch names and no version.
- The tools: PPPSLLC Toolbox (`pppsllc-toolbox`), PPPSLLC Mozart (`pppsllc-mozart`), PPPSLLC Kubrick (`pppsllc-kubrick`); PPPSLLC CLI (`pppsllc-cli`), PPPSLLC Mosh (`pppsllc-mosh`), PPPSLLC SFX (`pppsllc-sfx`).
- Every tool is "PPPSLLC <Name>" (slug `pppsllc-<name>`): "Peter" alone is never a name. Desktop apps are named after a famous artist of their field (PPPSLLC Mozart, PPPSLLC Kubrick).
- The old names (every `peter-*` and "Peter <Name>", the launcher, Peter Suite, sfx zzzone, datamosh as a tool name, `./peter`, `./mosh`) are gone; `docs/naming.md` lists them and the few that stay on purpose. Never group the desktop apps as a "suite": each is its own product.

## Repository structure

A monorepo of **independent** projects, grouped by kind. Deliberately *not* a uv workspace: each project has its own dependency manifest and lockfile and its own build, so projects stay separable.

| Folder | What | Built with | Notes |
| --- | --- | --- | --- |
| `desktop/` | A Cargo workspace of the desktop apps `pppsllc-mozart` and `pppsllc-kubrick` and their shared `common` (`pppsllc-common`); each app has its own version and releases | Nix | Own `AGENTS.md`; each app has one too |
| `desktop/pppsllc-toolbox/` | PPPSLLC Toolbox, a Tauri app that installs, updates and opens PPPSLLC Mozart and PPPSLLC Kubrick from this repo's releases, and updates itself | Nix | Own Cargo project (excluded from the workspace), own `AGENTS.md` |
| `cli/pppsllc-cli/` | PPPSLLC CLI, Python (Typer) | uv, Docker | |
| `cli/pppsllc-mosh/` | PPPSLLC Mosh, Ruby | Bundler, Docker | |
| `web/pppsllc-sfx/` | PPPSLLC SFX, Python (FastAPI + Jinja2) | uv, Docker | |
| `bin/` | One wrapper pair per command-line tool: `pppsllc-cli`/`pppsllc-cli.cmd`, `pppsllc-mosh`/`pppsllc-mosh.cmd` | | |
| `docs/` | Naming, cookbook, troubleshooting, releasing, adding a tool | | |

- **PPPSLLC CLI**: `yt mp3`/`yt mp4` download via yt-dlp; `convert`, `compress`, `img`, `img-convert`, `trim`, `gif` and `lofi` transcode and mangle via ffmpeg (plus `heif.py` for heic).
  Entry point `src/pppsllc_cli/cli.py`; each subcommand's logic lives in its own module (`yt.py`, `convert.py`, `compress.py`, `img.py`, `img_convert.py`, `trim.py`, `gif.py`, `lofi.py`), sharing `ffmpeg.py` (`run_ffmpeg`, `format_args`, `probe_duration`, `probe_image`) and `paths.py` (output resolution and the overwrite guard).
  `ToolboxError` (`errors.py`) is the user-facing error type that `cli.py` turns into a clean exit.
- **PPPSLLC Mosh**: blanks I-frames so scenes smear into each other. Entry point `bin/pppsllc-mosh` → `lib/pppsllc_mosh/cli.rb` (OptionParser, module `PppsllcMosh`); `converter.rb` turns any input into a mosh-ready AVI/Xvid via ffmpeg, `mosher.rb` does the frame surgery via the AviGlitch gem, and `ffmpeg.rb`/`paths.rb`/`errors.rb` (`PppsllcMosh::Error`) mirror PPPSLLC CLI's helpers.
  "Datamosh" stays as the word for the effect.
- **PPPSLLC SFX**: `src/pppsllc_sfx/app.py`; a search query fans out to the sites listed in `sites.py`. `PPPSLLC_SFX_HOST`/`PPPSLLC_SFX_PORT` set the bind address.
- **The wrappers** in `bin/` run `docker compose -f <repo>/docker-compose.yml run --rm <slug>`; keep each pair in sync with each other and with the other pair.
  Both auto-mount: any argument that is a **full** path to an existing file or folder sets `TOOLBOX_DATA` to that folder (which `docker-compose.yml` interpolates as the `/data` mount, `${TOOLBOX_DATA:-./data}`) and is rewritten to `.` or its basename, so `./bin/pppsllc-cli img-convert D:\Video\game --to png` works as typed.
  `--data <dir>` does it explicitly. Only absolute paths qualify (a relative one would make `--to png` mean a `png` folder in the cwd), and two paths in different folders is an error, since there is one mount.
  Batch gotchas the `.cmd` files depend on: `%*` ignores `shift`, so the argument list is rebuilt by hand, appended with `set ARGS=%ARGS% "%~1"` and **not** `set "ARGS=..."` (whose quote pairing lets an `&` in a URL split the line); values a `call` sets can't be read inside the same `( block )` because cmd expands them while parsing, hence the label-and-goto style; and the files **must** stay CRLF (`.gitattributes` enforces it) or cmd fails to find its own labels.

## Commands

Inside a Python project (`cli/pppsllc-cli`, `web/pppsllc-sfx`):

```sh
uv run pytest                             # tests (ffmpeg tests skip without it: on NixOS wrap in `nix shell nixpkgs#ffmpeg nixpkgs#libheif -c`)
uv run pytest tests/test_yt.py -k name    # single test
uv run ruff check                         # lint
uv run pppsllc-cli --help                   # run the CLI (needs ffmpeg on PATH)
uv run pppsllc-sfx                          # run the site: http://127.0.0.1:8000
```

Inside `cli/pppsllc-mosh` it's Bundler instead (on NixOS: `nix shell nixpkgs#ruby_3_4 nixpkgs#ffmpeg`):

```sh
bundle install                                     # once (and after Gemfile changes)
bundle exec rake test                              # tests (integration tests skip without ffmpeg)
bundle exec rake test TEST=test/test_mosher.rb     # single file
bundle exec ruby bin/pppsllc-mosh --help             # run the CLI (needs ffmpeg with libxvid)
```

The desktop apps: see `desktop/AGENTS.md` and `desktop/pppsllc-toolbox/AGENTS.md` (`nix develop`, then cargo).

Docker, from the repository root:

```sh
./bin/pppsllc-cli <args>                      # wrapper for the line below (Windows: .\bin\pppsllc-cli)
docker compose run --rm pppsllc-cli <args>    # one-off runs; files land in ./data
./bin/pppsllc-mosh <args>                     # same idea for PPPSLLC Mosh
docker compose up -d pppsllc-sfx              # long-running site on :8000
docker compose watch pppsllc-sfx              # dev loop: syncs src/ and restarts on save
```

The `pppsllc-cli` and `pppsllc-mosh` compose services use the `cli` profile, so plain `docker compose up` only starts the website.

## CI and distribution

One workflow per thing that ships (`docs/releasing.md` has the how-to):

- `docker-tools.yml`: tests the Docker tools, builds each image on native amd64 and arm64 runners (no QEMU; BuildKit layers cached in GitHub's cache, written only by main), and on every push to main joins the halves and publishes multi-arch images to `ghcr.io/theowiik/pppsllc-toolbox/<slug>` (`:latest` + `:sha-<sha>`).
  Each package must be flipped to **Public** once in the GitHub UI after its first push, or anonymous pulls 404.
  The no-clone story is deliberately nothing more than the plain `docker run` one-liners in README's "without cloning" section: no install scripts, no wrapper distribution; the owner prefers one explicit command that is identical across OSes.
- `pppsllc-mozart.yml`, `pppsllc-kubrick.yml`: one per app, both calling `desktop-app.yml`. Pushes only test the app on Linux; Windows and macOS tests and the portable downloads run only for a release or a manual run. An `<app>-vX.Y.Z` tag (or a manual run with "release") publishes them with `make_latest: false`.
- `pppsllc-toolbox.yml`: tests the toolbox; a manual run with "release" publishes it as the repository's **latest** release, which installed copies read their updates from.
- `.github/actions/setup-ffmpeg`: the shared FFmpeg the desktop builds link against.
- Caching: rust-cache in every Rust job saves only on main (pull requests and tags read main's caches, and the repository gets 10 GB) and also on failure; setup-uv and setup-ruby cache by lockfile. Release builds only warm up on main through a manual run without "release", so do one before a release if the cache has gone cold.
- Every action is pinned to a commit hash with its version in a comment (`uses: owner/action@<sha> # v1.2.3`); keep it that way for new steps. `.github/dependabot.yml` bumps them, and every lockfile, once a month in one grouped pull request per ecosystem.
- App and toolbox releases carry build provenance (`actions/attest-build-provenance`), which needs `id-token: write` and `attestations: write`: in `desktop-app.yml`'s release job and in both calling workflows, since a called workflow can't get more permissions than its caller grants.

Each workflow only runs for changes to its own folders.

## Adding a new tool

See `docs/adding-a-tool.md`. In short: small and command-shaped → a PPPSLLC CLI subcommand; bigger → its own project in `cli/<slug>/` or `web/<slug>/` with the two-step Dockerfile, a compose service, a `bin/` wrapper pair for commands, and a slot in `docker-tools.yml`; a desktop app → a crate in the `desktop/` workspace.
Non-Python is fine when a dependency demands it (PPPSLLC Mosh is Ruby for the AviGlitch gem).

## Conventions

- Python 3.13, `uv_build` backend, ruff with `E,F,I,UP,B,SIM` at line length 100, pytest; replicate this config in any new project's `pyproject.toml`.
- Docs: one heading per tool with its display name; plain words a beginner understands.
- The PPPSLLC CLI Docker image bakes in ffmpeg, `libheif-examples` **and deno**: yt-dlp needs a JS runtime for full YouTube extraction. Deno is not required for local runs (yt-dlp falls back), but keep it in the image.
- `yt_dlp` is imported lazily inside `yt.download()` because the import is slow; keep it that way. Same idea in PPPSLLC Mosh: `aviglitch` is required lazily inside `CLI#mosh`.
- `img`'s size estimates come from a bits-per-pixel value per preset (`img.py`), calibrated against what ffmpeg's mjpeg encoder actually writes for detailed photographic content. Re-measure if the presets' quality values change. Its jpeg output pins `-pix_fmt yuvj420p`: from RGB input mjpeg otherwise picks 4:4:4, which is bigger and less widely supported.
- `lofi`'s `--pitch` shifts with `asetrate`+`aresample`+`atempo` rather than `rubberband`, which is a build-time ffmpeg option and missing from most packages. It runs at a fixed 44.1 kHz working rate so the ratio is known without probing the input, and runs *before* the degradation filters so the crush artifacts land at the final pitch. One octave either way is the cap because that keeps the tempo correction inside a single `atempo`'s 0.5-2.0 range.
- heic is **libheif's** job, not ffmpeg's: ffmpeg cannot write heic at all, and reads tiled ones one 512x512 tile at a time, so `heif.py` wraps `heif-dec`/`heif-convert`/`heif-enc` the way `ffmpeg.py` wraps ffmpeg. libheif only speaks jpg and png, so `img_convert.py` bridges other formats through a temporary png. Keep heic out of `img.py`, whose size estimates and presets are mjpeg-specific.
- The PPPSLLC CLI image is on **trixie, not bookworm**, for libheif 1.19: bookworm's 1.15 fails on iPhone heic files with "Metadata not correctly assigned to image". libheif's codecs are separate packages there (and on CI's Ubuntu): `libheif-plugin-libde265` to read, `libheif-plugin-x265` to write; without them libheif says "No HEVC encoder available". The heic tests check `heif-enc --list-encoders` rather than just `which`, so a machine missing the plugins skips them instead of failing.
- **File extensions lie**: iPhone shares hand out `.HEIC` files holding a plain jpeg, so `img_convert.py` picks the decoder from `sniff_format()`'s magic bytes, not the suffix. When the bytes already match the target format it renames instead of re-encoding, which is both lossless and faster.
- `img-convert` is the only command that **deletes** user files (it replaces originals), so it keeps two guards: `cli.py` prints the full plan and confirms before anything runs (`--force` skips only the prompt), and `img_convert.py` encodes to a temp file in the same directory and `os.replace`s it into place, so a failed encode never leaves a stub where the original was. Outputs that would land on an existing file are skipped, never overwritten.
- PPPSLLC Mosh's conversion must encode with **libxvid**, not ffmpeg's native `mpeg4` encoder: with B-frames off the native encoder never emits scene-cut I-frames (only fixed-GOP ones), and scene-cut I-frames are exactly what the mosh blanks; with the native encoder cuts just repaint cleanly and nothing smears. Xvid runs its own scene detection. Ruby style there: 3.4, minitest + rake, frozen string literals, no linter.
