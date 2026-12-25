# The Amiga

Added 2026-12-23 with the other systems the review board had listed as not
started. This note keeps how an Amiga game runs and what the first games
showed.

## How an Amiga game runs

- **PUAE at its pin** (GPL-2.0-or-later). Its makefile links no libm on
  Linux, where RetroArch carries one; the pin's `make` adds it.
- **Kickstart 1.3 and 3.1**, which the core needs and doesn't carry:
  `kick34005.A500` and `kick40068.A1200`, found under their own names or
  RetroBIOS's (`bios-retrobios/Commodore/Amiga` on rime, which
  `run::bios_dirs` searches). The `Kickstart 1.3.rom` in rime's
  `library/BIOS` is a 512 KB file of another hash and isn't taken.
- **The machine from the dump** (`puae_model` `auto`): an A500 for a floppy,
  an A1200 when the path says AGA. The name stays the library's
  (`plain_name` off), so a folder's "(AGA)" reaches the core.
- **A game is a folder** of rime's `amiga` library, played by game
  (`BY_GAME=1`, docs/batches.md): the first disk boots, and a game's other
  disks are in drives 1 to 3 (`puae_floppy_multidrive`) when their names mark
  them as its sides.
- **The pad**: B is the joystick's fire, which starts most games; A is the
  left mouse button (a virus checker's bootblock waits on "left mouse to
  boot"); Start is Return, X Space and Y F1. Select would bring up PUAE's
  keyboard and is never pressed.
- **4:3** (`aspect`), with PUAE's status bar off.

## The first games (2026-12-23)

Seven games from rime's library on the desktop: Stunt Car Racer, Zeewolf,
Pinball Dreams, Shadow of the Beast, Speedball 2, Bomb Busters and Another
World. Every one gave a title; two gave gameplay. What stopped the rest:

- A virus checker's bootblock that waits on the left mouse button (Zeewolf,
  Shadow of the Beast): A is that button since.
- A crack intro that runs until a key (Speedball 2), and a protection screen
  that asks for a code from the manual (Another World).
- A disk that isn't the first (Shadow of the Beast's folder names its disks
  `BEAST1-1` and `BEAST1-2`, no mark the sides rule knows).

A dump took a median 296 s of CPU, most of it the search for play that wasn't
found. The search runs a fixed number of frames, so `search_seconds` is only
its CPU limit: 1,200 s, since a place takes 1.6 to 3 times the desktop's time
(360 s killed 44 of hoarfrost's first 54 games).

A state is about 1.2 MB and the search keeps many, so a long one needs more
than 1.5 GB: Accordion and 3D World Tennis ran out after some 900 restores
("core couldn't restore a state": PUAE couldn't allocate the next one) and
peak at 2.1 and 2.4 GB. The limit is 3 GB.

## Where a capture's time goes (2026-12-25)

A capture ran about 182,000 frames, 91% of them the search for play, about 900 CPU seconds on
a place. Of 851 judged dumps 158 gave a gameplay picture (85 of those from the search); the 693
that gave none took 130 of 155 CPU hours. Fifty of them were captured again with each find of the
search logged, 30 whose judged picture came from the search and 20 with none:

| search frames | CPU per capture | judged pictures kept | games keeping one |
|---|---|---|---|
| 150,000 | 1.00 | 39 of 39 | 30 of 30 |
| 90,000 | 0.70 | 38 | 29 |
| 60,000 | 0.54 | 33 | 26 |
| 45,000 | 0.45 | 28 | 23 |
| 30,000 | 0.35 | 25 | 22 |
| 15,000 | 0.25 | 18 | 17 |

The Amiga's budget is 60,000 (`System.search_frames`). Counting the games whose picture needs no
search, that keeps about 93% of games with gameplay at 1.85 times the games an hour.

