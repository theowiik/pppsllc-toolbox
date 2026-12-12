# AGENTS.md

Guidance for agents working in `cli/pppsllc-mosh/`.
Read the root `AGENTS.md` first for names, the wrappers, commands and repository-wide conventions.
`README.md` is the user-facing description.

## Layout

- PPPSLLC Mosh blanks I-frames so scenes smear into each other.
  "Datamosh" stays as the word for the effect.
- Entry point `bin/pppsllc-mosh` → `lib/pppsllc_mosh/cli.rb` (OptionParser, module `PppsllcMosh`).
- `converter.rb` turns any input into a mosh-ready AVI/Xvid via ffmpeg, `mosher.rb` does the frame surgery via the AviGlitch gem, and `ffmpeg.rb`/`paths.rb`/`errors.rb` (`PppsllcMosh::Error`) mirror PPPSLLC CLI's helpers.

## Conventions

- The conversion must encode with **libxvid**, not ffmpeg's native `mpeg4` encoder: with B-frames off the native encoder never emits scene-cut I-frames (only fixed-GOP ones), and scene-cut I-frames are exactly what the mosh blanks.
  With the native encoder cuts just repaint cleanly and nothing smears.
  Xvid runs its own scene detection.
- `aviglitch` is required lazily inside `CLI#mosh`; keep it that way.
- Ruby 3.4, minitest + rake, frozen string literals, no linter.
