# Publishing frames

**Revised 2026-12-16:** there is no frames repository. Reviewed frames,
verdicts and takedowns live in the private `Deep-Cuts/masters`, and pressings
publishes them (Liner Notes' `docs/design/masters.md`). What follows is the
earlier plan, until the publishing task rewrites it.

The plan is [design.md](design.md) sections 10 (the frames dataset) and 11
(takedowns). This note says how to build a release, what keeps a take out,
where uploading stops, and what phase 7 (2f3e00ab) built against the plan.

**Nothing has been published.** The first public release is the owner's, and
it waits on his legal question (below).

## Build a release

```
./picture-disc publish --repo ~/Sites/picture-disc-frames     # builds <work>/releases/frames-YYYY.MM
./picture-disc publish --check <work>/releases/frames-2026.12  # check a folder already built
```

`--repo` (or `PICTURE_DISC_FRAMES`) is a checkout of the frames repository,
for its verdicts and takedown list. `--system` (repeatable) builds only those
systems, `--day` and `--tag` set the release's day and tag (default today and
`frames-YYYY.MM`), `--out` the folder. A build replaces the folder whole, and
the same inputs make the same bytes.

It reads the work folder's reports and PNGs, the frames repository's
`verdicts/<system>.tsv` with the work folder's own `verdicts.tsv` over them,
the takedown list, the dump lists the work folder kept (and `hashes.jsonl`,
for a NES dump known by its headerless sha1) and `cores/cores.toml`.

## What goes out

A take goes out only when every rule below lets it. The rest are listed in
`refused.tsv` in the release folder, with why. That file is the owner's
alone: it is never uploaded.

| Why | Rule |
|---|---|
| `unlisted` | No public dump list names its dump (design section 9) |
| `takedown` | Its dump (by its sha1, its headerless sha1 or, for DOS, a program that starts it) or the take is on the takedown list |
| `verdict` | Marked bad, or its kind marked none |
| `unreviewed` | Nobody marked it ok or best: every take is looked at before it goes out |
| `unpinned` | Its core wasn't built at the pin, or its recipe doesn't match its id |
| `no line` | Its recipe can't say how to reach it: a title Start led to, captured before reports kept each line's presses (capture it again) |
| `no frame` | Its PNG isn't in the work folder |
| `credit` | Its PNG doesn't carry the credit line for its dump |

What's left is ranked again from 1 in each kind, `best` first, and a take the
rules turned down comes back after the kept ones when it was marked ok or best,
as does a take a contributor sent (design section 13): its `by` is their
GitHub login.

Each take names the recipe that makes it from power-on (`run.take_recipe`):
the capture's own for a take on its main line (the played line, a walk's, a
script's), or the same recipe with the presses of the line the take was found
on: none on the untouched boot, Start from the title on the line Start led to.
A take whose line pressed what the main line did up to its frame keeps the
capture's recipe, so most dumps still name one.

## The release folder

| Asset | What it holds |
|---|---|
| `index.tsv.gz` | One line per take, index format 1, sorted by system, sha1, kind (title first) and rank |
| `recipes.tsv.gz` | `# Picture Disc recipes, format 1: recipe, json`: each recipe the index names, as canonical JSON; `"may_drift": true` on one whose second run from power-on gave another frame for a take ([c64.md](c64.md)) |
| `<system>.tar` | The system's PNGs as `<system>/<sha1>/<take>.png` |
| `takedowns.tsv` | A copy of the takedown list the release honoured |
| `CREDITS.md` | The credit line, the cores (commit, licence, source) and dump lists behind the frames, the licence |
| `SHA256SUMS` | Every other asset |

Untar every system into one folder and gunzip the index beside them, and you
have the folder Liner Notes reads as `<data>/frames/` (its
`linernotes/frames.py`: `index.tsv` and `<system>/<sha1>/<take>.png`). The
report's file name never goes out, and no name from a dump list does either.

## A folder for your own Liner Notes

```
./picture-disc publish --own --out ~/frames-for-rime
```

`--own` lets unlisted dumps and unreviewed takes in (an unlisted dump's
`list` is `unlisted`, as Liner Notes already reads) and skips the pin check;
takedowns, verdicts and the credit check still hold. The folder carries a
`NOT-FOR-UPLOAD` file, and `--upload` refuses it.

## The frames repository

`frames-repo/` in this repository is what goes into
`Deep-Cuts/picture-disc-frames` when the owner creates it: the README (credit,
what the frames are, no rights claimed, how to fetch, how to report a frame or
ask for a takedown), the CC0 licence for the text, `takedowns.tsv`,
`verdicts/`, `screens/`, the wrong-frame and takedown issue forms, and a
`make check` that runs this repository's checks over its lists from a checkout
beside it. The wrong-frame form's field ids (`system`, `sha1`, `take`,
`reason`, `words`) are fixed, so Liner Notes' Report button (b6092782) can
fill them in. Pictures never go into its git, only into its releases.

## Takedowns

```
./picture-disc takedown --game "Rocket Moth" --system nes --ref '#12' >> takedowns.tsv
./picture-disc takedown --check takedowns.tsv
```

`--game` fetches the system's DATs from libretro-database (or reads `--dat
FILE`), prints the entries it matched on stderr, and a takedown line for every
sha1 of them on stdout. Then a release is cut out of turn the same day.

A DOS game has no dump sha1 in any list: it is named by its main program in
libretro-database's `dat/DOS.dat` (docs/dos.md). For `--system dos` the
command reads DOS.dat and prints a `program:<crc32>:<size>` line for each
program of an entry with that title (an entry naming a disk image gets none,
since a dump is listed only by its programs):

```
./picture-disc takedown --game "Zmiy" --system dos --ref '#12' >> takedowns.tsv
dos	program:7e503de0:10698	#12	2026-12-16	every dump started by a program of the game named in #12
```

`publish` takes down every DOS dump that one of the programs that could start
it (the scan's `hashes.jsonl`, the same keys that list it) is, whatever its
files' sha1. The release's copy of the list carries such a line as a comment,
followed by a `sha1:` line for each dump of the work folder it took down, so
Liner Notes' pressings read only the dumps and takes of format 1.

## Uploading, and where it stops

`publish --upload` would check the folder, run `gh release create <tag>`
on `Deep-Cuts/picture-disc-frames` with every asset and `CREDITS.md` as the
notes, then delete every older release's assets so only the latest keeps
pictures. Consumers fetch `releases/latest/download/<asset>`.

It refuses today, before anything is sent. Whether frames of commercial
games may be published waits on the owner's legal question (Waybill
f75caa64), so `publish.CLEARED` is False and `--upload` says so. The release
folder is built and checked either way. When the owner has his answer,
setting `CLEARED` is a commit of his own, and the first upload is his too.

There is no GitHub Actions workflow. The frames come from the owner's work
folder on his desktop, which CI doesn't have, so a release is built and cut
where the captures are. If one is ever added, it runs only by hand
(`workflow_dispatch`), and anything it commits is authored as
`$GITHUB_ACTOR` with `$GITHUB_ACTOR_ID+$GITHUB_ACTOR@users.noreply.github.com`.

## Built in phase 7 (2f3e00ab)

`picturedisc/publish.py`, `picturedisc/takedowns.py`, `publish` and
`takedown` in the command line, `frames-repo/`. Where it differs from the
plan:

- **Tar members carry the system:** `<system>/<sha1>/<take>.png`, not
  `<sha1>/<take>.png`, so untarring every system into one folder gives Liner
  Notes' layout with nothing moved.
- **Two more files:** `CREDITS.md` is an asset (the credits and licence for
  each core and list), and `refused.tsv` stays beside the assets, never
  uploaded.
- **Two more rules:** `unreviewed` (the white-glove review, settled after the
  C64 proof of concept) and `unpinned` (frames for publishing come from cores
  built at the pins, docs/setup.md).
- **No clone groups.** libretro-database's DATs carry none, so `takedown
  --game` takes every entry whose title (the name before its first `(` or `[`)
  is the one asked for, with suggestions when none is.
- **The repository isn't created.** `frames-repo/` waits for the owner to
  push it.
- **`day`** in the index is the day the dump was captured (its report's
  time, UTC).

GitHub's pages, read 2026-12-15: a release may have up to 1,000 assets, each
under 2 GiB, with no limit on a release's total size or bandwidth. A DMCA
notice against a whole repository disables it; otherwise GitHub asks the
owner to change the named content within about one business day, and forks
are not disabled unless the notice names them.

Measured 2026-12-15 on the test ROMs (gambatte and fceumm at their pins,
verdicts and one takedown line made up for the test): 6 takes of 3 dumps went
out. Libbet was refused as unlisted, Nova's third gameplay take for its `bad`
verdict and one of Thwaite's for the takedown. `nes.tar` is 20 KB for 9.7 KB
of PNGs and `gbc.tar` 10 KB for 3 KB: a tar spends a 512-byte header on each
file and pads it to 512 bytes, about 770 bytes a take (estimate: 60 MB over
80,000 takes). The index was 385 bytes gzipped. The credit chunk is 152 bytes
for a three-letter system id, 5 to 12.5% of a 1.2 to 3 KB frame. Liner Notes'
own reader read the unpacked folder and found every take.

Left for later:

- **Settled in phase 12 (6b84f0e3): the index's `frame` didn't say which
  line made it.** A title that is the screen Start leads to (Thwaite's, line
  `landing`) wasn't reached by running the recipe's presses to that frame.
  Now each take names the recipe with its own line's presses (below), so the
  index keeps its 13 columns and format 1.
- **The tars' overhead** above. Gzipping the tar would win most of it back,
  but the design keeps PNGs uncompressed again; worth measuring on the first
  real system.
