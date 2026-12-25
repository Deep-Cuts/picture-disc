# The ZX Spectrum

Built for phase 9 (3687899d, 2026-12-15) on the C64 walker's model: a
120 s run, a walk past loaders and menus, the title from the last screen
the walk left. This note keeps how the Spectrum runs and what it reached on
freely licensed homebrew. No owner's dump was run.

## How a Spectrum game runs

- **Fuse at its pin** (`17dc553`), a 48K by default. Fuse picks a 128K by
  itself from a TZX hardware block or a "(128K)" in the file name; the core
  is told the dump is `game.<ext>`, so a renamed file gives the same frames.
  A 128K-only `.tap` with no such hint needs a script pinning
  `fuse_machine`. `.tap`, `.tzx`, `.z80`, `.sna` and `.szx` are read; a
  `.tap` with the C64's `C64-TAPE-RAW` header is a C64 tape, any other a
  Spectrum one (`systems.by_extension`), and `capture --system c64` refuses a
  Spectrum tape.
- **Tapes load through Fuse's ROM traps** (`fuse_fast_load`): a standard
  tape loads in a few frames. A turbo loader runs in real time, and one
  longer than the run never gets to play.
- **The pad is a Kempston joystick** on port 1, with Q, A, O, P and W, A, S,
  D held with its directions (`systems.System.wiring`). The cursor and
  Sinclair joysticks are number keys, which menus read as choices (Snake's
  skill level 1 to 9), so the pad leaves them out; only the pokes try them
  (below). Keys go to the core's keyboard on port 2, named as the C64's are
  (`k:space`, `k:return`, `k:1`; `k:shift` and `k:ctrl` are Caps Shift and
  Symbol Shift).
- **The walk** waits while the border stripes (a tape loading), then tries
  Space, fire held half a second, Enter, 1, 0, N, Y, A and 2. A press took
  when 15% of what shows changed, not of the whole screen: a Spectrum
  game's first screen of play is mostly black (ZalaXa's Space changed 5% of
  the grid). It must also change more than the screen changed by itself in
  the 3 s before the press (2026-12-16): One-Way's menu cycles its title's
  colours, 29% of what shows, so every Space "took" and the walk never got
  to its 1 (Start).
- **Measures read inside the border.** Motion, signatures and the rules see
  the 256 by 192 screen; takes keep the whole frame, border and all.
- **Blank is read by cells** (`System.cells`, `frames.empty_cells`, 2026-12-16):
  bg is the share of the 768 attribute cells holding nothing but the
  commonest colour, not the share of pixels. A menu of a few words on black
  is 2% ink, blank by pixels (One-Way's read 0.985), and 10% of the cells
  (0.897 by cells). It costs about 0.3 ms a sample.
- **Pokes** hold right then left, and up then down, keeping a walk's other
  keys (Snake ignores a turn back on itself, and a poke that let go of
  Enter compared two menus). Then the number-key joysticks, each pair on
  its own: the cursor keys (8 and 5) and both Sinclair ports (7 and 6, 2
  and 1). A menu reads number keys as its choices, so such a pair answers
  only when holding each key goes further than tapping it, and neither key,
  held or tapped, takes the screen 8% (`probe.LEFT`) from where pressing
  nothing leaves it. On One-Way's menu holding 1 started the game, 45%
  away; on its contest splash any key left for the menu, 19% away. BASIC's own screen answering (its prompt typing P or O)
  isn't play. A number pair is held and tapped only after the line's own
  number keys in the poke's second are let go (2026-12-16): with Snake's
  script pressing 1 at frame 300 and Enter at 400, a poke on the menu at 360
  held 2 over the 1, the menu read the 1 while both were down, so tapping
  and holding 2 differed and the menu was taken for play. Now that run
  keeps the menu as its title and play after Enter. A pair doesn't answer
  either when both its screens are screens the line shows by itself, with
  nothing held, from the poke's state to a second after it
  (`Session._only_timing`, 2026-12-16): a compiled BASIC loop runs slower
  while a key is down, so ParaZXland's "Press any key to start" bar cycled
  its colours out of step and its menu drew itself more slowly, and both
  were taken for play. Walked, ParaZXland's snapshot now keeps its intro
  picture as its title (it had none). Nor is a pair play when the attribute
  cells that differ between its two screens show letters on either more
  than they show anything else (`zx.changed_words`): letters of the ROM's
  font, or a game's own when the screen shows one (ten shapes repeating, as
  `font_text` reads), 2026-12-16. ParaZXland's menu cursor moves over its
  words, and its drawing menu toggles them ("OFF" to "ON"): neither is kept
  as play now, and four takes of the game are (a parachutist falling past
  the cliffs, and a game-over screen wiping in, wrongly). Asking up and
  down to go on changing once let go, as DOS does (`System.goes_on`), was
  tried too, but One-Way's play stops when the keys are let go and was
  lost, so the Spectrum doesn't ask it.
- **A still screen is poked again, held longer** (`System.poke_longer`,
  2026-12-16): when no pair answered on a screen holding still, the pairs
  are tried again from the state a second further back, so each key is
  held for two seconds or so. 3D Dungeon reads its keys only now and then
  (its view swaps a picture every 1.5 s): walked again locally, views at
  frames 1272 and 2358 that didn't answer a second's poke answered, and
  one `story` reject of two went. It still keeps three views, not four:
  the others are within the variety rule's 20% of those. It cost 3D Dungeon
  2.3 s of CPU (9.7 to 12.0 s), One-Way 0.6 s and 666 1.4 s; neither test
  game's pokes changed. Not on DOS: tried there, it changed no take on the
  seven DOS test games and cost up to 5 s (ZZT 27.8 to 32.8 s, Mistral
  19.0 to 21.7 s).
- **Saved states**: Fuse's state saved before the first frame never
  restores, so a Spectrum line keeps no state 0 and samples from its first
  saved state. Fuse keeps the keyboard and joystick outside its state:
  restoring after a frame with a key down left it down, so `Core.restore`
  first runs one frame with nothing held.

## Titles

- **The walk's first screen left is the title** (2026-12-18), where it was the
  last: the last is often a menu, a key page or a game over
  ([missing-pictures.md](missing-pictures.md), cause 1). It costs the games that
  open on a splash of someone else's: One Way's title is now its contest's, not
  its menu.
- **The walk reads menus in the ROM's font** (`zx::read`, `walk::ask::spectrum`,
  2026-12-18) and presses the key of the START line, then the Kempston's or the
  keyboard's. What only BASIC writes (`zx::BASIC_SAID`) tells its screens from
  a game's menu.
- **The loading screen is the first title.** A tape block of exactly 6912
  bytes is a screen. Every frame up to the walk's first press is compared
  with the tape's screens (every 4th pixel, 99% agreeing, FLASH cells left
  out), and the second frame running that shows one is kept, as the core
  drew it, as a title of its own line (`loading`). A screen that shows for
  one frame only is kept too: 666's loader puts it up and the game's code,
  loaded by the next trap, clears it the frame after. So the watch saves a
  state every frame it looks (0.02 ms each), and the line runs one frame
  from the state before. Snapshots have none.
  On 2026-12-24 Fuse's whole-state patch (`cores/patches/fuse/0002-whole-states.patch`)
  was confirmed on both Switchyard places: `dev repeats` passed 40 of 40
  Spectrum dumps (4,800 states, zero mismatches) on both hoarfrost and rime.
- **BASIC's own screen is no title** (`zx.basic_screen`, reason `boot`): a
  page of nothing but the ROM's font in black on BASIC's white, border and
  all, as a snapshot's listing or a loader's "Program:" lines show. 3D
  Dungeon's listing was blank by pixels; by cells it is a page, and it is
  the screen Enter left.
- **The ROM-font text check.** The generic glyph check calls attribute
  graphics text (GLAZX's title read 228 of 355 cells as glyphs), so the
  Spectrum counts only cells showing a character of the 48K ROM's font,
  kept as 95 fingerprints, not the font. A BASIC listing measured 87 of 87
  cells; GLAZX's title 3 of 345, Snake's menu (its own font) 9 of 175.
- **A game's own font counts by its letters repeating** (`zx.font_text`,
  2026-12-16). A cell whose ink could be a letter (4 to 40 pixels, clear of
  one side column and of the top or bottom row, the gaps a font leaves) and
  whose shape shows on another cell too is a glyph, when 10 shapes or more
  repeat so: an alphabet, not a few tiles or pills over and over. 666's
  tutorial page, in its own Cyrillic font, read 275 of 407 cells, and GLAZX's
  map menu 146 of 255; play read 0 to 19% (GLAZX's round 136 of 723, 3D
  Dungeon's views 69 to 111 of 600 or so), GLAZX's title 3 of 345, and
  ParaZXland's menu, a parachute under a few lines, 102 of 209, just under
  half. Snake's menu, in a narrow font that doesn't sit in the cells, reads
  9 of 175 still.
- **A frame round the screen isn't a logo.** GLAZX's logo cycles its
  colours, so the title's fixed part was only the red frame drawn round
  every screen, and every screen of play "still showed the title". Straight
  runs of the fixed part across half the screen or more are left out on
  walked and scripted lines (`takes.frame_lines`).
- **Play may wait for a key** (`waits`): the first screen a press reached
  counts as play even when it holds still.

## Looking past the walk (2026-12-19)

A walk presses its way down one road, and 4,305 games had no gameplay, no title or neither
from it (the numbers are in [missing-pictures.md](missing-pictures.md), cause 13). They are
searched like the C64's ([c64.md](c64.md), "Looking past the walk"): from the states the walk
saved, screen by screen, when fewer than half of the kept gameplay takes play or there is no
title. `pick/explore.rs` does that for both, and `pick/spectrum.rs` holds what is the
Spectrum's own. Fuse gives no memory to read, so everything is told from the screen.

- **Questions.** BASIC's INPUT waits with a letter that flashes (L, C, G or E), so two frames
  16 apart tell a question from a menu (`zx::cursor`). It is answered with a line and ENTER:
  what its words say first (the ends of a range, the letters it lists, a name), then 1, N, 2, Y
  and the like. The walk has often typed `10nya2` there already, so the line is emptied first,
  with EDIT, or with DELETE between quotes, where EDIT takes the quotes as well.
- **BASIC's own prompt** is a flashing K, and the search turns back there, as it does at a report
  (`0 OK, 0:1`) and at three lines or more of a program. Where the game changed the letters none
  of that can be read: then P is pressed, which types PRINT at the prompt and one letter in a
  question.
- **Menus** get the keys their words name (`PRESS 'S'`, also with Caps Shift, as some games in
  BASIC look for a capital), each line's key with 0 and ENTER after it, and a whole set of keys
  where they ask for new ones. Then 28 moves a person would try. What is chosen stays chosen,
  so the digits set a menu up and one after them starts it.
- **Places** are told apart by their words as well as their picture, as one page of text looks
  like another in 16 by 12 cells. Each starts at the first state of its screen and, when it
  stayed, at up to four more: some games are over in two seconds.
- **Loads** are waited out: a blank screen, `Program: name`, and a border whose stripes move.
- **Hands.** Play is looked for with 13 of them: the Kempston stick with O, P, Q and A, the
  cursor keys, both Sinclair sticks, and nine sets of letters. The walk's pad holds P and D at
  once, and BASIC's INKEY$ is empty while two keys are down, so the others press one key at a
  time. All hands at once is no short cut for the same reason.
- **What play is.** As on the C64, a direction held has to move something in many places. Games
  in BASIC go a step every few frames, so steps count too (`slow` in the facts). Not play: a key
  that only types (what changed is on the same row or two whatever the key, or its letter shows
  more often), one that changes words only, and a screen that any key moves on.
- **Adventures** draw their own letters as often as not, so they are told by what typing does:
  each letter of LOOK shows beside the one before, the line gets an answer, and so does N.
- **Games played by answering.** When nothing plays, the furthest picture past the title that a
  question is asked on, or that a key changes, is kept (`asks`, `board`): word games, strategy
  games and quizzes have nothing else to show. A menu's or a title's words rule it out.
- **Titles.** The first screen still comes first. One found later is a title only when it is up
  in the first five seconds or has the words of one, and a title the game comes back to after
  play is no gameplay.
- **Cost.** 200,000 frames at most, and 20,000 more once something plays on.

## What it reached

On six freely licensed games, walked (120 s each) on 2026-12-15, and the
five in the tests again on 2026-12-16 after the changes above (Tetris was
not run again):

| Game | File | Title | Gameplay |
|---|---|---|---|
| Snake 1.01 | `.tzx` | its menu | the first level (it dies in 1.5 s, so one take); with its script, the snake grown halfway round the field |
| Tetris 1.00 | `.tzx` | its menu | play (2026-12-15) |
| GLAZX 1.0 | `.tap` | the loading screen, then the logo page | none walked; a round with its script |
| 3D Dungeon | `.z80` | none: its BASIC listing is turned down | three dungeon views |
| A World of One-Way 0.41 | `.tap` | its menu, a few words on black | its first level |
| 666 Alpha1 | `.tap` | the loading screen (its tutorial page, in its own Cyrillic font, is turned down as `text` since 2026-12-16) | the bike ride |

On 2026-12-15 3D Dungeon had nothing, One-Way kept its ASM 2021 contest
splash and no play, and 666 a story page and no play.

What held 666 back was not its keys: its bike ride answers O and P (the
Kempston's pair). Its story pages ignore the walk's keys, and the pokes
after each press spent all 24 on them before the ride
(`probe.first_play` now skips a screen an earlier press left that didn't
answer), and the tutorial page gave way to the ride with no cut, so the
title's "logo" was every cell the two share (it now ends at the press that
left the title). No test game needs the number-key pokes; a made-up one
covers them (`crates/disc/tests/zx.rs`).

ZalaXa (whose engine's licence is unclear, so it is not in the tests and
was not run again) had no title on 2026-12-15: its stars-and-logo title was
too sparse for the blank rule, which now reads cells.

The misses:

- **GLAZX** needs 1 on its title (keyboard) and 0 on its map menu; the walk
  presses 1 again there and lands in a menu of modes that wants F. A
  per-dump script (the form a batch reads from the work folder's
  `scripts/zx/<sha1>.json`) reached play.
- **Snake** dies 1.5 s into its first level: the walk starts it at skill 5
  and doesn't steer. Its script (`tests/scripts/zx/<sha1>.json`) picks
  level 1, steers round the field for the whole run on the snake's own W, A,
  S and D (the pad's Down holds A too, which Snake reads as Left) and eats
  twice. It still keeps one take of play: a small snake on an empty field
  looks the same all round.
- **3D Dungeon** keeps three views of play, not four: two others didn't
  answer a second's poke (`story`). Poked again for longer (above), one
  still doesn't, and the rest are near twins of the three.
- **Turbo loaders** longer than 120 s were not met here; in the owner's
  library they are rare (below).

## Cost

About 4 to 12 s of CPU for a 120 s run (2 to 5 s a minute of game; 3D
Dungeon the most, for its pokes and renders), up from 3 to 4 s before
2026-12-16's pokes and cells, 68 MB at its peak, a 49 KB state. Takes are
0.6 to 2.5 KB.

On 53 files (these games and 46 library dumps, 2026-12-17) the Python build took
7.25 s at the median and the Rust build 1.01 s, for the same reports, takes
and PNGs ([rust.md](rust.md), "What the Spectrum port measured").

### On the owner's library (Waybill 210762ef)

Read from the by-game run of rime's Spectrum library on hoarfrost
(`/scratch/picture-disc/by-game-zx`, 2026-12-18, Fuse with 0001 and the
whole states, 120 s walks): 27,212 runs of 19,973 dumps, 19,971 reports
(19,914 ok).

- **Cost:** 4.1 s of CPU a dump at the median, 23.9 s at the 90th
  percentile, 75.6 s at the 99th and 279.6 s at most; 9.6 s on average. Snapshots
  (`.sna`, `.z80`) are the cheap half; tapes load in real time where fast
  loading can't skip their loader.
- **Runs that end before play:** 56 dumps (0.3%) still passed the CPU
  limit after their retries, most of them tapes with a custom or turbo
  loader that runs in real time (Double Dragon, Shinobi, Sonic Boom: task
  bde5ad2e), and one crashed Fuse. Of the 7,995 tapes with ok reports, 2,141
  walks ended stuck and 34 never left the machine's screen; 5,700 have no
  picture of play and 1,273 no title (715 neither), mostly menus and keys the
  walk doesn't answer rather than loading.
- **128K-only tapes:** Fuse took a 128K by itself for every `.tap` named
  "(128K)" (151 ok reports, 44 with both pictures). Of the 2,780 other `.tap`
  files, 199 gave no picture at all: that is the most that could need a
  script pinning `fuse_machine` (or another fix); the 128K ones among them
  aren't told apart in the reports, since the recipe keeps the option's
  value (48K), not the machine Fuse switched to.
- **Re-run of the 57 failures (Waybill bde5ad2e, 2026-12-24):** the 61 entries
  (57 unique sha1s) from `by-game-zx` were batched again on rime at 4 jobs:
  4 now capture both a title and gameplay (`Nigel Mansell's Grand Prix` Erbe
  at 81.3 s and Martech at 143.9 s, `Prince of Persia (ru)` at 45.9 s, and
  `Shadow Warriors` at 36.2 s), 1 still crashes Fuse with `SIGSEGV`
  (`Slubberdegullion (2009)(Cronosoft [2])[Demo].z80`, `09e89f59e8f6`), and
  52 custom/turbo-loader tapes still hit `SIGXCPU` (0.2% of the library,
  ruled not worth further Fuse patches). Solo uncontended runs on rime
  confirmed `Fivers! (1990)(Outlet).tap` and `Formula One (1984)(Spirit
  Software)(aka Formula 1 Simulator).tap` both still hit `SIGXCPU` alone;
  both games also have `.sna`/`.z80` snapshots in the library.

## Tests

Snake (MIT), A World of One-Way (Apache-2.0) and 666 (ISC) are in
`tests/roms/`, with fixtures (`crates/disc/tests/pick.rs`) and live runs at the
pin (`crates/disc/tests/capture.rs`): One-Way, 666 and Snake's `.z80` snapshot
(below) walked, Snake's tape by its per-dump script
(`tests/scripts/zx/<sha1>.json`), so a script on a real Spectrum line stays
covered.

GLAZX and 3D Dungeon were taken out on 2026-12-16 (they stay in git
history). GLAZX's README credits "tiles from some retro games", a font from
the NES game "I can remember" and others' music. 3D Dungeon is a demake of
Eye of the Beholder: its screen, its compass and its party (Dohrum, Tod
Uphill) are that game's, and its sources keep a `Gif_original` folder of
the pictures it converted. Neither is clearly the author's own art, so
neither may be in a public repository. No openly licensed Spectrum game was
found to take GLAZX's place: ParaZXland (GPL-3.0) built its loading screen
from Craiyon pictures, No Future's loading screen and tune have
no stated source, and 7.7.7.7's loading screen is a photograph. What they
covered is kept by Snake's script and by made-up tests
(`crates/disc/tests/pick.rs`): a frame round the screen isn't a logo, and a screen
is poked again only after the press that showed it.

A real `.z80` snapshot run went with 3D Dungeon. No openly licensed game
shipped as a snapshot was found to take its place, so Snake's tape is made
into one (`crates/disc/tests/zx.rs`, `tests/roms/snakez80`, 2026-12-16): run 250
frames under the pinned Fuse to its menu, the core's state (Fuse saves an
SZX snapshot) rewritten as a 48K `.z80` version 3, RAM and registers only.
It is made again byte for byte at the pin. Walked, it keeps the same menu
as the tape (the same take id) and its first level at skill 5. It opens on
the game, not on BASIC, so BASIC's own screen (`boot`) is met on a real
run no more; `crates/disc/tests/zx.rs` covers it with no core.

`crates/disc/tests/zx.rs` covers tapes, loading screens, the font check, BASIC's
screen, the keyboard, the number-key pokes, the snapshot's rewriting and
the walk with no core. `crates/disc/tests/explore.rs` has a made-up game in BASIC for the
search: a question, play a step at a time, and a line that any key types on.
