# SAM Coupe

`samcoupe`: MAME's SAM Coupe driver alone (`mame_samcoupe`, GPL-2.0-or-later, the arcade core's
source and pin), library folder `samcoupe`, `.dsk`, `.mgt` and `.sad` disks.

- `libretro-simcoupe` is a stub, so MAME it is. A core of its own leaves the arcade core's
  binary, and so its recipes, as they were.
- **ROM**: `samcoupe.zip` holding `rom31.z5`, which is SimCoupe's `Resource/samcoupe.rom` byte
  for byte (sha1 `c86601633fb61a8c517f7657aad9af4e6870f2ee`). The image makes it at SimCoupe's
  pin; on the desktop it is in `/scratch/picture-disc/bios`.
