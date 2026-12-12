# frozen_string_literal: true

require_relative "errors"
require_relative "ffmpeg"

module PppsllcMosh
  # Gets the input into the one shape that moshes well: an AVI carrying
  # MPEG-4 ASP (Xvid/DivX-family) video. Modern codecs like H.264 repair
  # themselves too aggressively for the effect to survive.
  module Converter
    # Codecs whose P-frames keep smearing when their keyframes vanish.
    MOSHABLE_CODECS = %w[mpeg4 msmpeg4v1 msmpeg4v2 msmpeg4v3].freeze

    # Quantizer 1 is the least compression MPEG-4 ASP allows; generation
    # loss in this step muddies the mosh, so default to essentially none.
    DEFAULT_QUALITY = 1

    # Long GOP: scene cuts still get I-frames (those are the ones we blank),
    # but periodic refreshes that would interrupt a long smear stay rare.
    DEFAULT_GOP = 300

    module_function

    # Is the file already an AVI with moshable video?
    def moshable?(input_path)
      moshable_info?(FFmpeg.probe(input_path))
    end

    # Same, but on already-probed data (split out for tests).
    def moshable_info?(info)
      formats = info.dig("format", "format_name").to_s.split(",")
      video = (info["streams"] || []).find { |s| s["codec_type"] == "video" }
      formats.include?("avi") && !video.nil? && MOSHABLE_CODECS.include?(video["codec_name"])
    end

    # The ffmpeg args for converting +input_path+ into a mosh-ready AVI.
    #
    # The encoder must be libxvid, not ffmpeg's native mpeg4: with B-frames
    # off the native encoder never emits scene-cut I-frames (only fixed-GOP
    # ones), and scene-cut I-frames are exactly what the mosh blanks. Xvid
    # runs its own scene detection, so every hard cut stays moshable.
    def conversion_args(input_path, output_path, quality: DEFAULT_QUALITY, bitrate: nil,
                        gop: DEFAULT_GOP)
      rate = bitrate ? ["-b:v", bitrate] : ["-q:v", quality]
      [
        "-i", input_path,
        "-c:v", "libxvid", "-vtag", "XVID", *rate, "-g", gop,
        "-bf", "0",       # no B-frames: moshing needs a pure I->P chain
        "-flags", "+mv4", # finer-grained motion vectors -> smoother smearing
        "-pix_fmt", "yuv420p",
        "-c:a", "libmp3lame", "-b:a", "320k", "-ac", "2",
        "-y", output_path
      ]
    end

    # Converts +input_path+ to a mosh-ready AVI at +output_path+ via ffmpeg.
    def convert(input_path, output_path, **encode_opts)
      FFmpeg.run_ffmpeg(conversion_args(input_path, output_path, **encode_opts))
    end
  end
end
