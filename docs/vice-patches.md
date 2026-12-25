# Patching VICE for a faster capture

Studied 2026-12-17 for the Rust rewrite of the capture frontend and the
pickers (Waybill 9624b702). Question: how much work would it be to patch the
pinned libretro VICE (`cd72607`, [setup.md](setup.md)) so that it draws only
the frames the frontend reads, and hands over the screen's state from memory
instead of pixels, and what else in the source would cut a C64 capture's CPU?
Patches 1 and 3 are done (Waybill e2669192, 2026-12-17) as `0001`, with three
patches since on top, and patch 4 (d646ccf3, the same day) as `0005`:
`cores.toml` lists them, and `picture-disc cores build` applies them. What
they measured is in [rust.md](rust.md), "What the silent SID measured" and
"What the whole states measured"; the numbers below are the study's, but for
patch 4's "What was built".

## In short

- **Not drawing unread frames saves 1 to 3% of x64sc's emulation, not more.**
  The expensive part of x64sc's VIC-II is its per-cycle pixel pipeline, and
  the sprite collisions a game reads come out of that same pipeline, so it
  can't be skipped. What can be skipped (rendering the canvas into the
  frame, copying lines into the draw buffer) is cheap. The patch is small
  and pure, so it is worth taking along with the next one, which uses the
  same call.
- **Not making sound nobody hears saves about 30%.** x64sc resamples its SID
  output through a long FIR filter on every sample, and clocks the SID's
  analogue filter every cycle. A silent mode that still clocks the
  oscillators and envelopes cycle by cycle, as the default sampling does,
  but skips the filter, the output stage and the resampling, gave the same
  RAM on every frame and the same pictures on all 49 walk games, and took
  27 to 43% off their emulation (32% on the median game). This is the patch
  to make first.
- **The screen's state from memory is an improvement to the text reader, not
  a speedup**, once the pickers are native code. A per-line log of what the
  VIC-II fetched (its 40 screen codes and colours on each bad line) and of
  the registers written while it draws reads the screen exactly, split
  screens included, which a "state at one moment" view would get wrong on
  27 of the 49 walk games (below, "How often the screen splits").
- **The other big saving is in the states.** VICE's states leave out how it
  times key presses, so the C64 runs every walk a second time from power-on
  (`twice`), which adds 20 to 68% to the frames a capture emulates. Putting
  the random generator in the state is not enough: the keyboard's whole
  host side (an event queue the core looks back through, a latch time, a
  pending alarm) is outside the snapshot too. Feeding keys straight into the
  keyboard matrix at the start of a frame would leave none of the keyboard
  outside it; that is the patch to try, at a day or two with its check.
  **Done, another way:** keys do go straight to the matrix, and a state is
  now the core's whole memory, so there is no hidden state left to hunt.
- Ranked by saving against effort: silent SID (30%, small, done), keys
  without a queue and no second run (a third of a native capture, medium,
  done), skipped drawing (1 to 3%, small, done, rides on the
  silent SID's call), the VIC-II fetch log (text reading, medium), a lazy
  VIC-II pixel pipeline (up to 35%, large and risky, not recommended now).

- **Done since (tasks 2d1270ea and 4c76f3ab, 2026-12-17):** the silent SID
  keeps VICE's own count of cycles, and the VIC-II works out its unseen
  pixels instead of drawing them. With all four patches x64sc's emulation is
  61% under the pin's (0001 alone: about 30%) and x64's 50%. "What was built
  on top of 0001" has both.

## How it was measured

A bare C frontend (about 200 lines, not kept) loaded the core with `dlopen`,
answered the environment calls as the runner does (the same core
options, VICERC and the pinned clock through `time()`), autostarted a dump
and ran it for a fixed number of frames with nothing pressed, with fire
held for 6 frames every 300 from frame 600, or with keys (patch 4). It
timed `retro_run` with the process's CPU clock, and could write a hash of the 64 KB of RAM after every
frame and of the picture every 6th frame. Two builds agree when those files
are byte for byte the same. Runs were repeated three times and the fastest
taken; another agent was timing on the same desktop, so single runs vary by
a few percent.

The 49 dumps of the walk set's batch list were copied from rime's `roms`
share, mounted read-only, and deleted afterwards (California Games ran as
its first side alone). The cores
were built from the pin with `make EMUTYPE=x64sc` under `LOWPRIO_HERE=1
lowprio`.

Real captures were counted with a copy of the repo that adds counters to
`Core.run`, `save`, `restore` and `Session.goto` (not committed).

## Where the time goes in x64sc

Wildride, 3,000 frames, CPU per frame:

| Build | ms a frame | Saved |
|---|---|---|
| The pin | 1.23 | |
| Canvas not rendered on 5 frames in 6 | 1.21 | 1.7% |
| Canvas and lines not drawn on 5 frames in 6 | 1.19 | 1 to 3% |
| Silent SID | 0.87 | 29.5% |
| Silent SID, canvas and lines not drawn on 5 in 6 | 0.84 to 0.86 | 30 to 32% |
| No per-cycle VIC-II drawing at all (wrong: no collisions) | 0.79 | 35% |
| All of these, never drawn (wrong) | 0.45 | 63% |

The last two rows are ablations to find where the time goes; they change
what games read and can't ship. The skipped lines' share moved between 1
and 3% from one session of runs to the next (another agent was timing on
the same desktop). So of x64sc's 1.23 ms a frame, about 0.36 ms
is the SID's sound, about 0.44 ms the VIC-II's per-cycle pixel pipeline,
about 0.04 ms turning the frame into RGB and copying lines, and the rest
(about 0.4 ms) the 6510, the CIAs, the VIC-II's fetches and timing, and the
drive traps.

Snapshots are cheap: about 190 KB (199 KB with a cartridge), 0.02 to 0.03 ms
to save, 0.06 to 0.07 ms to restore, and 0.02 to 0.04 ms for
`retro_serialize_size`, which VICE answers by writing a whole snapshot to a
throwaway stream. A state a second is 0.1% of the emulation. Nothing to gain
there.

## Patch 1: draw only the frames asked for

**The call.** The standard one: `RETRO_ENVIRONMENT_GET_AUDIO_VIDEO_ENABLE`
(47, experimental). The core asks it at the start of each `retro_run`; bit 0
says the frontend wants this frame's picture, bit 1 its sound. A frontend
that doesn't know the call refuses it, and the core then draws and sounds
every frame as before, so a frontend that never answers it gets what it always did.
On a frame without bit 0 the core hands `video_cb` a NULL frame, which the
runner already reads as "the last frame again" (`GET_CAN_DUPE`).

**Where drawing happens.** x64sc's VIC-II (`vice/src/viciisc/`) works in
three layers:

1. `vicii_draw_cycle()` (`vicii-draw-cycle.c`), every cycle: the graphics
   sequencer's shift registers and pipelines (`draw_graphics8`), the sprite
   shift registers (`draw_sprites8`, `draw_sprites`), the border
   (`draw_border8`) and the colour registers (`draw_colors8`), which leaves
   palette numbers in `vicii.dbuf`. **The sprite-sprite and
   sprite-background collisions ($D01E, $D01F) and their interrupt are found
   here**, in `draw_sprites`, from the same pixels. Its pipeline state is in
   the snapshot (`vicii_draw_cycle_snapshot_write`). It is 35% of the
   emulation and has to run on every frame.
2. `raster_line_emulate()` (`vice/src/raster/raster-line.c`), at the end of
   every line (`vicii_raster_draw_handler` in `viciisc/vicii.c`): copies the
   line from `vicii.dbuf` into the canvas's draw buffer (`draw_dummy` in
   `viciisc/vicii-draw.c`), tracks the vertical blank and the raster's
   change lists. In x64sc nothing here is game-visible: `sprite_status` is
   NULL, so `update_sprite_collisions` does nothing, and there are no change
   lists (the cycle-based VIC-II applies each register write in its own
   cycle).
3. `raster_canvas_handle_end_of_frame()` (`raster/raster-canvas.c`), at the
   end of the frame: `video_canvas_refresh_all`, which lands in the libretro
   port's `video_canvas_refresh()` (`retrodep/video.c`) and
   `video_canvas_render()`, turning palette numbers into 24-bit pixels in
   `retro_bmp`, then the optional automatic crop and the virtual keyboard.
   `vsync_should_skip_frame()` (`vice/src/vsync.c`) already skips this layer
   in warp mode; that is VICE's whole frame skip, and it saves only layer 3.

The light pen latches from the raster position (`vicii-lightpen.c`), not
from pixels, so no layer affects it.

**The patch** (in [`cores/patches/vice/`](../cores/patches/vice/), with
patch 3's silent SID, 96 lines):

- `libretro/libretro-core.c`, `retro_run()`: ask the call before
  `maincpu_mainloop()`, set `retro_video_skip`, and pass NULL to `video_cb`
  on a skipped frame.
- `raster/raster-canvas.c`, `raster_canvas_handle_end_of_frame()`: return
  before rendering when `retro_video_skip` is set, keeping the update area
  for the next frame drawn, as the warp skip does.
- `raster/raster-line.c`, `raster_line_emulate()`: on a skipped frame, skip
  the line copy and go straight to the next line, but only when the chip
  finds no collision while drawing (`sprite_status == NULL`) and never caches
  a line (`dont_cache_all`), which is x64sc. x64's line-based VIC-II
  (`vice/src/vicii/`) finds collisions as it draws a line, and for a line it
  doesn't draw (`update_sprite_collisions`, a fake buffer with an empty
  graphics mask) only sprite-sprite ones, so skipping its lines would lose
  sprite-background collisions. On x64 only layer 3 is skipped.

The frame boundary is safe: on a PAL C64 the canvas is finished and the
frame ends at the same raster line (`vsync_do_vsync` at line 0), inside one
`retro_run`, and the question is asked before that run starts.

**States.** VICE's snapshot keeps the canvas's draw buffer
(`raster/raster-snapshot.c`), so a state saved after skipped frames holds an
older picture than the pin's state would, and its bytes differ. Nothing else
does, and a drawn frame draws every line again, so a run from either state
gives the same memory and pictures: `dev purity` checks that by restoring
states and running on from them, the first frame after each drawn.

**Effort and risk.** Done. Risk is low: what could go wrong (a stale line in a frame
drawn after skipped ones) shows up as a picture that differs, and the
purity check compares the pictures on every 6th frame. Saving: 1.7%
(canvas alone) and 1 to 3% (canvas and lines) of x64sc's emulation. On x64,
whose frame costs 0.27 ms on Wildride, skipping the canvas on 5 frames in 6
saved 5% (0.256 ms), and Wildride, Zalaga, Mr. Cool and Fist II gave the
same RAM and pictures with fire pressed, 3,000 frames each.

## Patch 2: the screen's state from memory

**What libretro offers.** `retro_get_memory_data(RETRO_MEMORY_SYSTEM_RAM)`
is the 64 KB of RAM (`mem_ram`), which the walker already reads, and
`retro_load_game` sends `SET_MEMORY_MAPS` with that one block. Nothing else
is exposed: not the VIC-II's registers, the CIA2 bank bits, colour RAM (1 KB
of nibbles in `c64/c64memsc.c`'s static `mem_color_ram`) or the character
ROM. `RETRO_MEMORY_MASK` (0xff) leaves the upper bits of a memory id to the
core, so a block like `RETRO_MEMORY_VIDEO_RAM | 0x5600` can carry a
core-specific view without a new exported symbol (`libretro/link.T` exports
only `retro_*`).

**What a moment's state would hold.** `vicii.regs[0x40]` (mode, scroll,
screen and character bases in $D018, sprite positions, enables, colours),
`vicii.vbank_phi1`/`vbank_phi2` (the 16 KB bank from CIA2), and pointers the
chip already keeps (`ram_base_phi1/2`, `vaddr_chargen_*`, which say where
the character ROM shows through). With RAM and colour RAM that is about 3 KB
and gives the screen as it was set when the frame ended.

**How often the screen splits.** A build that counts, per frame, the
register writes that change a value while the beam is in the visible lines
(VICE's `first_displayed_line` to `last_displayed_line`), in
`viciisc/vicii-mem.c`'s `vicii_store()` and CIA2's bank switch
(`c64/c64cia2.c`, `store_ciapa`), ran the 49 games with fire pressed every
6 s, counting frames after the first 12 s:

| Changed mid-frame, in the visible lines | Any frame | Over 10% of frames | Over 90% of frames |
|---|---|---|---|
| Mode, character set, screen base or bank ($D011, $D016, $D018, CIA2) | 34 | 22 | 15 |
| Border or background colours ($D020 to $D024) | 34 | 17 | 11 |
| Sprite registers ($D000 to $D01C, $D025 to $D02E) | 26 | 15 | 6 |

Games of 49. 27 change something in more than one frame in ten, 11 never
change anything mid-frame (Fist II, Kung Fu, Zork II, Skate or Die among
them). The splits that matter are steady: a game that splits usually does it
on every frame (Ballgame, Carwars, Coolworld and Tenspeed on 99 to 100% for
the mode or bank, Wildride on 85 to 90% for all three), not now and then.

Writes outside the visible lines (in the vertical blank) only set up the
next frame and are harmless. A view of the screen at the frame's end misses
everything in the table: a status panel in another mode or character set,
a raster bar, sprites reused further down the screen. So a moment's state
alone is not enough, and VICE doesn't keep raster change lists in x64sc to
fall back on: its VIC-II applies each write in its cycle and draws as it
goes.

**What to build instead: a fetch log.** The VIC-II already fetches, on each
bad line, the 40 screen codes (`vicii.vbuf`) and colour nibbles
(`vicii.cbuf`) of one text row (`viciisc/vicii-fetch.c`). Copying those 80
bytes per bad line into a per-frame log, with the line's $D011, $D016,
$D018, $D020, $D021 and bank at its start, and the sprite registers written
during the frame as (line, cycle, register, value), gives:

- the exact text on screen, row by row, as the chip read it: no search over
  64 windows of RAM, no matching of shapes against pixels
  (`walk._text_at`), correct for screens moved by the bank, for a panel in
  another character set and for a program that rewrites screen RAM after the
  chip read it;
- whether a row is text, multicolour text or bitmap, from the mode bits on
  its line;
- a cheap "did the screen change" (a hash of the log against the last
  frame's).

It is 2 to 3 KB a frame, built inside code that already runs, swapped at
`vsync_do_vsync` so the frontend reads a whole frame. It is a read-only copy,
outside the snapshot, so the emulation can't change. Effort: about 150 lines
in `viciisc/vicii-fetch.c`, `viciisc/vicii-mem.c`, `c64/c64cia2.c` and
`libretro/libretro-core.c`, two to three days with its tests (compare the
log's text with `walk.c64_text` on the walk set's sampled frames). Risk:
low for the emulation, medium for the reader (a game whose own font puts
other glyphs on the letters' codes reads as gibberish either way, as now).

**Why not for speed.** In the Python build, reading the text was most of a capture's
CPU (c64.md, "Speed"). In native code `_text_at` is 64 windows of 1,000
cells, well under a millisecond a read, and the measures and signatures
every 6th frame are a few hundred microseconds; spread over 6 frames that
is a few percent of the emulation. The fetch log is worth building for what
it reads right, not for what it saves.

## Better ideas

**3. Silent SID (recommended first).** reSID's per-cycle `SID::clock()`
(`vice/src/resid/sid.h`) clocks the envelopes, the oscillators and their
sync, the waveform output, the 6581/8580 filter (`filter.clock`) and the
external filter, and `SID::clock_resample()` (`resid/sid.cc`), x64sc's
default "resampling", convolves every output sample with a FIR table twice.
A program can read only OSC3 and ENV3 ($D41B, $D41C), the paddles and the
fading bus value of the write-only registers, none of which depend on the
filters or the samples. The patch adds `SID::clock_silent()`, the
per-cycle clock without the filters, and a flag `resid_silent` the libretro
port sets when the frontend leaves out bit 1 of the same call; `SID::clock`
then clocks silently, returns no samples and leaves no cycles over.

It must clock cycle by cycle. "fast" sampling clocks the voices in steps
between samples (`SID::clock(delta_t)`), and which steps changes what noise
OSC3 returns, which is most likely why fast sampling changed Jetpac, Mr.
Cool and 3D Lunattack (c64.md, "Speed"). The silent clock matches the cycle-by-cycle
methods (interpolation and resampling, which gave the same takes), and does
nothing when the core samples fast (x64's default), so x64 gets no saving
from it.

Checked: all 49 games, 6,000 frames from power-on, the pin against the
patched core with no sound and 5 frames in 6 not drawn: the same RAM after
every frame and the same picture on every 6th, 49 of 49 (3D Lunattack,
Jetpac and Mr. Cool among them). Again over 4,500 frames with fire pressed
every 6 s: 49 of 49 the same. Saving per game, with sound off and 5 frames in 6 not
drawn, against the pin drawing every 6th frame: 27.4 to 42.6%, median 32.0%,
mean 32.1% (1.136 ms a frame down to 0.771) in the first pass; 13.0 to
31.6%, median 27.5%, in the second, which ran beside the repo's test suite
(Bigben's 13% is that noise: it saved 30% in the first pass).

One case would differ: when VICE's sound buffer fills, `clock_resample`
stops early and VICE drops the remaining cycles (`sound_run_sound`, "Sound
buffer overflow"), which the silent clock never does. If it happened on the
49 games it changed nothing they read; a libretro frontend that drains the
buffer every frame shouldn't meet it. It does happen when a
state is loaded into a second instance of the core; `0002` fixes it.

Effort: done (44 lines in `resid/sid.cc` and `sid.h`, 2 in the port).
Risk: low, and checked as above.

**4. Whole states, and no second run.** VICE draws on one pseudo-random
generator (`lib_unsigned_rand`, `vice/src/lib.c`, 64 bits of `rand_state`
seeded from `time()` in `lib_init`) for the delay of every key event
(`keyboard.c`, `KEYBOARD_RAND`, up to a frame), for keys the keyboard
buffer feeds (`kbdbuf.c`), and for the processor port's fall-off time on
writes to $01 (`c64/c64memsc.c`). The generator isn't in the snapshot, so
after a restore it is wherever the run that restored left it, and presses
land on other cycles: the reason `twice` exists. Wildride's second run
disagreed with one of its two takes on this desktop.

Counted on five captures (first run only):

| Dump | Line frames | Frames run | Restores | Run again to frame |
|---|---|---|---|---|
| Wildride | 6,015 | 8,443 | 32 | 2,496 |
| Zalaga | 6,015 | 12,200 | 80 | 2,418 |
| Mr. Cool | 6,015 | 7,655 | 25 | 4,020 |
| Jetpac | 6,015 | 9,657 | 52 | 4,626 |
| Fist II | 12,030 | 15,676 | 36 | 10,650 |

**What was built** (`cores/patches/vice/0005-whole-states.patch`). The study
below went looking for each variable VICE's snapshot leaves out. The patch
doesn't: it saves all of the core's memory instead, so nothing can be missing.

- **A state is the core's memory.** On x64sc on Linux
  (`libretro/libretro-wholestate.c`), `retro_serialize` copies the core's
  writable static data and its heap, as the 4 KB pages that differ from a
  copy taken at the first save, and `retro_unserialize` puts them back. The
  core's own `malloc` and C++ `new` come from a private 128 MB area for
  this (the link map keeps them local to the core). Saving runs nothing in
  the emulation, where VICE's own snapshot steps the CPU on to an instruction
  boundary.
- **What it leaves out:** pages never written, pages of zeros (given back to
  the kernel at the first save), and reSID's 20.7 MB table of filter
  constants, which never changes once made.
- **Such a state lives as long as its process.** It holds addresses, so a
  state from another run of the core is refused. The runner never keeps one
  past its child.
- **Files** the core opens to read live in that heap too, so a disk's
  position and what was written to it go back with the state; those writes
  never reach the file.
- **Keys** skip the queue, the random delay and the alarm: a key event is
  in the matrix before the frame runs.
- **Fist II's frame 1010** was a load through VICE's kernal traps in
  progress, half of it on the host's side of the trap. A whole state holds
  it like anything else.
- **One thing was the host's:** whether the second pad was plugged in is set
  by the frontend when it is first pressed, and outlived a restore. 31 of the
  59 games drifted from that press on until the runner kept it with each
  state (`retro::Core.whole`).

It costs about 540 KB and 0.39 ms a save, and 0.25 ms a restore (VICE's own:
190 KB, 0.03 and 0.07 ms), at a state a second under 1% of the emulation.

**The study.** The second run adds 20 to 68% to the frames emulated (mean about 45%), and
with native pickers the emulation is most of a capture's cost. Frames run
again after a restore to reach a frame (`Session.goto`) were only 78 to 204
a capture; the rest of the extra frames are the picker's other lines
(pokes, forks), which are its design.

What was tried, with the bare frontend pressing Space, Return, N, Y and F1
in turn for 6 frames every 150 from frame 600, saving a state at one frame,
running on, restoring it and comparing every later frame with a run that
never restored:

- A state saved at frame 1210 and restored at once repeats on 10 games of
  10, with keys and without (on the build below that carries the
  generator; nothing runs between the save and the restore, so the pin
  should do the same).
- A state restored after the run went on 200 to 500 frames, with keys,
  diverges at the first key event after the restore on 7 games of 8 on the
  pin (Bigben, Kung Fu, Ballgame, Fist II, Wildride, Zalaga, Grand Master
  Chess; Jetpac repeated).
- Carrying `rand_state` in the state (taken inside VICE's save trap, with
  the snapshot, since the trap runs the CPU on to an instruction boundary)
  doesn't fix it. Nor does carrying `keyboard_latch_timestamp` as well,
  the time the next key event is set after. A build with a fixed key delay
  in place of `KEYBOARD_RAND` repeats immediate restores but not longer
  ones either.
- What is left outside the snapshot in `keyboard.c`: the queue of host key
  events (`kbd_queue`, its read and write positions) that
  `keyboard_alarm_handler` looks back through to release an earlier press
  of the same key, the last event `kbd_queue_pushkey` drops repeats of
  (statics), the latched matrix (`latch_keyarr`, `latch_rev_keyarr`), and
  the alarm that latches it. And one state, Fist II's at frame 1010 after
  keys, diverged on the very next frame even when restored at once and with
  the fixed delay: some other state is missing there too (a load through
  VICE's kernal traps in progress is the first suspect), not traced.

So carrying VICE's hidden state piece by piece is a hunt. The cleaner patch
for a bot is to take the queue out of the path: the libretro port's key
events (`retro_key_down`/`retro_key_up` in `libretro/libretro-mapper.c`,
then `kbd_handle_keydown`) set the keyboard matrix (`keyarr`,
`rev_keyarr`, which the snapshot does hold) directly before the frame
runs, with no delay, no queue and no alarm. A person typing loses VICE's
spread of key timings, which a frontend that presses keys on frame
boundaries never had anyway. Every C64 recipe with a key press changes,
as the clock pin's change did. Then run the walk set with `state_repeats`
checked at every state instead of one, find what Fist II's frame 1010 is
missing, and when every restore repeats set `twice=False` for the patched
core. Effort: a day or two for the patch and its check, more if the
Fist II case is a load in progress. Saving: a third of a native capture's
CPU, and no more takes marked `drifts`.

**5. A lazy VIC-II pixel pipeline** (judged too large here, and built since as
`0003`: "What was built on top of 0001"). The per-cycle pipeline is 35%
of x64sc's emulation, and on a frame nobody sees only its collision results
matter. A version that, on skipped frames, runs the sprite pipeline and the
graphics foreground mask only on cycles where a sprite is active, and
catches the graphics shift registers up otherwise, could save a good part of
that. But the pipeline's registers are in the snapshot, so a state saved on
a skipped frame must equal one saved on a drawn frame, and every edge case
(sprite crunch, the grey dot, mode changes mid-character) would need its own
check. Weeks, with real risk to the exactness that is the reason to run
x64sc rather than x64.

**6. x64, already measured.** VICE's line-based C64 runs the emulation 4.5
times as fast (c64.md, "Speed") but isn't cycle exact. Patches 1 and 3 do
less there: its frame is cheap (0.27 ms on Wildride against x64sc's 1.23),
patch 1 saves 5% of it, and its sound is fast-sampled, so patch 3 as first
written saved nothing. `0002` does: half of x64's emulation with it.

**Not worth doing.** More states, to shorten the run back to a frame after a
restore: the counts above show those frames are few. A cheaper
`retro_serialize_size`: the Rust frontend can ask it once per line, and a
call is 0.03 ms. VICE's own frame skip and warp (`vsync_should_skip_frame`)
skip only layer 3; another agent measured those settings.

## What was built on top of 0001 (2026-12-17)

**`0002`, the silent SID reworked.** The agent that offered 0001's sound part
upstream found its fault: 0001 clocked every cycle VICE asked for, where VICE
stops once its sound buffer is full and drops the rest. One instance of the
core never meets that; a state loaded into a second instance, whose clock is
far behind, does. A bare frontend with two instances showed it: in four ways
of passing states between them, 650 frames each, 0001's RAM differed from the
unpatched core's on up to all 650 frames, under resampling and interpolation.
`0002` follows libretro/vice-libretro#579: VICE's loop over samples and its
count of cycles stay, and only the filters, the output and the resampling go.
It differs on none, in all three sampling modes.

- It acts on the call's hard disable audio bit (8), which our host answers on
  every frame (`retro::host`). `libretro.h` says no state is saved while that
  bit is set; we do save them, and it is safe here: a VICE snapshot doesn't
  hold the filters' state, and no register a program reads depends on it.
- The voices are clocked from event to event and not cycle by cycle. A
  separate test ran both ways side by side on random register writes, both SID
  models and every sampling mode: the same over 1,362 million cycles.
- The filters' tables, 4 to 8% of a whole capture and built again in every
  process, are built when a sound is first made. A SID built silent and heard
  later gives the same samples as one built to be heard.
- Fast sampling keeps its steps and loses only its filters, which is why x64
  saves now.

**`0003`, the VIC-II's unseen pixels.** The pipeline was 35% of the emulation.
On a line nobody will see, or behind a closed border, only what it leaves
behind matters. With the video mode steady, a cycle's 8 pixels are one step;
where sprites are drawn there, each sprite gives a mask of its 8 pixels and
the collisions come from the masks; where the graphics do show, a byte is
drawn from a table. Anything else (a mode change, a sprite starting, halting
or being loaded in that cycle) takes the old path. The first and last raster
lines always do, since the pipe there may hold the other frame's pixels.

**`0004`** ends a crash: VICE frees the name of a dump it can't autostart, and
the libretro port frees it again. Two of 310 library dumps tried died of it.

**Checked**, on the cores `cores build` makes from these patches: `dev purity`
against the pins, 60 of 60 dumps the same over 6,000 frames on x64sc, with
fire and without, and 60 of 60 on x64 with fire.

| Core | Against the pin, median | Range |
|---|---|---|
| x64sc, 0001 to 0004 | 61.5% less emulation (61.2% with fire) | 52.7 to 78.3% |
| x64, 0001, 0002 and 0004 | 50.0% (with fire) | 41.7 to 68.7% |

Six games walked whole on x64sc, twice each in turn, 6 at once: 0.93 ms of
CPU a frame with 0001 alone, 0.48 with all four.

**What didn't pay:**

- *The CPU loop run a whole frame a call,* with the 6510's registers in
  locals: pure, and no faster (0.513 ms a frame against 0.507). Not kept.
- *The alarms, the CIAs and the memory tables:* each is under 2% of what is
  left, spread over many small functions.
- *The drive:* nothing runs in it unless it is a true 1541, whose CPU and disk
  are 5 and 4% of such a walk. Its motor's sound (1.7%) is gone with `0002`.
- What is left is spread thin. In the last profile (two games, before the
  sprite masks and the table) the VIC-II's drawing was 22 to 34%, its own
  cycle 16%, its fetches about 12% and the 6510 11%.

## The other pinned cores

None asks `GET_AUDIO_VIDEO_ENABLE` today. Their captures cost 5 to 17 s of
CPU against the C64's 76 (c64.md, "Speed"), so none is worth patching for
speed before the frontend is native. Read in their sources at the pins, not
built or measured:

- **fceumm** already has a skip: `FCEUI_Emulate(&gfx, &sound, &ssize, skip)`
  (`src/fceu.c`, which skips the PPU's line rendering), and its libretro
  port always passes 0 (`src/drivers/libretro/libretro.c`). At the pin,
  however, `FCEUPPU_Loop(skip)` never reads its `skip` (`src/ppu.c:1253`,
  read 2026-12-24; only `skip_7bit_overclocking` is checked): every line is
  still rendered, so honouring the call through it saves only the palette
  copy into the frontend's buffer (`retro_run_blit`), a few percent at most.
  A real skip means patching the PPU, with the same purity check on sprite 0
  hits and mapper scanline counters. Measured on 34 library dumps
  (`titleset-before`, 2026-12-24): total CPU median 4.53 s (mean 20.87 s),
  emulation 67.0% median (66.3% mean), non-emulation 1.40 s median (7.59 s
  mean). It exposes the NES's 2 KB of RAM; the nametables and pattern tables
  (the NES's "screen state") are not exposed.
- **gambatte** draws each pixel into the frontend's buffer as the PPU runs
  (`gb.runFor(video_buf, ...)`), so skipping a frame means a PPU change;
  small gain. Measured (2026-12-24): GB (15 dumps, `titleset-before`) total
  median 10.53 s (mean 10.88 s), emulation 76.2% median (76.3% mean); GBC
  (390 dumps, `by-game-pads`) total median 1.65 s (mean 5.34 s), emulation
  90.2% median (89.3% mean), non-emulation only 0.15 s median (0.65 s mean).
  It exposes RAM bank 0 only, not VRAM or OAM, which would be a few lines to
  add (`RETRO_MEMORY_VIDEO_RAM`), but there is no text walker on GB/GBC to
  use it.
- **Fuse** exposes no memory at all (`retro_get_memory_data` returns NULL).
  A Spectrum's screen is 6,912 bytes at $4000 plus the border colour, so
  exposing RAM (a few lines) gives the whole screen state, mid-frame border
  and multicolour effects aside. Measured on 399 dumps (`by-game-zx`,
  2026-12-24): total median 3.59 s (mean 10.36 s), emulation 78.5% median
  (75.3% mean), non-emulation 0.40 s median (3.65 s mean, mostly search).
  Reading text/screens from RAM instead of pixels saves at most part of that
  0.40 s median: not worth maintaining a Fuse patch when `0001` and `0002`
  already keep the median dump at 4.1 s.
- **DOSBox Pure** exposes no memory and runs its own frame skip
  (`DBP_NeedFrameSkip`, `render.frameskip`) on its own thread. Exposing the
  text-mode buffer (B800) and the video mode would let DOS's text be read
  from memory. Measured on 302 dumps (`library-dos`, 2026-12-24): total
  median 18.26 s (mean 23.50 s), emulation 94.5% median (93.5% mean),
  non-emulation only 1.06 s median (1.31 s mean). Reading B800 saves at most
  a few percent: not worth a core patch.

Conclusion (2026-12-24, Waybill da448e8c): none of the four cheap hooks
justifies a core patch. FCEUmm's `skip` is a no-op at the pin, and on GBC,
ZX and DOS emulation is 79 to 95% of CPU while non-emulation (pixel checks,
text reads, PNG writes) is 0.15 to 1.06 s median.

## Keeping the patches and the GPL

VICE is GPL-2.0-or-later; a patch to it is a derived work and carries the
same licence, while this repo is MIT. The patches live in
[`cores/patches/vice/`](../cores/patches/vice/), a folder per source rather
than per core, with a [README](../cores/patches/README.md) saying so.

`cores.toml` lists each core's patches in order, by file, sha256 and whether
they change frames. `picture-disc cores build` applies them with `git
apply` after the checkout and records them in the build record, so a recipe
names the patched build (`core_patches`; its `core_commit` alone would no
longer say what was run). [rust.md](rust.md), "How a patched core is named",
has the rules, and [setup.md](setup.md) the commands. The patches are
published with the repo, which covers the GPL's source offer for anyone who
receives a built core, and the cores remain built by whoever captures, as
before. A narrower silent SID was offered upstream on 2026-12-17
([vice-libretro#579](https://github.com/libretro/vice-libretro/pull/579)): it
acts only on the call's "hard disable audio" bit and keeps VICE's sample
count, and it leaves patch 1 out. `0002` brings ours in line with it.

## How it fits a Rust frontend

The frontend loads the `.so` itself and answers the environment calls, so
the patches cost it one more answer:

- Answer `GET_AUDIO_VIDEO_ENABLE` from the frame about to run: video for
  every sample frame (every 6th), the frames it means to keep and the state
  check frame, and never audio. It knows them before the run starts; a
  NULL frame means nothing new.
- Read the fetch log, when patch 2 exists, through `retro_get_memory_data`
  on each sample frame, as the walker reads RAM now.
- Keep a state per sample second as now; with patch 4 they are trusted and
  there is no second run.
- The pinned clock (the `time()` slot in the core's GOT, `retro::clock`) stays
  as it is. With keys fed straight into the matrix (patch 4) nothing
  random is drawn for keys any more, but the processor port still draws on
  the generator, so the pin stays.

Expected, from the five counted captures: about 10,700 frames for the
first run and 4,900 for the second, 19 s of emulation at 1.23 ms a frame.
With the silent SID, 13 s; without the second run as well, 9 s. That is
about half, before any change to the picking.
