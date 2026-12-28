# Publishing frames

Reviewed frames go into masters, the private `Deep-Cuts/masters` that every
Liner Notes pressing is made from, and reach the public only inside a
pressing of Deep-Cuts/pressings. The plan is [design.md](design.md)
sections 10 (the frames) and 11 (takedowns), and Liner Notes'
`docs/design/masters.md` sections 6 to 8. This note says how to publish,
what keeps a take out, and how a takedown works.

**Nothing has been published.** No frame is in masters until the owner has
reviewed it and committed it.

## Into masters

```
./picture-disc publish --repo ~/Sites/masters          # every system
./picture-disc publish --repo ~/Sites/masters --system c64
git -C ~/Sites/masters status                          # look, then commit and push
```

`--repo` (or `PICTURE_DISC_MASTERS`) is a checkout of masters. Publish reads
the work folder's reports and PNGs, masters' `verdicts/<system>.tsv` with the
work folder's own `verdicts.tsv` over them, masters' takedown log
(`withdrawn.tsv`), the dump lists the work folder kept (and `hashes.jsonl`,
for a NES dump known by its headerless sha1 and a DOS game's programs) and
`cores/cores.toml`. For each system it publishes (all of them, or those
`--system` names) it writes into masters:

| Path | What it holds |
|---|---|
| `frames/<system>/<sha1>/<take>.png` | Each take that passes, losslessly rotated when `rotate.tsv` sets a rotation for its dump (otherwise byte for byte as capture wrote it) |
| `frames/<system>.tsv` | The manifest: index format 1 with the PNG's `sha256` added, sorted by sha1, kind (title first), rank and take |
| `verdicts/<system>.tsv` | The verdicts, masters' and the work folder's together |
| `adult/<system>.tsv` | Adult flags from the work folder's `adult.tsv` |
| `rotate/<system>.tsv` | Display rotations (`90`, `180`, `270`) from the work folder's `rotate.tsv` |

and removes the PNGs of takes that no longer pass (a system left with none
loses its manifest and folder). It copies a PNG only when it differs, and
the same inputs write the same files, so a second run changes nothing. It
runs no git: the owner looks over the change, commits and pushes, and
masters' `check.yml` (Liner Notes' `press check-masters`) checks every PNG
against its line.

**System ids** in masters are Liner Notes': `zxspectrum` where Picture Disc
says `zx` (`systems.liner_notes_id`); the other five are the same. The work
folder, the reports, the recipes and each PNG's credit line keep Picture
Disc's. Publish reads masters' verdicts back under Picture Disc's ids.

**Fair use first.** Pictures ship only as fair use (the owner's ruling,
f75caa64; masters.md section 8). Publish refuses a masters whose README has
no "Fair use" section naming the purposes (criticism, review, news
reporting, teaching), that no rights are claimed, that the pictures are not
for commercial use and how one is taken down (`publish.framing`). This
replaced the `CLEARED` switch that held a frames upload back.

Each published or adult-withheld reviewed take's formula goes into `formulas/<system>/<sha1>.json` and each complete game into
`complete/<system>.tsv` (docs/formulas.md). Adult-flagged dumps publish their `adult/<system>.tsv` entry, verdicts, and formula without copying PNGs into `masters/frames/` (`--own` keeps them for local Liner Notes). Nothing of an excluded game goes in.

## What goes in

A take goes in only when every rule below lets it. The rest are listed in
the work folder's `refused.tsv`, with why. That file never leaves the work
folder.

| Why | Rule |
|---|---|
| `unidentified` | Neither a public dump list (TOSEC's own DATs via `lists tosec` included) nor a `game` row in `games/<system>.tsv` (`title-match`) names its dump (design section 9) |
| `withdrawn` | Masters' takedown log covers its dump (by its sha1, its headerless sha1 or, for DOS, a program that starts it) or the take |
| `verdict` | Marked bad, or its kind marked none |
| `unreviewed` | Nobody marked it ok or best: every take is looked at before it goes in |
| `unpinned` | Its core wasn't built at the pin, or its recipe doesn't match its id |
| `no line` | Its recipe can't say how to reach it: a title Start led to, captured before reports kept each line's presses (capture it again) |
| `no frame` | Its PNG isn't in the work folder |
| `credit` | Its PNG doesn't carry the credit line for its dump |
| `adult` | Adult-flagged dump (`adult.tsv`): PNGs stay local and out of masters; its formula and adult flag still publish |

What's left is ranked again from 1 in each kind, `best` first, and a take the
rules turned down comes back after the kept ones when it was marked ok or best,
as does a take a contributor sent (design section 13): its `by` is their
GitHub login.

Each take names the recipe that makes it from power-on (`run.take_recipe`):
the capture's own for a take on its main line (the played line, a walk's, a
script's), or the same recipe with the presses of the line the take was found
on: none on the untouched boot, Start from the title on the line Start led to.
The manifest names it by id; the recipe itself stays in the work folder's
report (or `contributed/`). A dump identified only by `games/<system>.tsv`
carries `list` = `title-match` in the existing 14-column manifest (compatible
with Liner Notes' `press check-masters`), and the review sheet and gallery show
its source badge and original filename beside the matched game name so a wrong
match can be marked out during review.

## Dump lists and title matches

Identified, not only listed (owner, 2026-12-17, Waybill 881f9845): a frame may
be published when its dump is identified (we know which game it is) and the
owner has reviewed it. The owner's review of every frame keeps out hacks, bad
copies and crack intros, so a list's job here is naming the game. No ROMs are
fetched to get listed copies.

`picture-disc lists tosec DIR` reads tosecdev.org's pack, unzipped (the `.zip`
Liner Notes reads as `LINER_NOTES_DATS`), keeping the sha1s of every DAT whose
name starts with a system's TOSEC name (`lists::TOSEC_NAMES`) in
`lists/tosec-pack/<list name>.tsv`. A dump found there counts as `tosec`,
ranked as libretro's TOSEC copy, so publish needs no other gate and the index
says `tosec`. `lists update` never touches that folder; run `lists tosec` again
when a new pack comes out. Every category counts: games, demos, collection
disks and compilations each name what is on them, and review keeps the rest
out. Measured 2026-12-24 with the pack TOSEC-v2025-03-13 on rime's library:

| System | Library files | Listed before | Named by the pack | Listed with it |
|---|---|---|---|---|
| C64 | 13,065 | 0 | 11,832 | 11,832 (91%) |
| Amiga | 4,206 | 0 | 4,115 | 4,115 (98%) |
| Apple II | 1,979 | 0 | 1,904 | 1,904 (96%) |
| ZX Spectrum | 28,574 | 14,323 | 14,620 | 14,620 (51%) |

Liner Notes' own reading of the same pack (its `linernotes/tosec.py`,
2026-12-17) found 11,738 of 13,027 C64 files then, and names each file's game
for the pressing. GameBase64 is out: gb64.com allows its data to be used
elsewhere only with written permission.

A dump no list names may still publish when a `game` row in
`<work>/games/<system>.tsv` (written by Liner Notes' title match) identifies
it: `publish` refuses with `unidentified` (formerly `unlisted`) only when
neither a list nor a `game` row names the dump, and writes `list` =
`title-match` in the existing 14-column manifest so Liner Notes' `press
check-masters` stays unchanged. Both the contact sheet and the view-only
gallery display each dump's identification badge (`no-intro`, `tosec`,
`title-match`, `unidentified`) and the original filename beside the matched
game name, so a wrong match can be caught and marked out during review.

## A folder for your own Liner Notes

```
./picture-disc publish --own --out ~/frames-for-rime
./picture-disc publish --own --out ~/frames-for-rime --repo ~/Sites/masters   # with its verdicts and log
```

`--own` writes the folder Liner Notes reads as `<data>/frames/`:
`index.tsv` (index format 1) and `<system>/<sha1>/<take>.png`. Unlisted dumps
(list `unlisted`) and unreviewed takes go in and the pin check is skipped;
takedowns, verdicts and the credit check still hold. It writes nothing into
masters, and a `NOT-FOR-UPLOAD` file marks the folder so a pressing build
refuses it.

## Takedowns

Requests come as an issue on Deep-Cuts/pressings or to the address on the
Deep-Cuts organization page (https://github.com/Deep-Cuts), which pressings'
`TAKEDOWN.md` points to. They go into masters' `withdrawn.tsv`, one log for
text and frames, kept by hand: `kind, system, key, day, ref, why`, tab
separated. `system` is a Liner Notes id or empty for every system; `why`
(who asked and why) stays in masters, which is private. A `frame` line's
key is

| Key | Withdraws |
|---|---|
| `<sha1>` | Every take of the dump, by its sha1 or its headerless sha1 |
| `<sha1>/<take>` | One take |
| `program:<crc32>:<size>` | (DOS) every dump that program could start, whatever its files' sha1 |

```
./picture-disc takedown --game "Rocket Moth" --system nes --ref '#12' --why "the holder's notice of 2027-01-30" >> ~/Sites/masters/withdrawn.tsv
./picture-disc takedown --check ~/Sites/masters/withdrawn.tsv
```

`--game` fetches the system's DATs from libretro-database (or reads `--dat
FILE`), prints the entries it matched on stderr, and a `frame` line for
every sha1 of them on stdout. A DOS game has no dump sha1 in any list: it is
named by its main program in `dat/DOS.dat` ([dos.md](dos.md)), so for
`--system dos` it prints a `program:` line for each program of an entry with
that title (an entry naming a disk image gets none, since a dump is listed
only by its programs):

```
frame	dos	program:7e503de0:10698	2026-12-16	#12	every dump started by a program of the game named in #12
```

Then run `publish`, which removes the PNGs the new lines cover, and commit
the line and the removal together. A line keeps the frame out for good:
`publish` never copies a covered frame back in, even when the same dump is
captured again, and masters' check fails a push that holds one (by sha1 or
take; a `program:` line is `publish`'s alone, since masters doesn't know
which programs start a dump). The next pressing leaves it out and lists it,
so installs delete their copy; an urgent one gets a pressing the same day.

Picture Disc's own `takedowns.tsv` (subjects `sha1:`, `take:` and
`program:`) was folded into this log on 2026-12-16: a `sha1:` subject is a
`<sha1>` key, `take:<sha1>:<take>` is `<sha1>/<take>`, and `program:` stays
as it was. It never held a line.

## Contributed takes and wrong frames

The "Frames for a dump" and "A frame is wrong" issue forms are on
Deep-Cuts/pressings. A contributor pastes `capture --share`'s submission
into the first; the owner makes every take again with `verify` from the owner's
own copy (design section 13). A wrong frame becomes a verdict line, through the
work folder's list or by hand in masters, with the issue as its `ref`.

## Built

Phase 7 (2f3e00ab) built `publish` as a frames release of a repository of
its own (index, recipes, a tar per system, `CREDITS.md`, sums, an upload
held back by `CLEARED`). On 2026-12-16 (54c190ed) the release gave way to
masters: no tars, gzips, sums or upload; the manifest gained `sha256`;
verdicts and takedowns are read from masters; `CLEARED` became the fair-use
check; the forms moved to Deep-Cuts/pressings.

- **`day`** in the manifest is the day the dump was captured (its report's
  time, UTC), or the day a contributed take was taken in.
- **No recipes in masters.** The manifest names each take's recipe by id;
  the recipes live in the work folder's reports, made again by capturing
  the dump again with the same runner.
- **Measured 2026-12-15** on the test ROMs (gambatte and fceumm at their
  pins, verdicts and one takedown made up for the test): 6 takes of 3 dumps
  went in. Libbet was refused as unlisted, Nova's third gameplay take for its
  `bad` verdict and one of Thwaite's for the takedown. The credit chunk is
  152 bytes for a three-letter system id, 5 to 12.5% of a 1.2 to 3 KB frame.
- **Checked 2026-12-16:** a scratch masters filled by `publish` passes
  Liner Notes' `press check-masters`, and fails it once a frame line
  withdraws a take still there (`crates/disc/tests/review.rs`, run when a
  liner-notes checkout sits beside this one).
