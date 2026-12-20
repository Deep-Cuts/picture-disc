# Playing a game by hand

The rules play a game blind, so they stop at its first room, its first race or a menu they can't
read. A person, or an agent with eyes, plays on from there with `picture-disc dev play` and names
the frames to keep in the game's script ([dos.md](dos.md), "A script for one game").

## The player

```
picture-disc dev play DIR FILE --system nes [--script SCRIPT]
```

It loads the game as a capture does, headless, and answers commands at the socket `DIR/sock`, a line
each, until `quit`. `DIR/start` appears when it is ready, or `DIR/failed` with the reason. A command is
steps joined by `;`: run on with pictures, press, type, click, play on alone for a while (`auto`), go
back to an earlier second. `crates/disc/src/dev/play.rs` lists them. The answer is JSON: the frame it
is at, the pictures it wrote, what the screen says, and every press so far, which are the script's
`inputs`.

A picture's frame can be named only when it is a multiple of 6, as every picture the player writes is.

## A script beside the rules

A computer game's script takes the place of its walk: `title` and `snaps` are its pictures. On a pad
(Game Boy, NES) the rules' takes are worth keeping, and some were marked already. `"beside": true`
has them play as ever, then runs the script from power-on and puts its frames in front:

```json
{"inputs": [[520, "start", 6], [700, "right", 90]], "snaps": [960, 1500], "beside": true}
```

The takes the rules made before come out the same, so marks on them hold. The report has the
script's presses under `lines.script`, and each named take says `by hand`.

Scripts live in the work folder, `scripts/<system>/<sha1>.json`: they name the owner's files. A script
newer than a game's report has the next batch capture it again.
