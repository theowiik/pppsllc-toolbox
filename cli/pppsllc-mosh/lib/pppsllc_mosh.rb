# frozen_string_literal: true

require_relative "pppsllc_mosh/errors"
require_relative "pppsllc_mosh/ffmpeg"
require_relative "pppsllc_mosh/paths"
require_relative "pppsllc_mosh/converter"
require_relative "pppsllc_mosh/mosher"
require_relative "pppsllc_mosh/cli"

# PPPSLLC Mosh (pppsllc-mosh) - blank I-frames so scenes smear into each other.
module PppsllcMosh
  VERSION = "0.1.0"
end
