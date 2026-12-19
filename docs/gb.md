# The Game Boy and Game Boy Color

Proved on the owner's own dumps (Waybill ad48b0ad, 2026-12-17): ten Game
Boy and eleven Game Boy Color games from rime's library, captured on
hoarfrost through Switchyard and looked at take by take. This note keeps
how a Game Boy game runs, what the set showed, and what is left to a
person. Nothing was published: the takes wait for the owner's review.

## How a Game Boy game runs

- **Gambatte at its pin**, the same core for both: a `.gb` boots as a Game
  Boy (greys, `System.greys`), a `.gbc` as a Game Boy Color. A Game Boy
  cart with colours is a `.gb` in No-Intro's Game Boy list, so each system
  looks in both lists (`System.lists`): rime's gbc folder holds Pokemon
  Yellow, a Game Boy cart, as a `.gbc`.
- **The pad flow** (design section 5, [picking.md](picking.md)): an
  untouched boot with a state every second, the Start probe, a played line
  of 45 s from the title's state, and the screen Start lands on.
- **75 s of untouched boot, not 40.** An intro Start skips often runs past
  40 s before the title shows by itself: Pokemon Crystal's title shows at
  55 s, Link's Awakening's at 55 s (then loops back to the storm). Within
  40 s the probe's only state was mid-intro, and the intro screen was kept
  as the title. 75 s costs about 1.5 s more CPU a game.
- **A skipped intro lands on a screen the boot reaches later**
  (`probe.REACHED`, 0.15). The probe takes a state only when Start lands
  on a screen the untouched boot never shows. Link's Awakening's title
  sparkles and its waves roll, so the title Start skipped the storm to was
  0.098 from the one the boot showed a minute in (0.128 in its DX), above
  the 0.08 that tells two screens apart, and the storm was kept. Every
  screen Start really left a title for was 0.37 or more from all the boot
  showed later (Kirby 0.377, Metroid II 0.52, Fastest Lap 0.62).
- **But a screen Start goes back to is the title** (`probe::went_back`,
  2026-12-18). Start on Bomberman's title leads to stage 1, and so does its
  demo, so the rule above passed the title over and kept the demo. Start in
  the demo goes back to the title: when Start lands on a screen the game showed
  before, that screen is the title. It fixed 12 titles of 231 dumps and lost
  Rodland's and Ghosts'n Goblins', whose Start leads to a story page the boot
  showed before the title: known misses.
- **The screen Start leads to is a spare title** (`pick.found_titles`,
  2026-12-17): it, and the still fallback beside a probe's pick, is looked
  at only while no picture title has passed. Beside a title the probe found
  it was a menu (Tetris's GAME TYPE, Picross's GAME SELECT, Super Mario
  Bros. Deluxe's), a stage card (Kirby), the first screen of play (Metroid
  II, Duck Hunt) or a story picture (Shantae's file select) in 13 of 18
  games of the three systems. Two good ones were lost with them: Metal
  Gear Solid's and R-Type DX's real titles, behind an intro screen and a
  menu the probe took.
- **A Game Boy Color game keeps up to eight titles** (2026-12-19): its menus
  are pressed through, and every screen held for a second is one to look at
  ([missing-pictures.md](missing-pictures.md), cause 9). Metal Gear Solid's
  and R-Type DX's titles come back with it.
- **Unreadable files.** 70 of rime's 604 gb files and 100 of 555 gbc files
  (and 231 of 956 nes) belong to uid 568, which the place's user can't
  read; 126 of the 401 are "(Japan)" dumps. `scan` and `batch` report each
  as `can't read: Permission denied` and go on, and try it again next time
  (61fe6d2). Fixing the permissions is homelab task 03eaf5e7.

## What the set showed

Captured at 75 s, two jobs on hoarfrost, the rules of 2026-12-17. A real
title and real play is the bar the owner reviews by.

| game | title | gameplay |
|---|---|---|
| Super Mario Land | the title | play |
| Link's Awakening | the title (was the storm) | none: the played line sits in name entry |
| Tetris | the title | the attract demo |
| Metroid II | the title | play |
| Final Fantasy Adventure | the title (still) | a fight, and the name entry kept as play |
| Kirby's Dream Land | the title | play |
| Mario's Picross | the title | none: the tutorial's hint box answers no poke |
| Hatris | an attract demo's pause (the still fallback) | the attract demo, and the real title kept as play |
| Fastest Lap | the title | the TEAM SELECT menu kept as play |
| Castlevania - The Adventure | the title | play |
| Super Mario Bros. Deluxe | the title, half drawn | play |
| Link's Awakening DX | the title (was the storm) | none: name entry |
| Metal Gear Solid | the plane intro | codec talk and intro cutscenes; real play turned down |
| Shantae | the title | play |
| Dragon Warrior III | an intro scene (its intro outlasts 75 s) | the forest, play (one with a text box) |
| Tetris DX | the title | the attract demo, and name entry kept |
| Wario Land 3 | the title | the intro's pad lesson; real play after New Game turned down as story |
| Pokemon Puzzle Challenge | the title | play, and the title scrolling off and an intro scene kept |
| Pokemon Yellow | the title | none: Oak's speech and name entry |
| R-Type DX | its GAME SELECTION page | play, and that page kept as play |
| Pokemon Crystal | the title (was the GAME FREAK logo) | none: Oak's speech |

Titles: 9 of 10 Game Boy games and 8 of 11 Color games kept their real
title; at 40 s with the old rules it was 8 and 6. Gameplay: 5 Game Boy and
4 Color games kept only play, 2 and 2 kept play beside a wrong take, 1 and
2 kept only wrong takes, and 2 and 3 kept none. Every set dump is in
No-Intro: 10 of 10 and 11 of 11.

The 75 s boot cost one title: Hatris's still fallback, at 40 s its title,
is a pause in its attract demo at 75 s, since the probe's pick (its
copyright page, a page of text) is turned down. The fallback takes the
stillest screen, and the attract demo holds still longer.

## Known misses

- **Name entry and menus answer a poke.** A name entry's cursor and a
  menu's highlight move with the pad, so a poke reads them as play: Final
  Fantasy Adventure's, Tetris DX's and Fastest Lap's. Their motion is
  play's motion; nothing measured tells them apart. A per-dump script that
  presses through them (`work/scripts/<system>/<sha1>.json`) is the way.
- **Games that start with talk** (Pokemon, Wario Land 3, Link's
  Awakening) give no gameplay in 45 s of the reactive policy: the policy
  presses A and Start, but a name entry wants END chosen. A script, again.
- **Intros longer than 75 s** (Dragon Warrior III, Metal Gear Solid) keep
  an intro screen as the title. Longer boots cost little on a Game Boy (a
  125 s boot is 3 to 4 s of CPU), but Metal Gear Solid's ran past 120 s.

## Cost

Measured on hoarfrost (Ryzen 7 5800XT), two jobs, 75 s boots:

| | CPU a dump, median | 90th percentile | most | peak memory |
|---|---|---|---|---|
| Game Boy | 5.4 s | 7.5 s | 7.5 s | 53 MB |
| Game Boy Color | 5.8 s | 6.9 s | 7.2 s | 69 MB |

At 40 s it was 3.5 to 5.6 s. rime's whole gb and gbc folders (1,159 files,
989 readable) come to about 1.5 hours of CPU, under 10 minutes on twelve
jobs. `scripts/library-run gb gbc nes` runs them ([batches.md](batches.md)).
