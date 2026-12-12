# Cookbook

Recipes for the command-line tools, PPPSLLC CLI and PPPSLLC Mosh.
They are written as the plain commands; through Docker from a clone, put `./bin/` in front
(`./bin/pppsllc-cli`, `./bin/pppsllc-mosh`; Windows: `.\bin\pppsllc-cli`) and the same line works,
since each wrapper has the name of the command it runs.

**Grab audio or video from YouTube** (any yt-dlp supported site works):

```sh
pppsllc-cli yt mp3 "https://www.youtube.com/watch?v=..."                  # song as mp3
pppsllc-cli yt mp4 "https://www.youtube.com/watch?v=..."                  # video as mp4 (max 1080p)
pppsllc-cli yt mp4 "https://www.youtube.com/watch?v=..." --max-height 720 # smaller file
pppsllc-cli yt mp3 "https://..." --out music/                             # choose the output dir
```

**Convert between formats** (anything ffmpeg can do; output lands next to the input):

```sh
pppsllc-cli convert clip.mov --to mp4               # video → video
pppsllc-cli convert song.wav --to mp3               # audio → audio
pppsllc-cli convert clip.mp4 --to mp3               # extract the audio track from a video
pppsllc-cli convert *.wav --to mp3                  # several files in one go
pppsllc-cli convert song.wav --to mp3 --out out/    # write into a directory instead
pppsllc-cli convert song.wav --to mp3 --force       # overwrite an existing output
```

**Compress a video** (always writes an mp4; `--target` runs a two-pass encode to land under a size):

```sh
pppsllc-cli compress clip.mov                   # writes clip.compressed.mp4
pppsllc-cli compress clip.mp4 --target 10MB     # fit under 10 MB (e.g. for chat uploads)
pppsllc-cli compress clip.mp4 --crf 35          # no target: crank quality-based compression
```

**Compress an image** (presets from `pristine` to `tiny`; writes jpg, or webp
when the source has transparency):

```sh
pppsllc-cli img photo.png --estimate          # size of every preset, writes nothing
pppsllc-cli img photo.png                     # medium: writes photo.compressed.jpg
pppsllc-cli img photo.jpg -p tiny             # thumbnail-sized
pppsllc-cli img shot.png -p high --to webp    # keep full resolution, smaller file
pppsllc-cli img *.jpg -p small --out shrunk/  # batch, into a directory
pppsllc-cli img photo.jpg -q 90 -m 0          # own quality, no resizing
```

`--estimate` prints something like:

```
photo.png  4032x3024, 32.4 MB → jpg
  pristine  4032x3024      ~2.4 MB  basically lossless: full size, no visible change
  high      4032x3024      ~1.2 MB  full size, hard to tell from the original
  medium    2048x1536    ~176.9 KB  web and sharing: still sharp on any screen
  small     1280x960      ~49.2 KB  chat and email attachments
  tiny      800x600       ~14.4 KB  thumbnails and previews; artifacts visible
  estimates assume a photo; flat graphics come out smaller.
```

**Put a folder of images into one format** — `jpg`, `webp`, `png` or `heic`,
reading those plus `bmp` and `tif`. `img-convert` **replaces** the originals,
so it lists what it will touch and asks first:

```sh
pppsllc-cli img-convert photos/ --to webp        # everything that isn't webp yet
pppsllc-cli img-convert photos/ --to jpg         # e.g. a folder of iPhone .heic shots
pppsllc-cli img-convert photos/ --to heic -r     # the other way, subfolders too
pppsllc-cli img-convert photos/ --to webp -f     # skip the confirmation
.\bin\pppsllc-cli img-convert D:\Video\game --to webp  # Docker: full path, mounted for you
```

```
This replaces 3 image(s) in photos with webp versions - the originals are deleted:
  holiday.png
  portrait.jpg
  scan.bmp
  skipping a.png: a.webp already exists
  1 file(s) already webp, left alone
Replace them? [y/N]:
```

heic is handled by libheif rather than ffmpeg, which can't write it. The Docker
image ships the tools; locally, `apt install libheif-examples
libheif-plugin-libde265 libheif-plugin-x265` or `brew install libheif`. Formats
are read from each file's bytes rather than its name, so the `.HEIC` files that
phones hand out holding a plain jpeg convert fine too.

**Trim a clip** (times are seconds or `[hh:]mm:ss(.ms)`; either bound is optional):

```sh
pppsllc-cli trim song.mp3 --start 0:45 --end 1:30   # writes song.trim.mp3
pppsllc-cli trim clip.mp4 -s 90                     # drop the first 90 seconds
pppsllc-cli trim clip.mp4 -e 0:10                   # keep only the first 10 seconds
```

**Make a GIF** (proper palette handling, so colors don't turn to mush):

```sh
pppsllc-cli gif clip.mp4                        # whole video, 480px wide, 12 fps
pppsllc-cli gif clip.mp4 -s 2 -e 6              # just seconds 2-6
pppsllc-cli gif clip.mp4 --width 320 --fps 8    # smaller file
```

**Ruin a track on purpose** (mono, bit-crushed, muffled mp3):

```sh
pppsllc-cli lofi song.wav                  # writes lofi.song.mp3
pppsllc-cli lofi song.wav --intensity 3    # gentle: old-radio vibes
pppsllc-cli lofi song.wav --intensity 10   # maximum: barely audio
pppsllc-cli lofi tracks/                   # every audio file in the folder
pppsllc-cli lofi tracks/ -r -o ruined/     # subfolders too, all output in one place
```

**Pitch a voice** with `--pitch/-p`, in semitones from -12 to 12. The clip keeps
its original length — only the pitch moves — so it stacks with `--intensity`:

```sh
pppsllc-cli lofi voice.wav --pitch 12      # an octave up: chipmunk
pppsllc-cli lofi voice.wav --pitch -12     # an octave down: demon
pppsllc-cli lofi voice.wav -p -3 -i 2      # slightly lower, barely degraded
```

A folder run writes `lofi.<name>.mp3` beside each original — the prefix leads
so everything a run produced sorts together and `lofi.*` selects it — and leaves
the `lofi.*` files from an earlier run alone, so a second pass doesn't degrade
its own output.

**Ruin a video on purpose** with PPPSLLC Mosh: blank the keyframes so every cut
smears the old scene into the new one:

```sh
pppsllc-mosh clip.mp4                          # writes clip.moshed.avi
pppsllc-mosh clip.mp4 --range 120..480         # only mosh cuts between frames 120-480
pppsllc-mosh clip.mp4 --all                    # blank the first keyframe too: open on garbage
pppsllc-mosh clip.mp4 -q 3 --gop 100           # lighter intermediate, more keyframes to blank
pppsllc-mosh a.mp4 b.mov --out moshed/         # batch, into a directory
pppsllc-cli convert clip.moshed.avi --to mp4 # bake the glitch into a shareable H.264
```

**Chain them** — download, cut the good part, degrade it:

```sh
pppsllc-cli yt mp3 "https://www.youtube.com/watch?v=..."
pppsllc-cli trim "Some Song.mp3" -s 0:45 -e 1:30
pppsllc-cli lofi "Some Song.trim.mp3" --intensity 8   # writes lofi.Some Song.trim.mp3
```

