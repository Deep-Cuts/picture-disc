# ScummVM

`scummvm`: the libretro port of ScummVM (`scummvm`, GPL-3.0-or-later), library folder `scummvm`,
one folder a game, keyed by the sha1 of a `<sha1> <path>` line a file. No dump list names a
folder, so nothing here is published until one does.

- **Determinism**: the port read the host's clock for its timer, the engines' time and its
  audio. `cores/patches/scummvm/0001` counts time in frames and slept milliseconds instead, and
  builds only the engines these games need.
- **No save states**, so no walk and no search (`System.stateless`): each game's pictures come
  from a script in the work folder (`scripts/scummvm/<sha1>.json`, docs/batches.md), which must
  name `title` and `snaps`. The game runs once from power-on with the script's `inputs`, keeping
  the named frames, and once more in a fresh process: a take that comes out otherwise is marked
  `drifts`. The formula (the inputs and frames) replays the same way.
- **Writing one**: `picture-disc capture <folder> --system scummvm --script S.json --at 600 --at
  1200 ...` keeps any frames of a straight run, to read the screen and add the next presses.
  Escape (`k:escape`) skips most intros and `k:period` a spoken line; `m:x12` and `m:y-6` move
  the mouse that far on each frame held, and `m:click` clicks. How far a step goes differs between games
  (King's Quest VI moves about half as far as the others), so read the cursor off a frame.
- **No music**: a `scummvm.ini` in the system folder sets `music_driver=null`. With music on,
  King's Quest V and VI never leave their title screens (the engine waits on the song).
- **Data**: `kyra.dat` and `queen.tbl` from ScummVM's `dists/engine-data`.
