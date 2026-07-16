import shutil
import subprocess
from pathlib import Path

from peter_cli.errors import ToolboxError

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


def format_args(output: Path) -> list[str]:
    """Quality tweaks for the output's format, if any."""
    return _FORMAT_ARGS.get(output.suffix.lstrip(".").lower(), [])


def run_ffmpeg(args: list[str]) -> None:
    """Run ffmpeg quietly (progress stats only), raising ToolboxError on failure."""
    cmd = [require_ffmpeg(), "-hide_banner", "-loglevel", "error", "-stats", *args]
    result = subprocess.run(cmd)
    if result.returncode != 0:
        raise ToolboxError(f"ffmpeg failed with exit code {result.returncode}.")
