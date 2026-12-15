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
- **Two repositories.** `Deep-Cuts/picture-disc` holds the code (MIT).
  `Deep-Cuts/picture-disc-frames` holds the verdicts and takedown lists as
  text, and the frames themselves only as release assets: one tar per system
  and an index keyed by hash. A takedown on pictures can't reach the code,
  and a taken-down frame is gone from GitHub the day the next release is cut
  (recommendation).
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
   publish.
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
image, a tape or disk image, a disc's first track (as Liner Notes' `dumps`
table keys discs). A zipped file is hashed by its one game member, as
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
  (`scripts/check-repo`). `.md` is also a Mega Drive extension, so a `.md`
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
  excluded list is in `picturedisc/systems.py` and a test keeps it out of
  the core table.
- **BIOS-backed systems** (PlayStation, Saturn, Amiga) can be captured only
  by someone who supplies their own BIOS to their own runner. The BIOS never
  enters a repo, a release or a recipe; the recipe records its sha1 so a
  verifier knows which one to use.
- **Neutral names.** The package is `picturedisc`, the command is
  `picture-disc`, systems are short neutral ids (`gb`, `gbc`, `nes`, `zx`,
  `c64`, `dos`), never trademarks in file or command names.

## 3. Repository layout

Recommendation: two repositories in Deep-Cuts.

| Repo | Holds | Licence |
|---|---|---|
| `Deep-Cuts/picture-disc` | The code, tests with homebrew ROMs, the pinned core list and build script, this design | MIT |
| `Deep-Cuts/picture-disc-frames` | In git: verdicts, takedowns, bad-screen signatures, the README with the credit and takedown process, issue forms. As release assets only: the frames, the index, the recipes | Text: CC0. Frames: no licence (section 10) |

Why a second repo and not a branch or the data pack: GitHub answers a DMCA
notice by disabling the named repository, so pictures sharing a repository
with the code put the code at risk. Pressings is the whole data pack, so the
same goes for putting the frames there. Why release assets and not files in
git: deleting a release asset removes it, while a file committed to git
stays reachable in history until the history is rewritten, which would mean
force-pushing a public repo after every takedown.

### The code repo

```
picturedisc/
  core.py        libretro through ctypes: environment, pixel formats, RetroPad, save states
  frames.py      frame to 0xRRGGBB, the per-sample measures, pixel hash, PNG writer with the credit chunk
  run.py         the child process: one dump, one recipe, a JSON report on stdout
  pick.py        runs the lines of play, asks the core for probes, pokes and renders
  probe.py       the title's Start probe and its still-run fallback; the title on a walk
  play.py        the reactive input policy; per-system policies later (keyboard for ZX and C64)
  walk.py        the C64 walker: presses through crack intros and menus
  takes.py       candidates, scores, the rules (judge) and their reasons
  verdicts.py    the verdict list, and the rules run again over its takes
  systems.py     system ids, cores, pinned options, extensions, excluded systems
  cores.py       the pinned cores, and the build record beside a built core
  lists.py       dump lists: read the DATs, sha1 to (system, list)
  library.py     scan a folder: hash files and zip members, match the lists
  batch.py       capture what's missing, paced by CPU time, resumable
  sheet.py       the contact sheet (static HTML, its page in sheet.html)
  publish.py     build a release: index, recipes, tars, SHA256SUMS; refuse what may not go out
  verify.py      reproduce a submitted take from the same hash
  cli.py         `picture-disc <command>`
cores/
  cores.toml     each core: systems, repo, pinned commit, licence, build command; none ships
scripts/build-cores    builds the pinned cores at their commits, under lowprio
scripts/check-verdicts the rules run again over takes with verdicts (make check)
tests/
  roms/<name>/   homebrew ROM, LICENSE, SOURCE, source archive when GPL
  fixtures/      sampled timelines from test runs, for the pickers (scripts/record-fixtures)
docs/design.md
docs/setup.md  which core each system uses, and how to build or bring one
```

Stdlib Python 3.11 or later, no pip dependencies, as Liner Notes. The
experiment's frontend and pickers were about 600 lines (measured).

### The command

`python3 -m picturedisc` or the `picture-disc` shim:

| Command | What it does |
|---|---|
| `lists update` | Fetch the dump lists (section 9) when their blob hash changed |
| `capture FILE...` | Capture one or more files into the work folder |
| `scan DIR --system S` | Hash a library folder, match the lists, say what's missing |
| `batch DIR --system S` | Capture everything `scan` says is missing, paced, resumable |
| `sheet --system S [--sample N]` | Write a contact sheet of takes to review |
| `verdicts import FILE` | Read the verdicts a contact sheet saved |
| `verdicts check FILE...` | Check verdict lists: they parse, one line a take, a file's own system (added in phase 6) |
| `publish` | Build the next frames release in a folder; `--upload` cuts it on GitHub |
| `verify SUBMISSION` | Reproduce a contributed take |
| `cost [--system S]` | What the batches cost so far, from `runs.tsv` (added in phase 5) |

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
screens/<system>.tsv        known bad screens (a copy of the frames repo's), read by capture
verdicts.tsv                the owner's own verdicts, before they're committed
sheet-<system>.html         the contact sheet, frames named by relative path (phase 6)
runs.tsv                    one line per attempt, for cost and retries
```

Phase 5 changed two lines of this plan: `lists/` keeps only the sha1s
of each DAT, not the DAT (no game name is copied out of a list, so none is
kept either), and `hashes.jsonl` and `scripts/` are new.

Frames are rendered again from the timeline by running to them, as in
local-capture.md section 5, so the work folder keeps measures and chosen
frames, not every frame.

## 4. The runner

As local-capture.md section 2, with the package renamed and two changes.

- **A libretro frontend in stdlib Python** (`ctypes`, `zlib`): answer the
  environment calls that matter (pixel format, system and save directories,
  option values, `GET_CAN_DUPE`, core options version 0), refuse the rest,
  no audio, RetroPad input from a set of pressed buttons, save and restore
  states with `argtypes` declared for `retro_serialize` and
  `retro_unserialize` (without them `ctypes` passes the `size_t` as a 32-bit
  int and every fceumm restore quietly failed, measured).
- **One child process per dump,** never a core in the calling process:
  `SCHED_IDLE` and nice 19 in the child, `RLIMIT_AS` 768 MB and
  `RLIMIT_CPU` 120 s, a 180 s wall-clock timeout then `SIGKILL`, a fresh
  temporary folder as working, system and save directory, the ROM handed
  over as data. Mesen segfaulted in the experiment and took only its own
  process down (measured).
- **Pinned options per system,** in `systems.py`: fceumm overscan 0 and 0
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
  `scripts/build-cores` leaves beside the `.so` (null for a core from
  anywhere else).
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
| ZX Spectrum | Fuse | GPL-3.0-only | `17dc553` | not measured |
| C64 | vice_x64sc (carries Commodore's ROMs) | GPL-2.0-or-later | `cd72607` | about 6 s CPU a game with a minute of play (2026-12-15) |
| DOS | DOSBox Pure | GPL-2.0-or-later | `3436241` (Codeberg, where it moved) | not measured |
| SNES, Mega Drive | Snes9x, Genesis Plus GX, PicoDrive | non-commercial | never: bring your own | not measured |

Decided: **Picture Disc publishes no binaries at all.**
`scripts/build-cores` clones each GPL core at its pinned commit and builds it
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
`tests/test_cores.py` checks the frames whenever pinned cores are present.
`docs/setup.md` is the setup guide.

More consoles (SNES through bsnes, GPL-3; Mega Drive through BlastEm, GPL-3;
Master System and Game Gear, PC Engine, Atari 2600, GBA through mGBA, MPL-2.0)
wait for a later phase and their own measurements (estimate: each has a
libretro core under a licence that allows shipping).

## 6. Picking the frames

Built in phase 3 (2912d22a) from local-capture.md sections 4 and 5, with the
changes below. `pick.py` runs the lines of play and asks the core what the
pickers need, `probe.py` finds the title, `takes.py` holds the candidates
and scores, `play.py` the pad policy. A capture with no `--at` keeps up to
two titles and four gameplay takes (section 7, phase 4).

- **Measures** on samples every 6th frame, on a grid of every second pixel:
  `bg` (share of the most common colour), `detail` (neighbouring cells that
  differ), `colours`, `diff` (cells changed since the last sample).
- **Screens are compared by a signature:** the colour at every 4th pixel
  each way, starting 2 pixels in (NES 64x60, GB 40x36, C64 96x68), its
  colours numbered in the order the run meets them. Starting half a step in
  puts the points inside the consoles' 8 by 8 tiles: on tile corners
  (every 8th pixel from 0) Thwaite's Start, from a page of text to a menu,
  changed 3% of the screen and the probe missed it; inside them it changed
  11% (measured).
- **The title** by a Start probe: boot 40 s untouched with a state every
  second, try Start from each state, and the first second where Start leads
  somewhere the untouched boot never goes is the title (8% thresholds). The
  still-run fallback when Start never acts.
- **Gameplay** from the attract demo and from 45 s of a reactive policy (A,
  A, Start through still screens; walk and jump while it moves): not blank,
  no fade on either side, 30% or more away from the title, the title's
  fixed logo gone (under 70% of its cells), moving in half the surrounding
  samples. A still fallback for puzzles and board games. The title's fixed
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
  rule: never keep a crack intro as a title). A menu between the title and
  play is picked instead of the title this way; review catches it.
- **A walk that never reaches play** stopped on a screen it couldn't get
  past, most likely an animated title: the title is the screen before its
  last press, and there is no gameplay. This is how the walker's open
  question (play or an animated title?) is settled: an animated title
  moves, but it ignores the pad.

### Results on the test ROMs

Measured 2026-12-15 with gambatte and fceumm at their pins, on this desktop
at idle priority. Each take was looked at.

| ROM | Title | Gameplay | CPU, peak memory |
|---|---|---|---|
| Libbet | Frame 408: its title page with the story, by the probe | Frame 588: the puzzle floor, by the still fallback (nothing moves on its own) | 1.4 s, 74 MB |
| µCity | Frame 60: the logo over the city, "PRESS ANY KEY", by the probe | None. The city scrolling behind the logo fails the logo rule, and the menus after Start need choices blind presses don't make | 1.4 s, 82 MB |
| Thwaite | Frame 12: the "Press Start Button" page, by the probe (phase 4 keeps the logo menu Start leads to instead) | Frame 318: missiles over the town. The tutorial panel scored above it (0.95 against 0.80) and two pokes turned it down | 3.7 s, 107 MB |
| Nova | Frame 18: the squirrel title, by the probe | Frame 2364: running through the first level | 5.1 s, 156 MB |

What it gets wrong or doesn't know:

- **µCity has no gameplay.** Right by the rules, but a miss for the
  catalogue; a per-game script is the way in.
- **Thwaite's gameplay frame carries the game's own instruction line**
  ("Shoot down incoming missiles"), part of play, but a later frame would
  look cleaner. Phase 4's variety rule offers others.
- **Thwaite's title is its copyright page,** the screen that says "Press
  Start Button". The "thwaite" logo menu after it would make a better
  picture; the probe takes the first screen Start leaves. Phase 4 keeps the
  menu: it looks at the screen Start leads to as a title too, and turns
  down a title that is a page of text when another one passes.
- **A story page in an attract demo** is not poked (no input made it), so
  the logo rule and the scores are all that stand between it and a pick.
- **The walk rules ran on a made-up game only** (`tests/fakecore.py`: a
  crack intro, an animated title, a level). No C64 game is in
  `tests/roms/`. A one-line BASIC loop on vice_x64sc took 11.5 s of CPU for
  a 60 s walk and its 21 pokes, peak 219 MB; a VICE state is 190 KB.
- **Libbet's floor is small** on a big grey screen (coverage 21%), the best
  the still fallback has.

`tests/fixtures/` holds each test ROM's run (every sample's measures and
signature, and every answer the core gave), recorded by
`scripts/record-fixtures`; `tests/test_pick.py` decides the picks again from
them with no core, and `tests/test_cores.py` checks the take ids when the
pinned cores are there.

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
| `blank` | `bg` 0.95 or more (0.97 for titles) | local-capture.md |
| `fade` | a blank sample within a second either side | local-capture.md |
| `title` | a gameplay take still showing the title's fixed part (70% of its cells) | local-capture.md |
| `still` | a gameplay take that doesn't move, outside the still fallback | local-capture.md |
| `duplicate` | under 20% of the grid from a better take | local-capture.md |
| `unstable` | rendering again gives another frame | new, section 4 |
| `boot` | matches a known screen of the core or machine (below) | new |
| `text` | a computer screen of mostly font glyphs: a BASIC listing, an error, a loader | the 2026-12-11 ZX run's ROM-font check, per system |
| `story` | a still page of text in a game (Thwaite's scrolling story panel scored above its missiles) | left open, as in local-capture.md |
| `wrong` | the frame is of another game, a menu of a compilation, a crack intro | humans only |
| `other` | anything else, said in words | humans only |

**Known bad screens.** `screens/<system>.tsv` in the frames repo lists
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
ROMs (`scripts/check-verdicts`, which `make check` runs on the work
folder's `verdicts.tsv`). A system's first release waits until a random sample of 200 of its
takes is 95% good by the owner's eye (estimate of a bar worth holding; his
call).

### Built in phase 4 (df52098b)

What the code does, and where it differs from the plan above:

- **Where titles come from.** The probe's pick (or the presses' on a walk or
  a script), the screen Start leads to from the title's state, and on an
  untouched boot the still-run fallback's pick. The screen Start leads to is
  taken 2.5 s after the press and counts only when it doesn't answer a poke
  (else it is play). A line with presses gets no still fallback beside its
  pick: before play it holds menus and tutorials (Thwaite as a script picked
  its tutorial panel). A title that is a **page of text** is turned down as
  `text` when another title passes, and kept, one only, when none does:
  Libbet's only title is a page of text.
- **Variety by what shows, not by the whole grid.** Thwaite's missiles over
  a black sky change 2 to 6% of the grid in 40 s of play, so 20% of the
  grid kept one gameplay take of it. The rule counts only the cells where
  either screen shows something (not the colour most common across the
  two): there 20 to 30% (measured). It keeps 20% of that, and 3 s on the
  same line. The second title is held to the same.
- **`story` is a failed poke.** A frame on a line with input that doesn't
  answer the pad is turned down as `story` (Thwaite's tutorial panel).
  Story pages in an attract demo are still not poked.
- **`text` on every system, without a font.** Over 8 by 8 cells lined up
  with the gaps between letters, a glyph cell holds the screen's main
  colour and one other covering 4 to 40 of its 64 pixels. A page of text
  has 12 or more glyph cells, and they are half or more of the cells with
  anything on them, not counting 16 pixels at each edge (Nova's main menu
  sits in a patterned frame). On the four test ROMs gameplay measured 6 to
  35% glyphs and the pages of text 63 to 100% (2026-12-15). The ZX ROM-font
  check stays the plan for phase 9.
- **Known screens match with a tolerance, not a hash.** A blinking cursor
  moves its cell's mean colour across a step more often than not, so a hash
  of the 16 by 12 grid changes with it. The signature is kept whole (576
  octal digits) and matches a known screen when no more than 4 of its 192
  cells differ (a made-up READY screen's cursor changed 2). No test ROM
  shows a known bad screen, so the list starts empty and the owner's `boot`
  marks fill it (phase 6). Capture reads `<work folder>/screens/<system>.tsv`.
- **Rejects are reported, a few of each.** Walking down the candidates, a
  take the rules turn down is rendered, written and listed with all its
  reasons: at most 2 for each kind and reason, none close to another, none
  the same picture as a take already listed. The contact sheet can then
  show what the rules threw away.
- **Every take carries its facts** (measures, fade, distance from the
  title, logo share, motion, whether it repeats, glyph cells, coarse
  signature, poke answer), and `takes.judge` is the only place a rule
  lives, so `scripts/check-verdicts` (in `make check`) judges the saved
  facts again. `duplicate` depends on the takes around it and isn't
  replayed.

What it kept on the test ROMs (2026-12-15, pinned cores, looked at by eye;
`tests/test_pick.py` holds every take and reject with its id):

| ROM | Titles | Gameplay | Turned down |
|---|---|---|---|
| Libbet | The title page of text (its only title) | The puzzle floor | Its fade-in |
| µCity | The logo over the city | None | The menu Start leads to (text), the city behind the logo (title), save-slot pages (blank) |
| Thwaite | The logo menu Start leads to | Missiles over the town at frames 318 and 2376 | The copyright page (text), the tutorial (story), two near twins |
| Nova | The squirrel title | Three stretches of the first level | The main menu (text), story pages, two near twins, a scroll fade |

Misses: Thwaite has two gameplay takes, not four: the rest of the night
sky is within 20% of one or the other. Nova has three, for the same reason.
Libbet's floor looks the same throughout, so one. µCity still has no
gameplay. Thwaite as a script has no probe, so it keeps the copyright page.
The `boot` and `unstable` rules turned nothing down on the test ROMs; the
tests cover them with a made-up known screen and a made-up render. CPU went
up by 0 to 2 s a game for the extra pokes and renders (Nova 6.6 s, Thwaite
4.8 s).

## 8. Human verdicts

### The list

`verdicts/<system>.tsv` in the frames repo, one line per verdict,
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
- `make check` in the frames repo: every line parses, every system matches
  its file, no two lines share a take, no `best` and `bad` on one take.

### How people report

Recommendation: **an issue form, not pull requests,** as corrections.md
settled for Liner Notes: nobody but the owner commits to his repos, and an
issue needs no fork. `.github/ISSUE_TEMPLATE/wrong-frame.yml` on the frames
repo asks for the system, the dump's sha1, the take id (or the frame's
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
the rules turned down.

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
| MAME | Arcade | MAME's `-listxml`, as Liner Notes reads it | |
| libretro homebrew | Homebrew | `metadat/homebrew/` | |

- **Read from libretro-database on `raw.githubusercontent.com`,** the same
  repository and host Liner Notes reads, fetching a DAT only when its blob
  hash changed (one listing request per folder). If the pressings pack ends
  up carrying these lists, Picture Disc reads its copy instead.
- **The index carries IDs only:** system, sha1 and which list, never a DAT's
  game name. Consumers join names from the lists themselves, as Liner Notes
  does, and the shared corrections list already works this way.
- **C64 is the gap that matters most** (12,858 games with no picture on
  rime, snapshot) and its lists are thinnest: No-Intro's 3,512 files, and
  libretro-database carries no TOSEC C64 list. How many of rime's C64 files
  are listed is unknown until phase 10 hashes them. If few are, reading
  TOSEC's own C64 DATs from tosecdev.org is the next step (left open).

## 10. The frames dataset

### A release

Recommendation: a release of `Deep-Cuts/picture-disc-frames` each month,
tagged `frames-YYYY.MM`, a few days before pressings builds, plus one out of
turn whenever a takedown needs it. Assets:

| Asset | What it holds |
|---|---|
| `index.tsv.gz` | One line per published take |
| `recipes.tsv.gz` | Recipe id and its JSON |
| `<system>.tar` | The system's PNGs as `<sha1>/<take>.png`; not compressed again, PNGs already are |
| `takedowns.tsv` | A copy of the takedown list the release honoured |
| `SHA256SUMS` | Every asset |

**Only the latest release keeps its assets.** Once a new one is up, older
releases are deleted, so a frame taken down is gone from GitHub the day the
next release is cut. Consumers fetch from the stable
`releases/latest/download/<asset>` URLs.

### The index

```
# Picture Disc index, format 1: system, sha1, list, kind, rank, take, width, height, bytes, frame, recipe, by, day
nes	<40 hex>	no-intro	title	1	<16 hex>	256	240	1697	2410	<12 hex>	owner	2027-01-03
nes	<40 hex>	no-intro	snap	1	<16 hex>	256	240	2886	7322	<12 hex>	owner	2027-01-03
```

- `frame` counts frames from power-on under the recipe, so anyone with the
  dump, the core and the recipe can make the take again.
- `by` is `owner`, or the GitHub login of a contributor whose take was
  reproduced (section 13).
- Sorted by system, sha1, kind and rank, so a release's diff against the
  last one is readable.

### Credit

Every PNG carries one `tEXt` chunk, keyword `Comment`: "Captured by Picture
Disc from a verified dump, nes sha1:<40 hex>. The game belongs to its
publisher." About 130 bytes (estimate), 4 to 13% of a 1 to 3.3 KB frame,
worth it so the credit travels with a file saved on its own. The frames
repo's README says the same and how to report a frame or ask for a
takedown.

### Licence of the dataset

Recommendation: the text (index, recipes, verdicts, takedowns, signatures)
under CC0, as Wikidata's. The frames get no licence from Picture Disc: the
pictures are the publishers' art, and Picture Disc claims no rights in them.
They are published for identification and history, with credit, and taken
down on request. Whether to say more than that is the owner's call (left
open).

### How consumers fetch it

- **Pressings** (Liner Notes' data pack) fetches the latest index and the
  tars of the systems it covers once a month, joins sha1 to its titles, and
  packs what Liner Notes needs (section 15).
- **Anyone else:** the README shows the three URLs to fetch (index, a
  system's tar, sums) and the index format. No server, no API.
- Picking one picture for a game with many dumps is the consumer's job; the
  README suggests the order Liner Notes uses (the title's best-region dump,
  then any dump with takes).

## 11. Takedowns

- **How a request arrives:** an issue form (`takedown.yml`) on the frames
  repo, or an email address in its README, which the owner picks (left
  open). The README asks for the game, the system and who holds the rights.
- **The list:** `takedowns.tsv` in the frames repo, one line per subject,
  with the issue or a short note as reference and the day:

  ```
  # Picture Disc takedowns, format 1: system, subject, ref, day, note
  nes	sha1:<40 hex>	#12	2027-02-01	every dump of the game named in the notice
  gb	take:<40 hex>:<16 hex>	mail	2027-02-03
  ```

  A notice names a game, not a hash, so the owner adds a line for every dump
  of that game the lists hold (`picture-disc takedown --game` lists them from
  the DATs by clone group).
- **What happens:** `publish` refuses any take on the list, now and in every
  later release. The owner cuts a release out of turn the same day and the
  old one's assets go with it. Pressings honours the copy of the list in the
  release it reads, and Liner Notes installs drop the frame with the next
  pack.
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
  under the current runner, then `publish --upload` for systems already
  released. A system's first release waits for the owner's sample review.
- **Retries** as Liner Notes' art: a crash, a timeout or a load failure is
  recorded in the dump's report and tried again after a week, then a month.

### Built in phase 5 (5d668cb2)

`picture-disc lists update`, `scan DIR`, `batch DIR` and `cost`
(`lists.py`, `library.py`, `batch.py`). What they do, and where they differ
from the plan above:

- **Lists.** Each system names its DATs (`systems.System.lists`); `lists
  update` lists the four libretro-database folders (no-intro, redump, tosec,
  homebrew: four requests) and fetches a DAT only when its blob sha moved,
  checking the bytes against that sha. It keeps the DAT's sha1s, nothing
  else. A dump two lists name counts as the first's, in that order.
  libretro-database's NES DATs list each dump with its iNES header and
  without (`.unh`), so a NES file whose header differs from No-Intro's is
  found by the sha1 of what follows the header; the file's own sha1 stays
  the key. On 2026-12-15 the four GB, GBC, NES and C64 systems took nine
  DATs, 37,947 sha1s, in under 3 s. libretro-database's `homebrew` folder
  is small (57 Game Boy files, mostly fan translations into Chinese, and 10
  NES games) and holds none of the test ROMs.
- **The test ROMs against the lists:** µCity 1.3 is in No-Intro's GBC list,
  Thwaite 0.04 in No-Intro's NES list by its headerless sha1, Nova the
  Squirrel 1.0.6a in TOSEC's NES list, and Libbet 0.08 in none.
- **Scan** walks a folder (hidden files and folders left out), reads every
  file with a system's extension and every zip, and keeps each file's hashes
  in `hashes.jsonl` by path, size and time, so a folder on rime is read once
  and a scan after a stop reads only what it hadn't. A zip with no game of
  the system asked for is left out quietly; one with two games, or a file
  over the limits, is reported unreadable. The same file is how phase 12
  finds the owner's copy of a dump from its sha1. Discs by first track wait
  for the first disc system.
- **Batch** captures every dump with no report, listed or not (the owner's
  order in Left open), listed ones first, each dump once however many
  copies the library has. A dump is captured with
  `scripts/<system>/<sha1>.json` when there is one (the hand batches kept
  scripts by game name; keyed by sha1 they survive renames), else the
  system's walk (C64), else the pad policy. A C64 dump runs 120 s, as the
  hand-run walks of 59 games did; others the 40 s of phase 1.
- **State is the work folder.** A dump with a report is done unless its
  runner is older than `run.RUNNER` or a script newer than the report was
  added. A failure (crashed, timed out, refused) is tried again a week
  after the first and a month after each one since. Reports are written
  whole or not at all. Ctrl-C or SIGTERM kills the running children and
  throws away their work, so a stopped batch picks up where it was. Each
  child runs in a session of its own (`run.supervise`), so the batch kills
  it and a Ctrl-C at the terminal can't land half-way into a report.
- **Pacing** as planned: after `c` seconds of a capture's CPU a worker waits
  `c * --pace` (default 1). `--jobs` defaults to 4. Run under `lowprio` on
  the owner's desktop; it is one heavy job.
- **`runs.tsv`** has a line per attempt (time, system, sha1, result, tries,
  CPU, wall, peak memory, bytes read and written, takes, rejects, recipe),
  and `cost` sums it per system. `batch` uses its median CPU a dump to say
  how long what's left will take.

Measured 2026-12-15 on the four test ROMs (and a zipped and a renamed
copy, and a zip with two games), two jobs at pace 1, gambatte and fceumm at
their pins, under `lowprio`: the takes were the ones `capture` keeps
(section 7), 1.5 to 6.9 s of CPU a dump, peak memory 52 to 125 MB, about
90 KB written a dump, most of it the report's timeline. A stop half-way and
a second batch captured only the dump the stop threw away.

## 13. Contributed takes

Recommendation: **none in the first releases; later, only takes the owner's
runner reproduces from the same hash.**

- A contributor runs `picture-disc capture --share` on their own dump. It
  writes a submission: system, sha1, the recipe, and each take's frame
  number, take id and score. No picture, no file name, no path.
- They paste it into an issue form (`frames-for-a-dump.yml`) on the frames
  repo. Pull requests stay closed: nobody but the owner commits.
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

Most of the time is Python looking at frames. Rendering a second title and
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
- **Frames arrive through the data pack.** Pressings reads the latest frames
  release, joins each sha1 to its title through the dump lists, and packs a
  title's takes (from its best-region dump with takes). libretro-thumbnails'
  small copies fill only titles with no take (recorded decision 8). The pack
  carries `takedowns.tsv` and leaves out what it lists. How pressings stores
  them is for `shared-data.md` to settle.
- **Order on a game page:** the library's own screenshots, then Picture Disc
  frames, then libretro-thumbnails. The title and snap slots fill from rank
  1; the Gatefold wall uses all the gameplay takes.
- **Games you don't have get pictures too.** The pack is keyed by title, so
  explore mode and item pages show frames, which local-capture.md ruled out
  when every frame came from your own copy.
- **Credit** under a frame: "Captured by Picture Disc from a verified dump.
  The game belongs to its publisher." linking to the frames repo.
- **A wrong frame.** "Something wrong?" gains "A picture is wrong": it shows
  the game's takes side by side with **None of these**; picking saves a
  `picture` correction (yours, keyed by sha1 and take id, so it outlives a
  rebuilt database through the mirror file) and **Report** opens the frames
  repo's wrong-frame form filled in. The shared counterpart of a `picture`
  correction is Picture Disc's verdict list, not Liner Notes' corrections
  list.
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
7. (2f3e00ab) **Publish frames as a release with an index.** Create
   `Deep-Cuts/picture-disc-frames` (with the owner's OK), its README (credit,
   licence, takedown process), the issue forms (wrong frame, takedown),
   `publish` (index, recipes, tars, sums; refuses unlisted, bad and
   taken-down takes), `--upload` with gh, deleting older releases'
   assets, `takedown --game`. Depends on 6.
8. (955e48fc) **Capture GB, GBC and NES; cut the first release.** The owner's
   GB, GBC and NES library from the desktop, the 200-take sample sheet for
   the owner, the rules tuned on his verdicts, the first release, measured
   cost per game, and the monthly Switchyard task. Depends on 7.
9. (3687899d) **ZX Spectrum.** Fuse by the setup guide, a
   keyboard policy (the ten key sequences of the 2026-12-11 run), loading
   screens as titles, the ROM-font `text` check, measured cost, TOSEC
   matches. Depends on 5.
10. (a3a90a27) **C64.** VICE by the setup guide, scripts for menus and
    crack intros (proof of concept 2026-12-15: Zone 7 and Joe the Whizz Kid),
    autostart and warp, how many of rime's C64 files a list names (and
    whether to read TOSEC's own C64 DATs), measured cost. Depends on 5.
11. (edd12b72) **DOS title screens.** DOSBox Pure, games with one executable
    or a `dosbox.conf`, the in-memory `.dosz`, the 90 s boot, and what a
    DOS dump's hash is (a listed zip's). Depends on 5.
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
  the frames repo's form. Depends on 0a5f7752.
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
  that may give a near neighbour rather than the same pixels.
- **The C64 walker** (`capture --walk`, `picturedisc/walk.py`), from a
  batch of 8 games scripted by hand. It waits out the reset (3 s), then
  waits while the screen is the C64's own READY or LOADING screen (VICE's
  blue and light blue covering 90% of it, each at least a quarter), up to
  3 minutes, since a key pressed while a tape loads spoils the RUN. Then it
  presses space, fire held half a second, Return, F1, F7, 1, N and Y in
  turn, each when the screen settles or after 6 s, starting the list over
  when a press changes 15% of the screen within 3 s, and stops after 16
  presses. It doesn't try to tell play from an animated title; frame
  picking does. Its recipe records the presses as a script's inputs, and on
  the first 10 games 8 replayed to the same frames (Joe and Zone 7 drift,
  as before). The report's `walk.ran` says whether the program was seen
  starting.
- **What the walker reached on 59 games** (the 49 of the first batch plus
  the 10 already captured): 35 reached play or the game's own board with no
  hand work, 2 more showed play only in passing (Joe, Match Point), and 22
  stuck. Of those, 7 never got past the load: with drive traps only 2
  (Fallguy, Street Rod) report `ran: false`, since some loaders blank the
  screen to black or green. True drive emulation rescued 4 of them in a
  trial, at 70 to 85 s a load, and VICE's autoload warp broke the frames, so
  traps stay the default. The other 15 want a script: trainer menus (Bad
  Dudes, Coolworld), name or code entry (Japan Karate, Peter Shilton), a
  question where N is the wrong answer (Zork II, Ice Palace's sound
  prompt), a text adventure's typed answer (Streets of London), a menu's
  own key (Rox64's S, Kung Fu, Games III, Ballgame, Warplay, Super Off
  Road), fire ignored (Bluemoon) and a crack intro that never ends
  (Mask III).

## Left open

- **Settled 2026-12-15 by the owner:** the frames repo
  `Deep-Cuts/picture-disc-frames` may be created in phase 7 under that
  name. Takedowns go through issues or the address on the Deep-Cuts
  organization page (https://github.com/Deep-Cuts); the frames README links
  there rather than spelling the address out. The frames carry no licence:
  "We claim no rights in these frames; each game and its screens belong to
  their publisher."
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
- GitHub's DMCA policy (a notice disables the named repository and its
  forks) and its release asset limit (2 GB a file), as generally documented;
  phase 7 reads the current pages before cutting the first release.
