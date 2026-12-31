# Setting up Picture Disc and its cores

## Building Picture Disc

You need Rust ([rustup](https://rustup.rs), a stable toolchain, 1.88 or
later), a C compiler, `pkg-config`, and zlib's and liblzma's headers
(`zlib1g-dev` and `liblzma-dev` on Debian and Ubuntu, `zlib` and `xz` on
Arch). Linux only. From a checkout:

```
./picture-disc --help
```

`./picture-disc` is a short script: it has Cargo build whatever changed
since last time (a minute or so the first time), then runs the binary, so
it always runs the checkout's own code. To have `picture-disc` on your PATH
instead, as it is today:

```
cargo install --locked --path crates/disc
```

The binary needs nothing beside it: the pins, the contact sheet's page and
the rest are built into it. Only `cores build` reads the checkout, for the
patches in `cores/patches`.

On the owner's desktop the first build goes through `LOWPRIO_HERE=1 lowprio
cargo build --release --locked`, like any heavy job.

## Cores

Picture Disc runs games through libretro cores, and it ships none. You build
or fetch your own, and you are responsible for the cores you run, for any
system ROMs built into them and for the games you capture. Run it on games
you own.

## Which core each system uses

Each core is pinned to one commit in [`cores/cores.toml`](../cores/cores.toml),
so a frame can be made again exactly: every capture's recipe records the
core's commit and the sha256 of its `.so`.

| System | Core | Commit | Licence | Source |
|---|---|---|---|---|
| GB, GBC (`gb`, `gbc`) | gambatte | `c29be25` (2026-12-15) | GPL-2.0-only | https://github.com/libretro/gambatte-libretro |
| NES (`nes`) | fceumm | `fb919fb` (2026-11-22) | GPL-2.0-or-later | https://github.com/libretro/libretro-fceumm |
| C64 (`c64`) | vice_x64sc | `cd72607` (2026-12-14) | GPL-2.0-or-later | https://github.com/libretro/vice-libretro |
| ZX Spectrum (`zx`) | fuse | `17dc553` (2026-12-02) | GPL-3.0-only | https://github.com/libretro/fuse-libretro |
| DOS (`dos`) | dosbox_pure | `3436241` (2026-12-05) | GPL-2.0-or-later | https://github.com/schellingb/dosbox-pure (the author's GitHub mirror: codeberg answered 504 for hours on 2026-12-30) |
| 32X (`32x`) | jgenesis, with a patch | `0c8b052` (2026-12-24) | GPL-3.0-only | https://github.com/jsgroth/jgenesis |

`vice_x64`, VICE's fast C64 built from the same commit (`make EMUTYPE=x64`), is
pinned too but runs a dump only when named: `capture --core vice_x64` or `batch
--core vice_x64`, into a work folder of its own, since reports are kept by dump,
not by core. It isn't cycle exact, so some pictures come out otherwise
([c64.md](c64.md), "Speed"). `cores build vice_x64` builds it.

`cores.toml` has the full commits, the build command for each and notes.
Some cores carry a machine's own ROMs inside them: vice_x64sc holds the
C64's KERNAL, BASIC and character ROMs, fuse the Spectrum's, and jgenesis the
32X's three boot ROMs. That is a matter between you and whoever holds those
ROMs' rights.

## Building them

You need `git`, `make` and a C and C++ compiler (`gcc` and `g++`, or
`build-essential` on Debian and Ubuntu); `jgenesis` needs `cargo` too. Then,
from the repo:

```
./picture-disc cores build
```

It fetches each core a system runs at its pinned commit (only that commit,
no history), applies the patches `cores.toml` lists for it, builds it with
the core's own makefile and the compiler flags `cores.toml` adds, and leaves
three files per core in the cores folder:

- `<core>_libretro.so`, the core
- `<core>_libretro.LICENSE`, its licence
- `<core>_libretro.json`, the build record: repo, commit, licence, the
  `.so`'s sha256, the compiler, the day, the patches, the flags and the
  games it was trained on

The cores folder is `--out DIR`, else `PICTURE_DISC_CORES`, else `cores/`
in the work folder (`PICTURE_DISC_WORK`, by default
`~/.local/share/picture-disc`): the same folder `picture-disc capture`
reads. Name cores to build only those, or the ones no system runs yet
(`cores build fuse dosbox_pure`). `--jobs N` sets `make -j`
(default 4), and `--build DIR` keeps the source trees instead of removing
them.

With `dosbox_pure` it also fetches CWSDPMI release 7, the DPMI host DJGPP
games load, from DJGPP's own site (`csdpmi7b.zip`) or, when that is down, a
mirror of it, checks it against the
hashes pinned in `crates/disc/src/cores.rs`, and leaves
`CWSDPMI.EXE` and its terms, `CWSDPMI.DOC`, in the cores folder. The runner
adds it to a DJGPP game that came without it ([dos.md](dos.md)). Its source
is at https://www.delorie.com/pub/djgpp/current/v2misc/csdpmi7s.zip.
`--no-cwsdpmi` builds `dosbox_pure` without it, and `cores build cwsdpmi`
fetches it alone.

Each core but DOSBox Pure is built twice: once to count what it spends its
time on while it runs the repository's own test games, and once arranged by
those counts, which makes it 9 to 25% faster with the same frames
([core-flags.md](core-flags.md)). That takes GCC. With another compiler, or
when the time matters more, `--untuned` builds each core once with its
makefile's own flags. A newer GCC matters most to DOSBox Pure: 14 makes it a
third slower than 16. `--tests DIR` says where the test games are when the
binary has left its checkout.

A build is a heavy job. Give it idle priority on a machine you're using:
on the owner's desktop that is `LOWPRIO_HERE=1 lowprio ./picture-disc cores build`
(a plain `lowprio` from this repo runs on a Switchyard place,
[batches.md](batches.md)). With eight
jobs on a Ryzen 7 9800X3D the five cores a system runs took about two and a
quarter minutes (measured 2026-12-18); with four jobs and `--untuned`, under
a minute (2026-12-15).

`sameboy`, the second Game Boy core, assembles its own boot ROMs as it
builds: it needs `rgbds` and `hexdump` on the machine.

To see what you have:

```
./picture-disc cores check
```

It says, for each pinned core, whether the folder's copy was built at its
pin with its patches, at another commit, or came from elsewhere, and whether
CWSDPMI is there, and fails when a core a system runs isn't at its pin or
CWSDPMI is missing. A core at its pin without `cores.toml`'s compiler flags
gives the same frames, only slower, so it says that and doesn't fail.

### The patched VICE

`cores.toml` lists a patch for `vice_x64sc` that leaves out the sound and the
frames a capture never reads, and changes no frame it does
([vice-patches.md](vice-patches.md)); `cores build` applies it, and `cores
build --unpatched` leaves it out. Captures say which they ran (`core_patches`
in the recipe), and takes from either verify and publish against the other.
Both make a file of the same name, so keep the unpatched one, when you want
it, in a cores folder of its own (`--out DIR`).

## Using cores from elsewhere

`picture-disc capture --cores DIR` (or `PICTURE_DISC_CORES`) takes any
folder of `<core>_libretro.so` files: RetroArch's own cores, libretro's
nightly builds, a distribution's package. They work, with two catches:

- With no build record beside it, a core's commit is unknown, and the
  recipe says so (`core_commit` is null). Its sha256 and version string
  (most cores put a short commit in it, as gambatte's
  `v0.5.0-netlink c29be25`) are still recorded.
- Another commit can give other frames. Frames meant for publishing, or for
  checking someone else's, come from cores built at the pins.

A core that forbids commercial use is pinned only where the owner approved
it, for capture alone (2026-12-28): `neocd`, `cap32`, `potator`,
`picodrive` and `snes9x`, each marked `LicenseRef-noncommercial` in
`cores/cores.toml`. `snes9x` also runs the Sufami
Turbo. Check that your own use allows them before running those systems. Genesis Plus GX is never pinned or built here.

## Does the build matter?

Not for the frames, as far as tested. On 2026-12-15 gambatte and fceumm
were built at their pins twice: on the owner's desktop (Arch Linux, gcc 16)
and in a clean `debian:trixie-slim` container (gcc 14). The `.so` files
differ, but all four test ROMs gave the same frames at five points from
power-on through pressing Start into play, and the same timeline of
measures. A second desktop build in another folder gave byte-identical
`.so` files, so one toolchain makes one build. `make test` checks those frames whenever the cores folder holds
gambatte and fceumm built at their pins (`crates/disc/tests/capture.rs`).

So a recipe keys on the core's commit. Its `.so` sha256 is recorded too,
for the day two builds of one commit are found to disagree.

## Moving a pin

1. Change `commit` and `committed` in `cores/cores.toml`.
2. `./picture-disc cores build <core>`, then `make test`.
3. If the pinned frames in `crates/disc/tests/capture.rs` changed, look at them
   before updating the ids: new frames mean the core's emulation changed,
   and every take captured under the old pin has a recipe that names it.
