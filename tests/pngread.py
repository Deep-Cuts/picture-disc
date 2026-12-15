"""A small PNG reader for the tests: 8-bit RGB and indexed at 1, 2, 4 or 8 bits."""

import struct
import zlib


def chunks(data: bytes) -> list[tuple[bytes, bytes]]:
    assert data[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG"
    out, i = [], 8
    while i < len(data):
        n, = struct.unpack(">I", data[i:i + 4])
        kind, body = data[i + 4:i + 8], data[i + 8:i + 8 + n]
        crc, = struct.unpack(">I", data[i + 8 + n:i + 12 + n])
        assert crc == zlib.crc32(kind + body), f"bad CRC on {kind!r}"
        out.append((kind, body))
        i += 12 + n
    return out


def _paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    return a if pa <= pb and pa <= pc else b if pb <= pc else c


def read(data: bytes) -> dict:
    """{width, height, depth, colour_type, palette, text, pixels (0xRRGGBB ints)}."""
    cs = chunks(data)
    w, h, depth, ctype, _, _, interlace = struct.unpack(">IIBBBBB", dict(cs)[b"IHDR"])
    assert interlace == 0
    palette = []
    if b"PLTE" in dict(cs):
        p = dict(cs)[b"PLTE"]
        palette = [(p[i] << 16) | (p[i + 1] << 8) | p[i + 2] for i in range(0, len(p), 3)]
    text = {}
    for kind, body in cs:
        if kind == b"tEXt":
            k, _, v = body.partition(b"\0")
            text[k.decode("latin-1")] = v.decode("latin-1")
    raw = zlib.decompress(b"".join(b for k, b in cs if k == b"IDAT"))
    bpp = 3 if ctype == 2 else 1
    stride = (w * depth * (3 if ctype == 2 else 1) + 7) // 8
    rows, prev, i = [], bytearray(stride), 0
    for _ in range(h):
        f, line = raw[i], bytearray(raw[i + 1:i + 1 + stride])
        i += 1 + stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b, c = prev[x], prev[x - bpp] if x >= bpp else 0
            line[x] = (line[x] + (0, a, b, (a + b) // 2, _paeth(a, b, c))[f]) & 0xFF
        rows.append(line)
        prev = line
    pixels = []
    for line in rows:
        if ctype == 2:
            pixels += [(line[x] << 16) | (line[x + 1] << 8) | line[x + 2] for x in range(0, w * 3, 3)]
        else:
            per = 8 // depth
            for x in range(w):
                byte = line[x // per]
                shift = 8 - depth * (x % per + 1)
                pixels.append(palette[(byte >> shift) & ((1 << depth) - 1)])
    return {"width": w, "height": h, "depth": depth, "colour_type": ctype,
            "palette": palette, "text": text, "pixels": pixels}
