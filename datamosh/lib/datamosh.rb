# frozen_string_literal: true

require_relative "datamosh/errors"
require_relative "datamosh/ffmpeg"
require_relative "datamosh/paths"
require_relative "datamosh/converter"
require_relative "datamosh/mosher"
require_relative "datamosh/cli"

# datamosh - blank I-frames so scenes smear into each other.
module Datamosh
  VERSION = "0.1.0"
end
