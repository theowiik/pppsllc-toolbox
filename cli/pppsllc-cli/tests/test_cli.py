import shutil
import subprocess
from importlib.metadata import version as pkg_version

import pytest
from typer.testing import CliRunner

from pppsllc_cli.cli import app

runner = CliRunner()


def test_help_lists_commands():
    result = runner.invoke(app, ["--help"])
    assert result.exit_code == 0
    for command in ("yt", "convert", "compress", "img", "img-convert", "trim", "gif", "lofi"):
        assert command in result.output


def test_yt_help_lists_subcommands():
    result = runner.invoke(app, ["yt", "--help"])
    assert result.exit_code == 0
    assert "mp3" in result.output
    assert "mp4" in result.output


def test_version():
    result = runner.invoke(app, ["--version"])
    assert result.exit_code == 0
    assert pkg_version("pppsllc_cli") in result.output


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


def test_img_rejects_unknown_preset(tmp_path):
    image = tmp_path / "photo.png"
    image.touch()
    result = runner.invoke(app, ["img", str(image), "--preset", "humongous"])
    assert result.exit_code == 1
    assert "preset" in result.output


def test_img_rejects_directory_without_images(tmp_path):
    (tmp_path / "notes.txt").touch()
    result = runner.invoke(app, ["img", str(tmp_path)])
    assert result.exit_code == 1
    assert "No images" in result.output


@pytest.mark.skipif(shutil.which("ffprobe") is None, reason="ffmpeg not installed")
def test_img_estimate_writes_nothing(tmp_path):
    image = tmp_path / "photo.png"
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", "testsrc=size=1600x1200", "-frames:v", "1",
         "-y", str(image)],
        check=True,
        capture_output=True,
    )
    result = runner.invoke(app, ["img", str(image), "--estimate"])
    assert result.exit_code == 0
    assert "1600x1200" in result.output
    for preset in ("pristine", "medium", "tiny"):
        assert preset in result.output
    assert list(tmp_path.iterdir()) == [image]


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_img_compresses_a_directory_into_a_subfolder(tmp_path):
    for name in ("a.png", "b.png"):
        subprocess.run(
            ["ffmpeg", "-f", "lavfi", "-i", "testsrc=size=320x240", "-frames:v", "1",
             "-y", str(tmp_path / name)],
            check=True,
            capture_output=True,
        )
    result = runner.invoke(app, ["img", str(tmp_path), "--subfolder", "compressed"])
    assert result.exit_code == 0
    assert sorted(path.name for path in (tmp_path / "compressed").iterdir()) == [
        "a.compressed.jpg", "b.compressed.jpg",
    ]


def test_img_convert_warns_and_aborts_on_no(tmp_path):
    (tmp_path / "a.png").touch()
    (tmp_path / "b.jpg").touch()
    result = runner.invoke(app, ["img-convert", str(tmp_path), "--to", "webp"], input="n\n")
    assert result.exit_code == 1
    assert "originals are deleted" in result.output
    assert "a.png" in result.output and "b.jpg" in result.output
    assert sorted(p.name for p in tmp_path.iterdir()) == ["a.png", "b.jpg"]


def test_img_convert_lists_only_what_it_would_change(tmp_path):
    (tmp_path / "a.png").touch()
    (tmp_path / "keep.webp").touch()
    result = runner.invoke(app, ["img-convert", str(tmp_path), "--to", "webp"], input="n\n")
    assert "a.png" in result.output
    assert "1 file(s) already webp, left alone" in result.output


def test_img_convert_nothing_to_do(tmp_path):
    (tmp_path / "a.webp").touch()
    result = runner.invoke(app, ["img-convert", str(tmp_path), "--to", "webp"])
    assert result.exit_code == 0
    assert "nothing to convert" in result.output


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_img_convert_replaces_after_confirmation(tmp_path):
    for name in ("a.png", "b.bmp"):
        subprocess.run(
            ["ffmpeg", "-f", "lavfi", "-i", "testsrc=size=320x240", "-frames:v", "1",
             "-y", str(tmp_path / name)],
            check=True,
            capture_output=True,
        )
    result = runner.invoke(app, ["img-convert", str(tmp_path), "--to", "webp"], input="y\n")
    assert result.exit_code == 0
    assert sorted(p.name for p in tmp_path.iterdir()) == ["a.webp", "b.webp"]


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_img_convert_force_skips_the_prompt(tmp_path):
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", "testsrc=size=320x240", "-frames:v", "1",
         "-y", str(tmp_path / "a.png")],
        check=True,
        capture_output=True,
    )
    result = runner.invoke(app, ["img-convert", str(tmp_path), "--to", "jpg", "--force"])
    assert result.exit_code == 0
    assert "Replace them?" not in result.output
    assert [p.name for p in tmp_path.iterdir()] == ["a.jpg"]


def _make_wav(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", "sine=frequency=440:duration=0.2", "-y", str(path)],
        check=True,
        capture_output=True,
    )
    return path


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_convert_many_inputs(tmp_path):
    inputs = [_make_wav(tmp_path / name) for name in ("a.wav", "b.wav")]
    result = runner.invoke(app, ["convert", *map(str, inputs), "--to", "mp3"])
    assert result.exit_code == 0
    for wav in inputs:
        assert wav.with_suffix(".mp3").stat().st_size > 0


def test_lofi_directory_without_audio(tmp_path):
    (tmp_path / "notes.txt").touch()
    result = runner.invoke(app, ["lofi", str(tmp_path)])
    assert result.exit_code == 1
    assert "No audio files" in result.output


def test_lofi_directory_rejects_file_out(tmp_path):
    for name in ("a.wav", "b.wav"):
        (tmp_path / name).touch()
    result = runner.invoke(app, ["lofi", str(tmp_path), "--out", str(tmp_path / "one.mp3")])
    assert result.exit_code == 2
    assert "directory" in result.output


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_lofi_whole_directory(tmp_path):
    _make_wav(tmp_path / "a.wav")
    _make_wav(tmp_path / "b.wav")
    _make_wav(tmp_path / "deep" / "c.wav")
    (tmp_path / "notes.txt").touch()
    result = runner.invoke(app, ["lofi", str(tmp_path)])
    assert result.exit_code == 0
    assert (tmp_path / "lofi.a.mp3").stat().st_size > 0
    assert (tmp_path / "lofi.b.mp3").stat().st_size > 0
    assert not (tmp_path / "deep" / "lofi.c.mp3").exists()  # needs --recursive
    # a second pass must not degrade its own output into lofi.lofi.a.mp3
    again = runner.invoke(app, ["lofi", str(tmp_path), "--force"])
    assert again.exit_code == 0
    assert not (tmp_path / "lofi.lofi.a.mp3").exists()


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_lofi_directory_recursive_into_out_dir(tmp_path):
    source = tmp_path / "src"
    _make_wav(source / "a.wav")
    _make_wav(source / "deep" / "b.wav")
    out = tmp_path / "out"
    out.mkdir()
    result = runner.invoke(app, ["lofi", str(source), "--recursive", "--out", str(out)])
    assert result.exit_code == 0
    assert sorted(p.name for p in out.iterdir()) == ["lofi.a.mp3", "lofi.b.mp3"]


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_lofi_directory_keeps_going_after_a_bad_file(tmp_path):
    _make_wav(tmp_path / "a.wav")
    (tmp_path / "broken.wav").write_text("not audio")
    result = runner.invoke(app, ["lofi", str(tmp_path)])
    assert result.exit_code == 1
    assert "broken.wav" in result.output
    assert (tmp_path / "lofi.a.mp3").stat().st_size > 0
