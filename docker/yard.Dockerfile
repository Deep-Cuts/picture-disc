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
# The binary also reads this patch's list of arcade sources (arcade.rs).
COPY cores/patches/mame/0001-arcade-sources.patch cores/patches/mame/
COPY crates crates
# The target folder is a cache every tree built on this host shares, and cargo judges a file
# by its time alone: touched, this tree's sources are built and never another's binary kept.
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/build/target \
    find Cargo.toml Cargo.lock cores crates -type f -exec touch {} + \
 && cargo build --release --locked --bin picture-disc \
 && cp target/release/picture-disc /picture-disc

# MAME in a stage of its own that copies nothing from the binary, so only its pin or patch
# builds it again (an hour or so a place). cores.toml holds the pin: crates/disc/tests/repo.rs
# checks this commit against it.
FROM gcc:16.2.0-trixie AS mame
RUN apt-get update && apt-get install -y --no-install-recommends python3 && rm -rf /var/lib/apt/lists/*
COPY cores/patches/mame /patches-mame
ARG MAME_COMMIT=cc989eb6a2682f4f49ed968cfe24176714c933bf
# A job takes up to 2 GB: 12 on a big place, 4 on a small one (rime runs Plex). BuildKit
# builds the three MAME stages at once, so each also stops at a job per 6 GB of the box's
# memory: whiteout (16 GB) ran out of memory at 12 each (2026-12-30).
RUN git init -q /mame \
 && git -C /mame fetch -q --depth 1 https://github.com/libretro/mame "$MAME_COMMIT" \
 && git -C /mame checkout -q FETCH_HEAD \
 && git -C /mame apply /patches-mame/*.patch \
 && cd /mame && export SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
 && c=$([ "$(nproc)" -le 8 ] && echo 4 || echo 12) && m=$(awk '/MemTotal/{print int($2/6291456)}' /proc/meminfo) \
 && jobs=$([ "$m" -lt 1 ] && echo 1 || { [ "$m" -lt "$c" ] && echo "$m" || echo "$c"; }) \
 && make -s -f Makefile.libretro SOURCES="$(cat picture-disc-sources.txt)" NOWERROR=1 PYTHON_EXECUTABLE=python3 -j"$jobs" \
 && if ldd -r mame_libretro.so | grep -m5 'undefined symbol'; then echo 'error: a source file is missing from SOURCES='; exit 1; fi \
 && mkdir /built && cp mame_libretro.so COPYING /built/ && cd / && rm -rf /mame

# MAME's SAM Coupe driver alone (docs/samcoupe.md): a stage of its own for the same reason
# as the arcade's, at the same pin.
FROM gcc:16.2.0-trixie AS mame-sam
RUN apt-get update && apt-get install -y --no-install-recommends python3 && rm -rf /var/lib/apt/lists/*
ARG MAME_COMMIT=cc989eb6a2682f4f49ed968cfe24176714c933bf
RUN git init -q /mame \
 && git -C /mame fetch -q --depth 1 https://github.com/libretro/mame "$MAME_COMMIT" \
 && git -C /mame checkout -q FETCH_HEAD \
 && cd /mame && export SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
 && c=$([ "$(nproc)" -le 8 ] && echo 4 || echo 12) && m=$(awk '/MemTotal/{print int($2/6291456)}' /proc/meminfo) \
 && jobs=$([ "$m" -lt 1 ] && echo 1 || { [ "$m" -lt "$c" ] && echo "$m" || echo "$c"; }) \
 && make -s -f Makefile.libretro SOURCES=src/mame/samcoupe/samcoupe.cpp NOWERROR=1 PYTHON_EXECUTABLE=python3 -j"$jobs" \
 && mkdir /built && cp mame_libretro.so COPYING /built/ && cd / && rm -rf /mame

# MAME's Model 3 and Aleck 64 drivers (docs/boards.md): likewise a stage of its own.
FROM gcc:16.2.0-trixie AS mame-boards
RUN apt-get update && apt-get install -y --no-install-recommends python3 && rm -rf /var/lib/apt/lists/*
COPY cores/patches/mame_boards /patches-boards
ARG MAME_COMMIT=cc989eb6a2682f4f49ed968cfe24176714c933bf
RUN git init -q /mame \
 && git -C /mame fetch -q --depth 1 https://github.com/libretro/mame "$MAME_COMMIT" \
 && git -C /mame checkout -q FETCH_HEAD \
 && git -C /mame apply /patches-boards/*.patch \
 && cd /mame && export SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
 && c=$([ "$(nproc)" -le 8 ] && echo 4 || echo 12) && m=$(awk '/MemTotal/{print int($2/6291456)}' /proc/meminfo) \
 && jobs=$([ "$m" -lt 1 ] && echo 1 || { [ "$m" -lt "$c" ] && echo "$m" || echo "$c"; }) \
 && make -s -f Makefile.libretro SOURCES=src/mame/sega/model3.cpp,src/mame/nintendo/aleck64.cpp NOWERROR=1 PYTHON_EXECUTABLE=python3 -j"$jobs" \
 && if ldd -r mame_libretro.so | grep -m5 'undefined symbol'; then echo 'error: a source file is missing from SOURCES='; exit 1; fi \
 && mkdir /built && cp mame_libretro.so COPYING /built/ && cd / && rm -rf /mame

# Files the SAM Coupe and ScummVM systems need that rime's BIOS folders lack: the SAM's ROM
# from SimCoupe (MAME's rom31.z5 byte for byte) and ScummVM's engine data, both at pins.
FROM gcc:16.2.0-trixie AS extras
RUN apt-get update && apt-get install -y --no-install-recommends zip && rm -rf /var/lib/apt/lists/*
RUN mkdir -p /extras /s && cd /s && git init -q . \
 && git fetch -q --depth 1 https://github.com/simonowen/simcoupe 1f966036543991c05022ce4f95cfbfbb0014b187 \
 && git show FETCH_HEAD:Resource/samcoupe.rom > rom31.z5 \
 && echo "c86601633fb61a8c517f7657aad9af4e6870f2ee  rom31.z5" | sha1sum -c - \
 && zip -q -X /extras/samcoupe.zip rom31.z5 \
 && git show FETCH_HEAD:Resource/samdos2.sbt > /extras/samdos2.sbt \
 && echo "746dcbd74069eb67624de5eea590401eec9a93fe  /extras/samdos2.sbt" | sha1sum -c - \
 && git fetch -q --depth 1 --filter=blob:none https://github.com/libretro/scummvm 9ca99835452ed8a1c2ef22d6e30a4795e5417877 \
 && git show FETCH_HEAD:dists/engine-data/kyra.dat > /extras/kyra.dat \
 && git show FETCH_HEAD:dists/engine-data/queen.tbl > /extras/queen.tbl

# The 3D cores (docs/dreamcast.md, psp.md, gamecube.md, ps2.md), each in a stage of its own
# that copies nothing from the binary, so only its pin builds it again. cores.toml holds the
# pins: crates/disc/tests/repo.rs checks these commits against it.
FROM gcc:16.2.0-trixie AS heavy
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake nasm pkg-config libevdev-dev libgl-dev libegl-dev libudev-dev libxi-dev libxrandr-dev \
 && rm -rf /var/lib/apt/lists/*

# Preloaded for Flycast and Dolphin, whose memory the container's small /dev/shm can't hold.
FROM gcc:16.2.0-trixie AS shim
COPY docker/flycast-shm.c /shim.c
RUN gcc -O2 -Wall -Werror -shared -fPIC -o /flycast-shm.so /shim.c

FROM heavy AS flycast
ARG FLYCAST_COMMIT=b515623c6a88a10b76417891119cbe5c02faee23
RUN git init -q /src \
 && git -C /src fetch -q --depth 1 https://github.com/flyinghead/flycast "$FLYCAST_COMMIT" \
 && git -C /src checkout -q FETCH_HEAD \
 && cd /src && export SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
 && git submodule update -q --init --recursive --depth 1 \
 && cmake -B build -DLIBRETRO=ON -DCMAKE_BUILD_TYPE=Release -DUSE_VULKAN=OFF \
 && cmake --build build -j"$(nproc)" \
 && mkdir /built && cp build/flycast_libretro.so /built/ && cp LICENSE /built/flycast.LICENSE && cd / && rm -rf /src

FROM heavy AS ppsspp
ARG PPSSPP_COMMIT=e454d4986d547aa8d6ac6a52cd858a0d49ff00c9
COPY cores/patches/ppsspp /patches-ppsspp
RUN git init -q /src \
 && git -C /src fetch -q --depth 1 https://github.com/hrydgard/ppsspp "$PPSSPP_COMMIT" \
 && git -C /src checkout -q FETCH_HEAD \
 && git -C /src apply /patches-ppsspp/*.patch \
 && cd /src && export SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
 && git submodule update -q --init --recursive --depth 1 \
 && cmake -B build -DLIBRETRO=ON -DCMAKE_BUILD_TYPE=Release \
 && cmake --build build --target ppsspp_libretro -j"$(nproc)" \
 && mkdir /built && cp build/lib/ppsspp_libretro.so /built/ && cp LICENSE.TXT /built/ppsspp.LICENSE && cd / && rm -rf /src

FROM heavy AS dolphin
ARG DOLPHIN_COMMIT=d53ba41be239378f32b449d3afb28ce0bd1baf8b
RUN git init -q /src \
 && git -C /src fetch -q --depth 1 https://github.com/libretro/dolphin "$DOLPHIN_COMMIT" \
 && git -C /src checkout -q FETCH_HEAD \
 && cd /src && export SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
 && git submodule update -q --init --recursive --depth 1 \
 && cmake -B build -DLIBRETRO=ON -DCMAKE_BUILD_TYPE=Release \
 && cmake --build build --target dolphin_libretro -j"$(nproc)" \
 && mkdir /built && cp build/dolphin_libretro.so /built/ && cp COPYING /built/dolphin.LICENSE \
 && mkdir -p /support/dolphin-emu && cp -r Data/Sys /support/dolphin-emu/ && cd / && rm -rf /src

FROM heavy AS pcsx2
ARG PCSX2_COMMIT=a28c11eaa79e4a25cc7d593d1af1c4c96d698007
RUN git init -q /src \
 && git -C /src fetch -q --depth 1 https://github.com/libretro/ps2 "$PCSX2_COMMIT" \
 && git -C /src checkout -q FETCH_HEAD \
 && cd /src && export SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" \
 && git submodule update -q --init --recursive --depth 1 \
 && cmake -B build -DLIBRETRO=ON -DCMAKE_BUILD_TYPE=Release \
 && cmake --build build --target pcsx2_libretro -j"$(nproc)" \
 && mkdir /built && cp build/bin/pcsx2_libretro.so /built/ && cp COPYING.GPLv3 /built/pcsx2.LICENSE && cd / && rm -rf /src

# GCC's own image on the same Debian, whose GCC 14 makes a much slower DOSBox Pure
# (docs/core-flags.md). It has git, make and the libraries the binary needs.
FROM gcc:16.2.0-trixie AS cores
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake xxd nasm bsdextrautils bison libpng-dev pkg-config mesa-common-dev libgl-dev libegl-dev autoconf automake libtool \
 && rm -rf /var/lib/apt/lists/*
# rgbds (MIT) assembles SameBoy's boot ROMs from its source; trixie doesn't package it.
ARG RGBDS_COMMIT=f7b8207322aa9e3714ef0d98d01989f320103026
RUN git init -q /rgbds \
 && git -C /rgbds fetch -q --depth 1 https://github.com/gbdev/rgbds "$RGBDS_COMMIT" \
 && git -C /rgbds checkout -q FETCH_HEAD \
 && cmake -S /rgbds -B /rgbds/build -DCMAKE_BUILD_TYPE=Release >/dev/null \
 && cmake --build /rgbds/build -j"$(nproc)" \
 && cmake --install /rgbds/build >/dev/null && rm -rf /rgbds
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
RUN picture-disc cores build --out /cores --jobs "$(nproc)" --patches /patches --tests /tests --skip mame --skip mame_samcoupe --skip mame_boards --skip flycast --skip ppsspp --skip dolphin --skip pcsx2
COPY --from=flycast /built /built-flycast
RUN picture-disc cores adopt flycast /built-flycast/flycast_libretro.so --licence /built-flycast/flycast.LICENSE --out /cores --patches /patches && rm -rf /built-flycast
COPY --from=ppsspp /built /built-ppsspp
RUN picture-disc cores adopt ppsspp /built-ppsspp/ppsspp_libretro.so --licence /built-ppsspp/ppsspp.LICENSE --out /cores --patches /patches && rm -rf /built-ppsspp
COPY --from=dolphin /built /built-dolphin
RUN picture-disc cores adopt dolphin /built-dolphin/dolphin_libretro.so --licence /built-dolphin/dolphin.LICENSE --out /cores --patches /patches && rm -rf /built-dolphin
COPY --from=pcsx2 /built /built-pcsx2
RUN picture-disc cores adopt pcsx2 /built-pcsx2/pcsx2_libretro.so --licence /built-pcsx2/pcsx2.LICENSE --out /cores --patches /patches && rm -rf /built-pcsx2
COPY --from=mame /built /built
COPY --from=mame-sam /built /built-sam
COPY --from=mame-boards /built /built-boards
RUN picture-disc cores adopt mame /built/mame_libretro.so --licence /built/COPYING --out /cores --patches /patches && rm -rf /built
RUN picture-disc cores adopt mame_samcoupe /built-sam/mame_libretro.so --licence /built-sam/COPYING --out /cores --patches /patches && rm -rf /built-sam
RUN picture-disc cores adopt mame_boards /built-boards/mame_libretro.so --licence /built-boards/COPYING --out /cores --patches /patches && rm -rf /built-boards

FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends zlib1g liblzma5 ca-certificates libegl1 libegl-mesa0 libgl1-mesa-dri libopengl0 libgl1 libgles2 libxi6 libxrandr2 libsm6 libice6 libpng16-16t64 \
 && rm -rf /var/lib/apt/lists/*
# The cores' C++ library is that GCC's, newer than Debian's, and so is Flycast's OpenMP.
COPY --from=cores /usr/local/lib64/libstdc++.so.6 /usr/local/lib64/libgcc_s.so.1 /usr/local/lib64/libgomp.so.1 /usr/local/lib/
RUN ldconfig
COPY --from=cores /cores /opt/picture-disc/cores
# What a core reads beside itself (Dolphin's Sys), found as a BIOS folder is.
COPY --from=dolphin /support/dolphin-emu /opt/picture-disc/bios/dolphin-emu
COPY --from=rust /picture-disc /usr/local/bin/picture-disc
COPY --from=cores /usr/local/bin/lithogen /usr/local/bin/lithogen
COPY --from=extras /extras /opt/picture-disc/bios
COPY --from=shim /flycast-shm.so /usr/local/lib/flycast-shm.so
# The cores, and a work folder relative to the job's directory: run from the
# repo's root, that is the `work` folder .yard.toml syncs back.
ENV LD_PRELOAD=/usr/local/lib/flycast-shm.so \
    PICTURE_DISC_CORES=/opt/picture-disc/cores \
    PICTURE_DISC_BIOS=/opt/picture-disc/bios \
    PICTURE_DISC_WORK=work
