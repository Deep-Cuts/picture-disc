# Reviewing takes

The rules pick takes and turn bad ones down, but no rule catches every crack
intro or wrong screen, so every take is looked at before it goes out
([design.md](design.md) section 8). You review on a contact sheet: a page
you open in a browser straight from the work folder, or on a phone from the
address `picture-disc review` serves.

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

## On a phone

```
./picture-disc review --system gb --by-game --listen 192.168.1.2:8450
```

This serves the page on your own network until you stop it (Ctrl+C). Give it
this machine's address on that network; without `--listen` only this machine
can open it. The page at `/` is the system you named, and the others are at
`/nes`, `/c64` and so on. Behind a proxy that gives it a name, add `--host` with
that name, or the page refuses to open by it.

### The front page

With `--board FILE`, `/` is a front page instead: what is ready to review, what is
being worked on and what comes after, so you can see whether there is anything to
do. The file is TOML, a table a system, in the order they are shown:

```toml
[[system]]
name = "Game Boy"
id = "gb"                # its id here, for the link and the counts
stage = "working"        # ready, working, next or later
note = "Better pictures are on the way."

[[system]]
name = "Amiga"
stage = "later"          # listed under Not started
files = 2600             # about how many the library has
```

Only the stage and the note are kept by hand. How many games are reviewed, left
or still without a picture is counted from the work folder each time the page
opens. A system's count is kept between loads and counted again only when its
reports, games list, set file or marks changed (their sizes and times say so),
since counting reads every report and the ZX Spectrum's alone are 600 MB; the
server counts once at start, so the first visit doesn't wait either. A `ready` system shows its Review button while a game is left, and moves
to Reviewed by itself when none is; a reviewed game that gets new pictures counts
as left again. For a system captured in another work folder, give `games` and
`both` (the games with a title and gameplay) in place of the counts. Change the
file whenever the work moves on: the page reads it afresh, with no restart.

Each Done goes straight into the work folder's `verdicts.tsv`, so there is no
Save and nothing to import, and you can go on from any device: the page opens
at the first game left to review. The corner says **Saved**. When the machine
can't be reached the marks wait in the browser, the corner counts them, and
they go when it is back.

On a narrow screen everything fits without scrolling. Drag with a finger; the
turned-down strip scrolls sideways and a picture leaves it when you pull it
up. Tap a picture to see it large, with buttons that do what a drag does. The
arrow that turns back is undo.

There is no login: anyone on your network can open the page and mark. Only the
page and its frames are served, and other web sites can't reach it through your
browser. Don't import a file saved from a sheet after marking here: an import
replaces the marks on every game that sheet showed.

## The quick view

The sheet opens in the quick view: one game at a time, by file name. Its
pictures sit in buckets, and you drag them where they belong:

- **Title** has one place: the game's own title screen. Drop a picture on it
  and the one that was there goes down to **Turned down**.
- **Gameplay** has four places, best first; two or more is the goal. Drop a
  picture on a place and it goes in there, the ones after it move along, and
  a fifth pushes the last one out. Drag within the bucket to reorder.
- **Turned down** holds every other picture the capture took, with the rule's
  reason on the ones the rules turned down. Drag a picture down there (or use
  its x) to leave it out. A picture can go to either bucket, whichever kind
  the rules took it for; hover one for buttons that do the same as a drag.

**Still needs gameplay** (and **Still needs a title**) is for a game whose
pictures are worth showing but aren't the real thing: a menu, a name entry
screen, a faded title. Keep them, press the button, and the next capture
goes on trying for that game. An empty bucket needs one anyway.

Then **Done** (Enter, Space or G) keeps what is in the buckets and goes to
the next game. A game that is right as it stands is one key.

| Key | Button | Means |
|---|---|---|
| Enter, Space, G | Done | keep the buckets as they are; next game |
| B | Nothing usable here | empty both buckets; next game |
| N | Still needs gameplay | keep these, but go on looking for real play |
| T | Still needs a title | the same for the title |
| right, down | Skip | next game, marking nothing |
| left, up | Back | the game before |
| U or Ctrl+Z | | undo the last drag or Done, and go back to its game |
| R / Shift+R | Rotate | rotate the game's display 90 deg CCW / CW (`rotate.tsv`; raw captures stay untouched) |

A game nobody has marked opens with an agent's picks in the buckets when the
work folder's `suggestions.tsv` has some ([suggestions.md](suggestions.md)), and says
so by its name. Done is what makes them marks, so every picture that goes out
was still looked at.

A marked game that gets new pictures comes back: it is left to review again, and
when the suggestions use one of the new pictures it opens with them. Where you
said none fit, only a picture found by hand since ([hand.md](hand.md)) brings it back.

What Done writes: the first picture of a bucket is `best`, the ones after it
`ok` with their place in the ref (`@2`), a kept picture you left out `bad`
with no reason, and an empty bucket `none`. **Still needs** puts `more` in
the first picture's ref; like a `none`, it keeps the game unfinished (so `batch --by-game` plays the
game's next copy). `verdicts replay` doesn't hold a `bad` with no reason, or a
picture moved to the other bucket, against the rules.

Only that game's frames load, with the next four games' fetched behind it,
so a sheet of a whole system (13,000 games) opens at once and the next game
is there when you press a key. With **To review only** on, the next game is
the next one not yet reviewed (stepping back still goes one game back), and past the
last game it goes round to the first one left. The
page remembers which game you were at and what you dragged before Done; a new
sheet starts at the first game left to review. `-` and `=` change the size, S
saves. Q (or the **Whole sheet** button) switches to the whole sheet at the
same game, and back. Marking a picture with a reason is done there.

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

**Save** (or S) downloads `verdicts-<system>-<day>.tsv`, a verdict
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
