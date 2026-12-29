# GameCube (`gc`)

Core: `dolphin` (libretro/dolphin, pinned in `cores/cores.toml`), GPL-2.0-or-later.

- It draws with OpenGL on llvmpipe with no window ([dreamcast.md](dreamcast.md)), about 54
  frames a second on the desktop (2026-12-28), with its on-screen messages off.
- It reads Dolphin's own `Data/Sys` from `dolphin-emu/Sys` in a BIOS folder. The place image
  copies it from the pinned source; the desktop has a copy in
  `/scratch/picture-disc/bios-support`.
- Dumps: `.iso`, `.gcm`, `.rvz`; Redump "Nintendo - GameCube". No BIOS.
- One CPU thread and DSP HLE, and its clock pinned (`System.clock`), so a frame depends on the
  disc and the buttons alone. Without the pin Dolphin read the host's clock, and Soul
  Calibur II's opponent fought another way on every replay (2026-12-28).
- Some discs (both of Resident Evil 1's, Resident Evil 2, Pokemon Box) have no save state
  until they have booted, so samples wait for the first one.

- A child gets 12 GB of address space. With 8 the rules' capture of Super Smash Bros. Melee
  and Mario Kart ran out and ended in SIGABRT; with 16, Dolphin's fastmem arena fits, takes
  nearly all of it, and the first save state fails (2026-12-28).

- A take from the rules' walk, which saves and restores states as it goes, may not come out
  again from its formula (Melee, Mario Kart, Mario Power Tennis, The Simpsons on PS2;
  2026-12-28), and capturing again gives the same take that still doesn't. Name those frames
  in a script instead: its straight run replays.

## Playing by hand

Measured on the 23 dumps (2026-12-28):

- Games read the control stick, not the d-pad: press `ls:up` and the like ([hand.md](hand.md)).
- In Rogue Leader and Super Mario Strikers most frames of play don't draw the same after a
  restore (`unstable`), so name many, about every 54 frames, and keep those that hold.
- Pokemon Box needs a linked Game Boy Advance, so its pictures are its title and the screens up
  to that request. With 8 GB of address space the rules' capture of it
  ended in SIGABRT (not tried since); its script's capture and replay are fine.
- A pad's R and Z buttons are `r2` and `r`, Y is `y`. In the player `r` alone is a right click,
  so hold it instead (`r*6`). Resident Evil 2 and 0 open the status screen with `y`.
- Resident Evil 0's second disc can't start a game by itself: New Game asks for disc 1. Give the
  player and `capture --script` an `.m3u` naming disc 2 and then disc 1, and press `d:2` (held
  120) at that screen. The take is filed under disc 2, its recipe naming both discs, and what it
  shows is the game as disc 1 plays it (2026-12-28).
