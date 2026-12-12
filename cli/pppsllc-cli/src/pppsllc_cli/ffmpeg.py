import shutil
import subprocess
from pathlib import Path
from typing import NamedTuple

from pppsllc_cli.errors import ToolboxError

# Extra ffmpeg args per output format, where ffmpeg's defaults are poor.
_FORMAT_ARGS: dict[str, list[str]] = {
    "mp3": ["-q:a", "0"],  # best VBR quality instead of the default 128k
}


def require_ffmpeg() -> str:
    """Return the ffmpeg executable path, or raise if it is not installed."""
    path = shutil.which("ffmpeg")
    if path is None:
        raise ToolboxError(
            "ffmpeg not found on PATH. Install it (winget install Gyan.FFmpeg / "
            "brew install ffmpeg / apt install ffmpeg) or run through Docker instead."
        )
    return path


def require_ffprobe() -> str:
    """Return the ffprobe executable path, or raise if it is not installed."""
    path = shutil.which("ffprobe")
    if path is None:
        raise ToolboxError(
            "ffprobe not found on PATH; it ships with ffmpeg, so install that "
            "(winget install Gyan.FFmpeg / brew install ffmpeg / apt install ffmpeg) "
            "or run through Docker instead."
        )
    return path


def probe_duration(input_path: Path) -> float:
    """The media file's duration in seconds, via ffprobe."""
    result = subprocess.run(
        [
            require_ffprobe(), "-v", "error",
            "-show_entries", "format=duration",
            "-of", "default=noprint_wrappers=1:nokey=1",
            str(input_path),
        ],
        capture_output=True,
        text=True,
    )
    try:
        duration = float(result.stdout.strip())
    except ValueError:
        duration = 0.0
    if result.returncode != 0 or duration <= 0:
        raise ToolboxError(f"Could not read the duration of {input_path}.")
    return duration


class ImageInfo(NamedTuple):
    """An image's pixel dimensions and pixel format, as ffprobe sees them."""

    width: int
    height: int
    pix_fmt: str


def probe_image(input_path: Path) -> ImageInfo:
    """Read an image's size and pixel format, via ffprobe."""
    result = subprocess.run(
        [
            require_ffprobe(), "-v", "error",
            "-select_streams", "v:0",
            "-show_entries", "stream=width,height,pix_fmt",
            "-of", "default=noprint_wrappers=1",
            str(input_path),
        ],
        capture_output=True,
        text=True,
    )
    fields = dict(
        line.split("=", 1) for line in result.stdout.splitlines() if "=" in line
    )
    try:
        width, height = int(fields["width"]), int(fields["height"])
    except (KeyError, ValueError):
        width = height = 0
    if result.returncode != 0 or width <= 0 or height <= 0:
        raise ToolboxError(f"Could not read {input_path} as an image.")
    return ImageInfo(width, height, fields.get("pix_fmt", "unknown"))


def format_args(output: Path) -> list[str]:
    """Quality tweaks for the output's format, if any."""
    return _FORMAT_ARGS.get(output.suffix.lstrip(".").lower(), [])


def run_ffmpeg(args: list[str], stats: bool = True) -> None:
    """Run ffmpeg quietly (progress stats only), raising ToolboxError on failure.

    Still images encode instantly, so those callers pass stats=False: the meter would only
    scribble over their own output."""
    stats_args = ["-stats"] if stats else []
    cmd = [require_ffmpeg(), "-hide_banner", "-loglevel", "error", *stats_args, *args]
    result = subprocess.run(cmd)
    if result.returncode != 0:
        raise ToolboxError(f"ffmpeg failed with exit code {result.returncode}.")
