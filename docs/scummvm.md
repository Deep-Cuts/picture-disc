# ScummVM

`scummvm`: the libretro port of ScummVM (`scummvm`, GPL-3.0-or-later), library folder `scummvm`,
one folder a game, keyed by the sha1 of a `<sha1> <path>` line a file. No dump list names a
folder, so nothing here is published until one does.

- **Determinism**: the port read the host's clock for its timer, the engines' time and its
  audio. `cores/patches/scummvm/0001` counts time in frames and slept milliseconds instead, and
  builds only the engines these games need.
- **Parked (2026-12-28), nothing captured**: the port has no save states. Every take is rendered
  and checked by restoring a state (pick.rs), so a batch ends each game with `core couldn't save a
  state`. It needs a capture path that keeps frames from one straight run from power-on, and a
  script a game (`scripts/scummvm/<sha1>.json`, docs/hand.md) to get through its menus, for all
  22 games.
- **Data**: `kyra.dat` and `queen.tbl` from ScummVM's `dists/engine-data`.
