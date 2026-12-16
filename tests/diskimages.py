"""Disk images built for the tests from files: an ISO 9660 CD, a FAT12 floppy, a booter.

Only as much of each format as picturedisc/images.py and DOSBox Pure read: files at the
top of the disk (no folders on a CD), 8.3 names, no long names, no dates that mean
anything. No freely licensed DOS game came on a disk image (2026-12-16), so the tests
put their own small programs on one.
"""

import struct

SECTOR = 2048


def _both16(n: int) -> bytes:
    return struct.pack("<H", n) + struct.pack(">H", n)


def _both32(n: int) -> bytes:
    return struct.pack("<I", n) + struct.pack(">I", n)


def _record(name: bytes, lba: int, size: int, folder: bool) -> bytes:
    body = (bytes([0]) + _both32(lba) + _both32(size) + bytes(7) + bytes([2 if folder else 0, 0, 0])
            + _both16(1) + bytes([len(name)]) + name)
    rec = bytes([len(body) + 1 + (len(body) + 1) % 2]) + body
    return rec + bytes(rec[0] - len(rec))


def iso(files: dict[str, bytes], label: str = "PDTEST") -> bytes:
    """An ISO 9660 image holding `files` (8.3 names) at its top."""
    names = sorted(files)
    root_lba, first = 20, 21
    at, placed = first, {}
    for n in names:
        placed[n] = at
        at += max(1, -(-len(files[n]) // SECTOR))
    root = _record(b"\x00", root_lba, SECTOR, True) + _record(b"\x01", root_lba, SECTOR, True)
    for n in names:
        root += _record(f"{n};1".encode(), placed[n], len(files[n]), False)
    assert len(root) <= SECTOR, "one sector of directory"
    pvd = bytearray(SECTOR)
    pvd[0:7] = b"\x01CD001\x01"
    pvd[40:72] = label.ljust(32).encode()
    pvd[80:88] = _both32(at)
    pvd[120:124] = _both16(1)
    pvd[124:128] = _both16(1)
    pvd[128:132] = _both16(SECTOR)
    pvd[132:140] = _both32(10)
    pvd[140:144] = struct.pack("<I", 18)
    pvd[148:152] = struct.pack(">I", 19)
    pvd[156:190] = _record(b"\x00", root_lba, SECTOR, True)
    pvd[881] = 1
    end = bytearray(SECTOR)
    end[0:7] = b"\xffCD001\x01"
    path_l = bytes([1, 0]) + struct.pack("<I", root_lba) + struct.pack("<H", 1) + b"\x00\x00"
    path_m = bytes([1, 0]) + struct.pack(">I", root_lba) + struct.pack(">H", 1) + b"\x00\x00"
    out = bytearray(at * SECTOR)
    for lba, block in ((16, pvd), (17, end), (18, path_l), (19, path_m), (root_lba, root)):
        out[lba * SECTOR:lba * SECTOR + len(block)] = block
    for n in names:
        out[placed[n] * SECTOR:placed[n] * SECTOR + len(files[n])] = files[n]
    return bytes(out)


def raw_track(image: bytes, skip: int = 16) -> bytes:
    """An ISO's sectors as a raw 2352-byte track (MODE1/2352): `skip` bytes before each
    sector's data, the rest after it left empty."""
    return b"".join(bytes(skip) + image[i:i + SECTOR] + bytes(2352 - skip - SECTOR)
                    for i in range(0, len(image), SECTOR))


def floppy(files: dict[str, bytes], boot: bytes = b"") -> bytes:
    """A 1.44 MB FAT12 floppy holding `files` (8.3 names) at its top. `boot` is code put
    after the BIOS parameter block (a boot sector that prints and stops)."""
    total, spf, roots = 2880, 9, 224
    sector = bytearray(512)
    sector[0:3] = b"\xeb\x3c\x90"
    sector[3:11] = b"PDTEST  "
    sector[11:32] = struct.pack("<HBHBHHBHHHI", 512, 1, 1, 2, roots, total, 0xF0, spf, 18, 2, 0)
    sector[36:62] = struct.pack("<BBBI", 0, 0, 0x29, 0x12345678) + b"PDTEST     FAT12   "
    sector[62:62 + len(boot)] = boot
    sector[510:512] = b"\x55\xaa"
    fat = [0xFF0, 0xFFF]
    root = bytearray(roots * 32)
    data = bytearray()
    for k, name in enumerate(sorted(files)):
        stem, _, ext = name.partition(".")
        content = files[name]
        clusters = max(1, -(-len(content) // 512))
        start = len(fat)
        fat += [start + c + 1 for c in range(clusters - 1)] + [0xFFF]
        entry = stem.ljust(8).encode() + ext.ljust(3).encode() + bytes([0x20]) + bytes(14)
        entry += struct.pack("<HI", start, len(content))
        root[k * 32:k * 32 + 32] = entry
        data += content + bytes(clusters * 512 - len(content))
    table = bytearray(spf * 512)
    for c, v in enumerate(fat):
        at = c * 3 // 2
        if c & 1:
            table[at] = (table[at] & 0x0F) | ((v & 0x0F) << 4)
            table[at + 1] = v >> 4
        else:
            table[at] = v & 0xFF
            table[at + 1] = (table[at + 1] & 0xF0) | (v >> 8)
    image = bytes(sector) + bytes(table) * 2 + bytes(root) + bytes(data)
    return image + bytes(total * 512 - len(image))


# A boot sector's code: print BOOTED through the BIOS (INT 10h, AH=0Eh) and stop.
#   the jump over the parameter block lands here (0x7C3E): xor ax,ax / mov ds,ax / xor bx,bx /
#   mov si,msg / next: lodsb / or al,al / jz $ / mov ah,0Eh / int 10h / jmp next; msg (0x7C52):
#   "BOOTED", 0
BOOTED = bytes.fromhex("31 c0 8e d8 31 db be 52 7c ac 08 c0 74 fe b4 0e cd 10 eb f5") + b"BOOTED\x00"
