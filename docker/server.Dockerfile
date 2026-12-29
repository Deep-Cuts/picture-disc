# Multi-stage container for Picture Disc Studio (`picture-disc serve`).
#
# Builds the Rust binary only. No ROMs, BIOS files, or libretro cores are
# shipped in the image: mount your own read-only ROM library and writable
# work/cores directories at runtime.

FROM rust:1.100.1-slim-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential \
      pkg-config \
      zlib1g-dev \
      liblzma-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY cores/cores.toml cores/
COPY cores/patches/mame/0001-arcade-sources.patch cores/patches/mame/
COPY crates ./crates
RUN cargo build --locked --release --bin picture-disc

FROM debian:trixie-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates \
      curl \
      tini \
      git \
      make \
      cmake \
      gcc \
      g++ \
      pkg-config \
      zlib1g-dev \
      liblzma5 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --home-dir /home/pd --uid 1000 pd \
    && mkdir -p /work /cores /bios /roms /frames \
    && chown -R pd:pd /work /cores /bios /frames

COPY --from=build /src/target/release/picture-disc /usr/local/bin/picture-disc
COPY cores /opt/picture-disc/cores

USER pd
WORKDIR /work

ENV PICTURE_DISC_LISTEN=0.0.0.0:8450 \
    PICTURE_DISC_WORK=/work \
    PICTURE_DISC_CORES=/cores

EXPOSE 8450

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -sf -H "Host: 127.0.0.1:8450" http://127.0.0.1:8450/api/health || exit 1

ENTRYPOINT ["tini", "--", "picture-disc", "serve"]
