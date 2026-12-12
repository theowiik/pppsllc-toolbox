import shutil
import subprocess
from pathlib import Path

import pytest

from pppsllc_cli.convert import convert, resolve_output
from pppsllc_cli.errors import ToolboxError


def test_resolve_output_swaps_extension():
    assert resolve_output(Path("a/clip.mov"), "mp4", None) == Path("a/clip.mp4")


def test_resolve_output_strips_leading_dot():
    assert resolve_output(Path("clip.mov"), ".MP4", None) == Path("clip.mp4")


def test_resolve_output_into_directory(tmp_path):
    assert resolve_output(Path("clip.mov"), "mp4", tmp_path) == tmp_path / "clip.mp4"


def test_resolve_output_explicit_file():
    assert resolve_output(Path("clip.mov"), "mp4", Path("other.mp4")) == Path("other.mp4")


def test_resolve_output_rejects_same_file(tmp_path):
    src = tmp_path / "clip.mp4"
    src.touch()
    with pytest.raises(ToolboxError):
        resolve_output(src, "mp4", None)


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_convert_wav_to_mp3(tmp_path):
    wav = tmp_path / "tone.wav"
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", "sine=frequency=440:duration=0.3", "-y", str(wav)],
        check=True,
        capture_output=True,
    )
    out = convert(wav, "mp3")
    assert out == tmp_path / "tone.mp3"
    assert out.stat().st_size > 0
    # a second run without --force must refuse to overwrite
    with pytest.raises(ToolboxError):
        convert(wav, "mp3")
