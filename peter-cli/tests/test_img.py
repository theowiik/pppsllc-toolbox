import shutil
import subprocess

import pytest

from peter_cli.errors import ToolboxError
from peter_cli.ffmpeg import ImageInfo
from peter_cli.img import (
    PRESETS,
    compress,
    encode_args,
    estimates,
    get_preset,
    has_alpha,
    human_size,
    jpeg_qscale,
    output_format,
    scale_args,
    scaled_size,
    size_delta,
)

_FFMPEG = shutil.which("ffmpeg") is not None and shutil.which("ffprobe") is not None


def _image(path, size="640x480"):
    """Write a test image with ffmpeg."""
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", f"testsrc=size={size}", "-frames:v", "1", "-y", str(path)],
        check=True,
        capture_output=True,
    )
    return path


def test_presets_go_from_biggest_to_smallest():
    qualities = [preset.quality for preset in PRESETS.values()]
    bpps = [preset.bpp for preset in PRESETS.values()]
    assert qualities == sorted(qualities, reverse=True)
    assert bpps == sorted(bpps, reverse=True)


def test_get_preset_rejects_unknown():
    with pytest.raises(ToolboxError):
        get_preset("humongous")


def test_scaled_size_caps_the_long_edge():
    assert scaled_size(4000, 3000, 2048) == (2048, 1536)
    assert scaled_size(3000, 4000, 2048) == (1536, 2048)


def test_scaled_size_never_upscales():
    assert scaled_size(800, 600, 2048) == (800, 600)
    assert scaled_size(800, 600, None) == (800, 600)
    assert scaled_size(800, 600, 0) == (800, 600)


def test_estimates_shrink_with_the_preset():
    sizes = [row.size for row in estimates(ImageInfo(4000, 3000, "yuv420p"), "jpg")]
    assert sizes == sorted(sizes, reverse=True)


def test_estimates_are_smaller_for_webp():
    info = ImageInfo(4000, 3000, "rgba")
    for jpg, webp in zip(estimates(info, "jpg"), estimates(info, "webp"), strict=True):
        assert webp.size < jpg.size


def test_output_format_defaults_to_jpg_and_keeps_alpha():
    assert output_format(None, "yuv420p") == "jpg"
    assert output_format(None, "rgba") == "webp"
    assert output_format(".JPEG", "rgba") == "jpg"


def test_output_format_rejects_other_formats():
    with pytest.raises(ToolboxError):
        output_format("gif", "yuv420p")


@pytest.mark.parametrize("pix_fmt", ["rgba", "yuva420p", "ya8", "pal8"])
def test_has_alpha(pix_fmt):
    assert has_alpha(pix_fmt)


@pytest.mark.parametrize("pix_fmt", ["yuv420p", "rgb24", "gray", "gbrp"])
def test_has_no_alpha(pix_fmt):
    assert not has_alpha(pix_fmt)


def test_jpeg_qscale_spans_ffmpegs_range():
    assert jpeg_qscale(100) == 2
    assert jpeg_qscale(0) == 31
    assert jpeg_qscale(96) < jpeg_qscale(50)


def test_encode_args_pick_the_encoder():
    assert "libwebp" in encode_args("webp", 80)
    assert "mjpeg" in encode_args("jpg", 80)


def test_scale_args_only_when_capped():
    assert scale_args(None) == []
    assert scale_args(0) == []
    assert "1280" in scale_args(1280)[1]


def test_human_size():
    assert human_size(512) == "512 B"
    assert human_size(1_400_000) == "1.4 MB"


def test_size_delta_both_ways():
    assert "94% smaller" in size_delta(1_000_000, 60_000)
    assert "10% bigger" in size_delta(100_000, 110_000)


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_compress_shrinks_and_scales(tmp_path):
    src = _image(tmp_path / "photo.png", size="1600x1200")
    out = compress(src, preset="small")
    assert out == tmp_path / "photo.compressed.jpg"
    assert 0 < out.stat().st_size < src.stat().st_size
    assert subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0",
         "-show_entries", "stream=width", "-of", "csv=p=0", str(out)],
        capture_output=True, text=True, check=True,
    ).stdout.strip() == "1280"


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_compress_to_webp_keeps_full_size(tmp_path):
    src = _image(tmp_path / "photo.png", size="800x600")
    out = compress(src, preset="pristine", to="webp")
    assert out == tmp_path / "photo.compressed.webp"
    assert out.stat().st_size > 0


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_compress_refuses_to_overwrite(tmp_path):
    src = _image(tmp_path / "photo.png")
    (tmp_path / "photo.compressed.jpg").touch()
    with pytest.raises(ToolboxError):
        compress(src)


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_compress_rejects_a_non_image(tmp_path):
    junk = tmp_path / "notes.txt"
    junk.write_text("not an image")
    with pytest.raises(ToolboxError):
        compress(junk)
