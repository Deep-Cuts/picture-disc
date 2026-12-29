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
- **Disk formats**: MAME is given an MGT image. A SAD image and an Extended CPC DSK
  (SamDisk's) are converted to one, and either may lie in a zip. Some files named `.sad` are raw
  819,200-byte MGT images already, and go in as they are.
- **Disks without a DOS**: `BOOT` answered `53 No DOS` to 15 dumps (programs, no SAMDOS). Such a
  disk gets SimCoupe's `samdos2.sbt` (sha1 `746dcbd74069eb67624de5eea590401eec9a93fe`, from
  the image; on the desktop `/scratch/picture-disc/bios`) where the ROM loads a DOS from, and
  the files that lay there move to free sectors.
- **Disks with no AUTO file**: SAMDOS and MasterDOS run only a file named `AUTO...` after `BOOT`,
  so four dumps stopped at `101 no AUTO* file`. The directory gets a second entry, `AUTO`, for the
  disk's `MENU...` program, else its first BASIC program with a start line. Other DOSes (Daton's
  `dos`) start the first program themselves and are left alone.
- **Mouse**: the mouse interface is plugged in (`-mouseport mouse`); Daton's card games and
  Domino Box are worked by it. A script moves it with `m:x.. m:y..` and clicks with `m:click`.
  Right is positive x. The pointer starts near the middle left of the picture.
- **Keys**: MAME's driver gives the pad nothing to do on a SAM, so the system wires the pad to
  keys (`System.wiring`): the d-pad to the joystick keys 6 to 9, the cursor keys and QAOP, `a`
  to 0 and Space, `b` to S, and Start to 1, Return and F1.

A script types the SAM's function keys as the number pad, `k:kp1` for F1: the core has them
there, and `k:f1` does nothing.

Compilations that open on a small "1: ... 2: ..." menu gave no pictures while only Return was
wired to Start (2026-12-28).
