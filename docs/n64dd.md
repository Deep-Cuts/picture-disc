# Nintendo 64DD

`n64dd`: parallel-n64 at the `n64` system's pin and options, `.ndd` disks, library folder `n64dd`.

- **BIOS**: `64DD_IPL.bin`, the Japanese retail ROM (the drive's own). The core loads it from the
  system folder when the content is a disk.
- A disk's region has to match the boot ROM's, or the drive stays on its logo. Retail and fan
  translated disks boot with the Japanese ROM. The F-Zero X Expansion Kit translation is marked
  for the US drive and needs the US ROM, and then asks for its cartridge anyway.
- A disk that extends a cartridge game (F-Zero X Expansion Kit, Dezaemon DD) needs both at once,
  which takes libretro's subsystem load; Picture Disc doesn't have it, so those two show only
  their "insert the Game Pak" screen. The two `.z64` files in the folder are cartridges, not
  disks, and are not listed.

Measured 2026-12-28: Japan Pro Golf Tour 64, SimCity 64 and Super Mario 64 (disk version) reach
their title screens and play.
