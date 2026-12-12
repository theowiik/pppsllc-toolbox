# Trixie, not bookworm, for libheif 1.19: bookworm's 1.15 fails to read iPhone heic
# files ("Metadata not correctly assigned to image").
FROM ghcr.io/astral-sh/uv:python3.13-trixie-slim

# libheif-examples brings heif-convert/heif-enc: ffmpeg can't write heic, and reads
# tiled ones a single 512x512 tile at a time. Its codecs ship as separate plugin
# packages here, and without them libheif says "No HEVC encoder available": libde265
# reads heic, x265 writes it.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ffmpeg libheif-examples libheif-plugin-libde265 libheif-plugin-x265 \
    && rm -rf /var/lib/apt/lists/*

# JS runtime for yt-dlp's YouTube extraction (see yt-dlp wiki on EJS).
COPY --from=denoland/deno:bin /deno /usr/local/bin/deno

WORKDIR /app
ENV UV_LINK_MODE=copy UV_COMPILE_BYTECODE=1

# Dependencies first, so they cache independently of the source.
COPY pyproject.toml uv.lock ./
RUN --mount=type=cache,target=/root/.cache/uv \
    uv sync --frozen --no-install-project --no-dev

COPY README.md ./
COPY src ./src
RUN --mount=type=cache,target=/root/.cache/uv \
    uv sync --frozen --no-dev

# Lets the CLI explain that only the mounted folder is visible when a path misses.
ENV PATH="/app/.venv/bin:$PATH" PPPSLLC_CLI_IN_DOCKER=1

# Downloads and conversions happen in /data - mount a host directory there.
WORKDIR /data
ENTRYPOINT ["pppsllc-cli"]
CMD ["--help"]
