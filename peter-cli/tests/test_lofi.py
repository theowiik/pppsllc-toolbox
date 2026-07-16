import shutil
import subprocess
from pathlib import Path

import pytest

from peter_cli.errors import ToolboxError
from peter_cli.lofi import degradation, lofi, resolve_output


def test_degradation_mild_vs_max():
    assert degradation(1) == (16000, 8, 48)
    assert degradation(10) == (8000, 3, 8)


def test_degradation_rejects_out_of_range():
    for intensity in (0, 11):
        with pytest.raises(ToolboxError):
            degradation(intensity)


def test_resolve_output_default_next_to_input():
    assert resolve_output(Path("a/song.wav"), None) == Path("a/song.lofi.mp3")


def test_resolve_output_into_directory(tmp_path):
    assert resolve_output(Path("song.wav"), tmp_path) == tmp_path / "song.lofi.mp3"


def test_resolve_output_rejects_same_file(tmp_path):
    src = tmp_path / "song.lofi.mp3"
    src.touch()
    with pytest.raises(ToolboxError):
        resolve_output(src, src)


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_lofi_wav(tmp_path):
    wav = tmp_path / "tone.wav"
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", "sine=frequency=440:duration=0.3", "-y", str(wav)],
        check=True,
        capture_output=True,
    )
    out = lofi(wav, intensity=10)
    assert out == tmp_path / "tone.lofi.mp3"
    assert out.stat().st_size > 0
    # a second run without --force must refuse to overwrite
    with pytest.raises(ToolboxError):
        lofi(wav)
