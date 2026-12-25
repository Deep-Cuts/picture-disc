# Picture Disc: design

Designed 2026-12-15. Question: many old games have no title screen or
gameplay picture anywhere. Can one public suite run those games headless,
pick good frames by rule, keep a few different takes of each game, and
publish them with credit, so that anyone (Liner Notes first) can use them,
without ever handing out a game, a BIOS or a key? This note says what the
suite makes, what it refuses to touch, where each part lives, how takes are
picked and judged, who runs captures, how the frames are published and taken
down, how Liner Notes uses them, and how to build it in small steps.

It starts from Liner Notes' [Local title and gameplay
capture](https://github.com/Deep-Cuts/liner-notes/blob/main/docs/design/local-capture.md)
(`docs/design/local-capture.md` in Deep-Cuts/liner-notes, designed
2026-12-14), which designed the runner and the pickers for one server and
tested them. That note's runner, pickers, cores and costs carry over here; this
note says what changes when the captures are made once and shared. It also
leans on that repo's `dump-backed-catalogue.md` (verified dump hashes) and
`corrections.md` (the shared corrections list), and fits beside
`shared-data.md` (the monthly data pack, Deep-Cuts/pressings), which another
session is designing in parallel.

Numbers marked "measured" come from the 2026-12-14 experiment in
local-capture.md (four freely licensed homebrew ROMs, libretro cores from the
buildbot, a stdlib Python frontend, on the owner's desktop) or from files read
on 2026-12-15 (named in place). Numbers marked "snapshot" come from the copy of
rime's database local-capture.md used. Numbers marked "estimate" are
estimates. No game of the owner's was run and rime was not touched. Nothing
here is code.

**Since 2026-12-17 the tool is one Rust binary** (the owner's ruling,
Waybill 9624b702), which reads and writes the same work folder, recipes and
takes as the Python package it replaced. How it got there and against what
test: [rust.md](rust.md). What follows was designed and first built in
Python; a module it names (`walk`, `takes`) is the Rust one of that name in
`crates/disc`, and the costs measured before 2026-12-17 are the Python
build's.

## In short

- **One suite, shared frames.** Picture Disc runs a game headless from a
  verified dump, picks a title screen and gameplay frames by rule, and
  publishes them keyed by the dump's sha1. Emulation is deterministic, so
  one dump gives the same frame on every machine, and anyone with the same
  file can check a frame by making it again. This reverses local-capture.md's
  "never uploaded or shared" (recorded decision).
- **Never in any repo:** ROMs, BIOS files, decryption keys, or links or
  instructions for getting games. No system whose games need the console's
  keys (Switch, 3DS, Wii U, PS3 and the like). Tests run on freely licensed
  homebrew ROMs kept with their licences (recorded decisions).
- **The code here, the frames in masters.** `Deep-Cuts/picture-disc` holds
  the code (MIT) and nothing it makes. Reviewed frames, the verdicts and the
  takedown log live in the private `Deep-Cuts/masters`, and reach the public
  only inside a Liner Notes pressing, as fair use (section 10, revised
  2026-12-16). A takedown on pictures can't reach the code.
- **Up to six takes per dump:** one or two titles and up to four gameplay
  frames, ranked by local-capture.md's scores, spread out by a variety rule,
  each with a stable id (a hash of its pixels). Bad takes are rejected by
  rules with a named reason; people mark the rest through an issue form that
  the owner turns into a verdict line, corrections-style (recommendation).
- **Only listed dumps are published.** A frame goes out only when its sha1
  is in a public dump list: No-Intro, Redump, TOSEC, MAME or libretro's
  homebrew list. The lists name 3,512 C64, 70,447 ZX Spectrum and 9,227 Apple
  II files (measured, 2026-12-15).
- **The owner runs the captures,** on this desktop against his library read
  from rime, under `lowprio`. Contributed takes come later and count only
  once reproduced from the same hash (recommendation).
- **Liner Notes stops planning to run cores.** It gets frames through the
  monthly data pack, after the library's own pictures and before
  libretro-thumbnails' small copies, and gets them for games you don't have
  too. Its "A picture is wrong" hides a frame at once and reports it here
  (recommendation).
- **Thirteen phases,** ten filed under `picture-disc` and three that stay in
  `liner-notes` (listed at the end).

## Recorded decisions

Made by the owner on 2026-12-15 before this design; recorded here so later
phases don't reopen them.

1. **Capture moves out of Liner Notes into Picture Disc,** and captures are
   shared. local-capture.md's "never uploaded or shared" no longer holds.
2. **Frames are keyed by the verified dump's hash** (sha1 of the file the
   dump list names), because emulation is deterministic.
3. **Never in any repo:** ROMs, BIOS files, decryption keys, or links or
   instructions for getting games. The README says to run it on games you
   own and nothing more. Tests use freely licensed homebrew ROMs kept with
   their licences.
4. **No systems that need decryption keys** (Switch, 3DS, Wii U, PS3 and
   similar): circumventing a console's encryption is what sank yuzu. **No
   current-generation systems,** ever.
5. **No cores ship, ever** (owner, 2026-12-15; this replaces "GPL cores may
   ship"). The deliverable is frames. A setup guide names the core and
   commit each system uses and where to get or build it, and says that
   whoever runs captures is responsible for the cores, any system ROMs
   inside them and the games they run. A recipe pins the core's commit and
   `.so` hash, so frames can be made again without anyone shipping a core.
6. **Frames are published apart from the code,** in their own repo or
   release, so a takedown on pictures can't take down the code. There is a
   takedown process, and a frame taken down stays out of every later
   publish. (Since 2026-12-16 that place is masters and the pressings made
   from it, section 10.)
7. **Every frame carries a credit line:** captured by Picture Disc from a
   verified dump; the game belongs to its publisher.
8. **Captured frames are the preferred shared pictures** for Liner Notes'
   monthly data pack (Deep-Cuts/pressings). libretro-thumbnails' small copies
   are used only where no capture exists.
9. **Neutral naming, no trademarks:** no console maker's or game's name in
   the project's name, commands or files.

## 1. What it makes

| Kind | What it is | Matches |
|---|---|---|
| `title` | The title screen as the game shows it before you press Start | libretro's `Named_Titles` |
| `snap` | A frame of play, the game's own or its attract demo | libretro's `Named_Snaps` |

Box art is never captured.

A **dump** is one file a public dump list names, by its sha1: a cartridge
image, a tape or disk image, a disc's first data track (as Liner Notes' `dumps`
table keys discs: libretro-database's Redump DATs give one track a disc, its
first data track, so a PC Engine CD's Track 02 after the audio warning; built
2026-12-16 for DOS CDs, [dos.md](dos.md)). A zipped file is hashed by its one game member, as
Liner Notes' `cartridge.py` does, with its limits (96 MB a file, 64 MB a zip
member). A **take** is one picked frame of one kind from one dump.

Each take is the core's frame at native size, uncropped (Game Boy 160x144,
NES 256x240 with overscan kept), as an indexed PNG when it has 256 colours or
fewer, exactly as local-capture.md section 6 settled: 1.0 to 3.3 KB for
titles and 0.95 to 2.3 KB for gameplay (measured). Original Game Boy greys
are snapped to libretro's ffffff aaaaaa 555555 000000.

## 2. The rules it keeps

These are in the README in plain words, and the code enforces what it can.

- **No games, BIOS or keys in any repo.** `make check` fails on any file
  under the repo bigger than 64 KB outside `tests/roms/`, and on any file
  with a ROM, disk, tape, BIOS or archive extension outside it
  (`crates/disc/tests/repo.rs`). `.md` is also a Mega Drive extension, so a `.md`
  file passes only as text with no NUL byte in it (phase 1).
- **Test ROMs** live in `tests/roms/<name>/`, each with its `LICENSE`, a
  `SOURCE` file (upstream repository, tag, sha1) and, for GPL ones, the
  source archive of that tag, since the GPL asks for the source beside the
  binary. The four from the experiment: Libbet and the Magic Floor 0.08
  (zlib, 32 KB), µCity 1.3 (GPL-3, 128 KB), Thwaite 0.04 (GPL-3, 24 KB),
  Nova the Squirrel 1.0.6a (GPL-3, 256 KB) (sizes measured from their GitHub
  releases, 2026-12-15). GitHub reports no licence for µCity's repository;
  phase 1 read its `readme.rst` and `gpl-3.0.txt`: the game is GPL-3.0 or
  later, its graphics and music CC BY-SA 4.0. Nova the Squirrel's code is
  GPL-3.0 or later but its README puts the assets under CC BY-NC-SA 4.0
  (not to be sold), which a test fixture can live with. Each `SOURCE` says
  so.
- **No links to games.** The README, docs and issue forms never say where
  to get a game, a BIOS or a key. An issue that does is closed and edited.
- **Excluded systems:** anything whose games are encrypted with console keys
  (Switch, 3DS, Wii U, PS3, Vita, Xbox 360, and the Wii, whose emulator
  carries its common key), and every current-generation machine. The
  excluded list is in `crates/disc/src/systems.rs` and a test keeps it out of
  the core table.
- **BIOS-backed systems** (PlayStation, Saturn, Amiga) can be captured only
  by someone who supplies their own BIOS to their own runner. The BIOS never
  enters a repo, a release or a recipe; the recipe records its sha1 so a
  verifier knows which one to use.
- **Neutral names.** The command is
  `picture-disc`, systems are short neutral ids (`gb`, `gbc`, `nes`, `zx`,
  `c64`, `dos`), never trademarks in file or command names.

## 3. Repository layout

Revised 2026-12-16: the code here, everything it makes for publishing in
masters (Liner Notes' `docs/design/masters.md`).

| Repo | Holds | Licence |
|---|---|---|
| `Deep-Cuts/picture-disc` | The code, tests with homebrew ROMs, the pinned core list and build script, this design | MIT |
| `Deep-Cuts/masters` (private) | Everything a pressing is made from; for Picture Disc: the reviewed frames, their manifest, the verdicts and the takedown log (sections 10 and 11) | Text: CC0 when it ships. Frames: no licence |

Why apart: GitHub answers a DMCA notice by disabling the named repository,
so pictures sharing a repository with the code put the code at risk. Why
private: a file committed to a public repository stays reachable in its
history until the history is rewritten; masters' history is nobody's but
the owner's, and the public sees a frame only inside a pressing, which a
takedown can replace the same day.

### The code repo

```
Cargo.toml, Cargo.lock   the workspace (rust.md, "Crates and build")
picture-disc   the command from a checkout: builds what changed, then runs it
crates/retro/  the libretro host: cores loaded, callbacks, controls, save states, the pinned clock; the only `unsafe`
crates/disc/   everything else, a library and the `picture-disc` binary
  src/run.rs       the child process: one dump, one recipe, a JSON report on stdout
  src/pixels.rs    frame to 0xRRGGBB, the per-sample measures, pixel hash, PNG writer with the credit chunk
  src/pick.rs      runs the lines of play, asks the core for probes, pokes and renders; pick/decide.rs decides the takes,
                   pick/search.rs looks for play behind menus,
                   pick/advance.rs presses through them for a search (formulas.md), pick/replay.rs decides again from a fixture
  src/probe.rs     the title's Start probe and its still-run fallback; the title on a walk
  src/play.rs      the pad's reactive input policy
  src/walk.rs      the walker (C64, ZX Spectrum, DOS): presses through crack intros, loaders, setup questions and menus
  src/zx.rs        the Spectrum's tapes, loading screens and text check (ROM font and own fonts)
  src/dos.rs       a DOS game's files, its hash and what starts it; dos/text.rs the BIOS-font text check
  src/images.rs    the files on a DOS game's CD and floppy images; src/zip.rs the zips
  src/takes.rs     candidates, scores, the rules (judge) and their reasons
  src/verdicts.rs  the verdict list, and the rules run again over its takes
  src/systems.rs   system ids, cores, pinned options, extensions, excluded systems
  src/cores.rs     the pinned cores: building them, and the build record beside each
  src/lists.rs     dump lists: read the DATs (dat.rs), sha1 to (system, list)
  src/library.rs   scan a folder: hash files, zip members and DOS games, match the lists
  src/batch.rs     capture what's missing, paced by CPU time, resumable
  src/sheet.rs     the contact sheet (static HTML, its page in sheet.html)
  src/publish.rs   copy the reviewed takes into masters with the manifest and verdicts; refuse what may not go in
  src/takedowns.rs masters' takedown log, and every dump of a game a notice names
  src/verify.rs    a capture's submission; reproduce a submitted take from the same hash
  src/cli.rs       `picture-disc <command>`
  src/dev.rs       hidden `dev` commands: fixtures recorded, pixels timed, two builds of a core compared
  tests/           the rest of the tests: fixtures replayed, made-up cores and games, live cores, the no-games rule
cores/
  cores.toml     each core: systems, repo, pinned commit, licence, build command, patches; none ships
  patches/       the patches, under each core's own licence
scripts/library-run  a whole library folder batched on a place, in chunks (batches.md)
docker/yard.Dockerfile  the image a place runs
tests/
  roms/<name>/   homebrew ROM, LICENSE, SOURCE, source archive when GPL
  fixtures/      sampled timelines from test runs, for the pickers (`dev record-fixtures`)
  scripts/       per-dump scripts the tests run
  proof/         the sha1s each system's captures are checked on
docs/design.md     this design
docs/setup.md      how to build the tool, which core each system uses, and how to build or bring one
docs/review.md     how to review takes on the contact sheet, or on a phone
docs/suggestions.md  how an agent fills the review page first, its guide, and how often it agreed with the owner
docs/picking.md    what picking and judging takes built and measured (phases 3 and 4)
docs/batches.md    what batches built and measured (phase 5)
docs/c64.md        the C64 walker and what it reached
docs/zx.md         the ZX Spectrum: tapes, loading screens, keys, and what it reached (phase 9)
docs/dos.md        DOS: files, hash, start, setup questions, text, and what it reached (phase 11)
docs/gb.md         the Game Boy and Color: boot, probe, titles, and what the owner's set showed
docs/nes.md        the NES: headers and lists, text titles, and what the owner's set showed
docs/publishing.md how frames go into masters, what keeps a take out, takedowns (phase 7, 54c190ed)
docs/rust.md       the move to Rust: the host, speed, the crates, what each port measured
docs/vice-patches.md  what patching VICE saves
```

Few crates, each with its reason ([rust.md](rust.md), "Dependencies").

### The command

`picture-disc`, or `./picture-disc` from a checkout, which builds what
changed first ([setup.md](setup.md)):

| Command | What it does |
|---|---|
| `lists update` | Fetch the dump lists (section 9) when their blob hash changed |
| `capture FILE...` | Capture one or more files into the work folder |
| `scan DIR --system S` | Hash a library folder, match the lists, say what's missing |
| `batch DIR --system S` | Capture everything `scan` says is missing, paced, resumable |
| `sheet --system S [--sample N]` | Write a contact sheet of takes to review |
| `verdicts import FILE` | Read the verdicts a contact sheet saved |
| `verdicts check FILE...` | Check verdict lists: they parse, one line a take, a file's own system (added in phase 6) |
| `publish --repo DIR` | Copy the reviewed takes into masters with the manifest and verdicts; `--own --out DIR` writes a folder for your own Liner Notes |
| `takedown --game G --system S --ref R` | `withdrawn.tsv` lines for every dump of a game; `--check FILE` checks a log (added in phase 7) |
| `capture --share FILE` | Capture, then write a submission of the kept takes (added in phase 12) |
| `verify SUBMISSION --by LOGIN` | Reproduce a contributed take from your own copy |
| `cost [--system S]` | What the batches cost so far, from `runs.tsv` (added in phase 5) |
| `verdicts replay` | The rules run again over every take with a verdict (`make check`) |
| `cores build [CORE...]`, `cores check` | Build the pinned cores, or say which are built at their pins (section 5) |

`--cores DIR` (or `PICTURE_DISC_CORES`) names a folder of cores, so a
RetroArch install's own cores work, including the non-commercial ones the
suite never ships. The work folder is `PICTURE_DISC_WORK`, by default
`~/.local/share/picture-disc`; on the owner's desktop `/scratch/picture-disc`,
since it is slow to rebuild and may go untouched for weeks.

### The work folder

```
lists/<list>/<DAT>.tsv      the sha1s each DAT names, under the blob sha it was read at
hashes.jsonl                every library file scanned: path, size, time, its dump's sha1
takes/<system>/<sha1[:2]>/<sha1>.json   one report per dump: recipe, timeline measures,
                                        candidates, takes, rule verdicts, cpu, error, tries, list
frames/<system>/<sha1>/<take>.png    the takes kept, and the rejects reported
scripts/<system>/<sha1>.json  a hand-written script a batch captures that dump with
screens/<system>.tsv        known bad screens, read by capture (made again from `boot` marks)
verdicts.tsv                the owner's own verdicts, before publish writes them into masters
sheet-<system>.html         the contact sheet, frames named by relative path (phase 6)
runs.tsv                    one line per attempt, for cost and retries
submissions/<system>-<sha1>.json   what `capture --share` wrote, to paste into the form (phase 12)
refused.tsv                 the takes the last publish left out, and why
contributed/<system>/<sha1>.json   takes a contributor sent that verify made again (phase 12)
```

Phase 5 changed two lines of this plan: `lists/` keeps only the sha1s
of each DAT, not the DAT (no game name is copied out of a list, so none is
kept either), and `hashes.jsonl` and `scripts/` are new.

Frames are rendered again from the timeline by running to them, as in
local-capture.md section 5, so the work folder keeps measures and chosen
frames, not every frame.

## 4. The runner

As local-capture.md section 2, with the package renamed and two changes.

- **A libretro frontend of its own** (`crates/retro`): answer the
  environment calls that matter (pixel format, system and save directories,
  option values, `GET_CAN_DUPE`, core options version 0), refuse the rest,
  no audio, RetroPad input from a set of pressed buttons, save and restore
  states.
- **One child process per dump,** never a core in the calling process:
  `SCHED_IDLE` and nice 19 in the child, `RLIMIT_AS` 768 MB and
  `RLIMIT_CPU` 120 s, a 180 s wall-clock timeout then `SIGKILL`, a fresh
  temporary folder as working, system and save directory, the ROM handed
  over as data. Mesen segfaulted in the experiment and took only its own
  process down (measured). The states a line keeps, one a second, go to an
  unnamed temporary file once they are a megabyte or more (`retro::Spill`):
  Liquid War's 11 MB DOSBox states (675 MB in 90 s) had run it out of the
  cap (2026-12-16).
- **Pinned options per system,** in `disc::systems`: fceumm overscan 0 and 0
  (256x240), gambatte colourisation off, hardware mode Auto and its boot
  ROM option off (the core's default is on; with an empty system folder it
  finds none anyway, but the recipe should say so).

The changes:

- **A recipe names everything that decides the frames:** runner version,
  core, core commit, sha256 of the core's `.so`, pinned options, input
  policy and its version, boot and play lengths, and the sha1 of any BIOS
  the user supplied. Its id is the first 12 hex digits of the sha256 of its
  canonical JSON. Every take says which recipe made it. Phase 1 records the
  core's own version string (gambatte gives `v0.5.0-netlink c29be25`) and
  every option the core declared with the value in effect, not only the
  pinned ones. Phase 2 added `core_commit`, read from the build record
  `cores build` leaves beside the `.so` (null for a core from
  anywhere else), and 2026-12-17 `core_patches`, the patches a core was
  built with, only when it has any ([rust.md](rust.md), "How a patched core
  is named").
- **Every run checks its save states.** The child saves a state halfway
  through, and after the run restores it and runs 60 frames again,
  holding what the run held on each of them (a script's or the walker's
  presses): the frame must match (`state.repeats` in the report). It held on all four
  test ROMs with gambatte and fceumm (measured). A capture that picks
  (phase 3) renders its picks by restoring the nearest state and running
  to them with the line's own buttons, and `state.repeats` says whether
  every rendered pick matched its sample's signature (all did on the four
  test ROMs).
- **A take is checked for repeatability.** The timeline records each
  sample's grid signature; rendering a chosen frame by running to it again
  must give the same signature, or the take is rejected as `unstable`. The
  experiment's three NES cores agreed to the frame (measured); a Game Boy
  game with a real-time clock may not, and a frame nobody can make again
  can't be verified, so it doesn't go out.

## 5. Cores

| System | Core | Licence | Pinned in `cores/cores.toml` | Measured (one minute of game, one core) |
|---|---|---|---|---|
| GB, GBC | gambatte | GPL-2.0-only | `c29be25` | 0.13 to 0.18 s |
| NES | fceumm | GPL-2.0-or-later | `fb919fb` | 0.37 to 0.50 s |
| ZX Spectrum | Fuse | GPL-3.0-only | `17dc553` | 1.5 to 2 s CPU (2026-12-15, homebrew) |
| C64 | vice_x64sc (carries Commodore's ROMs) | GPL-2.0-or-later | `cd72607` | about 6 s CPU a game with a minute of play (2026-12-15) |
| DOS | DOSBox Pure | GPL-2.0-or-later | `3436241` (Codeberg, where it moved) | about 17 s CPU, 8 to 65 s for a 90 s walk (2026-12-15, freeware) |
| SNES, Mega Drive | Snes9x, Genesis Plus GX, PicoDrive | non-commercial | never: bring your own | not measured |
| Neo Geo | Geolith (sets made `.neo` by lithogen) | BSD-3-Clause | `b165a0d` | 12 to 14 s CPU a game, 74 s when play is searched for (2026-12-23, docs/neogeo.md) |
| Amiga | PUAE (Kickstart 1.3 and 3.1 supplied) | GPL-2.0-or-later | `cf9ae8b` | about 300 s CPU a game with its search (2026-12-23, docs/amiga.md) |
| Apple II | AppleWin (carries the Apple II's ROMs) | GPL-2.0-or-later | `21727fe` | about 64 s CPU a game (2026-12-23, docs/apple2.md) |
| Arcade (MAME 0.78 sets), Sega 32X | MAME 2003, FinalBurn Neo, PicoDrive | non-commercial | never | not measured |

Decided: **Picture Disc publishes no binaries at all.**
`picture-disc cores build` clones each GPL core at its pinned commit and builds it
on the capturing machine (under `lowprio` on the owner's desktop). The
people who capture build or fetch their own cores by the setup guide, and
consumers get frames, not cores. Some cores carry a machine's own ROMs
(vice_x64sc carries the C64's KERNAL, BASIC and character ROMs); that is a
matter for whoever runs it, which is one more reason nothing here ships a
core.

Determinism across machines rests on the same core giving the same frames.
The recipe pins the commit and records the `.so` hash. Phase 2 built
gambatte and fceumm twice (the desktop's gcc 16 and a clean Debian trixie
container's gcc 14): the `.so` files differ, but the four test ROMs gave the
same frames at five points from power-on into play, pressing Start, and the
same timeline (measured 2026-12-15). One toolchain makes byte-identical
builds in different folders. So the commit is the key; the `.so` hash
stays in the recipe for the day two builds of one commit disagree, and
`crates/disc/tests/capture.rs` checks the frames whenever pinned cores are present.
`docs/setup.md` is the setup guide.

More consoles (SNES through bsnes, GPL-3; Mega Drive through BlastEm, GPL-3;
Master System and Game Gear, PC Engine, Atari 2600, GBA through mGBA, MPL-2.0)
wait for a later phase and their own measurements (estimate: each has a
libretro core under a licence that allows shipping).

## 6. Picking the frames

Built in phase 3 (2912d22a) from local-capture.md sections 4 and 5, with the
changes below. `disc::pick` runs the lines of play and asks the core what the
pickers need, `probe` finds the title, `takes` holds the candidates
and scores, `play` the pad policy. A capture with no `--at` keeps up to
two titles and four gameplay takes (section 7, phase 4).

- **Measures** on samples every 6th frame, on a grid of every second pixel:
  `bg` (share of the most common colour), `detail` (neighbouring cells that
  differ), `colours`, `diff` (cells changed since the last sample; past the noise of
  a dithered system, [n64.md](n64.md)).
- **Screens are compared by a signature:** the colour at every 4th pixel
  each way, starting 2 pixels in (NES 64x60, GB 40x36, C64 96x68), its
  colours numbered in the order the run meets them. Starting half a step in
  puts the points inside the consoles' 8 by 8 tiles: on tile corners
  (every 8th pixel from 0) Thwaite's Start, from a page of text to a menu,
  changed 3% of the screen and the probe missed it; inside them it changed
  11% (measured).
- **The title** by a Start probe: boot 40 s untouched (75 s on a Game
  Boy, [gb.md](gb.md)) with a state every second, try Start from each
  state, and the first second where Start leads somewhere the untouched
  boot never goes is the title (8% apart from the boot then, 15% from all
  it shows later). The
  still-run fallback when Start never acts. On a Game Boy, whose title
  is often behind a menu of languages, the menus are pressed through too and
  up to eight titles kept ([missing-pictures.md](missing-pictures.md), causes 9 and 11).
- **Gameplay** from the attract demo and from 45 s of a reactive policy (A,
  A, Start through still screens; walk and jump while it moves): not blank,
  no fade on either side, 30% or more away from the title, the title's
  fixed logo gone (under 70% of its cells), moving in half the surrounding
  samples. A still fallback for puzzles and board games. A Game Boy game whose
  takes show no play is searched for it, from saved states ([gb.md](gb.md)). The title's fixed
  part is the cells that keep its colour through 3 s of the title's own
  screen (forward from the title frame up to a cut or a blank, then back
  for the rest), less its most common colour.
- **A frame of play answers the pad** (new). On a line with input (the
  played line, a walk, a script) a candidate counts only after a poke: from
  the state a second or more before it, hold Right up to its frame, then
  Left from the same state, and the two frames must differ in some pixel
  (a crosshair is a few pixels, so not the signature). A title, a story
  page, a cutscene or a paused game runs the same either way. Candidates
  are poked best first; a failed poke rules out the candidates within a
  second of it, and a line gets at most 24 pokes. Attract demo frames are
  taken as they are: no input made them.
- **The policy presses Start only on a frozen screen** (changed). Still
  means the screen went nowhere over one second and two and stood frozen
  in half the samples of those two seconds, and a round stops as soon as
  the screen answers an A. Thwaite's night sky changes under 3% a second
  while missiles creep down it, and the plain 3% rule paused it every few
  seconds (measured).
- Score: colours (up to 12) 35%, detail against the title's 35%, motion 20%,
  coverage 10%.

### Walks and scripts

A walk or a script has no untouched boot to probe: its presses are fixed
before picking starts. Play is found first: the earliest moving sample, one
and three seconds after each press is let go, that answers a poke. The title
is then the screen in the second before a press that left it (the screen
with nothing pressed from that press on differs by 8% or more):

- **Consoles: the first screen a press left,** since they open on their
  title. Thwaite replayed as a script picked the same title as its probe.
- **Computers: the last screen left before play,** since their dumps often
  open on a crack intro, and the walker reaches play through it (recorded
  rule: never keep a crack intro as a title; a title that reads as one is
  turned down as `wrong`, [c64.md](c64.md)). A menu between the title and
  play is picked instead of the title this way; review catches it.
- **A walk that never reaches play** stopped on a screen it couldn't get
  past, most likely an animated title: the title is the screen before its
  last press, and there is no gameplay. This is how the walker's open
  question (play or an animated title?) is settled: an animated title
  moves, but it ignores the pad.

### Results on the test ROMs

What phase 3 picked on the four test ROMs, and what it gets wrong, is in
[picking.md](picking.md).

## 7. Several takes per game

### How many

Recommendation: **up to six takes per dump: one or two titles and up to four
gameplay frames.**

- **Titles: the probe's pick, plus one alternative** when another candidate
  differs from it in 20% of the grid or more (the still-run fallback's pick,
  or a later title screen). A blinking PRESS START gives two near-identical
  frames, and the variety rule keeps only one.
- **Gameplay: up to four,** which fills the wall of whole screens on Liner
  Notes' Gatefold band without repeating one shot.

Most dumps will have three to five (estimate: the experiment's runs had one
title and up to three gameplay picks before any variety rule beyond 20%).

### How they are ranked

1. Rule-passed takes by score, best first.
2. The **variety rule,** walking down the list: a take is kept only if it
   differs from every kept take of its kind in 20% of the grid or more and
   is at least 3 s of game time from each of them (estimate, tuned on the
   fixtures), and no more than two gameplay takes come from one source
   (attract or played) while the other source has candidates. A wall then
   shows the demo and the player's own start.
3. Human verdicts last (section 8): `best` puts a take first, `bad` removes
   it, `none` removes every take of that kind.

Rank 1 of each kind is the one a consumer shows when it shows one.

### Telling good from bad without an LLM

Every candidate passes or fails a fixed set of rules, and a failure names
its reason. Reasons are a fixed list so the same words work in the rules,
the contact sheet, the issue form and the verdict list:

| Reason | Rule | From |
|---|---|---|
| `blank` | `bg` 0.95 or more and under 5 colours (`takes.SPARSE`: DOS Defender's ship and stars are 99.7% background but 5 to 13 colours); `bg` 0.97 or more for titles, however many colours | local-capture.md |
| `fade` | a blank sample within a second either side | local-capture.md |
| `title` | a gameplay take still showing the title's fixed part (70% of its cells), or apart from the title in under 30% of the cells either shows something (`takes.apart`: mostly black play against a mostly black title, NGE Nibbles', isn't close for sharing its black) | local-capture.md |
| `still` | a gameplay take that doesn't move, outside the still fallback | local-capture.md |
| `duplicate` | under 20% of the grid from a better take, or a spare title beside one ([gb.md](gb.md)) | local-capture.md |
| `unstable` | rendering again gives another frame | new, section 4 |
| `boot` | matches a known screen of the core or machine (below) | new |
| `text` | a computer screen of mostly font glyphs: a BASIC listing, an error, a loader | the 2026-12-11 ZX run's ROM-font check, per system |
| `story` | a still page of text in a game (Thwaite's scrolling story panel scored above its missiles) | left open, as in local-capture.md |
| `wrong` | the frame is of another game, a menu of a compilation, a crack intro | humans, and a title that is a crack intro by its words, its raster bars or the game unpacked over it ([c64.md](c64.md)) |
| `other` | anything else, said in words | humans only |

**Known bad screens.** `screens/<system>.tsv` in the work folder lists
signatures of screens that are never a good take on that system: the C64's
READY prompt, the Spectrum's copyright screen, a core's own boot logo (as
SameBoy's "SAMEBOY", picked as µCity's title in the experiment). A
signature is the frame shrunk to a 16 by 12 grid of mean colours, three bits
a channel, hashed (estimate: coarse enough to ignore a blinking cursor,
fine enough to tell screens apart; phase 4 checks it on the fixtures). When
the owner marks a take `boot`, importing the mark offers to add its signature, and
from then on the rule catches that screen on every dump.

**A take's id** is the first 16 hex digits of the sha256 of its width,
height and RGB pixels. It doesn't depend on the PNG encoder, the recipe or
the rank, so a verdict on a take survives re-capturing with a new runner
whenever the new runner makes the same picture, and a reproduced take has
the same id on every machine.

### Checking the rules

The owner's verdicts double as a labelled set. `make check` replays the
rules over every take with an `ok` or `bad` verdict in the work folder and
prints how many bad ones the rules now catch and how many good ones they
wrongly reject, so a rule change is judged on real takes, not four test
ROMs (`picture-disc verdicts replay`, which `make check` runs on the work
folder's `verdicts.tsv`). A system's first frames wait until a random sample of 200 of its
takes is 95% good by the owner's eye (estimate of a bar worth holding; his
call).

### Built in phase 4 (df52098b)

What phase 4 built, where it differs from the plan above, and what it kept
on the test ROMs: [picking.md](picking.md).

## 8. Human verdicts

### The list

`verdicts/<system>.tsv` in masters (Liner Notes' system ids, written by
`publish` from the work folder's list), one line per verdict,
corrections-style (Liner Notes' `corrections/<system>.tsv` is the model):

```
# Picture Disc verdicts, format 1: system, sha1, kind, take, verdict, reason, ref, day
nes	<40 hex>	snap	<16 hex>	bad	story	#4	2027-01-05
nes	<40 hex>	title	*	none	boot	#5	2027-01-05
gb	<40 hex>	snap	<16 hex>	best		#7	2027-01-06
gb	<40 hex>	snap	<16 hex>	ok			2027-01-06
```

- `verdict` is `bad`, `best`, `none` or `ok` (reviewed, good). `reason` is
  from the table in section 7.
- Keyed by dump hash and take id, both the same on every machine.
- `ref` is the issue it came from, which is the reporter's credit; empty for
  the owner's own review.
- `verdicts check` and masters' own check (`press check-masters`): every
  line parses, every system matches its file, no two lines share a take, no
  `best` and `bad` on one take.

### How people report

Recommendation: **an issue form, not pull requests,** as corrections.md
settled for Liner Notes: nobody but the owner commits to his repos, and an
issue needs no fork. `.github/ISSUE_TEMPLATE/wrong-frame.yml` on
Deep-Cuts/pressings asks for the system, the dump's sha1, the take id (or the frame's
link), the reason from a dropdown, and words. Its fields have ids, so Liner
Notes' Report button opens it already filled in. The owner checks it and
commits the verdict line with the issue number.

### How the owner reviews

`picture-disc sheet` writes a static HTML contact sheet: takes of one
system in a grid, rank 1 first, each with its dump, kind, score and rule
reasons for the rejected ones (shown dimmed). Keys mark a take bad (with a
reason), best or ok; **Save verdicts** downloads a TSV in the list's format,
and `picture-disc verdicts import` reads it. A static file and a download,
not a local server, so it opens from the work folder anywhere. With
`--sample N` it picks N random dumps, for the 200-take check before a
system's first release.

### Built in phase 6 (21d71bc3)

As planned, with [review.md](review.md) as the how-to. Where it differs:
`--system` is optional (one sheet can hold every system); the page keeps
marks in the browser's storage until Save, and the download adds one
`# sheet:` comment naming the dumps shown, so import replaces their marks
whole and a mark cleared on the sheet is cleared; a `boot` mark's screen is
offered on import, since a static page can't write `screens/<system>.tsv`;
`verdicts check` is the list's own check, which `check-verdicts` also runs;
and `verdicts.ranked` (for phase 7) lets `ok` or `best` bring back a take
the rules turned down. Since the owner looks at every take, about a second
a game, the page opens in a quick view (3cf91512): one game at a time, G or
B marks it and moves on, frames load for that game and the next few only.
Since 2026-12-18 that view is buckets the owner drags pictures between (one
title, up to four gameplay pictures in order) and a Done button; marking take
by take was confusing ([review.md](review.md)).

## 9. Dump lists and what may be published

A frame is published only for a dump a public list names, and the index
says which list (recommendation). A sha1 no list knows could be anyone's
private file, a hack or a bad copy, and nobody else could check what game
it is.

| List | Covers | Where read | Measured 2026-12-15 |
|---|---|---|---|
| No-Intro | Cartridges, handhelds, some computers | libretro-database `metadat/no-intro/` | C64 3,512 files (tape, cartridge, disk), Amiga 3,142 |
| Redump | Discs | `metadat/redump/` | |
| TOSEC | Computers, older consoles | `metadat/tosec/` | ZX Spectrum 70,447, Apple II 9,227; no C64 file there |
| TOSEC's own DATs (`tosec-pack`, counted as tosec) | C64, Amiga, ZX Spectrum, Apple II | tosecdev.org's pack, unzipped, read by `lists tosec` | C64 558,666 sha1s in 410 DATs, Amiga 97,768, ZX Spectrum 104,826, Apple II 29,780 (2026-12-24) |
| MAME | Arcade | MAME's `-listxml`, as Liner Notes reads it | |
| libretro homebrew | Homebrew | `metadat/homebrew/` | |
| libretro DOS (`libretro-dos`) | DOS, by a game's main program's CRC32 and size | `dat/DOS.dat` | 21,385 programs (2026-12-16) |

- **Read from libretro-database on `raw.githubusercontent.com`,** the same
  repository and host Liner Notes reads, fetching a DAT only when its blob
  hash changed (one listing request per folder). If the pressings pack ends
  up carrying these lists, Picture Disc reads its copy instead.
- **A DOS game is named by its programs,** as no list names a DOS dump's
  files: listed when DOS.dat names one of the programs that could start it.
  Such a dump may be published like any listed one (decided 2026-12-16 on
  50868763, for the owner to look over): see [dos.md](dos.md).
- **The index carries IDs only:** system, sha1 and which list, never a DAT's
  game name. Consumers join names from the lists themselves, as Liner Notes
  does, and the shared corrections list already works this way.
- **C64 is the gap that matters most** (12,858 games with no picture on
  rime, snapshot) and its lists are thinnest: No-Intro's 3,512 files, and
  libretro-database carries no TOSEC C64 list. Hashed in phase 10, none of
  rime's 13,065 C64 files is in No-Intro's list (it looks like an old scene
  collection).
- **Identified, not only listed (owner, 2026-12-17, Waybill 881f9845).** A
  frame may be published when its dump is identified (we know which game it
  is) and the owner has reviewed it. The owner's review of every frame keeps
  out hacks, bad copies and crack intros, so a list's job here is naming
  the game. No ROMs are fetched to get listed copies.
- **TOSEC's own DATs name most computer files.** `picture-disc lists tosec
  DIR` reads tosecdev.org's pack, unzipped (the `.zip` Liner Notes reads as
  `LINER_NOTES_DATS`), keeping the sha1s of every DAT whose name starts with
  a system's TOSEC name (`lists::TOSEC_NAMES`) in
  `lists/tosec-pack/<list name>.tsv`. A dump found there counts as `tosec`,
  ranked as libretro's TOSEC copy, so publish needs no other gate and the
  index says `tosec`. `lists update` never touches that folder; run `lists
  tosec` again when a new pack comes out. Every category counts: games,
  demos, collection disks and compilations each name what is on them, and
  review keeps the rest out. Measured 2026-12-24 with the pack
  TOSEC-v2025-03-13 on rime's library:

  | System | Library files | Listed before | Named by the pack | Listed with it |
  |---|---|---|---|---|
  | C64 | 13,065 | 0 | 11,832 | 11,832 (91%) |
  | Amiga | 4,206 | 0 | 4,115 | 4,115 (98%) |
  | Apple II | 1,979 | 0 | 1,904 | 1,904 (96%) |
  | ZX Spectrum | 28,574 | 14,323 | 14,620 | 14,620 (51%) |

  Liner Notes' own reading of the same pack (its `linernotes/tosec.py`,
  2026-12-17) found 11,738 of 13,027 C64 files then, and names each file's
  game for the pressing. GameBase64 is out: gb64.com allows its data to be
  used elsewhere only with written permission.
- **Title-matched dumps (`title-match`) and the review gate.** A dump no list
  names may still publish when a `game` row in `<work>/games/<system>.tsv`
  (written by Liner Notes' title match) identifies it: `publish` refuses with
  `unidentified` (formerly `unlisted`) only when neither a list nor a `game`
  row names the dump, and writes `list` = `title-match` in the existing
  14-column manifest so Liner Notes' `press check-masters` stays unchanged.
  Both the contact sheet and the view-only gallery display each dump's
  identification badge (`no-intro`, `tosec`, `title-match`, `unidentified`)
  and the original filename beside the matched game name, so a wrong match
  can be caught and marked out during review.

## 10. The frames dataset

**Revised 2026-12-16** (Liner Notes' `docs/design/masters.md` sections 6 to
8, Waybill 54c190ed): there is no frames repository and no frames release.
Reviewed frames live in the private `Deep-Cuts/masters` beside the rest of
what a pressing is made from, and reach the public only inside a pressing
of Deep-Cuts/pressings.

### Into masters

`picture-disc publish --repo ~/Sites/masters` ([publishing.md](publishing.md))
copies each take that passes every rule (listed, reviewed ok or best, a core
at its pin, a recipe that reaches it, the credit in its PNG, not withdrawn)
into masters, and removes the PNGs of takes that no longer pass:

| Path | What it holds |
|---|---|
| `frames/<system>/<sha1>/<take>.png` | One frame, as capture wrote it |
| `frames/<system>.tsv` | The manifest: the index below with the PNG's `sha256` added |
| `verdicts/<system>.tsv` | The verdicts (section 8), masters' and the work folder's together |

The owner commits and pushes. Masters' `check.yml` (Liner Notes' `press
check-masters`) checks every PNG against its line and that nothing withdrawn
is there. Masters names systems by Liner Notes' ids (`zxspectrum` where
Picture Disc says `zx`); the work folder, the reports and each PNG's credit
line keep Picture Disc's. Frames don't change once made, so history barely
grows: the C64's 17,000 takes or so come to about 50 MB (estimate).

### The index

```
# Picture Disc index, format 1: system, sha1, list, kind, rank, take, width, height, bytes, frame, recipe, by, day
nes	<40 hex>	no-intro	title	1	<16 hex>	256	240	1697	2410	<12 hex>	owner	2027-01-03
```

- `frame` counts frames from power-on under the recipe, so anyone with the
  dump, the core and the recipe can make the take again. A take's recipe
  holds the presses of the line it was found on (phase 12,
  `run.take_recipe`): the capture's own for a take on its main line, the
  same with no presses for the untouched boot, or with Start from the title
  for the screen Start led to. The manifest names each recipe by id; the
  recipes stay in the work folder's reports.
- `by` is `owner`, or the GitHub login of a contributor whose take was
  reproduced (section 13).
- Sorted by sha1, kind (title first), rank and take, so a month's diff is
  readable.

### Credit

Every PNG carries one `tEXt` chunk, keyword `Comment`: "Captured by Picture
Disc from a verified dump, nes sha1:<40 hex>. The game belongs to its
publisher." About 130 bytes (estimate), 4 to 13% of a 1 to 3.3 KB frame,
worth it so the credit travels with a file saved on its own. Pressings'
README, `CREDITS.md` and `TAKEDOWN.md` say the same and how to ask for a
takedown.

### Fair use

The owner's ruling (f75caa64): pictures ship only as fair use, for
criticism, review, news reporting or teaching; never for commercial use; and
ready for takedowns at all times. Frames reach the public only inside a
pressing, beside a game's history, never as an image set of their own.
Picture Disc claims no rights in them and gives them no licence. Before
`publish` copies anything in, `publish.framing` checks that masters' README
has a "Fair use" section saying so; it replaced the `CLEARED` switch that
held the upload back.

### How consumers get it

Pressings packs each title's takes from masters' `frames/` every month
(masters.md section 5), and Liner Notes reads them from the pressing; so
does anyone else. Picking one picture for a game with many dumps is the
pressing's job: the title's best-region dump with takes. `publish --own
--out DIR` writes a folder for your own Liner Notes from your own captures
(`index.tsv` and `<system>/<sha1>/<take>.png`), never for a pressing.

## 11. Takedowns

- **How a request arrives:** an issue on Deep-Cuts/pressings, or the
  address shown on the Deep-Cuts organization page
  (https://github.com/Deep-Cuts); pressings' `TAKEDOWN.md` points there.
- **The log:** masters' `withdrawn.tsv`, one log for text and frames, kept
  by hand: `kind, system, key, day, ref, why`. A `frame` line's key is a
  dump's sha1 (every take of it, by its sha1 or headerless sha1),
  `<sha1>/<take>` (one take), or for DOS `program:<crc32>:<size>` (every dump
  such a program starts). `why` says who asked and why, and stays in masters,
  which is private.

  ```
  frame	nes	<40 hex>	2027-02-01	#12	the holder's notice of 2027-01-30
  frame	gb	<40 hex>/<16 hex>	2027-02-03	mail	a reader's own photo, by mail
  ```

  A notice names a game, not a hash, so `picture-disc takedown --game G
  --system S --ref R` prints a line for every dump of that game in the DATs
  (by title, since libretro-database's DATs carry no clone groups), or for
  DOS one for each of its programs DOS.dat names.
- **A line is for good.** `publish` refuses to copy in a frame a line covers
  and removes one already there, so the same dump captured again stays out;
  masters' `check.yml` fails a push that still holds one (by sha1 and take:
  a DOS program line is `publish`'s alone, since masters doesn't know which
  programs start a dump); Liner Notes' update refuses the rows it covers.
  The commit that adds the line deletes the PNGs. The next pressing leaves
  them out and lists them so installs delete their copy, and an urgent one
  gets a pressing the same day (masters.md section 7).
- **Folded in:** Picture Disc's own `takedowns.tsv` (`sha1:`, `take:` and
  `program:` subjects) became these `frame` lines; it never held one.
- **The code is untouched,** because no frame lives in its repository.

## 12. Who runs captures

| Where | Has | Recommendation |
|---|---|---|
| This desktop | A known CPU (Ryzen 7 9800X3D, measured 4 to 5 s a GB or NES game on one core), the tools, the owner's eyes | **Runs the backfill and the monthly top-up**, reading the library from rime |
| rime | The library and the gaps (C64 12,858, ZX 2,683, Apple II 823 with no picture, snapshot) | Library only, read-only; its CPU is unknown and it serves the house |
| Contributors | Their own libraries | Later, and only reproduced takes (section 13) |

- **The desktop reads the library from rime** read-only, as the 2026-12-11
  run that made the owner's emulator screenshots did. Nothing is written to
  rime.
- **Under `lowprio`,** queued on Switchyard's main line, with
  `--jobs 4` children at 768 MB each (estimate: well inside lowprio's 16 GB
  cap, and the house rule of one heavy job at a time holds because the batch
  is the job).
- **Paced by its own CPU time** as local-capture.md section 7 planned, so a
  run started by hand never starves the desktop: after a capture that used
  `c` seconds, a worker waits `c` before the next (half a core each, two
  cores in all with four workers; estimate, tuned in phase 5).
- **The monthly top-up** is a Switchyard task on the desktop (a script, not
  an agent): `picture-disc batch` over the library for dumps with no takes
  under the current runner. Its takes go into masters once reviewed
  (`publish`). A system's first frames wait for the owner's sample review.
- **Retries** as Liner Notes' art: a crash, a timeout or a load failure is
  recorded in the dump's report and tried again after a week, then a month.

### Built in phase 5 (5d668cb2)

`picture-disc lists update`, `scan DIR`, `batch DIR` and `cost`. What they
do, where they differ from the plan above, and what they measured on the
test ROMs: [batches.md](batches.md).

## 13. Contributed takes

Recommendation: **none in the first releases; later, only takes the owner's
runner reproduces from the same hash.**

- A contributor runs `picture-disc capture --share` on their own dump. It
  writes a submission: system, sha1, the recipe, and each take's frame
  number, take id and score. No picture, no file name, no path.
- They paste it into an issue form (`frames-for-a-dump.yml`) on
  Deep-Cuts/pressings. Pull requests stay closed: nobody but the owner commits.
- `picture-disc verify` checks the sha1 is listed, builds or finds the
  recipe's core, runs the dump **from the owner's own copy** to each frame,
  and compares take ids. All equal: the takes go in, `by` names the
  contributor. Any differ: the submission is answered with what differed.
- **If the owner has no copy of that dump,** the submission waits until he
  has one. Two submissions that agree don't count as verified on their own
  (owner, 2026-12-15): every published frame is made by the owner's runner
  from the owner's copy.
- **Pictures are never accepted,** only recipes and frame numbers (owner,
  2026-12-15). A contributor's images would end up packed into our
  releases; a recipe is a few lines of text, and the frame it names is ours
  to make.
- A submission can also be just a better pick (a frame number for a dump the
  owner already captured): the same check, then a `best` verdict.

### Built in phase 12 (6b84f0e3)

- **`capture --share`** writes `<work>/submissions/<system>-<sha1>.json`:
  format `picture-disc submission 1`, the system and sha1, each kept take's
  kind, frame, take id, score and recipe id, and those recipes
  (`verify.share`). It refuses to write one that holds the file's name or
  folder. A report from before phase 12 has no line presses, so a title
  Start led to is left out of its submission.
- **The issue form** `frames-for-a-dump.yml` (on Deep-Cuts/pressings since
  2026-12-16) takes the
  system, the sha1 and the submission as JSON; the owner saves the issue's
  text and hands it to `verify`, which finds the JSON in it.
- **`verify SUBMISSION --by LOGIN [--ref '#12']`** refuses a submission that
  doesn't parse, a recipe that isn't its id's, one made by another runner,
  another system's core or a core not built at its pin, and an unlisted
  dump; waits when the scan's `hashes.jsonl` has no copy that still reads as
  the dump; then runs the owner's copy with each recipe as a script
  (options, presses, a DOS game's program, its joystick) to each take's
  frame. Every take id equal and the run's options and wiring as the recipe
  says: the takes go into `<work>/contributed/<system>/<sha1>.json` with
  `by`, the issue and the day, and their PNGs (rendered here, with the
  credit) into `frames/`. Anything else is listed, take by take, for the
  owner to answer. It reads and writes no issue. Exit codes: 0 in, 1
  differs, 2 refused, 3 waits, 4 an error (no core at its pin, a run that
  failed).
- **Reviewed like every take** (the white-glove rule, which came after this
  section): no verdict is written for a contributor. The contact sheet shows
  contributed takes in a group of their own, and they go out only when
  marked ok or best, after the kept takes unless marked best, which is how a
  better pick becomes the first. `publish` writes the contributor's login as
  `by` and their recipe, and `make check`'s replay leaves their verdicts out
  (a contributed take has no facts to judge).
- Tested on made-up submissions (`crates/disc/tests/verify.rs`) and end to end on
  the test ROMs: a capture shared from one work folder and verified in
  another with gambatte and fceumm at their pins made all of Thwaite's three
  takes (the landing title too) and µCity's title again, byte for byte the
  same PNGs, and a submission with a changed take id and a moved frame was
  answered with both.

## 14. Cost

### Measured (local-capture.md, this desktop, one core, under `lowprio`)

| | gambatte (GB) | fceumm (NES) |
|---|---|---|
| Whole capture, CPU | 3.8 to 4.6 s | 4.0 to 4.8 s |
| Of which emulation | 0.2 to 0.4 s | 0.6 to 1.2 s |
| Save state | 51 to 84 KB | 14 to 47 KB |
| Peak memory (all frames kept) | 135 to 208 MB | 206 to 534 MB |

Phase 1's runner alone (40 s of boot, measures every 6th frame, one
state, no probe or play), on the same desktop at idle priority (measured
2026-12-15): Libbet 0.54 s and µCity 0.57 s of CPU, Thwaite 1.4 s and Nova
1.9 s; peak memory 34 to 39 MB, since only the latest frame is kept.
Mesen segfaulted on Nova again and the parent carried on.

Most of that time was Python looking at frames (the Rust build:
[rust.md](rust.md), "What the pad port measured"). Rendering a second title and
a fourth gameplay take is one more run to a frame each (estimate: under a
second for GB and NES).

### Estimates

- **The computers' gaps:** about 16,400 C64, ZX and Apple II games with no
  picture on rime (snapshot). At 15 s each, three times a cartridge for tape
  and disk loading in warp (estimate), that is about 68 core-hours, a day
  and a half of four paced workers. Phases 9 and 10 measure the real cost.
- **Storage:** GB and NES takes are 1 to 3.3 KB (measured). Spectrum and C64
  screens with borders are larger; at an estimated 4 KB a take and five takes
  a dump, the 16,400 computer gaps come to about 330 MB, under GitHub's 2 GB
  per release asset with room for each system's tar. The index is about
  100 bytes a take, 8 MB before gzip for 80,000 takes (estimate).
- **The work folder:** reports with timeline measures, about 50 KB a dump
  (estimate), 1 GB for 20,000 dumps, in `/scratch/picture-disc`.

## 15. How Liner Notes uses it

Recommendation:

- **Liner Notes runs no cores.** local-capture.md stays as the record of the
  experiment and the rules, with a note at its top pointing here. Its
  `captures` table, capture lane, Settings switch and Docker cores are not
  built.
- **Frames arrive through the data pack.** Each month's pressing reads
  masters' `frames/` (section 10), joins each sha1 to its title through the
  dump lists, and packs a title's takes (from its best-region dump with
  takes). libretro-thumbnails' small copies fill only titles with no take
  (recorded decision 8). What masters' `withdrawn.tsv` lists is left out and
  named, so installs delete it (masters.md sections 5 and 7).
- **Order on a game page:** the library's own screenshots, then Picture Disc
  frames, then libretro-thumbnails. The title and snap slots fill from rank
  1; the Gatefold wall uses all the gameplay takes.
- **Games you don't have get pictures too.** The pack is keyed by title, so
  explore mode and item pages show frames, which local-capture.md ruled out
  when every frame came from your own copy.
- **Credit** under a frame: "Captured by Picture Disc from a verified dump.
  The game belongs to its publisher.", saying a person chose it (masters.md
  section 8) and linking to Picture Disc.
- **A wrong frame.** "Something wrong?" gains "A picture is wrong": it shows
  the game's takes side by side with **None of these**; picking saves a
  `picture` correction (yours, keyed by sha1 and take id, so it outlives a
  rebuilt database through the mirror file) and **Report** opens the
  wrong-frame form on Deep-Cuts/pressings filled in; the owner turns it into
  a verdict line in masters. The shared counterpart of a `picture`
  correction is Picture Disc's verdict list, not Liner Notes' corrections
  list.
  As built in Liner Notes (b6092782, its `docs/design/corrections.md`):
  each take is marked wrong with a reason from `takes.REASONS`, or a kind
  turned down whole (`*`), and **Report** is the correction's **Share**,
  which opens this form once a mark, filled in by field id.
- **Writing into the library** (gamelists) fills screenshots from frames
  after the library's own, and takes a rejected one back out, as
  local-capture.md phase 7 planned.

### Liner Notes' capture tasks

| Task | Was | Now |
|---|---|---|
| dc88b22c | Build a headless libretro runner in stdlib Python | picture-disc phase 1 |
| 71025648 | Build capture cores into the Docker image | picture-disc phase 2: Build GPL cores at pinned commits |
| 2912d22a | Pick title and gameplay frames without an LLM | picture-disc phase 3 |
| 7d28dd5f | Capture missing game pictures in the background | dropped, a duplicate of phase 5 (5d668cb2) |
| 3687899d | Capture ZX Spectrum title and gameplay pictures | picture-disc phase 9 |
| a3a90a27 | Capture C64 title and gameplay pictures | picture-disc phase 10 |
| edd12b72 | Capture DOS title screens | picture-disc phase 11 |
| 0a5f7752 | Show captured pictures after fetched ones | stays in liner-notes: Show Picture Disc frames from the data pack |
| b6092782 | Reject or choose a captured picture | stays in liner-notes: Report a wrong Picture Disc frame |
| ecd5198a | Write captured pictures into the library | stays in liner-notes: Write Picture Disc frames into the library |

## 16. Build plan

Every phase here was built in Python, before the cutover to Rust
([rust.md](rust.md)), so the files it names are that build's.

Each phase is one Waybill task under `picture-disc` (or `liner-notes`
where marked), sized for one session, and leaves the suite working. Ids are
the tasks filed with this note.

1. (dc88b22c) **A headless libretro runner.** `core.py`, `frames.py`
   (measures, pixel hash, PNG writer with the credit chunk), `run.py` (the
   child, its limits and timeout), `systems.py` with GB and NES options and
   the excluded list, `cli.py` with `capture`; the four test ROMs vendored
   with licences and sources; `make check` with the no-ROM guard; tests for
   frames and PNG, a run test skipped when no core is present. Depends on
   nothing.
2. (71025648) **Build GPL cores at pinned commits.** `cores/cores.toml`,
   `scripts/build-cores` for gambatte and fceumm under `lowprio`,
   `--cores` and `PICTURE_DISC_CORES`, the `.so` hash in the recipe; build
   twice and compare the test ROMs' frames. Depends on nothing.
3. (2912d22a) **Pick title and gameplay frames without an LLM.** The Start
   probe and fallback, the reactive policy, the title mask, scores,
   rendering chosen frames again, the fixture timelines. Depends on 1.
4. (df52098b) **Keep several takes and reject bad ones by rule.** Up to two
   titles and four gameplay takes, the variety rule, the reason codes,
   `unstable`, bad-screen signatures, the per-dump report, the replay of
   verdicts in `make check`. Depends on 3.
5. (5d668cb2) **Capture a library in batches by dump hash.** `lists.py`
   (No-Intro, Redump, TOSEC, homebrew DATs from libretro-database with blob
   shas), `library.py` (hashing, zip members, limits), `batch` with workers,
   CPU pacing, retries and `runs.tsv`, a cost report; run it on the test
   ROMs and on a copy of a small folder. Depends on 2 and 4.
6. (21d71bc3) **Review takes on a contact sheet.** `sheet` with `--sample`,
   keys, Save verdicts, `verdicts import`, the verdict list format and its
   check, adding a signature from a `boot` mark. Depends on 5.
7. (2f3e00ab) **Publish frames with an index.** `publish` (refuses
   unlisted, bad and taken-down takes), `takedown --game`, the issue forms
   (wrong frame, takedown). Built as a frames release of a repository of its
   own; replaced 2026-12-16 by publishing into masters (54c190ed, section
   10). Depends on 6.
8. (955e48fc) **Capture GB, GBC and NES; cut the first release.** The owner's
   GB, GBC and NES library from the desktop, the 200-take sample sheet for
   the owner, the rules tuned on his verdicts, the first release, measured
   cost per game, and the monthly Switchyard task. Depends on 7.
9. (3687899d) **ZX Spectrum.** Fuse by the setup guide, a
   keyboard policy (the ten key sequences of the 2026-12-11 run), loading
   screens as titles, the ROM-font `text` check, measured cost, TOSEC
   matches. Depends on 5. Built 2026-12-15 on the walker instead of
   the ten key sequences; see [zx.md](zx.md).
10. (a3a90a27) **C64.** VICE by the setup guide, scripts for menus and
    crack intros (proof of concept 2026-12-15: Zone 7 and Joe the Whizz Kid),
    autostart and warp, how many of rime's C64 files a list names (and
    whether to read TOSEC's own C64 DATs), measured cost. Depends on 5.
11. (edd12b72) **DOS title screens.** DOSBox Pure, games with one executable
    or a `dosbox.conf`, the `.dosz` (in memory, or written a piece at a time
    for a CD image, 2026-12-16), the 90 s boot, and what a
    DOS dump's hash is (a listed zip's). Depends on 5. Built 2026-12-15 on
    the walker; the hash is the files', not a zip's, since no list names a
    DOS zip; see [dos.md](dos.md).
12. (6b84f0e3) **Verify contributed takes by reproducing them.** `capture
    --share`, the submission format, its issue form, `verify`, `by` in the
    index. Depends on 7.
13. (4e708a65) **Add GPL cores for more consoles.** bsnes, BlastEm, mGBA and
    others for the consoles the owner's library has, each measured on
    homebrew. Depends on 8.

In liner-notes, after phase 7 and pressings:

- (0a5f7752) **Show Picture Disc frames from the data pack.** Game page
  order, explore mode and item pages, the Gatefold wall, the credit line,
  the README. Depends on 2f3e00ab and pressings' pack.
- (b6092782) **Report a wrong Picture Disc frame.** The `picture` correction
  keyed by sha1 and take id, "A picture is wrong" with the takes, Report to
  the wrong-frame form. Depends on 0a5f7752.
- (ecd5198a) **Write Picture Disc frames into the library.** Depends on
  b6092782.

Phases 1 and 2 can go in parallel; 9, 10, 11 and 12 in any order once their
dependencies are in.

## Settled after the C64 proof of concept (owner, 2026-12-15)

- **White-glove review before anything is published.** Cracked copies open
  on crack intros, and no rule will catch every one. Every take is looked at
  on a contact sheet by the owner before it goes out, and when a review
  finds a crack intro or a wrong screen, that game's script is reworked and
  the game captured again. Rules (and "Never keep a crack intro as a title")
  only shorten the review.
- **Repeatability is best effort.** The runner captures a scripted game
  twice and keeps the frames that agree; a frame that drifts after a key
  press (VICE did, 1 run in 7) is still published, its recipe marked as one
  that may give a near neighbour rather than the same pixels. Built
  2026-12-16 for the C64 (`System.twice`, `run.again`, `may_drift`), and
  the drift's cause found: VICE seeds its random key delays from the
  host's clock, now pinned ([c64.md](c64.md)). Since 2026-12-17 the patched
  VICE's states hold its whole memory, every restore repeats the run from
  power-on, and the second run is gone for it.
- **The C64 walker** (`capture --walk`, `disc::walk`): how it
  presses through crack intros and menus, and what it reached on 59 games,
  is in [c64.md](c64.md).

## Left open

- **Settled 2026-12-15 by the owner:** takedowns go through issues or the
  address on the Deep-Cuts organization page (https://github.com/Deep-Cuts),
  which `TAKEDOWN.md` links rather than spelling out. The frames carry no
  licence: "We claim no rights in these frames; each game and its screens
  belong to their publisher." (The frames repository settled then was
  replaced by masters on 2026-12-16.)
- **Unlisted dumps and TOSEC's C64 DATs.** Settled order (owner,
  2026-12-15): capture the whole library first, listed or not, keeping every
  take and recipe. Once that run shows how many files the lists name,
  decide whether unlisted dumps may be published and whether to read TOSEC's
  own C64 DATs. The aim is to be the place for screenshots of old machines
  that have none anywhere yet.
- **rime as a runner** for its own top-up, if its CPU turns out idle enough.
- **Story panels in an attract demo.** A story panel on a played line is
  turned down by the poke (Thwaite's, phase 3); one in an untouched attract
  demo isn't poked. Apple II's core and ROMs, Amiga's Kickstart, a per-game
  launch line for DOS, and per-game input hints, all carried over from
  local-capture.md's Left open.

## Sources

- [local-capture.md](https://github.com/Deep-Cuts/liner-notes/blob/main/docs/design/local-capture.md)
  in Deep-Cuts/liner-notes (2026-12-14): the runner, pickers, measures,
  cores and their licences, costs, the experiment on four homebrew ROMs, and
  the snapshot of rime's gaps; its own sources (libretro.h, RetroArch,
  libretro.py, stable-retro, nanoarch, the core licences, Debian's packages,
  libretro-thumbnails' guidelines).
- `dump-backed-catalogue.md` in the same repo: the `dumps` table, discs
  keyed by their first track, No-Intro's Data Usage License, why computers
  are untrusted there.
- `corrections.md` in the same repo: the shared list's file format, issues
  rather than pull requests, the mirror file, the `picture` correction kind.
- libretro-database `metadat/no-intro`, `metadat/tosec` and
  `metadat/homebrew` on GitHub, listed and counted 2026-12-15 (`game (`
  entries with a sha1): No-Intro C64 3,512, No-Intro Amiga 3,142, TOSEC ZX
  Spectrum 70,447, TOSEC Apple II 9,227.
- GitHub releases of pinobatch/libbet v0.08, AntonioND/ucity v1.3,
  pinobatch/thwaite-nes v0.04 and NovaSquirrel/NovaTheSquirrel v1.0.6a: ROM
  sizes, and the repositories' licence fields (Zlib, none reported, GPL-3.0,
  GPL-3.0), 2026-12-15.
- GitHub's DMCA takedown policy and "About releases", read 2026-12-15 in
  phase 7: a notice against a whole repository disables it, otherwise the
  owner gets about one business day to change the named content, and forks
  are disabled only when the notice names them (this note said forks went
  too); a release holds up to 1,000 assets, each under 2 GiB, with no limit
  on its total size or bandwidth.
