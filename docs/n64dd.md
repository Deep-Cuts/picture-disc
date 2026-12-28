# Nintendo 64DD

`n64dd`: parallel-n64 at the `n64` system's pin and options, `.ndd` disks, library folder `n64dd`.

- **BIOS**: `64DD_IPL.bin`, the drive's retail ROM. The core loads it from the system folder when
  the content is a disk.
- A disk that extends a cartridge game (F-Zero X Expansion Kit) needs both at once, which takes
  libretro's subsystem load; Picture Disc doesn't have it. Those two `.z64` files in the folder
  are cartridges, not disks, and are not listed.
