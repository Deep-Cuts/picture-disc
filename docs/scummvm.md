# ScummVM

`scummvm`: the libretro port of ScummVM (`scummvm`, GPL-3.0-or-later), library folder `scummvm`,
one folder a game, keyed by the sha1 of a `<sha1> <path>` line a file. No dump list names a
folder, so nothing here is published until one does.

- **Determinism**: the port read the host's clock for its timer, the engines' time and its
  audio. `cores/patches/scummvm/0001` counts time in frames and slept milliseconds instead, and
  builds only the engines these games need.
- **No save states**, so no walk and no search: each game's pictures come from a script in the
  work folder (`scripts/scummvm/<sha1>.json`, docs/hand.md).
- **Data**: `kyra.dat` and `queen.tbl` from ScummVM's `dists/engine-data`.
