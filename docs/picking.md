# Picking takes: what was built and measured

The plan for picking and judging takes is [design.md](design.md) sections 6
and 7. This note keeps what each phase built against that plan and what it
picked on the test ROMs. Section numbers below are design.md's.

## Phase 3 on the test ROMs

Measured 2026-12-15 with gambatte and fceumm at their pins, on this desktop
at idle priority. Each take was looked at.

| ROM | Title | Gameplay | CPU, peak memory |
|---|---|---|---|
| Libbet | Frame 408: its title page with the story, by the probe | Frame 588: the puzzle floor, by the still fallback (nothing moves on its own) | 1.4 s, 74 MB |
| µCity | Frame 60: the logo over the city, "PRESS ANY KEY", by the probe | None. The city scrolling behind the logo fails the logo rule, and the menus after Start need choices blind presses don't make | 1.4 s, 82 MB |
| Thwaite | Frame 12: the "Press Start Button" page, by the probe (phase 4 keeps the logo menu Start leads to instead) | Frame 318: missiles over the town. The tutorial panel scored above it (0.95 against 0.80) and two pokes turned it down | 3.7 s, 107 MB |
| Nova | Frame 18: the squirrel title, by the probe | Frame 2364: running through the first level | 5.1 s, 156 MB |

What it gets wrong or doesn't know:

- **µCity has no gameplay.** Right by the rules, but a miss for the
  catalogue; a per-game script is the way in.
- **Thwaite's gameplay frame carries the game's own instruction line**
  ("Shoot down incoming missiles"), part of play, but a later frame would
  look cleaner. Phase 4's variety rule offers others.
- **Thwaite's title is its copyright page,** the screen that says "Press
  Start Button". The "thwaite" logo menu after it would make a better
  picture; the probe takes the first screen Start leaves. Phase 4 keeps the
  menu: it looks at the screen Start leads to as a title too, and turns
  down a title that is a page of text when another one passes.
- **A story page in an attract demo** is not poked (no input made it), so
  the logo rule and the scores are all that stand between it and a pick.
- **The walk rules ran on a made-up game only** (`crates/disc/tests/fakegame`: a
  crack intro, an animated title, a level). No C64 game is in
  `tests/roms/`; a made-up one behind a made-up crack intro is built by
  `crates/disc/src/dev/c64prog.rs` and walked under VICE ([c64.md](c64.md)). A one-line BASIC loop on vice_x64sc took 11.5 s of CPU for
  a 60 s walk and its 21 pokes, peak 219 MB; a VICE state is 190 KB.
- **Libbet's floor is small** on a big grey screen (coverage 21%), the best
  the still fallback has.

`tests/fixtures/` holds each test ROM's run (every sample's measures and
signature, and every answer the core gave), recorded by
`picture-disc dev record-fixtures`; `crates/disc/tests/pick.rs` decides the picks again from
them with no core, and `capture.rs` beside it checks the take ids when the
pinned cores are there.

## Built in phase 4 (df52098b)

What the code does, and where it differs from the plan in design.md section 7:

- **Where titles come from.** The probe's pick (or the presses' on a walk or
  a script), the screen Start leads to from the title's state, and on an
  untouched boot the still-run fallback's pick. The screen Start leads to is
  taken 2.5 s after the press and counts only when it doesn't answer a poke
  (else it is play). A line with presses gets no still fallback beside its
  pick: before play it holds menus and tutorials (Thwaite as a script picked
  its tutorial panel). A title that is a **page of text** is turned down as
  `text` when another title passes, and kept, one only, when none does:
  Libbet's only title is a page of text.
- **Variety by what shows, not by the whole grid.** Thwaite's missiles over
  a black sky change 2 to 6% of the grid in 40 s of play, so 20% of the
  grid kept one gameplay take of it. The rule counts only the cells where
  either screen shows something (not the colour most common across the
  two): there 20 to 30% (measured). It keeps 20% of that, and 3 s on the
  same line. The second title is held to the same.
- **`story` is a failed poke.** A frame on a line with input that doesn't
  answer the pad is turned down as `story` (Thwaite's tutorial panel).
  Story pages in an attract demo are still not poked.
- **`text` on every system, without a font.** Over 8 by 8 cells lined up
  with the gaps between letters, a glyph cell holds the screen's main
  colour and one other covering 4 to 40 of its 64 pixels. A page of text
  has 12 or more glyph cells, and they are half or more of the cells with
  anything on them, not counting 16 pixels at each edge (Nova's main menu
  sits in a patterned frame). On the four test ROMs gameplay measured 6 to
  35% glyphs and the pages of text 63 to 100% (2026-12-15). The Spectrum
  counts its ROM font's characters and a game's own letters that repeat
  instead ([zx.md](zx.md)).
- **Known screens match with a tolerance, not a hash.** A blinking cursor
  moves its cell's mean colour across a step more often than not, so a hash
  of the 16 by 12 grid changes with it. The signature is kept whole (576
  octal digits) and matches a known screen when no more than 4 of its 192
  cells differ (a made-up READY screen's cursor changed 2). No test ROM
  shows a known bad screen, so the list starts empty and the owner's `boot`
  marks fill it (phase 6). Capture reads `<work folder>/screens/<system>.tsv`.
- **Rejects are reported, a few of each.** Walking down the candidates, a
  take the rules turn down is rendered, written and listed with all its
  reasons: at most 2 for each kind and reason, none close to another, none
  the same picture as a take already listed. The contact sheet can then
  show what the rules threw away.
- **Every take carries its facts** (measures, fade, distance from the
  title, logo share, motion, whether it repeats, glyph cells, coarse
  signature, poke answer), and `takes.judge` is the only place a rule
  lives, so `verdicts replay` (in `make check`) judges the saved
  facts again. `duplicate` depends on the takes around it and isn't
  replayed.
- **A screen of one colour inside its border is no title** (2026-12-28): a sixteenth in
  from each edge is ignored. 64DD's Dezaemon DD ranked two such screens above its title, and
  17 of 31,005 reports had one as their first title, all of them junk.

What it kept on the test ROMs (2026-12-15, pinned cores, looked at by eye;
`crates/disc/tests/pick.rs` holds every take and reject with its id):

| ROM | Titles | Gameplay | Turned down |
|---|---|---|---|
| Libbet | The title page of text (its only title) | The puzzle floor | Its fade-in |
| µCity | The logo over the city | None | The menu Start leads to (text), the city behind the logo (title), save-slot pages (blank) |
| Thwaite | The logo menu Start leads to | Missiles over the town at frames 318 and 2376 | The copyright page (text), the tutorial (story), two near twins |
| Nova | The squirrel title | Three stretches of the first level | The main menu (text), story pages, two near twins, a scroll fade |

Misses: Thwaite has two gameplay takes, not four: the rest of the night
sky is within 20% of one or the other. Nova has three, for the same reason.
Libbet's floor looks the same throughout, so one. µCity still has no
gameplay. Thwaite as a script has no probe, so it keeps the copyright page.
The `unstable` rule turned nothing down on the test ROMs, nor `boot` until
3D Dungeon's BASIC listing (zx.md); the tests cover them with a made-up
known screen and a made-up render. CPU went
up by 0 to 2 s a game for the extra pokes and renders (Nova 6.6 s, Thwaite
4.8 s).

## Changed 2026-12-31

Roam and the extra takes of `dev more` turn down a ZX, C64, MSX or Apple II frame the game is still
drawing (`Session::drawing`): with nothing held, the next 3 s change 3% or more of its pixels and no
more than a tenth of those twice. BASIC games draw a screen over several seconds, and the sample
rules passed them half drawn. A later frame of the same attempt has the screen whole. Measured on 32
ZX and 16 C64 games with the same seed: four games gave play in place of half-drawn screens; very
slow fills (under 3% in 3 s) still pass.

The same attempts turn down a Spectrum screen with BASIC's error report under the game's picture
(`zx::crashed`): roam's keys often stop a BASIC game on one.

## Changed 2026-12-29

On the Amiga only, `text` also turns down AmigaDOS prompts and trainer menus that answer the pad
([amiga.md](amiga.md)).

## Changed 2026-12-25

One rule changed, on the Nintendo 64 only ([n64.md](n64.md)): its picture is
dithered afresh every frame, so its samples and the pad's answer are compared
past that noise (`System.dithered`). Every other system is measured pixel for
pixel, as before.

## Changed 2026-12-18

From the pictures of the whole library
([missing-pictures.md](missing-pictures.md) has the causes and what each change
gained and lost):

- **Tiles aren't words.** A frame that answered the pad is turned down as `text`
  only when four of its rows hold three or more different shapes running: a
  maze or a wall is made of cells that could be letters, but they repeat.
- **The pads' title is the screen Start goes back to**, not the demo it left.

## Changed 2026-12-16

Three rules changed on every system, for the Spectrum's misses
([zx.md](zx.md)); the other test ROMs kept their picks and takes:

- **A blink holds still** (`takes.steady`). The still fallback asked every
  sample within a second of a frame to change no more than 3% of the grid.
  Now up to a quarter of them may change more, each by 10% at most: 3D
  Dungeon's view waits for a key and swaps its health bars with a picture
  of blood every 1.5 s, 5% of the screen, and had no gameplay. A cut or
  steady motion still isn't still. µCity's save pages and Smiley's and
  Senet's play lost `still` from their reasons; they are turned down for
  the others.
- **Pokes skip a screen that didn't answer** (`probe.first_play`). A sample
  showing the very screen a poke after an earlier press found not
  answering isn't poked: the press didn't take. 666's story pages ignore
  the walk's keys and spent all 24 pokes before its play. The same screen
  after the same press is still poked again: GLAZX's map menu answers 3 s
  after the key that showed it, not 1 s.
- **The title's logo ends at the press that left it** (`takes.logo`'s
  `end`): on a line with presses its fixed part is taken from the title's
  own screen only. 666's tutorial page gave way to its ride with no cut,
  so the cells the two share were all "logo", and the ride still showed
  the title.
- **Moving play goes on moving** (`takes.GOES_ON`, later on 2026-12-16).
  A frame of moving play is also `still` when under a quarter of the
  samples in the second after it move (the fact `goes_on`): the game
  stopped there. Block Drop's "game paused" box went up as the DOS walk's
  Space paused it, and the frame it was drawn on had moved for half of its
  two seconds, enough to pass. The still fallback (a puzzle, a board) keeps
  its own rule. Every other test ROM kept its picks and takes.
- **A poke that only puts a screen out of step doesn't answer**
  (`Session._only_timing`, 2026-12-16). When a pair's two screens are both
  frames the line shows by itself with nothing held, from the poke's state
  to a second after it, the keys changed when the screen drew, not what it
  shows: a compiled BASIC loop slows while a key is down (ParaZXland,
  [zx.md](zx.md)). It runs only when a pair has answered, about 2 to 3 s
  of frames. Every test ROM's fixture recorded the same pokes, and every
  test ROM kept its picks and takes.
- **A sparse screen isn't blank** (`takes.SPARSE`, later on 2026-12-16).
  A gameplay take is `blank` only when 95% of it is one colour and it shows
  under 5 colours: DOS Defender's ship and stars on grey are 99.7% one
  colour but 5 to 13 colours, the DOS prompt or a black screen 1 or 2. A
  title stays blank at 97% one colour however many it shows, or Mirror
  Magic's loading page of a few words would be its title.
- **A take is set against the title where either shows something**
  (`takes.apart` for the fact `apart`, as the variety rule does). NGE
  Nibbles' play is mostly black, as is its title, and the black they share
  made them 2% apart. Nova's and Snake's snapshot's rejects lost a `title`
  reason (they stay turned down as still, text or blank); every test ROM
  kept its takes.
- **Up and down on DOS answer only when what they changed goes on**
  (`Session._goes_on`, `System.goes_on`), and a Spectrum poke whose changed
  cells are mostly letters isn't play (`zx.changed_words`): [dos.md](dos.md)
  and [zx.md](zx.md). Says Who's board is now its play (it was its second
  title); every other test ROM kept its takes, and Mistral Report's
  one-pick title is now the last screen a press left (a dossier, as its
  second title is) where it was the last press, late in the walk.
