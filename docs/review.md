# Reviewing takes

The rules pick takes and turn bad ones down, but no rule catches every crack
intro or wrong screen, so every take is looked at before it goes out
([design.md](design.md) section 8). You review on a contact sheet: a page
you open in a browser straight from the work folder. Nothing runs a server.

## Write a sheet

```
./picture-disc sheet --system nes             # every captured NES dump
./picture-disc sheet --system nes --sample 200 --seed 1   # 200 at random, the same 200 for seed 1
./picture-disc sheet                          # every system on one sheet
./picture-disc sheet --system c64 --by-game   # a card a game, its best copy's
```

It prints the sheet's `file://` address. The sheet is
`sheet-<system>.html` in the work folder (`sheet-all.html` without
`--system`, `-sample` added for a sample), or `--out FILE`. It names the
frames by their path from the sheet, so keep it beside the `frames` folder
or write it with `--out` where you want it.

## The quick view

The sheet opens in the quick view: one game at a time, by file name, its
kept takes as large as the window allows and the takes the rules turned
down small below them. Only that game's frames load, with the next four
games' fetched behind it, so a sheet of a whole system (13,000 games) opens
at once and the next game is there when you press a key.

| Key | Button | Means | Verdict lines |
|---|---|---|---|
| G | Good | every kept take with no mark is good; next game | `ok` |
| B | Bad | every kept take is bad, then a reason by its underlined letter, or Enter for none; next game | `bad` and the reason |
| right, down | | next game, marking nothing | |
| left, up | | the game before | |
| U or Ctrl+Z | | undo the last mark, and go back to its game | |
| C | Clear | clear every mark on the game, to mark it again | |

A game is one key: G for most, B B for a blank one. A game with nothing kept
has nothing to mark; G or B moves on.

For a game that needs more, choose one take: Tab (Shift+Tab back) or a
click. Then G, K, X, C and N mark that take as on the whole sheet (below),
and Esc goes back to the whole game. G then marks the rest good, since it
never changes a mark already there: Tab, X T (the title take is bad as
`title`), Esc, G. To turn a game you marked good into bad, B; the other way,
C then G (or U straight after). Marking takes one by one works too: the page
goes on to the next game once every kept take has a mark, and G on a take
that is already good marks the rest of the game good and goes on. Takes a contributor sent are never marked by
G or B; mark each one.

With **To review only** on, the next game is the next one not yet reviewed
(stepping back still goes one game back). The page remembers which game
you were at; a new sheet starts at the first game left to review. `-` and `=`
change the size, S saves. Q (or the **Whole sheet** button) switches to the
whole sheet at the same game, and back.

## The whole sheet

One band a game, by file name. Titles on the left, gameplay on the right.
The takes it kept are large, in rank order (Game Boy at 2x, NES at 1x).
Under them, at half size and dimmed, the takes the rules turned down, each
tagged with its first reason and how many more; hover a take for all its
facts. A kind with nothing kept shows an empty frame that says so.

Takes a contributor sent, which `picture-disc verify` made again from your
own copy (design section 13), sit in a group of their own under the kept
ones, full size, each tagged with the contributor's login. They need a mark
like the kept takes, and go out only when marked good or keep; keep is how a
better pick someone sent becomes the first.

The dot by a game's name is hollow before you touch it, amber while some
kept takes have no mark, green when every kept take (or its kind) has one.
The bar at the top counts games reviewed; "To review only" hides the
finished ones. The bands are drawn as you scroll, a stretch at a time, so a
long sheet opens at once here too.

## Marking on the whole sheet

Click a take, or move to it with the arrows (left and right between takes,
up and down between games). Then:

| Key | Button | Means | Verdict line |
|---|---|---|---|
| G | good | this take is fine | `ok` |
| K | keep | this is the one to show for its kind (one a kind) | `best` |
| X | bad | wrong, then a reason by its underlined letter, or Enter for none | `bad` and the reason |
| N | none fit | no take of this kind will do (reason optional) | `none`, take `*` |
| C | | clear the take's mark | |
| A | All kept are good | mark every unmarked kept take good, go to the next game | `ok` |
| B | | mark every kept take of the game bad (reason optional), go to the next game | `bad` |
| U | | undo the last mark | |

On a take the rules turned down, X then Enter agrees with the rule's own
reason. Marking good or keep on a turned-down take says the rules were
wrong, and the take is published after the kept ones. `-` and `=` change
the size of the frames; S saves.

The page remembers your marks in the browser until you save, so closing
the tab loses nothing; the Save button counts marks not yet saved (an undo
counts as a change too). Both views keep the same marks and save the same
file. If the browser's storage fills, the page says so: save then, and the
marks in the open tab are kept.

## Save and import

**Save verdicts** (or S) downloads `verdicts-<system>-<day>.tsv`, a verdict
list in the format of design.md section 8 with one more comment line
naming the games the sheet showed. Import it:

```
./picture-disc verdicts import ~/Downloads/verdicts-nes-2026-12-15.tsv
```

The import checks the file, replaces the work folder's marks on those games
with the file's (so a mark you cleared is cleared), writes `verdicts.tsv`,
and says what changed and how many of your bad takes the rules catch. `make
check` prints the same count every run, so a rule change is judged on your
takes.

A take marked bad as `boot` (the core's or the machine's own screen) can
teach capture that screen: the import asks whether to add it to
`screens/<system>.tsv`, and from then on every capture turns it down.
`--screens add` or `--screens skip` answers without asking.

Writing a new sheet starts it from `verdicts.tsv`, so the games you marked
open marked.

## Checking a verdict list

```
./picture-disc verdicts check verdicts/nes.tsv
```

Every line parses, a file named for a system holds only that system's
lines, and no take has two lines (so never `best` and `bad` on one).
