"""The files on a DOS game's disk images: a CD's ISO 9660 and a floppy's FAT.

A DOS game may come on its disks rather than as files: a CD image (`.iso`, or
a `.cue` with its `.bin` tracks) or a floppy image (`.img`, `.ima`), alone
or beside the files an install left. DOSBox Pure mounts them (dos.launch
writes the IMGMOUNT lines), but the start rules need to know what is on them:
which program to start, and which programs DOS.dat may name. This reads them,
in memory, with no tool: the ISO 9660 directories of a CD's data track (2048
bytes a sector, or 2352 with 16 or 24 bytes before each sector's data on a
raw track), and the FAT12 or FAT16 directories of a floppy (or of the first
partition of a hard disk image). Anything else is a ValueError: the image is
mounted all the same, and only its files go unread.
"""

from __future__ import annotations

import re
import struct
from pathlib import Path, PurePosixPath

CD = (".ISO", ".CUE")
DISK = (".IMG", ".IMA")
ALONE = (".ISO",) + DISK   # an image that is a game by itself (a .cue needs its tracks beside it)
# The floppy sizes DOSBox mounts as a floppy (its DiskGeometryList, in KB): 160K to 2.88M.
FLOPPY_KB = (160, 180, 200, 320, 360, 400, 640, 720, 800, 1200, 1440, 1680, 1722, 1840, 2880)
MOST_FILES = 4096   # files read from one image at most: a bad directory can't loop for ever


def floppy(size: int) -> bool:
    """Whether an image this many bytes is a floppy by its size (FLOPPY_KB), as DOSBox
    takes one, also with a spare 1 KB at the end."""
    return any(size in (kb * 1024, kb * 1024 + 1024) for kb in FLOPPY_KB)


def _name(raw: bytes) -> str:
    return raw.decode("latin-1").upper()


# -- CDs --------------------------------------------------------------------------

class _Sectors:
    """A data track's 2048-byte sectors: an ISO's own, or a raw track's (2352 bytes a
    sector, the data `skip` bytes in)."""

    def __init__(self, data: bytes, size: int = 2048, skip: int = 0):
        self.data, self.size, self.skip = data, size, skip

    def read(self, lba: int, length: int) -> bytes:
        if self.size == 2048:
            out = self.data[lba * 2048:lba * 2048 + length]
        else:
            count = -(-length // 2048)
            block = self.data[lba * self.size:(lba + count) * self.size]   # one read, then its sectors' data
            out = b"".join(block[n * self.size + self.skip:n * self.size + self.skip + 2048]
                           for n in range(count))[:length]
        if len(out) != length:
            raise ValueError("the image ends before a file does")
        return out

    def part(self, lba: int, length: int):
        """A file on the track: its bytes, or for one of dos.BIG or more a stand-in that reads
        them as needed (an ISO's left on disk is a dos.OnDisk of its own, a raw track's a
        Part), so a CD's films and sounds aren't read to find its programs."""
        from .dos import BIG, OnDisk
        if length < BIG:
            return self.read(lba, length)
        if self.size == 2048 and isinstance(self.data, OnDisk):
            if (lba * 2048 + length) > len(self.data):
                raise ValueError("the image ends before a file does")
            return OnDisk(self.data.path, self.data.at + lba * 2048, length)
        return Part(self, lba, length)


class Part:
    """A big file on a raw track (or an image in memory), read from its sectors as needed:
    `len`, slicing, bytes() and `chunks`, as a dos.OnDisk."""

    def __init__(self, track: _Sectors, lba: int, size: int):
        self.track, self.lba, self.size = track, lba, size

    def __len__(self) -> int:
        return self.size

    def __getitem__(self, key):
        if isinstance(key, int):
            return self[key:key + 1][0] if 0 <= key < self.size else bytes(self)[key]
        start, stop, step = key.indices(self.size)
        if step != 1:
            return bytes(self)[key]
        if stop <= start:
            return b""
        skip = start % 2048
        return self.track.read(self.lba + start // 2048, skip + stop - start)[skip:]

    def __bytes__(self) -> bytes:
        return self[:]

    def chunks(self, size: int = 1 << 20):
        for at in range(0, self.size, size):
            yield self[at:at + size]


def iso_files(data: bytes, size: int = 2048, skip: int = 0) -> dict[str, bytes]:
    """The files of an ISO 9660 data track as {DOS path with /, bytes}: an ISO's whole bytes
    (or a dos.OnDisk of them), or a raw track's with its sector `size` and the `skip` before
    each sector's data. A file of dos.BIG or more is a stand-in that reads it as needed
    (_Sectors.part). Raises ValueError when there is no ISO 9660 volume."""
    track = _Sectors(data, size, skip)
    pvd = track.read(16, 2048)
    if pvd[1:6] != b"CD001" or pvd[0] != 1:
        raise ValueError("no ISO 9660 volume")
    root = pvd[156:190]
    out: dict[str, bytes] = {}
    todo = [("", struct.unpack_from("<I", root, 2)[0], struct.unpack_from("<I", root, 10)[0])]
    seen = set()
    while todo:
        folder, lba, length = todo.pop()
        if lba in seen:
            continue
        seen.add(lba)
        block = track.read(lba, length)
        at = 0
        while at < len(block):
            n = block[at]
            if n == 0:   # records don't cross a sector: the rest of this one is empty
                at = (at // 2048 + 1) * 2048
                continue
            rec = block[at:at + n]
            at += n
            if len(rec) < 34:
                break
            name = rec[33:33 + rec[32]]
            if name in (b"\x00", b"\x01"):
                continue
            name = _name(name).split(";")[0].rstrip(".")
            extent, length_ = struct.unpack_from("<I", rec, 2)[0], struct.unpack_from("<I", rec, 10)[0]
            path = f"{folder}{name}"
            if rec[25] & 2:
                todo.append((path + "/", extent, length_))
            else:
                out[path] = track.part(extent, length_)
            if len(out) > MOST_FILES:
                raise ValueError(f"over {MOST_FILES} files")
    return out


def cue_tracks(cue: str) -> list[tuple[str, str]]:
    """A cue sheet's tracks as (file, mode), in order: ("GAME.BIN", "MODE1/2352")."""
    out, current = [], None
    for line in cue.splitlines():
        m = re.match(r'\s*FILE\s+(?:"([^"]+)"|(\S+))', line, re.I)
        if m:
            current = m.group(1) or m.group(2)
            continue
        m = re.match(r"\s*TRACK\s+\d+\s+(\S+)", line, re.I)
        if m and current is not None:
            out.append((current, m.group(1).upper()))
    return out


def first_data(cue: str) -> str | None:
    """The file of a cue sheet's first data track (its first track, when every one is audio),
    as the cue names it; None for a cue with no tracks. A disc is keyed by this track's sha1,
    as libretro-database's Redump DATs name a disc and Liner Notes keys one: their one entry
    a disc is its first data track (a PC Engine CD's Track 02, after the audio warning)."""
    tracks = cue_tracks(cue)
    data = [f for f, mode in tracks if mode != "AUDIO"] or [f for f, _ in tracks]
    return data[0] if data else None


def cue_paths(cue: Path) -> dict[str, Path]:
    """The files a cue sheet on disk names, beside it or in a folder under it: {the name as
    the cue writes it: its path}, each once, in its order. A name that differs only in case
    from the file's finds it too. Raises ValueError for a file that isn't there or isn't
    under the cue's folder."""
    cue = Path(cue)
    out: dict[str, Path] = {}
    for name, _ in cue_tracks(cue.read_bytes().decode("latin-1")):
        rel = PurePosixPath(name.replace("\\", "/"))
        if rel.is_absolute() or ".." in rel.parts:
            raise ValueError(f"the cue's {name} isn't beside it")
        p = cue.parent.joinpath(*rel.parts)
        if not p.is_file():
            folder = p.parent
            same = [q for q in (folder.iterdir() if folder.is_dir() else ())
                    if q.name.lower() == p.name.lower() and q.is_file()]
            if len(same) != 1:
                raise ValueError(f"the cue's {name} isn't there")
            p = same[0]
        out[name] = p
    return out


def cue_files(cue: str, files: dict[str, bytes], folder: str = "") -> list[str]:
    """The files a cue sheet in `folder` names, as the dump's paths (case as DOS sees it)."""
    names = []
    for f, _ in cue_tracks(cue):
        path = (folder + f.replace("\\", "/")).upper()
        if path in files and path not in names:
            names.append(path)
    return names


def cd_files(path: str, files: dict[str, bytes]) -> dict[str, bytes]:
    """The files on a CD image in a game's files: an .ISO, or a .CUE's first data track.
    Raises ValueError when they can't be read."""
    if path.endswith(".ISO"):
        return iso_files(files[path])
    folder = path.rpartition("/")[0]
    folder = folder + "/" if folder else ""
    for f, mode in cue_tracks(bytes(files[path]).decode("latin-1")):
        if mode == "AUDIO":
            continue
        track = (folder + f.replace("\\", "/")).upper()
        if track not in files:
            raise ValueError(f"the cue's {f} isn't there")
        if mode in ("MODE1/2048", "MODE2/2048"):
            return iso_files(files[track])
        if mode in ("MODE1/2352", "MODE2/2352"):
            return iso_files(files[track], 2352, 16 if mode == "MODE1/2352" else 24)
        raise ValueError(f"a {mode} track")
    raise ValueError("no data track")


# -- floppies and hard disks ----------------------------------------------------------

def fat_files(data: bytes) -> dict[str, bytes]:
    """The files of a FAT12 or FAT16 image as {DOS path with /, bytes}: a floppy, or a hard
    disk's first partition. Raises ValueError for anything else (a booter's own format)."""
    base = 0
    if not _bpb(data):
        if data[510:512] != b"\x55\xaa":
            raise ValueError("no FAT volume")
        for e in range(4):   # a hard disk: its partitions, FAT12 and FAT16 ones
            entry = data[446 + 16 * e:462 + 16 * e]
            if entry[4] in (0x01, 0x04, 0x06, 0x0E):
                base = struct.unpack_from("<I", entry, 8)[0] * 512
                break
        if not base or not _bpb(data[base:]):
            raise ValueError("no FAT volume")
    vol = memoryview(data)[base:]
    bps, spc, reserved, fats, roots, total16, _, spf = struct.unpack_from("<HBHBHHBH", vol, 11)
    total = total16 or struct.unpack_from("<I", vol, 32)[0]
    root_at = (reserved + fats * spf) * bps
    data_at = root_at + roots * 32
    clusters = (total * bps - data_at) // (spc * bps)
    fat = bytes(vol[reserved * bps:(reserved + spf) * bps])
    twelve = clusters < 4085
    if clusters >= 65525:
        raise ValueError("FAT32")
    last = 0xFF8 if twelve else 0xFFF8

    def next_(c: int) -> int:
        if twelve:
            v = struct.unpack_from("<H", fat, c * 3 // 2)[0]
            return v >> 4 if c & 1 else v & 0xFFF
        return struct.unpack_from("<H", fat, c * 2)[0]

    def chain(c: int, length: int | None) -> bytes:
        out, seen = bytearray(), set()
        while 2 <= c < last and c not in seen and (length is None or len(out) < length):
            seen.add(c)
            at = data_at + (c - 2) * spc * bps
            out += vol[at:at + spc * bps]
            c = next_(c)
        return bytes(out if length is None else out[:length])

    out: dict[str, bytes] = {}
    todo = [("", bytes(vol[root_at:data_at]))]
    while todo:
        folder, entries = todo.pop()
        for at in range(0, len(entries) - 31, 32):
            e = entries[at:at + 32]
            if e[0] == 0:
                break
            attr = e[11]
            if e[0] == 0xE5 or attr & 0x08 or attr == 0x0F:
                continue   # deleted, the volume's label, a long name's piece
            stem, ext = _name(e[0:8]).rstrip(), _name(e[8:11]).rstrip()
            if stem in (".", ".."):
                continue
            name = f"{folder}{stem}{'.' + ext if ext else ''}"
            first, size = struct.unpack_from("<H", e, 26)[0], struct.unpack_from("<I", e, 28)[0]
            if attr & 0x10:
                todo.append((name + "/", chain(first, None)))
            else:
                out[name] = chain(first, size)
            if len(out) > MOST_FILES:
                raise ValueError(f"over {MOST_FILES} files")
    return out


def _bpb(data) -> bool:
    """Whether a boot sector holds a FAT BIOS parameter block this module can read."""
    if len(data) < 512:
        return False
    bps, spc, reserved, fats, roots, _, _, spf = struct.unpack_from("<HBHBHHBH", data, 11)
    return bps in (512, 1024, 2048, 4096) and spc in (1, 2, 4, 8, 16, 32, 64, 128) and reserved >= 1 \
        and fats in (1, 2) and spf >= 1 and roots >= 16


def disk_files(path: str, files: dict[str, bytes]) -> dict[str, bytes]:
    """The files on a floppy or hard disk image in a game's files. Raises ValueError."""
    return fat_files(files[path])
