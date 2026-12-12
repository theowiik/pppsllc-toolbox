# frozen_string_literal: true

require_relative "errors"

module PppsllcMosh
  # The actual glitch: blank I-frames so the decoder keeps applying motion
  # vectors on top of stale pixels from the previous scene.
  module Mosher
    Result = Struct.new(:zapped, :kept, :video_frames)

    module_function

    # Blanks every keyframe in +avi+ (an AviGlitch::Base) except the first,
    # or only those whose video-frame index falls inside +range+.
    #
    # Blanked frames keep their slot as a zero-byte AVI chunk ("repeat the
    # previous picture"), so frame count, duration and A/V sync survive -
    # the same trick AviGlitch's own datamosh script uses. Their keyframe
    # flag is cleared too, so players never treat them as seek targets.
    # With keep_first: false the first keyframe goes as well, and the clip
    # opens on garbage that the following P-frames paint over.
    def mosh(avi, range: nil, keep_first: true)
      video_index = -1
      first_kept = false
      zapped = 0
      kept = 0
      avi.frames.each do |frame|
        next unless frame.is_videoframe?
        video_index += 1
        next unless frame.is_keyframe?
        if keep_first && !first_kept
          first_kept = true
          kept += 1
        elsif range.nil? || range.cover?(video_index)
          frame.data = ""
          frame.flag = 0
          zapped += 1
        else
          kept += 1
        end
      end
      Result.new(zapped, kept, video_index + 1)
    end

    # Parses "120..480", "120..", "..480", "120-480" or "120" into a Range
    # of 0-based video-frame indices (inclusive).
    def parse_range(text)
      case text
      when /\A(\d+)\z/
        n = Regexp.last_match(1).to_i
        n..n
      when /\A(\d+)?(?:\.\.|-)(\d+)?\z/
        from = Regexp.last_match(1)&.to_i
        to = Regexp.last_match(2)&.to_i
        raise Error, "Frame range '#{text}' has no bounds (try 120..480)." if from.nil? && to.nil?
        raise Error, "Frame range '#{text}' is backwards." if from && to && from > to
        Range.new(from, to)
      else
        raise Error, "Cannot parse frame range '#{text}' (expected 120..480, 120.. or ..480)."
      end
    end
  end
end
