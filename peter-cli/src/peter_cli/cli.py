"""peter-cli - the PPPS LLC toolbox CLI."""

import os
from collections.abc import Callable
from importlib.metadata import version as pkg_version
from pathlib import Path
from typing import Annotated

import typer

from peter_cli import compress as compress_
from peter_cli import convert as convert_
from peter_cli import gif as gif_
from peter_cli import lofi as lofi_
from peter_cli import trim as trim_
from peter_cli import yt
from peter_cli.errors import ToolboxError

app = typer.Typer(
    no_args_is_help=True,
    context_settings={"help_option_names": ["-h", "--help"]},
    help="PPPS LLC toolbox: download, convert, trim and mangle audio/video.",
)
yt_app = typer.Typer(
    no_args_is_help=True,
    help="Download from YouTube (or any yt-dlp supported site).",
)
app.add_typer(yt_app, name="yt")


def _run[T](action: Callable[[], T]) -> T:
    """Run an action, turning ToolboxErrors into a clean exit."""
    try:
        return action()
    except ToolboxError as exc:
        typer.secho(f"error: {exc}", fg=typer.colors.RED, err=True)
        raise typer.Exit(code=1) from exc


def _version_callback(value: bool) -> None:
    if value:
        typer.echo(pkg_version("peter_cli"))
        raise typer.Exit()


@app.callback()
def main(
    version: Annotated[
        bool,
        typer.Option(
            "--version", callback=_version_callback, is_eager=True,
            help="Print the version and exit.",
        ),
    ] = False,
) -> None:
    pass


OutDir = Annotated[
    Path | None,
    typer.Option(
        "--out", "-o",
        file_okay=False,
        help="Output directory (default: $PETER_CLI_OUT or the current directory).",
    ),
]
OutPath = Annotated[
    Path | None,
    typer.Option("--out", "-o", help="Output file or directory (default: next to the input)."),
]
Force = Annotated[bool, typer.Option("--force", "-f", help="Overwrite an existing output.")]
Start = Annotated[
    str | None,
    typer.Option("--start", "-s", help="Start time: seconds or [hh:]mm:ss, e.g. 90 or 1:30."),
]
End = Annotated[
    str | None,
    typer.Option("--end", "-e", help="End time, same formats as --start."),
]


def _out_dir(out: Path | None) -> Path:
    out_dir = out if out is not None else Path(os.environ.get("PETER_CLI_OUT", "."))
    out_dir.mkdir(parents=True, exist_ok=True)
    return out_dir


@yt_app.command("mp3")
def yt_mp3(
    url: Annotated[str, typer.Argument(help="Video (or playlist) URL.")],
    out: OutDir = None,
) -> None:
    """Download the audio of URL as mp3."""
    _run(lambda: yt.download(url, yt.mp3_opts(_out_dir(out))))
    typer.secho("done", fg=typer.colors.GREEN)


@yt_app.command("mp4")
def yt_mp4(
    url: Annotated[str, typer.Argument(help="Video (or playlist) URL.")],
    out: OutDir = None,
    max_height: Annotated[
        int, typer.Option("--max-height", "-m", help="Cap the video height, e.g. 1080 or 720.")
    ] = 1080,
) -> None:
    """Download URL as mp4 video."""
    _run(lambda: yt.download(url, yt.mp4_opts(_out_dir(out), max_height)))
    typer.secho("done", fg=typer.colors.GREEN)


@app.command()
def convert(
    input_files: Annotated[
        list[Path],
        typer.Argument(
            exists=True, dir_okay=False, readable=True, help="The file(s) to convert."
        ),
    ],
    to: Annotated[str, typer.Option("--to", "-t", help="Target format: mp3, wav, mp4, webm, ...")],
    out: OutPath = None,
    force: Force = False,
) -> None:
    """Convert audio/video files to another format (anything ffmpeg can do)."""
    if len(input_files) > 1 and out is not None and not out.is_dir():
        typer.secho(
            "error: with multiple inputs, --out must be an existing directory.",
            fg=typer.colors.RED,
            err=True,
        )
        raise typer.Exit(code=2)
    for input_file in input_files:
        output = _run(lambda f=input_file: convert_.convert(f, to, out=out, force=force))
        typer.secho(f"wrote {output}", fg=typer.colors.GREEN)


@app.command()
def compress(
    input_file: Annotated[
        Path,
        typer.Argument(exists=True, dir_okay=False, readable=True, help="The video to compress."),
    ],
    target: Annotated[
        str | None,
        typer.Option(
            "--target", "-t",
            help="Size to stay under, e.g. 10MB or 500KB (uses a two-pass encode).",
        ),
    ] = None,
    crf: Annotated[
        int,
        typer.Option(
            "--crf", min=0, max=51,
            help="Quality when no --target is given: higher = smaller file (x264 CRF).",
        ),
    ] = 28,
    out: OutPath = None,
    force: Force = False,
) -> None:
    """Compress a video (writes <name>.compressed.mp4), optionally to fit under a size."""
    output = _run(
        lambda: compress_.compress(input_file, target=target, crf=crf, out=out, force=force)
    )
    typer.secho(f"wrote {output}", fg=typer.colors.GREEN)


@app.command()
def trim(
    input_file: Annotated[
        Path,
        typer.Argument(exists=True, dir_okay=False, readable=True, help="The file to trim."),
    ],
    start: Start = None,
    end: End = None,
    out: OutPath = None,
    force: Force = False,
) -> None:
    """Cut a clip out of an audio/video file (writes <name>.trim.<ext>)."""
    output = _run(lambda: trim_.trim(input_file, start=start, end=end, out=out, force=force))
    typer.secho(f"wrote {output}", fg=typer.colors.GREEN)


@app.command()
def gif(
    input_file: Annotated[
        Path,
        typer.Argument(
            exists=True, dir_okay=False, readable=True, help="The video to turn into a GIF."
        ),
    ],
    start: Start = None,
    end: End = None,
    width: Annotated[
        int,
        typer.Option("--width", "-w", min=16, help="GIF width in px; height keeps the aspect."),
    ] = 480,
    fps: Annotated[int, typer.Option("--fps", min=1, max=50, help="GIF frame rate.")] = 12,
    out: OutPath = None,
    force: Force = False,
) -> None:
    """Turn a video (or a slice of it) into a looping GIF."""
    output = _run(
        lambda: gif_.gif(
            input_file, start=start, end=end, width=width, fps=fps, out=out, force=force
        )
    )
    typer.secho(f"wrote {output}", fg=typer.colors.GREEN)


@app.command()
def lofi(
    input_file: Annotated[
        Path,
        typer.Argument(exists=True, dir_okay=False, readable=True, help="The audio file to ruin."),
    ],
    intensity: Annotated[
        int,
        typer.Option(
            "--intensity", "-i", min=1, max=10,
            help="How degraded, from 1 (mild) to 10 (barely audio).",
        ),
    ] = 7,
    out: OutPath = None,
    force: Force = False,
) -> None:
    """Make an audio file sound awful on purpose (mono, bit-crushed, muffled mp3)."""
    output = _run(lambda: lofi_.lofi(input_file, out=out, intensity=intensity, force=force))
    typer.secho(f"wrote {output}", fg=typer.colors.GREEN)
