"""The systems Picture Disc captures, the core each one runs, and the ones it never will.

A system id is short and neutral (`gb`, `nes`), never a trademark. Each
system names its libretro core by the core's file stem, the extensions its
dumps use, and the core options pinned so the frames match
libretro-thumbnails' own pictures (docs/design.md section 4). The first
value a core lists for an option is its default; a pinned value overrides
it, and both end up in the recipe.
"""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass(frozen=True)
class System:
    id: str
    name: str
    core: str                      # file stem: <core>_libretro.so
    extensions: tuple[str, ...]    # lower case, with the dot
    options: dict[str, str] = field(default_factory=dict)
    greys: bool = False            # original Game Boy: snap the core's greys to libretro's
    lists: tuple[str, ...] = ()    # its DATs in libretro-database's metadat/<list>/ (lists.py)
    seconds: float = 40.0          # how long a capture runs when not told (run.BOOT_SECONDS)
    pads: tuple[int, ...] = (0,)   # the ports the pad answers on (core.Core)
    wiring: dict[str, tuple[str, ...]] = field(default_factory=dict)  # keys held with a pad button
    plain_name: bool = False       # the core sees the dump as game.<ext>, so a file name can't change frames
    font: str = "glyphs"           # the text check: any font's glyphs (frames.text_page), "rom" (zx.font_text) or "dos" (dos.letters)
    tapes: bool = False            # a tape's loading screen is a title (zx.Watch)
    inner: tuple[int, int] | None = None  # the measures read this much of the frame's middle, not its border
    cells: int = 0                 # blank is read by these square cells, not pixels (frames.empty_cells)
    waits: bool = False            # play may hold still waiting for a key (probe.first_play's still)
    boot_state: bool = True        # a state saved before the first frame restores; else samples wait for one
    content: str | None = None     # the name the core is told the dump has, when it is always one (dos.py's zip)
    halve: int = 0                 # frames this wide or wider are measured at half size (frames.step)
    titles_left: bool = False      # every screen a press left before play is a title to look at (probe.screens_left)
    revive: float = 0.0            # seconds a reset may run before a state restores again (core.Core.restore)
    reload: bool = False           # restore each state as soon as it is saved (core.Core.reload)
    settle: float = 0.0            # seconds after a press its effect is measured, when longer than probe.AFTER (pick.Session.effect)
    pokes: tuple[tuple[str, str], ...] = (("right", "left"),)  # the pairs a poke holds, each buttons joined by + (pick.Session.poke)
    goes_on: tuple[tuple[str, str], ...] = ()  # pairs of those that answer only when what they changed goes on changing (pick.Session._goes_on)
    poke_presses: bool = False     # a poke keeps the line's own presses other than the directions
    poke_longer: bool = False      # a still screen no pair answered is poked again, held a second longer (pick.Session.poke)
    clock: str = ""                # the day the core's host clock starts at, midnight UTC (core.Core.clock)
    programs_dat: str = ""         # libretro-database's dat/<it>.dat names its programs by CRC32 and size (lists.programs)
    joystick: int = 0              # the device plugged into port 1 for a game that needs a joystick (a script's "joystick")
    clicks: tuple[tuple[int, int], ...] = ()  # two spots near the mouse pointer a poke clicks, when no pair answered (pick.Session.poke)
    files: dict[str, str] = field(default_factory=dict)  # written into the core's folder before it loads
    border: int = 0                # pixels of border each side of the frame, where a crack intro's raster bars show (frames.bars)
    twice: bool = False            # a walk or script is run again from power-on in a fresh process, to check its takes (run.again)
    alternates: tuple[str, ...] = ()  # other cores it runs only when named (capture and batch --core)


def core_for(system: System, core: str | None = None) -> str:
    """The core a dump of this system runs: `core` when the system runs it as an alternate
    (System.alternates), else its own."""
    return core if core is not None and core in system.alternates else system.core


GAMBATTE = {
    "gambatte_gb_colorization": "disabled",
    "gambatte_gb_hwmode": "Auto",        # the cartridge header decides GB or GBC
    "gambatte_gb_bootloader": "disabled",  # no boot ROM, ever: the frames can't depend on one
}

# VICE leaves some things to chance on every boot: random bits in the RAM it powers on
# with, a random delay before it autostarts, and the 1541's speed wobbling at random. The
# same dump then ran differently from run to run, and on a true 1541 HesGames' loads hung
# in 2 captures of 4 (2026-12-15), so these are turned off. A vicerc in the core's folder
# sets them; there are no core options for them.
VICE_RANDOM = """RAMInitRandomChance=0
RAMInitStartRandom=0
RAMInitRepeatRandom=0
AutostartDelayRandom=0
Drive8WobbleFrequency=0
Drive8WobbleAmplitude=0
"""
# x64sc reads its section, x64 (the fast C64, an alternate core) the other.
VICERC = "[C64SC]\n" + VICE_RANDOM + "\n[C64]\n" + VICE_RANDOM

SYSTEMS: dict[str, System] = {s.id: s for s in (
    # Each Game Boy looks in the other's list too: a cart made for both is listed once, and
    # a library may file it under either (rime's gbc folder holds Pokemon Yellow, a Game Boy
    # cart with colours that No-Intro lists under Game Boy, as a .gbc, 2026-12-17).
    # 75 s, not 40: an intro Start skips may run past 40 s before the title shows by itself
    # (Pokemon Crystal's at 55 s, Link's Awakening's at 55), and the probe takes the title
    # the boot reaches, not the intro screen Start was held on (docs/gb.md, 2026-12-17).
    System("gb", "Game Boy", "gambatte", (".gb",), GAMBATTE, greys=True, seconds=75.0,
           lists=("Nintendo - Game Boy", "Nintendo - Game Boy Color")),
    System("gbc", "Game Boy Color", "gambatte", (".gbc",), GAMBATTE, seconds=75.0,
           lists=("Nintendo - Game Boy Color", "Nintendo - Game Boy")),
    System("nes", "NES", "fceumm", (".nes",), {
        # 256x240 with overscan kept, as libretro-thumbnails' NES pictures.
        "fceumm_overscan_v_top": "0",
        "fceumm_overscan_v_bottom": "0",
        "fceumm_palette": "default",
    }, lists=("Nintendo - Nintendo Entertainment System",)),
    # vice_x64, VICE's fast C64, runs a dump only when named (--core vice_x64): it isn't cycle
    # exact, so some loads and screens time otherwise (docs/c64.md, "Speed").
    System("c64", "Commodore 64", "vice_x64sc", (".prg", ".p00", ".t64", ".tap", ".d64", ".crt"), {
        "vice_c64_model": "C64 PAL auto",
        "vice_autostart": "enabled",
        "vice_drive_true_emulation": "disabled",  # kernal traps: loads fast and the same every run
        "vice_crop": "disabled",                  # keep the border, as C64 snaps usually do
        "vice_read_vicerc": "enabled",            # reads VICERC below
        "vice_gfx_colors": "24bit",               # x64sc's default; x64's is 16-bit, other colours
        # Not pinned: ReSID's sampling. x64sc resamples the sound nobody hears, near a third of
        # its emulation's CPU, but "fast" changed three games' frames (Jetpac, Mr. Cool;
        # docs/c64.md, "Speed"). x64 samples fast by default.
    }, lists=("Commodore - 64",), alternates=("vice_x64",),
        # VICE's 384 by 272 picture has 32 pixels of border left and right of the screen.
        border=32,
        # VICE seeds its random numbers from the host's clock as it starts, and delays every
        # key pressed by up to a frame drawn from them, which no vicerc setting turns off.
        # Pinned, a run after a key press repeats in another process (docs/c64.md).
        clock="1990-01-01",
        # Its states don't hold those random numbers, so a take rendered from one may not
        # be the frame a run from power-on gives: each walk or script is run again to see.
        twice=True,
        # Two minutes: a walk waits out the load, then presses through intros and menus (the
        # hand-run walks of 59 games ran this long, 2026-12-15).
        seconds=120.0, files={"vicerc": VICERC}),
    System("zx", "ZX Spectrum", "fuse", (".tap", ".tzx", ".z80", ".sna", ".szx"), {
        # A 48K, as most of the tapes were made for; a TZX whose hardware block names a
        # 128K, and a 128K snapshot, get a 128K. Tapes load through the ROM's traps, in a
        # few frames; a turbo loader runs in time. The full border, as the machine showed it.
        "fuse_machine": "Spectrum 48K",
        "fuse_auto_machine": "enabled",
        "fuse_auto_load": "enabled",
        "fuse_fast_load": "enabled",
        "fuse_size_border": "full",
        "fuse_palette": "Fuse Standard",
    }, lists=("Sinclair - ZX Spectrum",), seconds=120.0,
        # The pad is a Kempston joystick (Fuse's port 1), and its directions also hold the
        # keys keyboard games use for them (QAOP and WASD), so a poke reaches a game
        # whatever it reads. Not the cursor (port 0) or Sinclair joysticks: they are number
        # keys, and a menu's "skill level 1 to 9" answered a poke as play (Snake, 2026-12-15).
        # Fuse picks a 128K for a tape whose name says "(128K)": the name stays out of it.
        pads=(1,), wiring={"right": ("k:p", "k:d"), "left": ("k:o", "k:a"),
                           "up": ("k:q", "k:w"), "down": ("k:a", "k:s")},
        # A snake ignores Right and Left while it heads right: then Up and Down. Then the
        # number-key joysticks, each on its own, right then left: the cursor keys (8 and 5)
        # and the two Sinclair ports (7 and 6, 2 and 1). 666 reads only those (2026-12-16);
        # a poke on them counts only when holding differs from tapping (pick.Session.poke).
        pokes=(("right", "left"), ("up", "down"), ("k:8", "k:5"), ("k:7", "k:6"), ("k:2", "k:1")),
        # A poke a second back from a frame just after a walk's Enter keeps the Enter, or it
        # compares the menu with itself, or BASIC's prompt typing P with it typing O.
        poke_presses=True,
        # 3D Dungeon reads its keys only now and then: two of its views answered no pair held
        # for a second, so a still screen is poked again for two (2026-12-16).
        poke_longer=True,
        plain_name=True, font="rom", tapes=True,
        # The measures and signatures read the screen inside the border: a third of the
        # frame is border, one colour, and moved a snake's few cells under the motion rule.
        inner=(256, 192), waits=True,
        # Blank by the 8 by 8 attribute cells holding nothing: a menu of a few words on black
        # is 2% ink and was blank by pixels (A World of One-Way's, 2026-12-16).
        cells=8,
        # Fuse's state before its first frame lacks the tape it is about to load, and one
        # saved while the traps load it lacks the rest: restored, they run another way.
        boot_state=False),
    System("dos", "DOS", "dosbox_pure", (".dosz",), {
        # A fixed speed, so the frames don't hang on how fast the machine running them is
        # (the core's "auto" measures it): a 486 at 66 MHz, quick enough for the 1990s'
        # games and slow enough for most of the 1980s'. A script pins another for a game
        # that wants it. The normal CPU core, not the recompiler, for the same reason.
        "dosbox_pure_cycles": "26800",
        "dosbox_pure_cpu_core": "normal",
        "dosbox_pure_cpu_type": "auto",
        "dosbox_pure_machine": "svga",
        "dosbox_pure_memory_size": "16",
        # The pad is the core's generic keyboard (arrows, Enter, Space), never a mapping the
        # core picks per game; no on-screen keyboard, no start menu once a game is started.
        "dosbox_pure_auto_mapping": "false",
        "dosbox_pure_on_screen_keyboard": "false",
        "dosbox_pure_menu_time": "99",
        "dosbox_pure_conf": "false",           # dos.start pins "inside" for a game's own dosbox.conf
        "dosbox_pure_savestate": "on",
        "dosbox_pure_force60fps": "false",
        "dosbox_pure_perfstats": "none",
    }, seconds=90.0,
        # The game's files go in as one zip (dos.py), and its hash is its files' (dos.manifest).
        plain_name=True, content="game.dosz", font="dos", waits=True,
        # 640 by 400 text mode is 80 by 25 cells: read at half size, as 320 by 200 graphics
        # are, so the measures cost what they do elsewhere and the two compare.
        halve=640,
        # Up and down too, for a game played only on them (NGE Nibbles' snake), but they
        # move a menu's cursor as well (Mirror Magic's animated menu): they answer only when
        # what they changed goes on changing by itself (goes_on, 2026-12-16).
        pokes=(("right", "left"), ("up", "down")), goes_on=(("up", "down"),), poke_presses=True,
        # A DOS game's title follows setup questions and logos and comes before menus:
        # every screen a press left is looked at as a title, the pages of words turned down.
        titles_left=True,
        # The core saves and restores a state only while a program runs: none from power
        # on, and after a game quits to the prompt, a reset and the game started again.
        boot_state=False, revive=30.0, reload=True,
        # A DOS game reads its next screen from disk and draws it slowly: Mistral Report's
        # menu showed its next page 1.5 s after Return, past probe.AFTER.
        settle=2.5,
        # The machine's real-time clock reads the host's: pinned to the day PDCLOCK.COM sets
        # DOS's date to (dos.CLOCK_DATE), at midnight, as its tick count is.
        clock="1990-01-01",
        # No dump list names a DOS game's files; DOS.dat names its main program (lists.py).
        programs_dat="DOS",
        # A game that needs a joystick gets DOSBox Pure's "Basic joystick 1" on port 1 (its
        # preset 4: the second pad's directions are the stick, b and y its buttons 1 and 2),
        # plugged in before DOS starts, as games look for one only once. Never otherwise: a
        # game that finds a joystick may take it over the keyboard (docs/dos.md).
        joystick=(4 + 1) << 8 | 1,
        # A game played by the mouse answers a click: below the pointer and to its left, then
        # to its right (it starts mid-screen; about a pixel a unit at 320 by 200). Block
        # Drop's falling blocks land there, and its panel is to the right (2026-12-16).
        clicks=((-48, 64), (48, 64))),
)}

# Liner Notes names one system otherwise: Picture Disc's id -> Liner Notes'. Masters (its frames,
# verdicts and takedown log, publish.py) and the folders publish writes use Liner Notes' ids; the
# work folder, reports, recipes and each PNG's credit line keep Picture Disc's.
LINER_NOTES = {"zx": "zxspectrum"}
_OURS = {v: k for k, v in LINER_NOTES.items()}


def liner_notes_id(system: str) -> str:
    """The id Liner Notes and masters give one of these systems."""
    return LINER_NOTES.get(system, system)


def from_liner_notes(system: str) -> str | None:
    """The system Picture Disc captures that Liner Notes' id names, or None."""
    sid = _OURS.get(system, None if system in LINER_NOTES else system)
    return sid if sid in SYSTEMS else None


# Never captured (design, recorded decisions 4 and 9): systems whose games
# are encrypted with the console's keys, and every current-generation
# machine. The ids are only labels for this list and the test that keeps
# them out of SYSTEMS.
EXCLUDED: dict[str, str] = {
    "3ds": "encrypted with console keys",
    "wiiu": "encrypted with console keys",
    "wii": "encrypted; its emulator carries the console's common key",
    "ps3": "encrypted with console keys",
    "ps4": "encrypted with console keys",
    "vita": "encrypted with console keys",
    "x360": "encrypted with console keys",
    "xone": "encrypted with console keys",
    "switch": "encrypted with console keys",
    "switch2": "current generation",
    "ps5": "current generation",
    "xseries": "current generation",
}


# Two machines call their tapes .tap: the C64's hold pulses under this header, the
# Spectrum's hold blocks.
C64_TAPE = (b"C64-TAPE-RAW", b"C16-TAPE-RAW")


def by_extension(name: str, data: bytes | None = None) -> System | None:
    """The system a file name's extension belongs to, or None. A .tap is the C64's when its
    bytes (`data`) start with a C64 tape's header, else the Spectrum's; without the bytes, the C64's."""
    dot = name.rfind(".")
    if dot < 0:
        return None
    ext = name[dot:].lower()
    if ext == ".tap" and data is not None and not data.startswith(C64_TAPE):
        return SYSTEMS["zx"]
    for s in SYSTEMS.values():
        if ext in s.extensions:
            return s
    return None


def extensions() -> set[str]:
    return {e for s in SYSTEMS.values() for e in s.extensions}
