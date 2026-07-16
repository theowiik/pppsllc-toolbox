# sfx zzzone

Tiny website for hunting sound effects: type a query once and get search links
for every SFX site in [`sites.py`](src/sfx_zzzone/sites.py), plus an "open all"
button. Press `/` to jump back to the search box.

## Run

Docker (from the repo root):

```sh
docker compose up -d sfx-zzzone   # http://localhost:8000
```

Local:

```sh
uv run sfx-zzzone                 # http://127.0.0.1:8000
```

`SFX_ZZZONE_HOST` / `SFX_ZZZONE_PORT` override the bind address (defaults
`127.0.0.1:8000`; the Docker image sets host `0.0.0.0`).

## Adding a site

Add a `Site` to `src/sfx_zzzone/sites.py` with a `{q}` placeholder in the search
URL. Sites change their URL schemes now and then; that file is the only place
to fix.

Dev tip (from the repo root): `docker compose watch sfx-zzzone` syncs `src/`
into the running container and restarts it on every save.

## Develop

```sh
uv run pytest
uv run ruff check
```
