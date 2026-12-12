"""Cut a clip out of an audio or video file (re-encodes, so cuts are exact)."""

from pathlib import Path

from pppsllc_cli import paths
from pppsllc_cli.errors import ToolboxError
from pppsllc_cli.ffmpeg import format_args, run_ffmpeg


def parse_time(value: str) -> float:
    """Parse '90', '1:30' or '1:02:03.5' into seconds."""
    message = f"Invalid time {value!r}; use seconds or [hh:]mm:ss."
    parts = value.split(":")
    if len(parts) > 3:
        raise ToolboxError(message)
    try:
        numbers = [float(part) for part in parts]
    except ValueError:
        raise ToolboxError(message) from None
    if any(number < 0 for number in numbers):
        raise ToolboxError(message)
    seconds = 0.0
    for number in numbers:
        seconds = seconds * 60 + number
    return seconds


def seek_args(start: str | None, end: str | None) -> tuple[list[str], list[str]]:
    """ffmpeg (input, output) args selecting the start-end slice of the input."""
    start_s = parse_time(start) if start is not None else None
    end_s = parse_time(end) if end is not None else None
    if start_s is not None and end_s is not None and end_s <= start_s:
        raise ToolboxError("--end must be after --start.")
    input_args = ["-ss", str(start_s)] if start_s is not None else []
    output_args = ["-t", str(end_s - (start_s or 0.0))] if end_s is not None else []
    return input_args, output_args


def trim(
    input_path: Path,
    start: str | None = None,
    end: str | None = None,
    out: Path | None = None,
    force: bool = False,
) -> Path:
    if start is None and end is None:
        raise ToolboxError("Nothing to trim: pass --start and/or --end.")
    input_args, output_args = seek_args(start, end)
    name = f"{input_path.stem}.trim{input_path.suffix}"
    output = paths.resolve_output(input_path, name, out)
    paths.ensure_writable(output, force)
    run_ffmpeg(
        [*input_args, "-i", str(input_path), *output_args, *format_args(output), "-y", str(output)]
    )
    return output
