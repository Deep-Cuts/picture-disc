# Missing and wrong pictures: what goes wrong, and what fixes it

Waybill 5c1bd7eb, 2026-12-18. The whole library had been captured (43,988
dumps), and too many games had no title, no gameplay, or the wrong picture.
This note says why, what change fixes each cause, and what each change gained
and lost when it was tried. The changes went in on 2026-12-18, all but the DOS
one, after a second look at 235 other dumps, the C64's and Spectrum's marked
without knowing which rules made which picture: 70 Spectrum games had 17 better
titles and 2 worse, and gameplay gained on 6 and lost on 3; 70 C64 games 8 better
titles and none worse, and gameplay gained on 9 and lost on none; 95 pad games 2
better titles and gameplay gained on 3. What they did is in the section of each
cause below.

## In short

**In most failing games the right picture was on the screen.** The rules took
another moment, or turned the right one down. So this is mostly a matter of
picking, not of emulation or longer walks.

With every change below on at once, estimated over the whole library:

| System | Dumps | Right title | Any gameplay | Title and two gameplay |
|---|---|---|---|---|
| Spectrum | 28,556 | 11,000 to 17,800 | 9,700 to 13,300 | 3,300 to 5,000 |
| C64 | 12,998 | 3,700 to 4,900 | 2,900 to 5,500 | 1,500 to 2,800 |
| NES | 955 | about 70 more | 760 to 800 | 560 to 650 |
| GB | 601 | about 40 more | 480 to 510 | 380 to 450 |
| GBC | 542 | about 20 more | 430 to 450 | 350 to 360 |
| DOS | 263 | not changed | not changed | not changed |

These are estimates from about 80 dumps a system, so read them as rough: a
thousand either way on the Spectrum and the C64. "Any gameplay" also counts the
wrong ones. About three in four new gameplay pictures looked at by eye were
real play; the rest were menus, name entry or story pages.

Build them in this order:

1. The Spectrum title rules, with Fuse's whole states.
2. The C64 gameplay pokes and title rule.
3. The text rule, which every system shares.
4. The pad title rule.

DOS gets nothing: the rule tried for it gained one title in 34 (cause 8). Its gaps were filled by
scripts since (causes 14 and 15).

Then capture everything again once, not once per change.

## How it was measured

- **A fixed test set**: 497 dumps, drawn at random from each way of failing
  and from those that looked right (`/scratch/picture-disc/triage/testset.tsv`).
  DOS has 72 of them, and 14 of those never start.
- **An answer key.** For all 92 Spectrum and 92 C64 dumps, the screens of the
  walk were laid out in a strip and marked by eye: which one is the title, which
  ones are play, or that neither ever showed (`strip-marks.tsv`). The same for
  the titles of 66 pad games and 34 DOS games (`pad-title-marks.tsv`,
  `dos-title-marks.tsv`). These are an agent's marks, not the owner's: the
  owner's own sheet had no verdicts yet.
- **Same core before and after**, except where the core is the change.
- **Estimates** weigh each result by how many dumps of the library failed the
  same way.

What the marks say is possible at most:

| | Title was shown | Play was shown | Neither |
|---|---|---|---|
| Spectrum, of 92 | 71 | 41 | 10 |
| C64, of 92 | 56 | 44 | 31 |

## The causes, most games first

### 1. Spectrum titles: the walk's last screen is kept, not its first

When the rules find no play, they kept the screen before the walk's **last**
press. The walk goes on pressing for up to 24 presses, so that screen is often
a menu, a game over or play itself. And when they do find play, they kept the
last screen a press left, which is often the controls menu.

A Spectrum tape seldom opens on a crack intro, so the first screen a press
left is the better pick. Two smaller changes go with it:

- Play standing still is no longer kept as the title (games with no title page).
- A game's own plain-text menu is no longer taken for BASIC. Both use the
  ROM's font. Two thirds of the 1,567 Spectrum dumps turned down as `boot` were
  such menus. Reading the words tells them apart ("0 OK, 0:1", "Program:").

| Of the 71 that showed a title | Right | Wrong | None |
|---|---|---|---|
| Today | 33 | 18 | 20 |
| Fuse's whole states (cause 2) | 42 | 23 | 6 |
| and the first screen | 52 | 10 | 9 |
| and the two smaller changes | 54 | 11 | 6 |
| and menu reading (cause 5) | 55 | 10 | 6 |

Dump by dump, 27 titles were gained and 5 lost. Gameplay was gained on 16 dumps and
lost on 3, for a reason given in cause 3.

### 2. Spectrum pictures turned down as `unstable`

A picture is rendered again from a saved state, and turned down if it comes out
different. Fuse's saved state left out where the tape stands and the phase of
the flashing cursor, so the second picture often differed: 3,330 dumps have no
title for that reason alone.

The fix saves the core's whole memory, as was done for VICE
(`cores/patches/fuse/0002-whole-states.patch`). On the test set `unstable` fell
from 46 to 0, and 900 of 900 states checked on 30 dumps repeated exactly. It
costs no CPU (199 to 188 s).

One trap, found by building it: a core built to count what runs (`cores build` trains it
that way) keeps those counts in the same memory, as linked lists. Loading a state then
wound back a list it was adding to, and went round in it for ever. The state code now
counts nothing. VICE's version of the same code has the same gap and has not hit it yet.
The trained core gives the same takes as the plain one on all 92 dumps.

It has one consequence: the patch changes pictures, so by the publishing rules
no Spectrum picture from the old core can be published. **All 28,556 Spectrum
dumps have to be captured again.** The title rules above need that anyway.

### 3. A wrong title takes the gameplay with it

When play is kept as the title, every later frame of play is turned down for
looking like the title. Worse, only frames after the title are tried at all, so a
title taken late in the walk leaves nothing. Of the 42 Spectrum and C64 test dumps
that showed play and kept none, nothing was even tried on 28. With all the changes
on, 11 of those 28 have gameplay.

### 4. C64 gameplay: only one joystick, only left and right

To tell play from a story page, the rules hold right, then left, and see whether
the picture differs. On the C64 that was joystick port 2 only, and never up or
down. Many games use port 1.

Adding port 1 and up and down at once made things worse: menus and intros answer
too, and then they count as play and move the title (34 right titles fell to 23).
Port 1 also shares its wires with the keyboard, so a poke at the READY prompt
types on it. So the title is settled first, with the old pokes, and only then are
the new ones used.

| C64, 92 dumps | Right title, of 56 | Dumps with gameplay | Title and two gameplay |
|---|---|---|---|
| Today | 26 | 24 | 13 |
| With the title rule (below) | 34 | 25 | |
| With the text rule (cause 6) | 34 | 27 | |
| With the new pokes | 34 | 40 | 21 |

Of the 13 dumps the pokes gained, 8 are real play (Wizard of War, Superbowl,
Thunderhead, Number Nabber and others), 5 are menus or a title. Their cost is at
the end of this note.

**The C64 title rule.** When no play was found, the last press was right 8 times
and wrong 20. The new rule looks at the screens the walk pressed on, in order:
after the machine's own blue screens, and before any screen comes round again,
the first one that a press did not leave is the title. A crack intro goes away at
the first key; a title often wants a certain one. That is 26 to 34 right of 56:
9 gained, 1 lost. No C64 dump lost its gameplay.

This is close to what rules can do here. The best rule fitted to the answer key
itself reached 35 to 37. The other 20 need someone, or something, that can tell
a crack intro from a title by looking.

### 5. Spectrum menus nobody reads

The walk pressed the same keys on every Spectrum game, whatever the menu said. It
now reads the screen when it is in the ROM's font, and presses the key for START,
for Kempston, or ENTER as the menu asks. Six more test dumps got gameplay, all of
it real play (Captain Blood, Flak, Space Command), and none lost it. Games that
draw their own letters are still not read.

### 6. Tiles taken for text

A frame is a page of text when half of its 8 by 8 cells could be letters. A maze, a
brick wall or a tennis court is made of small tiles that could be letters as well,
so Pac-Man, Dexterity, Bugs Bunny Crazy Castle and Night Flight lost all their play.

Letters stand in words; tiles repeat. The new rule counts only cells that stand in a
row of three or more **different** shapes, and wants four such rows. It is used only
for a frame that answered the pad. Of 66 frames of play marked by eye it frees 64,
and it still holds 30 of 34 menus.

On the 231 pad dumps, gameplay was gained on 19 and lost on none. Over the saved
reports of the whole library, it frees a frame for 214 C64, 53 Spectrum, 23 GB, 7
GBC and 9 NES dumps that have no gameplay now.

### 7. Pad games: the demo is kept as the title

The rules press Start every second and keep the first screen Start leaves, unless
it leads to a screen the game reaches by itself. That exception, made for intros
(Link's Awakening), also throws out real titles: Start on Bomberman's title leads to
stage 1, and so does the demo. The title is passed over and the demo is kept.

But Start in the demo goes **back** to the title. So when Start leads to a screen the
game showed before, that screen is the title. On the 231 dumps this fixed 12 titles
(Olympic Summer Games, Bomberman, Fist of the North Star, Pipe Dream, Karateka,
Tetris 2) and lost 2 (Rodland, Ghosts'n Goblins), and 11 more dumps got gameplay. It
costs nothing: the probes were made already.

With causes 6 and 7 together, 30 pad dumps got gameplay that had none, and none lost
it. 24 of the 30 are real play.

### 8. DOS: the maker's logo is kept as the title

A DOS game shows a logo, then its title, then a menu, and the first still picture is
kept. Of 72 dumps 58 ran, and 34 of those showed a title. Today 13 of the 34 are right.

A logo is small on a plain ground, so taking the screens that are less than 60% one
colour first looked good on the strips: 20 of 34 instead of 13. Run for real it gave
**14 at best**. Titles are also missed because the picture never stands still or the
walk has already answered a setup page, and no order of the list helps with that. The
prototype was taken out again. For 263 games, picking the title by eye in review is
cheaper than another rule.

### 9. Game Boy Color: fades, languages and logos

All 541 titles kept were looked at (2026-12-19). About 35 were caught partway through a
fade, 70 were a menu of languages and 80 a publisher's logo or a legal page. A Game Boy
Color fades its screens in by changing their colours, which the older machines can't, and
a European cart opens on its languages, which the untouched boot never gets past.

Three changes, for `gbc` only at first (`System.menus`; `gb` has the first two since, cause 11):

- **A faded pick moves on to where the fade settles** (`probe::settled`): the next screen
  held for a second, within four, whose colours stand where the faded one's do.
- **The menus are pressed through** on a line of their own: Start, then A and Start in turn,
  one every four seconds for half a minute. Every screen that line or the untouched boot
  held for a second (`probe::shown`) is a title to look at, and up to eight are kept, the
  likeliest first (`takes::title_score`).
- **Logos go in the known bad screens.** A title screen two differently named games share
  is a logo, a language menu or a legal page: all 179 found were (but for screens all
  but blank, left out), so they are in the work folder's `screens/gbc.tsv`.

The rules still can't tell a title from a busy logo well: of 88 games marked by eye the
first title is right in 50, where it was in 41. But the title is among the eight in every
one, so picking it is a glance in review, or the suggested picks' job
([suggestions.md](suggestions.md)): they found one for 531 of the 542 games. A capture
takes the same time to within a second, and nothing changes on the other systems (45 Game
Boy and 45 NES games came out the same, take for take).

### 10. C64: a crackers' intro is kept as the title

A cracked dump opens on the crackers' own screen, and 1 kept title in 6 of the by-game
capture was one (2026-12-19). [c64.md](c64.md), "Crack intros that draw their own
letters", says how they are told now and how the title past one is found. The rules were
made on 360 games drawn at random and then 500 more, 100 at a time, every old title marked
by eye as an intro or not:

| Games | Intros before | Still an intro | Other titles changed for the worse |
|---|---|---|---|
| 360 the rules were made on | 67 | 5 | 3 |
| 100, then used for the rules too | 24 | 3 | 0 |
| 100, the same | 18 | 5 | 1 |
| 100, the same | 22 | 2 | 1 |
| 100, the same | 16 | 4 | 2 |
| 100 looked at once, at the end | 14 | 1 | 1 |

- **On the last 100, which no rule was made on**: 14 intros became 1. One title was lost,
  Hysterix, a homebrew game that says PROUDLY PRESENTS itself. Two more pictures could be a
  crew's or a maker's. The 100 before it, when they were new, had 5 left of 16.
- **What comes instead**, on the last 100: the game's own title page in 4, its first screen
  of play or another page in 4, and nothing in 5. About half get no title, as the crackers
  cut it or the walk never got to it.
- **Gameplay** was found for as many games as before: 317 of the 570 captured again, 318
  before.
- **On the 92 C64 dumps of the answer key** three titles came right (GFL Championship Football, Mail
  Order Monsters and Italy '90 Soccer) and one was lost, a music disk whose scroller greets
  other crews.
- **What is still missed**: an intro with no words in plain letters whose game loads slowly
  (LED Storm, Test Drive II), one behind another picture (Pocket Rockets), and a second part
  of a crew's own (Long Life's instructions). What is still lost: a title the crackers wrote
  their line into (Archon III, Jungle Hunt), or whose own text greets.

### 11. Both Game Boys: play behind name entry, and titles past the menus

By 2026-12-19 every Game Boy game's pictures had been marked, and 270 of them still had
no right title (94) or nothing that shows the game played (190). Looked at on sheets, two
things blocked nearly all: a title the rules passed over for another screen, and a played line
stuck on a name entry, a choice of language, team or track, a password page or a story.
Two changes ([gb.md](gb.md) has how they work):

- **Game Boy titles get the menus line and up to eight titles**, as cause 9 gave the Game
  Boy Color. The title kept before stays first (`System.title_first`).
- **A game whose takes show no play is searched for it** (`System.search`,
  `pick/search.rs`, both Game Boys), from saved states and with 17 ways of pressing on.

A third of the list, drawn at random, was not looked at until the rules were done. A
game counts only if a new picture was seen to be right by eye:

| Filled, of those that lacked it | Rules made on | Held back | All |
|---|---|---|---|
| GB title | 43 of 55 | 21 of 28 | 64 of 83 |
| GBC title | 0 of 7 | 0 of 4 | 0 of 11 |
| GB gameplay | 45 of 63 | 21 of 31 | 66 of 94 |
| GBC gameplay | 47 of 64 | 17 of 32 | 64 of 96 |

**On 873 games not on the list** (436 GB, 437 GBC), before against after:

- **First title**: the same screen in all but one. On 31 GB games it is a better moment of
  it, settled after its fade. Spanky's Quest has its title third now, behind a choice of
  tower: settled, it reads as a page of text.
- **Gameplay**: 86 games had none, and 83 of them have some now. 165 more have a new first
  one. On sheets nearly all are real play, and often better than a menu or a demo that
  was first. Worse are Harvest Moon 2 (a name entry) and Pokemon Puzzle Challenge (its
  pause menu), with the old take behind.
- **The pictures the owner had kept** are all still in the reports, as a take or turned
  down, on these games and on the listed ones. Two that were only suggested are gone, with
  the title's better moment: one of We're Back!'s four gameplay takes (others came instead)
  and a blank one of SolarStriker's.
- **40 NES games** came out the same, take for take.
- **Time**: 7 to 10 s of CPU a game, over the whole run.

**What was tried and failed:**

- **The likeliest title first on the Game Boy**, as on the Game Boy Color. Its titles are
  often a logo over plain lines of text, which the score puts last: 17 of 436 games lost a right
  first title to a level or a cutscene. Keeping the old title first lost none but one.
- **One poke to tell a menu from play.** A cursor and a player both move. Holding a
  direction for 96 frames and counting the frames and places that change does tell them.
- **Telling a credits page by its words.** Many use drawn letters. That all four directions
  do the very same thing does it, and turned down none of the 148 takes of real play that
  passed before.
- **Putting every find before the takes there were.** A quiet find (a garage, a map) then
  went before real play. Finds that don't go on playing now come after.

**What is left**, 30 titles and 60 gameplay:

- **Five cartridges that this core doesn't run right, or that hold no game**: Joshua, NIV
  Bible and Exodus draw garbage, and Mortal Kombat I & II goes blank once a game is
  picked. King James Bible is a book.
- **Games that want an exact word or order**: the four Jeopardy! games, Super Black Bass
  and F1 Pole Position (names to enter), the other fishing games (a lure), Vegas Stakes,
  the three Wizardry games (a party) and E.T. Digital Companion. A script each would do it.
  None was written: what a script could share, the search already does, and every one of
  these needs its own.
- **Games with little to see move**: Othello, Soccer Manager, Player Manager 2001, Yu-Gi-Oh!,
  Sea Battle, Millionaire. Menus and boards are the game there, so some takes may do.
- **Menus or talk the search goes round in** until its frames run out: Street Racer,
  Chessmaster, LEGO Racers, Pocket Racing, International Rally, Razor, F.A. Premier League Stars,
  Dragon's Lair, Laura, AirForce Delta, Rainbow Six, Mario Golf, both Austin Powers and more.
- **Three had play among their takes before** (Jelly Boy, Ren & Stimpy, Minesweeper) and have
  the same now. They are counted as not filled.
- **Titles**: the eleven on the Game Boy Color had the menus line already. In a few (Wacky
  Races, Carrot Crazy, Tasmania Story) the title is in the report, turned down as a
  `duplicate`: the screen goes on moving, so the settled frame taken in its place had lost the
  name. Keeping such a spare when it looks unlike the titles kept is the next thing to try.

**The NES has both rules too** since the same day: 138 of its 165 games with no gameplay
have some now ([nes.md](nes.md), "All 955 again").

### 12. C64: play the walk never reached

By 2026-12-19 every C64 game had been captured, and 2,425 games (3,338 files) had
no gameplay (1,720), no title (262) or neither (443). The walk presses its way down one
road, and most of them got stuck on it: at a trainer's questions, a page of instructions, a
menu or a choice of joystick, or play was there and the rules didn't know it. Three changes
([c64.md](c64.md), "Looking past the walk", has how they work):

- **A game whose takes don't play is searched** from every screen its walk held
  (`System.explore`, `pick/explore.rs`), with the keys its own words ask for first. Play is
  told by what a held joystick moves, an adventure by a prompt that takes LOOK.
- **Titles**: the other screens held before play are kept behind the first.
- **The second walk loads another file** when the disk's first one can't run.

A third of the games, drawn at random, was not looked at until the rules were done. Counted by
game, and only if a new picture was seen to be right by eye (an agent's eye, on sheets):

| Filled, of those that lacked it | Rules made on | Held back | All |
|---|---|---|---|
| Gameplay | 644 of 1,452 (44%) | 311 of 711 (44%) | 955 of 2,163 (44%) |
| Title | 96 of 456 (21%) | 46 of 249 (18%) | 142 of 705 (20%) |
| Nothing missing any more | 650 of 1,617 | 312 of 808 | 962 of 2,425 |

Of the gameplay offered 85% is right (955 of 1,122 games), of the titles 48% (142 of 296).

**On 300 games that were right already** (345 files), before against after: the first title
is the same screen in every one, and no title or gameplay was lost. 13 files have a title that had
none, and 38 have another first gameplay take, on the sheets mostly real play where a menu,
a logo or GET READY was first. Block Shock and Quarterhorse are worse off, with a page of
text first and the old takes behind.

**What was tried and failed:**

- **Starting another file on the first walk.** Gato's loader of one block looks like a broken
  program in the directory, and lost the game.
- **Telling BASIC's prompt by its words.** They can't be read on every screen, so The Hall kept
  the prompt as play. The machine's memory tells it.
- **Holding a direction only.** A cursor that moves once a push then looks dead. The joystick is
  let go for four frames first.
- **Turning down a board that looks like the title.** It dropped more good second pictures than
  bad ones.
- **A rule for the disks with an Action Replay LOADER.** They run, and stay blank.

**What is left**, 1,208 games with no right gameplay and 563 with no right title. Of the 400
held back games that still have no gameplay, 295 run but the search found none, 81 stay stuck
where the walk did and 24 never run:

- **A joystick moves nothing, or something else comes first**: Great Courts, Bomb Squad,
  M.A.F.I.A, America's Cup Challenge, Falkland, and the pool games. Each wants its own keys.
- **Instructions, trainers and menus the search doesn't get past**: Wizball, Pulsoids, Ranarama,
  Super Robin Hood, Spy vs Spy 2, Critical Mass, Castle Master.
- **Menus kept as play**, as their cursor goes right and left: Football Manager 3, Locomotion,
  Pocket Rockets, Super Cycle, Supercars, I Play 3D Soccer.
- **Disks and tapes that don't load or crash**: Miner, Last Ninja 2, Arachnophobia, Prizone and
  about a dozen .t64 tapes that load below `$0801`.
- **Titles**: many aren't in the dump, as the crackers cut them. What is offered in their place is a
  page of instructions, a crew's intro, or play itself (Spelunker, BMX Racers 2, Ultima II).

### 13. Spectrum: play the walk never reached

By 2026-12-19 every Spectrum game had been captured too, and 4,305 (13,760 files) had no
gameplay (3,713), no title (351) or neither (241). On sheets of 156 of them the walk had
stopped at, most games first: a question BASIC asks and any key fills with letters (about 45),
play it did reach and the rules turned down (40), a menu in the game's own letters or one that
wants its keys defined (25), word and strategy games with nothing that moves (25), dumps that
never start or fall back to BASIC (14), and snapshots that open past their title (13).

The C64's search (cause 12) now runs on the Spectrum, with hands, questions and typing of its
own ([zx.md](zx.md), "Looking past the walk", has how it works).

A third of the games, drawn at random, was not looked at until the rules were done. A game
counts only if a new picture was seen to be right by eye (an agent's eye, on sheets). Gameplay
was counted on random samples, titles on every game offered one:

| Filled, of those that lacked it | Rules made on | Held back | All |
|---|---|---|---|
| Gameplay | 83 of 150 looked at (55%) | 163 of 300 looked at (54%) | about 2,150 of 3,954 |
| Title | 40 of 388 (10%) | 17 of 204 (8%) | 57 of 592 (10%) |
| Nothing missing any more | not counted | 161 of 300 (54%) | about 2,300 of 4,305 |

Of the gameplay offered 71% is right on the held back games and 76% on the others, of the titles
57 of 99. One more rule came after that count, as six of the 67 wrong ones on the held back games
were a program listed over BASIC's prompt. P is pressed there now ([zx.md](zx.md), "BASIC's own
prompt"). The 1,337 files it could touch were captured again: 70 changed, about 38 listings went
and six games got play instead, but Super Bridge and Touchdown lost a right picture. About nine
listings are left, in letters of the game's own with a command half typed under them.

**On 300 games that were right already** (a file each, the best copy), before against after:
the first title is the same screen in every one, and no title or gameplay was lost, nor any one
picture of play but put behind a new one. 4 have a title that had none, and 33 gameplay (about 22
of them right). 59 have another first gameplay take: 14 were a menu or a title and are play now
(Go to Hell, Super Hero, Wally Kong, Repton), about 40 show the same play, and four are worse off,
with a menu, a sign-up page or a bare sea first (N.E.I.L. Android, Double Dash, Aquasquad,
Bingsete).
The 20 C64 games captured before and after are the same, take for take and byte for byte.

**What was tried and failed:**

- **All hands at once**, to see whether any key does anything. INKEY$ is empty with two keys
  down, so most games in BASIC looked dead. They are tried one by one.
- **A hand of Space, Shift, Enter and 0.** It found menus.
- **Keeping only a picture that a key changes** when nothing plays. It lost Backgammon, Potty
  Planter and others that wait for a line. It is asked of the first screen after the title only.
- **A title from any kept gameplay take**, as on the C64. It gave levels. Only one from the first
  five seconds, or with a title's words, will do.
- **Reading BASIC's variables** to tell its prompt. Fuse hands out no memory, and since its
  states are the core's whole memory ([zx.md](zx.md)) they are no snapshot that can be read either.

**What is left**, about 1,800 games with no right gameplay and 535 with no right title. Of the
137 held back games of the sample that have none, 70 were offered nothing and 67 a wrong one:

- **About 30 are dumps that stop**: a reset to the copyright line, a loader broken off by a key
  (turbo loads stop at Space), or a program that ends in an error or its own listing.
- **About 50 stay in menus, key setup, names and questions.** Menus drawn in a game's own letters
  can't be read, so their keys are guessed. These are also the most of the wrong pictures.
- **About 20 show instructions or a story**, and 20 a title, a demo or GAME OVER as play.
- **Eight open on a board that holds still** (Spectrum Micro Chess, 747 Flight Simulator, Priest
  & Vampire), which is kept as their title and so not as play.
- **Titles**: most aren't in the dump, as a snapshot was taken after them. Play, instructions and
  a first question are what is offered in their place.
- **87 files ran out of their 120 s of CPU** and keep their old capture: tapes that Fuse runs
  slowly (Rescate Atlantida, Lazer Tag, Transformers) and the search on top of that.

### 14. DOS: each game wants something of its own

On 2026-12-20, 205 of the owner's 303 DOS games had no gameplay (127), no title (15) or
neither (63), and eleven more had no system at all, as they are over 64 MB in small files. The
walk got stuck in menus, stories, character creation and name entry, which take a mouse and keys
of their own: 136 of the 185 scripts below do nothing but press them. 23 run an installer or write
a setup file first, 15 want another speed, eight a CD and five a sound card at IRQ 5.

Three rules went in ([dos.md](dos.md)): the game is told from the tools, cracks and trainers
beside it, files past 64 MB stay on disk, and a walk with no play is searched past, as on the C64
(cause 12). On the 192 games that could start, the search offered 29 gameplay and 22 of it was
right. The rest is by hand: **185 games have a script that plays them to a picture chosen by
eye**. The scripts name programs and frames, no game data, and are kept in the work folder's
`scripts/dos`, not here. dos.md has what cured more than one game.

Counted by game, and only if the new picture was seen to be right by eye (an agent's eye, on
sheets):

| Filled, of those that lacked it | The 205 | The 11 big ones |
|---|---|---|
| Gameplay | 153 of 190 (81%) | 10 |
| Title | 59 of 78 (76%) | 8 |
| Nothing missing any more | 167 of 205 (81%) | 8 |

95 of the 127 games that lacked only gameplay also have another first title, the one chosen by eye.

**On the 98 games that had both**, all captured again: 96 have the same takes, frame for frame.
Ultima V and Duke Nukem 2 differ because they have scripts now: their first titles were a maker's
logo and a page of text, and Ultima's gameplay was its menu. A first try lost Titus the Fox and
Sango Fighter, as it let the program DOS.dat names start before the batch file or loader that runs
it. It only does now where a lone program near the top would win otherwise.

A scripted game costs 25 s of CPU on average (19 in the middle, 262 at most: X-Wing plays 42,000
frames), a walked one 58 s (47 in the middle, 246 at most).

**What was tried and failed:**

- **Taking titles from the search**, as the C64 does. It took a board and a GAME OVER.
- **Typing at DOS's prompt.** It reads words and answers, so it looked like an adventure.
- **`max` cycles** for games that unpack for minutes. They follow the host's clock, so takes
  don't repeat. 200,000 fixed ones do.
- **A search as long as the Spectrum's.** Five of 192 games ran out of CPU and lost their title;
  the limit is twice that on DOS.
- **Rules for IRQ 5, for a made CD and for fewer cycles.** Each would mean capturing a game again
  on a guess; a script states it once. Worth building if the library grows.

**What is left**, 38 of the 205 and 3 of the big ones:

| Game | Has | Cause |
|---|---|---|
| ES: Arena | title | A key on its title goes nowhere further |
| King's Quest 6 | title | PLAY on its menu takes no click and no key |
| Lands of Lore | title | Black after the champion is chosen, with every setting |
| The Dig | title | Hangs when a game starts, and once missed `muscript.scr` |
| TIE Fighter, The Settlers | title | Copy protection that asks for the manual |
| EIS Hockey Manager, Chuck Yeager's Air Combat | no | Same, before the title |
| Lost Vikings | no | Its protection stops it: "Kopierschutzfehler" |
| Descent 2 | no | `GROUPA.PIG` isn't in the dump |
| Star Trek 25th Anniversary | no | The CD's speech files aren't in the dump |
| SLIPINST, Slipstream 5000 | no | Pieces of their installers aren't in the dump |
| Raptor | no | Wants SETUP, which quits without `FILE_ID.DIZ` |
| Test Drive III | no | Only the add-on kit of cars and roads |
| Ancients DW (three zips) | no | One game split over zips; alone each shows a group's intro |
| Toon Machine, Teen Agent | no | Same |
| Comanche (`comhbd01.zip`) | no | Zips in a zip; the same game is whole in `comanche kill` |
| Realms of Arkania 2 | no | Its installer asks for Disk #1 |
| Castle of the Winds, Sim Town | no | Windows programs |
| Golden Axe | title | A Mega Drive emulator with Golden Axe III |
| Wipeout | no | A crack's page, then nothing |
| Silent Service II | no | R6003, divide by 0, at every speed |
| Dark Forces | no | Can't find `HelNum.fnt`, though `DARK.GOB` has it |
| Wing Commander: Privateer | no | JEMM stops, and its INSTALL is damaged |
| Pinball Fantasies | no | Asks for the Deluxe CD, under every label tried |
| Hardball 5 | no | Stops with an error in `GMTOOLS.C` |
| I Have No Mouth, and I Must Scream | no | "Resource error" |
| Jagged Alliance: Deadly Games | no | "Problem reading CDRom" |
| Theme Park, Flight Simulator 5 | no | Hang before their first picture |
| Keen 1, The Incredible Machine | no | Print garbage and quit |
| Retaliator | no | Quits |
| Syndicate Wars, The Orion Conspiracy | gameplay | Big ones: no title of their own was seen |
| Longbow (AH-64D) | no | Big one: it runs to its base, but no flight was found |

Weak but kept: Jagged Alliance's gameplay is its page for hiring, King's Quest 7's title is plain
words, Cosmic Crusader's its score page, and Crusader: No Remorse's its start menu. The other 32
dumps with no system hold no DOS program: 24 zips of one Comanche set, Windows games (Battle
Chess, Chips), and parts of Day of the Tentacle, Syndicate Wars, Teen Agent, Toon Machine and
Ancients.

### 15. DOS: one scene of play isn't four

On 2026-12-20 the owner began the DOS review and stopped after 99 games: most offered one or two gameplay
pictures, as the scripts of cause 14 stopped at the first one that showed play. All 303 files and the 11 big
ones were played further by hand ([hand.md](hand.md)), for other levels, rooms and screens.

| Gameplay pictures to pick from | Files |
|---|---|
| four or more | 284 |
| one: Battle Chess, whose protection asks for the manual | 1 |
| none, but a title: The Dig, which hangs when a game starts | 1 |
| nothing to show at all | 28 |

- **Eight of the 284 show no real play**, only intro scenes, choices or a demo, and open with Still needs gameplay
  on: Alone in the Dark, Keen 6, Arena, Lands of Lore, Longbow, Slipstream 5000, The Settlers and TIE Fighter.
- **Five have no title**: Alone in the Dark 2, U.S. Navy Fighters, Syndicate Wars, The Orion Conspiracy and Longbow.
- **One scene can give four, but thin ones**: D/Generation, NetHack, Tank Wars and Chopper Commando differ by
  little more than where the player stands.
- **A picture that looked right in the player was missing from the capture for 31 games of 251**, nearly all as
  `unstable`. Frames beside it, or a sweep over the whole of play, filled every one.
- **Check the list of games against the one before it.** The big ones have no line in the scan's list, so this round
  left them out at first, and publishing it took ten games off the page until they were counted.
- **Cause 14's table is out of date for** Arena, King's Quest 6, Lands of Lore, TIE Fighter, The Settlers, Realms of
  Arkania 2, Wipeout, I Have No Mouth, Flight Simulator 5, Syndicate Wars, The Orion Conspiracy and Longbow. They have four.

## Where the first guesses were wrong

The task came with seven likely causes. Tested one by one:

| Guess | Verdict |
|---|---|
| The title is the first screen Start leaves, not the title | Half right. On pads as many wrong titles come from too late (the demo) as from too early. On the Spectrum and C64 it is the other way round: the **last** screen was kept |
| A wrong title takes the gameplay with it | Right, and bigger than said: it also stops any try at all |
| `unstable` on the Spectrum is the flash phase | Right, but too narrow: the tape's place is lost as well |
| `unstable` and `boot` on the C64 are programs that never started | Out of date for `unstable`: the current core has none. Right for `boot` |
| `story` turns down real play that waits for another button | Mostly wrong as something to fix. Pressing A and B turns story pages rather than finding play. Up and down found 12 more pad dumps, but 5 of them were menus |
| Walks type `10nya2` into prompts | Seen, but it spoils few pictures once the title is taken earlier. Not worked on |
| DOS: DOSBox's screen, setup programs, games left out | Right for DOSBox's screen (63ff9042). The logo is the bigger one, but no simple rule fixes it |

## What stays unfixable, or isn't worth doing

- **C64 dumps with no game to show: about a third** (31 of 92). Data disks, second
  sides, loose files that fall back to READY, tools and demos. Starting another file
  of the disk helps some (cause 12); no picking rule will.
- **Pad titles behind a language menu or a long story**: 10 of 36 wrong titles
  (Mission: Impossible, Looney Tunes, Mega Man Xtreme, Final Fantasy). The title
  never shows without pressing on, and pressing on can't tell a title from the menu
  after it. That is about 200 games. A script for the ones that matter is cheaper. On the
  Game Boys both the menu's screens and the title are kept since (causes 9 and 11); the
  NES still has this.
- **Pad titles caught a second early** (Skate or Die, Toy Story). Looking a little
  further ahead fixed 4 and broke 2. Not worth it.
- **Up and down on pads**: 7 right, 5 wrong. Only worth it with a way to tell a menu. The
  Game Boys have one since (cause 11), and the NES, the C64 (cause 12) and the Spectrum (cause 13).
- **DOS games that don't run**: 14 of 72 (installers, missing files, crack screens). Most do with a
  script of their own (cause 14); 20 of 303 can't, for want of files, a manual or Windows.
- **Menus kept as gameplay** are the main thing these changes get wrong, about one new
  picture in four. They are easy to see in review.

## What it costs

Processor time for the same test dumps, before and after, with the same load on the
machine:

| System | Change |
|---|---|
| GB, GBC, NES | 3 to 7% less |
| Spectrum | 15% more (menu reading, and more games that go on to play) |
| C64 | 18% more (the new pokes) |

The search of cause 12 comes on top. On the 345 right files a capture takes 25.5 s of CPU
instead of 7.3, as those without enough play are searched too. The listed ones took 35.6 s
each on the desktop and 58 s on hoarfrost, whose CPU is slower, instead of 8.5: 42 hours for
the 3,338. Capturing the whole C64 library with it costs about 3.5 times what it did.

The Spectrum's search (cause 13) took 20.7 s of CPU a file on the places, 12 to 15 on the desktop,
for files that took 3.4 before: 42 hours for the 7,283 that were played of the 14,462 listed, as
a game's next copy is played only while a picture is missing. The 300 right files take 10.7 s
instead of 2.3.

Capturing the Spectrum and the C64 again is the real cost. From the last run's pace the
C64's 10,620 older dumps alone were put at about 3 hours on hoarfrost (7cd9ce5e).

## MSX disks that only load with CTRL held (2026-12-29)

With CTRL down at boot the BIOS leaves the second drive off, which frees memory. Without it such a
disk stops at BASIC, at a syntax error or at "hold CTRL". A dump whose name says "Hold Control
During Boot" (or Left Shift) has the key held for the first 600 frames (`run.rs`, `boot_hold`),
pinned as `picturedisc_boot_hold` so its recipe replays. `search` tries the same as `ctrl-boot` on
`.dsk` dumps whose names don't say it.

## MSX1 disks that only start on an MSX2 (2026-12-29)

Many disks filed as MSX stop at "Disk BASIC version 1.0" on the MSX1 machine, with no `Ok` and no
program, and boot on an MSX2 (Aguia de Fogo, Bloody). `search` tries `bluemsx_msxtype=MSX2` as
`msx2-machine` on an MSX `.dsk`, and the recipe records that machine's BIOS.

## MSX menus that start on 0 (2026-12-29)

Many MSX games, the Spanish ones above all, open on "1 KEYBOARD, 2 JOYSTICK, 0 PLAY". The pad
rules had no way to type 0, so they filmed the menu. R now holds `k:0` and is one of the extra
start buttons. Nuclear Bowls, Ram and Rescate Atlantida went from menus to play, the last two to
four gameplay pictures.

## MSX menus that compare against capitals (2026-12-30)

Some menus and prompts ("PLEASE ENGAGE CAPS LOCK NOW", Y/N questions) read the letter as a
capital and ignore every key `keys` types, since a key typed with Caps Lock off arrives in
lower case. The `caps` way presses Caps Lock once, then the same keys and Y, J, K and G
(Hunter Killer started on N only after it).

Other programs ask several things in a row (a number, "keyboard or joystick (K/J, T/J)?",
then 0 to play). The `answers` way types them in that order: 1, Return, K, Space, T, Return,
2, 0, Space (Trashman reached play only with it).

## Intellivision: titles that wait for the keypad

Most Intellivision games hold their title or a menu until the keypad answers (how many players,
the course, then ENTER), and the pad rules never pressed a digit, so a game stopped there with
no gameplay. L is now wired to the keypad's 1 (ENTER is R2 already), and a second line from power
on presses through with both (`INTV_MASH`).

## MSX: menus that want a key, and CTRL at boot (2026-12-29)

Of 44 MSX and MSX2 dumps with no gameplay, looked at on screen, most stopped at
one of three things. A text menu or prompt wanting a number, Space, Return or
N, which no pad button types: the search now has a `keys` way (1, 0, Return,
Space, N in turn). A disk that only starts with CTRL down ("RESET COMPUTER AND
PUSH CTRL"): `ctrl-keys` presses the same keys with CTRL held through boot. An
MSX1 disk that needs both CTRL and an MSX2 machine: `msx2-ctrl` and
`msx2-keys`. The rest were user (save) disks with nothing on them, later disks
of a set ("Insert game disk"), and programs that stop in a BASIC error.
