"""Snake as a .z80 snapshot, made from its own tape for the tests (2026-12-16).

No openly licensed Spectrum game shipped as a snapshot was found whose art and music
are clearly its author's own (docs/zx.md, Tests), so the test snapshot is made from
Snake 1.01 (MIT, tests/roms/snake): its tape run under the pinned Fuse for FRAMES
frames, to its menu, the core's state saved (Fuse saves an SZX snapshot) and
rewritten as a 48K .z80, version 3. A .z80 holds the 48K of RAM and the registers,
none of the ROM. `szx_to_z80` is the rewriting; run this file with the cores folder to
make tests/roms/snakez80/snake-1.01.z80 again (the same bytes at the pin):

    python3 tests/zxsnap.py --cores DIR
"""

from __future__ import annotations

import argparse
import struct
import sys
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TAPE = ROOT / "tests" / "roms" / "snake" / "snake-1.01.tzx"
OUT = ROOT / "tests" / "roms" / "snakez80" / "snake-1.01.z80"
FRAMES = 250   # the tape loaded and the game's menu up


def chunks(szx: bytes):
    """An SZX file's blocks, (id, body)."""
    if szx[:4] != b"ZXST":
        raise ValueError("not an SZX snapshot")
    i = 8
    while i + 8 <= len(szx):
        cid, size = szx[i:i + 4], struct.unpack_from("<I", szx, i + 4)[0]
        if cid == b"\0\0\0\0":   # the core's state is padded to a fixed size
            break
        yield cid, szx[i + 8:i + 8 + size]
        i += 8 + size


def szx_to_z80(szx: bytes) -> bytes:
    """A 48K SZX snapshot as a .z80, version 3, its pages stored uncompressed."""
    regs, border, pages = None, 0, {}
    for cid, body in chunks(szx):
        if cid == b"Z80R":
            regs = body
        elif cid == b"SPCR":
            border = body[0]
        elif cid == b"RAMP":
            flags, page = struct.unpack_from("<HB", body)
            pages[page] = zlib.decompress(body[3:]) if flags & 1 else body[3:]
    if regs is None or not {0, 2, 5} <= set(pages):
        raise ValueError("not a 48K snapshot")
    af, bc, de, hl, af2, bc2, de2, hl2, ix, iy, sp, pc = struct.unpack_from("<12H", regs)
    i, r, iff1, iff2, im = regs[24:29]
    head = bytearray(30)
    head[0], head[1] = af >> 8, af & 0xFF
    struct.pack_into("<HHHH", head, 2, bc, hl, 0, sp)   # PC 0: the extra header follows
    head[10], head[11], head[12] = i, r & 0x7F, (r >> 7) | (border & 7) << 1
    struct.pack_into("<HHHH", head, 13, de, bc2, de2, hl2)
    head[21], head[22] = af2 >> 8, af2 & 0xFF
    struct.pack_into("<HH", head, 23, iy, ix)
    head[27], head[28], head[29] = int(bool(iff1)), int(bool(iff2)), im & 3
    extra = bytearray(54)   # version 3: PC, then hardware 0 (a 48K), the rest left 0
    struct.pack_into("<H", extra, 0, pc)
    out = bytes(head) + struct.pack("<H", len(extra)) + bytes(extra)
    for page, ram in ((8, 5), (4, 2), (5, 0)):   # 0x4000, 0x8000 and 0xC000
        out += struct.pack("<HB", 0xFFFF, page) + pages[ram]
    return out


def make(cores: Path) -> bytes:
    """The snapshot's bytes, from the tape under the cores folder's fuse."""
    sys.path.insert(0, str(ROOT))
    from picturedisc import core, library
    dump = library.read(TAPE)
    system = dump.system
    with tempfile.TemporaryDirectory() as here:
        c = core.Core(cores / f"{system.core}_libretro.so", here, dict(system.options), system.pads, system.wiring)
        try:
            c.load(dump.data, "game.tzx", None)
            c.run(FRAMES)
            return szx_to_z80(c.save())
        finally:
            c.close()


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--cores", required=True, help="folder with fuse_libretro.so at its pin")
    ap.add_argument("--out", default=str(OUT))
    args = ap.parse_args()
    Path(args.out).write_bytes(make(Path(args.cores)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
