# DOS

Built for phase 11 (edd12b72, 2026-12-15) on the C64 and Spectrum walker's
model: a 90 s run, a walk past setup questions and menus, the title from the
screens the walk left. This note keeps how a DOS game runs and what it
reached on freely licensed games. No owner's game was run.

## A DOS game is its files

- **A zip, a `.dosz`, a folder or a disk image.** `capture` and `scan` take
  any of them. A zip with no other system's game in it is a DOS game when it
  holds a DOS program (`.exe`, `.com`, `.bat`); `--system dos` says so for
  any zip, and for a CD or floppy image on its own (`.iso`, `.img`, `.ima`).
  A scan for DOS (`scan DIR --system dos`) also takes each folder that holds
  a program or a disk image as one game, without looking inside it for more,
  and each CD or floppy image on its own. A game needs a DOS program among
  its files or on one of its images, or a floppy to boot (`dos.startable`).
- **The files as DOS sees them** (`dos.canonical`): names upper-cased, a
  folder holding everything else dropped (`KEEN/KEEN1.EXE` and `KEEN1.EXE`
  are one game), a Mac's `__MACOSX` and `.DS_Store` left out. At most 64 MB
  is read into memory (`UNPACKED`); a file of 16 MB or more (`BIG`: a CD
  image, its tracks) on disk, or stored in a zip, stays where it is and is
  read from there as needed (`dos.OnDisk`), up to 2 GB in all (`ON_DISK`).
  Once 64 MB is read, smaller files stay on disk too (2026-12-20): eleven of
  the owner's games are folders of 66 to 500 MB in small files, and had no
  system at all before. A file packed in a zip has to be read, so it counts
  toward the 64 MB.
- **The hash is the files', not the zip's** (`dos.manifest`, decided
  2026-12-15 on the task). No public list names a DOS zip: libretro-database's
  only DOS list, `dat/DOS.dat`, names a game's main program by CRC32 and
  size, and a zip's bytes change whenever someone packs it again. A DOS
  dump's sha1 is the sha1 of a line per file (its DOS path, size and sha1,
  in name order), the same for a zip, the same zip packed again, a `.dosz`
  and the folder. No list names these sha1s: a DOS game is named by its
  programs instead (below).
- **A game that is one CD is its first data track** (`dos.dump_key`,
  2026-12-16). When a game's files are one CD image and nothing else (an
  `.iso`, or a `.cue` and the tracks it names), its sha1 is that of the
  CD's first data track, as Redump names a disc and Liner Notes keys one
  (design section 1). The same disc then has one key whatever its files are
  called and however it comes: the `.cue` itself (`capture --system dos
  Game.cue`, read with the tracks beside it), its folder or a zip. An
  install beside the CD makes it a game of its files again. A cue whose one
  `.bin` holds every track is keyed by that whole file, which matches no
  Redump track. A scan for DOS takes a `.cue` on its own too and doesn't
  read the tracks it names (an `.iso` among them) as games of their own;
  its earlier lines for DOS games are read again once (`library.KEYED`).
  libretro-database has no Redump DAT for the PC, so no list names these
  sha1s yet either.
- **The core gets a zip built from the files** (`dos.dosz`): stored, in name
  order, every file dated 1980-01-01, so the frames hang on the files alone.

## Named by DOS.dat

libretro-database's `dat/DOS.dat` names each game's main program by CRC32
and size (21,385 programs on 2026-12-16; its disk images left out). `lists
update` keeps those as `<crc32>:<size>` keys (`lists.programs`, the list
`libretro-dos`, fetched only when GitHub's blob sha for the file moved: one
request when it hasn't), and a scan keeps each DOS game's programs the same
way (`dos.program_keys`, in `hashes.jsonl`). A DOS dump is listed, as
`libretro-dos`, when one of the programs that could start it (`dos.programs`:
setup, drivers and tools left out) is one DOS.dat names. Any of them, not
only the one the rules start: that covers a batch file's start, a game's own
`DOSBOX.BAT` and the dumps that need a script. No name from DOS.dat is kept.

Such a dump may go in a release like any listed one (decided 2026-12-16 on
the task, for the owner to look over): anyone can check which game it is by
its program, though the rest of its files may differ from the copy DOS.dat
saw. Of the games tried, Smiley's, Zmiy's and Emeritus Pong's programs are
in DOS.dat; ZZT's, Says Who's, Mistral's, Senet's, EW Snake's and NGE
Nibbles' aren't.

A takedown names a DOS game the same way: `takedown --game G --system dos`
gives a `program:<crc32>:<size>` line for each program DOS.dat lists under
that title, and `publish` keeps out every dump that one of the programs that
could start it is (docs/publishing.md). Against DOS.dat on 2026-12-16,
`--game Zmiy` gave three programs, one of them the test dump's `ZMIY.EXE`.

## What starts it

DOSBox Pure mounts the zip as drive C: and runs a `DOSBOX.BAT` at its top in
place of its own start menu. The runner picks what to start
(`dos.start`) and writes that batch file (`cd` to the program's folder, run
it):

1. a per-dump script's `start` (`scripts/dos/<sha1>.json`,
   `{"start": "GAMES\\LW\\LWDOS.EXE -nosound"}`), checked to be in the dump;
2. the game's own `dosbox.conf` when its `[autoexec]` runs something
   (`dosbox_pure_conf` set to `inside`): DOSBox Pure runs that autoexec in
   place of everything else, so the runner puts `PDCLOCK.COM` and `C:` at its
   head (`dos.with_clock`). A conf with no autoexec lines only sets the
   machine up (its cycles, its sound card, EGA): it is read all the same, and
   the start goes on down this list;
3. the game's own `DOSBOX.BAT`;
4. the one program the rules find. A Windows `.exe` (PE or NE) isn't a DOS
   program. Setup, install, sound setup, readme viewers, order forms, DOS
   extenders, drivers and archivers (`NOT_THE_GAME`) are left out, and so is
   anything in a folder of sources, documents or tools, or a FreeDOS
   package's `APPINFO` and `BATLINKS`. While another program is left, what
   others put beside a game doesn't count either (`dos/pickers.rs`): its
   trainer, crack or group intro, an unpacker, a sound driver's own tools.
   When that leaves a lone program nearest the top (a map editor) but DOS.dat
   names one deeper, that one starts. Sierra's interpreter
   (`SIERRA`, `SCIV`, `SCIDUV`) goes before the batch files beside it, which
   want floppies. Of several, a batch file that runs
   another of them and that none runs (Kiloblaster's `KILO.BAT`); then the
   ones nearest the top; then the one named as the dump is; then a `START`,
   `PLAY`, `GO`, `RUN` or `GAME`; then the one program DOS.dat names, by its
   CRC32 and size (among those nearest the top, then among all that are
   left; its why is "the one DOS.dat names"). The capture child is handed
   the kept list (`lists.program_list`, `--programs`) when `lists update`
   has fetched it; without it the rule is skipped. It comes last, so no
   start the other rules made changes. Last, the first of a game's numbered
   parts (`KEEN1` to `KEEN3`).

A game on its disks (a CD image: an `.iso`, or a `.cue` with its tracks; a
floppy image: an `.img` or `.ima` of a floppy's size) has them mounted by
`IMGMOUNT` lines in the `DOSBOX.BAT`, the first CD as D: and the first
floppy as A: (`dos.drives`). DOSBox Pure mounts a game's images itself only
from its own start menu, which the batch file skips. The program is looked
for by the same rules among the game's own files first (an install beside
its CD), then on the CD, then on the floppy (`disc::images` reads an ISO 9660
track, 2048 or 2352 bytes a sector, and FAT12 or FAT16, in memory). A floppy
with no program on it is booted (`BOOT`), as a game that is its own system;
a hard disk image is left alone. A script's start may name a drive
(`{"start": "D:\\GAME.EXE"}`), and DOS.dat's keys take the programs on the
images too. No freely licensed DOS game was found on a disk image or with a
`dosbox.conf` of its own (Floppy Bird has both, but its pictures are Flappy
Bird's), so `crates/disc/tests/capture.rs` runs `RTC.COM` from an ISO, a cue and raw
track, a floppy and two confs, and boots a floppy whose boot sector prints
BOOTED, all made by `crates/disc/tests/diskimages`.

A CD image is most often bigger than the 64 MB read into memory, and the
capture child may hold 1536 MB at most (`run::MEMORY_MB`, 768 until 2026-12-31). So a big image is
never read whole (2026-12-16, 845c0baf): its hash is taken a piece at a time,
its ISO 9660 directories are read from it, a big file on it (a film, a sound
bank) is left there too (`images.Part`, or an `OnDisk` of its own on an
`.iso`), and the zip the core gets is written into the child's folder a piece
at a time (`dos.write_dosz`, the same bytes as before), which DOSBox Pure
reads from there: it takes its game as a file, so the frontend no longer
copies it into memory either (`Core.load`). `crates/disc/tests/capture.rs` runs
`RTC.COM` from an 800 MB `.iso` (a sparse file: the test CD and nothing after
it) under the 768 MB cap. The library reads a DOS game's images past its
96 MB a file (`library.READ_LIMIT`, still the cap on a file read whole).

Still several is the `launch` error, listing them: the dump needs a script
naming one. Liquid War's FreeDOS package (`LWDOS.EXE` and `LWDOSMAP.EXE`)
still stops there: DOS.dat names Liquid War 5's `lwdos.exe` of 877,737
bytes, and FreeDOS's 5.6.4 build is 1,346,056 (checked 2026-12-16). With a
made-up list naming its `LWDOS.EXE` the rule starts it, or a script
naming it does. Its run once stopped at the child's 768 MB memory limit:
the walk keeps a state a second, and its states are up to 11 MB (87 of
them, 675 MB, in 90 s). A state of a megabyte or more is now kept in an
unnamed temporary file (`core.Spill`), and the run peaks at 240 to 320 MB.
A script that names a start and makes no presses is still
walked (`batch.walked`), unless it names the pictures too (below). The report
and the recipe say what started and why (`start`).

## A script for one game

Most old games want something of their own before they play: a disc in the
drive, a sound card where their setup file says it is, a name, a click on a
button. No rule knows those, so nearly all of the owner's games have a script each, 296 in all
(cause 14 of [missing-pictures.md](missing-pictures.md)). Beside options,
inputs, `start` and `joystick` (`run/script.rs`), a DOS script may hold:

- **`first`**: DOS commands run from `C:\` before the start, which may then be
  a program they make (an archive that unpacks itself).
- **`cd`**: `{"folder": "CD", "label": "GAME"}` makes a CD of the dump's own
  files ("" for all of them) and puts it in drive D (`dos/iso.rs`, plain ISO
  9660 with 8.3 names, read from where the files lie). The start may be on it.
- **`seconds`**: how long to run, up to 1800, in place of 90.
- **`title`** and **`snaps`**: the frames to keep as the title and the
  gameplay, chosen by eye, each a multiple of 6 from 78 on. An empty list says
  there is none to take. They are rendered twice and checked as any take, and
  one that doesn't repeat is turned down (`pick/hand.rs`). The report says
  `by hand`.

The frames are found with `picture-disc dev play` ([hand.md](hand.md)).

What cured more than one game, for the next script:

| What the game does | What its script says |
|---|---|
| Quits or hangs while it sets up sound: "Failure to Detect DSP", "Incorrect DMA/IRQ", "Unable to open file (null)" (its setup file says IRQ 5, the old default) | `"dosbox_pure_sblaster_conf": "A220 I5 D1 H5"` |
| Asks for its CD | `cd` with the label its program looks for (`strings` on the `.exe` finds it); Arena must start from `D:\` too |
| Its installer insists on a floppy | `first`: `SUBST A: C:\`, `A:`, then the installer |
| Looks for its files in the folder it was once installed in | `first`: write its config file again with `ECHO ...>>FILE`, or copy the game there |
| "Not enough memory" with 600 KB free | `LOADFIX -128 GAME.EXE` in `first` |
| "R6003 integer divide by 0", "Runtime error 200", or a black screen | fewer cycles: 7,800, then 3,000 |
| Turns down expanded or extended memory (Ultima 7, Zone 66) | `"dosbox_pure_memory_size": "none"` |
| Shows its title for less than a second | fewer cycles again (1,000 for Hugo 2 and 3) |
| Unpacks itself for minutes | `"dosbox_pure_cycles": "200000"`. Not `max`, which follows the host's clock |
| Doesn't take a click | hold it 20 to 40 frames: some games read the mouse a few times a second. With a mouse that does nothing at all, arrows and Return |
| Freezes when a sound effect plays | its setup with music but no sound effects, or no sound card |
| Crashes or loops with 16 MB (The Settlers) | `"dosbox_pure_memory_size": "8"` |
| Shows one place only, and the way on takes skill | its own level choice, a cheat or a password, or quit to the menu and start another mode. Left alone, many play a demo of other levels |
| Ends the player at once (Chopper Commando's take-off) | keys held for one frame, right after each other |

## How it runs

- **DOSBox Pure at its pin** (`3436241`), a 16 MB SVGA (S3) machine with a
  Sound Blaster 16, at a fixed 26,800 cycles: `auto` cycles follow the
  host's clock, so frames would depend on the machine. Its on-screen
  keyboard and performance overlay are off, the start menu never shows (the
  `DOSBOX.BAT` runs in its place, and a game that quits lands at the
  prompt), and the pad is a plain keyboard (`auto_mapping` off: arrows,
  Enter, Esc, Space).
- **Keys** go to the core's keyboard (`k:space`, `k:return`, `k:y`), as for
  the C64 and Spectrum.
- **The mouse** is always plugged in: DOSBox Pure reads libretro's mouse on
  port 0. A script or the walk names its buttons `m:click` and `m:rclick`,
  and a move `m:x12` or `m:y-8` (that far each frame it is held; about a
  pixel a unit at 320 by 200).
- **A joystick** only when the game asks for one. DOS Defender stops at "A
  joystick is required"; a capture that ends on such words (`never ran`, or
  a walk stuck there: `walk.joystick_said`) is walked once more with DOSBox
  Pure's "Basic joystick 1" on port 1 (`batch.joystick_again`, a script's
  `"joystick": true`), and that report is kept when it got further. The
  second pad's directions are the stick and `2:b` and `2:y` its buttons; the
  walk then tries a calibration gesture first (stick to a corner and the
  other, fire) and pokes try the stick before the keys. Never plugged in
  otherwise: a game that finds a joystick may take it over the keyboard.
- **Text mode is drawn 640 by 400** and some games run at 800 by 600, so
  frames 640 wide or wider are measured at half size (`System.halve`):
  Senet's walk fell from 48.8 to 17.5 s CPU.
- **CRT aspect ratio is baked into saved PNGs** (`System.aspect`, with
  `dosbox_pure_aspect_correction` set to `true`). DOSBox Pure still sends
  raw 1x pixels to the runner, so BIOS font reading, pokes and walkers run on
  the native frame unchanged, while reporting each mode's display ratio
  through `RETRO_ENVIRONMENT_SET_GEOMETRY` / `SET_SYSTEM_AV_INFO` (which the
  host tracks per frame). Before hashing and encoding a take, `pixels::scale_aspect`
  scales non-square modes to that ratio with an exact separable box filter,
  never shrinking either axis and snapping small widths up to an integer
  multiple reaching at least 640 px so horizontal pixels stay sharp:
  320x200, 640x400, 320x400, 640x200, 640x350 and 360x480 all become 640x480,
  and 336x350 becomes 672x480. Square-pixel and cropped modes within 2% of
  their reported ratio (640x480, 320x240, 256x224, 640x441) stay untouched as
  indexed PNGs.
- **States only while a program runs.** DOSBox Pure saves and restores a
  state only while a program other than its shell runs, so a DOS line keeps
  no state from power on (`boot_state`), and once a game quits to the prompt
  (Zmiy, on a key the walk pressed) nothing restores. `Core.restore` then
  resets the machine, runs up to 30 s until the game is running again and
  restores (`System.revive`). A game that never runs long enough to save a
  state is the `never ran` error, with the screen's last line.
- **CWSDPMI for DJGPP games.** A DJGPP program loads `CWSDPMI.EXE`, its DPMI
  host, from its own folder, and stops at "Load error: no DPMI" without it.
  FreeDOS's packages of DJGPP games leave it out. `picture-disc cores build`
  fetches CWSDPMI release 7 from DJGPP's site with `dosbox_pure`, checked
  against its pinned hashes (`crates/disc/src/cores.rs`), into the cores folder with its
  terms (`CWSDPMI.DOC`: free to pass on unmodified, with word that its
  source is at DJGPP's site). The runner puts it beside each DJGPP program
  (`dos.djgpp`: the stub's own words) of a dump that has no `CWSDPMI.EXE`
  anywhere (`dos.dpmi_folders`). The dump's hash is its own files', so it
  doesn't change; the recipe's start lists what was added and its sha1
  (`added`). Mistral's package has the very same `CWSDPMI.EXE`: taken out and
  added back, the core gets the same zip byte for byte. Decided 2026-12-16 on
  the task: fetched at setup rather than kept here, as the repo check keeps
  every program out of the repository and no core ships either.
- **The same frames every run.** DOSBox Pure runs DOS on a thread of its
  own, and three things made two runs of one game differ:
  - *The clock.* It starts DOS's date and the BIOS tick count from the
    host's, and games seed their dice from them. The batch file runs
    `PDCLOCK.COM` first (`dos.CLOCK`, 23 bytes the runner writes: tick count
    0, date 1990-01-01). The CMOS clock (ports 70h and 71h, and INT 1Ah's
    functions 2 and 4 through them) can't be set from inside: DOSBox Pure
    ignores writes to it and calls the host's `time()` and `localtime()` on
    every read. So the runner points the core's own imports of those two at
    its own (`Core.clock`: it writes their slots in the core's GOT, found
    from its ELF file): `time()` answers 1990-01-01 at midnight plus the
    frames run at the core's rate, moving only between frames once the
    core's thread is quiet, and taken back with every state restored;
    `localtime()` becomes `gmtime()`. It pins the dates of files a game
    writes and DOS's temporary file names too. The recipe says so
    (`"clock": "1990-01-01"`); a core that imports no `time()` keeps the
    host's and its recipe says nothing. `RTC.COM`, 98 bytes in
    `crates/disc/tests/capture.rs`, prints the CMOS date and time: 90-01-01 00:00:34
    at frame 2400, the same every run.
  - *A state saved mid-frame.* The core saves wherever its thread has got
    to, so a line restored from a state ran on from a slightly different
    place than the line that saved it. A DOS line restores each state as
    soon as it saves it (`System.reload`), so both go on from the restored
    one.
  - *When its thread takes a key or a save.* Before a save, a restore or a
    change of keys the runner waits for the core's thread to go to sleep
    (`Core._quiet`, from the thread states in `/proc`).
  With the three, the six games' fixtures recorded twice came out byte for
  byte the same, and they still do with the CMOS clock pinned (2026-12-16).

## The walk

The DOS walk reads the screen's words (below) and answers what they ask
before trying Space, Return, 1, Y, N, 2 and right in turn:

- **Setup questions.** ZZT's "Game controller: K)eyboard, M)ouse?" and
  "Video mode: C)olor, M)onochrome?" (the `K)EY` style, and `(K)EY`),
  preferring the choices that name VGA, colour, the keyboard, the game, play
  or start. In a numbered menu of graphics or sound cards, the line naming
  VGA, then the Sound Blaster, then the AdLib (the core has both): Mistral
  Report's "Select Sound Driver" took 2, "Ad lib Sound Board". A menu of
  `1)` lines gets 1, then 1 and Return.
- **Menus.** A line "P  Play" (ZZT's) is the key P. A START GAME or PLAY
  GAME line gets Return, then down and Return, since a DOS menu's cursor is
  the keyboard's (`Walk.keyboard`).
- **The machine's own words** are the DOS prompt, "Bad command or file
  name", "Abort, Retry, Fail", "Not enough memory", "Load error", DPMI and
  run-time errors (`DOS_SAID`): a walk that ends there never got its
  program going.
- **Pokes** hold right then left, then up then down. Up and down move a
  menu's cursor too, which isn't play (tried alone, they took Mirror Magic's
  animated menu for play), so they answer only when what they changed goes
  on changing once let go (`Session._goes_on`): each is held again and then
  nothing for a second, and of the pixels where the two screens differ
  then, less those the screen changes by itself, a quarter or more must be
  new. A snake turned up and one turned down go their ways (NGE Nibbles');
  a menu's bar stays where it was left, blinking there or not (Mirror
  Magic's, Mistral Report's). A poke whose changes are mostly words (a prompt
  printing the arrow keys, Mistral's sound menu did; a menu's bar moving)
  isn't play either: the cells that differ between its two screens are read
  (`dos.changed_words`), not the whole screen, so a player walking a board of
  words (ZZT's) is play, and its frames aren't turned down as `text`
  (`takes.judge`'s `plays`). On a screen holding still, a pair that takes it
  to two different screens is a question, not play (ZZT's setup question).
  When no pair answers on a screen moving by itself, a click below the
  pointer to its left and one to its right (`System.clicks`) are tried, the
  pointer brought back after each: a screen the two clicks leave differently,
  neither far from where it was, is play (Block Drop's stack). A "click to
  start" page, which any click leaves the same way, isn't. A DOS game
  can take a second or two to redraw, so a poke's effect is looked for over
  2.5 s (`System.settle`) where the consoles' is over 1.

**Past the walk** (2026-12-20). A walk that found no play is searched past, as
the C64's and the Spectrum's are (`pick/explore.rs`), with the hands of a PC
(`pick/pc.rs`): the arrows with Ctrl and Space, and on a screen that waits
Return, Space, Escape, the digits, Y and N, F1, and clicks where menus have
their first buttons. It stops at DOS's prompt, after 25,000 frames, or 4,000
after its first find. It looks for play only. Tried for titles too, it took
Senet's board and Zmiy's GAME OVER. A DOS frame costs 4 ms and up to 10, so
such a capture may take 330 s of CPU more than the 120 (`DOS_SEARCH_SECONDS`).
On the 192 games that could run, before any had a script, it offered gameplay
for 29 that had none, and 22 of those were right. The wrong ones: a title whose
pointer the arrows move (King's Quest 6), a quiz for the manual (Keen 6), a
story page, two character sheets, and a prompt, which it no longer types at.

## The screen's words

A DOS program that writes through the BIOS draws from the VGA card's own
font: 8 by 16 in text mode, 8 by 14 on an EGA, 8 by 8 at 320 by 200, and the
same in graphics modes (Mistral Report prints its whole game that way).
`dos.FONT` keeps a fingerprint of each printable character in DOSBox's three
fonts (the first 8 hex digits of the sha256 of its rows, never the font), and
`dos.BOX` of the box-drawing characters. A cell is a letter when its two
colours make one of them either way round; a box-drawing cell counts for
neither letters nor picture. A cell of one colour counts for nothing in text
mode, where it is the page around the words; in a graphics mode it is
picture unless it is the background's colour (Says Who's board is flat
squares of colour with letters on them, and isn't a page of words). DOSBox
Pure's own prompt reads in full, its framed banner 211 letters of 211 cells.

That reading is both the walk's text and the text check (`font = "dos"`): a
take mostly letters is a page of words, turned down as `text`; a title in
ANSI art (blocks, shades, lines) or drawn in a game's own font isn't.

## Titles

A DOS game's title follows its setup questions and comes before its menus,
and which of the screens the walk passed is the title can't be told from the
presses. So every screen a press left before play (or before the walk's end)
is looked at as a title, the first ones first, six at most
(`System.titles_left`, `probe.screens_left`), ahead of the screen the last
press before play left. Ahead of them all goes a screen that held still
before the walk's first key (Says Who's logo, which the first Space leaves).
The rules turn down the pages of words and the blank screens, and the first
two pictures that pass are kept.

A game with no title page opens on its play (Smiley, Senet, Zmiy): the
screen those rules pick is play standing still, and every later frame of
play was turned down as looking like it. Once play is found, a title that
looks like the first play (under `takes.APART`) with no press between that
left its screen is dropped as play (`pick.decide_line`'s `play_itself`): such
a game keeps no title, and its play is kept.

## What it reached

On fifteen freely licensed games (ZZT's MIT release and FreeDOS's games
packages), walked (90 s each), looked at by eye; Emeritus Pong, NGE Nibbles
and EW Snake, which stopped at "Load error: no DPMI" before CWSDPMI was
added, on 2026-12-16 (Kraptor and Wing weren't run again, as it isn't
clear who made their music and sounds). Run again on 2026-12-16 with the
mouse, the joystick, the poke that reads only what changed and the title
that is play dropped; and DOS Defender (the Unlicense), which needs a
joystick. Run again later that day with sparse screens no longer blank,
up and down poked (above), the states kept on disk and Liquid War started
by a script:

| Game | Title | Gameplay |
|---|---|---|
| ZZT 3.2 | the demo world's title board and menu | the player on the demo's first board (new) |
| Queen Tetris | its main menu, then its 1 player menu | play |
| Kiloblaster | none kept | four takes of play |
| Mirror Magic II (800 by 600) | its main menu | none |
| Mistral Report | its main menu, then a suspect's dossier (wrong) | none: turn-based menus, whose bars up and down move (not play) |
| Flappy Bird | the bird over the city, before the first flap | none |
| Says Who | its S logo | the board, "Sequence 1" (new) |
| Block Drop | its "click to start" page | its stack, answering clicks (new); its "game paused" box, as the walk's Space pauses it, turned down as still (docs/picking.md) |
| Smiley, Senet | none: their first screen is play (new) | play (new); Senet's with the walk's refused move in its bottom line |
| Four in a Row, Zmiy | no title page; their first screen of play stands in | none: Zmiy's snake is drawn in letters, so its poke reads as words; Four in a Row's columns are chosen by number keys, which aren't poked |
| Emeritus Pong | its main menu (with CWSDPMI added) | none: it stops at a General Protection Fault as play starts, a Pentium or not (below) |
| NGE Nibbles | its copyright page, then its logo | the snake on its first level (new), on up and down |
| EW Snake | none | its colour dialog (wrong): the walk never leaves it, and its slider answers right and left |
| DOS Defender | none | four takes of play (new): its ship and stars, 99.7% background, are sparse, not blank |
| Liquid War | started by a script naming `LWDOS.EXE`: Allegro's start-up log under DOSBox's banner (wrong) | four takes of play (new); its own two programs are still the `launch` error with no script |

Gameplay went from 2 of 15 games to 6 of 16 (ZZT, Smiley, Senet and Block
Drop new), then to 10 of 16 (Says Who, NGE Nibbles, DOS Defender and Liquid
War new; Mirror Magic's and Mistral's menus, EW Snake's dialog, Zmiy's
snake in letters and Four in a Row's number keys still miss). Seven of them are fixtures (ZZT, Says Who, Smiley, Mistral
Report, Senet, Zmiy, Block Drop), with their misses written into
`crates/disc/tests/pick.rs`.

## Cost

8 to 66 s of CPU for a 90 s run, 25 s at the median (Zmiy the most: the
walk quits it and the core revives it from the prompt; with DOS search on,
Zmiy ran in 214.65 s CPU on rime and 224.28 s CPU on hoarfrost on 2026-12-24,
inside the 420 s limit from `DOS_SEARCH_SECONDS`), and as much wall
time on one core: about 17 s a minute of game, three times the C64's. 140
to 650 MB at the peak (Queen Tetris and Mirror Magic II at the top, with
1.5 and 1.7 MB states; the rest under 300 MB and 0.7 MB). Since the states
of a megabyte or more went to a temporary file (`core.Spill`), Mirror Magic
II peaks at 300 MB and Liquid War, with 11 MB states, at 240 to 320 MB. Takes are 1 to 34 KB. Not measured on the owner's
library. The Rust build runs the same games at 17.8 s at the median against
the Python build's 33.0 s that day, for the same reports and takes ([rust.md](rust.md)).
Emeritus Pong passed the 120 s CPU limit in both on 2026-12-17 and keeps
nothing now. Counting `Core::restore` revive frames in `Session::spent`
(Waybill e5738626) explained why: on Zmiy (real mode), `effect` (15,466 frames),
`look` (22,428 frames), and `search` (25,499 frames) account for 63,393 of
74,457 total frames (213.92 s CPU on rime) because quitting to DOS forces
repeated DOSBox Pure reset-and-revive loops. On Emeritus Pong, its unfixable
CWSDPMI/DJGPP `__dpmi_yield` General Protection Fault drops back to the DOS
prompt on every play start, and running those same reset-and-revive loops at
protected-mode `cycles=auto` (`max`) speed still hits the 420 s `SIGXCPU` cap
on rime (408 s wall) even with revive frames charged honestly against
`explore`'s budget. Therefore Emeritus Pong keeps nothing within the DOS CPU
limit (Waybill e5738626). The clicks and the reading of what a poke changed cost little: the six
fixtures' runs took within 2 s of the CPU they did, and ZZT's 8 s less, as
its play is found sooner.

## Tests

ZZT, Says Who, Smiley, Mistral Report, Senet, Zmiy and Block Drop are in
`tests/roms/` (ZZT under MIT, the others under their own BSD or GPL
licences; each SOURCE says where it came from), with fixtures (`crates/disc/tests/pick.rs`) and live
runs at the pin (`crates/disc/tests/capture.rs`, with `RTC.COM` for the CMOS clock).
`crates/disc/tests/dos.rs` covers files, the hash, the start rules, disk images and
confs, CWSDPMI and the clock, the font reading, the walk's answers and the core's revive, reload
and pinned clock with no core; `lists.rs` and
`review.rs` beside it the naming by DOS.dat.

## Left open

Settled on 2026-12-16: the mouse and the joystick, gameplay on eight more
games, games on disk images or with a `dosbox.conf`, CD images over 64 MB,
a start chosen by DOS.dat among several programs, DOS takedowns by program,
sparse screens (DOS Defender's: measured by 8, 16 and 32 pixel squares its
play was as empty as the DOS prompt, but it shows 5 to 13 colours to the
prompt's 1 or 2) and Liquid War's memory (above). Still missing play: a
menu's bar is never play, so turn-based games played on menus (Mistral
Report) keep none; Zmiy's snake is drawn in letters; Four in a Row takes
its columns by number; EW Snake's walk never leaves its colour dialog,
whose sliders answer right and left, so the dialog is kept as play (wrong);
Mirror Magic's walk never leaves its main menu.
Liquid War's walk isn't the same from run to run (two different sets of
takes in five runs at the same commit), and its title is Allegro's start-up
log. A paused take (Block
Drop's) is turned down since 2026-12-16; the walk still presses Space in
play, as it never decides it is in play (`disc::walk`).

Emeritus Pong's General Protection Fault as play starts (33f6c8d1) isn't
the time-stamp counter. Looked into on 2026-12-16 at the pin: the fault is
the same, at the same place (`eip=0001fcfb`, `error=60d8`), with the CPU
pinned to a Pentium (`pentium_slow`, which gives RDTSC), at 2,750, 26,800,
77,000 and 200,000 cycles, on the simple core, with 64 MB, and with
CWSDPMI release 5 and its ring 0 build in place of release 7. Read from the
program: DJGPP's `__dpmi_yield` asks for INT 2Fh function 1680h through DPMI
function 0300h (a real-mode interrupt, no stack given), and that call comes
back to where an earlier `__dpmi_int` call of another kind (one that hands
over a stack of its own) would have returned, which then pops the yield's
stack as its own and loads a stack address as ES. A host returning to the
wrong place looks like DOSBox Pure's doing or CWSDPMI's under it, not
anything a start, a script or an option here reaches, so the task was
stopped with this written down. The dos system keeps `auto`: a Pentium
changed nothing for Pong, and pinning one would change every DOS recipe.

A crack intro is never kept as a title here either (04a34b6d): a DOS title
whose text, read off the screen, says CRACKED or TRAINER is turned down as
`wrong`. PRESENTS and GREETINGS count only over raster bars in a border,
which a DOS screen hasn't got, so Mistral Report's credits ("Greets:") stay
a page of text ([c64.md](c64.md)).

A formula of a DOS run is replayed the way it was captured (saving states as it goes), not as a
straight run: DOSBox Pure runs on from a saved state differently, and straight replays drifted in
the later frames (14 of 35 takes matched, 33 of 35 once replayed this way, 2026-12-29).
