# Commodore CDTV (`cdtv`)

Core: `puae`, the Amiga's ([amiga.md](amiga.md)), set to the CDTV model.

- BIOS: Kickstart 1.3 (`kick34005.A500`) and the CDTV extended ROM (`kick34005.CDTV`).
- Dumps: `.chd`, `.cue`, `.iso`; Redump list "Commodore - CDTV". Library folder `amigacdtv`.
- The first try stopped at the boot logo. The machine boots before it looks for a disc, so
  `puae_cd_startup_delayed_insert` puts the disc in during the boot animation.
- Most discs are menus worked by the mouse, so the system clicks, fires and types Return in
  turn (`mash`) as well as running the pad's rules.
- Two faults of the core's, patched (`cores/patches/puae`): a capture hung or ran out of memory
  after enough state restores, and a machine reset could crash it.
- Runs repeat from power-on only with two things (2026-12-28): the machine's battery clock
  pinned (games seed their random numbers from it), and the drive's requests served on the
  emulated machine's thread rather than one of the host's (`cores/patches/puae` 0003). Before
  them, 1 of 14 CDTV takes replayed.
- Save states still don't carry the drive over, and PUAE's aren't exact ([amiga.md](amiga.md)):
  every take is made again by a run from power-on with no save or restore (`System.straight`).
- A state holds the machine's memory, and the search's kept states need 6,144 MB.
- The machine's own screens (its logo, boot animation and the preferences screen with the clock
  and language) are known bad screens built into the binary (`crates/disc/src/screens/cdtv.tsv`):
  the search had kept the preferences screen as gameplay (2026-12-28). 3 of 3 tried reached a title
  and, with the search, some play.

## Playing one by hand (2026-12-28)

Most of the games that had "dead buttons" were being pressed too briefly. What worked:

- **Hold presses 20 to 30 frames** (`b*30`, `m:click*30`, `k:return*20`). The default 6 frames
  often don't register.
- **The mouse moves a menu's selection** even where no pointer is drawn and the joystick does
  nothing (Cubulus and Magic Serpent): `by:0,80`, then a held click.
- **More memory.** Alien Breed Tower Assault needs 2 MB of chip memory (`puae_chipmem_size`
  `"4"`), and some games of a compilation disc want fast memory too (`puae_fastmem_size`). A
  formula keeps both options.
- A game that draws the same screen with more memory, without the delayed disc insert and with
  every button is recorded in the work folder's `reasons.tsv`.
- Casino Games (Full House) still deals differently from one run to the next after the deal
  button, though its menus and its roulette replay. Its pictures are taken from screens that do.
  The likely cause, not proven: CD audio is still played by a host thread
  (`blkdev_cdimage.c`, `cdda_play_func`).

## Some takes still differ from run to run (open, 2026-12-30)

With the clock pinned, a few CDTV takes still come out different between two replays on one
machine (one dump gave 5 of 5 takes, then 1 of 5). Of 196 takes on 46 formulas, 189 came out the
same in one replay. The cause isn't found yet.

