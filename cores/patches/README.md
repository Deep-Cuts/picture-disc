# Core patches

Patches to the pinned cores (`cores/cores.toml`), in a folder per source
repository: `fuse/` is libretro/fuse-libretro and `vice/` is
libretro/vice-libretro, which both `vice_x64sc` and `vice_x64` are built from. A core is built with the patches its table in
`cores.toml` lists, in that order, and no others: `vice_x64sc` with all of
`vice/`, `vice_x64` with all but `0003` and `0005`, which are x64sc's.

**Licence.** Each patch changes a core's source, so it carries that core's
licence, not this repository's MIT licence: everything under `vice/` is
GPL-2.0-or-later, as VICE is, under `fuse/` too, as Fuse is, and under
`jgenesis/` GPL-3.0-only, as jgenesis is, and under
`scummvm/` GPL-3.0-or-later, as ScummVM is, and under `sameboy/` MIT (Expat),
as SameBoy is, and under `blastem/` GPL-3.0-only, as BlastEm is, and under
`stella2014/` GPL-2.0-or-later, as Stella is. Keeping them
here, in the open, is what lets a core built with them be handed on with its
source.

**Building.** `picture-disc cores build` applies them to a checkout at the
pin with `git apply`, after checking each file against the sha256 in
`cores.toml`, and records their names and sha256s in the build record, where
a capture finds them for its recipe (`core_patches`). `--unpatched` leaves
them out.

**Adding one.** `changes_frames = false` means a capture gives the same
frames with the patch and without, shown by `picture-disc dev purity`
between the two builds on the system's proof set. A patch that changes frames
makes another pin. `whole_states = true` means every state the core saves
repeats the run from power-on with the patch, shown by `picture-disc dev
repeats`; a capture then skips its second run. A patch a recipe has named is never edited, since its
sha256 is in the recipe: a fix to it is a new patch on top.
[docs/vice-patches.md](../../docs/vice-patches.md) says how each was checked
and what it saves.

- `mame_boards/0001-carry-on-past-bad-lists.patch`: MAME stops the machine
  on a texture type or display list address Model 3 games use that it does
  not know, and on an Aleck 64 audio FIFO underflow or a low-half TLUT load.
  These carry on instead (GPL-2.0-or-later, as MAME is). A run that never
  reached them draws the same frames.
- `sameboy/0001-fixed-power-on.patch`: SameBoy seeds the RAM it powers on with
  from the host's clock and keeps a cartridge's clock with the host's; the
  seed is fixed and the clock defaults to running with the game, so a capture
  repeats.
- `sameboy/0002-rocket-games-mapper.patch`: cartridge types `0x97` and `0x99`,
  the unlicensed Rocket Games mapper (banks at `3F00h` and `3FC0h`), after
  hhugboy's `MbcUnlRocketGames` (NewRisingSun, CC0).
- `vice/0001-audio-video-enable.patch`: VICE answers
  `RETRO_ENVIRONMENT_GET_AUDIO_VIDEO_ENABLE`. Frames the frontend won't read
  aren't rendered, and sound it won't hear isn't made; what a game can read,
  and every frame that is drawn, stays the same.
- `vice/0002-silent-sid-keeps-vices-count.patch`: a fix to 0001's silent
  sound, on the hard disable audio bit of the same call: the SID is clocked
  for exactly the cycles VICE would give it, in as few steps as its state
  allows, and nothing is built or mixed for a sound nobody hears.
- `vice/0003-vicii-unseen-pixels.patch`: x64sc's VIC-II works out what its
  pixels leave behind (collisions, the pipeline's registers) without drawing
  them, on the lines of a frame nobody reads.
- `vice/0004-autostart-double-free.patch`: a dump autostart refuses no longer
  ends the process.
- `vice/0005-whole-states.patch`: a key event reaches the keyboard matrix
  before the frame runs, with no random delay, and on Linux a state of x64sc
  is the core's whole memory, so it repeats the run it was saved in. It
  changes frames. The states load only in the process that saved them.
- `fuse/0001-hold-sound-while-loading.patch`: Fuse keeps its sound synths
  while a tape loads fast, instead of deleting and building them again each
  time the tape stops. Some loaders stop it thousands of times: 82 of the
  library's 27,949 Spectrum dumps hit the 120 s CPU cap there. Of three
  tried, Dangerous Kiss fell from 80.6 to 11.7 s, and Alien and Colour Clash
  finished in 46 and 74 s. The same RAM and pictures on 40 of 40 tapes, with
  fire and without (2026-12-18).
- `fuse/0002-whole-states.patch`: on Linux a state of Fuse is the core's whole
  memory, as vice/0005 makes VICE's. A .szx snapshot left out the tape's
  place and the flash phase, so a picture rendered from one often wasn't the
  picture of the run. It changes frames. The states load only in the process
  that saved them.
- `applewin/0001-fixed-power-on-bytes.patch`: AppleWin fills the random seed at
  $4E/$4F and a few bytes of each page from the clock at power-on, so a game
  that uses them played differently on every run and its formula didn't
  replay. They are fixed now. It changes frames.
- `jgenesis/0001-libretro.patch`: jgenesis has no libretro core, so this adds
  one, `frontend/jgenesis-libretro`: the Genesis with a 32X, one frame a
  `retro_run`, states of the whole machine, no sound out
  ([docs/32x.md](../../docs/32x.md)). It is a new frontend rather than a
  change, so `changes_frames` and `whole_states` are true of it.
- `snes9x/0001-pack-without-bios.patch`: the libretro port refused a Satellaview
  memory pack when `BS-X.bin` wasn't there. It now starts the pack's own program,
  as Snes9x's other ports do ([docs/satellaview.md](../../docs/satellaview.md)).
  It changes frames: without it there are none. The licence is Snes9x's own,
  non-commercial.
- `puae/0001-detach-unjoinable-threads.patch`: PUAE's threads started without
  an id were never joined or detached, so each kept its stack. The CD drive
  starts one on every state restore, so a CDTV capture ran out of address
  space and then waited for ever for a thread that never started. The same
  frames.
- `puae/0002-chd-reopen.patch`: every open of a CHD lost an allocation of 77 MB,
  and a reopen that failed left the closed image's pointers behind, which the
  machine's next reset closed again (SIGSEGV or "double free"). The same frames.
- `puae/0004-cdtv-cd-audio-on-the-emulated-clock.patch`: CD audio played on a host
  thread that slept on the host's clock, so a track's position, subcode and
  status interrupts came when the host got to them. For a CDTV the thread now
  runs only while the emulated thread waits for it, sleeping in scanlines. It
  changes a CDTV's frames; an Amiga's are the same.
- `stella2014/0001-keypad-console-switches.patch`: with a keypad in the left
  port the libretro port sent only the 12 keys, so the console's Reset and
  Select were never pressed and Alpha Beam, Big Bird's Egg Catch and Cookie
  Monster Munch couldn't be started. L3 and R3, which the keypad leaves free,
  press them now; a run that presses neither draws the same frames.
  GPL-2.0-or-later, as Stella is.
- `ppsspp/0001-wait-for-boot.patch`: PPSSPP loads a game on a thread of its own
  and gave black frames until it was done, so frames run faster than 60 Hz never
  saw the game. `retro_run` now waits for the load. It changes frames: without it
  a capture has none. GPL-2.0-or-later, as PPSSPP is.
