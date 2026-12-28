# GameCube (`gc`)

Core: `dolphin` (libretro/dolphin, pinned in `cores/cores.toml`), GPL-2.0-or-later.

- It draws with OpenGL on llvmpipe with no window ([dreamcast.md](dreamcast.md)), about 54
  frames a second on the desktop (2026-12-28), with its on-screen messages off.
- It reads Dolphin's own `Data/Sys` from `dolphin-emu/Sys` in a BIOS folder. The place image
  copies it from the pinned source; the desktop has a copy in
  `/scratch/picture-disc/bios-support`.
- Dumps: `.iso`, `.gcm`, `.rvz`; Redump "Nintendo - GameCube". No BIOS.
- One CPU thread and DSP HLE, so a frame depends on the disc and the buttons alone.
