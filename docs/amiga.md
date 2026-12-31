# The Amiga

Added 2026-12-23 with the other systems the review board had listed as not
started. This note keeps how an Amiga game runs and what the first games
showed.

## How an Amiga game runs

- **PUAE at its pin** (GPL-2.0-or-later). Its makefile links no libm on
  Linux, where RetroArch carries one; the pin's `make` adds it.
- **Kickstart 1.3 and 3.1**, which the core needs and doesn't carry:
  `kick34005.A500` and `kick40068.A1200`, found under their own names or
  RetroBIOS's (`bios-retrobios/Commodore/Amiga` on rime, which
  `run::bios_dirs` searches). The `Kickstart 1.3.rom` in rime's
  `library/BIOS` is a 512 KB file of another hash and isn't taken.
- **The machine from the dump** (`puae_model` `auto`): an A500 for a floppy,
  an A1200 when the path says AGA. The name stays the library's
  (`plain_name` off), so a folder's "(AGA)" reaches the core.
- **A game is a folder** of rime's `amiga` library, played by game
  (`BY_GAME=1`, docs/batches.md): the first disk boots, and a game's other
  disks are in drives 1 to 3 (`puae_floppy_multidrive`) when their names mark
  them as its sides. An underscore parts words in an Amiga's names (`Game_Disk1.adf`,
  `Game_Disk2.adf`), as most of the library writes them. Until 2026-12-25 it didn't, so disk 1
  booted alone and every other disk was captured as a game of its own.
- **The pad**: B is the joystick's fire, which starts most games; A is the
  left mouse button (a virus checker's bootblock waits on "left mouse to
  boot"); Start is Return, X Space and Y F1. Select would bring up PUAE's
  keyboard and is never pressed.
- **4:3** (`aspect`), with PUAE's status bar off.

## The mouse (2026-12-25)

Of 1,405 counted games 580 had neither a title nor gameplay. Most stood at a crack intro or a
trainer's menu waiting for a mouse button, which the rules don't press often enough or at all (the
right one has no pad button). Every Amiga game is played once more after the rules, on the
`mashed` line (`System.mash`), one press every 2 seconds for 3 minutes. It doesn't wait for the
rules to find nothing: what the search takes for play on a crack intro's menu or a password
screen would keep it from running (Bagitman, Benefactor). A frame every 9 seconds goes among the
report's rejects as `mashed`, for whoever judges the game.

## Playing on from the mashed line (2026-12-29)

850 games were still short. Sampled by eye, the causes and what answers them:

- **Play reached by the presses was never picked.** The mashed line's frames were only rejects.
  The screens on it that answer the pad are now played on from, like a search's (`pick::played_on`,
  lines `mashed-on1`...), and what they give goes ahead of the rules' own gameplay.
- **Trainer menus are mouse menus.** Fire and the joystick often don't move them. The mouse taken
  down (`m:y40`) and clicked picks "start game" (Rolling Thunder, Rambo III).
- **Prompts and menus of players** want a key: F1, 1, Return, Space, N.
- **Disks numbered without the word "disk"** (`hrtchi-1`, `Apidya2`, `Zool (1)`, `BAT - 2-2`)
  booted alone, so "insert disk 2" had no answer and each disk was a game of its own. They are
  now sides (`library::side_of`, `.adf` and `.adz` only).

## Skipping the trainer (2026-12-29)

264 games still showed only intros, trainer menus and boot screens. Menus that wait on F10
or Return, ask several Y/N questions, or put "start game" at the bottom of a mouse menu
weren't answered often enough or at all, so the `mashed` line now presses F10, Return and N
three times running, clicks up from the bottom of a mouse menu, and runs for 4 minutes
instead of 3 so the whole sequence comes round twice and the game has time to load.

## Disks asked for mid-game (2026-12-31)

Many games stop at "insert disk 2" in the first drive. A dump with several disks gets a
`prompted` line as well as the `mashed` one: each time the screen stands still for 12 s under
the presses, the next disk goes in (`d:2`, held 30 frames), then 3, and round to 1 again. It
is a line of its own because a disk pulled out under a game that didn't ask raises "You MUST
replace volume" and can end the run. Until 2026-12-31 the line swapped by the clock (40 s in,
then every minute), which pulled disks out under games that hadn't asked and was rarely in
time for the prompt. A later disk's dump (`agony-2.adf`) is no longer a game of its own: it
isn't searched, listed or counted (`games::later_disks`).

A folder whose floppies differ only by a last letter from `a` (`woda`, `wodb`) is a set too
(2026-12-31). A set's disks may be numbered from 0 (`_Disk0`, the boot disk) and past 9 (`_Disk10`). Until
2026-12-31 neither was read: the boot disk ran alone and the rest as a second game.

The joystick in port 1 (`puae_joyport_order` 2143), an A1200 and `puae_cpu_compatibility`
exact found no new screen on 8 stuck games, so none is a search way (2026-12-31).

Still not handled: Workbench windows whose game is an icon to open, and menus that answer
neither pad nor this sequence (Airball's trainer), games
that ask for a code from the manual, data disks asked for by name, and crashes of the core.

## Mouse menus (2026-12-31)

Menus worked by the mouse alone (language flags, "start simulation", "new game") stood still:
the `mashed` line clicks where the pointer happens to be. Every Amiga game now gets a
`clicked` line too (`System.sweep`): the pointer is taken to the top left, then over the screen
row by row with a click at each stop and Return after each row, for a name asked for. Of 8
blocked games tried, 7 gave a gameplay picture.

## The first games (2026-12-23)

Seven games from rime's library on the desktop: Stunt Car Racer, Zeewolf,
Pinball Dreams, Shadow of the Beast, Speedball 2, Bomb Busters and Another
World. Every one gave a title; two gave gameplay. What stopped the rest:

- A virus checker's bootblock that waits on the left mouse button (Zeewolf,
  Shadow of the Beast): A is that button since.
- A crack intro that runs until a key (Speedball 2), and a protection screen
  that asks for a code from the manual (Another World).
- A disk that isn't the first (Shadow of the Beast's folder names its disks
  `BEAST1-1` and `BEAST1-2`, no mark the sides rule knows).

A dump took a median 296 s of CPU, most of it the search for play that wasn't
found. The search runs a fixed number of frames, so `search_seconds` is only
its CPU limit: 1,200 s, since a place takes 1.6 to 3 times the desktop's time
(360 s killed 44 of hoarfrost's first 54 games).

A state is about 1.2 MB and the search keeps many, so a long one needs more
than 1.5 GB: Accordion and 3D World Tennis ran out after some 900 restores
("core couldn't restore a state": PUAE couldn't allocate the next one) and
peak at 2.1 and 2.4 GB. The limit is 3 GB.

## Where a capture's time goes (2026-12-25)

A capture ran about 182,000 frames, 91% of them the search for play, about 900 CPU seconds on
a place. Of 851 judged dumps 158 gave a gameplay picture (85 of those from the search); the 693
that gave none took 130 of 155 CPU hours. Fifty of them were captured again with each find of the
search logged, 30 whose judged picture came from the search and 20 with none:

| search frames | CPU per capture | judged pictures kept | games keeping one |
|---|---|---|---|
| 150,000 | 1.00 | 39 of 39 | 30 of 30 |
| 90,000 | 0.70 | 38 | 29 |
| 60,000 | 0.54 | 33 | 26 |
| 45,000 | 0.45 | 28 | 23 |
| 30,000 | 0.35 | 25 | 22 |
| 15,000 | 0.25 | 18 | 17 |

The Amiga's budget is 60,000 (`System.search_frames`). Counting the games whose picture needs no
search, that keeps about 93% of games with gameplay at 1.85 times the games an hour.


## States are not exact, and saving one changes the run (2026-12-30)

A capture picked each Amiga take by restoring a saved state and playing to its frame, and a
formula replayed it the same way. Measured on three drifting dumps (Dojo Dan, Pang, Microbes):

- A run from power-on with no save or restore is exact: twice over it gave the same twelve
  frames. It differed from the capture's picture on 11 of the 12, some by a colour cycle a step
  out, some by another state of the game (Pang's clock at 090 where the capture's was at 095).
- Saving alone changes what comes later: one save at the middle of Microbes' run gave other
  pictures at frames 9,180 and 9,534 than none. PUAE's `save_cia` updates and reschedules the
  CIA timers before it writes them.
- A restore repeats itself, on the desktop and on a place alike, but it is not the run it was
  saved from. So a line of play branched from a state (a probe, a poke, the search, `dev more`)
  is a game no run from power-on plays.

So on the Amiga and CDTV (`System.straight`) a take is the frame a run from power-on draws with
no save and no restore. The capture still picks with states, then makes every line again that way
(`formula::rebase`) and judges each take on what that run drew (formula/straight.rs): a take
whose frame doesn't pass moves to the nearest that does, up to 420 frames away, or becomes a
reject. A formula's replay runs straight too. The render no longer has to match its sample to 4%
(the `unstable` reason), since the restored render isn't kept.

Formulas written before this are remade with `picture-disc formulas straighten`, which judges
each take the same way and writes the new formula and what changed to `--out`, leaving the work
folder as it is.

The same rules can't tell every menu from play, so look at pictures that changed.

The clock is pinned too (`clock: "1990-01-01"`, 2026-12-30). Until then PUAE read the wall's
`time()`, and a game that seeds from the clock chip (excellentcards, Sunny Spells) drew a
different picture on every run, straight or not.

After the pin and `formulas straighten`, a replay of all 2,327 Amiga formulas gave 9,413 of 9,413
takes the same (before: 8,407 of 9,542). A formula straightened with another build of the runner
(or before a change to what the machine sees, as the clock was) has to be straightened again.

## Prompts and trainer menus aren't play (2026-12-29)

At least 105 games' gameplay pictures, looked at by eye, were only crack intros, trainer menus,
AmigaDOS prompts and boot screens. Many passed because they answer the pad, which spared them
the `text` rule. On the Amiga (a take with the `computer` fact) a take that answered is now
spared only when under 5% of its filled cells stand in words, or in fewer than 3 rows (20% and 4
elsewhere). An AmigaDOS prompt is at 8% on 3 rows, the tile games looked at under 4%. 96 takes
it newly turns down, looked at by eye, were prompts, trainer and credit screens and text
adventures: no action game. `dev suggest` applies it to reports captured before.

Still passing: intros in large, shaded or drawn letters, scrollers on a few rows, and logos,
which are most of that list. Counting letter shapes at low resolution caught more of them but
also turned down tile games (a cave, a maze, Qix), so it wasn't kept.

A text adventure's screens are text too, and a share of them can't tell it from a game stuck in
a trainer menu, so they are named by dump in `crates/disc/src/parser-games.tsv` (Infocom's and Magnetic Scrolls'):
their frames of play are never `text`. Add a dump there when a parser game loses its pictures.
