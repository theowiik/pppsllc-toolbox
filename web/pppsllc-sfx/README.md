# PPPSLLC SFX

Tiny website for hunting sound effects: type a query once and get search links
for every SFX site in [`sites.py`](src/pppsllc_sfx/sites.py), plus an "open all"
button. Press `/` to jump back to the search box.

## Run

Docker (from the repo root):

```sh
docker compose up -d pppsllc-sfx   # http://localhost:8000
```

Local:

```sh
uv run pppsllc-sfx                 # http://127.0.0.1:8000
```

`PPPSLLC_SFX_HOST` / `PPPSLLC_SFX_PORT` override the bind address (defaults
`127.0.0.1:8000`; the Docker image sets host `0.0.0.0`).

## Adding a site

Add a `Site` to `src/pppsllc_sfx/sites.py` with a `{q}` placeholder in the search
URL. Sites change their URL schemes now and then; that file is the only place
to fix.

Dev tip (from the repo root): `docker compose watch pppsllc-sfx` syncs `src/`
into the running container and restarts it on every save.

## Development

```sh
uv run pytest
uv run ruff check
```
