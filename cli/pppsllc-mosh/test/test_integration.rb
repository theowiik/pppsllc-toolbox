# frozen_string_literal: true

require "open3"
require "tmpdir"

require_relative "test_helper"

# End-to-end through real ffmpeg + AviGlitch: build a clip with a hard cut,
# mosh it, and check the output is a valid AVI with one intra frame left.
class TestIntegration < Minitest::Test
  def setup
    skip "ffmpeg not on PATH" unless system("ffmpeg", "-version", out: File::NULL, err: File::NULL)
    @dir = Pathname.new(Dir.mktmpdir)
    @clip = @dir / "clip.mp4"
    # Two synthetic scenes with a hard cut: the cut forces the I-frame we blank.
    system(
      "ffmpeg", "-v", "error",
      "-f", "lavfi", "-i", "testsrc2=duration=1:size=160x120:rate=15",
      "-f", "lavfi", "-i", "smptebars=duration=1:size=160x120:rate=15",
      "-filter_complex", "[0:v][1:v]concat=n=2:v=1[v]", "-map", "[v]",
      @clip.to_s,
      exception: true
    )
  end

  def teardown
    @dir&.rmtree
  end

  def pict_types(path)
    out, _err, status = Open3.capture3(
      "ffprobe", "-v", "error", "-select_streams", "v",
      "-show_entries", "frame=pict_type", "-of", "csv=p=0", path.to_s
    )
    assert status.success?, "output did not survive ffprobe decoding"
    out.split("\n").map(&:strip).reject(&:empty?)
  end

  def run_cli(argv)
    status = nil
    stdout, _stderr = capture_io { status = PppsllcMosh::CLI.run(argv) }
    [status, stdout]
  end

  def test_end_to_end_mosh_of_an_mp4
    status, stdout = run_cli([@clip.to_s])
    assert_equal 0, status
    assert_match(/blanked [1-9]\d* of \d+ keyframes/, stdout,
                 "the scene cut should have produced a keyframe to blank")

    moshed = @dir / "clip.moshed.avi"
    assert_predicate moshed, :file?
    refute_predicate @dir / "clip.xvid.avi", :exist?, "intermediate AVI should be cleaned up"

    types = pict_types(moshed)
    assert_equal 1, types.count("I"), "expected exactly the first keyframe to survive"
    assert_operator types.count("P"), :>=, 20
  end

  def test_avi_xvid_input_skips_conversion
    xvid = @dir / "native.avi"
    system("ffmpeg", "-v", "error", "-i", @clip.to_s, "-c:v", "mpeg4", "-vtag", "XVID",
           "-q:v", "5", xvid.to_s, exception: true)
    refute PppsllcMosh::Converter.moshable?(@clip)
    assert PppsllcMosh::Converter.moshable?(xvid)

    status, stdout = run_cli([xvid.to_s])
    assert_equal 0, status
    assert_includes stdout, "skipping conversion"
    assert_equal 1, pict_types(@dir / "native.moshed.avi").count("I")
  end

  def test_keep_avi_and_out_dir
    outdir = @dir / "results"
    outdir.mkpath

    status, = run_cli([@clip.to_s, "--out", outdir.to_s, "--keep-avi"])
    assert_equal 0, status
    assert_predicate outdir / "clip.moshed.avi", :file?
    assert_predicate outdir / "clip.xvid.avi", :file?
    assert PppsllcMosh::Converter.moshable?(outdir / "clip.xvid.avi")
    assert_operator pict_types(outdir / "clip.xvid.avi").count("I"), :>=, 2,
                    "conversion should keyframe the scene cut (libxvid scene detection)"
  end
end
