import shutil
import subprocess

import pytest

from pppsllc_cli.errors import ToolboxError
from pppsllc_cli.img_convert import (
    build_plan,
    convert_format,
    convert_image,
    find_images,
    sniff_format,
)

_FFMPEG = shutil.which("ffmpeg") is not None and shutil.which("ffprobe") is not None


def _can_do_heic():
    """libheif's codecs are separate plugin packages, so having the tools proves nothing."""
    if shutil.which("heif-enc") is None or _decoder_missing():
        return False
    listed = subprocess.run(
        ["heif-enc", "--list-encoders"], capture_output=True, text=True
    ).stdout
    return "x265" in listed or "kvazaar" in listed


def _decoder_missing():
    return shutil.which("heif-dec") is None and shutil.which("heif-convert") is None


_needs_heif = pytest.mark.skipif(
    not (_FFMPEG and _can_do_heic()), reason="ffmpeg or a working libheif not installed"
)


def _heic(path, size="320x240"):
    """Write a test heic by way of a png, since ffmpeg can't write one."""
    png = _image(path.with_suffix(".png"), size)
    subprocess.run(
        ["heif-enc", "-q", "90", str(png), "-o", str(path)], check=True, capture_output=True
    )
    png.unlink()
    return path


def _image(path, size="320x240"):
    """Write a test image with ffmpeg."""
    path.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", f"testsrc=size={size}", "-frames:v", "1", "-y", str(path)],
        check=True,
        capture_output=True,
    )
    return path


def _touch(directory, *names):
    for name in names:
        path = directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.touch()


def test_convert_format_normalizes():
    assert convert_format(".JPEG") == "jpg"
    assert convert_format("WebP") == "webp"


def test_convert_format_rejects_unsupported():
    with pytest.raises(ToolboxError):
        convert_format("tiff")


def test_convert_format_accepts_heic():
    assert convert_format("HEIC") == "heic"
    assert convert_format(".heif") == "heic"


def test_find_images_picks_up_heic(tmp_path):
    _touch(tmp_path, "a.heic", "b.HEIF", "c.txt")
    assert [p.name for p in find_images(tmp_path)] == ["a.heic", "b.HEIF"]


def test_sniff_format_reads_the_bytes_not_the_name(tmp_path):
    samples = {
        "a.heic": b"\xff\xd8\xff\xe0\x00\x10JFIF",                      # jpeg wearing .heic
        "b.jpg": b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR",
        "c.png": b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00",
        "d.txt": b"RIFF\x24\x00\x00\x00WEBPVP8 ",
        "e.bin": b"BM\x36\x00\x00\x00\x00\x00\x00\x00",
    }
    for name, head in samples.items():
        (tmp_path / name).write_bytes(head)
    assert sniff_format(tmp_path / "a.heic") == "jpg"
    assert sniff_format(tmp_path / "b.jpg") == "png"
    assert sniff_format(tmp_path / "c.png") == "heic"
    assert sniff_format(tmp_path / "d.txt") == "webp"
    assert sniff_format(tmp_path / "e.bin") == "bmp"


def test_sniff_format_shrugs_at_anything_else(tmp_path):
    junk = tmp_path / "notes.txt"
    junk.write_text("hello there, not an image")
    assert sniff_format(junk) is None
    assert sniff_format(tmp_path / "gone.jpg") is None


def test_plan_leaves_heif_alone_when_target_is_heic(tmp_path):
    _touch(tmp_path, "a.heif", "b.jpg")
    plan = build_plan(tmp_path, "heic")
    assert [s.name for s, _ in plan.convert] == ["b.jpg"]
    assert [p.name for p in plan.skipped] == ["a.heif"]


def test_find_images_ignores_other_files(tmp_path):
    _touch(tmp_path, "a.jpg", "b.PNG", "c.bmp", "notes.txt", "clip.mp4", "song.mp3")
    assert [p.name for p in find_images(tmp_path)] == ["a.jpg", "b.PNG", "c.bmp"]


def test_find_images_skips_subfolders_unless_recursive(tmp_path):
    _touch(tmp_path, "a.jpg", "sub/b.jpg")
    assert [p.name for p in find_images(tmp_path)] == ["a.jpg"]
    assert [p.name for p in find_images(tmp_path, recursive=True)] == ["a.jpg", "b.jpg"]


def test_plan_skips_images_already_in_the_format(tmp_path):
    _touch(tmp_path, "a.jpg", "b.jpeg", "c.png")
    plan = build_plan(tmp_path, "jpg")
    assert [s.name for s, _ in plan.convert] == ["c.png"]
    assert sorted(p.name for p in plan.skipped) == ["a.jpg", "b.jpeg"]


def test_plan_targets_keep_the_stem(tmp_path):
    _touch(tmp_path, "holiday.png")
    (source, target), = build_plan(tmp_path, "webp").convert
    assert source.name == "holiday.png"
    assert target == tmp_path / "holiday.webp"


def test_plan_refuses_to_clobber_an_existing_file(tmp_path):
    _touch(tmp_path, "a.png", "a.webp")
    plan = build_plan(tmp_path, "webp")
    assert plan.convert == []
    assert [s.name for s, _ in plan.conflicts] == ["a.png"]
    assert [p.name for p in plan.skipped] == ["a.webp"]


def test_plan_refuses_two_sources_with_one_target(tmp_path):
    _touch(tmp_path, "a.png", "a.bmp")
    plan = build_plan(tmp_path, "webp")
    assert len(plan.convert) == 1
    assert len(plan.conflicts) == 1


def test_plan_touches_nothing(tmp_path):
    _touch(tmp_path, "a.png", "b.jpg")
    build_plan(tmp_path, "webp")
    assert sorted(p.name for p in tmp_path.iterdir()) == ["a.png", "b.jpg"]


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_convert_image_replaces_the_original(tmp_path):
    source = _image(tmp_path / "photo.png")
    target = tmp_path / "photo.webp"
    convert_image(source, target)
    assert not source.exists()
    assert target.stat().st_size > 0
    assert list(tmp_path.iterdir()) == [target]


@_needs_heif
def test_convert_image_to_heic(tmp_path):
    source = _image(tmp_path / "photo.png")
    convert_image(source, tmp_path / "photo.heic")
    assert not source.exists()
    assert (tmp_path / "photo.heic").stat().st_size > 0
    assert subprocess.run(
        ["heif-info", str(tmp_path / "photo.heic")], capture_output=True, text=True, check=True
    ).stdout.startswith("MIME type: image/heic")


@_needs_heif
def test_convert_image_from_heic(tmp_path):
    source = _heic(tmp_path / "photo.heic")
    convert_image(source, tmp_path / "photo.jpg")
    assert not source.exists()
    assert list(tmp_path.iterdir()) == [tmp_path / "photo.jpg"]


@_needs_heif
def test_convert_image_heic_to_webp_bridges_through_png(tmp_path):
    source = _heic(tmp_path / "photo.heic")
    convert_image(source, tmp_path / "photo.webp")
    assert list(tmp_path.iterdir()) == [tmp_path / "photo.webp"]  # no bridge png left behind


@_needs_heif
def test_convert_image_bmp_to_heic_bridges_through_png(tmp_path):
    source = _image(tmp_path / "photo.bmp")
    convert_image(source, tmp_path / "photo.heic")
    assert list(tmp_path.iterdir()) == [tmp_path / "photo.heic"]


@_needs_heif
def test_convert_image_round_trips_through_heic(tmp_path):
    _image(tmp_path / "photo.png", size="200x120")
    convert_image(tmp_path / "photo.png", tmp_path / "photo.heic")
    convert_image(tmp_path / "photo.heic", tmp_path / "photo.png")
    assert subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
         "stream=width,height", "-of", "csv=p=0", str(tmp_path / "photo.png")],
        capture_output=True, text=True, check=True,
    ).stdout.strip() == "200,120"


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_convert_image_handles_a_jpeg_that_claims_to_be_heic(tmp_path):
    """What iPhone shares actually hand out: .HEIC on the outside, jpeg on the inside."""
    liar = _image(tmp_path / "IMG_8302.jpg").rename(tmp_path / "IMG_8302.HEIC")
    convert_image(liar, tmp_path / "IMG_8302.png")
    assert list(tmp_path.iterdir()) == [tmp_path / "IMG_8302.png"]
    assert sniff_format(tmp_path / "IMG_8302.png") == "png"


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_convert_image_renames_rather_than_re_encodes_a_mislabelled_file(tmp_path):
    liar = _image(tmp_path / "IMG_8302.jpg")
    original = liar.read_bytes()
    liar = liar.rename(tmp_path / "IMG_8302.HEIC")
    convert_image(liar, tmp_path / "IMG_8302.jpg")
    assert (tmp_path / "IMG_8302.jpg").read_bytes() == original  # byte for byte, no re-encode


@_needs_heif
def test_convert_image_keeps_the_original_when_heic_is_not_a_heic(tmp_path):
    source = tmp_path / "broken.heic"
    source.write_text("not a heic")
    with pytest.raises(ToolboxError):
        convert_image(source, tmp_path / "broken.jpg")
    assert list(tmp_path.iterdir()) == [source]


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_convert_image_keeps_the_original_when_ffmpeg_fails(tmp_path):
    source = tmp_path / "broken.png"
    source.write_text("not an image")
    with pytest.raises(ToolboxError):
        convert_image(source, tmp_path / "broken.jpg")
    assert source.exists()
    assert list(tmp_path.iterdir()) == [source]  # no half-written leftovers
