# Batches: what was built and measured

The plan for who runs captures and how a library is captured is
[design.md](design.md) section 12. This note keeps what phase 5 built
against it and what it measured. Section numbers below are design.md's.

## Built in phase 5 (5d668cb2)

`picture-disc lists update`, `scan DIR`, `batch DIR` and `cost`
(`lists.py`, `library.py`, `batch.py`). What they do, and where they differ
from the plan in design.md section 12:

- **Lists.** Each system names its DATs (`systems.System.lists`); `lists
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
  hand-run walks of 59 games did; others the 40 s of phase 1.
- **State is the work folder.** A dump with a report is done unless its
  runner is older than `run.RUNNER` or a script newer than the report was
  added. A failure (crashed, timed out, refused) is tried again a week
  after the first and a month after each one since. Reports are written
  whole or not at all. Ctrl-C or SIGTERM kills the running children and
  throws away their work, so a stopped batch picks up where it was. Each
  child runs in a session of its own (`run.supervise`), so the batch kills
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
