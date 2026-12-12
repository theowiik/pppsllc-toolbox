"""PPPSLLC SFX web app: search sound effects across many sites at once."""

import os
from pathlib import Path

import uvicorn
from fastapi import FastAPI, Request
from fastapi.responses import HTMLResponse
from fastapi.templating import Jinja2Templates

from pppsllc_sfx.sites import SITES, Access

app = FastAPI(title="PPPSLLC SFX")
templates = Jinja2Templates(directory=Path(__file__).parent / "templates")


@app.get("/", response_class=HTMLResponse)
def index(request: Request, q: str = ""):
    q = q.strip()
    groups = []
    if q:
        for access in Access:
            sites = [(site.name, site.url(q)) for site in SITES if site.access is access]
            if sites:
                groups.append((access.value, sites))
    return templates.TemplateResponse(
        request, "index.html", {"q": q, "groups": groups, "site_count": len(SITES)}
    )


@app.get("/healthz")
def healthz() -> dict[str, bool]:
    return {"ok": True}


def main() -> None:
    """Entry point for the `pppsllc-sfx` command."""
    uvicorn.run(
        "pppsllc_sfx.app:app",
        host=os.environ.get("PPPSLLC_SFX_HOST", "127.0.0.1"),
        port=int(os.environ.get("PPPSLLC_SFX_PORT", "8000")),
    )
