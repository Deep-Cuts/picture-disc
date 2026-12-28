# PlayStation 2 (`ps2`)

Core: `pcsx2` (libretro/ps2, LRPS2, pinned in `cores/cores.toml`), GPL-3.0-only, with its
software renderer, about 60 frames a second on the desktop (2026-12-28).
Its clock is pinned (`System.clock`), so the host's date stays out of a capture.

- BIOS: a US 2.00 ROM (`ps2-0200a-20040614.bin`), copied to `pcsx2/bios/ps2.bin`. The places'
  ROM volume doesn't hold it where it is looked for, so it is captured on the desktop.
- Dumps: `.iso`, `.chd`, `.cue`; Redump "Sony - PlayStation 2". An `.nrg` image is not read.
