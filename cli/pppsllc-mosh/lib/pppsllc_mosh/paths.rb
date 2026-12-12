# frozen_string_literal: true

require "pathname"

require_relative "errors"

module PppsllcMosh
  # Shared output-path handling, mirroring pppsllc-cli's paths.py.
  module Paths
    module_function

    # Picks the output path: +default_name+ next to the input, or under/at +out+.
    def resolve_output(input_path, default_name, out)
      output =
        if out.nil?
          input_path.dirname / default_name
        elsif out.directory?
          out / default_name
        else
          out
        end
      if output.expand_path == input_path.expand_path
        raise Error, "Input and output are the same file; pick another name."
      end
      output
    end

    # Refuses to overwrite an existing output without --force; creates the parent dir.
    def ensure_writable(output, force)
      raise Error, "#{output} already exists (use --force to overwrite)." if output.exist? && !force
      output.dirname.mkpath
    end
  end
end
