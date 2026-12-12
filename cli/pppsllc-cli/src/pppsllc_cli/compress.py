"""Shrink a video: single-pass CRF by default, two-pass bitrate targeting for a size cap."""

import os
import re
import tempfile
from pathlib import Path

from pppsllc_cli import paths
from pppsllc_cli.errors import ToolboxError
from pppsllc_cli.ffmpeg import probe_duration, run_ffmpeg

_UNITS = {
    "b": 1,
    "kb": 1000, "mb": 1000**2, "gb": 1000**3,
    "kib": 1024, "mib": 1024**2, "gib": 1024**3,
}
_SIZE_RE = re.compile(r"^\s*(\d+(?:\.\d+)?)\s*([kmg]i?b|b)?\s*$", re.IGNORECASE)

# Spend slightly less than the target so container overhead doesn't push us past it.
_MUX_OVERHEAD = 0.97
_MIN_VIDEO_KBPS = 25

# x264 settings shared by both modes; yuv420p + faststart keep the mp4 widely playable.
_VIDEO_ARGS = ["-c:v", "libx264", "-preset", "slow", "-pix_fmt", "yuv420p",
               "-movflags", "+faststart"]


def parse_size(value: str) -> int:
    """Parse '10MB', '500kb' or '1.5GB' into bytes (KB/MB/GB decimal, KiB/MiB/GiB binary)."""
    match = _SIZE_RE.match(value)
    if match is None:
        raise ToolboxError(f"Invalid size {value!r}; use e.g. 10MB, 500KB or 1.5GB.")
    number, unit = float(match.group(1)), (match.group(2) or "b").lower()
    size = int(number * _UNITS[unit])
    if size <= 0:
        raise ToolboxError(f"Invalid size {value!r}; it must be positive.")
    return size


def bitrates(target_bytes: int, duration: float) -> tuple[int, int]:
    """(video, audio) bitrates in kbit/s that fit TARGET_BYTES over DURATION seconds."""
    total = target_bytes * 8 * _MUX_OVERHEAD / duration / 1000
    audio = 128 if total >= 1000 else 64 if total >= 300 else 32
    video = int(total - audio)
    if video < _MIN_VIDEO_KBPS:
        raise ToolboxError(
            f"Target size is too small for a {duration:.0f}s video; "
            "pick a bigger size or trim the video first."
        )
    return video, audio


def compress(
    input_path: Path,
    target: str | None = None,
    crf: int = 28,
    out: Path | None = None,
    force: bool = False,
) -> Path:
    output = paths.resolve_output(input_path, f"{input_path.stem}.compressed.mp4", out)
    paths.ensure_writable(output, force)
    if target is None:
        run_ffmpeg(
            ["-i", str(input_path), *_VIDEO_ARGS, "-crf", str(crf),
             "-c:a", "aac", "-b:a", "128k", "-y", str(output)]
        )
        return output
    video_k, audio_k = bitrates(parse_size(target), probe_duration(input_path))
    rate_args = ["-b:v", f"{video_k}k", "-maxrate", f"{video_k}k", "-bufsize", f"{2 * video_k}k"]
    with tempfile.TemporaryDirectory() as tmp:
        log_args = ["-passlogfile", str(Path(tmp) / "ffmpeg2pass")]
        run_ffmpeg(
            ["-i", str(input_path), *_VIDEO_ARGS, *rate_args, *log_args,
             "-pass", "1", "-an", "-f", "null", "-y", os.devnull]
        )
        run_ffmpeg(
            ["-i", str(input_path), *_VIDEO_ARGS, *rate_args, *log_args,
             "-pass", "2", "-c:a", "aac", "-b:a", f"{audio_k}k", "-y", str(output)]
        )
    return output
