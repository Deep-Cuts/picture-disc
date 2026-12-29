<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Deep-Cuts/brand/main/headers/picture-disc-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="https://raw.githubusercontent.com/Deep-Cuts/brand/main/headers/picture-disc-light.png">
    <img alt="Picture Disc" src="https://raw.githubusercontent.com/Deep-Cuts/brand/main/headers/picture-disc-dark.png" width="100%">
  </picture>
</p>

A lot of old games have no picture anywhere. No title screen, no shot of
anyone playing, nothing a catalogue or a history page can show. Picture Disc
fills that gap: it runs a game headless from a verified dump, picks the
title screen and a few frames of play by rule, throws out the bad takes,
and puts the rest, with credit, into the data that Liner Notes' monthly
pressings are made from.

Emulation is deterministic, so one dump gives the same frame on every
machine. Every frame is keyed by the sha1 of the dump it came from, and
anyone with the same file can make the same frame again and check it.

It's being built, in Rust. `./picture-disc capture FILE...` boots a game headless,
keeps up to two titles and four frames of play by rule as PNGs, and turns
down bad takes with a reason, with a JSON report of what it saw and why. `--at FRAME`
keeps the frames you name instead. `--script FILE` holds keys at frames
you choose, and `--walk` (C64, ZX Spectrum, DOS) presses its own way past crack intros,
loaders, setup questions and menus, recording the presses in the recipe. It needs libretro cores in a
folder you name with `--cores` or `PICTURE_DISC_CORES`:
`./picture-disc cores build` builds them at their pinned commits, and
[docs/setup.md](docs/setup.md) says how to build Picture Disc itself and which
core each system uses.
[docs/design.md](docs/design.md) is the plan; [docs/picking.md](docs/picking.md),
[docs/batches.md](docs/batches.md), [docs/c64.md](docs/c64.md),
[docs/zx.md](docs/zx.md), [docs/dos.md](docs/dos.md), [docs/gb.md](docs/gb.md) and
[docs/nes.md](docs/nes.md) say what was built and measured. [docs/hand.md](docs/hand.md) says
how a game is played further by hand.
[docs/missing-pictures.md](docs/missing-pictures.md) says why many games still lack a title
or gameplay, and what would fix each cause.
A DOS game is a zip or a folder of its files, or its CD or floppy image; [docs/dos.md](docs/dos.md) says how one is started.

To capture a whole library folder:

```
./picture-disc lists update          # which dumps the public lists name (sha1s only)
./picture-disc lists tosec DIR       # and TOSEC's own DATs, for the computers libretro has none of
./picture-disc scan DIR              # what's there, listed or not, captured or missing
./picture-disc batch DIR --jobs 4    # capture what's missing; stop and start it again any time
./picture-disc cost                  # what the captures cost so far
```

To review what it kept:

```
./picture-disc sheet --system nes    # a contact sheet in the work folder; open it in a browser
./picture-disc verdicts import ~/Downloads/verdicts-nes-2026-12-15.tsv   # what Save verdicts downloaded
```

The sheet shows each dump's kept takes and the ones the rules turned down,
with their reasons. Mark a take good, pick the one to keep, or mark it bad
with a reason, by key or click; nothing needs a server. `make check` then
says how many of the takes you marked the rules get right.
[docs/review.md](docs/review.md) has the keys and the rest.

If you prefer a single web UI covering scanning, batch captures, review, hand
play, formulas, cores, dump lists, and Liner Notes `--own` sync, run
`./picture-disc serve` (see [docs/server.md](docs/server.md)).

To publish what you reviewed into masters, the private repository Liner
Notes' pressings are made from:

```
./picture-disc publish --repo ~/Sites/masters   # frames, manifest and verdicts; then commit and push
./picture-disc publish --own --out ~/frames      # or a folder for your own Liner Notes
```

Only listed dumps and takes marked good go in, minus anything taken down,
each frame with its credit. [docs/publishing.md](docs/publishing.md) says
what goes in and why.

Anyone can send takes of their own: `./picture-disc capture --share FILE`
writes a submission (frame numbers and recipes, no picture) to paste into the
"Frames for a dump" form on
[Deep-Cuts/pressings](https://github.com/Deep-Cuts/pressings). The owner
checks one with `./picture-disc verify SUBMISSION --by LOGIN`, which makes
every take again from the owner's own copy of the same dump and takes them
in, credited, only when each one matches; they are reviewed like any other
take.

Each dump is keyed by its sha1, so a copy is captured once and a capture is
never done twice. A batch runs four captures at a time at idle priority and
paces itself by the CPU each one took; a dump that fails is tried again a
week later, then monthly. Everything goes into the work folder
(`PICTURE_DISC_WORK`, by default `~/.local/share/picture-disc`): a report
and the takes for each dump, and a line in `runs.tsv` for each attempt.

## What it does

- Runs a libretro core headless from a small frontend of its own, one
  child process per game, at idle priority with memory and CPU limits.
- Finds the title screen with a save-state probe (the screen showing when
  Start first takes the game somewhere the untouched boot never goes).
- Finds gameplay in the attract demo and by playing for 45 seconds with a
  simple input policy that reacts to the screen. A frame of play has to
  answer the pad: holding Right and holding Left from the same moment must
  give different screens, which a title, a story page or a cutscene
  doesn't.
- Keeps up to six takes per dump (one or two titles, up to four gameplay
  frames), ranked by measured scores and spread out so they don't repeat.
- Rejects bad takes by rule, each with a reason: blank, fading, still
  showing the title, a boot screen, a page of text, a frame it can't make
  again.
- Keeps the frames at native size as small indexed PNGs (1 to 3 KB for
  Game Boy and NES), with an index keyed by dump hash.

No LLM picks or judges anything. People mark the takes the rules got wrong.

## The rules

- **No games here, ever.** No ROMs, disk or tape images, BIOS files or
  decryption keys in this repository, masters or any pressing. No links to them and no instructions for getting them. Run it on
  games you own.
- **The tests use homebrew.** The test ROMs in `tests/roms/` are freely
  licensed homebrew games, each kept with its licence and, for GPL games,
  its source.
- **No encrypted systems.** Nothing whose games need the console's keys
  (Switch, 3DS, Wii U, PS3 and the like), and nothing from the current
  console generation. This is about game history.
- **No cores ship.** Picture Disc publishes frames, never cores. Each GPL
  core it uses (gambatte, fceumm, VICE and others) is pinned to one commit
  and built on the machine that captures, and whoever runs captures is
  responsible for the cores, any system ROMs inside them and the games.
  Cores that forbid commercial use (Snes9x, Genesis Plus GX, PicoDrive) are
  never pinned or built here. See [docs/setup.md](docs/setup.md).
- **Only verified dumps.** A frame is published only when its dump is in a
  public dump list (No-Intro, Redump, TOSEC, MAME, libretro's homebrew
  list, and for DOS games libretro's DOS list, which names a game's main
  program). The index says which.
- **Frames live apart from the code.** Nothing Picture Disc makes goes into
  this repository, so a takedown on pictures can't take down the code. The
  frames reach the public only inside a Liner Notes pressing, beside a
  game's history.
- **Fair use only:** for criticism, review, news reporting or teaching,
  never for commercial use. Every frame carries its credit: captured by
  Picture Disc from a verified dump; the game belongs to its publisher.
  Picture Disc claims no rights in the pictures.
- **Takedowns are honoured.** A frame taken down stays out for good, even
  when its game is captured again. Ask with an issue on
  [Deep-Cuts/pressings](https://github.com/Deep-Cuts/pressings) or at the
  address on the [Deep-Cuts organization page](https://github.com/Deep-Cuts).

## Reporting a bad frame

Open an "A frame is wrong" issue on
[Deep-Cuts/pressings](https://github.com/Deep-Cuts/pressings) with the
dump's sha1, the take and what's wrong. Pull requests aren't taken: issues are read, checked and
turned into a line in the verdict list by hand, with the issue number as
your credit.

## Licence

The code is MIT; see [LICENSE](LICENSE). The cores it builds keep their own
licences. The games, and every picture of them, belong to their publishers.
