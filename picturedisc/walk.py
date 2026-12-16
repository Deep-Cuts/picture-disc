"""The walker: presses its way through a computer game's intros and menus into play.

A computer game (C64 first) waits on keys a pad's Start can't give: space
past a crack intro, fire held long enough to notice, Return after a typed
answer, a number from a menu, F1 or F7, N or Y to a question. The walker tries a short list of
such moves, one at a time, reading the screen between them:

- A dump the core would start wrong is started by hand (Walk.boot): a C64
  disk whose first program can't be loaded, which VICE's LOAD"*",8,1 takes,
  gets autostart turned off and the load of the first program that can be
  typed at READY (c64_boot); a tape image whose first program is a picture or
  an intro before the game gets that program stopped and the game loaded and
  run (t64_boot). The walker doesn't press until that is typed.
- It waits until the program runs: for EARLIEST (the screen is blank while
  the machine resets), then while MACHINE of the screen is in the machine's
  own colours and each of them covers EACH of it (the C64's READY and
  LOADING screen: blue in a light blue border; a game's menu all in that
  blue is not it), or while the border is striped (a Spectrum loading a
  tape: two colours or more, each on STRIPES of the border), up to LATEST.
  A key pressed while a game loads is typed into the keyboard buffer and
  spoils the RUN that starts it, a real 1541 load takes minutes, and Space
  stops a Spectrum's tape (BREAK).
- It presses when the screen has settled (no more than SETTLED of the grid
  changes over a second and over two), or when PATIENCE has gone by since
  the last press with nothing better to go on (a crack intro scrolls for
  ever).
- A press took when, within JUDGE of letting go, the screen came to differ
  from the one before the press in TOOK of the grid or more (on a system
  whose screens are mostly empty, TOOK of the cells showing something on
  either: a Spectrum game's first screen of play, a score and a ship on
  black, changed 5% of a title of stars and a logo; there TOOK more than the
  screen changed by itself in the seconds before, as a menu whose colours
  cycle does), or its text (below) was REWORDED. Then the list starts over from its first move (an N
  or Y that took is tried first again: a trainer asks one question after
  another); when it didn't, the next move is tried.
- It reads the screen's text from the machine's memory (Walk.text: the C64's
  screen RAM, found by matching it to the picture) and answers what it asks
  before going down the list (`prompts`): PRESS a key, F1 TO START, FIRE,
  Y/N, a name, a numbered menu, a START GAME line in a menu. A typed answer
  is its keys one after another, then Return.
- A flat screen (one colour) is waited out for LOADING before pressing: a
  fast loader blanks the screen while it reads the disk.
- It never decides it is in play: it stops after MOST presses. A press in
  play seldom does harm, while calling a moving title play stopped the walk
  on Zone 7's title (2026-12-15); telling the two apart is frame picking's
  job (design section 6).
- It is `stuck` when the program never got going: its last read was the
  machine's own text (READY, a load error), the screen stayed flat for STILL,
  or the picture froze for FROZEN with IGNORED presses made into it. The
  capture walks a stuck disk again with Walk.retry (a true 1541 for the C64).

Every press is recorded as a script input (`run.read_script`'s
[frame, buttons, hold]), so a walk is replayed by its recipe without the
walker. The design's general play policy (play.py, phase 3) is for pads;
this is the per-system keyboard policy it leaves to each computer.
"""

from __future__ import annotations

import re
from collections import deque
from collections.abc import Callable
from dataclasses import dataclass, field, replace

EARLIEST = 3.0   # seconds of the machine's own reset, its screen blank
MACHINE = 0.90   # share of the grid in the machine's own colours while it loads,
EACH = 0.25      # with each of them covering this much of it
STRIPES = 0.10   # a striped border: two colours or more, each on this share of the border
LATEST = 180.0   # seconds after which the walk starts even if that screen never left
SETTLED = 0.08   # a screen changing in no more than this share of the grid is still
TOOK = 0.15      # a press took when the screen then came to differ this much from before it
JUDGE = 3.0      # seconds after letting go that a press has to show it took
PATIENCE = 6.0   # seconds without a still screen before pressing anyway
MOST = 24        # presses at most (a typed answer is one)
SHOWN = 0.95     # share of the screen's cells its text has to match to be read as shown
SAME = 0.90      # share of a screen's repeated characters that have to draw the same,
MOVING = 2       # leaving out at most this many rows that don't (a scroller: moving_rows),
MOVED = 3        # each with this many characters drawn otherwise or more
FEW = 6          # the fewest cells of repeated characters a screen is read by (same)
BLANK = 1.0      # a screen this much one colour is flat (a fast loader blanks it whole),
STILL = 10.0     # and a walk whose screen stays flat this many seconds is stuck
FROZEN = 60.0    # seconds of a picture that doesn't change at all, presses and all, to be stuck,
IGNORED = 3      # with at least this many presses made into it
LOADING = 60.0   # seconds a flat screen is waited out before pressing anyway
GAP = 6          # frames between the keys of a typed answer
REWORDED = 0.25  # share of a text screen's characters that change when it moves on
ANSWERS = ("k:n", "k:y")  # moves tried first again after they took
BOOT = 250       # the frame a load is typed on: READY is up by then on a PAL or an NTSC C64
# RUN/STOP held over these frames stops the program autostart loads from a tape: its LOAD
# waits on FOUND from frame 175 and it types RUN at 745 (a PAL C64, 2026-12-15).
STOPPED = (200, 900)


@dataclass(frozen=True)
class Walk:
    """A system's moves: (buttons, hold in frames), tried in order; the core options
    that make those buttons the keys they stand for; the colours of the machine's own
    screen, shown while it loads; how to read the screen's text from its memory; the
    core options to walk a dump again with when it never got going, for the kinds of
    dump they matter to; and `paper`, the grid cells (left, top, right, bottom) inside
    the border, whose border stripes while a tape loads."""
    moves: tuple[tuple[str, int], ...]
    options: dict[str, str] = field(default_factory=dict)
    machine: tuple[int, ...] = ()
    text: Callable[..., str] | None = None
    retry: dict[str, str] = field(default_factory=dict)
    retry_for: tuple[str, ...] = ()  # the dumps (by suffix) those options change anything for
    paper: tuple[int, int, int, int] | None = None
    shown: bool = False   # a press took by what changed of what shows (shown_apart), not of the grid
    said: str = ""        # the machine's own text (machine_text), when not the C64's
    keyed: tuple[str, ...] = ("JOYSTICK", "GAME", "PLAY", "START", "BEGIN")  # (K)EY words, best first (prompts)
    keyboard: bool = False  # a menu's cursor is the keyboard's, never the joystick's (prompts)
    joystick: tuple[tuple[str, int], ...] = ()  # moves tried first when a joystick is plugged in (System.joystick)
    mouse: bool = False   # a screen asking for a click gets one (prompts)

    # How to start a dump the core's own autostart would start wrong: given its name and
    # bytes, the core options to pin and the inputs that start it, or None to leave it be.
    boot: Callable[[str, bytes], tuple[dict[str, str], list[list]] | None] | None = None

    def plugged(self) -> "Walk":
        """The walk for a dump with a joystick plugged in: its joystick moves first."""
        return replace(self, moves=self.joystick + self.moves)


# The C64's screen codes as letters: 0 is @, 1 to 26 A to Z, 32 to 63 as ASCII; the
# lower-case set puts capitals at 65 to 90; 128 and up are the same, reversed.
_CODES = "".join("@" if c == 0 else chr(c + 64) if c <= 26 else "[\\]^_"[c - 27] if c <= 31
                 else chr(c) if c <= 63 else chr(c) if 65 <= c <= 90 else " " for c in range(128))
def c64_text(ram: bytes, width: int, height: int, rgb: list[int]) -> str:
    """The text on the C64's screen, read from its memory and checked against the
    picture. The screen can sit in any 1 KB of memory, and the VIC registers that say
    which aren't in RAM, so every place is tried: the one shown is the one where each
    space is a plain 8x8 cell of the picture and each other character isn't, in
    SHOWN of the cells. Rows end in newlines. Empty when no place matches (a bitmap
    screen, a blank one), so a stale copy, a program's code or a disk directory left in
    memory is never read as the screen. The text is looked for where VICE draws it,
    moved down by the vertical scrolls, then moved right as far as its letters' blank
    columns say (scrolled_right): California Games' PLEASE INSERT SIDE 1 is 7 pixels
    right of the usual place."""
    if ram is None or width != 384 or height != 272 or len(rgb) != width * height:
        return ""
    tops = (35, 36, 34, 37, 38, 39, 32, 33)  # VICE's text area, then the vertical scrolls
    for top in tops:
        text = _text_at(ram, width, rgb, top, 32)
        if text is not None:
            return text
    right = scrolled_right(width, rgb)
    for top in tops if right else ():
        text = _text_at(ram, width, rgb, top, 32 + right)
        if text is not None:
            return text
    return ""


def scrolled_right(width: int, rgb: list[int]) -> int:
    """How many pixels (0 to 7) a text screen is moved right of VICE's usual place (the
    VIC's horizontal scroll): the offset whose cells' first and last columns, where the
    C64's own letters leave a gap, hold the fewest pixels of anything but the background."""
    area = [rgb[(35 + y) * width + 32:(35 + y) * width + 359] for y in range(200)]
    counts: dict[int, int] = {}
    for row in area[::4]:
        for v in row[::4]:
            counts[v] = counts.get(v, 0) + 1
    back = max(counts, key=counts.get)
    inked = [sum(row[x] != back for row in area) for x in range(len(area[0]))]
    if not any(inked):
        return 0
    gaps = [sum(inked[x] + inked[x + 7] for x in range(p, p + 312, 8)) for p in range(8)]
    return min(range(8), key=lambda p: (gaps[p], p))


def _text_at(ram: bytes, width: int, rgb: list[int], top: int, left: int) -> str | None:
    """The screen's text when its 25 rows of 40 cells start at pixel (left, top), or None
    when no 1 KB of memory matches the picture there (c64_text), or nothing is drawn."""
    area = [rgb[(top + y) * width + left:(top + y) * width + left + 320] for y in range(200)]
    counts: dict[int, int] = {}
    for row in area[::4]:
        for v in row[::4]:
            counts[v] = counts.get(v, 0) + 1
    back = max(counts, key=counts.get)
    shapes = []  # each cell's ink: which of its 64 pixels aren't the background
    for r in range(25):
        for c in range(40):
            shapes.append(tuple(v != back for y in range(r * 8, r * 8 + 8)
                                for v in area[y][c * 8:c * 8 + 8]))
    plain = [not any(sh) and len({area[r * 8 + y][c * 8 + x] for y in range(8) for x in range(8)}) == 1
             for r in range(25) for c in range(40) for sh in [shapes[r * 40 + c]]]
    if sum(not p for p in plain) < 10:
        return None  # next to nothing drawn: nothing to read
    best, most, unread = None, SHOWN * 1000, set()
    for base in range(0, 0x10000, 0x400):
        if 0x1000 <= base < 0x2000 or 0x9000 <= base < 0xA000:  # the VIC sees the font ROM there
            continue
        cells = ram[base:base + 1000]
        n = sum(((ch & 0x7F) in (32, 96)) == p for ch, p in zip(cells, plain))
        if n <= most:
            continue
        skip = set() if same(cells, shapes) >= SAME else moving_rows(cells, shapes)
        if len(skip) <= MOVING and same(cells, shapes, skip) >= SAME:
            best, most, unread = cells, n, skip
    if best is None:
        return None
    return "\n".join("" if r in unread else "".join(_CODES[ch & 0x7F] for ch in best[r * 40:r * 40 + 40]).rstrip()
                     for r in range(25))
    for top in (35, 36, 34, 37, 38, 39, 32, 33):  # VICE's text area, then the vertical scrolls
        area = [rgb[(top + y) * width + 32:(top + y) * width + 352] for y in range(200)]
        counts: dict[int, int] = {}
        for row in area[::4]:
            for v in row[::4]:
                counts[v] = counts.get(v, 0) + 1
        back = max(counts, key=counts.get)
        shapes = []  # each cell's ink: which of its 64 pixels aren't the background
        for r in range(25):
            for c in range(40):
                shapes.append(tuple(v != back for y in range(r * 8, r * 8 + 8)
                                    for v in area[y][c * 8:c * 8 + 8]))
        plain = [not any(sh) and len({area[r * 8 + y][c * 8 + x] for y in range(8) for x in range(8)}) == 1
                 for r in range(25) for c in range(40) for sh in [shapes[r * 40 + c]]]
        if sum(not p for p in plain) < 10:
            return ""  # next to nothing drawn: nothing to read
        best, most = None, SHOWN * 1000
        for base in range(0, 0x10000, 0x400):
            if 0x1000 <= base < 0x2000 or 0x9000 <= base < 0xA000:  # the VIC sees the font ROM there
                continue
            cells = ram[base:base + 1000]
            n = sum(((ch & 0x7F) in (32, 96)) == p for ch, p in zip(cells, plain))
            if n > most and same(cells, shapes) >= SAME:
                best, most = cells, n
        if best is not None:
            return "\n".join("".join(_CODES[ch & 0x7F] for ch in best[r * 40:r * 40 + 40]).rstrip()
                             for r in range(25))
    return ""


# A 1541 disk image: 35 tracks (40 on some), 21 to 17 sectors of 256 bytes each by zone,
# and on some an error byte per sector after them.
D64_SIZES = (174848, 175531, 196608, 197376)
_TYPEABLE = re.compile(r"[A-Z0-9 ]+")  # names typed by keys the runner has (core.KEYS)


def d64_programs(data: bytes) -> list[tuple[str, int, int]]:
    """The programs in a .d64's directory, in its order: (name, the address it loads at,
    how many bytes it loads), followed along each file's chain of sectors. Empty for an
    image of another size."""
    if len(data) not in D64_SIZES:
        return []
    zones = [0] + [21] * 17 + [19] * 7 + [18] * 6 + [17] * 10

    def sector(t: int, s: int) -> bytes | None:
        if not 1 <= t < len(zones) or s >= zones[t]:
            return None
        at = (sum(zones[1:t]) + s) * 256
        return data[at:at + 256] if at + 256 <= len(data) else None

    out, seen = [], set()
    t, s = 18, 1
    while t and (t, s) not in seen and (d := sector(t, s)):
        seen.add((t, s))
        for e in range(0, 256, 32):
            entry = d[e:e + 32]
            if entry[2] & 0x87 != 0x82:  # a closed PRG
                continue
            name = entry[5:21].rstrip(b"\xa0").decode("latin-1")
            size, ft, fs, chain = 0, entry[3], entry[4], set()
            first = sector(ft, fs)
            while ft and (ft, fs) not in chain and (b := sector(ft, fs)):
                chain.add((ft, fs))
                size += 254 if b[0] else max(0, b[1] - 1)
                ft, fs = b[0], b[1]
            if first and size >= 2:
                out.append((name, first[2] | first[3] << 8, size - 2))
        t, s = d[0], d[1]
    return out


def d64_name(data: bytes) -> str:
    """A .d64's own name, from its header (track 18, sector 0): "GAME DISK 2". Empty for
    an image of another size."""
    if len(data) not in D64_SIZES:
        return ""
    at = 357 * 256   # the sectors of tracks 1 to 17
    return data[at + 0x90:at + 0xA0].rstrip(b"\xa0").decode("latin-1").strip()


def d64_id(data: bytes) -> str:
    """A .d64's id, the two characters after its name in the header ("S2"). Empty for an
    image of another size."""
    if len(data) not in D64_SIZES:
        return ""
    at = 357 * 256
    return data[at + 0xA2:at + 0xA4].decode("latin-1").strip()


def disk_sides(disks: list) -> tuple[str, ...]:
    """Which side or disk of the game each of its images is, as a number ("2"), for
    disk_asked: from the file's name ("Street Rod (Side 2).d64", library.side_of), else
    from a .d64's own name ("C.GAMES SIDE 3") or its id (S1, as California Games' sides
    have it), else from a number that ends the file's name ("Cal. Games 2.d64"), else ""
    (the image's place decides)."""
    from .library import side_of
    out = []
    for d in disks:
        got = side_of(d.name)
        if got is not None:
            out.append(str(got[1]))
            continue
        name, ident = d64_name(d.data).upper(), d64_id(d.data).upper()
        m = re.search(r"\b(?:SIDE|DISK|DISC)\s*([1-9]|[A-D]|II|I)$", name) or \
            re.fullmatch(r"S([1-9])", ident) or re.search(r"(?:^|[^0-9])([1-9])$", d.name.rsplit(".", 1)[0])
        n = side_number(m.group(1)) if m else None
        out.append(str(n) if n else "")
    return tuple(out)


def typed(at: int, text: str) -> list[list]:
    """Script inputs that type `text` from frame `at`: a newline is Return, a quote 2 with
    Shift held from a frame before (Shift and 2 on one frame typed 2 at times)."""
    names = {"\n": "k:return", " ": "k:space", ",": "k:comma"}
    out = []
    for ch in text:
        if ch == '"':
            out += [[at, "k:shift", 8], [at + 1, "k:2", 6]]
            at += 1
        else:
            out.append([at, names.get(ch, f"k:{ch.lower()}"), 6])
        at += 6 + GAP
    return out


def c64_boot(name: str, data: bytes) -> tuple[dict[str, str], list[list]] | None:
    """How to start a disk whose first program can't be loaded, which VICE's autostart
    (LOAD"*",8,1) takes and crashes on: one that loads above the BASIC vectors and the
    stack ($0400 on) and runs past the top of memory, so the load wraps round into the
    processor port at $0000 before anything in it could take over. The Fall Guy's first
    file is the game's code, which a one-block loader after it reads byte by byte; loaded,
    it runs from $FFA2 into page zero (2026-12-15). One that loads lower may take over
    on the way (Mfla's first file, 68950 bytes from $02BF, does). Autostart off, and
    LOAD"<the first program that can be loaded>",8,1 typed at READY. None for any other
    dump, or when that program's name has a key the runner can't type. A tape image
    whose game isn't its first program is started by t64_boot."""
    if name.lower().endswith(".t64"):
        inputs = t64_boot(data)
        return ({}, inputs) if inputs else None
    if not name.lower().endswith(".d64"):
        return None
    programs = d64_programs(data)
    if not programs or programs[0][1] < 0x0400 or programs[0][1] + programs[0][2] <= 0x10000:
        return None
    loads = next((n for n, at, size in programs[1:] if at + size <= 0x10000), None)
    if loads is None or not _TYPEABLE.fullmatch(loads):
        return None
    return {"vice_autostart": "disabled"}, typed(BOOT, f'LOAD"{loads}",8,1\n')


def t64_programs(data: bytes) -> list[tuple[str, int, int]]:
    """The programs on a .t64 tape image, in its directory's order: (name, the address
    it loads at, how many bytes it loads). Empty for bytes that aren't one."""
    if not data.startswith(b"C64") or len(data) < 64:
        return []
    out = []
    for i in range(int.from_bytes(data[34:36], "little")):
        entry = data[64 + 32 * i:96 + 32 * i]
        if len(entry) < 32 or not entry[0]:  # past the end, or a free slot
            continue
        at, end = int.from_bytes(entry[2:4], "little"), int.from_bytes(entry[4:6], "little")
        out.append((entry[16:32].decode("latin-1").rstrip(" \xa0"), at, (end - at) & 0xFFFF))
    return out


def t64_boot(data: bytes) -> list[list] | None:
    """How to start a tape image whose first program isn't the game: one of several
    programs that each start themselves (from $0801, BASIC's start), put on one tape
    by a cracker, where the first program that is half the size of the biggest or
    more (the game, or its first part) isn't the first on the tape. The one before it
    is a picture, docs or an intro; Super Off Road's picture shows for ever, its
    processor spinning with interrupts off (2026-12-15), and a tape's owner reset the
    machine and loaded on. With the tape image VICE presses play only for its
    autostart, so that stays on: RUN/STOP held over STOPPED stops the RUN it types,
    then LOAD, the next program on the tape (or LOAD"<its name>" when it is further
    on), Space to end the wait on FOUND and RUN. None for any other tape, or when
    the game's name can't be typed or names an earlier program too."""
    programs = t64_programs(data)
    starts = [(i, size) for i, (_, at, size) in enumerate(programs) if at == 0x0801]
    if len(starts) < 2:
        return None
    biggest = max(size for _, size in starts)
    game = next(i for i, size in starts if 2 * size >= biggest)
    if game == 0:
        return None
    name = ""
    if game > 1:
        name = re.match(r"[A-Z0-9 ]*", programs[game][0]).group().rstrip()
        if not name or any(n.startswith(name) for n, _, _ in programs[1:game]):
            return None  # the KERNAL loads the first program whose name starts so
    load = typed(STOPPED[1] + 50, f'LOAD"{name}"\n' if name else "LOAD\n")
    done = load[-1][0]
    return [[STOPPED[0], "k:escape", STOPPED[1] - STOPPED[0]], *load,
            [done + 60, "k:space", 6], *typed(done + 120, "RUN\n")]


def _shapes_of(cells: bytes, shapes: list[tuple], skip=frozenset()) -> dict[int, dict[tuple, int]]:
    """Each character shown (not a space), with how many cells draw it each way, leaving out
    the rows in `skip`."""
    by: dict[int, dict[tuple, int]] = {}
    for i, (ch, sh) in enumerate(zip(cells, shapes)):
        if (ch & 0x7F) not in (32, 96) and i // 40 not in skip:
            d = by.setdefault(ch, {})
            d[sh] = d.get(sh, 0) + 1
    return by


def moving_rows(cells: bytes, shapes: list[tuple]) -> set[int]:
    """The rows where MOVED cells or more draw a character other than as it is drawn
    elsewhere: a scroller, whose row the program moved on after the picture was drawn (or
    a pixel at a time, smoothly), so memory and picture don't agree there. A crack intro's
    words stay put around it (2026-12-16)."""
    by = _shapes_of(cells, shapes)
    usual = {ch: max(d, key=d.get) for ch, d in by.items() if sum(d.values()) > 1}
    off: dict[int, int] = {}
    for i, (ch, sh) in enumerate(zip(cells, shapes)):
        if ch in usual and sh != usual[ch]:
            off[i // 40] = off.get(i // 40, 0) + 1
    return {r for r, n in off.items() if n >= MOVED}


def same(cells: bytes, shapes: list[tuple], skip=frozenset()) -> float:
    """Share of the cells showing a character used more than once that draw it as the
    character's commonest shape does, leaving out the rows in `skip` (moving_rows): near 1
    for the screen, low for memory that only happens to line up with it. A screen of a few
    words has few such cells: under 10 it must draw each alike in every one, and under FEW
    it isn't read (California Games' PLEASE INSERT SIDE 1, alone on the screen, repeats its
    letters in 9)."""
    many = [d for d in _shapes_of(cells, shapes, skip).values() if sum(d.values()) > 1]
    total = sum(sum(d.values()) for d in many)
    alike = sum(max(d.values()) for d in many) / total if total else 0.0
    return alike if total >= 10 or (total >= FEW and alike == 1.0) else 0.0


def reworded(before: str, after: str) -> bool:
    """Whether a screen's text changed more than typing into it would: in REWORDED of
    the places either shows a character, and in a few lines' worth at least. A text
    screen that moves on (a question answered, a page of an adventure) changes too
    few cells of the picture to count by itself."""
    a, b = before.split("\n"), after.split("\n")
    width = max([40] + [len(r) for r in a + b])  # the C64's 40 columns, DOS's 80
    changed = shown = 0
    for r in range(max(len(a), len(b))):
        x = a[r].ljust(width) if r < len(a) else " " * width
        y = b[r].ljust(width) if r < len(b) else " " * width
        for p, q in zip(x, y):
            if p != " " or q != " ":
                shown += 1
                changed += p != q
    return changed >= max(20, REWORDED * shown)


C64_SAID = (r"\bREADY\.|SEARCHING FOR|^LOADING$|\?LOAD +ERROR|FILE NOT FOUND|"
            r"PRESS PLAY ON TAPE|\?SYNTAX +ERROR")
# DOS's own: its prompt, and the errors a program that couldn't start leaves.
DOS_SAID = (r"^[A-Z]:\\[^>\n]*>|Bad command or file name|Illegal command|cannot be run in DOS mode|"
            r"Abort, Retry, Fail|Not enough memory|Packed file is corrupt|Abnormal program termination|"
            r"Runtime error|Load error|DPMI|Program too big")


# A game saying it needs a joystick (DOS Defender's "A joystick is required to play DOS
# Defender!"): the capture walks it again with one plugged in (batch.joystick_again).
JOYSTICK_NEEDED = (r"\bJOYSTICK\b[^\n]*\b(?:REQUIRED|NEEDED|NOT (?:FOUND|DETECTED|CONNECTED|PRESENT|INSTALLED))|"
                   r"\b(?:REQUIRES|NEEDS|NO|CONNECT|PLUG IN|ATTACH) (?:A |AN |THE )?(?:ANALOG |GAME )?JOYSTICK")


def joystick_said(text: str) -> bool:
    """Whether a screen's text says the game needs a joystick (JOYSTICK_NEEDED)."""
    return bool(re.search(JOYSTICK_NEEDED, text.upper()))


def machine_text(text: str, said: str = "") -> bool:
    """Whether the screen's text is the machine's own (`said`, else the C64's): BASIC's
    READY, a load in progress or failed; DOS's prompt or an error. A walk that ends
    there never got its program going."""
    return bool(re.search(said or C64_SAID, text, re.M | (re.I if said else 0)))


def looker(core) -> Callable[[], tuple | None]:
    """What a Walker reads the screen from: the core's memory and its last frame."""
    from .frames import to_rgb

    def look():
        fr, ram = core.frame, core.ram()  # no memory for DOS: its text is read off the screen
        return (ram, fr.width, fr.height, to_rgb(fr)) if fr else None
    return look


# A screen asking for another disk or side: INSERT SIDE 2, PLEASE INSERT DISK B, USE SIDE
# ONE; and one asking for the other side of the one in: TURN THE DISK OVER, FLIP DISK,
# CHANGE DISK SIDE (Street Rod).
DISK_ASKED = (r"\b(?:INSERT|PUT IN|PLACE|USE|TURN TO|FLIP TO|NEEDS?)\b.{0,40}?\b(?:SIDE|DISK|DISC)\s*"
              r"(?:NO\.?|NUMBER|#)?\s*([1-9]|[A-D]|ONE|TWO|THREE|FOUR|III|II|IV|I)(?![A-Z0-9])")
DISK_TURNED = (r"\b(?:TURN|FLIP|REVERSE)\b.{0,16}?\b(?:DISK|DISC|DISKETTE)\b.{0,12}?\bOVER\b|"
               r"\b(?:TURN|FLIP)\s+OVER\b.{0,16}?\b(?:DISK|DISC|DISKETTE)\b|"
               r"\bFLIP\s+(?:THE\s+)?(?:DISK|DISC|DISKETTE|SIDES?)\b|\bOTHER\s+SIDE\b|"
               r"\bCHANGE\s+(?:THE\s+)?(?:DISK|DISC|DISKETTE)\s+SIDE\b|\bCHANGE\s+SIDES?\b")
SIDES = {"ONE": 1, "TWO": 2, "THREE": 3, "FOUR": 4, "I": 1, "II": 2, "III": 3, "IV": 4,
         "A": 1, "B": 2, "C": 3, "D": 4}


def side_number(word: str) -> int | None:
    """A side's or disk's name as a number: 2, B, TWO and II are 2. None for anything else."""
    word = word.strip().upper()
    if word.isdigit():
        return int(word) or None
    return SIDES.get(word)


def disk_asked(text: str, disks: tuple[str, ...], inserted: int = 1) -> int | None:
    """Which of a game's disk images (from 1) a screen's text asks to have put in, when
    it asks for one that isn't: the image whose side (`disks`, each image's side as a
    number, or "" when its name doesn't say; disk_sides) is the one named, else the one
    in that place when none of them says; for TURN THE DISK OVER, the next one. None
    when it asks for none, for the one in, or for one the game hasn't got."""
    if len(disks) < 2:
        return None
    t = re.sub(r"[ \t]+", " ", text.upper())
    want = None
    m = re.search(DISK_ASKED, t, re.S)
    if m:
        n = side_number(m.group(1))
        if n is not None:
            named = [i for i, side in enumerate(disks, 1) if side == str(n)]
            want = named[0] if named else n if n <= len(disks) and not disks[n - 1] else None
    elif re.search(DISK_TURNED, t, re.S):
        want = inserted % len(disks) + 1
    return want if want != inserted else None


def prompts(text: str, keyed_words: tuple[str, ...] = Walk.keyed, keyboard: bool = False,
            mouse: bool = False, disks: tuple[str, ...] = (), inserted: int = 1) -> list[tuple[str, int]]:
    """The presses a screen's text asks for, in order, each (buttons, hold) as in
    Walk.moves, where buttons may be a sequence ("k:1,k:return", pressed one after
    the other): a typed answer is its key then Return, since a BASIC program's INPUT
    waits for Return and a GET takes the key and ignores it. In order:

    - for a game on several disks (`disks`, their sides; `inserted`, the one in), a
      screen asking for another (disk_asked): that disk swapped in ("d:2"), then what
      else the screen asks for (PRESS FIRE, RETURN), which the next presses give;
    - a Y/N question: N, then Y; Y first for a question about the drive or the
      sound (a trainer's "unlimited lives?" or a skill code is better left at N);
    - a key it names: PRESS S TO START, HIT 'P', (J)OYSTICK then (G)AME (`keyed_words`,
      best first; also K)EYBOARD, and a line "P  PLAY"), F7 TO PLAY, 9: START PLAY;
    - the choice that names VGA in a menu of graphics cards (DOS): the best picture;
      the Sound Blaster's, then the AdLib's, in a menu of sound cards (the core has both);
    - fire (or trigger), on either joystick port (port 1 first when the text names
      it); space; Return; a click, on a machine with a `mouse`, for CLICK;
    - a name to enter: AAA and Return;
    - a number asked for (HOW MANY, HOW MUCH): 10 and Return;
    - a numbered menu: 1 and Return; for a menu of "1)" lines (DOS), 1 alone first;
    - a menu to move through to its START GAME (or COMMENCE PLAY) line: Return
      (cursor keys, or any menu on a `keyboard` machine) or fire (joystick) where the
      cursor is, then down and the same, as many times as there are lines above it, a
      toggle answering with too small a change to count.

    A move is listed more than once when it is to be tried more than once."""
    t = re.sub(r"[ \t]+", " ", text.upper())
    out: list[tuple[str, int]] = []

    def add(*moves):
        out.extend(m for m in moves if m not in out)

    swap = disk_asked(text, disks, inserted)
    if swap is not None:
        add((f"d:{swap}", 6))
    for m in re.finditer(r"Y/N|\bY OR N\b|\(Y\)|\bYES OR NO\b|\(Y,N\)", t):
        start = t.rfind("\n", 0, t.rfind("\n", 0, t.rfind("\n", 0, m.start()) ) ) + 1
        line = t[start:m.end()]  # the question's line and the two above it
        no, yes = ("k:n,k:return", 6), ("k:y,k:return", 6)
        add(*((yes, no) if re.search(r"DISK|DRIVE|1541|SOUND|MUSIC", line) else (no, yes)))
    for m in re.finditer(r"\b(?:PRESS|HIT|TYPE|PUSH) +(?:THE +)?(?:KEY +)?([\"'<(\[]?)(F[1-8]|[A-Z0-9])"
                         r"[\"'>)\]]?(?=[ .,!:;)\-]|$)( *\w*)", t):
        quoted, key, after = m.group(1), m.group(2), m.group(3).strip()
        if key == "A" and not quoted and after not in ("TO", "FOR"):
            continue  # "press a key"
        add((f"k:{key.lower()}", 6))
    # (J)OYSTICK, or as DOS games often wrote it, K)EYBOARD
    keyed = {(m.group(1) or m.group(2)) + m.group(3): m.group(1) or m.group(2)
             for m in re.finditer(r"(?:\(([A-Z0-9])\)|\b([A-Z0-9])\))([A-Z]*)", t)}
    # or as a line of its own, the key set apart before the word (ZZT's "P  Play")
    for m in re.finditer(r"^[ \t]*([A-Z0-9])[ \t]{2,}([A-Z]+)\b", text.upper(), re.M):
        keyed.setdefault(m.group(2), m.group(1))
    for word in keyed_words:  # (J)OYSTICK, then (G)AME
        if word in keyed:
            add((f"k:{keyed[word].lower()}", 6))
    for card in (r"VGA", r"SOUND ?BLASTER", r"AD ?LIB"):
        for m in re.finditer(r"^\s*\(?([1-9A-Z])\s*[).:=-]+\s*.*\b" + card + r"\b", t, re.M):
            add((f"k:{m.group(1).lower()}", 6))
    for m in re.finditer(r"\b(F[1-8]|\d)\s*(?:TO|FOR|[-=:.)])?\s*(?:START|BEGIN|PLAY\b|COMMENCE)", t):
        add((f"k:{m.group(1).lower()}", 6))
    if re.search(r"\b(?:FIRE|TRIGGER)\b", t):  # the C64's port 1 is pad 2
        add(*((("2:b", 25), ("b", 25)) if re.search(r"PORT\s*(?:1(?!\d)|ONE\b)", t) else (("b", 25), ("2:b", 25))))
    if re.search(r"\bSPACE", t):
        add(("k:space", 6))
    if re.search(r"\bRETURN\b", t):
        add(("k:return", 6))
    if mouse and re.search(r"\bCLICK", t):
        add(("m:click", 6))
    if re.search(r"\b(?:NAME|INITIALS)\b", t) and re.search(r"ENTER|TYPE|YOUR|INPUT", t):
        add(("k:a,k:a,k:a,k:return", 6))
    if re.search(r"\bHOW (?:MANY|MUCH)\b", t):
        add(("k:1,k:0,k:return", 6))
    if re.search(r"^\s*\(?1\)", t, re.M):
        add(("k:1", 6))
    if re.search(r"\(1\s*-\s*\d\)|\b1\s*-\s*\d\b|^\s*\(?1\s*[.)]", t, re.M):
        add(("k:1,k:return", 6))
    rows = [r.strip() for r in t.split("\n")]
    go = next((i for i, r in enumerate(rows) if re.match(r"(?:START|BEGIN|PLAY|COMMENCE)\b.*"
                                                         r"(?:GAME|PLAY)|START$", r)), None)
    if go is not None:  # the menu's lines are the ones right above it, up to a gap or a rule
        above = 0
        while go - above - 1 >= 0 and re.search(r"[A-Z0-9]", rows[go - above - 1]):
            above += 1
        keys = keyboard or re.search(r"CRSR|CURSOR|RETURN", t)
        add(("k:return", 6) if keys else ("b", 25))  # the cursor may be on it already
        out.extend([("k:down,k:return", 6) if keys else ("down,b", 6)] * min(above, 8))
    return out


def _dos_text(ram, width: int, height: int, rgb) -> str:
    from .dos import text
    return text(ram, width, height, rgb)


WALKS = {
    # Fire (b) is held half a second because some games (Dirk's Escape) miss a short tap.
    # N comes before Y: a trainer asks "unlimited lives (Y/N)?", and the game as sold is
    # the one to capture. The second joystick (2:b, the C64's port 1), which some games
    # read, comes last: port 1 shares the keyboard's lines, and its fire dropped Crystal
    # Castles from play to READY (2026-12-15). A prompt the screen's text names goes
    # first (prompts).
    "c64": Walk(moves=(("k:space", 6), ("b", 25), ("k:return", 6), ("k:f1", 6), ("k:f7", 6),
                       ("k:1", 6), ("k:n", 6), ("k:y", 6), ("2:b", 25)),
                machine=(0x4436A9, 0x8274E8),  # VICE's blue screen in its light blue border
                text=c64_text,
                # A load that never ran or fell back to READY is walked again on a true 1541:
                # slower (a disk load takes a minute or more), but some fast loaders need it.
                retry={"vice_drive_true_emulation": "enabled"},
                retry_for=(".d64", ".g64", ".d71", ".d81", ".m3u"),
                boot=c64_boot),
    # The 2026-12-11 run's keys, one at a time: Space (a title's "press space"), fire held
    # half a second (the Kempston's, on the pad's A: Fuse makes B Up), Enter (a menu's start,
    # RUN at BASIC's prompt), 1 (a menu's first choice, often the keyboard), 0 (a menu's
    # start, Sinclair fire), N and Y, A, 2. Fuse's full border is 32 pixels each side and
    # 24 above and below: grid cells 16 to 144 and 12 to 108 of the whole frame's 160 by 120.
    "zx": Walk(moves=(("k:space", 6), ("a", 25), ("k:return", 6), ("k:1", 6), ("k:0", 6),
                      ("k:n", 6), ("k:y", 6), ("k:a", 6), ("k:2", 6)),
               paper=(16, 12, 144, 108), shown=True),
    # DOS (docs/dos.md): Space and Enter (a title's "press any key", a menu's start), 1 (a
    # menu's first choice: often no sound, or the keyboard), Y and N, 2, then the right
    # arrow (ZZT starts a game paused until the player moves). Never Escape, which quits
    # more games than it skips intros. The text is read off the screen in the VGA card's
    # font (dos.text), and a prompt it names goes first: (C)OLOR, a menu's VGA.
    "dos": Walk(moves=(("k:space", 6), ("k:return", 6), ("k:1", 6), ("k:y", 6), ("k:n", 6), ("k:2", 6),
                       ("k:right", 6)),
                text=_dos_text, said=DOS_SAID,
                keyed=("VGA", "COLOR", "COLOUR", "KEYBOARD", "GAME", "PLAY", "START", "BEGIN"),
                keyboard=True, mouse=True,
                # With a joystick plugged in (a script's "joystick"): its calibration, the stick
                # to each corner and back to the middle, then button 1 (DOS Defender's "move
                # joystick around its full range, then center joystick and press button A",
                # drawn in its own font); then button 1 alone, a title's "press fire".
                joystick=(("2:up+2:left,2:down+2:right,2:b", 12), ("2:b", 12))),
}


def differ(a: list[list[int]], b: list[list[int]]) -> float:
    """Share of grid cells that differ between two grids of one size (1.0 when they don't match)."""
    cells = sum(len(r) for r in a)
    if not cells or len(a) != len(b):
        return 1.0
    return sum(x != y for ra, rb in zip(a, b) for x, y in zip(ra, rb)) / cells


def shown_apart(a: list[list[int]], b: list[list[int]]) -> float:
    """Share of the cells showing something on either grid that differ: a cell counts when
    either grid has a colour there other than the colour most common across the two
    (takes.apart, for grids). 1.0 when the sizes don't match, 0.0 for two empty screens."""
    if len(a) != len(b) or any(len(x) != len(y) for x, y in zip(a, b)):
        return 1.0
    counts: dict[int, int] = {}
    for grid in (a, b):
        for r in grid:
            for c in r:
                counts[c] = counts.get(c, 0) + 1
    if not counts:
        return 0.0
    bg = max(counts, key=counts.get)
    shown = changed = 0
    for ra, rb in zip(a, b):
        for x, y in zip(ra, rb):
            if x != bg or y != bg:
                shown += 1
                changed += x != y
    return changed / shown if shown else 0.0


class Walker:
    """Fed every sample's grid in frame order by `observe`, which returns the presses to
    make from the next frame on. `inputs` is the walk so far, as script inputs; `log`
    says why each press was made and whether it took; `ran` is whether the program was
    seen leaving the machine's own screen (False: it never loaded, or the walk started
    at LATEST anyway)."""

    def __init__(self, walk: Walk, fps: float, look: Callable[[], tuple | None] | None = None,
                 first: list[list] | None = None, disks: tuple[str, ...] = ()):
        """`disks` are the sides of a game's disk images, in their order (disk_sides), when
        it has several: a screen asking for another gets it swapped in (prompts)."""
        self.moves = walk.moves
        self.disks = tuple(disks)
        self.inserted = 1                # the disk image in the drive, from 1
        self.read = walk.text if look else None
        self.look = look
        self.text = ""                   # the screen's text at the last press
        self.machine_said = False        # whether that text was the machine's own (machine_text)
        self.blank = False               # whether the screen has been flat for STILL seconds
        self._flat: int | None = None    # the frame the screen went flat
        self._again = 0                  # times in a row an answer was tried first again
        self._moved = 0                  # the last frame the picture changed at all
        self.frozen = False              # whether it hasn't for FROZEN seconds
        # Prompted presses that didn't take, each with the prompts it was one of: keyed by
        # the prompts and not the text, since a typed letter changes the text (a name
        # field filling with As). Cleared when a press takes.
        self._spent: dict[tuple[tuple, tuple[str, int]], int] = {}
        self._asked: tuple = ()
        self.machine = set(walk.machine)
        self.said, self.keyed, self.keyboard, self.mouse = walk.said, walk.keyed, walk.keyboard, walk.mouse
        self.paper = walk.paper
        self.shown = walk.shown
        self.fps = fps
        self.inputs: list[list] = list(first or [])  # what the dump was started with (Walk.boot) and the presses
        self.log: list[dict] = []
        self._next = 0
        self._seen: deque[tuple[int, list[list[int]]]] = deque()  # the last few seconds' grids
        self._start: int | None = None   # the frame the program was seen running
        self.ran = False
        # The frame of the last press; the end of what the dump was started with, which the
        # walker doesn't press into (an NTSC C64's READY isn't seen as the machine's own).
        self._last: int | None = max((f + hold for f, _, hold in first), default=None) if first else None
        self._before: list[list[int]] | None = None
        self._from = self._until = 0     # the frames a pending press is judged over
        self._change = 0.0
        self._idle = 0.0                 # how much the screen changed by itself before that press

    def _own(self, grid: list[list[int]]) -> bool:
        """Whether the screen is the machine's own (see MACHINE and EACH)."""
        cells = sum(len(r) for r in grid)
        counts = {c: 0 for c in self.machine}
        for r in grid:
            for c in r:
                if c in counts:
                    counts[c] += 1
        return sum(counts.values()) >= MACHINE * cells and min(counts.values()) >= EACH * cells

    def _striped(self, grid: list[list[int]]) -> bool:
        """Whether the border is striped (see STRIPES): a tape loading. A game's border is
        one colour, the odd flash aside."""
        x0, y0, x1, y1 = self.paper
        counts: dict[int, int] = {}
        for y, r in enumerate(grid):
            for x, c in enumerate(r):
                if not (x0 <= x < x1 and y0 <= y < y1):
                    counts[c] = counts.get(c, 0) + 1
        cells = sum(counts.values())
        return cells > 0 and sum(n >= STRIPES * cells for n in counts.values()) >= 2

    def _waiting(self, grid: list[list[int]]) -> bool:
        """Whether the machine is still loading: its own screen, or a striped border."""
        return bool(self.machine and self._own(grid)) or bool(self.paper and self._striped(grid))

    def _frames(self, seconds: float) -> int:
        return round(seconds * self.fps)

    def _ago(self, f: int, seconds: float) -> list[list[int]] | None:
        """The newest grid at least `seconds` older than frame f."""
        want, best = f - self._frames(seconds), None
        for frame, g in self._seen:
            if frame > want:
                break
            best = g
        return best

    def observe(self, f: int, grid: list[list[int]], whole: list[list[int]] | None = None) -> list[list]:
        """`grid` is what the measures read; `whole` the whole frame's, border and all, when
        that is more (the striped border is looked for there)."""
        one, two = self._ago(f, 1.0), self._ago(f, 2.0)
        self._seen.append((f, grid))
        while self._seen[0][0] < f - self._frames(3.0):
            self._seen.popleft()
        cells = [c for r in grid for c in r]
        flat = cells and max(cells.count(c) for c in set(cells)) >= BLANK * len(cells)
        self._flat = (self._flat if self._flat is not None else f) if flat else None
        if one is None or differ(grid, self._seen[-2][1] if len(self._seen) > 1 else grid) > 0:
            self._moved = f
        if self._start is None:
            if f < self._frames(EARLIEST):
                return []
            if f < self._frames(LATEST) and self._waiting(grid if whole is None else whole):
                return []
            self._start, self.ran = f, f < self._frames(LATEST)
        self.blank = self._flat is not None and f - self._flat >= self._frames(STILL)
        self.frozen = f - self._moved >= self._frames(FROZEN) and \
            sum(1 for p in self.log if p["frame"] > self._moved) >= IGNORED
        if len(self.log) >= MOST:
            return []
        if self._before is not None:  # a press waiting for its verdict
            if f >= self._from:
                how = shown_apart if self.shown else differ
                self._change = max(self._change, how(self._before, grid))
            if f < self._until:
                return []
            took = self._change >= TOOK + self._idle
            last = self.log[-1]
            if not took and self.read and self.text:
                seen = self.look()
                now = self.read(*seen) if seen is not None else ""
                took = reworded(self.text, now)
                if took:
                    last["reworded"] = True
            last.update(took=took, change=round(self._change, 3), **({"idle": round(self._idle, 3)} if self._idle else {}))
            if took:
                # An answer that took is tried first again: a trainer asks its questions
                # one after another. Anything else starts the list over.
                answer = last["why"] != "prompt" and last["buttons"] in ANSWERS
                self._next = self._next if answer and self._again < 2 else 0
                self._again = self._again + 1 if answer else 0
                self._spent.clear()
            elif last["why"] == "prompt":
                key = (self._asked, (last["buttons"], last["hold"]))
                self._spent[key] = self._spent.get(key, 0) + 1
            else:
                self._next = (self._next + 1) % len(self.moves)
            self._before = None
        since = f - (self._last if self._last is not None else self._start)
        settled = one is not None and two is not None and \
            differ(grid, one) <= SETTLED and differ(grid, two) <= SETTLED
        if not (settled and since >= self._frames(2.0)) and since < self._frames(PATIENCE):
            return []
        if self._flat is not None and f - self._flat < self._frames(LOADING):
            return []  # a blank screen is a load more often than a question: wait it out
        why = "still" if settled else "patience"
        buttons, hold = self.moves[self._next]
        seen = self.look() if self.read else None
        self.text = self.read(*seen) if seen is not None else ""
        self.machine_said = machine_text(self.text, self.said)
        self._asked = () if self.machine_said else tuple(prompts(self.text, self.keyed, self.keyboard, self.mouse,
                                                                 self.disks, self.inserted))
        tries: dict = {}
        for move in self._asked:  # the n-th listing of a move is its n-th try
            n = tries[move] = tries.get(move, 0) + 1
            if self._spent.get((self._asked, move), 0) < n:
                (buttons, hold), why = move, "prompt"
                break
        made, at = [], f + 1
        for step in buttons.split(","):
            made.append([at, step, hold])
            at += hold + GAP
            self.inserted = next((int(b[2:]) for b in step.split("+") if b.startswith("d:")), self.inserted)
        self.inputs.extend(made)
        said = " / ".join(line.strip() for line in self.text.splitlines() if line.strip())
        self.log.append({"frame": f + 1, "buttons": buttons, "hold": hold, "why": why, "took": None,
                         **({"text": said[:240]} if said else {})})
        end = made[-1][0] + hold
        self._last, self._before, self._change = end, grid, 0.0
        # On a system judged by what shows, what the screen did by itself in the seconds
        # before the press doesn't count for it: One-Way's menu cycles its title's colours,
        # 29% of what shows on a few words, and every Space "took" (2026-12-16).
        self._idle = max((shown_apart(grid, g) for _, g in self._seen), default=0.0) if self.shown else 0.0
        self._from, self._until = end, end + self._frames(JUDGE)
        return made

    @property
    def stuck(self) -> bool:
        """Whether the walk ended where a program that never got going would: its last
        read of the screen was the machine's own text, the screen has been one flat
        colour for STILL seconds (a fast loader's blank screen, a crash), or the
        picture hasn't changed at all for FROZEN seconds with IGNORED presses or more
        made into it (a loader hung on its picture; a still title no key leaves looks
        the same, and is only walked again for nothing). A walk that ran out of presses
        on a still screen isn't stuck."""
        return self.machine_said or self.blank or self.frozen
