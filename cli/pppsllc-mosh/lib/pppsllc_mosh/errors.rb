# frozen_string_literal: true

module PppsllcMosh
  # A user-facing error: the CLI prints the message and exits non-zero.
  class Error < RuntimeError
  end
end
