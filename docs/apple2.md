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
- **4:3** (`aspect`).

## The first games (2026-12-23)

Five games from rime's library on the desktop: Choplifter, Karateka, Lode
Runner, 221B Baker Street (two sides) and Prince of Persia (three disks).
Every one gave a title; two gave gameplay the pickers took (Lode Runner's
play was taken as more titles). A cracked disk's intro is often what is kept
as its title (Karateka's "Racketeers present" beside the real one). A dump
took a median 64 s of CPU, 1.1 GB at most.
