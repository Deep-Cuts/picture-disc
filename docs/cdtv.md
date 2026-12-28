# Commodore CDTV (`cdtv`)

Core: `puae`, the Amiga's ([amiga.md](amiga.md)), set to the CDTV model.

- BIOS: Kickstart 1.3 (`kick34005.A500`) and the CDTV extended ROM (`kick34005.CDTV`).
- Dumps: `.chd`, `.cue`, `.iso`; Redump list "Commodore - CDTV". Library folder `amigacdtv`.
- The first try stopped at the boot logo. The machine boots before it looks for a disc, so
  `puae_cd_startup_delayed_insert` puts the disc in during the boot animation.
- Most discs are menus worked by the mouse, so the system clicks, fires and types Return in
  turn (`mash`) as well as running the pad's rules.
