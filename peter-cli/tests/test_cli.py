import shutil
import subprocess
from importlib.metadata import version as pkg_version

import pytest
from typer.testing import CliRunner

from peter_cli.cli import app

runner = CliRunner()


def test_help_lists_commands():
    result = runner.invoke(app, ["--help"])
    assert result.exit_code == 0
    for command in ("yt", "convert", "compress", "trim", "gif", "lofi"):
        assert command in result.output


def test_yt_help_lists_subcommands():
    result = runner.invoke(app, ["yt", "--help"])
    assert result.exit_code == 0
    assert "mp3" in result.output
    assert "mp4" in result.output


def test_version():
    result = runner.invoke(app, ["--version"])
    assert result.exit_code == 0
    assert pkg_version("peter_cli") in result.output


def test_convert_rejects_missing_input(tmp_path):
    result = runner.invoke(app, ["convert", str(tmp_path / "nope.wav"), "--to", "mp3"])
    assert result.exit_code == 2


def test_convert_many_inputs_reject_file_out(tmp_path):
    inputs = [tmp_path / "a.wav", tmp_path / "b.wav"]
    for path in inputs:
        path.touch()
    result = runner.invoke(
        app,
        ["convert", *map(str, inputs), "--to", "mp3", "--out", str(tmp_path / "one.mp3")],
    )
    assert result.exit_code == 2
    assert "directory" in result.output


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_convert_many_inputs(tmp_path):
    inputs = []
    for name in ("a.wav", "b.wav"):
        wav = tmp_path / name
        subprocess.run(
            ["ffmpeg", "-f", "lavfi", "-i", "sine=frequency=440:duration=0.2", "-y", str(wav)],
            check=True,
            capture_output=True,
        )
        inputs.append(wav)
    result = runner.invoke(app, ["convert", *map(str, inputs), "--to", "mp3"])
    assert result.exit_code == 0
    for wav in inputs:
        assert wav.with_suffix(".mp3").stat().st_size > 0
