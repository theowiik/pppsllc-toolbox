# PPPSLLC Mosh

`pppsllc-mosh` is the toolbox's datamoshing command. It blanks I-frames
(keyframes) in a video so the P-frames that follow keep applying their motion
vectors to pixels from the *previous* scene. At every cut, the new scene never
draws: the old picture smears and flows along the new scene's motion instead.

Built on [AviGlitch](https://github.com/ucnv/aviglitch) for the AVI frame
surgery and ffmpeg for getting arbitrary inputs into a moshable shape.

## Usage

```sh
pppsllc-mosh clip.mp4                     # writes clip.moshed.avi next to the input
pppsllc-mosh a.mp4 b.mov c.avi            # batch: one .moshed.avi per input
pppsllc-mosh clip.mp4 --out results/      # write outputs into a directory
pppsllc-mosh clip.mp4 --range 120..480    # only blank keyframes in that frame window
pppsllc-mosh clip.mp4 --all               # blank the first keyframe too: open on garbage
pppsllc-mosh clip.mp4 --keep-avi          # keep the converted AVI/Xvid intermediate
pppsllc-mosh clip.mp4 -q 3 --gop 100      # cheaper conversion, more frequent keyframes
pppsllc-mosh clip.mp4 -b 8M               # fixed-bitrate conversion instead of -q
pppsllc-mosh clip.mp4 --force             # overwrite an existing output
```

Through Docker (from the repo root), use the `bin/pppsllc-mosh` wrapper and keep
files in `./data`:

```sh
./bin/pppsllc-mosh clip.mp4             # Windows: .\bin\pppsllc-mosh clip.mp4
```

## How it works

1. **Probe** the input with ffprobe. Moshing only works on codecs that don't
   self-repair, so the tool wants an AVI container carrying MPEG-4 ASP video
   (Xvid/DivX family). H.264/MP4 is too robust for the effect.
2. **Convert** if needed, via ffmpeg with **libxvid**: quantizer 1 by default
   (`--quality`, effectively no extra compression — generation loss here
   muddies the mosh), no B-frames (the effect needs a pure I→P chain), long
   GOP (`--gop`), 4MV motion vectors for smoother smearing. Audio becomes
   320k mp3. Already mosh-ready inputs skip this step. It has to be libxvid
   rather than ffmpeg's native `mpeg4` encoder: with B-frames off, the native
   encoder never places I-frames at scene cuts — and those are the frames the
   whole effect feeds on.
3. **Mosh** with AviGlitch: every keyframe except the first is blanked to a
   zero-byte AVI chunk ("repeat previous picture") and stripped of its
   keyframe flag. Keeping the slot instead of deleting the frame preserves
   frame count, duration and A/V sync; the following delta frames then smear
   old pixels across the cut. `--range` restricts the blanking to a window of
   video-frame indices; `--all` blanks the first keyframe too.
4. **Write** a valid AVI — AviGlitch rebuilds the headers, chunk offsets and
   `idx1` index (large files come out as OpenDML/AVI 2.0).

## Tips

- The effect lives where the *incoming* scene has motion: a cut into camera
  movement or action smears beautifully; a cut into a static shot just looks
  frozen. `--range` helps you mosh only the cuts you want.
- Players differ. mpv/VLC show the smear nicely; some players resync or
  refuse to seek (seeking a file with one keyframe is rough by design).
  To lock the look into a shareable file, re-encode the moshed AVI:
  `bin/pppsllc-cli convert clip.moshed.avi --to mp4` bakes the glitch into clean
  H.264.
- If nothing visibly moshes, the source may simply have no scene cuts; the
  converted stream then only has its opening keyframe. Lower `--gop` to force
  more keyframes into the window you're blanking.

## Development

Needs Ruby 3.4+, and ffmpeg with libxvid on PATH to actually convert
(distro, Gyan and Homebrew builds all include it; the integration tests skip
when ffmpeg is missing entirely):

```sh
cd cli/pppsllc-mosh
bundle install
bundle exec rake test              # tests
bundle exec ruby bin/pppsllc-mosh ...  # run the CLI
```

Everything else runs through Docker: the image bakes in ffmpeg and the gems,
and the compose service mounts `./data` as its working directory.
