"""Compress images to a quality preset, with size estimates for picking one."""

from dataclasses import dataclass
from pathlib import Path
from typing import NamedTuple

from pppsllc_cli import paths
from pppsllc_cli.errors import ToolboxError
from pppsllc_cli.ffmpeg import ImageInfo, probe_image, run_ffmpeg


@dataclass(frozen=True)
class Preset:
    """A quality/size point: JPEG-style quality, a cap on the longest edge, and the bits
    per pixel a photo typically lands at there (which is what the estimate is built on)."""

    quality: int
    max_dim: int | None
    bpp: float
    blurb: str


# bpp values are calibrated against what ffmpeg's mjpeg encoder actually writes at each
# quality for detailed, photographic content - the worst case, so estimates stay honest.
PRESETS: dict[str, Preset] = {
    "pristine": Preset(96, None, 1.6, "basically lossless: full size, no visible change"),
    "high": Preset(88, None, 0.8, "full size, hard to tell from the original"),
    "medium": Preset(78, 2048, 0.45, "web and sharing: still sharp on any screen"),
    "small": Preset(66, 1280, 0.32, "chat and email attachments"),
    "tiny": Preset(50, 800, 0.24, "thumbnails and previews; artifacts visible"),
}
DEFAULT_PRESET = "medium"

FORMATS = ("jpg", "webp")
IMAGE_SUFFIXES = frozenset({"jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"})
# libwebp lands roughly a third under mjpeg at the same quality.
_WEBP_FACTOR = 0.7
# Pixel formats that carry alpha, so jpeg would silently drop it. pal8 may (PNG tRNS).
_ALPHA_PIX_FMTS = ("rgba", "bgra", "argb", "abgr", "yuva", "ya8", "ya16", "gbra", "pal8")


class Estimate(NamedTuple):
    """What one preset would do to an image: output pixels and a ballpark file size."""

    name: str
    preset: Preset
    width: int
    height: int
    size: int


def get_preset(name: str) -> Preset:
    preset = PRESETS.get(name.lower())
    if preset is None:
        raise ToolboxError(f"Unknown preset {name!r}; pick one of {', '.join(PRESETS)}.")
    return preset


def has_alpha(pix_fmt: str) -> bool:
    """Whether a ffprobe pixel format name carries an alpha channel."""
    return pix_fmt.startswith(_ALPHA_PIX_FMTS)


def normalize_format(name: str) -> str:
    """A format or file suffix as a bare lower-case name; jpeg is jpg and heif is heic."""
    fmt = name.lstrip(".").lower()
    return {"jpeg": "jpg", "heif": "heic"}.get(fmt, fmt)


def is_compressed_name(name: str) -> bool:
    """Whether NAME looks like an output from this command."""
    return Path(name).stem.lower().endswith(".compressed")


def find_images(directory: Path) -> list[Path]:
    """Every top-level supported image in DIRECTORY, minus this command's outputs."""
    return sorted(
        path for path in directory.glob("*")
        if path.is_file()
        and normalize_format(path.suffix) in IMAGE_SUFFIXES
        and not is_compressed_name(path.name)
    )


def collect_inputs(input_paths: list[Path]) -> list[Path]:
    """Expand folder inputs into their top-level images, keeping explicitly named files."""
    files: list[Path] = []
    seen: set[Path] = set()
    for input_path in input_paths:
        candidates = find_images(input_path) if input_path.is_dir() else [input_path]
        if input_path.is_dir() and not candidates:
            raise ToolboxError(f"No images to compress in {input_path}.")
        for path in candidates:
            resolved = path.resolve()
            if resolved not in seen:
                seen.add(resolved)
                files.append(path)
    return files


def output_format(to: str | None, pix_fmt: str) -> str:
    """The format to write: --to if given, else jpg — or webp when alpha needs keeping."""
    if to is None:
        return "webp" if has_alpha(pix_fmt) else "jpg"
    fmt = normalize_format(to)
    if fmt not in FORMATS:
        raise ToolboxError(f"Unsupported image format {to!r}; use {' or '.join(FORMATS)}.")
    return fmt


def scaled_size(width: int, height: int, max_dim: int | None) -> tuple[int, int]:
    """WIDTH x HEIGHT with the longest edge capped at MAX_DIM, keeping aspect; never up."""
    longest = max(width, height)
    if not max_dim or longest <= max_dim:
        return width, height
    ratio = max_dim / longest
    return max(1, round(width * ratio)), max(1, round(height * ratio))


def estimate_size(width: int, height: int, preset: Preset, fmt: str) -> int:
    """Ballpark output size in bytes. Photographic content; flat graphics come out smaller."""
    out_width, out_height = scaled_size(width, height, preset.max_dim)
    size = out_width * out_height * preset.bpp / 8
    return int(size * _WEBP_FACTOR if fmt == "webp" else size)


def estimates(info: ImageInfo, fmt: str) -> list[Estimate]:
    """What every preset would do to this image, biggest first."""
    return [
        Estimate(name, preset, *scaled_size(info.width, info.height, preset.max_dim),
                 estimate_size(info.width, info.height, preset, fmt))
        for name, preset in PRESETS.items()
    ]


def human_size(size: float) -> str:
    """Bytes as a short human string, e.g. '512 B', '1.4 MB'."""
    for unit in ("B", "KB", "MB"):
        if size < 1000:
            return f"{size:.0f} {unit}" if unit == "B" else f"{size:.1f} {unit}"
        size /= 1000
    return f"{size:.1f} GB"


def size_delta(before: int, after: int) -> str:
    """'8.4 MB -> 512.0 KB (94% smaller)'; re-encoding can grow a file, so say that too."""
    percent = round(abs(after - before) / before * 100) if before else 0
    direction = "bigger" if after > before else "smaller"
    return f"{human_size(before)} → {human_size(after)} ({percent}% {direction})"


def jpeg_qscale(quality: int) -> int:
    """Map 0-100 quality onto ffmpeg's mjpeg -q:v scale (2 = best, 31 = worst)."""
    return round(31 - quality / 100 * 29)


def encode_args(fmt: str, quality: int) -> list[str]:
    """Encoder settings for FMT at QUALITY (0-100); png is lossless, so quality is moot."""
    if fmt == "png":
        return ["-c:v", "png", "-update", "1"]
    if fmt == "webp":
        return ["-c:v", "libwebp", "-quality", str(quality), "-compression_level", "6"]
    # From RGB input mjpeg would pick 4:4:4 chroma, which is both bigger and less widely
    # supported; yuvj420p is what every other jpeg encoder writes. -update 1 tells the
    # image2 muxer this filename is a single file, not a sequence.
    return [
        "-c:v", "mjpeg", "-q:v", str(jpeg_qscale(quality)),
        "-pix_fmt", "yuvj420p", "-update", "1",
    ]


def scale_args(max_dim: int | None) -> list[str]:
    """Downscale so neither edge passes MAX_DIM; nothing at all when there is no cap."""
    if not max_dim:
        return []
    return [
        "-vf",
        f"scale=w='min(iw,{max_dim})':h='min(ih,{max_dim})'"
        ":force_original_aspect_ratio=decrease:flags=lanczos",
    ]


def preview(input_path: Path, to: str | None = None) -> tuple[ImageInfo, str, list[Estimate]]:
    """The image as it is now, the format it would be written as, and every preset's cost."""
    info = probe_image(input_path)
    fmt = output_format(to, info.pix_fmt)
    return info, fmt, estimates(info, fmt)


def compress(
    input_path: Path,
    preset: str = DEFAULT_PRESET,
    to: str | None = None,
    quality: int | None = None,
    max_dim: int | None = None,
    subfolder: Path | None = None,
    out: Path | None = None,
    force: bool = False,
) -> Path:
    """Compress an image, writing <name>.compressed.<jpg|webp>."""
    chosen = get_preset(preset)
    info = probe_image(input_path)
    fmt = output_format(to, info.pix_fmt)
    if subfolder is not None:
        if subfolder.is_absolute() or not subfolder.parts or ".." in subfolder.parts:
            raise ToolboxError("--subfolder must be a relative folder name.")
        if out is not None and not out.is_dir():
            raise ToolboxError("--subfolder requires --out to be an existing directory.")
        out = (input_path.parent if out is None else out) / subfolder
        # resolve_output treats a nonexistent path as a filename, so create the requested
        # directory before asking it to place the image within it.
        out.mkdir(parents=True, exist_ok=True)
    output = paths.resolve_output(input_path, f"{input_path.stem}.compressed.{fmt}", out)
    paths.ensure_writable(output, force)
    run_ffmpeg(
        [
            "-i", str(input_path),
            *scale_args(chosen.max_dim if max_dim is None else max_dim),
            *encode_args(fmt, chosen.quality if quality is None else quality),
            "-frames:v", "1", "-y", str(output),
        ],
        stats=False,
    )
    return output
