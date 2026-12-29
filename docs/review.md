# Reviewing takes

The rules pick takes and turn bad ones down, but no rule catches every crack
intro or wrong screen, so every take is looked at before it goes out
([design.md](design.md) section 8). Agents make those calls now: they write
`verdicts.tsv`, `adult.tsv` and `rotate.tsv` in the work folder. The owner
looks them over on the review page that `picture-disc review` serves, which
only shows: nothing on it marks, tags or rotates.

A contact sheet written to a file (below, from "Write a sheet") still marks
and saves, for marking by hand without the server.

## The review page

```
./picture-disc review --system gb --by-game --listen 192.168.1.2:8450 --board board.toml
```

This serves the page on your own network until you stop it (Ctrl+C). Give it
this machine's address on that network; without `--listen` only this machine
can open it. Behind a proxy that gives it a name, add `--host` with that name,
or the page refuses to open by it.

It is view only. Every request but a GET is refused (405), and it serves no
endpoint that writes, so nothing reached through it changes `verdicts.tsv`,
`adult.tsv` or `rotate.tsv`. There is no login: anyone on your network can
look. Each page is made fresh from the work folder, so a mark an agent writes
shows on the next load.

| Address | What it shows |
|---|---|
| `/` | the front page, from `--board` (without one, the system named by `--system`) |
| `/summary` | the front page's Summary tab: funnel and DAG of where each system and its games sit in the process |
| `/<system>` | a system's games, a game each with `--by-game` |
| `/<system>?set=<name>` | only the games in `<work>/review/<name>.txt`, in its order |
| `/<system>?only=<sha1>,...` | only those dumps |
| `/all?set=<name>` | a set across systems (`<system>\t<sha1>` lines) |
| `/adult` | every adult-tagged game in `adult.tsv`, every system's, by name |
| `/frames/<system>/<sha1>/<take>.png` | a frame; nothing else in the work folder is served |

Add `&list=finished`, `pending`, `blocked`, `unchecked`, `new`, `adult` or `all` to
open a gallery on that list.

A game with no more to give has its reason in `<work>/reasons.tsv` (`system,
sha1, code, why, day`; the codes are in `reasons.rs`: `licence`, `broken`,
`missing-media`, `protection`, `no-gameplay`, `core`, `controls`,
`unreached`). A pending game with a line is listed **With a reason** instead,
with the reason shown beside its name. A finished game's line says nothing.

### The front page

With `--board FILE`, `/` lists each system and review set with how many of its
games are finished and pending, each count a link into that list. The file is
TOML, a table a system, in the order they are shown:

```toml
[[system]]
name = "Game Boy"
id = "gb"                # its id here, for the link and the counts
stage = "working"        # ready, working, next or later
note = "Better pictures are on the way."

[[system]]
name = "Curation: adult tags"
id = "all"               # a set across systems
set = "curate-adult"     # <work>/review/curate-adult.txt
stage = "ready"

[[system]]
name = "Amiga"
stage = "later"          # listed under Not started
files = 2600             # about how many the library has
```

Only the stage and the note are kept by hand. The counts come from the work
folder each time the page opens. A row's count is kept between loads and
counted again only when its reports, games list, set file or marks changed
(their sizes and times say so), since counting reads every report and the ZX
Spectrum's alone are 600 MB; the server counts once at start, so the first
visit doesn't wait either. For a system captured in another work folder, give
`games` and `both` (the games with a title and gameplay) in place of the
counts. Change the file whenever the work moves on: the page reads it afresh,
with no restart. A card at the top links to the adult list with its count.

The **Summary** tab (`/summary` or `/?tab=summary`) shows the same live counts
without double-counting review sets: a 5-stage system funnel (`Not started`,
`Capturing / raw`, `Suggested`, `In review / gaps`, `Settled`), an interactive
SVG game-flow DAG from tracked dumps through capture failures, verdicts,
suggestions, block reasons, and finished detail (`full 1+4`, `complete <4`,
`finished <4`), and a filterable, sortable per-system pipeline table linking
directly into each gallery list.

### The lists

Each game is in one list, by its own marks:

- **Finished**: every kept take is marked, and it has a title and gameplay
  with neither kind marked `none` or still needing more.
- **Pending**: marked, but the title or gameplay is empty, `none`, or marked
  still needs (`more`), so the next `batch --by-game` tries it again.
- **Not marked** (`unchecked`): a kept take has no mark yet, or the game
  got new pictures since it was marked. It shows the agent's suggestions
  (`suggestions.tsv`), or the rules' own picks.

**New picks** holds the marked games with a kept take still unmarked and suggestions newer than
their marks, for takes nobody judged. A kind with a new pick shows what is suggested now, less what was turned down, as the
quick view does; the marks still decide which list the game is in.

**Adult** holds the adult-tagged games of the gallery, and **All** every game.
Each list keeps its own place: switching lists and back returns to the game
you were on, and the address (`#<system>:<sha1>`) keeps it across a reload.

### The gallery

One game at a time, its pictures as they will go out: the title, then up to
four gameplay pictures best first, laid out as large as the window allows.
Pixel art is scaled by whole device pixels when that loses little, so it stays
sharp. A game rotated in `rotate.tsv` shows turned. Tags by the name say what
is pending (needs a title, needs gameplay, wants a better one) or why it has no
more to give, whether it is adult-tagged, and whether it is marked yet.

| Key or gesture | Does |
|---|---|
| Right, Left (or swipe on a phone) | the next game, the one before |
| Home, End | the first game, the last |
| Click or tap a picture, F, Enter | that picture full screen |
| G, the Grid button | every game of the list as cards, title and first gameplay; click one to open it |

Full screen shows one picture as large as the screen allows. Right and Left
(or a swipe) go through the game's pictures and on into the next game's; Up
and Down jump a game; Escape, Enter or a tap closes it on the game it reached.

On a phone in portrait the pictures go one under another at the full width of
the screen, and the page never scrolls sideways.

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
or write it with `--out` where you want it. A written sheet marks in the
browser and saves a file to import (below); the server never serves it.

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
