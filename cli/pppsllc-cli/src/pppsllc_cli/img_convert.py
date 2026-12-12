"""Convert every image in a folder to one format, replacing the originals."""

import os
import tempfile
from pathlib import Path
from typing import NamedTuple

from pppsllc_cli import heif
from pppsllc_cli.errors import ToolboxError
from pppsllc_cli.ffmpeg import run_ffmpeg
from pppsllc_cli.img import encode_args, normalize_format

# What we pick up off disk. Animated formats (gif) stay out on purpose: this command
# deletes the original, and flattening an animation to one frame would lose it for good.
IMAGE_SUFFIXES = frozenset({"jpg", "png", "webp", "bmp", "tif", "tiff", "heic"})
FORMATS = ("jpg", "webp", "png", "heic")
DEFAULT_QUALITY = 100  # a format switch shouldn't also degrade the image, so default lossless


# File names lie - iPhone shares hand out .HEIC files that hold a plain jpeg - so the
# decoder is picked by what the first bytes say rather than by the extension.
_MAGIC: tuple[tuple[bytes, str], ...] = (
    (b"\xff\xd8\xff", "jpg"),
    (b"\x89PNG\r\n\x1a\n", "png"),
    (b"BM", "bmp"),
    (b"II*\x00", "tif"),
    (b"MM\x00*", "tif"),
)
# ISO base media brands that mean "a still image libheif can open".
_HEIC_BRANDS = frozenset({b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"mif1", b"msf1"})


def sniff_format(path: Path) -> str | None:
    """The format a file really is, read from its first bytes; None if that says nothing."""
    try:
        with path.open("rb") as handle:
            head = handle.read(16)
    except OSError:
        return None
    for magic, fmt in _MAGIC:
        if head.startswith(magic):
            return fmt
    if head[4:8] == b"ftyp" and head[8:12] in _HEIC_BRANDS:
        return "heic"
    if head[:4] == b"RIFF" and head[8:12] == b"WEBP":
        return "webp"
    return None


class Plan(NamedTuple):
    """What a run would do: the (source, target) pairs, plus what it leaves alone."""

    convert: list[tuple[Path, Path]]
    skipped: list[Path]
    conflicts: list[tuple[Path, Path]]


def convert_format(to: str) -> str:
    """Validate the requested target format."""
    fmt = normalize_format(to)
    if fmt not in FORMATS:
        raise ToolboxError(f"Unsupported image format {to!r}; use {', '.join(FORMATS)}.")
    return fmt


def find_images(directory: Path, recursive: bool = False) -> list[Path]:
    """Every image file in DIRECTORY, sorted."""
    entries = directory.rglob("*") if recursive else directory.glob("*")
    return sorted(
        path for path in entries
        if path.is_file() and normalize_format(path.suffix) in IMAGE_SUFFIXES
    )


def build_plan(directory: Path, fmt: str, recursive: bool = False) -> Plan:
    """Work out what converting DIRECTORY to FMT would touch, without touching anything.

    Images already in FMT are left alone, and so is anything whose output would land on a
    file that already exists (or on the same name as another image being converted)."""
    convert: list[tuple[Path, Path]] = []
    skipped: list[Path] = []
    conflicts: list[tuple[Path, Path]] = []
    claimed: set[Path] = set()
    for source in find_images(directory, recursive):
        if normalize_format(source.suffix) == fmt:
            skipped.append(source)
        else:
            target = source.with_suffix(f".{fmt}")
            if target.exists() or target in claimed:
                conflicts.append((source, target))
            else:
                claimed.add(target)
                convert.append((source, target))
    return Plan(convert, skipped, conflicts)


def _encode(source: Path, output: Path, fmt: str, quality: int) -> None:
    """ffmpeg's half of the job - everything heic isn't involved in."""
    run_ffmpeg(
        ["-i", str(source), *encode_args(fmt, quality), "-frames:v", "1", "-y", str(output)],
        stats=False,
    )


def _from_heic(source: Path, work: Path, name: str, fmt: str, quality: int) -> Path:
    """Read a heic. libheif writes jpg and png, so other formats meet it at a png."""
    if fmt in heif.BRIDGE_FORMATS:
        return heif.decode(source, work / name, quality)
    output = work / name
    _encode(heif.decode(source, work / "bridge.png", quality), output, fmt, quality)
    return output


def _to_heic(source: Path, fmt: str, work: Path, output: Path, quality: int) -> None:
    """Write a heic. libheif reads jpg and png, so other formats become a png first."""
    if fmt not in heif.BRIDGE_FORMATS:
        bridge = work / "bridge.png"
        _encode(source, bridge, "png", quality)
        source = bridge
    heif.encode(source, output, quality)


def convert_image(source: Path, target: Path, quality: int = DEFAULT_QUALITY) -> None:
    """Re-encode SOURCE as TARGET and delete SOURCE.

    The new image is built in a scratch directory next to the target and moved into place,
    so a failed encode can never leave a half-written file where the original used to be.
    Keeping the scratch next door also means the move is atomic, and that the extra files
    heif-convert writes for a multi-image heic get cleaned up instead of piling up in the
    folder being converted."""
    source_fmt = sniff_format(source) or normalize_format(source.suffix)
    target_fmt = normalize_format(target.suffix)
    if source_fmt == target_fmt:
        # Right pixels under a wrong name, e.g. a .HEIC holding a jpeg: renaming is both
        # the honest fix and lossless, where re-encoding would throw away quality.
        os.replace(source, target)
        return
    with tempfile.TemporaryDirectory(dir=str(target.parent)) as scratch:
        work = Path(scratch)
        staged = work / target.name
        if source_fmt == "heic":
            staged = _from_heic(source, work, target.name, target_fmt, quality)
        elif target_fmt == "heic":
            _to_heic(source, source_fmt, work, staged, quality)
        else:
            _encode(source, staged, target_fmt, quality)
        os.replace(staged, target)
    source.unlink()
