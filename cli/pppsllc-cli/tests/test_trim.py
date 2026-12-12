import shutil
import subprocess

import pytest

from pppsllc_cli.errors import ToolboxError
from pppsllc_cli.trim import parse_time, seek_args, trim

_FFMPEG = shutil.which("ffmpeg") is not None and shutil.which("ffprobe") is not None


def test_parse_time_formats():
    assert parse_time("90") == 90.0
    assert parse_time("1:30") == 90.0
    assert parse_time("01:02:03.5") == 3723.5


@pytest.mark.parametrize("bad", ["", "abc", "-5", "1::30", "1:2:3:4"])
def test_parse_time_rejects_garbage(bad):
    with pytest.raises(ToolboxError):
        parse_time(bad)


def test_seek_args_start_only():
    assert seek_args("10", None) == (["-ss", "10.0"], [])


def test_seek_args_end_becomes_duration():
    assert seek_args("10", "25") == (["-ss", "10.0"], ["-t", "15.0"])


def test_seek_args_rejects_reversed_range():
    with pytest.raises(ToolboxError):
        seek_args("10", "5")


def test_trim_requires_a_bound(tmp_path):
    with pytest.raises(ToolboxError):
        trim(tmp_path / "x.mp3")


@pytest.mark.skipif(not _FFMPEG, reason="ffmpeg/ffprobe not installed")
def test_trim_audio(tmp_path):
    wav = tmp_path / "tone.wav"
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-y", str(wav)],
        check=True,
        capture_output=True,
    )
    out = trim(wav, start="0.5", end="1.5")
    assert out == tmp_path / "tone.trim.wav"
    probe = subprocess.run(
        [
            "ffprobe", "-v", "error",
            "-show_entries", "format=duration",
            "-of", "default=noprint_wrappers=1:nokey=1",
            str(out),
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    assert abs(float(probe.stdout) - 1.0) < 0.15
