# Arcade

Added 2026-12-26. This note keeps how an arcade game runs, why this way, and what the first runs
showed.

## How an arcade game runs

- **Current MAME's libretro core** (libretro/mame, MAME 0.289, pinned in `cores/cores.toml`).
  MAME as a whole is GPL-2.0-or-later (its `COPYING` and README; most source files are
  BSD-3-Clause), which allows commercial use. The cores that load the library's sets as they are
  (mame2003, mame2003-plus, FinalBurn Neo for the `fba` folder) forbid it, so none is pinned here
  (design section 5).
- **Built for the drivers in the library only** (`SOURCES=`, the list a patch adds,
  `cores/patches/mame/`): 901 of MAME's 3,349 driver files, not a full build. A set
  of a driver outside the list is not found by the core: `arcade sets` warns of one, and its source
  file is added to the list and the core repinned.
- **The library's sets are of older MAMEs** (0.78 in `mame-libretro`, 0.270 in `mame`, the MAME
  Champion Collection), and current MAME asks for its own. `picture-disc arcade
  sets` rebuilds each one from the same ROMs:
  - What a set holds comes from the release's own `-listxml` (`mame0289lx.zip`, pinned by
    sha256), every ROM found by CRC-32 and size in any zip of the folders named, and checked
    against MAME's SHA-1.
  - One zip holds everything a game needs: its ROMs, its default BIOS's and its devices'. MAME
    looks for a device's ROMs in the game's own zip too. The zips are stored and sorted, so the
    same ROMs give the same bytes, and a dump's sha1 (the built zip's) is stable.
  - A set that can't be built whole tries its family: another version of the same game that can
    be, and whose ROMs are at least half in the library's zip. The library's `1942.zip` is
    current MAME's `1942a`; the current `1942` wants dumps nobody had then.
  - **Logic chips get zeros.** A programmable logic chip's fuse map (a `plds` region) is kept by
    MAME for the record and never read, and most were dumped after 0.78. A set short only of those
    is built with zeros in their place; `arcade-sets.tsv` counts them. Nothing else is ever made
    up: a PROM, a microcontroller or an EEPROM's factory contents missing means no set.
  - **Disk images (CHDs)** lie in a folder of the set's name beside its zip, in the old folders
    and the new. Each is found by the SHA-1 in its header, else by its name in the set's, the
    machine's or its parent's folder (a version 3 CHD's SHA-1 is of its data alone, and MAME runs a
    disk dumped again since with a warning). They are too big to copy: the built set gets
    `<machine>/<disk>.chd` links beside its zip, the capture links that folder beside the zip it
    loads, and the zip holds `disks.sha1`, so games whose ROMs are all their board's don't build
    the same zip.
  - **A later library is added with `--then`**, never as one more folder: its sets, and those the
    folders before it left short, are built with every folder's ROMs, and what was built before
    stays byte for byte the same dump. Given together, a sharper set would replace 274 dumps that
    already had pictures and formulas.
  - The converted sets are never kept: a place builds them into its checkout for a chunk and
    removes them after (`scripts/library-run`).
- **It also writes** into the work folder: `games/arcade.tsv` (a game is a parent and its
  versions, for `batch --by-game`), `rotate.tsv` for vertical games (the frames stay as the board
  drew them, as the other turned systems do), `reasons.tsv` for each set not built
  (`missing-roms`, `missing-media` for a CHD no folder has, `not-a-game` for BIOS sets,
  mechanical machines and gambling boards) and `arcade-sets.tsv`, a line for every library set.
- **Neo Geo sets are the neogeo system's** ([neogeo.md](neogeo.md)): skipped here.
- **A coin before each Start** (`System.coin`): the rules' own Starts press Select, MAME's coin,
  30 frames earlier. Recorded presses hold both, so a replay needs no rule. B is button 1, A
  button 2.
- **No warning screens:** MAME's libretro build shows none.
- **Takes are made again from power-on** (`System.replayed`, `formula::rebase`): MAME's save
  states don't come back exactly, so a screen the search reached through them differs a little from
  the same presses played straight, and its formula would not give it. After a capture each line is
  run again from power-on and those pictures are the ones kept, for about a quarter more CPU.

A set may take 32 GB of address space (`System.memory_mb`, a limit on addresses, not on memory
used). At 3 GB, 2026-12-28, about 20 late 2D, 3D and disk boards died on a failed allocation (pop'n
music, Street Fighter III, NBA ShowTime among them), and at 8 GB Cave's and CPS3's still did. It
shows as `child ended by SIGABRT` with `memory allocation of N bytes failed` in the report's `stderr`.

## Boards the rules can't start (2026-12-29)

- **Williams boards** (Defender, Robotron, Joust and the rest) boot with blank battery RAM, restore
  their factory settings and wait. A script that resets the machine (`k:f3` at frame 1200) and then
  coins up, starts and plays gets their pictures. Judge Dredd asks for Start to restore its
  defaults the same way.
- **DECO cassette games** and Fax count down or load for about 5 minutes: `capture --seconds 480`
  reaches their play.

- **Mahjong boards** take no joystick: the panel is keys A to N, one a tile, which also choose the
  opponent (`A~E`). `search`'s arcade way `mahjong` coins up, starts and presses each key in turn;
  Hana no Momoko gumi and Satsujin Jiken showed only title and story without it (2027-01-01).

## Installs that take play time (2026-12-29)

A script redoes each of these from power-on, so nothing saved from one run is needed. The core
keeps flash and battery RAM across `k:f3` (reset), and the test switch is `k:f2`.

- **CPS3** (Street Fighter III, 2nd Impact, Red Earth) writes its CD into flash for 13 to 20
  minutes of play before the game starts. It runs about 12 times faster than real time.
- **Konami System 573** (Dance Dance Revolution, Dancing Stage, Salaryman Champ, GuitarFreaks):
  `k:f2` starts the install, `k:f2` again once it says it is complete (3 to 7 minutes), then
  `k:f3`. GuitarFreaks needs only the first `k:f2` and the reset. Dark Horse Legend and pop'n
  music 6 and 8 need no press, only time.
- **Fisherman's Bait Marlin Challenge**: `k:f2` twice, then `k:f3` after the install.
- **Operator screens**: Thrill Drive takes one `k:f2`. NBA Play By Play takes two, then game mode
  in the menu. Gradius IV takes one, saves both clock screens (down to "save and exit", start,
  left for yes) and picks game mode.
- **Still not played:** Dancing Stage featuring Dreams Come True asks for its security cassette.
  The pop'n and ParaParaParadise test menu (B up, A down, start confirms) initialises the sound
  flash and reaches the title, and ParaParaParadise stays on it.

A script whose `seconds` covers such a run lets `batch` take it again.

## Running it

```
picture-disc cores build mame                      # about 25 minutes; python3 too
picture-disc arcade sets $LIB/mame-libretro $LIB/fba --then $LIB/mame \
  --roms $BIOS/bios-retrobios --roms $LIB/neogeo --out sets
picture-disc batch sets --system arcade --by-game
```

On a place: `BY_GAME=1 scripts/library-run arcade`. The image builds MAME in a stage of its own
(`docker/yard.Dockerfile`), which only a new pin or patch builds again; `cores adopt` writes the
record for it.

## What the first runs showed

The library holds 2,290 arcade sets outside Neo Geo (`mame-libretro` and `fba`).

| Sets | Count |
| --- | --- |
| Built for MAME 0.289 (1,513 games) | 1,526 (67%), 135 of them with zeroed logic chips |
| `missing-roms` | 702 |
| `missing-media` (a CHD) | 25 |
| `not-a-game` (13 BIOS, 22 gambling, 2 mechanical) | 37 |

By CRC-32 alone, before the family fallback and the logic chips, 1,204 of 2,258 sets matched whole.

A sample of 50 library sets (48 outside Neo Geo) built 29, and 28 of them ran unattended: 20 got a
title and 4 gameplay pictures, 8 fewer (light guns and steering wheels among them), and one hit
the CPU limit. CPU a set was 58 s at the median, 295 s at the 90th percentile and 659 s at most;
peak memory 1.2 GB.

The whole library, on 2026-12-26 and 27:

| Games (1,513) | Count |
| --- | --- |
| A title and 4 gameplay pictures, with a formula | 1,452 |
| Held under the content rules, waiting on a decision | 56 |
| The core can't show it (`core`: BeatHead aborts, Double Dribble stays black) | 2 |
| Nothing more to show without nudity | 3 |

Unattended capture on hoarfrost (10 jobs) did about 200 games an hour, 140 s of CPU a game, and
kept about 9 takes a dump. The pictures were then picked from contact sheets, and hand
play (docs/hand.md) finished 175 games that stayed short. What hand play most often had to get
past: settings or back-up-error screens (`k:f3*10` resets), mahjong boards' own keys, and games
whose attract loop shows the title only late.

`formulas replay` over all 1,454 formulas gave every picture for 1,453 (7,263 of 7,267 takes).
Tekken 3's fights differ from one run to the next, so only its title comes out again. Screens that
show the board's clock (quizzes) never replay: take the ones around them.

Four sets were refused at first because their drivers were missing from the build list, which is why
`arcade sets` now warns.

With the MAME Champion Collection added (`--then`, 3,298 sets and 164 CHDs, 2026-12-28), 3,621
sets build, 3,208 games, and every one of the earlier 1,526 sets comes out byte for byte as before.
Of the 702 `missing-roms` sets 593 now build and 24 more have another version of their game; of the
25 `missing-media` sets 14 build. 110 built sets have CHDs. 251 driver files were added. The
collection's `osman.zip`, `trog.zip` and `nbahangt.zip` are broken (they end in zeros).

- **cv1k's blitter** is in `cv1k_v_blit0.cpp` to `blit8.cpp`, which no header names, so `SOURCES=`
  lists them. Without them the core built and then didn't load; the image build now stops on an
  undefined symbol.
- Of 6 sets with CHDs captured with the new core, 5 got pictures (Killer Instinct, its sequel,
  CarnEvil, Firefox, a Dance Dance Revolution Kids); `area51mx` aborts.
