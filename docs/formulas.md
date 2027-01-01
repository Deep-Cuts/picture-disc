# Capture formulas

Anyone with the same dumps should be able to make the same pictures. A formula is the data that
does it: for one dump, the runs from power-on that make each published take, replayed by the public
cores (`cores/cores.toml`) with nothing else. Every way Picture Disc gets a picture ends up as one,
whether the walk found it, a player scripted it by hand or a search hit on it.

## The format

`<work>/formulas/<system>/<sha1>.json` (formula.rs), format 1:

```json
{
 "formula": 1,
 "system": "zx",
 "sha1": "<the dump's sha1>",
 "day": "2026-12-24",
 "runs": [
  {
   "found": "search:cursor",
   "core": "fuse",
   "core_commit": "<the pin>",
   "script": {"controls": "cursor", "options": {"fuse_machine": "Spectrum 48K"}, "inputs": [[900, "k:8", 6]]},
   "disks": ["<sha1>", "<sha1>"],
   "takes": [{"kind": "snap", "take": "0123456789abcdef", "frame": 4210}]
  }
 ]
}
```

- `script` is a script as `batch` and `capture` read it (run/script.rs) with its options cut to the
  ones that change what happens: machine model, ROM region, drive settings, tape loading and
  joystick port, and every option the run's script set (a recipe lists those in `script_options`;
  Night Driver replayed as other pictures without its `stella2014_mix_frames`, 2026-12-29).
  `controls` names a scheme (below). `inputs` are `[frame, buttons, hold]`.
- `disks` are the dump's other disks or tape sides, the dump first. Disks go in the drive as a
  playlist; tapes are joined into one (a TZX after its first loses its header).
- `bios` is each BIOS file the run was made with and its sha256. A take that drifts where one of
  them is missing or different has them named in the report's `missing_bios` and beside its
  `formulas replay` line: Fuse without the Pentagon's ROMs leaves a Pentagon snapshot at BASIC.
- `takes` are the pictures to keep, by frame, and the take id each must come out as. A take whose
  id differs is left out and named in the report's `drifted`; `formulas replay` also writes
  `<out>/<system>/<sha1>.json`, what each such take's frame gives now.
- `found` says how the run was made: `walk`, `script`, `boot` or `search:<variant>`.

A formula holds no images, only sha1s, presses and settings, so it can be published. `publish` puts
the published takes' formulas in masters' `formulas/<system>/`.

On the Amiga and CDTV a take is the frame a run from power-on draws with no saved or restored
state, in the capture as in the replay (docs/amiga.md). `formulas straighten --system amiga --out
DIR` remakes older formulas that way, with each changed take's picture; `--avoid` names pictures
not to pick again.

## Control schemes

| System | Name | What it does |
| --- | --- | --- |
| c64 | `joystick1` | the pad in joystick port 1 (`vice_joyport`), not the usual port 2 |
| c64 | `keys` | the pad's directions as Z, X, : and /, its fire as space and Return, for games that read keys (Zalaga) |
| zx | `cursor` | pad as the cursor keys 5 to 8 and 0; a menu's cursor choice is preferred |
| zx | `sinclair1` | pad as Sinclair 1 (6 to 0); a menu's Sinclair choice is preferred |
| zx | `keys` | pad as O, P, Q, A and space or M; a menu's keyboard choice is preferred |

Without a scheme a ZX game gets the Kempston joystick and a C64 game port 2.

## Making and replaying them

```sh
# from the marks: each ok or best take's recipe, one run per recipe
picture-disc formulas export --work W --also <other work folders>
# make them again from power-on and say which came out the same
picture-disc formulas replay --work W --system zx --out /tmp/replay --cores C \
  --hashes W/hashes.jsonl --under /volumes/roms/=/mnt/pd-roms/
```

A take merged into the live report from a hand script or a retitle round carries its own recipe
there (`take["recipe"]`), and that one is used. Older merges didn't, so for a take without one
`--also`'s work folders are read first, then the live report.

A sample replayed on 2026-12-24 gave 213 of 214 C64 takes and 296 of 314 ZX ones. Every ZX miss
was from a `.sna` or `.z80` snapshot, where the same screen came out with small moving details
elsewhere (a star field's twinkle), so it has another take id.

`batch` reads a dump's formula when there is one: it makes the formula's takes instead of walking,
and takes the dump again when the formula is newer than its report. `dev more` starts from the
formula's run for its seed take, and each take it adds carries that run's recipe (its options,
joystick port or machine), not the report's, with its own line's presses. `dev more --near` also keeps a frame of play that differs
only a little from the ones kept (a moved piece or sprite), for games with one screen of play.

`dev more --roam` is for games where two long runs end on a game over, a score table or a menu:
it plays 12 attempts of 3 to 20 s from the seed, each a different random walk (a few on another
joystick or key set), and keeps frames close to the seed's screen (no more than 35% of the grid
apart), the attempts with the fewest pictures first. In a pilot of 60 Spectrum and C64 games that
`--near` had left short, 42 reached four before the vision pass (2026-12-31). Ask for more than
needed (`--want 6`) to give that pass something to turn down. The attempts follow from the takes a
report has, so a game that gained none presses the same again unless `--seed` changes.

## The search

Games short of pictures are tried every way a walk doesn't try by itself, with no agent:

```sh
picture-disc search --work W --system c64 --out STAGE --only sha1s.txt --cores C --hashes ... --jobs 10
picture-disc search --work W --system c64 --out STAGE --apply
```

In order, until it has a title (if the game lacks one) and three new gameplay pictures, or one that
fills the game's four:

- c64: port 1, NTSC, a C64C, a true 1541 (disks), the other disks.
- zx: cursor, Sinclair 1 and keys controls, a 128K, a +2A (tapes), a +3 (+3 disks), a Pentagon
  (TR-DOS disks), loading at tape speed, the other tape sides.

Each is a walk from power-on judged by the usual rules (rendering, text, crack intro, live input),
and only pictures at least `takes::VARIETY` from every picture the game has count. On the C64 the
screen inside the border is what is compared, a few rows up and down and in either picture's shades,
since a C64C and an NTSC machine draw the same screen in other colours (and the walk knows their
BASIC screens as the machine's own). They are staged
with their recipes; `--apply` adds them to the reports, unmarked, keeping each earlier report under
`STAGE/before`, and writes the dump's formula. A search that stops is run again and skips what
`STAGE/search-<system>.tsv` has. Picking from what it found is then the agents' job (or a person's),
and `formulas export` writes the final formula from the marks.

### Pad games

A console or handheld game (every system with a pad policy that is searched, `System.search`) has
one variant for each way of pressing through from power-on (pick/advance.rs). A way presses only
Start and the buttons that accept, in a fixed rhythm for 180 s: never a direction (but for `down`), B where B goes back, or Select, so a name entry isn't typed into and an options
screen isn't toggled round.

| Way | Presses, over and over | Frames apart | For |
| --- | --- | --- | --- |
| `mash` | Start, confirm, confirm | 40 | name entry (Start jumps to END), pages, selects |
| `accept` | Start, A, A (SNES, PlayStation, Mega Drive's C) | 40 | games where the confirm button goes back |
| `start` | Start | 90 | menus where either button changes an option or goes back |
| `confirm` | confirm | 30 | games where Start opens the options |
| `keys` | the keys 1, 0, Return, Space, N | 60 | MSX text menus |
| `caps` | Caps Lock once, then those keys and Y, J, K, G | 60 | MSX menus that compare against capitals |
| `answers` | 1, Return, K, Space, T, Return, 2, 0, Space | 90 | questions asked one after another (keyboard or joystick) |
| `pedal` | Start, R2, R2, then R2 held through the play that follows | 40 | arcade driving cabinets, which choose with the pedal (the Dreamcast, Triforce and 3D boards only) |
| `long` | Start, confirm, R2, confirm, pressed for nine minutes, then R2 held through the play | 40 | boards that ask for a card or teach for minutes first |
| `calibrate` | both ends of the wheel and pedals, Start, R2, then R2 held through the play | 90 | driving cabinets that calibrate at power on (Triforce) |
| `camera` | the test switch and the item button at power on, then Start, confirm, R2 | 90 | Mario Kart Arcade GP, which stops at a camera error (Triforce) |
| `patient` | Start, confirm, for seven minutes | 200 | CD games that load between pages and eat a quick rhythm |
| `down` | Start, Down, confirm, confirm, confirm, for seven minutes | 120 | a menu whose first item is a demo, a tutorial or a film |
| `talk` | Start once, then confirm, for nine minutes | 100 | long openings of talk and cutscenes, where a later Start pauses |
| `roam` | Start once, then confirm for four minutes, then the pad roams for seven | 100 | games no fork takes for play: pitches, reels, boards, rooms to walk |
| `roam-down` | confirm, Down, confirm, Start for four minutes, then the pad roams | 90 | the same, where the first menu item is not the game |

"confirm" is the system's own confirm button (`System.confirm_button`), `accept` the other one
where the pad has one (`System.accept_button`). Every five seconds the screen is asked whether it
plays (the same question a search asks: does a held direction go on moving something), and from one
that does the pad policy plays 30 s. The takes must answer the pad as play does, pages of words are
turned down, and the rest is the usual rules.

The two `roam` ways are the exception. From frame 15,000 they hold a direction each second and tap the
confirm and accept buttons, and the way's own line is looked through for takes too: its frames need
only differ from the ones with nothing pressed, not answer the pad as play does. They come last, and
more of what they give is menus, so look before marking.

On a machine that takes coins, every Start of a way has a coin ahead of it.

A way's presses are all there is to replay: a take's formula is the script of the inputs that led to
it, the way's up to where play was found and the policy's after. Nothing reads the way's name.

A menu over a moving background can pass for play, so one way's pictures are never enough: the next
way is tried until two have given new ones and there are enough of them. No title is looked for. Menus
still come through beside the play, so look at the staged pictures before marking any.

Measured on ten games of each system that had no gameplay (2026-12-24), looking at every picture:
real play for 6 GBA, 4 Mega Drive, 3 SNES and no Nintendo 64 games. On Nintendo 64 the ways did reach
races and matches, but its picture is dithered afresh every frame, which the rules took for a transition
([n64.md](n64.md), fixed 2026-12-25).

## Complete games

Some games have less to show than a title and four gameplay pictures: a single screen, one level.
`<work>/complete.tsv` (`system, sha1, gameplay count, why, day`) says a dump's every distinct screen
is captured. Batches play no other copy of its game, `dev more` and the search skip it, the gallery
and board count it finished once marked, and `publish` writes it to masters' `complete/<system>.tsv`
so a scraper knows fewer than four is all there is.

## Excluded games

Some games are not part of the collection at all (sexual games built around minors or non-consent).
`crates/disc/src/excluded.tsv`, and `<work>/excluded.tsv` for one folder's own (`system, sha1, day,
reason`, no images), list them: nothing boots them, no batch, search or formula touches them, and
`publish` writes nothing of them.
