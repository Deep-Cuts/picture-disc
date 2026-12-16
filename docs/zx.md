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
  skill level 1 to 9), so they stay unplugged. Keys go to the core's
  keyboard on port 2, named as the C64's are (`k:space`, `k:return`,
  `k:1`; `k:shift` and `k:ctrl` are Caps Shift and Symbol Shift).
- **The walk** waits while the border stripes (a tape loading), then tries
  Space, fire held half a second, Enter, 1, 0, N, Y, A and 2. A press took
  when 15% of what shows changed, not of the whole screen: a Spectrum
  game's first screen of play is mostly black (ZalaXa's Space changed 5% of
  the grid).
- **Measures read inside the border.** Motion, signatures and the rules see
  the 256 by 192 screen; takes keep the whole frame, border and all.
- **Pokes** hold right then left, and up then down, keeping a walk's other
  keys (Snake ignores a turn back on itself, and a poke that let go of
  Enter compared two menus).
- **Saved states**: Fuse's state saved before the first frame never
  restores, so a Spectrum line keeps no state 0 and samples from its first
  saved state. Fuse keeps the keyboard and joystick outside its state:
  restoring after a frame with a key down left it down, so `Core.restore`
  first runs one frame with nothing held.

## Titles

- **The loading screen is the first title.** A tape block of exactly 6912
  bytes is a screen. Every frame up to the walk's first press is compared
  with the tape's screens (every 4th pixel, 99% agreeing, FLASH cells left
  out), and the second frame running that shows one is kept, as the core
  drew it, as a title of its own line (`loading`). Snapshots have none.
- **The ROM-font text check.** The generic glyph check calls attribute
  graphics text (GLAZX's title read 228 of 355 cells as glyphs), so the
  Spectrum counts only cells showing a character of the 48K ROM's font,
  kept as 95 fingerprints, not the font. A BASIC listing measured 87 of 87
  cells; GLAZX's title 3 of 345, Snake's menu (its own font) 9 of 175.
- **A frame round the screen isn't a logo.** GLAZX's logo cycles its
  colours, so the title's fixed part was only the red frame drawn round
  every screen, and every screen of play "still showed the title". Straight
  runs of the fixed part across half the screen or more are left out on
  walked and scripted lines (`takes.frame_lines`).
- **Play may wait for a key** (`waits`): the first screen a press reached
  counts as play even when it holds still.

## What it reached

On six freely licensed games, walked (120 s each):

| Game | File | Title | Gameplay |
|---|---|---|---|
| Snake 1.01 | `.tzx` | its menu | the first level (it dies in 1.5 s, so one take) |
| Tetris 1.00 | `.tzx` | its menu | play |
| GLAZX 1.0 | `.tap` | the loading screen, then the logo page | none walked; play with its script |
| 3D Dungeon | `.z80` | none | none |
| A World of One-Way 0.41 | `.tap` | the ASM 2021 contest splash, not the game's | none |
| 666 | `.tap` | a story page in its own Cyrillic font | none |

ZalaXa (whose engine's licence is unclear, so it is not in the tests) had
no title: its stars-and-logo title is too sparse for the blank rule.

The misses:

- **GLAZX** needs 1 on its title (keyboard) and 0 on its map menu; the walk
  presses 1 again there and lands in a menu of modes that wants F. Its
  per-dump script (`tests/scripts/zx/<sha1>.json`, the form a batch reads
  from the work folder's `scripts/zx/`) reaches play.
- **3D Dungeon** is a BASIC listing; Enter runs it, but its dungeon view
  blinks a few cells every 1.5 s, too little for the moving rules and too
  much for the still fallback.
- **A World of One-Way**: its menu is a few words on black, blank to the
  title rules, so the still fallback took the contest splash.
- **666** reads a Sinclair joystick or 5 to 8, so the pokes never answer.
- **Turbo loaders** longer than 120 s were not met here but will be in a
  library.

## Cost

About 3 to 4 s of CPU for a 120 s run (1.5 to 2 s a minute of game, a
quarter of the C64's), 68 MB at its peak, a 49 KB state. Takes are 0.6 to
2.5 KB. Not measured on the owner's library.

## Tests

Snake, GLAZX and 3D Dungeon are in `tests/roms/` (MIT; GLAZX's art is
CC-BY-SA 3.0, its SOURCE says what else is in it), with fixtures
(`tests/test_pick.py`) and live runs at the pin (`tests/test_cores.py`).
`tests/test_zx.py` covers tapes, loading screens, the font check, the
keyboard and the walk with no core.
