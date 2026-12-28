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
- **Sounds end**: the frontend reports audio as switched off, and the port then skipped its
  mixer, so no sound ever finished and a game waiting on one hung (Space Quest IV's opening,
  Backyard Baseball's pitch). The patch mixes every frame. This moved frame timing: the stored
  scripts still reach the same scenes on the other 20 games, though in four of them (Space Quest
  V, Legend of Kyrandia 3, Winnie the Pooh, King's Quest V) some takes differ from the published
  ones by an actor or cursor.
- **Pointing**: `m:x-40+m:y-40` held 18 frames puts the cursor in the top left corner; then
  `m:x{X/10}+m:y{Y/10}` held 10 frames puts it on output pixel X,Y, and `m:click` clicks. Title
  and snap frames are multiples of 6.
- **Data**: `kyra.dat` and `queen.tbl` from ScummVM's `dists/engine-data`.
