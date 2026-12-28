# Satellaview (`bsx`)

Core: `snes9x` (libretro/snes9x, pinned in `cores/cores.toml`). **Non-commercial**, approved
for capture only (2026-12-28), and used for this system alone.

The first try ran the broadcasts through the BS-X base cartridge (bsnes), whose town asks a
name on fresh save RAM and held every game at that grid. Snes9x starts a memory pack's own
program when there is no `BS-X.bin` beside it, so the town never runs. None is given to it.

- No BIOS. Dumps: `.bs` (No-Intro "Nintendo - Satellaview") and the translated `.sfc`
  releases, which a `.sfc` alone would read as the SNES's: capture with `--system bsx`.
  Library folder `satellaview`.
- A broadcast whose program is the town's own (no code of its own) stays black.
