"""Frames as 0xRRGGBB pixels: conversion, the per-sample measures, the take id, PNG.

Everything here is plain Python on lists of ints, so it can be tested
without a core. A frame is `width * height` ints, row by row, each 0xRRGGBB.
"""

from __future__ import annotations

import hashlib
import struct
import sys
import zlib
from array import array
from collections import Counter

from .core import PIXEL_0RGB1555, PIXEL_RGB565, PIXEL_XRGB8888, Frame

GRID = 2          # measures look at every second pixel each way
BLANK = 0.97      # bg share at or over this is a blank screen

# -- conversion ----------------------------------------------------------------

_tables: dict[int, list[int]] = {}


def _table(fmt: int) -> list[int]:
    """16-bit pixel -> 0xRRGGBB, each channel widened by repeating its top bits."""
    t = _tables.get(fmt)
    if t is None:
        t = []
        for p in range(1 << 16):
            if fmt == PIXEL_RGB565:
                r, g, b = p >> 11, (p >> 5) & 0x3F, p & 0x1F
                r, g, b = (r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)
            else:
                r, g, b = (p >> 10) & 0x1F, (p >> 5) & 0x1F, p & 0x1F
                r, g, b = (r << 3) | (r >> 2), (g << 3) | (g >> 2), (b << 3) | (b >> 2)
            t.append((r << 16) | (g << 8) | b)
        _tables[fmt] = t
    return t


def step(width: int, halve: int) -> int:
    """How far apart the pixels the measures read are: 2 for a frame `halve` wide or wider
    (a DOS game's 640 by 400 text mode, read as 320 by 200), else 1."""
    return 2 if halve and width >= halve else 1


def to_rgb(frame: Frame, every: int = 1) -> list[int]:
    """A core's frame (any of libretro's three formats, any pitch) as 0xRRGGBB ints; with
    `every`, only every `every`-th pixel each way (a frame `every` times smaller)."""
    w, h, pitch = frame.width, frame.height, frame.pitch
    if frame.format == PIXEL_XRGB8888:
        size, code = 4, "I"
    elif frame.format in (PIXEL_RGB565, PIXEL_0RGB1555):
        size, code = 2, "H"
    else:
        raise ValueError(f"unknown pixel format {frame.format}")
    row = w * size
    if pitch == row and every == 1:
        raw = frame.data[:row * h]
    else:
        raw = b"".join(frame.data[y * pitch:y * pitch + row] for y in range(0, h, every))
    px = array(code)  # libretro pixels are native-endian 16 or 32-bit words, as array reads them
    px.frombytes(raw)
    if every > 1:
        px = px[::every] if w % every == 0 else \
            array(code, (v for y in range(0, len(px), w) for v in px[y:y + w:every]))
    if size == 4:
        return [p & 0xFFFFFF for p in px]
    t = _table(frame.format)
    return [t[p] for p in px]


# -- Game Boy greys ------------------------------------------------------------

LIBRETRO_GREYS = (0xFFFFFF, 0xAAAAAA, 0x555555, 0x000000)


def snap_greys(pixels: list[int], tolerance: int = 8) -> list[int]:
    """An original Game Boy screen in the core's greys (gambatte gives fffbff, a5a2a5,
    525152, 000000) snapped to libretro-thumbnails' four. Left alone unless every
    colour is within `tolerance` of one of the four on every channel."""
    mapping = {}
    for c in set(pixels):
        for g in LIBRETRO_GREYS:
            if all(abs(((c >> s) & 0xFF) - ((g >> s) & 0xFF)) <= tolerance for s in (16, 8, 0)):
                mapping[c] = g
                break
        else:
            return pixels
    if all(c == g for c, g in mapping.items()):
        return pixels
    return [mapping[p] for p in pixels]


# -- measures ------------------------------------------------------------------

def grid(pixels: list[int], width: int, height: int, step: int = GRID) -> list[list[int]]:
    """Every `step`-th pixel each way, as rows."""
    return [pixels[y * width:(y + 1) * width:step] for y in range(0, height, step)]


def inner(pixels: list[int], width: int, height: int, size: tuple[int, int] | None):
    """The `size` (width, height) in the middle of a frame, as (pixels, width, height): a
    Spectrum's screen inside its border. The frame as it is with no size, or one it can't hold."""
    if size is None or (width, height) == tuple(size) or width < size[0] or height < size[1]:
        return pixels, width, height
    w, h = size
    x0, y0 = (width - w) // 2, (height - h) // 2
    out = []
    for y in range(y0, y0 + h):
        out.extend(pixels[y * width + x0:y * width + x0 + w])
    return out, w, h


def measures(pixels: list[int], width: int, height: int, previous: list[list[int]] | None = None,
             cell: int = 0):
    """The per-sample measures (design section 6) and this sample's grid, for the next diff.

    bg: share of the grid in its most common colour (BLANK and up is blank); with `cell`,
      the share of the cell-by-cell squares holding nothing but that colour (empty_cells).
    detail: share of neighbouring grid cells, across and down, that differ.
    colours: distinct colours in the whole frame.
    diff: share of grid cells that changed since `previous` (1.0 with none).
    """
    g = grid(pixels, width, height)
    cells = sum(len(r) for r in g)
    counts = Counter()
    for r in g:
        counts.update(r)
    bg = counts.most_common(1)[0][1] / cells if cells else 1.0
    if cell and cells:
        bg = empty_cells(g, counts.most_common(1)[0][0], max(1, cell // GRID))
    pairs = differ = 0
    for i, r in enumerate(g):
        pairs += len(r) - 1
        differ += sum(a != b for a, b in zip(r, r[1:]))
        if i + 1 < len(g):
            pairs += len(r)
            differ += sum(a != b for a, b in zip(r, g[i + 1]))
    if previous is None or len(previous) != len(g):
        diff = 1.0
    else:
        diff = sum(a != b for r, p in zip(g, previous) for a, b in zip(r, p)) / cells
    return {
        "bg": round(bg, 4),
        "detail": round(differ / pairs, 4) if pairs else 0.0,
        "colours": len(set(pixels)),
        "diff": round(diff, 4),
    }, g


def empty_cells(g: list[list[int]], top: int, k: int) -> float:
    """The share of the k by k squares of grid `g` that hold only the colour `top`. A
    Spectrum's menu of a few words on black is 2% ink by pixels, blank by BLANK, and 8 to 12%
    of its 8 by 8 attribute cells (A World of One-Way's, 2026-12-16)."""
    rows, cols = len(g) // k, len(g[0]) // k if g else 0
    if not rows or not cols:
        return 1.0
    empty = 0
    for cy in range(rows):
        # each column of the band: whether any of its k points shows something
        band = [any(col) for col in zip(*([v != top for v in r[:cols * k]] for r in g[cy * k:(cy + 1) * k]))]
        empty += sum(not any(band[cx * k:(cx + 1) * k]) for cx in range(cols))
    return empty / (rows * cols)


# -- identity ------------------------------------------------------------------

def rgb_bytes(pixels: list[int]) -> bytes:
    """Pixels as packed R, G, B bytes."""
    a = array("I", pixels)
    if sys.byteorder == "little":
        a.byteswap()   # now 00 RR GG BB in memory
    raw = a.tobytes()
    out = bytearray(len(pixels) * 3)
    out[0::3] = raw[1::4]
    out[1::3] = raw[2::4]
    out[2::3] = raw[3::4]
    return bytes(out)


def take_id(width: int, height: int, pixels: list[int]) -> str:
    """A take's id: the first 16 hex digits of the sha256 of its width and height
    (two big-endian 32-bit ints) and its RGB pixels. It doesn't depend on the PNG
    encoder, the recipe or the rank, so the same picture has the same id anywhere."""
    h = hashlib.sha256(struct.pack(">II", width, height))
    h.update(rgb_bytes(pixels))
    return h.hexdigest()[:16]


def credit(system: str, sha1: str) -> str:
    """The line every frame carries in its PNG (design section 10)."""
    return (f"Captured by Picture Disc from a verified dump, {system} sha1:{sha1}. "
            "The game belongs to its publisher.")


# -- PNG -------------------------------------------------------------------------

def _chunk(kind: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(width: int, height: int, pixels: list[int], comment: str | None = None) -> bytes:
    """A PNG written with zlib alone: indexed at 1, 2, 4 or 8 bits when the frame has
    256 colours or fewer (as libretro-thumbnails' are), else 8-bit RGB. `comment`
    goes in a tEXt chunk with the keyword Comment."""
    if len(pixels) != width * height:
        raise ValueError("pixel count doesn't match the size")
    palette = sorted(set(pixels))
    rows = []
    if len(palette) <= 256:
        depth = 1 if len(palette) <= 2 else 2 if len(palette) <= 4 else 4 if len(palette) <= 16 else 8
        index = {c: i for i, c in enumerate(palette)}
        per = 8 // depth
        for y in range(height):
            idx = [index[p] for p in pixels[y * width:(y + 1) * width]]
            if depth == 8:
                rows.append(b"\x00" + bytes(idx))
                continue
            packed = bytearray()
            for x in range(0, width, per):
                byte = 0
                for i, v in enumerate(idx[x:x + per]):
                    byte |= v << (8 - depth * (i + 1))
                packed.append(byte)
            rows.append(b"\x00" + bytes(packed))
        header = struct.pack(">IIBBBBB", width, height, depth, 3, 0, 0, 0)
        extra = _chunk(b"PLTE", rgb_bytes(palette))
    else:
        rgb = rgb_bytes(pixels)
        stride = width * 3
        rows = [b"\x00" + rgb[y * stride:(y + 1) * stride] for y in range(height)]
        header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
        extra = b""
    if comment:
        extra += _chunk(b"tEXt", b"Comment\x00" + comment.encode("latin-1"))
    return (b"\x89PNG\r\n\x1a\n" + _chunk(b"IHDR", header) + extra
            + _chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + _chunk(b"IEND", b""))


# -- pixel rules: pages of text and known screens ------------------------------------

TILE = 8              # the consoles' and computers' character cell
TEXT_MARGIN = 16      # pixels at each edge a page of text is judged without: borders, a status bar
SCREEN_COLS, SCREEN_ROWS, SCREEN_BITS = 16, 12, 3


def text_page(pixels: list[int], width: int, height: int) -> tuple[int, int]:
    """How much of a screen is font glyphs, without knowing the font: (glyph cells, cells
    with anything on them), over 8 by 8 cells. A glyph cell holds the screen's most common
    colour and one other, the other covering 4 to 40 of its 64 pixels: a letter. A big
    logo, a sprite or a scene fills cells, or draws them in three colours or more.

    The cells start where the text does: the row and column, of the eight, with the least
    on them is the gap between letters, so a C64 screen inside its border lines up as a
    console's does from (0, 0). Cells within TEXT_MARGIN of an edge aren't counted: Nova's
    main menu, a page of text in a patterned frame, counted as 33% glyphs with its frame
    and 98% without it (2026-12-15)."""
    counts = Counter(pixels)
    bg = counts.most_common(1)[0][0] if counts else 0
    rows, cols = [0] * TILE, [0] * TILE
    for y in range(height):
        line = pixels[y * width:(y + 1) * width]
        for x, c in enumerate(line):
            if c != bg:
                rows[y % TILE] += 1
                cols[x % TILE] += 1
    oy = (min(range(TILE), key=rows.__getitem__) + 1) % TILE
    ox = (min(range(TILE), key=cols.__getitem__) + 1) % TILE
    glyphs = filled = 0
    first_y, first_x = oy + (TEXT_MARGIN - oy + TILE - 1) // TILE * TILE, ox + (TEXT_MARGIN - ox + TILE - 1) // TILE * TILE
    for ty in range(first_y, height - TEXT_MARGIN - TILE + 1, TILE):
        for tx in range(first_x, width - TEXT_MARGIN - TILE + 1, TILE):
            cell = Counter()
            for y in range(ty, ty + TILE):
                cell.update(pixels[y * width + tx:y * width + tx + TILE])
            ink = TILE * TILE - cell.get(bg, 0)
            if ink == 0:
                continue
            filled += 1
            if len(cell) == 2 and bg in cell and 4 <= ink <= 40:
                glyphs += 1
    return glyphs, filled


STRIPE = 2   # rows a colour has to cover in the border to count as a bar (bars)


def bars(pixels: list[int], width: int, height: int, side: int) -> int:
    """How many colours stripe the border: the colours that fill STRIPE rows or more of
    the `side` pixels at each edge, each such row one colour across both. A game keeps its
    border one colour, or two with a split for its panel; a crack intro rolls raster bars
    through it, a line of colour every few rows. Rows a sprite or a mid-line change cuts
    across aren't counted. 0 with no border to look at."""
    if side <= 0 or 2 * side >= width:
        return 0
    rows: dict[int, int] = {}
    for y in range(height):
        left = pixels[y * width:y * width + side]
        right = pixels[(y + 1) * width - side:(y + 1) * width]
        c = left[0]
        if left.count(c) == side and right.count(c) == side:
            rows[c] = rows.get(c, 0) + 1
    return sum(n >= STRIPE for n in rows.values())


def screen(pixels: list[int], width: int, height: int) -> str:
    """A screen's coarse signature, for known bad screens (a machine's READY prompt, a
    core's boot logo): the frame shrunk to a 16 by 12 grid of mean colours, three bits a
    channel, as 576 octal digits (red, green, blue of each cell, row by row). Kept whole
    rather than hashed, so a match can allow a few cells to differ: a blinking cursor
    moves its cell's mean across a step more often than not."""
    out = []
    for gy in range(SCREEN_ROWS):
        y0, y1 = gy * height // SCREEN_ROWS, (gy + 1) * height // SCREEN_ROWS
        for gx in range(SCREEN_COLS):
            x0, x1 = gx * width // SCREEN_COLS, (gx + 1) * width // SCREEN_COLS
            r = g = b = n = 0
            for y in range(y0, y1):
                for c in pixels[y * width + x0:y * width + x1]:
                    r += c >> 16
                    g += (c >> 8) & 0xFF
                    b += c & 0xFF
                n += x1 - x0
            shift = 8 - SCREEN_BITS
            out.append(f"{(r // n) >> shift}{(g // n) >> shift}{(b // n) >> shift}" if n else "000")
    return "".join(out)


def screens_apart(a: str, b: str) -> int:
    """How many of two coarse signatures' cells differ (all of them when the sizes don't match)."""
    cells = SCREEN_COLS * SCREEN_ROWS
    if len(a) != 3 * cells or len(b) != 3 * cells:
        return cells
    return sum(a[k:k + 3] != b[k:k + 3] for k in range(0, 3 * cells, 3))
