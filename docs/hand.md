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
back to an earlier second. `ls:up`, `rs:left` and the like push pad 1's analog sticks (Dolphin's
and PCSX2's games mostly read those, not the d-pad). `crates/disc/src/dev/play.rs` lists them. The answer is JSON: the frame it
is at, the pictures it wrote, what the screen says, and every press so far, which are the script's
`inputs`.

A picture's frame can be named only when it is a multiple of 6, as every picture the player writes is.
A picture named as the title and as gameplay is kept as the title alone.

## Look at the capture

The player and the capture can differ, so look at what a capture kept before it goes on the page:

- **Check which file was played.** A script is saved under a dump's sha1, and two files may share a
  name: `c64/Stealth.d64` is a shooter, `c64/CommodoreGames.com/Stealth.d64` is Project Stealth
  Fighter, whose capture of the shooter's script drew only black (2027-01-01).
- **A long script needs more memory**, which the capture gives it by its `seconds` and its search's (the
  player has no cap). Carmen Sandiego in Europe's 1,137 s script aborted at "memory allocation failed" under 768 MB.

- **A named frame may be turned down as `unstable`**: it didn't render the same a second time. The frame 6 to 18 earlier
  or later often does. On a game where everything moves (Operation Wolf, ZZT) it doesn't, and fifteen or so frames
  spread over the whole of play show which moments hold still.
- **An action game drifts.** A shot that lands a frame later changes all that follows, so name several moments and
  expect to lose one. A level warp or a cheat gets further than good play.
- **When `c:X,Y` clicks beside the target**, move with `by:X,Y` steps and look before the click.

## A script beside the rules

A computer game's script takes the place of its walk: `title` and `snaps` are its pictures. On a pad
(Game Boy, NES) the rules' takes are worth keeping, and some were marked already. `"beside": true`
has them play as ever, then runs the script from power-on and puts its frames in front:

```json
{"inputs": [[520, "start", 6], [700, "right", 90]], "snaps": [960, 1500], "beside": true}
```

The takes the rules made before come out the same, so marks on them hold. The report has the
script's presses under `lines.script`, and each named take says `by hand`.

`picture-disc search --variant hand` runs each listed game's script and adds its pictures to
the takes the game already has, for `search --apply` to take in: a capture with the script
would take their place.

## Another core

A cartridge the system's core can't run may run in an alternate: SNES games in Snes9x (DSP-4,
SPC7110, and titles stuck in Supafaust), Mega Drive games in PicoDrive (unlicensed mappers, carts
BlastEm hangs or crashes on; its MD A button is `y`, C is `a`). `dev play --core snes9x` plays it
there, and the script's `"core": "snes9x"` makes every replay use it. The search's `snes9x-*` and
`picodrive-*` ways try the rules in them. Snes9x also takes `"plug": "mouse"` (`click`,
`by:X,Y`) and `"plug": "superscope"`. Its mouse position isn't kept in save states, so a frame
taken between mouse moves may be turned down as `unstable`: give several.

## A light gun or a mat

Some NES games can't be started with a pad. A script's `plug` puts something else in port 1:

- `"plug": "zapper"` is the light gun. `g:120,80` aims it at that pixel of the picture and `g:fire`
  pulls the trigger. A game looks for its target a few frames after the shot, so the aim must stay:
  the player's step `g:120,80` aims, fires and stays there. A start menu often takes any shot.
- `"plug": "mat-a"` and `"mat-b"` are the Power Pad's sides. Its buttons are keys, a row each: 1 to 4
  are `k:q k:w k:e k:r`, 5 to 8 `k:a k:s k:d k:f`, 9 to 12 `k:z k:x k:c k:v`. All the games
  met so far want side B.

The pad in port 0 works beside either. The recipe holds `plug`, so a take can be made again.

Scripts live in the work folder, `scripts/<system>/<sha1>.json`: they name the owner's files. A script
newer than a game's report has the next batch capture it again.
