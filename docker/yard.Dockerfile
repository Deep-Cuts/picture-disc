# The environment Picture Disc's jobs run in on a Switchyard place (.yard.toml,
# docs/batches.md "On a place"): Python and the cores built at their pins. No
# Picture Disc code is in it; the run mounts the synced tree at /src.
#
# Switchyard builds it again when this file or a file it copies changes. The
# cores are built from the pins alone (cores.toml, build-cores and cores.py),
# so a new pin builds them again and other code changes don't; CWSDPMI comes
# in a later step from dos.py's pin, a few seconds when dos.py changes.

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

FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends python3 make \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /cores /opt/picture-disc/cores
# The cores, and a work folder relative to the job's directory: run from the
# repo's root, that is the `work` folder .yard.toml syncs back.
ENV PICTURE_DISC_CORES=/opt/picture-disc/cores \
    PICTURE_DISC_WORK=work \
    PYTHONDONTWRITEBYTECODE=1
