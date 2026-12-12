<!-- BEGIN ground-rules (last updated: 2026-11-29) -->

# Agentic Coding Context

## Table of Contents

- [About this section](#about-this-section)
- [Installing or updating](#installing-or-updating)
- [Before coding](#before-coding)
- [Writing code](#writing-code)
- [Finishing up](#finishing-up)
- [Replies](#replies)
- [Markdown](#markdown)

## About this section

These are ground rules for how to work, shared across repos.
The latest version lives at https://github.com/theowiik/agents.md.
Everything between the `BEGIN ground-rules` and `END ground-rules` markers belongs to it.
Repo-specific rules elsewhere in this file take priority over these.

## Installing or updating

Only do this when asked to.

If you have a shell, run this from the repo root instead of doing steps 1 to 3 by hand.
It copies the text without it passing through you, so it stays byte identical.

```sh
url=https://raw.githubusercontent.com/theowiik/agents.md/main/AGENTS.md
block=$(mktemp)
curl -fsSL "$url" | sed -n '/^<!-- BEGIN ground-rules/,/^<!-- END ground-rules -->$/p' > "$block"
if [ ! -s "$block" ]; then
  echo "Could not fetch the ground rules."
elif grep -q '^<!-- BEGIN ground-rules' AGENTS.md 2>/dev/null; then
  awk -v block="$block" '
    /^<!-- BEGIN ground-rules/ { while ((getline line < block) > 0) print line; skip = 1; next }
    /^<!-- END ground-rules -->$/ { skip = 0; next }
    !skip
  ' AGENTS.md > AGENTS.md.tmp && mv AGENTS.md.tmp AGENTS.md
elif [ -f AGENTS.md ]; then
  { cat "$block"; echo; cat AGENTS.md; } > AGENTS.md.tmp && mv AGENTS.md.tmp AGENTS.md
else
  cp "$block" AGENTS.md
fi
rm -f "$block"
```

1. Fetch https://raw.githubusercontent.com/theowiik/agents.md/main/AGENTS.md.
2. Take everything from the `BEGIN ground-rules` line to the `END ground-rules` line, including both lines.
   Copy it exactly, byte for byte.
   Don't reformat, translate, or change anything in it.
3. In the current repo's root:
   - If there is no `AGENTS.md`, create it with that text.
   - If `AGENTS.md` already has the markers, replace the text between them, including the marker lines.
   - If `AGENTS.md` exists without the markers, add the text at the top and keep everything else unchanged.
4. Review the rest of `AGENTS.md` for rules that say the same thing as a ground rule.
   Remove those duplicates from outside the markers, so they only live in the ground rules.
   If a rule conflicts with a ground rule, ask the user which one to keep.
5. Don't change anything else outside the markers, except in step 6.
6. If this is the first install (the markers were not there before), ask the user if they want existing docs converted to follow these rules.
   This includes the rest of `AGENTS.md` and other Markdown files in the repo, but never the text inside the markers.
   Only convert if they say yes, and only change formatting and language, not meaning.

## Before coding

- If something is unclear, ask instead of guessing.

## Writing code

- Only modify what was requested, don't "fix" or "improve" other stuff.
- Write the simplest code that solves the problem, with no extra features or abstractions "for later".
- Match the existing code style and conventions.
- Don't add dependencies without asking.
- Write code and documentation in English, unless told otherwise.

## Finishing up

- Check that your work actually works (run tests, build, or linter) before saying it's done.
- Don't commit, push, or delete things unless asked.

## Replies

- Keep replies simple and short.

## Markdown

- Use semantic line breaks in Markdown files: one sentence or thought per line.

<!-- END ground-rules -->

# AGENTS.md

Guidance for agents (Claude Code and others) working in this repository.
`README.md` is the user-facing overview; `docs/` holds the longer guides.

## Scope of work

- Implement only the features the user explicitly requests in the tools they specify.
  Limit supporting changes, tests and documentation to what the request needs.
- [desktop/FEATURES.md](desktop/FEATURES.md) lists optional ideas.
  A checklist entry, its position in the list or a similar feature in another app never grants permission to implement it.
- If you spot something worth doing, mention it separately and wait for the user to request it.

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
| `cli/pppsllc-cli/` | PPPSLLC CLI, Python (Typer) | uv, Docker | Own `AGENTS.md` |
| `cli/pppsllc-mosh/` | PPPSLLC Mosh, Ruby | Bundler, Docker | Own `AGENTS.md` |
| `web/pppsllc-sfx/` | PPPSLLC SFX, Python (FastAPI + Jinja2) | uv, Docker | |
| `bin/` | One wrapper pair per command-line tool: `pppsllc-cli`/`pppsllc-cli.cmd`, `pppsllc-mosh`/`pppsllc-mosh.cmd` | | |
| `docs/` | Naming, cookbook, troubleshooting, releasing, adding a tool | | |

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
- Tool-specific conventions live in each project's own `AGENTS.md`.
