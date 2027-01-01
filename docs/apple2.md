# The Apple II

Added 2026-12-23 with the other systems the review board had listed as not
started. This note keeps how an Apple II game runs and what the first games
showed.

## How an Apple II game runs

- **AppleWin at its pin** (GPL-2.0-or-later), its libretro frontend. It
  carries the Apple II's own ROMs inside the core, as VICE carries the C64's,
  so no BIOS is needed. (GSplus, which the RG40XXV runs, wants the IIgs ROM
  instead.) Built with CMake, networking off, so it needs neither libslirp nor
  libpcap; its resources take a font from the imgui submodule, which the
  pin's `configure` fetches alone, and `xxd` turns them into source.
- **An enhanced Apple //e** (`applewin_machine`), which runs the Apple II and
  II Plus's games as well.
- **A game is a folder** of rime's `apple2` library, or a disk on its own
  there, played by game (`BY_GAME=1`, docs/batches.md). A game's other disks
  ("Side B", "Disk 2 of 3") are in the playlist and the second drive
  (`applewin_floppy_multidrive`).
- **The pad is the keys a game waits on**: Start is Return, Select Space,
  X Y and Y N; A and B are the joystick's buttons. AppleWin needs more than
  the default 768 MB of address space (`memory_mb` 1536): it aborted on an
  allocation at 768.
- **Takes are made again from power-on** (`System.replayed`): AppleWin's states leave out the
  speed feedback from its sound buffer, so a run restored from one can drift by a few cycles a
  frame (2 of 5 roam takes of Times of Lore, 2026-12-31).
- **4:3** (`aspect`).

## The first games (2026-12-23)

Five games from rime's library on the desktop: Choplifter, Karateka, Lode
Runner, 221B Baker Street (two sides) and Prince of Persia (three disks).
Every one gave a title; two gave gameplay the pickers took (Lode Runner's
play was taken as more titles). A cracked disk's intro is often what is kept
as its title (Karateka's "Racketeers present" beside the real one). A dump
took a median 64 s of CPU, 1.1 GB at most.

## The walk (2026-12-24)

The first pass of the library (1,569 dumps) left about 1,000 without
gameplay: most games wait on a key before anything happens, and the pad
policy only knows Return, Space, Y, N and the joystick. Apple II dumps are now
walked as the C64's are (`walk_of`), and what the walk leaves without play is
searched (`explore`, pick/explore.rs).

- **Reading the screen** (walk/apple.rs): text page 1 or 2 of main RAM
  ($400, $800), or 80 columns with the even columns in auxiliary RAM, which
  AppleWin shares only through its memory maps (`Core::keep_maps`). Which page
  is shown, and whether text is shown at all, sit in soft switches that are not
  in RAM, so each row of each layout is held against the frame: spaces must be
  bare cells and each character must draw the same way wherever it stands. The
  words under a graphics screen are read and the picture above them is not.
- **Text a game draws in its own graphics is not read** (many cracked menus,
  such as Beautiful Boot's, use a hi-res font of their own). The walk's list of
  keys and the search's still try letters, digits, Space and Return there, A
  first: Beautiful Boot takes its letters only until Space turns it to asking
  for a drive.
- **What it answers**: Y/N (N first when yes would read saved data from a
  disk that is not there), Return, Space and any key, Escape, "A through D"
  and "1 or 2" menus, numbered lines, name entry, and LOOK, N and I at an
  adventure's prompt. A catalog is run: a menu program's letters pressed
  alone (after R where the menu is "R(UN"), or at BASIC's prompt `RUN`, `BRUN`
  or `-NAME` typed for up to three programs, as is a command the screen says to
  type, passing over HELLO, DOS's tools and text files. A bare `]` asks for
  `CATALOG`. A typed command is never typed twice in a walk.
- **Keys during play**: besides the joystick, the arrows, J and K, A and Z, and
  I and M are tried as pairs, and count only when what they changed goes on
  changing after the key is up (AppleWin does not repeat a held key).
- **Typing by hand**: a plain letter reaches AppleWin in upper case. `mod:ctrl` or
  `mod:shift` held on the same frame as a key sends it with that modifier (Ctrl-C
  drops some disk menus to BASIC; Shift with a letter gives lower case). `k:ctrl`
  and `k:shift` are only keys, and AppleWin takes no modifier from them. The shifted
  symbols are their own keys: `k:plus`, `k:asterisk`, `k:colon`, `k:question`.
- **Screens with nothing to capture**: BASIC's or the monitor's prompt, and a
  disk that says it will not start, are rejected as the machine's own.
- **Flashing cursors can cost a take**: AppleWin counts frames for its flash in
  a variable it leaves out of save states, so a screen with a flashing cursor,
  rendered again from a state, may show the other phase and be turned down as
  `unstable`. A core patch that saves the counter would fix it.


## Disks that save, and Eamon (2026-12-30)

- **The floppies are writable** (`applewin_floppy_write_protect`): games that save a
  character before play stopped with `WRITE PROTECTED`. The core is handed a copy.
- **An Eamon adventure disk starts only from the master disk.** A file named `Eamon ...`
  beside a `(master disk)` one is captured with the playlist adventure, master and the
  script `eamon.json`: put the master in drive 1 (`d:2`), register a character, go on the
  adventure, put the adventure back (`d:1`), then walk about.

## Searching and multi-disk games (2026-12-31)

- `picture-disc search` tries Apple II games by the pad's ways, by keys (`keys`, `caps`, and
  `numbers` for menus drawn in graphics), on an Apple II Plus, and with the other sides in.
- A later disk or side of a game is counted as part of it, as on the Amiga
  (`games::later_disks`).
