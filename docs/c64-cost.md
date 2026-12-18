# What a C64 capture's frames go on (2026-12-17)

Task 2d1270ea counted the frames a capture emulates by what they are for (the
report's `cpu.frames`), looked for frames that can't change a take, and cut
the cycles a frame costs. The sets: the 59 walk games
(`tests/proof/c64.txt`, 60 captures) and a random 160 dumps of the library.

| Frames | 59 games | 160 library dumps |
|---|---|---|
| The walk's line | 44.9% | 39.2% |
| Run again from power-on (`again`) | 28.9% | 19.5% |
| Finding play (pokes, up to 24) | 8.3% | 5.1% |
| Gameplay's pokes (up to 24) | 5.9% | 4.2% |
| Presses' effects, looks, renders | 2.1% | 1.6% |
| The walk not kept, when walked again (all of the above) | 9.8% | 30.5% |
| All | 897,354 | 2,750,083 |

63% of the line's frames come before the last take that is kept. The rest
can't be dropped by a rule that knows it is the last.

**Walks that end early** (`Walk.ends`, the C64 only). A walk now stops where
nothing later could add a take. The limits come from the library's reports
(8,670 first walks and 914 kept second ones, every 6th frame's measures):

- *BASIC's prompt idle for 10 s, before any program was seen.* 1,453 first
  walks (17%) never left the machine's screen and cost a full 6,015 frames,
  then 12,030 on a true 1541. A sample's screens say why: the disk's first
  file isn't there (`?FILE NOT FOUND`) or what loaded isn't started by `RUN`.
  Both walks end there; the count waits for the keys a dump is started with.
  Starting such disks some other way is task c58a4b28.
- *Any other screen of the machine's unchanged for 30 s* (a hung `LOADING`),
  first walks only.
- *Frozen (as a stuck walk is) for 20 s more:* 700 first walks, and none kept
  a take from later.
- *Still for 25 s after the last of the 24 presses:* 1,651 first walks, and
  none kept a take from later.
- On a true 1541 only the idle prompt ends a walk: of 191 kept second walks
  frozen that long, 22 still got a take.

**A program in BASIC's own colours is walked.** The walker used to wait for
the screen's colours to change, so Lords of Time, Alien Panic and other text
games were never pressed. A screen with none of the machine's words for 3 s
now counts as running.

**The second walk** (a true 1541) was cut short in the library: 1,536 of its
3,000 died, most likely at the fixed 120 s of CPU (the reports say only that
they failed; those that finished took 113 s at the median on hoarfrost). The
limit now grows with the walk's length (`run::limits`: 240 s for a second
walk), and a hopeless one ends at the prompt.
On 150 of the 1,536, picked at random, every second walk now finishes: 12
gain a title and 3 gameplay they had neither of, which makes about 120 titles
(60 to 210) and 30 games (5 to 90) for the library. About 8 of the 12 are a
game's or program's own screen, the rest a loader's message or an error. The
median second walk there costs 1.8 s, the dearest 30 s.

**What it comes to,** with the VICE patches of [vice-patches.md](vice-patches.md) ("What
was built on top of 0001"), CPU over each set on the desktop, 12 at once (so each
second is dearer than when a capture runs by itself). Before is `0001` alone:

| Set | Before | After | Saved | Frames |
|---|---|---|---|---|
| 59 games | 1,231 s, median 18.3 | 706 s, median 10.4 | 43% | 897,354 to 860,224 |
| 160 library dumps | 3,865 s, median 20.2 | 1,826 s, median 10.2 | 53% | 2,750,083 to 2,231,305 |

Four at once, as [rust.md](rust.md), "What the silent SID measured", timed them, the 59 games take
5.8 s of CPU at the median against 9.9 s there, and 6 min 41 s in all against
11 min 4 s: 0.47 ms a frame, 96% of it in VICE. rust.md's 7 s target (section 6) is
met.

**The takes:** no set lost one. Of the 59 games 58 keep theirs; Carwars, which
had a moment of play as its title, has its title and gameplay, and Lemonade's
menu is the same menu without a typed 1. Of the 160, two gain a title and one
(Gun Dogs) a title and gameplay, one shows a message in place of BASIC's
prompt, and one that crashed VICE is walked. The 14 sampled dumps the second
walk rescued in the library are rescued with the same takes.

**The other systems.** The frame counts are in every system's report and the
longer limit applies to all. Ending early is left off for the Spectrum and
DOS (`Walk.ends`): its limits came from 9,584 C64 reports, and they have no
library run yet to take theirs from.

**What didn't pay, or cost takes:**

- *Stopping after K presses in a row that did nothing:* 12 in a row loses 221
  dumps' gameplay for 24% of the line, 9 loses 444 for 34%.
- *Ending a blank screen (30 s) early:* 11 dumps of 297 lose every take for
  1.2%. Fast loaders blank the screen longer than that.
- *Ending on the machine's words after a program ran:* 112 dumps of 233 have a
  later take; the words stay in memory under a picture.
- *Ending once the 24 presses are made* (and the screen still moves): 72
  dumps lose gameplay for 4.8%.
- *Stopping when gameplay is in hand:* about 2.5% at best (estimated from where the
  last kept take lies); not tried, since the best frame can come later.
- *Judging pokes against the line's own frame* instead of a second run from
  the state: not tried. Fewer frames, but keys' timing moves the screen too (`only_timing`
  exists for that).
- *States closer together:* renders and looks are 1% of the frames. Saving a
  VICE state also runs the CPU on by an instruction, so it changes frames
  until d646ccf3's states.
- *Starting every walk from a booted machine's state:* 1.5 to 2% at best (boot's
  share of the frames); not tried, for a state per model and option set.
- *The second run from power-on only for the walk that is kept:* 12% of the
  library sample. Task d646ccf3 removed the second run altogether the same
  day ([rust.md](rust.md), "What the whole states measured").
