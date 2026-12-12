# frozen_string_literal: true

require_relative "test_helper"

class TestConverter < Minitest::Test
  def probe_result(format:, codec:)
    streams = codec.nil? ? [] : [{ "codec_type" => "video", "codec_name" => codec }]
    { "format" => { "format_name" => format }, "streams" => streams }
  end

  def test_avi_with_mpeg4_family_video_is_moshable
    %w[mpeg4 msmpeg4v3].each do |codec|
      assert PppsllcMosh::Converter.moshable_info?(probe_result(format: "avi", codec: codec))
    end
  end

  def test_wrong_codec_or_container_is_not_moshable
    refute PppsllcMosh::Converter.moshable_info?(probe_result(format: "avi", codec: "h264"))
    refute PppsllcMosh::Converter.moshable_info?(
      probe_result(format: "mov,mp4,m4a,3gp,3g2,mj2", codec: "mpeg4")
    )
    refute PppsllcMosh::Converter.moshable_info?(probe_result(format: "avi", codec: nil))
    refute PppsllcMosh::Converter.moshable_info?({})
  end

  def test_conversion_args_default_to_minimal_compression
    args = PppsllcMosh::Converter.conversion_args("in.mp4", "out.avi").map(&:to_s)
    %w[libxvid XVID yuv420p libmp3lame].each { |arg| assert_includes args, arg }
    assert_equal "1", args[args.index("-q:v") + 1]
    assert_equal "300", args[args.index("-g") + 1]
    assert_equal "0", args[args.index("-bf") + 1]
    refute_includes args, "-b:v"
    assert_equal "out.avi", args.last
  end

  def test_bitrate_replaces_the_quantizer
    args = PppsllcMosh::Converter.conversion_args("in.mp4", "out.avi", bitrate: "8M").map(&:to_s)
    assert_equal "8M", args[args.index("-b:v") + 1]
    refute_includes args, "-q:v"
  end

  def test_quality_and_gop_overrides
    args = PppsllcMosh::Converter.conversion_args("in.mp4", "out.avi", quality: 5, gop: 42).map(&:to_s)
    assert_equal "5", args[args.index("-q:v") + 1]
    assert_equal "42", args[args.index("-g") + 1]
  end
end
