# Tuned core builds

How the cores are compiled, what each choice was measured to give, and what
keeps a faster core the same machine. Task 973b088c, 2026-12-18.

A capture spends 91 to 98% of its CPU inside the core, so how the core is
compiled is most of what a build setting can change. Whole captures of the
proof sets (`tests/proof/`, 157 dumps that give a report) with default
settings, four at once on a Ryzen 7 9800X3D:

| System | Core | Desktop before (median, mean) | after | Saved | Place image before | after | Saved |
|---|---|---|---|---|---|---|---|
| GB | gambatte | 0.73, 0.71 s | 0.66, 0.63 s | 11% | 0.76, 0.75 s | 0.66, 0.64 s | 15% |
| GBC | gambatte | 0.88, 0.90 s | 0.78, 0.81 s | 9% | 0.91, 0.92 s | 0.79, 0.82 s | 11% |
| NES | fceumm | 1.09, 1.16 s | 0.89, 0.97 s | 16% | 1.13, 1.20 s | 0.89, 0.98 s | 19% |
| ZX | fuse | 0.95, 1.27 s | 0.86, 1.16 s | 9% | 1.01, 1.33 s | 0.88, 1.16 s | 13% |
| C64 | vice_x64sc | 8.04, 9.01 s | 6.08, 6.76 s | 25% | 8.11, 9.10 s | 5.96, 6.63 s | 27% |
| DOS | dosbox_pure | 18.98, 24.54 s | the same | 0% | 30.24, 34.07 s | 20.38, 25.27 s | 26% |

"Saved" is of the whole set's CPU. The two builds ran interleaved under the
same binary. The desktop has GCC 16.2. The place image had Debian's GCC 14.2
before and has GCC 16.2 after ([below](#the-compiler)); its cores ran here too,
not on a place.

Every take, every other field of the reports and all 774 PNGs are the same,
byte for byte, across all of these. What differs is the timing, the core's
sha256 and the recipe id made from it, and for VICE the size of a saved state,
which is the core's own memory.

## What a core is built with

`cores/cores.toml` gives each core but DOSBox Pure `flags`, added after the
makefile's own so they win, and games to `train` on:

- **`-flto=auto` with a profile** is where the gain is. Neither does as much
  alone (below).
- **`-fvisibility=hidden` and `-fno-semantic-interposition`** say nothing
  outside replaces the core's own functions, so they can be inlined. The
  `retro_*` calls stay exported: the cores mark them, or their link scripts
  list them.
- **`-O3`**, which VICE's and Fuse's makefiles had already.
- **`-ffp-contract=off`** keeps a multiply and an add two roundings, so a
  compiler allowed to use FMA can't change a number. `-ffast-math` is never
  used.
- **`-fprofile-exclude-files=libretro-wholestate.c`** for `vice_x64sc`:
  `0005-whole-states.patch` puts the core's whole memory back, GCC's counters
  with it, and its own copying was being counted halfway through. That left a
  list of counters pointing into memory since given back, and the core went
  round it forever. The file isn't counted, so the counters are whole on both
  sides of a restore.

`vice_x64`, which runs only when named, gets VICE's flags too: 21% less on the
56 C64 dumps, with the same memory and pictures.

## Training

`cores build` makes such a core three steps long:

1. It builds the core with `-fprofile-generate`.
2. It runs the games in `train` on it, the repository's own test ROMs
   (`tests/roms/`, and the two C64 programs it makes itself), for a fixed
   number of frames under fixed presses (`crates/disc/src/train.rs`).
3. It builds it again by the counts, runs the same games, and stops unless the
   memory after every frame and every picture are what the first build gave.

The run isn't a capture on purpose: a change to a picking rule must not change
the cores a pin builds. `-fprofile-partial-training` keeps code the training
never reached as fast as it would have been, and not small, since a few
homebrew games reach little of a machine.

**DOSBox Pure isn't trained,** though it would save 8% of a DOS dump. It runs
the PC on a thread of its own and paces it by the real clock, so how far the PC
gets before it is paused differs from run to run by a few milliseconds, and
the counts with it. Six trainings gave two different cores, with the same
frames, and one pin has to give one core. Without a profile no flag moved it by
more than the noise, so it keeps its makefile's.

**The owner's games don't train better.** VICE, gambatte, fceumm, Fuse and
DOSBox Pure were also trained on half of the proof sets and timed on the other
half: 26 against 23% for VICE, 11 against 10 for GBC, 8 against 10 for GB, 21
against 19 for NES, 5 against 9 for ZX, 7 against 6 for DOS. That is the noise
of these runs, give or take a few points. So nothing in the repository or in
any core comes from a commercial game.

## One build from one pin

The same compiler gives the same `.so` each time, whatever folder it builds
in and whatever `--jobs` is: the four trained cores came out byte for byte the
same from eight builds on the desktop, six of them three at once, and from two
in the place image. GCC reads only its own version's counts, so
the training runs where the core is built, in the place image too
(`docker/yard.Dockerfile`), and no counts are kept.

The build record holds `flags` and `train`. `cores check` holds a core to its
commit and its patches as before, since those decide the frames, and says
`not with its compiler flags (the same frames, slower)` of one built with
others. A take made on either verifies on the other. `cores build --untuned`
leaves flags and training out.

## What was tried

CPU saved inside the core against the makefile's flags, over all the games
timed (4 to 12 a system, fire pressed every 6 s). A few points either way is
noise, and the DOS column is here for the day its counts repeat. The two rows
trained without LTO and with `x86-64-v3` come from an
earlier round, trained on whole captures of the same test games, except
VICE's. Every build in the table gave the same memory after every frame and
the same pictures.

| Build | VICE | GB | GBC | NES | ZX | DOS |
|---|---|---|---|---|---|---|
| `-O3`, hidden, LTO, no profile | 9 | -9 to -25 | -9 to -25 | 11 | 0 to 2 | 1 |
| `-O2`, profile, no LTO | 10 | 11 | 9 | 12 | 4 | 5 |
| `-O2`, profile, LTO | 23 | 10 | 10 | 19 | 9 | 6 |
| **`-O3`, profile, LTO** | **25** | **11** | **10** | **19** | **7** | **9** |
| the same, `-march=x86-64-v3` | 25 | 13 | 11 | 14 | 9 | 13 |
| clang 23 | -34 to -49 | 8 | 9 | 16 | -21 | -2 |

- **`-march=x86-64-v3`** is the most the desktop (Zen 5), rime (Zen 2) and
  hoarfrost (Zen 3) share. It gave gambatte a point or two and cost fceumm
  five, so no core is built with it.
- **clang** without a profile for VICE, with one and LTO for the rest. VICE's
  and Fuse's main loops are one function of thousands of lines, where its
  code is a third to a half slower.
- **`-fno-plt`**, and hidden visibility by itself: 0 to 2%.
- **Leaving out stack protection** (`-fno-stack-protector`,
  `-fcf-protection=none`): nothing.
- **`-O2` against `-O3`** with a profile: the same but for DOS, where `-O3` is
  worth three points.

The link warns of three types or functions declared two ways in VICE
(`struct sound_s`, `sampler_get_sample`) and DOSBox Pure (`enum STRING_OP`).
They are there without LTO too, only unseen, and change no frame.

## The compiler

Debian trixie's GCC 14.2 makes a much slower DOSBox Pure than GCC 16.2, from
the same source and flags: 31% more CPU over four games, up to 48%, for 7% more
instructions. No flag or profile closed the gap (27 to 38% behind in every
build tried), so the place image builds the cores on GCC's own image,
`gcc:16.2.0-trixie`, and takes its `libstdc++` along. The other cores gain a
few points from it. It gives the same frames as GCC 14.2 and as the desktop's.

## The binary's own settings

What is left of a dump is Picture Disc's: pixels, hashes, picking, PNGs. The
pads and the Spectrum, tuned cores on both sides:

| Build | Saved of the whole dump | Build time |
|---|---|---|
| Thin LTO | 0% | 17 s, from 15 |
| Full LTO, one codegen unit | 0.5 to 0.8% | 51 s |
| `target-cpu=x86-64-v3` | 0.5 to 1.5% | 15 s |
| Both of the last two | 1.3 to 1.9% | 52 s |

`Cargo.toml` stays as it was: every build would be three times as long, and a
contributor's older processor couldn't run the result. The place image sets
both, since it is built once and then runs whole libraries.
