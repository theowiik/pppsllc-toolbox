import shutil
import subprocess

import pytest

from pppsllc_cli.compress import bitrates, compress, parse_size
from pppsllc_cli.errors import ToolboxError

_FFMPEG = shutil.which("ffmpeg") is not None and shutil.which("ffprobe") is not None


def test_parse_size_units():
    assert parse_size("10MB") == 10_000_000
    assert parse_size("500 kb") == 500_000
    assert parse_size("1.5GB") == 1_500_000_000
    assert parse_size("8MiB") == 8 * 1024**2
    assert parse_size("1234") == 1234


@pytest.mark.parametrize("bad", ["", "abc", "-5MB", "10TB", "MB", "0"])
def test_parse_size_rejects_garbage(bad):
    with pytest.raises(ToolboxError):
        parse_size(bad)


def test_bitrates_split_the_budget():
    video, audio = bitrates(10_000_000, 60.0)
    assert audio == 128
    assert video + audio <= 10_000_000 * 8 / 60 / 1000


def test_bitrates_shrink_audio_when_tight():
    _, audio = bitrates(1_000_000, 60.0)  # ~133 kbit/s total
    assert audio == 32


def test_bitrates_reject_impossible_target():
    with pytest.raises(ToolboxError):
        bitrates(10_000, 600.0)


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_compress_hits_target_size(tmp_path):
    src = tmp_path / "clip.mp4"
    subprocess.run(
        [
            "ffmpeg", "-f", "lavfi", "-i", "testsrc=duration=2:size=320x240:rate=24",
            "-pix_fmt", "yuv420p", "-y", str(src),
        ],
        check=True,
        capture_output=True,
    )
    out = compress(src, target="150KB")
    assert out == tmp_path / "clip.compressed.mp4"
    assert 0 < out.stat().st_size <= 150_000
