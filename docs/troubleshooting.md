# Troubleshooting

The Docker tools: PPPSLLC CLI, PPPSLLC Mosh and PPPSLLC SFX.
For the desktop apps (unsigned-app warnings, first start), see [`../desktop/README.md`](../desktop/README.md#download).

- **`ffmpeg not found on PATH`** — you're running locally without ffmpeg.
  Install it (`winget install Gyan.FFmpeg` / `brew install ffmpeg` /
  `apt install ffmpeg`) or use the Docker wrapper, which has it baked in.
- **A command says the file or directory doesn't exist (Docker)** — the
  container only sees one mounted folder, `./data` by default. Pass the **full**
  path (`.\bin\pppsllc-cli img-convert D:\Video\game --to png`) and the wrapper mounts
  that folder; a relative path like `game\` is not enough to go on. Failing
  that, put the files in `./data` and use bare names, or say
  `--data <folder>` explicitly.
- **YouTube download fails or picks a bad format** — yt-dlp needs a recent
  version and a JS runtime for full YouTube extraction. The Docker image ships
  both (deno included), so try `./bin/pppsllc-cli` first; locally, update with
  `cd cli/pppsllc-cli && uv sync --upgrade-package yt-dlp`.
- **Port 8000 is taken** — change the mapping in `docker-compose.yml`
  (e.g. `"8080:8000"`), or locally run with `PPPSLLC_SFX_PORT=8080`.
- **"Open all" only opens one tab** — allow pop-ups for the PPPSLLC SFX page.
- **The moshed file looks normal** — the source probably has no hard cuts, so
  the converted stream only ever had its opening keyframe (`pppsllc-mosh` prints
  how many it blanked). Force extra keyframes with a smaller `--gop`, or check
  your `--range` actually contains a cut.
- **`Unknown encoder 'libxvid'` (local runs)** — your ffmpeg build lacks Xvid,
  which PPPSLLC Mosh needs for scene-cut keyframes. Use `./bin/pppsllc-mosh` (the
  image has it) or install a full ffmpeg build.
- **The moshed AVI plays weirdly outside mpv/VLC** — expected: the file is
  deliberately broken and has almost no keyframes to seek to. To share it,
  bake the look into clean H.264: `pppsllc-cli convert clip.moshed.avi --to mp4`.

