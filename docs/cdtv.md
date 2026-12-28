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
- Save states still don't carry the drive over: a picture rendered from one can come out black.
  A hand-played game is captured with `--at`, straight from power-on, as its formula replays.
- A state holds the machine's memory, and the search's kept states need 6,144 MB.
- The machine's own screens (its logo, boot animation and the preferences screen with the clock
  and language) are known bad screens built into the binary (`crates/disc/src/screens/cdtv.tsv`):
  the search had kept the preferences screen as gameplay (2026-12-28). 3 of 3 tried reached a title
  and, with the search, some play.
