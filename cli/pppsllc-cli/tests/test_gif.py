import shutil
import subprocess

import pytest

from pppsllc_cli.errors import ToolboxError
from pppsllc_cli.gif import gif, gif_filters


def test_gif_filters_include_palette():
    filters = gif_filters(320, 10)
    assert "fps=10" in filters
    assert "scale=320:-1" in filters
    assert "palettegen" in filters
    assert "paletteuse" in filters


def test_gif_rejects_reversed_range(tmp_path):
    with pytest.raises(ToolboxError):
        gif(tmp_path / "clip.mp4", start="10", end="5")


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg not installed")
def test_gif_from_video(tmp_path):
    clip = tmp_path / "clip.mp4"
    subprocess.run(
        ["ffmpeg", "-f", "lavfi", "-i", "testsrc=duration=1:size=64x64:rate=10", "-y", str(clip)],
        check=True,
        capture_output=True,
    )
    out = gif(clip, width=64, fps=5)
    assert out == tmp_path / "clip.gif"
    assert out.stat().st_size > 0
    # a second run without --force must refuse to overwrite
    with pytest.raises(ToolboxError):
        gif(clip, width=64, fps=5)
