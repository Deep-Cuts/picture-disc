# Dreamcast (`dc`)

Core: `flycast` (flyinghead/flycast, pinned in `cores/cores.toml`), GPL-2.0.

Flycast has no software renderer. The host answers its `SET_HW_RENDER` with an EGL context on
Mesa's surfaceless platform, drawn by llvmpipe on one thread, and reads each frame back
(`crates/retro/src/gl.rs`): no window, no GPU, the same pixels on any machine with the same
Mesa. Where a GPU's own EGL is installed, libglvnd would pick it, so the host names Mesa's.

- BIOS: `dc_boot.bin` and `dc_flash.bin`, in `dc/` in the core's folder.
- Dumps: `.gdi`, `.cdi`, `.chd`, `.cue`, `.m3u`; Redump list "Sega - Dreamcast". A `.gdi` is
  keyed by the sha1 of its high-density data track, the game's own.
- The first capture here was drawn by the desktop's NVIDIA card and was taken again.
- Measured on three discs (2026-12-28, desktop, Mesa's llvmpipe): 300 to 410 s of CPU a game,
  title screens on all three and play on two.

The console's real-time clock reads the host's: pinned (systems.rs `clock`, 2026-12-29). Some discs
still time a few frames differently from run to run (South Park Rally).
