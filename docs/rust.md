# Picture Disc in Rust: design

Designed 2026-12-17 (Waybill 9624b702). Question: the owner ruled that the
whole tool moves to Rust, the libretro frontend and the scraper alike, so
that whole libraries go through fast and the tool is one language. How
does it get there without losing what the Python version makes, what does
each part become, how fast should it be, and in what order is it built?
This note settles scope and cutover, the parity test, the libretro host,
the speed work, crates and build, measurement and the build plan.

**Cut over on 2026-12-17** (task 02de7cfa): the cutover test passed ("What
the cutover test showed"), `picture-disc` is the Rust binary and the Python
version is gone. "Python", `core.py`, `scripts/parity` and the other Python
names below mean that version, last at commit 7011453; the design is kept as
it was written. `picture-disc-rs` was the binary's name until then.

It rests on [design.md](design.md) (the tool as it is),
[c64.md](c64.md)'s "Speed" sections (where a C64 capture's time goes, what
VICE's own skipping saves), [vice-patches.md](vice-patches.md) (what
patching VICE saves), [batches.md](batches.md) (places), and the system
notes ([gb.md](gb.md), [nes.md](nes.md), [zx.md](zx.md), [dos.md](dos.md)).
Numbers marked "measured" come from those notes or from the spike below;
"estimate" marks the rest.

## In short

- **One Rust binary replaces the package,** command for command, reading
  and writing the same work folder, recipes, recipe ids, take ids and PNG
  bytes. Python stayed the reference until each system's parity task passed,
  and was removed at cutover. `sheet.html` stays as it is.
- **Parity is the acceptance test:** on every system's proof set (x64sc for
  the C64), the Rust build makes the same recipe ids, take ids, PNG bytes,
  reports (timing aside) and fixture picks as Python at the same commit.
  The runner version stays 1, because the frames don't change.
- **One core a process,** as now: a child per dump, the same binary, with
  today's limits. Callbacks are plain `extern "C"` functions over one
  process-wide host; the perf interface VICE calls 320 times a frame is a
  function returning 0.
- **Speed comes from three places,** in this order: native pickers (a C64
  dump from a median 32.6 s of CPU to about 11 s, estimate), VICE's silent
  SID (about 6.5 s, estimate), and keys fed straight into VICE's keyboard
  matrix so a walk runs once (about 4.5 s, estimate). The VIC-II fetch log
  comes after, for reading text right rather than for speed.
- **A patched core says so in its recipe** (`core_patches`, only when there
  are any), and only patches that change frames count against the pin, so a
  pure patch leaves every capture made before it publishable and verifiable.
- **Few crates, each for a reason,** and system zlib for the PNGs: the spike
  showed flate2's zlib backend writes Python's PNG bytes and miniz_oxide
  doesn't. glibc, dynamically linked, since cores are dlopen'd.
- **Fourteen tasks,** listed in "Build plan", the host first, then the
  formats and the pixels, the pad systems, the C64, the rest, the patches
  that keep frames, cutover, then the patches that change them.

## The owner's rulings (2026-12-17)

1. **The whole tool moves to Rust:** the libretro frontend and the scraper
   (capture, pickers, batch). "I don't mind redoing everything." One
   language, not Python plus Rust; Python is retired once Rust matches it.
   Raw speed is the goal.
2. **The C64 stays on `vice_x64sc`** (decision 1c14d0c2, closed).
   `vice_x64` stays opt-in only (`--core vice_x64`, a work folder of its
   own).
3. **The contact sheet's page** (`crates/disc/src/sheet.html`) is not part of
   the speed work and may stay HTML.

## 1. Scope and cutover

### What each part becomes

Every command keeps its name, flags, exit codes and files. The table says
what changes in the port.

| Python | Rust | What changes |
|---|---|---|
| `core.py` | `crates/retro` | Simpler: no `ctypes` declarations (the `size_t` trap that broke every fceumm restore can't happen), no callback objects to keep alive |
| `run.py` (the child, `supervise`, `again`, recipes) | `disc::run` | The child is the same binary (`picture-disc child`, a job as JSON on stdin, the report on stdout), not `python3 -m picturedisc.run` |
| `frames.py` | `disc::pixels` | Pixels as `u32` buffers, not lists of ints; the 65,536-entry lookup table becomes shifts |
| `pick.py`, `probe.py`, `play.py`, `takes.py` | `disc::pick`, `probe`, `play`, `takes` | As is, behind a `Machine` trait (below) |
| `walk.py`, `zx.py`, `dos.py`, `images.py` | `disc::walk`, `zx`, `dos`, `images` | As is |
| `systems.py`, `cores.py` | `disc::systems`, `cores` | As is; `cores.toml` gains each core's patches |
| `lists.py`, `library.py`, `batch.py` | `disc::lists`, `library`, `batch` | Workers wait on child processes from threads; no other change |
| `sheet.py` + `sheet.html` | `disc::sheet` | The page is the same file, built into the binary (`include_str!`) |
| `verdicts.py`, `publish.py`, `takedowns.py`, `verify.py` | the same names | As is |
| `cli.py`, `picture-disc` | `clap`, the binary | Same commands |
| `scripts/build-cores` | `picture-disc cores build`, `cores check` | Applies the patches `cores.toml` lists for a core and records them |
| `scripts/check-verdicts` | `picture-disc verdicts replay` | `make check` runs it on the work folder, as now |
| `scripts/check-repo` | a Rust test in `crates/disc/tests/` | Same rules, plus `Cargo.lock` |
| `scripts/record-fixtures` | `picture-disc dev record-fixtures` | A hidden `dev` command, with `dev purity` and `dev bench` |
| `scripts/library-run` | stays a shell script | Runs the binary |
| `tests/fakecore.py`, `c64prog.py`, `diskimages.py`, `zxsnap.py`, `pngread.py` | test helpers in Rust | The fake core implements `Machine`; the 6502 assembler and disk image builders port as is |

**Dropped:** the `ctypes` layer and its quirks, `make check`'s
`compileall`, the Python package and tests (at cutover), and, since VICE's
whole-state patch (d646ccf3), the C64's second run on the pinned core
(`run.again`, `may_drift` for new captures). **One small change of behaviour:** `sheet --sample N
--seed S` draws its sample with the binary's own generator, so a seed names
another sample than Python's; the sheet's `# sheet:` line already lists the
dumps shown, so nothing depends on drawing the same one again.

**Unchanged:** the work folder and every format in it, recipes and recipe
ids, take ids, the PNG writer's bytes, the credit chunk, the verdict and
index formats, masters' files, Liner Notes' contract (below), `sheet.html`,
`tests/roms/` and `tests/fixtures/` (their format, recorded by Rust after
cutover), and `cores.toml`'s pins.

### Liner Notes' contract

Liner Notes reads Picture Disc's output only through masters and `publish
--own` (`linernotes/frames.py`, `masters.py`, read 2026-12-17): index format
1's header and columns, the manifest's `sha256` column, verdict format 1
(system, sha1, kind, take, verdict, reason, ref, day), `frames/<system>/
<sha1>/<take>.png`, the PNG signature and size, the credit line, Liner
Notes' system ids (`zxspectrum` for `zx`), the `NOT-FOR-UPLOAD` marker, the
reason words (`corrections.FRAME_REASONS` is `takes.REASONS`' list) and the
issue forms' field ids. Masters holds no frames yet. The port keeps every
one of these byte for byte; task d664c3f5's done line checks it with
`press check-masters`.

### How the two lived side by side

Until the cutover:

- **One repository, one work folder.** The Cargo workspace sits at the
  repo's root beside `picturedisc/` (layout in section 5). Until cutover the
  binary is `picture-disc-rs`, and `./picture-disc` still runs Python (this
  note names commands as they are after cutover). Both
  read and write the same work folder, so a batch can stop under one and
  go on under the other.
- **Same runner version.** `RUNNER` stays 1: it says a recipe gives the
  same frames, which parity proves. A report gains one field, `host`
  (`"python"` or `"rust 0.x"`), outside the recipe, so costs can be told
  apart without changing a recipe id.
- **Per system.** A system's library runs move to Rust once its parity task
  is done (pick 2026-12-17 on 9624b702: Python finishes the runs already
  queued, the C64 library run on hoarfrost among them; a run started after
  parity uses Rust).
- **No Rust feature Python lacks** before cutover, except the speed work
  that keeps frames (the silent SID). Anything that changes picks waits
  until Python is gone, so parity stays a clean yes or no.

### The cutover test

Passed on 2026-12-17: "What the cutover test showed" has each part's numbers.

Cutover (task 02de7cfa) happens when all of these hold at one commit:

1. Every system's proof set (section 2) captured by both gives the same
   recipe ids, take ids, PNG bytes and reports, timing fields aside.
2. Every fixture in `tests/fixtures/` replays to the picks and takes
   `tests/test_pick.py` expects.
3. A submission shared by Python verifies under Rust, and the other way.
4. `publish` into a scratch masters writes the same files byte for byte.
5. Every Python test case has a Rust test that checks the same thing (a
   table, [rust-tests.md](rust-tests.md), lists them by name).
6. 200 random dumps per system from a copy of the finished library runs'
   work folders capture again under Rust to the same reports (never from
   `/scratch/picture-disc/library/` or `library-pads/` while a run holds
   them).

Then `picture-disc` runs the Rust binary, the place image and
`library-run` drop Python, and `picturedisc/`, the Python tests and
`scripts/parity` are removed in the same change.

## 2. Parity

### The reference

The Python version at the same commit is the reference, run on the same
machine the same day. Parity compares two work folders filled from the same
dumps, one by each.

| Must be equal | May differ |
|---|---|
| Recipe and recipe id (canonical JSON bytes) | `cpu`, `wall`, `peak_mb`, `limits` in a report |
| Take ids, frames, kinds, ranks, scores, facts, reasons | `host` |
| PNG bytes | The order of keys in a report (compared parsed) |
| Every other report field (walks, lines, timeline, `state`, `again`, errors) | `runs.tsv`'s time, CPU, wall, memory and byte counts |
| The `--timeline` fixture a capture writes, value for value | |
| `submissions/`, `contributed/`, `refused.tsv`, publish's output | |

`scripts/parity` (Python, from task 2b48034a, removed at cutover) runs both
on a list of dumps into two work folders and prints every difference, by
dump and field. It runs on the desktop under `LOWPRIO_HERE=1 lowprio`, or on
a place for the larger sets.

### Proof sets

| System | Core | Proof set |
|---|---|---|
| GB, GBC | gambatte | `tests/roms` (Libbet, µCity) and the owner's 21 dumps of ad48b0ad ([gb.md](gb.md)) |
| NES | fceumm | `tests/roms` (Thwaite, Nova) and the owner's 12 of ad48b0ad ([nes.md](nes.md)) |
| C64 | vice_x64sc | The made-up games (`c64-hop`, `c64-hopcut`) and the 59 walk games, California Games as its three sides ([c64.md](c64.md)) |
| ZX | fuse | `tests/roms` (One-Way, 666, Snake, Snake's `.z80`) and [zx.md](zx.md)'s set |
| DOS | dosbox_pure | `tests/roms`' seven games and [dos.md](dos.md)'s set |

The owner's dumps never leave this machine or rime; a set is named by sha1
in `tests/proof/<system>.txt` (sha1s only, no names or paths) and found
through a scan's `hashes.jsonl`.

### Tests and fixtures

- **Fixtures replay as they are.** A fixture holds every sample's measures
  and signature and every answer the core gave the pickers (probes, pokes,
  looks); `pick.replay` decides the picks from it with no core. The Rust
  pickers get the same replay through the `Oracle` trait, so the 18
  fixtures test the Rust pickers from the first day, before any live core
  agrees.
- **Unit tests port module by module,** each Python test case to a Rust test
  of the same name in the same module's tests (382 today). Tests that need
  cores (`test_cores.py`, `test_capture.py`, `test_run.py`, `test_c64.py`
  and the live parts of the others) skip without cores, as now, and look in
  `PICTURE_DISC_CORES` or `<work>/cores`.
- **Fixtures are recorded by Python until cutover,** by Rust after. A
  fixture Rust records before cutover must equal Python's, which is part of
  each system's parity.

### Numbers that must come out the same

Picks hang on thresholds (`bg` 0.95, 20% apart), so the port keeps
Python's arithmetic, not just its formulas:

- **Counting in integers, dividing last,** in the order Python divides.
  Counts are exact, so they may be vectorised; the float arithmetic after
  them runs in Python's order, in `f64`.
- **Python's `round()`.** `round(x, n)` is correctly rounded on the exact
  binary value, half to even: in Rust, `format!("{:.n$}")` parsed back.
  The spike checked 0.0625, 0.125, 0.375, 1.0005, 0.1235 and 0.0005 against
  Python: the same. `round(x)` to an integer is `round_ties_even`, never
  `f64::round`, which takes 2.5 to 3.
- **Python's JSON text.** A small writer gives `json.dumps`' separators,
  `ensure_ascii` escapes and float `repr` (shortest round trip, exponent
  below 1e-4 and from 1e16), so files diff cleanly. Recipes hold no floats
  today; the canonical writer refuses one, so an id can't drift on a float's
  spelling.
- **Order.** Python dicts keep insertion order and some loops walk sets; the
  port walks the same order, sorting where Python sorts. Any set Python
  walks unsorted where the order matters is a bug to find in the port and
  fix in Python first, so parity holds on the fixed version.

## 3. The libretro host

### Loading cores: one core a process

The host loads one core into one process, a child per dump, as now. Not
dlopen'd copies in one process (each `.so` copied to its own path, or
`dlmopen` namespaces):

- libretro's callbacks carry no context pointer, so a core reaches its
  frontend through globals and the frontend reaches the core through its
  globals; two copies would need two sets of trampolines.
- Cores keep global state that `retro_deinit` doesn't always reset (VICE,
  DOSBox Pure's thread), so a fresh process is what makes a capture
  repeat.
- A crash, a hang or a runaway allocation costs one dump: Mesen's segfault
  in the experiment, Liquid War's states against the memory cap.
- A Rust process starts in about a millisecond (estimate), so the reason to
  reuse one is gone.

`dlopen` with `RTLD_NOW | RTLD_LOCAL`, then `retro_api_version`, the
callbacks, `retro_init`, `retro_get_system_info`, the load and the ports, in
`core.Core`'s order.

### Callbacks

- **One host a process,** reached from `extern "C"` functions through a
  process-wide cell. DOSBox Pure calls the video and input callbacks from
  its own thread, so the host is not thread-local; each callback takes a
  short lock and never calls back into the core while holding it.
- **Environment:** exactly the answers `core.py` gives today, and refuses
  the rest (recorded in `refused`, as now): `GET_CAN_DUPE`, the system,
  save and assets folders, the log and perf interfaces, the pixel format,
  core options version 0 with `SET_VARIABLES` and `GET_VARIABLE`, the
  keyboard callback, input device capabilities, disk control (the extended
  table), serialization quirks, and the calls noted and ignored. Answering
  a call Python refuses can change what a core does. One was added since:
  `GET_AUDIO_VIDEO_ENABLE` (task e2669192), which none of the cores asks
  unpatched.
- **The perf interface** is seven plain functions returning 0 or doing
  nothing, with no lock: VICE calls them about 320 times a frame, and the
  pinned answers are constants.
- **The log interface** is variadic in C. Stable Rust can't define a
  variadic function, so the log callback takes the level and the format and
  ignores the rest, which is sound for the callee on x86-64 and arm64.
- **Video:** a frame that isn't NULL is copied into a reused buffer (no
  allocation; 0.3% of a C64 capture in Python, measured), and converted
  only when the frame is read. NULL keeps the last frame, as now.
- **Input:** the pressed set is built before `retro_run` as a bitset per
  port and device, with the wiring and `pads` applied, so `input_state` is
  a lookup. Keys go through the core's keyboard callback as now, ups then
  downs, in sorted order.

### Threads, the clock and quirks

- **The pinned clock** moves to Rust as is: the core's GOT slots for `time`
  and `localtime` are found in its ELF file (a hand-written reader, as
  `core.got_slots` is) and pointed at the host's `time` and libc's `gmtime`.
  It moves only between frames, once the core's thread is quiet, and goes
  back with every restored state. VICE keeps the pin after its key patch
  (the processor port still draws on its generator).
- **`_quiet`,** waiting for DOSBox Pure's thread to finish a frame before a
  save, a restore, a key or a clock tick, keeps its rule (no CPU for 2 ms,
  at most 1 s) but reads only the core's own threads (`/proc/self/task/<tid>/
  stat` kept open, read with `pread`), not the whole process. It costs wall
  time, not CPU.
- **States:** `retro_serialize_size` and `retro_serialize` into a reused
  buffer; a state of a megabyte or more goes to an unnamed file in the run
  folder (`O_TMPFILE`, as `core.Spill`), so DOS's 11 MB states stay outside
  the address-space cap. The serialization quirks are recorded, not acted
  on, as now.
- **Disk control** and `.m3u` sets, `revive` (a reset and up to 30 s to a
  state that restores) and `reload` (restore each state as it is saved) port
  as they are. `VICERC` and the other system files are written into the run
  folder before the core loads.

### Process model for batches

- **The parent** is `picture-disc batch`: it picks the dumps, starts up to
  `--jobs` children, waits on each from a thread, writes each report whole,
  appends to `runs.tsv`, and paces each worker by its children's CPU
  (`--pace`). No async runtime.
- **A child** is `picture-disc child`, given its job as JSON on stdin. Before
  `exec` it gets its own session (`setsid`), `PR_SET_PDEATHSIG` so it dies
  with the parent, `SCHED_IDLE` and nice 19, `RLIMIT_AS` 1536 MB or the system's own and
  `RLIMIT_CPU` 120 s; the parent kills it at 180 s wall. A signal it dies of
  is classified as today (`crashed`, `cpu limit`, `killed`, `timed out`).
  Ctrl-C or SIGTERM kills every child's group and keeps no half report.
- **The C64's second run** is a second child, on a core whose patches don't
  make its states whole (`whole_states`, below). The pinned `vice_x64sc`'s
  do, so it runs once (task d646ccf3); `vice_x64` still runs twice.
- **Jobs per place:** one per hardware thread on a Switchyard place, pace 0,
  as `library-run` does (12 on hoarfrost); 4 at pace 1 on the desktop
  under `lowprio`. A Rust child is the core plus its states, under 300 MB
  for every system but DOS (estimate), so `--mem 8G` holds twelve. The caps
  stay as they are: with captures three to ten times cheaper, 120 s of CPU
  is room, not a limit.

## 4. Speed design

### Where the time goes, before and after

Per C64 dump on the desktop (measured today; the rest estimates from
vice-patches.md's counts: about 10,700 frames in the first run and 4,900 in
the second, 1.23 ms a frame):

| | CPU a dump | What VICE costs |
|---|---|---|
| Python, x64sc (median of the 59 walk games) | 32.6 s | 1.23 to 1.34 ms a frame, 35 to 45% of the dump |
| Rust, x64sc | about 11 s | the same frames, now most of the dump |
| Rust, x64sc, silent SID | about 6.5 s | about 0.85 ms a frame (30% less) |
| Rust, x64sc, silent SID, keys into the matrix (one run) | about 4.5 s (4.0 s measured, with the other VICE patches) | no second run, which added 20 to 68% to the frames |

The whole C64 library (about 13,000 dumps) goes from about 120 hours of
desktop CPU to about 16 (estimate), a few hours on a place.

### Where pixels are touched

1. **The video callback** copies a frame into a reused buffer (or keeps the
   last one on NULL). Nothing else happens on an unread frame.
2. **A sample frame** (every 6th, `run.SAMPLE`) is converted once into a
   `u32` buffer at the measures' step (every pixel, every second for frames
   640 wide or wider), and one pass over the step-2 grid gives `bg`,
   `detail`, `colours`, `diff` against the last sample's grid, and the
   signature (every 4th pixel from 2 lies on the step-2 grid). Colours are
   counted in a small open-addressed table; `diff` and `detail` are
   comparisons of neighbouring words, which the compiler vectorises. No
   per-sample allocation.
3. **Reads the pickers ask for** (glyph cells for `text`, border bars, the
   16 by 12 known-screen grid, `takes.apart`, the walker's screen text) run
   on that same buffer, on the frames that need them only.
4. **A take** is converted whole, hashed (take id) and written as a PNG
   only when kept or reported.

Target: a C64 sample (384 by 272) under 50 µs on the desktop (estimate;
task f2ecae53 measures it), so the picking is a few percent of the
emulation, as vice-patches.md expects.

### Reading memory where a core gives it

The C64 walker already reads the 64 KB of RAM (`SYSTEM_RAM`); in Rust it
reads the core's pointer in place, with no copy, between frames. The other
cores expose little (vice-patches.md, "The other pinned cores"): Fuse
nothing, gambatte RAM bank 0, fceumm the NES's 2 KB, DOSBox Pure nothing.
Exposing more (the Spectrum's screen at $4000, DOS's B800 text, gambatte's
VRAM) is a patch each, measured after cutover (task da448e8c).

### VICE patches, in order

1. **Silent SID and drawn frames only** (vice-patches.md patches 3 and 1,
   in `cores/patches/vice/`; task e2669192, done: "What the silent SID
   measured"). The host answers
   `GET_AUDIO_VIDEO_ENABLE`: video on the frames it will read (it knows
   them before each `retro_run`: sample frames, renders, the state check),
   never audio. Pure (59 of 59 games the same RAM every frame), about 30%
   of the emulation. It goes in before cutover, after the C64's parity,
   since parity still holds with it. Three patches since on top take the
   saving to 61% (vice-patches.md, "What was built on top of 0001").
2. **Keys into the matrix, one run a walk** (patch 4; task d646ccf3, done:
   "What the whole states measured"). The libretro port's key events set
   VICE's keyboard matrix at a frame's start with no queue, delay or alarm,
   a state is the core's whole memory, and the second run goes. It changes
   frames: presses land up to a frame apart. The C64 dumps already captured
   are captured again under it (the owner's ruling on 84bbbe21).
3. **The VIC-II fetch log** (patch 2; task 013bd97a). For reading the
   screen's text exactly, split screens included, not for speed. It changes
   what the walker reads, so it comes after cutover too.

The lazy VIC-II pixel pipeline (patch 5) stays out: weeks of work and real
risk to the exactness x64sc is run for.

### How a patched core is named

- **`cores.toml`** lists each core's patches in order (`patches`), each by
  its file, its sha256 and `changes_frames`: false only once a purity check
  (`dev purity`: RAM after every frame, the picture every 6th, on the walk
  set with and without fire) has shown it gives the same frames. The files
  sit in a folder per source (`cores/patches/vice/`), not per core:
  `vice_x64sc` and `vice_x64` are built from one source, and only
  `vice_x64sc` lists the patch (the silent SID saves x64 nothing, and the
  patch was never checked on x64's walk set). A patch that makes the core's
  states hold everything says `whole_states = true`, once `dev repeats` has
  shown each state repeats the run from power-on on the walk set; a capture
  whose recipe names it isn't run a second time (`cores::whole_states`).
- **`cores build`** clones the pin, applies the listed patches with `git
  apply`, stopping on a file whose sha256 isn't the listed one, builds, and
  writes the patches' names and sha256s into the build record beside the
  `.so`. `--unpatched` builds the pin alone. `cores check` says which
  patches a core was built with: a pure one missing is still at the pin
  (slower), a frame-changing one missing, or one the pin doesn't list, is
  not.
- **The recipe** gains `core_patches` (each patch's name and the first 12
  hex digits of its sha256) when the core has any, and only then, so every
  recipe made without patches keeps its id. Python writes it too, from the
  same record.
- **The pin check and `verify`** compare a core's commit and its
  frame-changing patches. A pure patch is recorded but doesn't make another
  pin: a take captured before the silent SID verifies on the patched core
  and stays publishable, and the reverse. A frame-changing patch is a new
  pin; `verify` refuses a recipe whose frame-changing patches the local
  build lacks. A patch a recipe has named is never edited: a fix to it is
  another patch on top.
- **Python beside it, until cutover.** `scripts/build-cores` applies no
  patch, so the two builds of `vice_x64sc` have the same file name and live
  in two cores folders; `PICTURE_DISC_CORES` (or `--cores`) says which a
  capture runs. Python reads the same pins, records `core_patches` when it
  is given a patched core, and runs it as before: it refuses
  `GET_AUDIO_VIDEO_ENABLE`, so the core draws and sounds every frame. Python
  and Rust are compared on the unpatched folder, since on a patched core
  Python's report lists the refused call and Rust's doesn't.
- **GPL.** VICE is GPL-2.0-or-later, and so are the patches; they live in
  `cores/patches/vice/` with a README saying so, published with the repo,
  which is the source offer for anyone who builds a core from them. No core
  ships, as before. A narrower silent SID was offered upstream
  (libretro/vice-libretro#579, 2026-12-17; vice-patches.md).

### Cheap hooks on the other cores

After cutover, each measured with a purity check before it is kept (task
da448e8c): fceumm's unused frame skip (`FCEUI_Emulate`'s `skip`, a one-line
change behind the same call; sprite 0 hits and mapper scanline counters are
what the check watches), Fuse's RAM, gambatte's VRAM and OAM, DOSBox Pure's
text buffer. None is worth it before the frontend is native: GB and NES
captures are mostly Python today.

## 5. Crates and build

### Layout

```
Cargo.toml            the workspace
Cargo.lock
crates/retro/         the libretro host: dlopen, callbacks, states, the clock, disks; the only `unsafe`
crates/disc/          everything else: library and the picture-disc binary
  src/bin/picture-disc.rs
  src/sheet.html      the contact sheet's page, built into the binary
  tests/              repo checks, fixture replays, live core tests (skipped without cores)
```

Two crates so the `unsafe` code is in one small place with its own tests;
modules inside `disc` follow the Python modules' names.

### Dependencies

The Python version used the standard library only. The Rust version allows
a short list, each pinned by `Cargo.lock`, built from crates.io with
`--locked`:

| Crate | For | Why not by hand |
|---|---|---|
| `libc` | dlopen, rlimits, `SCHED_IDLE`, `setsid`, `prctl`, signals, `O_TMPFILE` | The system calls themselves |
| `flate2` with the `zlib` feature (links the system's zlib) | PNG IDAT, zip members | PNG bytes must equal Python's, which come from zlib; the spike showed miniz_oxide's don't |
| `sha1`, `sha2` | dump hashes, take ids, `.so` sums, recipe ids | Hashing 13,000 dumps wants the CPU's SHA instructions |
| `serde`, `serde_json` (`preserve_order`, `float_roundtrip`) | reports, recipes, scripts, fixtures | Reading JSON right; writing goes through the Python-style writer (section 2) |
| `toml` | `cores.toml` | Python had `tomllib` |
| `clap` | the command line | A dozen commands and their flags |
| `ureq` (rustls on `ring`) | `lists update`, `takedown --game`, `cores build`'s CWSDPMI | Two HTTPS clients' worth of requests; no async runtime. ureq's own `rustls` feature brings aws-lc-rs, a C library built with cmake, so the build names `ring` as rustls' provider instead (task d664c3f5) |
| `xz2` (links the system's liblzma) | test fixtures' packed samples (`takes.pack`) | A fixture's bytes must equal Python's, which come from `lzma` at preset 6 on the same liblzma; checked on every fixture in tests/fixtures |
| `fancy-regex` (pure Rust, on the `regex` crate) | the walker's prompts, disk requests and the machine's own text (`disc::walk`) | walk.py reads a screen with some forty `re` patterns, six of them with lookahead the `regex` crate lacks; written by hand they would drift from Python's. Patterns without lookaround run on `regex` itself (task 044515d6) |

Not allowed without a note here: an async runtime, an image crate (the PNG
writer is 40 lines and its bytes are the contract), `rand` (sampling uses
a small generator in the code), test frameworks beyond `cargo test`, and
anything that pulls a C library other than zlib and liblzma. Zips (reading a member,
writing the stored `.dosz`) are written by hand on `flate2`, as small as
the parts `zipfile` is used for; `.dosz` bytes are compared with Python's.

### glibc, not musl

Cores are shared objects built against the system's glibc (Arch's here,
Debian trixie's on the places) and loaded with `dlopen`; a static musl
binary can't load them, and a musl binary loading a glibc `.so` mixes two
libcs. So the binary is dynamically linked against glibc and built where it
runs: here by `cargo build --release`, on a place inside its image.

### The place image

`docker/yard.Dockerfile` has a Rust stage on Debian trixie and a core stage
after it, which builds the cores with that binary (`cores build`): copy
`Cargo.toml`, `Cargo.lock` and the crates, `cargo build
--release --locked`, and copy the binary into the run stage beside the
cores (pick 2026-12-17 on 9624b702, over building it per job or on the
desktop). The image is built again when the Rust sources or the lock
change, a minute or two on hoarfrost (estimate), and each library chunk
then starts at once. The image has no Python since the cutover. Built since
2026-12-17 (task 0609ed14) on `rust:1.100.1-slim-trixie`, the desktop's
toolchain on Debian trixie: Debian's own rustc is 1.85, older than the
`slice::as_chunks` the pixel loops use (pick on 0609ed14).

### make check and CI

`make check` runs `cargo fmt --check`, `cargo clippy --all-targets -- -D
warnings`, `cargo test --release` (fixture replays, unit tests, the repo
check; live core tests skip without cores) and `picture-disc verdicts replay`
on the work folder. Heavy runs go through `LOWPRIO_HERE=1 lowprio make
check` on the desktop. `.github/workflows/check.yml` runs `make check` with
no cores on GitHub's Ubuntu runner, so a push gets the same checks as the
pre-push run. The repo check (`crates/disc/tests/repo.rs`) keeps its 64 KB
rule, with `Cargo.lock` named as an allowed text file.

## 6. Measurement

### Targets

CPU per dump on the owner's desktop (Ryzen 7 9800X3D), under `LOWPRIO_HERE=1
lowprio`, medians over the proof sets. Hoarfrost spends about 1.5 times as
much (batches.md).

| System | Today (Python) | Rust | Rust with the patches | Where today's number comes from |
|---|---|---|---|---|
| GB, GBC | about 3.6 s (5.4 to 5.8 s on hoarfrost) | 1 s | | gb.md, at 75 s boots |
| NES | about 11 s (16.9 s on hoarfrost) | 3 s | | nes.md |
| C64 | 32.6 s | 12 s | 7 s silent SID, 5 s one run | c64.md "Speed", walk59 |
| ZX | 4 to 12 s | 3 s | | zx.md |
| DOS | 25 s | 18 s | | dos.md, 90 s runs, mostly DOSBox Pure |

All Rust numbers are targets set from the estimates above. The rule behind
them: once Rust's pickers are in, the emulation should be at least 80% of a
child's CPU on every system. A system that misses it gets a profile before
it moves on.

### How each phase is measured

- **The report says where the CPU went.** `cpu.total` as now; `cpu.emulation`
  (the main thread's CPU inside `retro_run`, plus the core's own threads'
  CPU for DOSBox Pure, from their per-thread clocks), and `cpu.picking`, the
  rest. Python writes `emulation` only for `--at` runs; Rust always does.
- **Same machine, same day.** Each parity task's run of its proof set is
  also its measurement: both implementations on the desktop, then `cost
  --system S` over each work folder for medians and the 90th percentile.
  `picture-disc dev bench` times the pixel pass on fixed frames.
- **The patch tasks** report emulation per frame (as vice-patches.md's
  tables) and CPU per dump on the walk set, against the run before them.
- **The library.** The first Rust chunk on a place is compared with the
  Python chunks of the same system in its `runs.tsv` (CPU per dump, errors
  by kind).

## 7. Build plan

Each is a Waybill task under `picture-disc`, sized for a session or two,
and leaves both implementations working. Ordered by `--after` where the
order is real.

1. (2b48034a) **Build the Rust libretro host and recipe replay.** The
   workspace, `make check`, the host, the child and its limits, `capture
   --at` and `--script` on every system, recipe ids, take ids, PNG bytes;
   `scripts/parity`. Depends on nothing.
2. (aa642eef) **Port work folder formats and verify to Rust.** Every work
   folder file, the Python-style JSON writer, `take_recipe`, `capture
   --share`, `verify`. After 1.
3. (f2ecae53) **Port the pixel measures and PNG writer to Rust.** The
   sample pass, signatures, glyphs, bars, known screens, take id, PNG,
   with a bench. After 1.
4. (84cf0d80) **Port the pad pickers to Rust (GB, GBC, NES).** Probe,
   played line, pokes, takes, rules, variety, rejects, fixture replay, the
   `Machine` trait and fake core; parity on the pad proof sets. After 2
   and 3. GB, GBC and NES go first: they prove the host, the pickers and
   the formats end to end with the fewest moving parts (no keyboard, no
   core thread, no disks), they have five fixtures, and their library runs
   are next in the queue.
5. (044515d6) **Port the C64 walker to Rust.** The walk, text from RAM,
   boots, disk sets, the true-drive retry, crack intro words, the second
   run; parity on walk59. After 4.
6. (c7928dff) **Port Spectrum capture to Rust.** After 5 (the walker).
7. (bd3c3826) **Port DOS capture to Rust.** After 5.
8. (0609ed14) **Port scan, lists and batch to Rust and places.** Batch,
   retries, `runs.tsv`, `cost`, the image building the binary,
   `library-run`. After 4.
9. (d664c3f5) **Port review, publish and core builds to Rust.** Sheet,
   verdicts, publish, takedowns, `cores build` with patches. After 2.
10. (e2669192) **Patch VICE: silent SID and drawn frames only.** The
    `GET_AUDIO_VIDEO_ENABLE` answer, `core_patches`, the purity check. After
    5 and 9.
11. (02de7cfa) **Cut Picture Disc over to Rust.** The cutover test, then
    Python goes. After 6, 7, 8 and 10.
12. (d646ccf3) **Patch VICE: keys into the matrix, one run a walk.** After
    11, and the owner's ask 84bbbe21 for what it does to captured dumps.
13. (013bd97a) **Read C64 text from a VIC-II fetch log.** After 11.
14. (da448e8c) **Measure cheap speed hooks on the other cores.** After 11.

2 and 3 can go in parallel, as can 6, 7, 8 and 9 once their dependencies
are in. Each task's note says what done looks like.

## 8. Left open

- **The C64 dumps captured before the key patch** (ask 84bbbe21, pick:
  capture the whole C64 library again under it, about 16 CPU hours; a take
  whose picture comes out the same keeps its verdict by its id).
- **Picks taken on 9624b702 for the owner to look over:** the place image
  builds the binary; Python finishes the library runs already queued and a
  run started after a system's parity uses Rust.
- **`vice_x64`** ports as an opt-in alternate, as ruled; whether the
  silent SID patch is built into it too is moot, since x64 samples its SID
  fast and gains nothing from it (vice-patches.md).
- Fist II's frame 1010 state, which diverged even when restored at once, is
  settled: a state that is the core's whole memory holds a load in progress
  too, so nothing is ruled out of saving (task d646ccf3).

## What the pad port measured (2026-12-17)

Task 84cf0d80 ported the pad pickers: probe.py, play.py, pick.py's
session, pad flow, walk of the takes and fixture replay, and takes.py's
rules (`disc::probe`, `disc::play`, `disc::pick`, `disc::takes`). The
pickers ask a `pick::Oracle` for what only a core can tell (a probe, the
played line, a poke, a look); `Live` answers from a `Session` over any
`pick::Machine` (the libretro core, timed for `cpu.emulation`), `Replay`
from a fixture. `capture` with no frames named picks takes on GB, GBC and
NES; other systems still say to name frames or run `./picture-disc`.

- **Fixtures:** all 18 in tests/fixtures replay in Rust to the picks and
  takes Python recorded in them, the walked ones (ZX, DOS, C64) included,
  and pack back to the same bytes (`crates/disc/tests/pick.rs`).
- **Test ROMs:** `scripts/parity picks` runs Libbet, µCity, Thwaite, Nova
  and Thwaite on its own presses as a script, picked by both builds with
  their fixtures written: 0 of 5 differ (reports aside timing, 32 PNGs,
  the fixtures byte for byte). Three fixtures both builds write today
  differ from the checked-in ones, the same way in both: µCity's and
  Nova's keep a `landing` look no longer asked for since spare titles
  (2026-12-17), and thwaite-script's has no `width`.
- **Proof sets:** `scripts/parity run --system S` on the 33 dumps of
  `tests/proof/` (default lengths: 75 s for GB and GBC, 40 s for NES):
  0 of 33 differ (118 takes, 275 PNGs with the rejects).
- **Speed,** CPU a dump on the desktop under `LOWPRIO_HERE=1 lowprio`, the
  same day, Python then Rust:

| System | Dumps | Python median | Rust median | Rust 90th percentile | Emulation share (Rust) |
|---|---|---|---|---|---|
| GB | 10 | 2.56 s | 0.73 s | 0.94 s | 92% |
| GBC | 11 | 2.56 s | 0.89 s | 1.23 s | 93% |
| NES | 12 | 5.18 s | 1.09 s | 1.45 s | 93% |

  Under the targets (1 s and 3 s), and above the 80% emulation rule: what
  is left is the cores. Python's medians in this run are below section 6's
  3.6 s and 11 s, taken from earlier runs; on hoarfrost the proof sets
  took 5.4, 5.8 and 16.9 s.

## What the C64 port measured (2026-12-17)

Task 044515d6 ported walk.py and batch.py's walks again (`disc::walk`):
the walker, the screen's text read from RAM and checked against the
picture, prompts, the machine's own text, boots for disks and tapes VICE
would start wrong, the sides of a game on several disks, the true 1541
walk again, a DOS game's joystick walk again, a crack intro's words for
the takes, and the second run from power-on (`run::twice`, System.twice).
`capture --walk`, `batch` and `dev timeline --walk` walk; the C64 picks
takes by rule. `vice_x64` runs as the opt-in alternate it was
(`--core vice_x64`, with a live test that skips without its core). The
text reader keeps each 8 by 8 cell of the picture as a 64-bit mask, so a
place in memory is checked in a few comparisons a cell; walk.py's
`re` patterns run on `fancy-regex` (section 5).

- **Fixtures:** `scripts/parity picks c64-hop c64-hopcut` walks the
  made-up games with both builds (tests/c64prog.py, ported as a test
  helper in `crates/disc/tests/c64prog`): reports, the second run, PNGs
  and fixtures the same, and the fixtures the same as tests/fixtures'.
  The live test `pinned_cores_walk_the_made_up_c64_game` checks them
  against the fixtures too.
- **Proof set:** `scripts/parity run --walk --scripts S` on the 59 walk
  games of `tests/proof/c64.txt` (Street Rod and California Games as
  their `.m3u`, the five hand scripts of the speed trial in S): 0 of 59
  differ, reports aside timing, 78 takes, every PNG and every other work
  folder file byte for byte; the same 7 disks walked again on a true 1541,
  and the same second runs (57, all agreeing but one of Wildride's two
  takes, whose recipe says `may_drift` in both). The first run found two
  dumps apart, both one bug: Python slices `t[start:end]` to "" when a
  Y/N question sits on the first line, and the Rust slice panicked
  (Streets of London, and Mask III's walk again).
- **Speed,** CPU a dump on the desktop under `LOWPRIO_HERE=1 lowprio`, the
  same run, Python then Rust, second runs and walks again included:

| Build | Median | Mean | 90th percentile | All 59 | Emulation share |
|---|---|---|---|---|---|
| Python | 29.7 s | 32.5 s | 47.0 s | 31 min 55 s | 35 to 45% (c64.md) |
| Rust | 15.0 s | 16.1 s | 20.6 s | 15 min 47 s | 96.6% (93% at the least) |

  Twice as fast, and the walker's text reader, Python's biggest cost, is
  gone from the profile: what is left is VICE. The 12 s target (section
  6) assumed the emulation was about 11 s of the dump; on this run it is
  about 14.5 s, so the rest of the gain is the VICE patches' (tasks
  e2669192 and d646ccf3). Python's median in this run is below the 32.6 s
  of c64.md's trial on the same set.
- **Batch:** `scripts/parity batch --jobs 8 --system c64` on the same
  folder: 0 of 61 dumps differ, `runs.tsv`'s rows included; 170 s of wall
  against 399 s, 1,292 dumps an hour against 551. `scripts/library-run`
  now batches the C64 with `picture-disc-rs`.

## What the Spectrum port measured (2026-12-17)

Task c7928dff ported zx.py (`disc::zx`): `.tap` and `.tzx` blocks, the
loading screens on a tape and the watch that waits for one, the ROM font
check and what a poke changed, with the walker's Spectrum keys and the
`loading` line in the session. The Spectrum picks takes by rule in
`capture`, `batch` and `dev timeline`.

- **Fixtures:** `scripts/parity picks oneway 666 snakez80 snake` (the first
  three walked, Snake by its per-dump script): reports aside timing, PNGs
  and fixtures the same in both builds, and the fixtures the same as
  tests/fixtures'.
- **Tests:** test_zx.py's cases are in `crates/disc/tests/zx.rs`, but for
  two that mock the Python core's keyboard calls (`test_keys_and_ports`,
  `test_a_restore_lets_go_first`). Two tests run the pinned Fuse: the
  walks and Snake's script, and Snake's `.z80` made again from its tape.
- **Proof set:** `scripts/parity batch --system zx` on the 53 files of
  `tests/proof/zx.txt` (zx.md's six games, Snake's snapshot and 46 library
  dumps drawn at random over `.tzx`, `.tap`, `.z80` and `.sna`): 0 of 53
  differ, 66 takes, 177 PNGs with the rejects, `runs.tsv`'s rows included;
  11 dumps keep no take in either. GLAZX by its old hand script is the
  same too. A tape cut off inside a block's header raised an IndexError in
  Python, now read as far as it goes in both.
- **Speed,** CPU a dump on the desktop under `LOWPRIO_HERE=1 lowprio`, 120 s
  of game, the same run:

| Build | Median | Mean | 90th percentile | All 53 | Emulation share |
|---|---|---|---|---|---|
| Python | 7.25 s | 7.81 s | 10.12 s | 414 s | not recorded |
| Rust | 1.01 s | 1.47 s | 3.27 s | 78 s | 89% (71% at the least) |

  Seven times less at the median, under the 3 s target. The first run had
  the share at 75%: a profile put a fifth of the dump in the walker's
  `shown_apart`, which counted colours in a `HashMap`. It counts them in
  `pixels::Tally` now (1.19 s to 1.01 s). The 11 dumps still under 80%
  are among the cheapest, 0.3 to 0.8 s each.
- **Batch:** 14.9 s of wall at 6 jobs against 74.4 s, 12,848 dumps an hour
  against 2,565. `scripts/library-run` now batches the Spectrum with
  `picture-disc-rs`.

## What the DOS port measured (2026-12-17)

Task bd3c3826 ported the rest of dos.py and images.py (`disc::dos`,
`disc::images`): games on ISO 9660 CDs, raw tracks, cue sheets and FAT12
floppies, a big file left on disk, the drives mounted and booted, a CD
keyed by its first data track, and the screen's text read in the VGA
card's fonts (`disc::dos::text`). With the Spectrum in, every system picks
takes by rule in the Rust build, and `batch` refuses none. DOSBox Pure's
thread needed nothing new in `retro`: waiting for it to sleep, `reload`,
`revive` and the clock were there since task 2b48034a, and now have tests
on a made-up core.

- **Fixtures:** `scripts/parity picks` on the seven DOS games: reports
  aside timing, PNGs and fixtures the same in both builds, and the
  fixtures the same as tests/fixtures'.
- **Tests:** test_dos.py's cases are in `crates/disc/tests/dos.rs` and
  `retro`'s own tests, with test_library.py's DOS CDs. Live at the pin
  (`crates/disc/tests/capture.rs`): six of the walks, and `RTC.COM` from
  its folder (90-01-01 00:00:34 at frame 2400, take `a5265ed7db47d154`),
  a CD, a raw track, a floppy, a game's conf, and an 800 MB CD under the
  768 MB cap. Zmiy's walk is left to `parity picks`, for its CPU (7bb28d24).
- **Proof set:** `scripts/parity batch --system dos` on the 17 games of
  `tests/proof/dos.txt` (dos.md's): 0 of 17 differ, `runs.tsv`'s rows
  included, 34 takes. Liquid War, the `launch` error there, is the same
  started by a script naming `LWDOS.EXE` (five takes, 152 MB at the peak
  against Python's 217), though dos.md saw its walk vary between runs.
  Emeritus Pong passes the 120 s CPU limit in both builds; with the limit
  raised to 900 s they give the same take and five rejects, at 150 s of
  CPU in Rust and 170 s in Python.
- **Disk images and errors:** ten ways of starting `RTC.COM` (CD, cue in a
  folder and alone, floppy, booted floppy, conf, settings, `DOSBOX.BAT`,
  an install beside its CD, the 800 MB CD) at two frames: 0 differ. A
  program that quits at once, two programs with no way to choose, a
  folder with no program and an unreadable CD give the same errors.
  A `scan` of all of these, the proof set and the test ROMs, with
  `--system dos` and without, writes the same `hashes.jsonl` byte for
  byte.
- **Speed,** CPU a dump on the desktop under `LOWPRIO_HERE=1 lowprio`, 90 s
  of game at 5 jobs, the 15 games captured of the 17:

| Build | Median | Mean | 90th percentile | All 15 | Emulation share |
|---|---|---|---|---|---|
| Python | 33.0 s | 35.9 s | 62.5 s | 538 s | not recorded |
| Rust | 17.8 s | 20.3 s | 35.1 s | 305 s | 98% (90% at the least) |

  1.8 times less, and at the 18 s target; what is left is DOSBox Pure.
  Most of Python's extra was its pickers and the text reader: Block Drop
  goes from 12.8 s to 2.4 s, Zmiy, nearly all emulation, from 71 s to
  59 s.
- **Batch:** 125.6 s of wall at 5 jobs against 183.1 s, 487 dumps an hour
  against 334. `scripts/library-run` now batches DOS, and so every
  system, with `picture-disc-rs`.

## What the silent SID measured (2026-12-17)

Task e2669192 finished vice-patches.md's patches 1 and 3: the host answers
`GET_AUDIO_VIDEO_ENABLE` (a picture only on the frames something reads, never
sound), `cores build` applies the patch `cores.toml` lists for `vice_x64sc`,
and the recipe names it (section 4, "How a patched core is named"). Of the
pinned cores only the patched VICE makes the call, so nothing else changes.

- **Purity:** `picture-disc-rs dev purity` on the 59 walk games (the study's
  49 among them), the pin against the patched core: 59 of 59 the same over
  6,000 frames from power-on, and 59 of 59 over 4,500 with fire every 6 s.
  Compared are the RAM after every frame, the picture on every 6th, and both
  again for 60 frames from each of six states saved on the way. The states'
  own bytes do differ, in the old picture VICE keeps in them (vice-patches.md,
  "States").
- **Captures:** the same 59 walked on both cores (the hand scripts where there
  are any, walks again and second runs included): 0 of 59 reports differ but
  for timing, `core_sha256`, `core_patches` and the ids of the recipes that
  hold them; 76 takes, and every PNG the same bytes. On the pin the reports
  are also those of the build before this change, ids included.
- **Emulation,** the two cores one after the other on each game: median 1.14
  ms a frame on the pin, 0.80 patched; 30.4% saved (26.7 to 34.5%), 30.5%
  with fire.
- **CPU a dump** on the desktop under `LOWPRIO_HERE=1 lowprio`, 4 at once:

| Core | Median | Mean | 90th percentile | All 59 | Emulation, median | Emulation share |
|---|---|---|---|---|---|---|
| The pin | 15.2 s | 16.7 s | 22.4 s | 16 min 28 s | 14.7 s | 96.6% |
| Patched | 9.9 s | 11.2 s | 14.7 s | 11 min 4 s | 9.4 s | 95.1% |

  A third less for the whole set. The 7 s target (section 6) assumed 11 s of
  emulation before the patch, where this set takes 14.7; what is left is the
  second run, which the key patch (task d646ccf3) takes away.
- **Python** walks the patched core as it did the pin, at the same speed and
  with the same frames: it refuses the call. The live C64 tests pass on both.
- **Places** got it with the cutover, when `docker/yard.Dockerfile` began to
  build its cores with `cores build` (task cf403097). On rime the 59 walk
  games cost 28 min of CPU, a median of 26 s a dump, and gave the takes and
  PNG bytes of the desktop's patched core ([batches.md](batches.md), "On a
  place").

## What the whole states measured (2026-12-17)

Task d646ccf3 finished vice-patches.md's patch 4 (`vice/0005`): a key reaches
the keyboard matrix before the frame runs, a state is the core's whole memory,
and a capture on the pinned `vice_x64sc` no longer runs a second time.

- **Every restore repeats the run from power-on.** `picture-disc dev repeats`
  runs a dump twice in two processes: once straight through, and once saving a
  state every 50 frames, then restoring all of them out of order and running
  60 frames on from each. It compares the RAM after every frame and the
  picture on every 6th. On the walk set with each walk's own presses, 6,000
  frames: 59 of 59 dumps and all 7,080 states, ten of the games on a true
  1541. A core from Debian's GCC 14, as the places build theirs, repeats on
  18 of 18 dumps tried (2,160 states, before 0002 to 0004 went under it).
  The core before it fails the check: 6 of Jetpac's 30 states drift.
- **CPU a dump** on the desktop, 4 at once, the 59 walk games (hand scripts
  where there are any, walks again included), the two cores one after the
  other with the same binary:

| Core | Median | Mean | 90th percentile | Longest | All 59 | Frames emulated |
|---|---|---|---|---|---|---|
| 0001 to 0004 (two runs) | 5.7 s | 6.2 s | 10.2 s | 14.7 s | 366 s | 797,286 |
| 0001 to 0005 (one run) | 4.0 s | 4.2 s | 6.2 s | 8.9 s | 247 s | 537,056 |

  A third less, as the frames are.
- **Takes:** 78 before and 78 after, none marked `drifts`. 35 games keep theirs
  byte for byte. 24 differ, all looked at side by side: 19 show the same
  scene at another moment, and Daredevil Dennis gains three gameplay takes.
  Dirk's Escape, Zalaga and Zalagan lose their one gameplay take, and those
  three and Fire One have a moment of play for a title, where Zalagan had the
  crack's screen, Fire One its "battle over" under the game's name, and the
  other two a moment of play already. Those titles are the screen before the
  last press in a walk that found no play, so which moment it is, is chance.
- **Why Zalaga lost its take:** it moves on Z and X, not on the joystick a poke
  holds. The old core's two restores drifted apart and the picker took that for
  an answer. Poking Z and X as well found its play, but took Mr. Cool's logo
  and BMX Ninja's trainer menu for play too, and cost about a fifth more CPU;
  it is left to task 079727e1.
- **BASIC's screen is no title.** With every render repeating, a screen of
  READY and a blinking cursor no longer came out `unstable`, and Bluemoon and
  Streets of London kept it, as HesGames and many library dumps already did. A
  screen all in the machine's colours with the machine's own words on it is
  now turned down as `boot` (`Walk::machine_screen`).

## What a C64 capture's frames go on (2026-12-17)

Task 2d1270ea counted a capture's frames by what they are for and took a
median C64 dump from 9.9 s of CPU to 5.8, with walks that end early and three
more VICE patches. The frame budget, the limits and every idea's result are in
[c64-cost.md](c64-cost.md).

## What the tuned cores measured (2026-12-18)

[core-flags.md](core-flags.md): compiler flags and a profile guided build for
every core but DOSBox Pure, and GCC 16 in the place image (973b088c).

## What the pixel port measured (2026-12-17)

Task f2ecae53 ported frames.py's measures, signatures and pixel rules,
takes.py's `differ`, `apart` and `logo`, the take id and the PNG writer
(`disc::pixels`, `disc::takes`). A sample is converted once into a buffer
the `Sampler` keeps, at the measures' step; the step-2 grid gives `bg`,
`detail` and `diff` in slice comparisons the compiler vectorises, the
signature is read off the same grid (every 4th pixel from 2 lies on it),
and colours are counted in a 2^24-bit set, runs of one colour skipped 16
pixels at a time. Nothing is allocated per sample.

- **Parity:** a run with frames named and a timeline (Python's
  `run.capture(at=..., timeline=...)`, Rust's `dev timeline`) now writes a
  pixel trace in both builds (every sample's measures, its signature's digest, `differ`
  and `apart` against the sample before; the take id, glyph cells, coarse
  signature and border bars on every 120th frame and the frames named; the
  title's fixed part, `logo`, at the same samples). `scripts/parity traces`
  compares them: the 17 test games, `--at` and script replay, 34 traces, 0
  differences (31,306 samples, 1,748 looks).
- **Speed:** `picture-disc-rs dev bench` and `scripts/parity bench` time
  the same calls on the same frames (the takes those runs wrote), under
  `LOWPRIO_HERE=1 lowprio`, microseconds a call:

| Frame | Sample, Python | Sample, Rust | Text page | Screen | Take id | PNG |
|---|---|---|---|---|---|---|
| C64 384x272 (XRGB8888) | 4,747 | 34.8 (136x) | 10,297 / 31.6 | 5,499 / 31.4 | 691 / 162 | 11,918 / 1,517 |
| DOS 640x400 (halved) | 2,415 | 37.9 (64x) | 21,242 / 73.4 | 9,863 / 72.6 | 1,667 / 400 | 26,451 / 2,801 |
| GBC 160x144 (RGB565) | 1,088 | 21.4 (51x) | 2,393 / 16.0 | 1,698 / 9.1 | 181 / 36 | 2,931 / 560 |
| NES 256x240 (XRGB8888) | 3,845 | 23.1 (167x) | 5,632 / 20.5 | 4,241 / 19.6 | 433 / 96 | 8,809 / 2,041 |
| ZX 320x240 (RGB565, inner) | 2,417 | 29.6 (82x) | 5,903 / 24.7 | 3,388 / 23.1 | 522 / 121 | 6,276 / 787 |

  A sample is a conversion, the measures and the signature. The C64's,
  the target of 50 us, is 35 us: 5 us converting, 20 us measuring (7 of
  them counting colours), 9 us numbering the signature's colours. The take
  id is SHA-256 at about 2 GB/s and the PNG is zlib at level 9, both only
  on kept frames.

## What the review port showed (2026-12-17)

Task d664c3f5 ported the contact sheet's data, `verdicts import`, `check`
and the rule replay (`picture-disc-rs verdicts replay`, scripts/check-verdicts
until cutover), `publish` into masters and `--own`, `takedown --game` and
`--check`, and `scripts/build-cores` as `cores build` and `cores check`.

- **Parity:** `scripts/parity review` captures the test ROMs with Python
  once, contributes one dump from a second owner, then runs the same steps
  with each build on its own copy: three sheets, import, check, replay,
  publish four ways, `--own`, five takedowns and a takedown check, and
  Liner Notes' `press check-masters` on each masters. 151 files written by
  each, nothing differs; every step's exit code and output the same; the
  sheets' data the same (15, 0 and 2 dumps).
- **Cores:** `cores build` of the five used cores at their pins, with
  CWSDPMI, wrote a folder identical to `scripts/build-cores`' the same day
  (records, `.so` bytes, licences), and the same sha256s as the pinned set
  built the day before. `cores check` says the same as `--check`, a changed
  `.so` included. Both take about 28 s at `-j 8`: make is the work.
- **Speed:** on that work folder (15 dumps), `publish` 16 ms against 94,
  `sheet` 7 against 73, the replay 4 against 64; Python's is mostly start
  up at this size.
- **Patches:** none then. Task e2669192 settled where VICE's go (section 4,
  "How a patched core is named"); compare with Python's build-cores under
  `--unpatched`.
- **Not the same by design:** the sheet's sample draws (`--sample`) from
  its own generator, not Python's `random`; the takedown log's titles fold
  case as lower case does plus the folds it lacks (ß, ς and the like),
  near `str.casefold` but not proven the same for every script.

## What the batch port measured (2026-12-17)

Task 0609ed14 ported `scan` (library.py's walk, `hashes.jsonl`, zips, cue
sheets by their first data track, DOS games, the games on several disks),
`lists update` (libretro-database over HTTPS, blob shas, DOS.dat's
programs), `batch` and `cost` (`disc::library`, `disc::images`,
`disc::lists`, `disc::batch`). A batch's workers are threads that each
wait on one child, so a child dies with the thread that started it and
never outlives the batch; SIGINT and SIGTERM kill every child's group and
keep no half report. `batch` captured GB, GBC and NES then, and refused other
systems' dumps until their pickers were in. The place image builds the
binary, and `scripts/library-run` runs `picture-disc-rs` for GB, GBC and
NES.

- **Scan:** both builds scanning the test ROMs, a made-up library (sides of
  a game, copies, a cue with its tracks, zips with none, two or a DOS game,
  unreadable files) and rime's GB, GBC and NES folders (2,111 dumps) write
  the same `hashes.jsonl` byte for byte and say the same, by system and
  with `--each`. Scanning is the network's: 14 s for the three
  folders over SMB in either build. `side_of` agrees with Python's regex on
  30,870 made-up names.
- **Lists:** `lists update` from GitHub into empty work folders wrote the
  same 11 lists byte for byte and the same lines, and both said "0
  fetched" the second time.
- **Batch:** `scripts/parity batch` over the 33 proof dumps and the four pad
  test ROMs, both builds with the same kept lists: 0 of 37 dumps differ
  (reports timing aside, every PNG, `hashes.jsonl`, `lists/`) and runs.tsv's
  rows agree but for time, CPU, wall, memory and bytes written, at 1, 4, 8
  and 16 jobs. A Rust batch stopped by SIGINT 4 s in exited 130 with 18
  dumps done and nothing half written; run again, it captured the other 19
  and none twice, and the folder still equalled Python's.
- **Throughput** on the desktop, the same 37 dumps, pace 0, under
  `LOWPRIO_HERE=1 lowprio`, Python then Rust:

| Jobs | Wall, Python | Wall, Rust | CPU, Python | CPU, Rust | Dumps a CPU hour, Python | Dumps a CPU hour, Rust |
|---|---|---|---|---|---|---|
| 1 | 137.9 s | 33.8 s | 135.5 s | 33.5 s | 983 | 3,981 |
| 4 | 35.9 s | 8.7 s | 137.3 s | 33.4 s | 970 | 3,985 |
| 8 | 22.4 s | 5.4 s | 161.5 s | 37.7 s | 825 | 3,533 |
| 16 | 20.6 s | 4.5 s | 248.9 s | 55.2 s | 535 | 2,411 |

  Four times less CPU at every width; past 8 jobs the desktop's SMT
  siblings share cores, and 37 dumps are too few for 16 jobs to fill.
- **On a place:** the image builds on rime in about three minutes the first
  time (the Rust stage 30 s of it). The GB proof set batched there by
  `picture-disc-rs` (6 jobs) took 14.2 s of CPU and 2.8 s; its 10 dumps'
  takes and 64 PNGs are the desktop's byte for byte, the recipes differing
  only in `core_sha256` (Debian's GCC builds gambatte), as Python's place
  runs do. Two chunks of library-run's own command on rime's GB folder (10
  dumps each, 36 s of CPU) ran on `picture-disc-rs`, the second resuming
  from the first's `work/`.

## What the cutover test showed (2026-12-17)

Task 02de7cfa ran "The cutover test" (section 1) on the desktop with the
pinned, unpatched cores, both builds at 0690f9c. The proof sets, the
submissions and the publish steps were then run again by the cutover's own
binary against the last Python (7011453), and nothing differed there either.

1. **Proof sets:** 0 of 163 dumps differ, in recipe ids, take ids, PNG bytes
   or reports. The C64's were run again in full, since c7928dff had made
   `walk::shown_apart` faster.

| Set | Dumps | CPU, Python | CPU, Rust | |
|---|---|---|---|---|
| GB, GBC, NES | 33 | 138 s | 35 s | 4.0 times less |
| C64, the 59 walk games | 59 | 2,330 s | 1,085 s | 2.1 |
| Spectrum | 53 | 464 s | 86 s | 5.4 |
| DOS, with Liquid War | 18 | 532 s | 326 s | 1.6 |

2. **Fixtures:** all 18 replay to the picks and takes `tests/test_pick.py`
   expected, and both builds recorded the same 18 again. Rust's own are in
   tests/fixtures now. Three differ from the ones before, as both builds'
   did: µCity's and Nova's lose a `landing` look no longer asked for, and
   thwaite-script's gains its `width`.
3. **Submissions:** 14 shared by each build from the test ROMs and verified
   by the other, with the same files and answers (`scripts/parity verify`).
4. **Publish:** 151 files written by each build (sheets, verdicts, four
   publishes into scratch masters, `--own`, takedowns), none differs
   (`scripts/parity review`). Beside it, every file of the live library's
   work folder that day was read and written back by both: 17,145 files,
   9,584 recipe ids among them, none differs.
5. **Tests:** each of the 384 Python tests has a Rust one
   ([rust-tests.md](rust-tests.md)).
6. **Random library dumps,** captured by both builds: 0 of 1,120 differ. 200
   a system (the Spectrum's are 225 files), but 100 folders for DOS, where a
   dump that runs costs a minute of CPU for the two builds together. They
   hold 95 DOS games: 53 ran, 32 need a script to say what starts them and
   10 stopped at once, and both builds reported those the same.

| Sample | Dumps | CPU, Python | CPU, Rust | |
|---|---|---|---|---|
| GB | 200 | 620 s | 183 s | 3.4 times less |
| GBC | 200 | 707 s | 278 s | 2.5 |
| NES | 200 | 1,252 s | 256 s | 4.9 |
| C64 | 200 | 8,199 s | 3,198 s | 2.6 |
| Spectrum | 225 | 2,064 s | 432 s | 4.8 |
| DOS | 95 | 2,245 s | 1,206 s | 1.9 |

**Against the live C64 library run,** whose reports Python wrote on hoarfrost
(d24f7c4, its own build of the same pinned core): 172 of the 200 are the same
but for costs, `core_sha256` and the recipe ids that hold it. The other 28
are all disks whose first walk got stuck and whose second, on a true 1541,
died there: it runs 240 s of game time, and Python on that processor needs
more than the child's 120 s of CPU for it (the first walk alone cost a median
of 69 s on the dumps where the second failed, 48 s where it ran). With the
second walk stopped the same way here, all 28 reports come out as the
library's. So the two agree, and the library is the poorer for it: 1,536 of
its 9,592 C64 reports then had lost their second walk, which in this sample
reached other takes for 7 disks of 28. Rust ran both walks inside the cap
here (task 2a6124e6 captures those disks again once the run is over).

## What the spike showed (2026-12-17)

A 200-line Rust host in `/tmp/pd-rust-spike` (deleted after) loaded
gambatte built at its pin, answered the environment as `core.py` does with
µCity's recipe options, ran to frames 600 and 1200, and wrote each frame's
take id and PNG:

- **Take ids equal Python's** (`ad74be654350d971`, `60bfd5334c0a47ce`,
  from `capture --at 600 --at 1200`), so the frame counting, the RGB565
  conversion and the id agree.
- **PNG bytes equal Python's** with flate2's zlib backend, linked to this
  machine's zlib 1.4 (Python's runtime zlib is the same library). With
  miniz_oxide the PNGs were valid but other bytes, so the zlib backend is a
  rule, and parity checks it on every place (Debian trixie's zlib 1.3.1 gave
  the same PNGs as Arch's under Python, batches.md).
- **1,200 frames in 0.065 s,** 54 µs a frame including the copies, the two
  conversions and the PNGs (one run, not under `lowprio`). Python's report
  for the same 1,200 frames counts 0.244 s as emulation, timed around
  `retro_run`, which includes its `ctypes` callbacks: on gambatte most of
  what Python calls emulation is its own callback path.
- **Rust's fixed-precision formatting rounds as Python's `round(x, n)`** on
  every value tried; `f64::round` doesn't (above).

## Sources

- [design.md](design.md), [c64.md](c64.md) ("Speed", "VICE's own frame
  skipping"), [vice-patches.md](vice-patches.md), [batches.md](batches.md),
  [gb.md](gb.md), [nes.md](nes.md), [zx.md](zx.md), [dos.md](dos.md),
  [picking.md](picking.md), [publishing.md](publishing.md),
  [review.md](review.md), [setup.md](setup.md), read 2026-12-17.
- The Python package at 11b162f: `core.py` (environment answers, perf and
  log interfaces, `_quiet`, the clock), `run.py` (`RUNNER`, `recipe_id`,
  `take_recipe`, `again`, limits), `frames.py` (conversion, take id, PNG),
  `pick.py` (`fixture`, `replay`), the fixtures' format.
- Liner Notes' `docs/design/masters.md` sections 6 and 7, `linernotes/
  frames.py`, `masters.py` and `corrections.py`, read 2026-12-17, for what
  it reads from Picture Disc.
