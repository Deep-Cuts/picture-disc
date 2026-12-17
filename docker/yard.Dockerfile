# The environment Picture Disc's jobs run in on a Switchyard place (.yard.toml,
# docs/batches.md "On a place"): Python, the cores built at their pins, and the
# Rust binary (docs/rust.md, "The place image"). No Python code is in it; the
# run mounts the synced tree at /src.
#
# Switchyard builds it again when this file or a file it copies changes. The
# cores are built from the pins alone (cores.toml, build-cores and cores.py),
# so a new pin builds them again and other code changes don't; CWSDPMI comes
# in a later step from dos.py's pin, a few seconds when dos.py changes. The
# Rust binary is built in a stage of its own from the workspace, again whenever
# the crates, the lock, the pins or the contact sheet's page (both built into
# it) change: the Rust project's image on Debian trixie (glibc, since cores are
# dlopen'd), at the desktop's toolchain, since the code uses std newer than
# Debian's rustc 1.85 (slice::as_chunks, 1.88).

FROM debian:trixie-slim AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends build-essential git ca-certificates python3 \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY cores/cores.toml cores/
COPY picturedisc/__init__.py picturedisc/cores.py picturedisc/
COPY scripts/build-cores scripts/
RUN python3 scripts/build-cores --out /cores --jobs "$(nproc)" --no-cwsdpmi \
    gambatte fceumm vice_x64sc fuse dosbox_pure
COPY picturedisc/dos.py picturedisc/
RUN python3 scripts/build-cores --out /cores cwsdpmi

FROM rust:1.100.1-slim-trixie AS rust
RUN apt-get update \
 && apt-get install -y --no-install-recommends build-essential pkg-config zlib1g-dev liblzma-dev \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY cores/cores.toml cores/
COPY picturedisc/sheet.html picturedisc/
COPY crates crates
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/build/target \
    cargo build --release --locked --bin picture-disc-rs \
 && cp target/release/picture-disc-rs /picture-disc-rs

FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends python3 make zlib1g liblzma5 ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /cores /opt/picture-disc/cores
COPY --from=rust /picture-disc-rs /usr/local/bin/picture-disc-rs
# The cores, and a work folder relative to the job's directory: run from the
# repo's root, that is the `work` folder .yard.toml syncs back.
ENV PICTURE_DISC_CORES=/opt/picture-disc/cores \
    PICTURE_DISC_WORK=work \
    PYTHONDONTWRITEBYTECODE=1
