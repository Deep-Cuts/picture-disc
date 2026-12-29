# Nintendo 64DD

`n64dd`: parallel-n64 at the `n64` system's pin and options, `.ndd` disks, library folder `n64dd`.

- **BIOS**: `64DD_IPL.bin`, the Japanese retail ROM (the drive's own). The core loads it from the
  system folder when the content is a disk.
- A disk's region has to match the boot ROM's, or the drive stays on its logo. Retail and fan
  translated disks boot with the Japanese ROM. The F-Zero X Expansion Kit translation is marked
  for the US drive and gets the US ROM (`64DD_IPL_US.n64`, in `System.carts`).
- A disk that extends a cartridge game needs both at once: the core's "Cartridge and Disk"
  subsystem (`retro_load_game_special`, id 0x0101). `System.carts` names each such disk's
  cartridge by sha1, read from the `n64` library beside the disk's folder: F-Zero X Expansion
  Kit takes F-Zero X (USA), Dezaemon DD takes Dezaemon 3D (Japan). The recipe says `cart`.
- The two `.z64` files in the `n64dd` folder are translated cartridges, not disks, and are not
  listed.

Measured 2026-12-28: Japan Pro Golf Tour 64, SimCity 64 and Super Mario 64 (disk version) reach
their title screens and play.

SimCity 64's city view draws no ground with the default RSP plugin: buildings and roads float on
a flat colour. A script with `"options": {"parallel-n64-rspplugin": "cxd4"}` draws it, and the
disk's hand script sets that.

F-Zero X Expansion Kit's automatic search runs out of CPU, so it has a script in the work folder
(`scripts/n64dd/<sha1>.json`: no inputs, title at frame 600, six frames of the attract races).
