"""Convert audio/video files between formats using ffmpeg."""

from pathlib import Path

from pppsllc_cli import paths
from pppsllc_cli.ffmpeg import format_args, run_ffmpeg


def resolve_output(input_path: Path, to: str, out: Path | None) -> Path:
    to = to.lstrip(".").lower()
    return paths.resolve_output(input_path, input_path.with_suffix(f".{to}").name, out)


def convert(input_path: Path, to: str, out: Path | None = None, force: bool = False) -> Path:
    output = resolve_output(input_path, to, out)
    paths.ensure_writable(output, force)
    run_ffmpeg(["-i", str(input_path), *format_args(output), "-y", str(output)])
    return output
