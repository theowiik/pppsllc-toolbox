# frozen_string_literal: true

require "optparse"
require "pathname"
require "tmpdir"

require_relative "converter"
require_relative "errors"
require_relative "mosher"
require_relative "paths"

module PppsllcMosh
  # Command-line interface: parse flags, then convert + mosh each input.
  class CLI
    Options = Struct.new(
      :out, :range, :all, :quality, :bitrate, :gop, :keep_avi, :force,
      keyword_init: true
    )

    def self.run(argv)
      new.run(argv)
    end

    # Returns the process exit code.
    def run(argv)
      options = Options.new(quality: Converter::DEFAULT_QUALITY, gop: Converter::DEFAULT_GOP)
      inputs = parser(options).parse(argv).map { |arg| Pathname.new(arg) }
      validate(inputs, options)

      failures = 0
      inputs.each do |input|
        process(input, options)
      rescue Error => e
        warn "error: #{input}: #{e.message}"
        failures += 1
      end
      failures.zero? ? 0 : 1
    rescue OptionParser::ParseError => e
      warn "error: #{e.message} (try --help)"
      2
    rescue Error => e
      warn "error: #{e.message}"
      1
    end

    private

    def validate(inputs, options)
      raise Error, "No input files given (see --help)." if inputs.empty?
      inputs.each do |input|
        raise Error, "#{input}: no such file." unless input.file?
      end
      if inputs.size > 1 && !options.out.nil? && !options.out.directory?
        raise Error, "With several inputs, --out must be an existing directory."
      end
    end

    # Converts (if needed) and moshes one input file.
    def process(input, options)
      stem = input.basename(".*")
      output = Paths.resolve_output(input, "#{stem}.moshed.avi", options.out)
      Paths.ensure_writable(output, options.force)

      if Converter.moshable?(input)
        puts "#{input}: already AVI with MPEG-4 ASP video, skipping conversion"
        mosh(input, output, options)
      elsif options.keep_avi
        converted = Paths.resolve_output(input, "#{stem}.xvid.avi", options.out)
        Paths.ensure_writable(converted, options.force)
        convert_and_mosh(input, converted, output, options)
      else
        Dir.mktmpdir("pppsllc-mosh") do |dir|
          convert_and_mosh(input, Pathname.new(dir) / "#{stem}.xvid.avi", output, options)
        end
      end
    end

    def convert_and_mosh(input, converted, output, options)
      rate = options.bitrate ? "bitrate #{options.bitrate}" : "q=#{options.quality}"
      puts "#{input}: converting to AVI/Xvid (#{rate}, gop #{options.gop})"
      Converter.convert(
        input, converted,
        quality: options.quality, bitrate: options.bitrate, gop: options.gop
      )
      mosh(converted, output, options)
    end

    def mosh(source, output, options)
      require "aviglitch" # lazy, like pppsllc-cli's yt_dlp: --help stays snappy
      avi =
        begin
          AviGlitch.open(source.to_s)
        rescue RuntimeError => e
          raise Error, "AviGlitch could not open #{source}: #{e.message}"
        end
      result = Mosher.mosh(avi, range: options.range, keep_first: !options.all)
      avi.output(output.to_s)
      total = result.zapped + result.kept
      puts "#{output}: blanked #{result.zapped} of #{total} keyframes " \
           "(#{result.video_frames} video frames)"
      return unless result.zapped.zero?
      warn "note: nothing was moshed - the source may have no scene cuts, " \
           "or --range may not contain a keyframe"
    end

    def parser(options)
      OptionParser.new do |o|
        o.banner = <<~BANNER
          pppsllc-mosh (PPPSLLC Mosh) - blank I-frames so scenes smear into each other.

          Takes any video ffmpeg can read; anything that is not already an
          AVI with MPEG-4 ASP (Xvid/DivX) video is first converted at minimal
          compression. Each INPUT becomes <INPUT>.moshed.avi.

          Usage: pppsllc-mosh [options] INPUT...
        BANNER
        o.separator "\nOptions:"
        o.on("-o", "--out DIR", "Write outputs into DIR (default: next to each input)") do |v|
          options.out = Pathname.new(v)
        end
        o.on("-r", "--range FROM..TO",
             "Only mosh keyframes in this video-frame range, e.g. 120..480, 120.., ..480") do |v|
          options.range = Mosher.parse_range(v)
        end
        o.on("-a", "--all", "Blank the first keyframe too (the clip opens on garbage)") do
          options.all = true
        end
        o.on("-q", "--quality N", Integer,
             "Conversion quantizer 1-31, lower = better (default #{Converter::DEFAULT_QUALITY})") do |v|
          raise Error, "--quality must be between 1 and 31." unless (1..31).cover?(v)
          options.quality = v
        end
        o.on("-b", "--bitrate RATE",
             "Convert at a fixed video bitrate (e.g. 8M) instead of --quality") do |v|
          options.bitrate = v
        end
        o.on("-g", "--gop N", Integer,
             "Max keyframe interval when converting (default #{Converter::DEFAULT_GOP})") do |v|
          raise Error, "--gop must be positive." unless v.positive?
          options.gop = v
        end
        o.on("--keep-avi", "Keep the intermediate converted .avi next to the output") do
          options.keep_avi = true
        end
        o.on("-f", "--force", "Overwrite existing outputs") do
          options.force = true
        end
        o.on("-h", "--help", "Show this message") do
          puts o
          exit
        end
        o.on("--version", "Print the version and exit") do
          puts VERSION
          exit
        end
      end
    end
  end
end
