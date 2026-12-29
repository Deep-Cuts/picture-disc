# The NES

Proved on the owner's own dumps (Waybill ad48b0ad, 2026-12-17): twelve NES
games from rime's library, captured on hoarfrost through Switchyard and
looked at take by take. This note keeps how an NES game runs, what the set
showed, and what is left to a person. Nothing was published: the takes
wait for the owner's review. The Game Boy's note ([gb.md](gb.md)) has the
rules both proofs changed.

## How an NES game runs

- **FCEUmm at its pin**, 256 by 240 with the overscan kept, as
  libretro-thumbnails' NES pictures, and its default palette.
- **The pad flow** (design section 5, [picking.md](picking.md)), as on the
  Game Boy, with 40 s of untouched boot. 75 s was tried on the whole set:
  it changed no title for the better (Super Mario Bros. and Time Diver only
  took another frame of the same screens) and cost 19 to 94% more CPU, up
  to 33 s a dump, so the NES keeps 40 s.
- **Its dumps carry an iNES header.** No-Intro names a NES dump by its
  sha1 without the header, TOSEC by the whole file, and the lookup took the
  first list by the whole file's sha1 before the headerless one: every NES
  dump of the set read as TOSEC. Now the first list by either wins in the
  lists' order, No-Intro first (9f56e26).
- **A title Start left is a page of text only when it is nearly all
  glyphs** (`takes.TITLE_TEXT_SHARE`, 0.8, 2026-12-17). An NES title draws
  its logo in 8 by 8 tiles, whose one-colour edges read as letters: Ninja
  Gaiden's, its name in big letters over four lines of credits, was 63%
  glyphs, turned down as text, and an intro scene was kept as the title.
  A real page of text is 98 to 99% (Hatris's copyright page, Final
  Fantasy's prologue). A title a walk found keeps the 50% share: 666's
  tutorial page is 68%.
- **Its menus are pressed through and play is searched for** (2026-12-19), as on
  the Game Boy ([gb.md](gb.md), "Looking for play behind the menus"): up to eight
  titles, the one it had before first, and a search when the takes show no play.
  See "All 955 again" below.
- **Unreadable files.** 231 of rime's 956 nes files can't be read by the
  place's user (uid 568's, homelab task 03eaf5e7); they are reported and
  tried again next time, as on the Game Boy.

## What the set showed

Captured at 40 s, two jobs on hoarfrost, the rules of 2026-12-17.

| game | title | gameplay |
|---|---|---|
| Super Mario Bros. | the title | play, and the title scrolling off |
| Duck Hunt | the title | play |
| Castlevania III | the title | the title again, scrolled, kept as play |
| The Legend of Zelda | the title | the title fading and the treasure list, kept as play |
| Ninja Gaiden | the title (was an intro scene) | play, and two intro scenes |
| Tetris | the title | the attract demo |
| Final Fantasy | the prologue's first page | play on the map |
| Gradius II | the intro's ship picture | play, and the logo kept as play |
| Cheetahmen II | the title | play |
| Mike Tyson's Punch-Out!! | the attract's "Mike is waiting" screen | play |
| Time Diver - Eon Man | a story page | play |
| Galaxian | the title | play |

Titles: 8 of 12 kept the real one (7 before Ninja Gaiden's fix). Gameplay:
7 kept only play, 3 kept play beside a wrong take, 2 kept only wrong
takes, none kept nothing. 11 of the 12 are in No-Intro; GALAXIAN.NES, a
hack or a bad dump, is in no list.

## All 955 again

On 2026-12-19 the owner's 955 games were captured again with the Game Boy's two
rules, and a first pick of each was checked on sheets:

| | before | after |
|---|---|---|
| Games with any gameplay take | 790 | 928 |
| of those, with real play among the picks | not looked at | 895 |
| Games with a right title among the takes | not looked at | 935 |

- 138 of the 165 games with no gameplay have some now, and 136 of the 165 show
  real play, some of it from takes the rules had turned down.
- The first title is the same take in 848. In the rest it is mostly another
  moment of the same screen. It is still often the wrong one (Guerrilla War's
  river, Skate or Die's copyright page), with the right one behind it: of the
  misses below, Golgo 13, Bionic Commando and Gradius II have theirs now.
- It took 13.8 s of CPU a game at the mean and 58.8 s at most: 19 minutes for
  the 835 that weren't in the trial, on twelve jobs of the owner's desktop.
- **20 have no title.** Final Fantasy's title names only its makers. Vice: Project
  Doom, Ghoul School, The Mafat Conspiracy, Simpsons: Bartman, Garry Kitchen's
  Battletank and Hunt for Red October show theirs at a moment nothing kept. The
  two 4-in-1 cartridges have only a menu, and two dumps show nothing at all.
- **What has no real play** stops where the Game Boy's leftovers do: names to
  enter (Wheel of Fortune, Jeopardy!, Legend of Zelda, the Ultima games), a
  party to build (Wizardry), or a choice the search goes round in (Cobra
  Triangle, Silent Service, Harlem Globetrotters).

## After the owner's review: 94 played by hand

On 2026-12-20 the owner had marked all 955. 94 of them still lacked a title, real
play or four gameplay pictures, so they were played with the player of
[hand.md](hand.md), each script `beside` the rules. 92 now have four gameplay pictures
or more, and all but one a title: the FinalFantasy3 dump starts in its story and has none.

- **Not one take the owner had marked was lost**, since the rules' lines run as before.
- **Nine wanted a light gun or a Power Pad**, which a script now plugs in
  (`plug`): Barker Bill's Trick Shooting, Crime Busters, Dance Aerobics,
  Freedom Force, the 2 in 1 light gun game, Master Shooter, Shooting Range,
  Short Order + Eggsplode! and the 3-in-1 Supergun.
- **Two stay as they were.** Adventures of Lex and Grim stops a second into its
  only room, and Hot Seat Harry is one still screen.
- **What gets a game going.** Name entry: type a letter, then left wraps round to
  END. In the Zelda and StarTropics games Select steps down to END, and in
  Championship Rally Start on the list of names leaves it. Nintendo World
  Championships begins with pad 2's Start. Some menus want a button held 20
  frames, not 6 (Barker Bill's mode select).
- **Look at the capture, not only at the player.** Two scripts of 92 named the wrong
  screen (a title fading out, a name entry) and only the contact sheet showed it.

## Known misses

As of the first twelve games; the section above says which are mended.

- **A title that moves is kept as play.** On the boot line after the title,
  attract and story screens count as play when they move, as long as they
  differ from the title by 30% or more (`takes.APART`). Castlevania III's
  title scrolls up a few pixels while its letters cycle colours, so the
  same screen a second later is 77% apart; Zelda's title darkens before its
  story. A shift-tolerant compare didn't help Castlevania III (65% at its
  best row shift): the colour cycling alone is most of it.
  Fixed for Waybill aa2d9b1f (2026-12-24): on the untouched `boot` line,
  `title_apart` compares one-to-one `recoloured` (dense IDs for extra
  colours) and guarded many-to-one `faded` (retaining at least
  `min(3, distinct)` colours), and `boot` checks exact-colour
  `shifted_logo_share` against earlier kept `boot` titles; lines with input
  keep exact `apart`. On the 50-game
  NES/GB/GBC `titleset` run on rime (50/50 captured, 0 failures, 12 games
  changed): Zelda's darkened title (`3639999e`) is now rejected as `title`,
  Bayou Billy (`d1848b92`) and Athena (`888a4e1b`) reject title-like attract
  frames in favour of gameplay (`b4e8faa6`, `21587022`), Tiny Toon replaces
  a menu (`ba2e2eac`) with gameplay (`0082b817`), and Crystal Quest and
  Amagon gain takes. Remaining misses: Castlevania III (`92040099`, sub-SIG
  9 px vertical scroll while cycling colours) and Pokemon Puzzle Challenge
  (`95a19950`, ~28 px scroll as Pikachu leaves) are unchanged.
- **Intro pictures as titles.** Gradius II's still fallback is the Vic
  Viper picture its intro holds; its real title shows only after Start, on
  the played line, where it is a candidate for play (and turned down as story
  and text). Final Fantasy's and Time Diver's probes land on a story page,
  since Start there skips to the title, which the boot doesn't reach in
  40 s.
- **Punch-Out!!'s title** is behind the "Mike is waiting" screen of its
  attract, which Start leaves; the real title is turned down on the played
  line as a title and a page of text.

## Cost

Measured on hoarfrost (Ryzen 7 5800XT), two jobs, 40 s boots: 16.9 s of
CPU a dump at the median, 19.9 s at the 90th percentile, 22.8 s at most,
and 116 MB of memory at the peak: three times a Game Boy dump, as FCEUmm
renders four times the pixels. rime's nes folder (956 files, 725 readable)
comes to about 3.5 hours of CPU, about 20 minutes on twelve jobs.
`scripts/library-run gb gbc nes` runs it ([batches.md](batches.md)).

## Famicom Disk System: side B

Many disks stop at "SET SIDE B" after the title. fceumm ejects and inserts the disk on R and
changes the side on L, so the FDS rules have a `mash` line (`FDS_MASH`) that does eject, flip,
insert between presses of Start and A, and plays on from there. On three games that had a title
and no gameplay (Yuu Maze, Panic Space, Bio Miracle Bokutte Upa) it gave all four gameplay
pictures (2026-12-29).
