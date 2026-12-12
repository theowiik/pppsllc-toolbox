"""Turn a video (or a slice of it) into a looping GIF via ffmpeg's palette filters."""

from pathlib import Path

from pppsllc_cli import paths
from pppsllc_cli.ffmpeg import run_ffmpeg
from pppsllc_cli.trim import seek_args


def gif_filters(width: int, fps: int) -> str:
    """A palettegen/paletteuse filtergraph: far better colors than ffmpeg's default."""
    scaled = f"fps={fps},scale={width}:-1:flags=lanczos"
    return f"{scaled},split[a][b];[a]palettegen[p];[b][p]paletteuse"


def gif(
    input_path: Path,
    start: str | None = None,
    end: str | None = None,
    width: int = 480,
    fps: int = 12,
    out: Path | None = None,
    force: bool = False,
) -> Path:
    input_args, output_args = seek_args(start, end)
    output = paths.resolve_output(input_path, f"{input_path.stem}.gif", out)
    paths.ensure_writable(output, force)
    run_ffmpeg(
        [
            *input_args,
            "-i", str(input_path),
            *output_args,
            "-filter_complex", gif_filters(width, fps),
            "-y", str(output),
        ]
    )
    return output
