# Saturn

`saturn`: beetle-saturn (`mednafen_saturn`, GPL-2.0-or-later), library folder `saturn`, `.cue` and
`.chd` discs keyed by their first data track.

- **BIOS**: `sega_101.bin` (Japan) and `mpr-17933.bin` (US and Europe); RetroBIOS's
  `saturn_bios_J.bin` and `saturn_bios_U.bin` are the same files.
- **Determinism**: mid-frame input polling is off and the host clock is pinned (`1996-01-01`).
  Auto-RTC stays on and reads that pinned clock; with it off, every game stops on the BIOS's
  Set Language and Set Clock screens.
- **Buttons**: RetroPad B is the pad's A (confirm), A is its B, Start is Start.
