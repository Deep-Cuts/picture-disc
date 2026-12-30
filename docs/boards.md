# Arcade boards (`naomi`, `naomi2`, `atomiswave`, `systemsp`, `model2`, `model3`, `aleck64`, `triforce`)

Added 2026-12-29, when the library gained their folders. Each folder is named as its system id.

| System | Core | Library files | BIOS |
| --- | --- | --- | --- |
| `naomi` | `flycast` | MAME set zips, GD-ROM CHDs in a folder of the set's name | `naomi.zip` (and `naomigd`, `f355bios`, `f355dlx`, `hod2bios`, `airlbios` when present) |
| `naomi2` | `flycast` | likewise | `naomi2.zip` |
| `atomiswave` | `flycast` | zips | `awbios.zip` |
| `systemsp` | `flycast` | zips and card CHDs | `segasp.zip` |
| `model2` | `mame` | MAME sets, rebuilt | in the set |
| `model3`, `aleck64` | `mame_boards` | MAME sets, rebuilt | in the set |
| `triforce` | `dolphin` | `.rvz` | SegaBoot, `Sega/Triforce/segaboot.gcm` of RetroBIOS |

- Flycast's boards are loaded by their set's name, so the zip keeps it. A CHD folder beside a zip
  is linked beside the copy the core loads, as for arcade sets.
- Model 2, Model 3 and Aleck 64 sets are rebuilt for the pinned MAME first
  (`picture-disc arcade sets DIR --roms ... --out OUT`, [arcade.md](arcade.md)).
- `mame_boards` is MAME's `sega/model3.cpp` and `nintendo/aleck64.cpp` alone, at the arcade
  core's pin, so that adding them did not change the arcade core. MAME marks every Model 3 game
  `preliminary`.
- SELECT is the coin on every board.
- `picture-disc search` tries these boards with `mash`, `start`, `confirm`, `pedal` and `long`
  ([formulas.md](formulas.md)).
- MAME's Model 3 and Aleck 64 drivers stop the whole machine on a texture type, a display list
  address, an audio FIFO underflow or a TLUT load they don't know, which took VF3 and three
  Aleck 64 games down. `cores/patches/mame_boards` makes them carry on (2026-12-30).
- The `bios` folder of rime's library also holds web pages saved as `segaboot.gcm` and
  `triforce.zip` (`bios/triforce-champion/`), so SegaBoot is asked for by its path.

## Cost

Flycast and Dolphin draw on llvmpipe, one thread: an Atomiswave game took 490 s of CPU
(a title and 4 gameplay pictures), Ikaruga on NAOMI 650 s, and Crazy Taxi and Initial D were
still running at 900 s (2026-12-29, desktop). Give them hours.
