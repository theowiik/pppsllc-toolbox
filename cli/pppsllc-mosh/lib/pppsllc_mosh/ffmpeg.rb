# frozen_string_literal: true

require "json"
require "open3"

require_relative "errors"

module PppsllcMosh
  # Thin wrappers around the ffmpeg/ffprobe executables.
  module FFmpeg
    INSTALL_HINT =
      "Install it (winget install Gyan.FFmpeg / brew install ffmpeg / " \
      "apt install ffmpeg) or run through Docker instead."

    module_function

    # Runs ffmpeg quietly (progress stats only), raising PppsllcMosh::Error on failure.
    def run_ffmpeg(args)
      ok = system("ffmpeg", "-hide_banner", "-loglevel", "error", "-stats", *args.map(&:to_s))
      raise Error, "ffmpeg not found on PATH. #{INSTALL_HINT}" if ok.nil?
      raise Error, "ffmpeg failed with exit code #{$?.exitstatus}." unless ok
    end

    # The file's container format and streams, via ffprobe, as parsed JSON.
    def probe(input_path)
      out, err, status = Open3.capture3(
        "ffprobe", "-v", "error",
        "-show_entries", "format=format_name:stream=codec_type,codec_name",
        "-of", "json", input_path.to_s
      )
      raise Error, "Could not probe #{input_path}: #{err.strip}" unless status.success?
      JSON.parse(out)
    rescue Errno::ENOENT
      raise Error, "ffprobe not found on PATH; it ships with ffmpeg. #{INSTALL_HINT}"
    end
  end
end
