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


GAMBATTE = {
    "gambatte_gb_colorization": "disabled",
    "gambatte_gb_hwmode": "Auto",        # the cartridge header decides GB or GBC
    "gambatte_gb_bootloader": "disabled",  # no boot ROM, ever: the frames can't depend on one
}

SYSTEMS: dict[str, System] = {s.id: s for s in (
    System("gb", "Game Boy", "gambatte", (".gb",), GAMBATTE, greys=True, lists=("Nintendo - Game Boy",)),
    System("gbc", "Game Boy Color", "gambatte", (".gbc",), GAMBATTE, lists=("Nintendo - Game Boy Color",)),
    System("nes", "NES", "fceumm", (".nes",), {
        # 256x240 with overscan kept, as libretro-thumbnails' NES pictures.
        "fceumm_overscan_v_top": "0",
        "fceumm_overscan_v_bottom": "0",
        "fceumm_palette": "default",
    }, lists=("Nintendo - Nintendo Entertainment System",)),
    System("c64", "Commodore 64", "vice_x64sc", (".prg", ".p00", ".t64", ".tap", ".d64", ".crt"), {
        "vice_c64_model": "C64 PAL auto",
        "vice_autostart": "enabled",
        "vice_drive_true_emulation": "disabled",  # kernal traps: loads fast and the same every run
        "vice_crop": "disabled",                  # keep the border, as C64 snaps usually do
    }, lists=("Commodore - 64",),
        # Two minutes: a walk waits out the load, then presses through intros and menus (the
        # hand-run walks of 59 games ran this long, 2026-12-15).
        seconds=120.0),
)}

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


def by_extension(name: str) -> System | None:
    """The system a file name's extension belongs to, or None."""
    dot = name.rfind(".")
    if dot < 0:
        return None
    ext = name[dot:].lower()
    for s in SYSTEMS.values():
        if ext in s.extensions:
            return s
    return None


def extensions() -> set[str]:
    return {e for s in SYSTEMS.values() for e in s.extensions}
