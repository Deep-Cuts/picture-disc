# Neo Geo CD (`neogeocd`)

Core: `neocd` (libretro/neocd_libretro, pinned in `cores/cores.toml`). **Non-commercial**
(its Z80 and pre-GPL MAME YM2610), approved for capture only (2026-12-28).

- BIOS: the CDZ ROM `neocd.bin`, copied to `neocd/neocd.bin` in the core's folder.
- Dumps: `.chd` and `.cue`; Redump list "SNK - Neo Geo CD".
- Options: US region, CD loading run through unshown, 4:3 aspect.
- Buttons: the core maps RetroPad B to the machine's A, so B confirms.

Measured 2026-12-28 on the desktop, 4 dumps: 4 of 4 captured, 44 s CPU a dump median (most
47 s), 427 MB peak, 12.8 takes a dump.
