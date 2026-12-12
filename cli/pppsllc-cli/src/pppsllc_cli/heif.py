"""libheif's command line tools: ffmpeg can neither read nor write heic, so heic goes here."""

import shutil
import subprocess
from pathlib import Path

from pppsllc_cli.errors import ToolboxError

# The formats heif-convert writes and heif-enc reads; anything else travels via png.
BRIDGE_FORMATS = ("jpg", "png")


def require_tool(name: str) -> str:
    """Return the path to one of libheif's tools, or raise if it is not installed."""
    path = shutil.which(name)
    if path is None:
        raise ToolboxError(
            f"{name} not found on PATH; heic needs libheif's tools (apt install "
            "libheif-examples / brew install libheif). The Docker image has them, "
            "so bin/pppsllc-cli works without installing anything."
        )
    return path


def _decoder() -> str:
    """libheif 1.18 renamed heif-convert to heif-dec; older installs only ship the old name."""
    for name in ("heif-dec", "heif-convert"):
        found = shutil.which(name)
        if found is not None:
            return found
    return require_tool("heif-dec")  # not there under either name: raise with the hint


def _run(command: list[str], failure: str) -> None:
    """Run a libheif tool quietly - its chatter only matters when something goes wrong."""
    result = subprocess.run(command, capture_output=True, text=True)
    if result.returncode != 0:
        lines = (result.stderr or result.stdout).strip().splitlines()
        raise ToolboxError(f"{failure}{': ' + lines[-1].strip() if lines else '.'}")


def decode(source: Path, output: Path, quality: int) -> Path:
    """Turn a heic file into jpg or png, whichever OUTPUT's suffix asks for.

    Returns the file that was actually written: heif-convert numbers its output
    (out-1.png, out-2.png, ...) when a heic holds several images, so the caller gets the
    first one instead of a name that was never created."""
    _run(
        [_decoder(), "-q", str(quality), str(source), str(output)],
        f"Could not read {source.name} as a heic image",
    )
    if output.exists():
        return output
    numbered = sorted(output.parent.glob(f"{output.stem}-*{output.suffix}"))
    if not numbered:
        raise ToolboxError(f"Could not read {source.name} as a heic image.")
    return numbered[0]


def encode(source: Path, output: Path, quality: int) -> None:
    """Turn a jpg or png into heic."""
    _run(
        [require_tool("heif-enc"), "-q", str(quality), str(source), "-o", str(output)],
        f"Could not write {output.name} as heic",
    )
