# The environment Picture Disc's jobs run in on a Switchyard place (.yard.toml,
# docs/batches.md "On a place"): the picture-disc binary, and the cores it builds at
# their pins with their patches. The run mounts the synced tree at /src.
#
# Switchyard builds it again when this file or a file it copies changes. The binary is
# built in a stage of its own from the workspace and the pins (cores.toml is built into
# it), on the Rust project's image on Debian trixie: glibc, since cores are dlopen'd, and
# the desktop's toolchain, since the code uses std newer than Debian's rustc 1.85
# (slice::as_chunks, 1.88). Then it builds the cores, again only when the binary or a
# patch comes out different.

FROM rust:1.100.1-slim-trixie AS rust
RUN apt-get update \
 && apt-get install -y --no-install-recommends build-essential pkg-config zlib1g-dev liblzma-dev \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY cores/cores.toml cores/
COPY crates crates
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/build/target \
    cargo build --release --locked --bin picture-disc \
 && cp target/release/picture-disc /picture-disc

FROM debian:trixie-slim AS cores
RUN apt-get update \
 && apt-get install -y --no-install-recommends build-essential git ca-certificates zlib1g liblzma5 \
 && rm -rf /var/lib/apt/lists/*
COPY --from=rust /picture-disc /usr/local/bin/picture-disc
COPY cores/patches /patches
RUN picture-disc cores build --out /cores --jobs "$(nproc)" --patches /patches

FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends zlib1g liblzma5 ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=cores /cores /opt/picture-disc/cores
COPY --from=rust /picture-disc /usr/local/bin/picture-disc
# The cores, and a work folder relative to the job's directory: run from the
# repo's root, that is the `work` folder .yard.toml syncs back.
ENV PICTURE_DISC_CORES=/opt/picture-disc/cores \
    PICTURE_DISC_WORK=work
