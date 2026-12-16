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
```

It prints the sheet's `file://` address. The sheet is
`sheet-<system>.html` in the work folder (`sheet-all.html` without
`--system`, `-sample` added for a sample), or `--out FILE`. It names the
frames by their path from the sheet, so keep it beside the `frames` folder
or write it with `--out` where you want it.

## What it shows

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
finished ones.

## Marking

Click a take, or move to it with the arrows (left and right between takes,
up and down between games). Then:

| Key | Button | Means | Verdict line |
|---|---|---|---|
| G | good | this take is fine | `ok` |
| K | keep | this is the one to show for its kind (one a kind) | `best` |
| X | bad | wrong, then a reason by its underlined letter | `bad` and the reason |
| N | none fit | no take of this kind will do (reason optional) | `none`, take `*` |
| C | | clear the take's mark | |
| A | All kept are good | mark every unmarked kept take good, go to the next game | `ok` |

On a take the rules turned down, X then Enter agrees with the rule's own
reason. Marking good or keep on a turned-down take says the rules were
wrong, and the take is published after the kept ones. `-` and `=` change
the size of the frames; S saves.

The page remembers your marks in the browser until you save, so closing
the tab loses nothing; the Save button counts marks not yet saved.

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
