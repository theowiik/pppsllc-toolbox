from pppsllc_cli import yt


def test_mp3_opts(tmp_path):
    opts = yt.mp3_opts(tmp_path)
    assert opts["outtmpl"].startswith(str(tmp_path))
    assert opts["postprocessors"][0]["preferredcodec"] == "mp3"


def test_mp4_opts_caps_height(tmp_path):
    opts = yt.mp4_opts(tmp_path, 720)
    assert "height<=720" in opts["format"]
    assert opts["merge_output_format"] == "mp4"
    assert opts["outtmpl"].startswith(str(tmp_path))
