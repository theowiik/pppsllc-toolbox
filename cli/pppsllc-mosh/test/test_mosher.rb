# frozen_string_literal: true

require_relative "test_helper"

# Stand-ins for AviGlitch's Frame/Base, so the selection logic tests need
# neither the gem nor a real AVI file.
FakeFrame = Struct.new(:data, :flag, :video, :key) do
  def is_videoframe? = video
  def is_keyframe? = key
end

FakeAvi = Struct.new(:frames)

def keyframe = FakeFrame.new("KEY", 0x10, true, true)
def deltaframe = FakeFrame.new("DELTA", 0, true, false)
def audioframe = FakeFrame.new("AUDIO", 0, false, false)

class TestMosher < Minitest::Test
  def test_blanks_all_keyframes_except_the_first
    avi = FakeAvi.new([keyframe, deltaframe, keyframe, deltaframe, keyframe])
    result = PppsllcMosh::Mosher.mosh(avi)

    assert_equal "KEY", avi.frames[0].data
    assert_equal 0x10, avi.frames[0].flag
    [2, 4].each do |i|
      assert_equal "", avi.frames[i].data
      assert_equal 0, avi.frames[i].flag
    end
    assert_equal "DELTA", avi.frames[1].data
    assert_equal 2, result.zapped
    assert_equal 1, result.kept
    assert_equal 5, result.video_frames
  end

  def test_all_mode_blanks_the_first_keyframe_too
    avi = FakeAvi.new([keyframe, deltaframe, keyframe])
    result = PppsllcMosh::Mosher.mosh(avi, keep_first: false)

    assert_equal ["", "DELTA", ""], avi.frames.map(&:data)
    assert_equal 2, result.zapped
    assert_equal 0, result.kept
  end

  def test_range_limits_which_keyframes_are_blanked
    # Keyframes sit at video indices 0, 2 and 4.
    avi = FakeAvi.new([keyframe, deltaframe, keyframe, deltaframe, keyframe])
    result = PppsllcMosh::Mosher.mosh(avi, range: 1..3)

    assert_equal "KEY", avi.frames[0].data
    assert_equal "", avi.frames[2].data
    assert_equal "KEY", avi.frames[4].data
    assert_equal 1, result.zapped
    assert_equal 2, result.kept
  end

  def test_audio_frames_are_ignored_and_do_not_shift_video_indices
    # Video indices: K=0, D=1, K=2 - the audio frames must not count.
    avi = FakeAvi.new([audioframe, keyframe, audioframe, deltaframe, keyframe, audioframe])
    result = PppsllcMosh::Mosher.mosh(avi, range: 2..2)

    assert_equal "", avi.frames[4].data
    assert_equal "AUDIO", avi.frames[0].data
    assert_equal 1, result.zapped
    assert_equal 3, result.video_frames
  end

  def test_endless_and_beginless_ranges
    avi = FakeAvi.new([keyframe, keyframe, keyframe, keyframe])
    PppsllcMosh::Mosher.mosh(avi, range: 2..)
    assert_equal ["KEY", "KEY", "", ""], avi.frames.map(&:data)

    avi = FakeAvi.new([keyframe, keyframe, keyframe, keyframe])
    PppsllcMosh::Mosher.mosh(avi, range: ..2)
    assert_equal ["KEY", "", "", "KEY"], avi.frames.map(&:data)
  end

  def test_parse_range_forms
    assert_equal 120..480, PppsllcMosh::Mosher.parse_range("120..480")
    assert_equal 120..480, PppsllcMosh::Mosher.parse_range("120-480")
    assert_equal Range.new(120, nil), PppsllcMosh::Mosher.parse_range("120..")
    assert_equal Range.new(nil, 480), PppsllcMosh::Mosher.parse_range("..480")
    assert_equal 42..42, PppsllcMosh::Mosher.parse_range("42")
  end

  def test_parse_range_rejects_nonsense
    ["", "..", "abc", "1..2..3", "9..3"].each do |text|
      assert_raises(PppsllcMosh::Error, "expected #{text.inspect} to be rejected") do
        PppsllcMosh::Mosher.parse_range(text)
      end
    end
  end
end
