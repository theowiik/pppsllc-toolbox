"""PPPSLLC CLI (pppsllc-cli): the PPPSLLC media lab."""

import os
from collections.abc import Callable
from importlib.metadata import version as pkg_version
from pathlib import Path
from typing import Annotated

import typer

from pppsllc_cli import compress as compress_
from pppsllc_cli import convert as convert_
from pppsllc_cli import gif as gif_
from pppsllc_cli import img as img_
from pppsllc_cli import img_convert as img_convert_
from pppsllc_cli import lofi as lofi_
from pppsllc_cli import trim as trim_
from pppsllc_cli import yt
from pppsllc_cli.errors import ToolboxError

app = typer.Typer(
    no_args_is_help=True,
    context_settings={"help_option_names": ["-h", "--help"]},
    rich_markup_mode="rich",
    help=(
        "PPPSLLC CLI, the PPPSLLC media lab: download, convert, compress, trim and mangle "
        "your audio/video until it behaves."
    ),
    epilog="Tip: every command is a tiny machine. Feed it a file and let it cook.",
)
yt_app = typer.Typer(
    no_args_is_help=True,
    help="The internet vacuum cleaner: download from YouTube or any yt-dlp supported site.",
)
app.add_typer(yt_app, name="yt")


def _run[T](action: Callable[[], T]) -> T:
    """Run an action, turning ToolboxErrors into a clean exit."""
    try:
        return action()
    except ToolboxError as exc:
        typer.secho(f"error: {exc}", fg=typer.colors.RED, err=True)
        raise typer.Exit(code=1) from exc


def _ok(message: str) -> None:
    """Print a compact, recognizable success marker for terminal output."""
    typer.secho(f"[OK] {message}", fg=typer.colors.GREEN)


def _version_callback(value: bool) -> None:
    if value:
        typer.echo(f"pppsllc-cli {pkg_version('pppsllc_cli')} // media lab online")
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
        help="Output directory (default: $PPPSLLC_CLI_OUT or the current directory).",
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
    out_dir = out if out is not None else Path(os.environ.get("PPPSLLC_CLI_OUT", "."))
    out_dir.mkdir(parents=True, exist_ok=True)
    return out_dir


def _check_batch_out(input_files: list[Path], out: Path | None) -> None:
    """Several inputs can't share one output file, so --out has to be a directory then."""
    if len(input_files) > 1 and out is not None and not out.is_dir():
        typer.secho(
            "error: with multiple inputs, --out must be an existing directory.",
            fg=typer.colors.RED,
            err=True,
        )
        raise typer.Exit(code=2)


@yt_app.command("mp3")
def yt_mp3(
    url: Annotated[str, typer.Argument(help="Video (or playlist) URL.")],
    out: OutDir = None,
) -> None:
    """Download the audio of URL as mp3."""
    _run(lambda: yt.download(url, yt.mp3_opts(_out_dir(out))))
    _ok("audio extracted. The internet has been vacuumed.")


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
    _ok("video captured. The pixels are secured.")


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
    _check_batch_out(input_files, out)
    for input_file in input_files:
        output = _run(lambda f=input_file: convert_.convert(f, to, out=out, force=force))
        _ok(f"converted -> {output}")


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
    _ok(f"compressed -> {output}")


def _show_estimates(input_file: Path, to: str | None) -> None:
    """Print what every preset would do to INPUT_FILE, without writing anything."""
    info, fmt, rows = _run(lambda: img_.preview(input_file, to=to))
    size = img_.human_size(input_file.stat().st_size)
    typer.secho(f"{input_file}  {info.width}x{info.height}, {size} → {fmt}", bold=True)
    for row in rows:
        typer.echo(
            f"  {row.name:<9} {f'{row.width}x{row.height}':<12}"
            f" {'~' + img_.human_size(row.size):>9}  {row.preset.blurb}"
        )
    typer.secho("  estimates assume a photo; flat graphics come out smaller.", dim=True)


@app.command()
def img(
    input_paths: Annotated[
        list[Path],
        typer.Argument(
            exists=True, readable=True, help="The image(s), or a folder of them, to shrink."
        ),
    ],
    preset: Annotated[
        str,
        typer.Option(
            "--preset", "-p",
            help=f"How hard to squeeze: {', '.join(img_.PRESETS)} (see --estimate).",
        ),
    ] = img_.DEFAULT_PRESET,
    to: Annotated[
        str | None,
        typer.Option(
            "--to", "-t",
            help="Output format: jpg or webp (default: jpg, or webp if the image has alpha).",
        ),
    ] = None,
    quality: Annotated[
        int | None,
        typer.Option(
            "--quality", "-q", min=1, max=100,
            help="Override the preset's quality: higher = better and bigger.",
        ),
    ] = None,
    max_dim: Annotated[
        int | None,
        typer.Option(
            "--max-dim", "-m", min=0,
            help="Override the preset's cap on the longest edge in px; 0 keeps full size.",
        ),
    ] = None,
    subfolder: Annotated[
        Path | None,
        typer.Option(
            "--subfolder", "-s",
            help="Put outputs in this relative subfolder, keeping their compressed filenames.",
        ),
    ] = None,
    estimate: Annotated[
        bool,
        typer.Option("--estimate", help="Show the size of every preset and write nothing."),
    ] = False,
    out: OutPath = None,
    force: Force = False,
) -> None:
    """Compress images (writes <name>.compressed.jpg), with presets from tiny to pristine.

    A folder processes its top-level images. Use --subfolder to group the outputs inside it.
    """
    input_files = _run(lambda: img_.collect_inputs(input_paths))
    _check_batch_out(input_files, out)
    for input_file in input_files:
        if estimate:
            _show_estimates(input_file, to)
            continue
        before = input_file.stat().st_size
        output = _run(
            lambda f=input_file: img_.compress(
                f,
                preset=preset,
                to=to,
                quality=quality,
                max_dim=max_dim,
                subfolder=subfolder,
                out=out,
                force=force,
            )
        )
        delta = img_.size_delta(before, output.stat().st_size)
        _ok(f"squeezed -> {output}  {delta}")


def _require_dir(directory: Path) -> None:
    """Check the folder exists, explaining the Docker mount when that is the likely cause."""
    if directory.is_dir():
        return
    hint = ""
    if os.environ.get("PPPSLLC_CLI_IN_DOCKER"):
        hint = (
            " Only the mounted folder is visible in Docker - pass the full path to the "
            "bin/pppsllc-cli wrapper and it mounts that folder for you."
        )
    raise ToolboxError(f"{directory} is not a directory.{hint}")


def _show_conflicts(plan: img_convert_.Plan) -> None:
    """Name the images left alone because their output would land on an existing file."""
    for source, target in plan.conflicts:
        typer.secho(
            f"  skipping {source.name}: {target.name} already exists",
            fg=typer.colors.YELLOW,
        )


def _show_plan(plan: img_convert_.Plan, directory: Path, fmt: str) -> None:
    """Spell out what the conversion is about to replace, before anything is touched."""
    typer.secho(
        f"[PLAN] This replaces {len(plan.convert)} image(s) in {directory} with {fmt} versions "
        "- the originals are deleted:",
        bold=True, fg=typer.colors.CYAN,
    )
    for source, _ in plan.convert:
        typer.echo(f"  {source.relative_to(directory)}")
    _show_conflicts(plan)
    if plan.skipped:
        typer.echo(f"  {len(plan.skipped)} file(s) already {fmt}, left alone")
    if fmt == "jpg":
        typer.secho("  note: transparency is lost when converting to jpg.", dim=True)


@app.command("img-convert")
def img_convert(
    directory: Annotated[
        Path,
        typer.Argument(file_okay=False, readable=True, help="The folder of images to convert."),
    ],
    to: Annotated[
        str, typer.Option("--to", "-t", help="Target format: jpg, webp, png or heic.")
    ],
    quality: Annotated[
        int,
        typer.Option("--quality", "-q", min=1, max=100, help="Quality for jpg/webp output."),
    ] = img_convert_.DEFAULT_QUALITY,
    recursive: Annotated[
        bool, typer.Option("--recursive", "-r", help="Include images in subfolders too.")
    ] = False,
    force: Annotated[
        bool, typer.Option("--force", "-f", help="Skip the confirmation prompt.")
    ] = False,
) -> None:
    """Convert every image in a folder to one format, replacing the originals."""
    _run(lambda: _require_dir(directory))
    fmt = _run(lambda: img_convert_.convert_format(to))
    plan = img_convert_.build_plan(directory, fmt, recursive=recursive)
    if not plan.convert:
        _show_conflicts(plan)
        already = f"; {len(plan.skipped)} already {fmt}" if plan.skipped else ""
        typer.echo(f"nothing to convert in {directory}{already}.")
        return
    _show_plan(plan, directory, fmt)
    if not force:
        typer.confirm("Replace them?", default=False, abort=True)
    failed = 0
    for source, target in plan.convert:
        try:
            img_convert_.convert_image(source, target, quality)
        except ToolboxError as exc:
            typer.secho(f"error: {source.name}: {exc}", fg=typer.colors.RED, err=True)
            failed += 1
            continue
        _ok(f"{source.name} -> {target.name}")
    if failed:
        typer.secho(f"{failed} file(s) failed and were left as they were.", fg=typer.colors.RED)
        raise typer.Exit(code=1)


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
    _ok(f"trimmed -> {output}")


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
    _ok(f"animated -> {output}")


@app.command()
def lofi(
    input_path: Annotated[
        Path,
        typer.Argument(
            exists=True, readable=True, help="The audio file - or folder of them - to ruin."
        ),
    ],
    intensity: Annotated[
        int,
        typer.Option(
            "--intensity", "-i", min=1, max=10,
            help="How degraded, from 1 (mild) to 10 (barely audio).",
        ),
    ] = 7,
    pitch: Annotated[
        float,
        typer.Option(
            "--pitch", "-p",
            min=-lofi_.MAX_SEMITONES, max=lofi_.MAX_SEMITONES,
            help="Shift the pitch by this many semitones, up (+) or down (-), same length.",
        ),
    ] = 0,
    recursive: Annotated[
        bool,
        typer.Option("--recursive", "-r", help="For a folder, include audio in subfolders too."),
    ] = False,
    out: OutPath = None,
    force: Force = False,
) -> None:
    """Make audio sound awful on purpose (mono, bit-crushed, muffled mp3).

    --pitch shifts a voice up or down without changing how long it runs: 12 is an
    octave up (chipmunk), -12 an octave down (demon), 0 leaves it alone.

    Given a folder, every audio file in it is degraded into lofi.<name>.mp3; the
    lofi.* files from an earlier run are left alone."""
    input_files = _run(lambda: lofi_.collect_inputs(input_path, recursive))
    _check_batch_out(input_files, out)
    failed = 0
    for input_file in input_files:
        try:
            output = lofi_.lofi(
                input_file, out=out, intensity=intensity, pitch=pitch, force=force
            )
        except ToolboxError as exc:
            where = f"{input_file.name}: " if len(input_files) > 1 else ""
            typer.secho(f"error: {where}{exc}", fg=typer.colors.RED, err=True)
            failed += 1
            continue
        _ok(f"ruined -> {output}")
    if failed:
        raise typer.Exit(code=1)
