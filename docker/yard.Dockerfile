# The environment Picture Disc's jobs run in on a Switchyard place (.yard.toml,
# docs/batches.md "On a place"): the picture-disc binary, and the cores it builds at
# their pins with their patches. The run mounts the synced tree at /src.
#
# Switchyard builds it again when this file or a file it copies changes. The binary is
# built in a stage of its own from the workspace and the pins (cores.toml is built into
# it), on the Rust project's image on Debian trixie: glibc, since cores are dlopen'd, and
# the desktop's toolchain, since the code uses std newer than Debian's rustc 1.85
# (slice::as_chunks, 1.88). Then it builds the cores, again only when the binary, a
# patch or a test game comes out different: all but DOSBox Pure are trained on those
# games as they build (docs/core-flags.md), by the GCC that builds them, whose counts no
# other version reads.

FROM rust:1.100.1-slim-trixie AS rust
RUN apt-get update \
 && apt-get install -y --no-install-recommends build-essential pkg-config zlib1g-dev liblzma-dev \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /build
# Here alone, for the hosts that run whole libraries: the instructions every place has
# (Zen 2 and up), and the binary optimised whole. 1.3 to 1.9% less CPU a dump, for a
# build that takes 40 s more (docs/core-flags.md).
ENV RUSTFLAGS="-C target-cpu=x86-64-v3" \
    CARGO_PROFILE_RELEASE_LTO=fat \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY cores/cores.toml cores/
COPY crates crates
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/build/target \
    cargo build --release --locked --bin picture-disc \
 && cp target/release/picture-disc /picture-disc

# GCC's own image on the same Debian, whose GCC 14 makes a much slower DOSBox Pure
# (docs/core-flags.md). It has git, make and the libraries the binary needs.
FROM gcc:16.2.0-trixie AS cores
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake xxd nasm mesa-common-dev autoconf automake libtool \
 && rm -rf /var/lib/apt/lists/*
# lithogen (BSD-3-Clause) turns a MAME Neo Geo set into the .neo Geolith reads
# (docs/neogeo.md). Pinned like a core; built static, so the binary needs no library of
# its own. scripts/library-run converts rime's neogeo folder with it before a batch.
ARG LITHOGEN_COMMIT=ef0f9bd94e31689def44b49e0f8351e0206b622d
RUN git init -q /lithogen \
 && git -C /lithogen fetch -q --depth 1 https://github.com/carmiker/lithogen "$LITHOGEN_COMMIT" \
 && git -C /lithogen checkout -q FETCH_HEAD \
 && cd /lithogen && autoreconf -fi >/dev/null && ./configure -q --disable-shared --enable-static \
 && make -s -j"$(nproc)" && cp lithogen /usr/local/bin/lithogen && cd / && rm -rf /lithogen
# jgenesis, the 32X's core (docs/32x.md), is Rust: it takes the toolchain of the stage above.
COPY --from=rust /usr/local/rustup /usr/local/rustup
COPY --from=rust /usr/local/cargo /usr/local/cargo
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
COPY --from=rust /picture-disc /usr/local/bin/picture-disc
COPY cores/patches /patches
COPY tests/roms /tests/roms
RUN picture-disc cores build --out /cores --jobs "$(nproc)" --patches /patches --tests /tests

FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends zlib1g liblzma5 ca-certificates \
 && rm -rf /var/lib/apt/lists/*
# The cores' C++ library is that GCC's, newer than Debian's.
COPY --from=cores /usr/local/lib64/libstdc++.so.6 /usr/local/lib64/libgcc_s.so.1 /usr/local/lib/
RUN ldconfig
COPY --from=cores /cores /opt/picture-disc/cores
COPY --from=rust /picture-disc /usr/local/bin/picture-disc
COPY --from=cores /usr/local/bin/lithogen /usr/local/bin/lithogen
# The cores, and a work folder relative to the job's directory: run from the
# repo's root, that is the `work` folder .yard.toml syncs back.
ENV PICTURE_DISC_CORES=/opt/picture-disc/cores \
    PICTURE_DISC_WORK=work
