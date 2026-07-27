import shutil
import subprocess
from pathlib import Path

import pytest

from peter_cli.errors import ToolboxError
from peter_cli.lofi import collect_inputs, degradation, find_audio, lofi, resolve_output


def test_degradation_mild_vs_max():
    assert degradation(1) == (16000, 8, 48)
    assert degradation(10) == (8000, 3, 8)


def test_degradation_rejects_out_of_range():
    for intensity in (0, 11):
        with pytest.raises(ToolboxError):
            degradation(intensity)


def test_resolve_output_default_next_to_input():
    assert resolve_output(Path("a/song.wav"), None) == Path("a/lofi.song.mp3")


def test_resolve_output_into_directory(tmp_path):
    assert resolve_output(Path("song.wav"), tmp_path) == tmp_path / "lofi.song.mp3"


def test_resolve_output_rejects_same_file(tmp_path):
    src = tmp_path / "lofi.song.mp3"
    src.touch()
    with pytest.raises(ToolboxError):
        resolve_output(src, src)


def _touch(directory: Path, *names: str) -> None:
    for name in names:
        path = directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.touch()


def test_find_audio_takes_audio_only(tmp_path):
    _touch(tmp_path, "a.wav", "b.MP3", "c.flac", "clip.mp4", "notes.txt")
    assert find_audio(tmp_path) == [tmp_path / "a.wav", tmp_path / "b.MP3", tmp_path / "c.flac"]


def test_find_audio_skips_its_own_output(tmp_path):
    _touch(tmp_path, "song.wav", "lofi.song.mp3", "LOFI.OLD.MP3")
    assert find_audio(tmp_path) == [tmp_path / "song.wav"]


def test_find_audio_recursive(tmp_path):
    _touch(tmp_path, "a.wav", "deep/b.wav")
    assert find_audio(tmp_path) == [tmp_path / "a.wav"]
    assert find_audio(tmp_path, recursive=True) == [tmp_path / "a.wav", tmp_path / "deep" / "b.wav"]


def test_collect_inputs_file_is_itself(tmp_path):
    song = tmp_path / "song.opus"
    song.touch()
    assert collect_inputs(song) == [song]


def test_collect_inputs_rejects_empty_directory(tmp_path):
    _touch(tmp_path, "notes.txt", "deep/b.wav")
    with pytest.raises(ToolboxError, match="--recursive"):
        collect_inputs(tmp_path)


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_lofi_wav(tmp_path):
    wav = tmp_path / "tone.wav"
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", "sine=frequency=440:duration=0.3", "-y", str(wav)],
        check=True,
        capture_output=True,
    )
    out = lofi(wav, intensity=10)
    assert out == tmp_path / "lofi.tone.mp3"
    assert out.stat().st_size > 0
    # a second run without --force must refuse to overwrite
    with pytest.raises(ToolboxError):
        lofi(wav)
