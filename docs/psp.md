# PSP (`psp`)

Core: `ppsspp` (hrydgard/ppsspp, pinned in `cores/cores.toml`), GPL-2.0-or-later, with its
software renderer (`ppsspp_backend` `none`), so it needs no GL.

- No BIOS. It reads its own assets (fonts, `compat.ini`) from `PPSSPP/` in a BIOS folder
  (rime's `bios/PPSSPP`).
- Dumps: `.iso`, `.cso`, `.chd`, `.pbp`; Redump and No-Intro "Sony - PlayStation Portable".
- It loads a game on its own thread and showed black until done, patched
  (`cores/patches/ppsspp`). It can't save a state before the first frame either
  (`boot_state` off).
- Measured on the library's one disc (2026-12-28): 278 s of CPU, a title and two pictures
  of play.
