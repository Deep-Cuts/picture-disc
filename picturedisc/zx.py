"""The Spectrum's own things: tapes and their loading screens, and its ROM font.

A Spectrum game on tape usually loads a picture first, the loading screen:
a data block of exactly 6912 bytes (the 6144 bytes of the screen's bitmap
and its 768 attributes), loaded straight into screen memory or somewhere
else and copied there. It is the cover the player looked at for the minutes
the rest of the tape took, and the title a catalogue wants (design section
6). With Fuse's tape traps a tape loads in a few frames, so the loading
screen shows only for a moment; `Watch` looks at every frame for one of the
tape's screens, and the frame that shows it is kept as a title, as the core
drew it, border and all.

The text check (`font_text`) reads a screen's 8 by 8 cells against the
characters of the Spectrum's ROM font (`rom_text`: a BASIC listing, an error
report, a loader's "Program:" line or the 128K's menu), and counts a game's
own font by its letters repeating. Only a fingerprint of each
character is kept here, never the font: the ROM is Amstrad's, and no ROM
goes in this repository.
"""

from __future__ import annotations

import hashlib
from collections import Counter

SCREEN = 6912                # bitmap 6144 + attributes 768
PAPER_W, PAPER_H = 256, 192  # the screen inside the border
STEP = 4                     # the watch compares every 4th pixel each way, from the 2nd
MATCH = 0.99                 # of those points that agree with the tape's screen
INK = 0.03                   # a tape screen with less ink or colour than this is too blank to be one

# -- tapes ------------------------------------------------------------------------

TZX_MAGIC = b"ZXTape!\x1a"


class TapeError(ValueError):
    """Not a tape this module can read."""


def tap_blocks(data: bytes) -> list[bytes]:
    """A .tap's blocks: each a 2-byte length, then the flag byte, the bytes and a checksum."""
    out, i = [], 0
    while i + 2 <= len(data):
        n = data[i] | data[i + 1] << 8
        if i + 2 + n > len(data):
            raise TapeError("a block runs past the end of the tape")
        out.append(data[i + 2:i + 2 + n])
        i += 2 + n
    return out


def _le(b: bytes) -> int:
    return int.from_bytes(b, "little")


# Bytes after the id: fixed, or (where the length is, its size, what comes before the data).
_TZX_FIXED = {0x12: 4, 0x20: 2, 0x22: 0, 0x23: 2, 0x24: 2, 0x25: 0, 0x27: 0, 0x2A: 4, 0x5A: 9}


def tzx_blocks(data: bytes) -> list[bytes]:
    """A .tzx's data blocks, as a .tap's would be: the standard (0x10), turbo (0x11) and
    pure data (0x14) blocks' bytes. Every other block is stepped over."""
    if data[:8] != TZX_MAGIC:
        raise TapeError("no TZX header")
    out, i = [], 10
    while i < len(data):
        kind, i = data[i], i + 1
        if kind == 0x10:
            n = _le(data[i + 2:i + 4])
            out.append(data[i + 4:i + 4 + n])
            i += 4 + n
        elif kind == 0x11:
            n = _le(data[i + 15:i + 18])
            out.append(data[i + 18:i + 18 + n])
            i += 18 + n
        elif kind == 0x14:
            n = _le(data[i + 7:i + 10])
            out.append(data[i + 10:i + 10 + n])
            i += 10 + n
        elif kind in _TZX_FIXED:
            i += _TZX_FIXED[kind]
        elif kind == 0x13:
            i += 1 + 2 * data[i]
        elif kind == 0x15:
            i += 8 + _le(data[i + 5:i + 8])
        elif kind in (0x18, 0x19, 0x2B):
            i += 4 + _le(data[i:i + 4])
        elif kind in (0x21, 0x30):
            i += 1 + data[i]
        elif kind == 0x26:
            i += 2 + 2 * _le(data[i:i + 2])
        elif kind in (0x28, 0x32):
            i += 2 + _le(data[i:i + 2])
        elif kind == 0x31:
            i += 2 + data[i + 1]
        elif kind == 0x33:
            i += 1 + 3 * data[i]
        elif kind == 0x35:
            i += 20 + _le(data[i + 16:i + 20])
        else:
            raise TapeError(f"TZX block {kind:#04x} isn't one this reads")
        if i > len(data):
            raise TapeError("a block runs past the end of the tape")
    return out


def blocks(name: str, data: bytes) -> list[bytes]:
    """A tape's data blocks (.tap or .tzx); a snapshot or anything else has none."""
    ext = name[name.rfind("."):].lower() if "." in name else ""
    if ext == ".tap":
        return tap_blocks(data)
    if ext == ".tzx":
        return tzx_blocks(data)
    return []


def loading_screens(name: str, data: bytes) -> list[bytes]:
    """The screens a tape carries: each data block of exactly SCREEN bytes after its flag
    (a .tzx pure data block, which may have no flag, also as it is), in tape order, less
    any too blank to be a picture. A tape this can't read has none."""
    try:
        found = blocks(name, data)
    except (TapeError, IndexError):   # IndexError: cut off inside a block's own header
        return []
    out = []
    for b in found:
        if len(b) == SCREEN + 2:      # flag, the screen, checksum
            screen = b[1:-1]
        elif len(b) == SCREEN:        # a pure data block with no flag
            screen = b
        else:
            continue
        if picture(screen) and screen not in out:
            out.append(screen)
    return out


def picture(screen: bytes) -> bool:
    """Whether a screen holds a picture: INK or more of its bitmap set or of its cells in a
    colour other than the most common attribute."""
    bits = sum(bin(b).count("1") for b in screen[:6144]) / (6144 * 8)
    attrs = Counter(screen[6144:])
    other = 1 - attrs.most_common(1)[0][1] / 768
    return INK <= bits <= 1 - INK or other >= INK


# -- the screen as the machine shows it --------------------------------------------

def colour(screen: bytes, x: int, y: int, flashed: bool = False) -> int:
    """The colour number (0 to 15, bright adds 8; bright black is black) of pixel (x, y)
    inside the border; `flashed` swaps ink and paper in a FLASH cell, as every 16 frames."""
    addr = ((y & 0xC0) << 5) | ((y & 7) << 8) | ((y & 0x38) << 2) | (x >> 3)
    bit = (screen[addr] >> (7 - (x & 7))) & 1
    attr = screen[6144 + (y >> 3) * 32 + (x >> 3)]
    if flashed and attr & 0x80:
        bit ^= 1
    c = (attr & 7) if bit else ((attr >> 3) & 7)
    return c + 8 if attr & 0x40 and c else c


def paper(width: int, height: int) -> tuple[int, int] | None:
    """Where the 256 by 192 screen sits in a frame with its border (centred), or None."""
    if width < PAPER_W or height < PAPER_H:
        return None
    return (width - PAPER_W) // 2, (height - PAPER_H) // 2


class Watch:
    """Looks at every frame (`seen`) for one of the tape's loading screens and keeps the
    first frame that shows it whole and showed it the frame before too (`found`), with the
    core's state from that frame before (`state`), so the frame can be made again by
    running one frame from it. A screen that shows for one frame only is kept too, with the
    state from the frame before it: 666's loader puts its screen up and the game's code,
    loaded by the next trap, clears it the frame after (2026-12-16). So the state is saved
    on every frame watched, about 0.02 ms each for Fuse's 49 KB. Whole: MATCH of the
    points agree with the screen under one colour for each of its colour numbers (FLASH
    cells left out). It looks only up to `until`, and compares a frame only when it changed."""

    def __init__(self, screens: list[bytes], until: int):
        self.until = until
        self.count = len(screens)
        self.found: int | None = None
        self.screen: int | None = None   # which of the tape's screens it showed
        self.state: bytes | None = None
        self._points = []
        for screen in screens:
            pts = []
            for y in range(STEP // 2, PAPER_H, STEP):
                for x in range(STEP // 2, PAPER_W, STEP):
                    if screen[6144 + (y >> 3) * 32 + (x >> 3)] & 0x80:
                        continue   # a flashing cell
                    pts.append((x, y, colour(screen, x, y)))
            self._points.append(pts)
        self._last = None
        self._shown: int | None = None
        self._held: tuple | None = None  # (frame, its state, screen, the state before it) of a match not yet found twice
        self._before: tuple | None = None  # (frame, the state after it) of the last frame watched

    def done(self, f: int) -> bool:
        return self.found is not None or f > self.until or not self._points

    def shows(self, frame) -> int | None:
        """Which of the tape's screens a frame (core.Frame) shows, if any."""
        at = paper(frame.width, frame.height)
        if at is None:
            return None
        ox, oy = at
        size = 4 if frame.format == 1 else 2   # XRGB8888, else a 16-bit format
        words = memoryview(frame.data).cast("I" if size == 4 else "H")
        row = frame.pitch // size
        for k, pts in enumerate(self._points):
            if match(pts, lambda x, y: words[(oy + y) * row + ox + x]):
                return k
        return None

    def seen(self, f: int, frame, save=None) -> None:
        """Look at frame f as the core handed it over; `save()` gives the core's state now,
        for the frame after it."""
        if self.done(f) or frame is None:
            return
        if frame.data != self._last:
            self._last, self._shown = frame.data, self.shows(frame)
        held, before = self._held, self._before
        now = save() if save else None
        self._before = (f, now)
        if self._shown is None:
            self._held = None
            if held is not None and held[0] == f - 1 and held[3] is not None:  # shown for one frame
                self.found, self.screen, self.state = held[0], held[2], held[3]
            return
        if held is not None and held[0] == f - 1 and held[2] == self._shown and held[1] is not None:
            self.found, self.screen, self.state = f, self._shown, held[1]
            return
        self._held = (f, now, self._shown, before[1] if before is not None and before[0] == f - 1 else None)


def match(points, value) -> bool:
    """Whether a frame shows a screen at `points` [(x, y, colour number)]: `value(x, y)`
    the frame's pixel; each colour number has to show as one pixel value, the one most of
    its points show, at MATCH of the points or more, and two colour numbers that look
    different on a Spectrum as two values."""
    seen: dict[int, Counter] = {}
    for x, y, c in points:
        seen.setdefault(c, Counter())[value(x, y)] += 1
    if len(seen) < 2:
        return False
    agree = 0
    shown = {}
    for c, counts in seen.items():
        v, n = counts.most_common(1)[0]
        agree += n
        shown[c] = v
    if len(set(shown.values())) < len(shown):
        return False
    return agree >= MATCH * len(points)


# -- the ROM font --------------------------------------------------------------------

# The first 10 hex digits of the sha256 of each of the 48K ROM's 95 printable characters
# ("!" to the copyright sign, 8 bytes each from 0x3D08), the same in every Spectrum
# model's 48K BASIC ROM. A fingerprint only: the ROM is Amstrad's, and none of it is kept here.
ROM_FONT = frozenset("""
c6738923e9 8cd46eb276 b7dac98d1a 9fc4cfeb65 fafd56eb0c df01ce0952 4657dcbf8f f8a1121589
d1051d2585 44c5255a6b f595cd53a2 949ddd8791 ab6762e181 9bd40a1c1d 9410981e34 f500266f6d
d72889a3f2 218999f7ec 1f1b57edad c047af8663 9f637de36e 94317bc78c bdfa4d4811 63e5d619c0
2bc64fc8b9 903155b96b f594a21d7d 9339077e32 04af3b5203 056711c632 ca391c6b4d 255fbd68bd
4061834e63 d19d30ff78 abbb251d2f 58069c6653 3aaf1f8109 752108adfd 2fd2908367 f49b965f9c
a74bfc4b7c 7ab7ce4000 d87b52b4a5 9a807f1ccb 6545d70615 6df144691c cdbbc0215b 1b5d990c94
88eb608711 9aae100fbb 5ee73ecb88 7226d13636 ecc3921fe5 0c27ed00b8 1cab35a827 8a186a49c2
af866a7f2c 92dcce036b f5690c945f 0a950fa5da bb944d1fed 612991ecaa b8862208a1 42b507a294
5a9ca0c390 fa983e4091 d45ce1bc66 af64c8ec7a e670e33f80 e42523d15a f91dfae296 70940a515c
25be0e810b e5a4906858 215994ca77 e24f63fbb3 4b5fe5a746 7d74b6ff2b 2938d7a47a 429e70f188
39d861a51e f54b6f6f42 3a7a8bfab6 95f70670e7 fd55b1d4f5 32a30ea9b1 a0d79f7d6e f647c277c8
10b7351fca 3e9018d276 d81d4773b3 727c675112 fe8f419f0d 7848b70161 7eb9f1ffc7
""".split())


def glyph(rows: bytes) -> str:
    """A character cell's fingerprint, as ROM_FONT keeps them."""
    return hashlib.sha256(rows).hexdigest()[:10]


def basic_colour(c: int) -> bool:
    """Whether a colour is one of BASIC's own: black, or the white (not bright) of its paper
    and border, a light grey in every palette (Fuse Standard's 0xC6C6C6, 0xC6C3C6 as the
    core's 16-bit pixels give it)."""
    r, g, b = c >> 16, (c >> 8) & 0xFF, c & 0xFF
    return c == 0 or (0xA0 <= r <= 0xE0 and abs(r - g) <= 8 and abs(r - b) <= 8)


def basic_screen(pixels: list[int], glyphs: int, filled: int) -> bool:
    """Whether a frame is the machine's own: nothing but the ROM's font (`glyphs` of the
    `filled` cells, as rom_text counts them) in BASIC's black on white, border and all. A
    snapshot of a BASIC program opens on its listing (3D Dungeon's, 87 cells of 87), and a
    loader prints its "Program:" lines so; a game's own title brings its own colours or font."""
    return glyphs > 0 and glyphs == filled and all(basic_colour(c) for c in set(pixels))


FONT_SHAPES = 10   # letter shapes, each on two cells or more, a game's own font shows on a page (font_text)


def _cell(cell: list[list[int]]) -> tuple[bool, bool, bytes | None]:
    """One 8 by 8 cell: whether it has two colours, whether it shows a character of the
    ROM's font (in either colour), and else the letter shape its ink could be (`letter`)."""
    colours = Counter(c for r in cell for c in r)
    if len(colours) != 2:
        return False, False, None
    a, b = sorted(colours)
    for ink in (a, b):
        rows = bytes(sum(128 >> x for x, c in enumerate(r) if c == ink) for r in cell)
        if glyph(rows) in ROM_FONT:
            return True, True, None
    ink = min((a, b), key=lambda c: colours[c])   # the colour drawn less: the letter's
    rows = bytes(sum(128 >> x for x, c in enumerate(r) if c == ink) for r in cell)
    return True, False, rows if letter(rows, colours[ink]) else None


def _grid(pixels: list[int], width: int, height: int) -> list[list[list[int]]]:
    """The 768 attribute cells inside the border, row by row, each as its 8 rows of pixels;
    none when the frame has no paper."""
    at = paper(width, height)
    if at is None:
        return []
    ox, oy = at
    return [[pixels[(oy + cy + y) * width + ox + cx:(oy + cy + y) * width + ox + cx + 8] for y in range(8)]
            for cy in range(0, PAPER_H, 8) for cx in range(0, PAPER_W, 8)]


def _cells(pixels: list[int], width: int, height: int) -> tuple[int, int, Counter]:
    """Over the 768 attribute cells inside the border: the cells showing a character of
    the ROM's font (in either colour of their two), the cells with two colours in them,
    and how often each letter shape shows among the other two-colour cells (`letter`)."""
    shapes: Counter = Counter()
    glyphs = filled = 0
    for cell in _grid(pixels, width, height):
        two, rom, shape = _cell(cell)
        filled += two
        glyphs += rom
        if shape is not None:
            shapes[shape] += 1
    return glyphs, filled, shapes


def changed_words(a: list[int], b: list[int], width: int, height: int) -> tuple[int, int]:
    """What changed between two screens of one size, by attribute cell: (cells that changed
    showing a letter on either screen, and the other cells that changed). A letter is a
    character of the ROM's font, or a letter shape (`letter`) on a screen that shows a font
    of its own (FONT_SHAPES shapes repeating, as font_text reads one), whether or not that
    shape repeats: a menu's choice toggled ("OFF" to "ON"), its cursor moved, or a line of
    words scrolling out of step changes letters; a parachute moved over a screen with no
    words changes the rest (ParaZXland, 2026-12-16)."""
    words = other = 0
    grids = [_grid(px, width, height) for px in (a, b)]
    kinds = [[_cell(c) for c in g] for g in grids]
    font = []
    for k in kinds:
        shapes = Counter(shape for _, _, shape in k if shape is not None)
        font.append(sum(n >= 2 for n in shapes.values()) >= FONT_SHAPES)
    for ca, cb, ka, kb in zip(*grids, *kinds):
        if ca == cb:
            continue
        if any(rom or (shape is not None and f) for (_, rom, shape), f in ((ka, font[0]), (kb, font[1]))):
            words += 1
        else:
            other += 1
    return words, other


def letter(rows: bytes, ink: int) -> bool:
    """Whether a cell's ink could be a letter of a font: 4 to 40 of its 64 pixels (as
    frames.text_page asks), clear of one side column and of the top or bottom row, the
    gaps a font leaves between letters and lines. Tiles and pictures run on into the
    cells beside them."""
    side = not any(r & 0x80 for r in rows) or not any(r & 0x01 for r in rows)
    return 4 <= ink <= 40 and side and (rows[0] == 0 or rows[7] == 0)


def rom_text(pixels: list[int], width: int, height: int) -> tuple[int, int]:
    """How much of a Spectrum screen is the ROM's own font: (cells showing one of its
    characters, in either colour of their two, and cells with two colours in them), over
    the 768 attribute cells inside the border. The same two numbers frames.text_page
    gives, so the same rule (takes.is_text) reads them."""
    glyphs, filled, _ = _cells(pixels, width, height)
    return glyphs, filled


def font_text(pixels: list[int], width: int, height: int) -> tuple[int, int]:
    """How much of a Spectrum screen is words, in the ROM's font or the game's own: as
    rom_text, with the cells of a game's own font counted as glyphs too. A font isn't
    known, but its letters repeat: a cell whose letter shape (`letter`) shows on another
    cell as well counts, when FONT_SHAPES shapes or more do (an alphabet, not a few tiles
    or pills over and over). 666's tutorial page, in its own Cyrillic font, read 275 of
    407 cells so and its bike ride 8 of 397; GLAZX's title, attribute graphics the
    generic glyph check read as text (228 of 355 cells), 3 (2026-12-16)."""
    glyphs, filled, shapes = _cells(pixels, width, height)
    repeated = [n for n in shapes.values() if n >= 2]
    if len(repeated) >= FONT_SHAPES:
        glyphs += sum(repeated)
    return glyphs, filled
