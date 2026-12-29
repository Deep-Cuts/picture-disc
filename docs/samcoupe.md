# SAM Coupe

`samcoupe`: MAME's SAM Coupe driver alone (`mame_samcoupe`, GPL-2.0-or-later, the arcade core's
source and pin), library folder `samcoupe`, `.dsk`, `.mgt` and `.sad` disks.

- `libretro-simcoupe` is a stub, so MAME it is. A core of its own leaves the arcade core's
  binary, and so its recipes, as they were.
- **ROM**: `samcoupe.zip` holding `rom31.z5`, which is SimCoupe's `Resource/samcoupe.rom` byte
  for byte (sha1 `c86601633fb61a8c517f7657aad9af4e6870f2ee`). The image makes it at SimCoupe's
  pin; on the desktop it is in `/scratch/picture-disc/bios`.
- **Starting a disk**: the dump is named in a `.cmd` file (System.command) that types a key to
  clear the start screen, then `BOOT`.
- **`.sad`**: MAME reads no SAD image, so it is given the same disk as `.mgt`. Some files
  named `.sad` are raw 819,200-byte MGT images already, and go in as they are.
- **Keys**: MAME's driver gives the pad nothing to do on a SAM, so the system wires the pad to
  keys (`System.wiring`): the d-pad to the joystick keys 6 to 9, the cursor keys and QAOP, `a`
  to 0 and Space, `b` to S, and Start to 1, Return and F1.

Compilations that open on a small "1: ... 2: ..." menu gave no pictures while only Return was
wired to Start (2026-12-28).
