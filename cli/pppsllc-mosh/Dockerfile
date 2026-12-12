FROM ruby:4.0-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ffmpeg \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
# Match the lockfile exactly and skip test-only gems (the uv --frozen/--no-dev analog).
ENV BUNDLE_FROZEN=true BUNDLE_WITHOUT=development

# Dependencies first, so they cache independently of the source.
COPY Gemfile Gemfile.lock ./
RUN bundle install

COPY bin ./bin
COPY lib ./lib

# Moshing happens in /data - mount a host directory there.
WORKDIR /data
ENTRYPOINT ["ruby", "/app/bin/pppsllc-mosh"]
CMD ["--help"]
