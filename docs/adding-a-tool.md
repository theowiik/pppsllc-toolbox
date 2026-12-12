# Adding a tool

First pick its display name and slug ([`naming.md`](naming.md)): "PPPSLLC" plus one word; a desktop app is named after a famous artist of its field (PPPSLLC Mozart for music, PPPSLLC Kubrick for film), and the slug that follows from it.
Then pick where it goes by what kind of thing it is.

## A command

Small and command-shaped: a new subcommand of PPPSLLC CLI.
Add it to `cli/pppsllc-cli/src/pppsllc_cli/cli.py` with its logic in a module of its own, raise `ToolboxError` for anything the user should see, and reuse the `paths.py` and `ffmpeg.py` helpers.

Bigger, or it needs another language: a project of its own in `cli/<slug>/`.

1. `uv init --package <slug>` (or the other language's equivalent; PPPSLLC Mosh is Ruby because its key library is a gem).
2. Copy the two-step Dockerfile from `cli/pppsllc-cli` (dependencies first, then the source).
3. Add a service to `docker-compose.yml` with `profiles: ["cli"]` and the `/data` mount.
4. Add a wrapper pair, `bin/<slug>` and `bin/<slug>.cmd`, copied from `bin/pppsllc-cli` (keep the `.cmd` CRLF and add the sh one to `.gitattributes`).
5. Add it to `.github/workflows/docker-tools.yml`: the test matrix and the publish matrix.

## A website

Same as a command project, but in `web/<slug>/`, and its compose service has a port instead of a profile.

## A desktop app

A new crate in `desktop/`, added to the workspace in `desktop/Cargo.toml`, with its own version, a workflow like `pppsllc-mozart.yml` that calls `desktop-app.yml`, and an entry in `desktop/packaging/apps.sh`.
Build its UI from `pppsllc-common` so it looks like the others, and give it an icon in `desktop/packaging/icons/`.
To ship it through PPPSLLC Toolbox, the packaging scripts make an `<slug>-<os>-<arch>.zip` for it, and a new entry in `TOOLS` (`desktop/pppsllc-toolbox/src/library.rs`) offers it.
`desktop/AGENTS.md` has the details.

## Every tool

- A `README.md` that starts with its display name as the heading.
- Python: 3.13, the `uv_build` backend, ruff with `E,F,I,UP,B,SIM` at line length 100, pytest.
- A line in the table of the root `README.md` and in [`naming.md`](naming.md#the-tools).
