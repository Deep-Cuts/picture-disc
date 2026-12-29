# Batches: what was built and measured

The plan for who runs captures and how a library is captured is
[design.md](design.md) section 12. This note keeps what phase 5 built
against it and what it measured. Section numbers below are design.md's.

## Built in phase 5 (5d668cb2)

`picture-disc lists update`, `scan DIR`, `batch DIR` and `cost`
(`disc::lists`, `library`, `batch`). What they do, and where they differ
from the plan in design.md section 12:

- **Lists.** Each system names its DATs (`System.lists`); `lists
  update` lists the four libretro-database folders (no-intro, redump, tosec,
  homebrew: four requests) and fetches a DAT only when its blob sha moved,
  checking the bytes against that sha. It keeps the DAT's sha1s, nothing
  else. A dump two lists name counts as the first's, in that order.
  libretro-database's NES DATs list each dump with its iNES header and
  without (`.unh`), so a NES file whose header differs from No-Intro's is
  found by the sha1 of what follows the header; the file's own sha1 stays
  the key. On 2026-12-15 the four GB, GBC, NES and C64 systems took nine
  DATs, 37,947 sha1s, in under 3 s. libretro-database's `homebrew` folder
  is small (57 Game Boy files, mostly fan translations into Chinese, and 10
  NES games) and holds none of the test ROMs. DOS, which no metadat DAT
  covers, is named by its programs from `dat/DOS.dat` instead (2026-12-16,
  [dos.md](dos.md)): one more request, and a scan keeps each DOS game's
  programs in `hashes.jsonl`, reading a game again that it read before then.
- **The test ROMs against the lists:** µCity 1.3 is in No-Intro's GBC list,
  Thwaite 0.04 in No-Intro's NES list by its headerless sha1, Nova the
  Squirrel 1.0.6a in TOSEC's NES list, and Libbet 0.08 in none.
- **Scan** walks a folder (hidden files and folders left out), reads every
  file with a system's extension and every zip, and keeps each file's hashes
  in `hashes.jsonl` by path, size and time, so a folder on rime is read once
  and a scan after a stop reads only what it hadn't. A zip with no game of
  the system asked for is left out quietly; one with two games, or a file
  over the limits, is reported unreadable. The same file is how phase 12
  finds the owner's copy of a dump from its sha1. A disc is a `.cue` read
  with its tracks and keyed by its first data track (2026-12-16, DOS's CDs:
  [dos.md](dos.md)); the tracks a cue names in its folder aren't read again
  as files of their own.
- **Batch** captures every dump with no report, listed or not (the owner's
  order in Left open), listed ones first, each dump once however many
  copies the library has. A dump is captured with
  `scripts/<system>/<sha1>.json` when there is one (the hand batches kept
  scripts by game name; keyed by sha1 they survive renames), else the
  system's walk (C64), else the pad policy. A C64 dump runs 120 s, as the
  hand-run walks of 59 games did; a Game Boy 75 s ([gb.md](gb.md));
  others the 40 s of phase 1.
- **State is the work folder.** A dump with a report is done unless its
  runner is older than `run.RUNNER` or a script newer than the report was
  added. A failure (crashed, timed out, refused) is tried again a week
  after the first and a month after each one since. Reports are written
  whole or not at all. Ctrl-C or SIGTERM kills the running children and
  throws away their work, so a stopped batch picks up where it was. Each
  child runs in a session of its own (`run::supervise`), so the batch kills
  it and a Ctrl-C at the terminal can't land half-way into a report.
- **Pacing** as planned: after `c` seconds of a capture's CPU a worker waits
  `c * --pace` (default 1). `--jobs` defaults to 4. Run under `lowprio` on
  the owner's desktop; it is one heavy job.
- **`runs.tsv`** has a line per attempt (time, system, sha1, result, tries,
  CPU, wall, peak memory, bytes read and written, takes, rejects, recipe),
  and `cost` sums it per system. `batch` uses its median CPU a dump to say
  how long what's left will take.

Measured 2026-12-15 on the four test ROMs (and a zipped and a renamed
copy, and a zip with two games), two jobs at pace 1, gambatte and fceumm at
their pins, under `lowprio`: the takes were the ones `capture` keeps
(section 7), 1.5 to 6.9 s of CPU a dump, peak memory 52 to 125 MB, about
90 KB written a dump, most of it the report's timeline. A stop half-way and
a second batch captured only the dump the stop threw away.

## By game (2026-12-18)

The first run of the whole library played every file by itself. The C64's 13,132
dumps were about 4,500 games: the rest were further copies, second sides that
don't start by themselves, collections, loose pieces and tools, and 310 games on
several disks had only their first one in the drive. `batch --by-game` plays games
instead (`disc::games`):

- **What a game is** comes from `<work>/games/<system>.tsv`: a line a file, in the
  order to try them, with its kind, its game, its sha1 (then its later disks') and
  a name. Liner Notes writes it from what its shelf knows:
  `linernotes games c64 > work/games/c64.tsv`. With no list, the files below one
  folder of the library are one game, first sides first (the Spectrum's library).
- **One copy at a time.** Each game's best copy is played, then the next copy of
  the games that still have no title and gameplay from one copy, and so on until
  a copy gives both or none is left. A copy that failed is passed over. A picture
  marked bad in `verdicts.tsv` is none: run it again after a review, and the games
  it turned down get their next copy.
- **Its other disks are in the drive**, as an `.m3u` in `<work>/sets/`, the walk
  turning to the one a screen asks for. The list says which, not the file names.
- **Files of the kind `other`** (a collection's disk, a file nothing names) are
  played after every game. A file the list leaves out isn't played.

**A game on several discs is one game**, its first disc's (2026-12-29), on every
disc system, list or not. A later disc ("(Disc 2)", "Disc B", "cd2") beside an
earlier one of the same title is never captured, and `dev more`, `dev suggest`,
`dev search` and the review pages pass over the reports it already has; its frames
stay on disk, and `--only` still names it. The title is what comes before the
bracket holding the disc mark, in the game's folder.

A report by older rules counts as done, so a library captured before needs a work
folder of its own to be played again. Copy `hashes.jsonl` into it and no file is
read twice.

## On a place (2026-12-16)

A batch runs on a Switchyard place, another machine with Docker, instead of
the owner's desktop. `.yard.toml`'s `[remote]` table opts the repo in, so a
`yard exec` (or `lowprio`) from a checkout goes to hoarfrost, then rime, and
waits for one of them when both are full or down; it never runs on the
desktop. A place needs a live grant of `YARD_SSH_KEY` (`broker request --for
24h --reason "..." YARD_SSH_KEY`); without one `yard places` shows it down
with `no_grant`. Every `lowprio` from the repo goes there too, so a job
that has to run on the desktop (its own cores, `dev record-fixtures`, a
window) takes `LOWPRIO_HERE=1` or `yard exec --here`.

- **The image** is `docker/yard.Dockerfile`: Debian trixie, the
  `picture-disc` binary on the PATH, built in a stage of its own
  ([rust.md](rust.md), "The place image"), and the five cores that binary
  builds at their pins with their patches (`cores build`), in
  `/opt/picture-disc/cores` (`PICTURE_DISC_CORES`). The synced tree is
  mounted at `/src`. It is built again when the Dockerfile, the workspace
  (`crates/`, `Cargo.toml`, `Cargo.lock`) or `cores/` changes, the cores
  only when the binary or a patch comes out different. The image is tagged
  `yard/<folder>`, so run from a folder named `picture-disc` to reuse it.
- **The work folder** is `work/` in the checkout (`PICTURE_DISC_WORK=work`
  in the image). It goes to the place with the tree, so a batch picks up
  where the last one stopped, and comes back when the job ends, failed or
  stopped ones included. It sits in the tree untracked, so run from a
  worktree of its own rather than one you commit from.
- **The dumps** are rime's ROM library, read only at `$YARD_VOLUME_ROMS`
  (`library/<system>/...`). The variable is the container's, so quote the
  command for `sh -c`. To run the whole C64 folder:

  ```
  yard exec --mem 8G -- sh -c 'picture-disc batch "$YARD_VOLUME_ROMS/library/c64" --system c64 --jobs 8 --pace 0 --limit 2500'
  ```

  `--pace 0` because nothing else wants the place's CPU; `--jobs 8`, one
  per core of hoarfrost's eight, since a child that passes 120 s of CPU is
  killed and a C64 capture there takes up to 130 s in two children at four
  jobs. `--limit` cuts a long batch into runs of a few hours, each of which
  brings its `work/` back; run it again for the next.
- **A whole library folder** is `scripts/library-run <system>...`, the
  command above in chunks until one finds nothing left to capture
  (2026-12-17): it pulls, updates the lists, and logs each chunk beside
  the checkout. Run it from a clone of its own in a folder named
  `picture-disc`, under `systemd-run --user` so it outlives the shell;
  its header has the lines. It refuses while another picture-disc batch
  holds the same place (`PLACE=rime` runs on the other box). `BY_GAME=1` plays
  by game. The Game Boys and the NES come to about 5 hours of CPU,
  half an hour on twelve jobs ([gb.md](gb.md), [nes.md](nes.md)).
- **On two places at once** (2026-12-24): `scripts/library-split <system>...`
  runs `library-run` on hoarfrost and rime together, each with a share of
  the library (`batch --share K/N` or `A-B/N`: a dump falls in part `sha1
  mod N`, a game by its first copy under `--by-game`, so no dump is
  captured twice and a game's copies stay on one place). Each place gets a
  checkout of its own beside this one (`../places/<place>/picture-disc`);
  `picture-disc merge FROM --into WORK` brings this work folder into each
  first and both back afterwards: a file one hasn't got is copied, of two
  that differ the newer is kept, `runs.tsv` and `hashes.jsonl` are joined
  line by line, and the marks (verdicts and the rest) are never replaced.
  Of two reports of one dump, the takes that suggestions.tsv or verdicts.tsv
  name are kept from both (`picture-disc verdicts check --takes
  WORK/suggestions.tsv` lists any named take that is in no report).
  By default hoarfrost takes 8 parts of 10 at 12 jobs and rime 2 at 4 jobs
  and 6 GB, leaving rime room for Plex (`SPLIT` sets them).
- **Reading a failure.** `yard exec` writes `===== sync =====`,
  `===== image =====` and `===== output =====` to stderr and leaves stdout
  the batch's own. A failed image build is in the image section with
  Docker's log; exit 125 means Switchyard couldn't run it anywhere (the
  reason is on stderr, often `no_grant`). A capture that failed is in
  `work/runs.tsv` and its report under `work/takes/`, back here like any
  other. The run's whole log is in Switchyard's History.

Measured 2026-12-16 on the 59 C64 games of the walk's last rerun (58 dumps
through `batch`, California Games' three sides through `capture --walk`),
four jobs, pace 0, the same commit on both: all 59 walks, kept takes and
turned-down takes were the same, and the 208 PNGs byte for byte, though
hoarfrost's VICE was built by Debian's GCC 14 (sha256 `3da43885...`, its
commit in the recipe) and the desktop's by Arch's GCC 16 (`60b85883...`, no
build record). The desktop took 11.2 min and 37 min of CPU; hoarfrost
(Ryzen 7 5800XT) 17.0 min and 57 min of CPU, plus 0.6 s to sync the tree,
2 min to build the image the first time and 0.6 s to bring `work/` back.

Measured 2026-12-17 on the same 59 games with the Rust binary and the patched
VICE ([vice-patches.md](vice-patches.md)), each place's core built by its own
image (task cf403097): the image on rime lists `0001-audio-video-enable.patch`
in its `vice_x64sc` record and has no Python. The 59 reports, the take ids and
the 208 PNGs are the desktop's byte for byte; only `core_sha256`, and so the
recipe ids, and the costs differ. All 59 were walked, Street Rod too, which
has a hand script in the proof set.

| | Jobs | CPU, 59 dumps | Median a dump | Longest |
|---|---|---|---|---|
| rime | 6 | 28.2 min | 26.3 s | 63.8 s |
| The desktop | 8 | 14.5 min | 13.4 s | 34.0 s |

(Median and longest are of the 57 that ran as a batch.) The longest takes half
the 120 s of CPU a child may use.

Measured 2026-12-25 on 12 Game Boy dumps on rime (`--jobs 2 --pace 0`, Waybill
3a74367f): `batch --share 1/2` captured 6 dumps (83.4 s CPU, 50 s wall, peak
91 MB) and `--share 2/2` captured the other 6 (31.8 s CPU, 18 s wall, peak
56 MB) with 0 overlap. `picture-disc merge` joined both into one work folder
(`123` + `97` files copied, `19` + `6` lines joined), matching the unsplit
12-dump single run (113.8 s CPU, 60 s wall, peak 92 MB) across all 12 reports,
all take IDs, all 208 PNGs (SHA-256 byte-for-byte identical), 12 sorted
`runs.tsv` lines, and 12 `hashes.jsonl` entries. Resuming either share against
the merged work folder reported `captured 12, to capture 0`. After Codeberg
recovered, the live two-place split ran `share 1/2` on hoarfrost
(`--jobs 2 --pace 0`, alongside a 12-core batch: 6 dumps, 100.0 s CPU, 59 s
wall, peak 92 MB) against `share 2/2` on rime (6 dumps, 31.8 s CPU, 18 s wall,
peak 56 MB): 0 overlap, and all 12 reports, take IDs, and 208 PNGs matched
rime's unsplit 12-dump run byte for byte (59 s wall across both places vs 60 s
on rime alone at 2 jobs each, skewed by `4-in-1 Funpak - Volume II` at 47.0 s
CPU on hoarfrost; on balanced shares `library-split`'s 12+4 jobs combine both
hosts).

## PlayStation limits (2026-12-28)

At 600 s of allowance and 2048 MB, 196 of the first 1,830 PlayStation captures
died on their CPU or wall limit (median CPU 390 s, 90th percentile 640 s) and 5
on a failed allocation, so `psx` now allows 1200 s and 3072 MB. 23 `.cue` files in
the library name a `(Track 1).bin` that is saved without that suffix; they are
captured from a repaired copy of the cue beside links to the tracks
(`/scratch/picture-disc/psx-cuefix`), since the library is mounted read only.

A child's wall limit is for one that has stopped: at each deadline, a child that
used a CPU second since the last one gets as long again, up to 12 times. Captures
run at `SCHED_IDLE`, and on 2026-12-28 two MAME image builds beside a batch on
hoarfrost (load 36 on 16 threads) left 12 of them 0.3 cores, so healthy dumps
"timed out" after 1,335 s.
