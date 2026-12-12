# frozen_string_literal: true

require "tmpdir"

require_relative "test_helper"

class TestPaths < Minitest::Test
  def setup
    @dir = Pathname.new(Dir.mktmpdir)
    @input = @dir / "clip.mp4"
    @input.write("")
  end

  def teardown
    @dir.rmtree
  end

  def test_default_output_lands_next_to_the_input
    output = PppsllcMosh::Paths.resolve_output(@input, "clip.moshed.avi", nil)
    assert_equal @dir / "clip.moshed.avi", output
  end

  def test_out_directory_is_used_when_it_exists
    out = @dir / "results"
    out.mkpath
    output = PppsllcMosh::Paths.resolve_output(@input, "clip.moshed.avi", out)
    assert_equal out / "clip.moshed.avi", output
  end

  def test_out_file_path_is_taken_verbatim
    output = PppsllcMosh::Paths.resolve_output(@input, "clip.moshed.avi", @dir / "other.avi")
    assert_equal @dir / "other.avi", output
  end

  def test_same_file_is_rejected
    assert_raises(PppsllcMosh::Error) do
      PppsllcMosh::Paths.resolve_output(@input, "clip.mp4", @dir / "clip.mp4")
    end
  end

  def test_existing_output_needs_force
    output = @dir / "clip.moshed.avi"
    output.write("")
    assert_raises(PppsllcMosh::Error) { PppsllcMosh::Paths.ensure_writable(output, false) }
    PppsllcMosh::Paths.ensure_writable(output, true)
  end

  def test_parent_directories_are_created
    output = @dir / "deep" / "nested" / "clip.moshed.avi"
    PppsllcMosh::Paths.ensure_writable(output, false)
    assert output.dirname.directory?
  end
end
