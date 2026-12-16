"""DOS: a game is a folder of files, and something in it has to be started.

A DOS game comes as a zip (or DOSBox Pure's `.dosz`, a zip by another
name) or as the folder itself. DOSBox Pure mounts a zip as drive C:, so the
runner hands it one, built here in memory from the game's files:

- **The files, as DOS sees them.** Names upper-cased (DOS is blind to case),
  a folder that holds everything else dropped (`KEEN/KEEN1.EXE` and
  `KEEN1.EXE` are one game), a Mac's `__MACOSX` and `.DS_Store` left out.
  The zip is stored, not compressed, in name order, every file dated
  1980-01-01, so the same files always give the same bytes. UNPACKED caps
  what is read into memory. A file of BIG or more (a CD image, its tracks)
  stays where it is and is read from there as needed (OnDisk), up to
  ON_DISK in all: the zip is written to the core's folder a piece at a time
  (write_dosz), and the core reads it from there.
- **The dump's hash is its files', not its zip's.** No public list names a
  DOS zip (libretro-database's DOS.dat names a game's main program by CRC
  and size), and a zip's bytes change every time someone packs it again. So
  a DOS dump's sha1 is the sha1 of its manifest: a line for each file, its
  DOS path, its size and its own sha1, in name order (`manifest`). A zip,
  the same zip packed again and the folder it came from have one hash. A
  game that is one CD and nothing else is keyed by the CD's first data
  track instead, as a disc is (`dump_key`).
- **What to start** (`start`). A per-dump script's `start` first; else the
  game's own `dosbox.conf` when its [autoexec] runs something (DOSBox Pure
  reads it and runs its autoexec, CLOCK put first: `with_clock`); else a
  `DOSBOX.BAT` at the top, which DOSBox Pure runs; else the one
  program it finds: a DOS `.exe`, `.com` or `.bat` (a Windows program isn't
  one) that isn't a setup, installer, readme viewer, order form, DOS
  extender, driver or archiver (NOT_THE_GAME), and isn't in a folder of
  sources, documents or tools (NOT_IN). Of several, a batch file that runs
  another of them and that none runs is the way in; then the ones nearest
  the top; then the one named as the dump is; then a START, PLAY, GO, RUN
  or GAME; then the one program libretro-database's DOS.dat names as a
  game's main program, by its CRC32 and size (`named`, the kept list
  lists.PROGRAMS). Still several is `NoStart`: the dump needs a script
  naming one.
  The runner then adds a `DOSBOX.BAT` that sets the clock (CLOCK), changes
  to the program's folder and runs it, which DOSBox Pure starts in place of
  its own menu. A `dosbox.conf` with no [autoexec] lines still sets the
  machine up (its cycles, its sound card) for that start.
- **Disk images** (`drives`, images.py). A game on its disks (a CD image, a
  .cue with its tracks, a floppy image), alone or beside its files, has the
  first CD mounted as D: and the first floppy as A: by IMGMOUNT lines in
  that `DOSBOX.BAT` (DOSBox Pure mounts a game's images itself only when it
  shows its own menu). The program is looked for among the game's own files
  first, then on the CD, then on the floppy, by the same rules; a floppy with
  no program on it is booted (BOOT), as a game that is its own system.

The screen's text (`text`, `letters`). A DOS program that writes through the
BIOS draws its characters from the VGA card's own font: 8 by 16 in the 80
by 25 text mode, 8 by 14 on an EGA, 8 by 8 in 320 by 200. DOSBox Pure
draws text mode 640 pixels wide, so the cells sit on an 8 pixel grid from
the top left. FONT keeps a fingerprint of each printable character of
DOSBox's font in those three sizes (never the font: only the first 8 hex
digits of the sha256 of its rows), so a cell can be read as a letter.
A page of words (a prompt, a setup menu, a DOS error) is mostly letters; a
text mode title drawn in blocks, shades and lines (ANSI art) is not, so it
is kept as a title while the page of words is turned down as `text`. The
box-drawing characters (BOX) framing a page count for neither, and in text
mode a cell of one colour for nothing, so a framed dialog on a coloured
screen still reads as the page of words it is. Games that print through the BIOS in a graphics
mode use the same font, so their words are read too.
"""

from __future__ import annotations

import hashlib
import io
import re
import struct
import zipfile
import zlib
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

UNPACKED = 64 * 1024 * 1024   # the most of a game's files read into memory (design: the in-memory .dosz)
BIG = 16 * 1024 * 1024        # a file this big or bigger is read from where it lies (OnDisk), not into memory
ON_DISK = 2048 * 1024 * 1024  # the most a game's files left on disk may come to (two CDs and more)
CHUNK = 1024 * 1024           # read this much at a time from a file left on disk
DATE = (1980, 1, 1, 0, 0, 0)  # every file in the zip the core gets: the same files, the same bytes
PROGRAMS = (".EXE", ".COM", ".BAT")
JUNK = re.compile(r"(^|/)(__MACOSX/|\.DS_STORE$|THUMBS\.DB$)")

# Programs that aren't the way into a game, by name without the extension: setup and
# install, sound and joystick setup, readme viewers, order forms, DOS extenders, drivers,
# memory managers and archivers. A name starting with one of PREFIXES counts too.
NOT_THE_GAME = frozenset("""
SETUP INSTALL INSTAL INSTALLR UNINSTAL UNINST DEINSTAL CONFIG CONFIGUR CONFIGURE SETSOUND
SNDSETUP SOUNDSET SETBLAST SETMIDI SETUPSND SETJOY CALIBRAT SETCARD SETMODE SOUND
README READ READ_ME READTHIS READMOI LIESMICH VIEW VIEWER VIEWDOC SHOWDOC MANUAL HELP HELPME
INFO ORDER ORDERFRM REGISTER REGISTR CATALOG CATALOGU VENDOR SYSOP BBS UPGRADE PATCH
DOS4GW DOS32A PMODEW CWSDPMI CWSDSTUB UNIVBE VBEPLUS LOADFIX EMM386 HIMEM SMARTDRV MSCDEX
MOUSE CTMOUSE GMOUSE GO32 GO32-V2 PKUNZIP PKZIP UNZIP ZIP LHA ARJ RAR UNRAR LZEXE PKLITE DIET
DEBUG EDIT FORMAT SHARE KEYB MODE CHOICE XCOPY DELTREE DEICE
""".split())
PREFIXES = ("SETUP", "INSTAL", "UNINST", "README", "CONFIG")
# Folders whose programs aren't the way in: sources, documents, a FreeDOS package's
# APPINFO and BATLINKS (whose batch files run the game from where FreeDOS installs it),
# tools and drivers.
NOT_IN = frozenset("SOURCE SOURCES SRC APPINFO BATLINKS LINKS DOC DOCS UTIL UTILS TOOLS "
                   "DRIVER DRIVERS EXTRAS".split())
LAUNCHERS = ("START", "PLAY", "GO", "RUN", "GAME")


class NoStart(ValueError):
    """No one program to start: none, or several the rules can't choose between."""

    def __init__(self, message: str, programs: list[str]):
        super().__init__(message)
        self.programs = programs


# -- the game's files --------------------------------------------------------------

class OnDisk:
    """A file's bytes left where they are: `size` bytes from `at` in the file `path` (a CD
    image, or one stored in a zip). Slicing reads them; `len` is their size; bytes() reads
    them all; `chunks` reads them a piece at a time. A CD image is often over UNPACKED,
    and the zip the core gets is written to its folder, so it is never held in memory
    (845c0baf, 2026-12-16)."""
    __slots__ = ("path", "at", "size")

    def __init__(self, path: str | Path, at: int, size: int):
        self.path, self.at, self.size = str(path), at, size

    def __len__(self) -> int:
        return self.size

    def __repr__(self) -> str:
        return f"OnDisk({self.path!r}, {self.at}, {self.size})"

    def __getitem__(self, key):
        if isinstance(key, int):
            got = self[key:key + 1] if key >= 0 else self[self.size + key:self.size + key + 1]
            if not got:
                raise IndexError("OnDisk index out of range")
            return got[0]
        start, stop, step = key.indices(self.size)
        if step != 1:
            return bytes(self)[key]
        if stop <= start:
            return b""
        with open(self.path, "rb") as f:
            f.seek(self.at + start)
            return f.read(stop - start)

    def __bytes__(self) -> bytes:
        return self[:]

    def chunks(self, size: int = CHUNK):
        with open(self.path, "rb") as f:
            f.seek(self.at)
            left = self.size
            while left > 0:
                piece = f.read(min(size, left))
                if not piece:
                    raise OSError(f"{self.path} ends before its {self.size:,} bytes do")
                left -= len(piece)
                yield piece


def whole(data) -> bytes:
    """A file's bytes, read in full when they were left on disk (OnDisk)."""
    return data if isinstance(data, bytes) else bytes(data)


def pieces(data):
    """A file's bytes a piece at a time: itself, or the chunks of one left on disk (an
    OnDisk, or a big file on a CD image, images.Part)."""
    return data.chunks() if hasattr(data, "chunks") else (data,)


def sha1_of(data) -> str:
    h = hashlib.sha1()
    for piece in pieces(data):
        h.update(piece)
    return h.hexdigest()


def _stored_at(path: Path, info: zipfile.ZipInfo) -> int:
    """Where a stored zip member's bytes start in the zip: after its local header."""
    with open(path, "rb") as f:
        f.seek(info.header_offset)
        head = f.read(30)
    if head[:4] != b"PK\x03\x04":
        raise ValueError(f"bad zip: no local header for {info.filename}")
    name, extra = struct.unpack("<HH", head[26:30])
    return info.header_offset + 30 + name + extra


class _Budget:
    """What a game's files come to: in memory (UNPACKED at most) and left on disk (ON_DISK)."""

    def __init__(self):
        self.memory = self.disk = 0

    def take(self, path: Path, size: int, at: int = 0, keep: bool = True):
        """The file's bytes: an OnDisk for one of BIG or more (`keep` false: one that can't
        be left on disk, a compressed zip member), else None for the caller to read."""
        if size >= BIG and keep:
            self.disk += size
            if self.disk > ON_DISK:
                raise ValueError(f"over {ON_DISK >> 20} MB of disk images")
            return OnDisk(path, at, size)
        self.memory += size
        if self.memory > UNPACKED:
            raise ValueError(f"over {UNPACKED >> 20} MB unpacked")
        return None


def unpack(path: str | Path) -> list[tuple[str, bytes]]:
    """A game's files as (name with / between folders, bytes): a zip's members, a folder's
    files, a disk image on its own (images.ALONE: the game is the image), or a cue sheet
    and the tracks it names beside it (the game is that CD). A file of BIG or more on disk,
    or stored in a zip, is an OnDisk; the rest are read. Raises ValueError for anything
    else, OSError when it can't be read, and ValueError past UNPACKED read or ON_DISK left
    on disk (a compressed zip member counts as read)."""
    from .images import ALONE, cue_paths
    path = Path(path)
    out, budget = [], _Budget()

    def add(name: str, p: Path) -> None:
        size = p.stat().st_size
        out.append((name, budget.take(p, size) or p.read_bytes()))

    if path.is_file() and path.suffix.upper() in ALONE:
        add(path.name, path)
        return out
    if path.is_file() and path.suffix.upper() == ".CUE":
        for p in [path, *dict.fromkeys(cue_paths(path).values())]:
            add(p.relative_to(path.parent).as_posix(), p)
        return out
    if path.is_dir():
        for p in sorted(path.rglob("*")):
            if p.is_file():
                add(p.relative_to(path).as_posix(), p)
        return out
    try:
        with zipfile.ZipFile(path) as z:
            for i in z.infolist():
                if i.is_dir():
                    continue
                stored = i.compress_type == zipfile.ZIP_STORED and not i.flag_bits & 1
                kept = budget.take(path, i.file_size, _stored_at(path, i) if stored and i.file_size >= BIG else 0,
                                   keep=stored)
                out.append((i.filename, kept or z.read(i)))
            return out
    except zipfile.BadZipFile as e:
        raise ValueError(f"bad zip: {e}") from e


def canonical(entries: list[tuple[str, bytes]]) -> dict[str, bytes]:
    """The files as DOS sees them: upper case, / between folders, junk left out, and a
    folder that holds every file dropped. Raises ValueError for two files DOS would see
    as one, or no files at all."""
    files: dict[str, bytes] = {}
    for name, data in entries:
        name = name.replace("\\", "/").lstrip("/").upper()
        if not name or name.endswith("/") or JUNK.search(name):
            continue
        if name in files:
            raise ValueError(f"two files named {name}")
        files[name] = data
    if not files:
        raise ValueError("no files")
    while True:
        tops = {n.split("/", 1)[0] for n in files}
        if len(tops) != 1 or not all("/" in n for n in files):
            break
        files = {n.split("/", 1)[1]: d for n, d in files.items()}
    return dict(sorted(files.items()))


def manifest(files: dict[str, bytes]) -> str:
    """The sha1 a DOS dump is keyed by: of a line per file, `path<TAB>size<TAB>sha1`, in
    name order, the path as `canonical` gives it."""
    h = hashlib.sha1()
    for name in sorted(files):
        h.update(f"{name}\t{len(files[name])}\t{sha1_of(files[name])}\n".encode())
    return h.hexdigest()


def dump_key(files: dict[str, bytes]) -> str:
    """The sha1 a DOS dump is keyed by. A game that is one CD and nothing else (an ISO, or a
    cue sheet and the tracks it names) is keyed as Redump and Liner Notes key a disc: by
    the sha1 of its first data track (images.first_data), so the same disc has one key
    however its files are named or packed. Any other game by its files (manifest)."""
    from . import images
    if len(files) == 1:
        (name, data), = files.items()
        if name.endswith(".ISO"):
            return sha1_of(data)
    cues = [n for n in files if n.endswith(".CUE")]
    if len(cues) == 1:
        folder = cues[0].rpartition("/")[0] + "/" if "/" in cues[0] else ""
        sheet = whole(files[cues[0]]).decode("latin-1")
        named = images.cue_files(sheet, files, folder)
        first = images.first_data(sheet)
        track = first and (folder + first.replace("\\", "/")).upper()
        if track in files and set(files) == {cues[0], *named} and \
                len(named) == len({f for f, _ in images.cue_tracks(sheet)}):
            return sha1_of(files[track])
    return manifest(files)


def dosz(files: dict[str, bytes]) -> bytes:
    """A stored zip of the files, in name order, every one dated DATE: the bytes depend on
    the files alone (write_dosz, in memory)."""
    buf = io.BytesIO()
    write_dosz(files, buf)
    return buf.getvalue()


def write_dosz(files: dict[str, bytes], out) -> None:
    """dosz written to `out` (a file open for writing), a file left on disk (OnDisk) copied a
    piece at a time, so a CD image is never held in memory. The same bytes as dosz."""
    with zipfile.ZipFile(out, "w", zipfile.ZIP_STORED, allowZip64=True) as z:
        for name in sorted(files):
            info = zipfile.ZipInfo(name, DATE)
            info.create_system = 0
            info.external_attr = 0x20   # the DOS archive bit, nothing else
            info.file_size = len(files[name])
            with z.open(info, "w", force_zip64=len(files[name]) >= 1 << 31) as w:
                for piece in pieces(files[name]):
                    w.write(piece)


def from_dosz(data: bytes) -> dict[str, bytes]:
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        return {i.filename: z.read(i) for i in z.infolist() if not i.is_dir()}


# -- what to start -----------------------------------------------------------------

def dos_program(name: str, data: bytes) -> bool:
    """Whether a file is a DOS program: a .com or .bat, or an .exe that is an MZ program
    and not a Windows one (its new header PE or NE). A DOS extender's LE or LX is DOS."""
    ext = name[name.rfind("."):].upper() if "." in name else ""
    if ext in (".COM", ".BAT"):
        return True
    if ext != ".EXE" or data[:2] not in (b"MZ", b"ZM"):
        return False
    if len(data) >= 0x40:
        at = int.from_bytes(data[0x3C:0x40], "little")
        if 0x40 <= at <= len(data) - 4 and data[at:at + 2] in (b"PE", b"NE"):
            return False
    return True


def _stem(path: str) -> str:
    base = path.rsplit("/", 1)[-1]
    return base.rsplit(".", 1)[0] if "." in base else base


def programs(files: dict[str, bytes]) -> list[str]:
    """The DOS programs that could start the game, by NOT_THE_GAME and NOT_IN."""
    out = []
    for name, data in files.items():
        if not name.endswith(PROGRAMS) or not dos_program(name, data):
            continue
        stem, folders = _stem(name), name.split("/")[:-1]
        if stem in NOT_THE_GAME or stem.startswith(PREFIXES) or any(f in NOT_IN for f in folders):
            continue
        out.append(name)
    return sorted(out)


def program_keys(files: dict[str, bytes]) -> list[str]:
    """The programs that could start the game (`programs`), its own and those on its disk
    images (`drives`), as libretro-database's DOS.dat names a game's main program:
    `<crc32>:<size>`, crc32 in lower case (lists.py)."""
    keys = []
    for _, found in [("C", files)] + [(m.letter, m.files) for m in drives(files)]:
        keys += [k for k in (key(found[p]) for p in programs(found))
                 if k not in keys]
    return keys


@dataclass
class Mount:
    """A disk image of the game's mounted for it: `letter` its drive (D for a CD, A for a
    floppy), `path` the image in the game's files, `kind` IMGMOUNT's type (iso, floppy),
    `files` what is on it (images.py; empty when it can't be read)."""
    letter: str
    path: str
    kind: str
    files: dict[str, bytes] = field(default_factory=dict)


def drives(files: dict[str, bytes]) -> list[Mount]:
    """The disk images in a game's files that are mounted for it, as DOSBox Pure mounts a
    game's own: the first CD image as D: (a .CUE, else an .ISO, in name order; an ISO a cue
    names isn't another), and the first floppy image as A: (an .IMG or .IMA of a floppy's
    size, images.floppy). A hard disk image is left alone."""
    from . import images
    cues = sorted(n for n in files if n.endswith(".CUE"))
    named = {f for c in cues for f in images.cue_files(whole(files[c]).decode("latin-1"), files,
                                                       c.rpartition("/")[0] + "/" if "/" in c else "")}
    cds = cues + sorted(n for n in files if n.endswith(".ISO") and n not in named)
    disks = sorted(n for n in files if n.endswith(images.DISK) and images.floppy(len(files[n])))
    out = []
    for letter, kind, found, read in (("D", "iso", cds, images.cd_files), ("A", "floppy", disks, images.disk_files)):
        if found:
            try:
                inside = read(found[0], files)
            except (ValueError, struct.error, IndexError):
                inside = {}
            out.append(Mount(letter, found[0], kind, inside))
    return out


def startable(files: dict[str, bytes]) -> bool:
    """Whether a game's files can be started: a DOS program among them or on a disk image
    of theirs, or a floppy image to boot."""
    if any(dos_program(n, d) for n, d in files.items() if n.endswith(PROGRAMS)):
        return True
    return any(m.kind == "floppy" or programs(m.files) for m in drives(files))


def _runs(bat: bytes, others: list[str]) -> set[str]:
    """Which of `others` a batch file runs: their names as words in its text."""
    words = set(re.findall(r"[A-Z0-9_~$!#&@^-]+", whole(bat).decode("latin-1").upper()))
    return {o for o in others if _stem(o) in words}


def plain(name: str) -> str:
    """A dump's name as a program's might be: its letters and digits, before any tags."""
    base = Path(name).name
    base = base[:-5] if base.lower().endswith(".dosz") else base[:-4] if base.lower().endswith(".zip") else base
    base = re.split(r"[(\[]", base)[0]
    return re.sub(r"[^A-Z0-9]", "", base.upper())


def key(data: bytes) -> str:
    """A program as DOS.dat names it: `<crc32>:<size>`, crc32 in lower case."""
    crc = 0
    for piece in pieces(data):
        crc = zlib.crc32(piece, crc)
    return f"{crc:08x}:{len(data)}"


def choose(files: dict[str, bytes], name: str, named: set[str] | frozenset[str] = frozenset()) -> tuple[str, str]:
    """The program to start and why, by the rules in the module's notes; `named` holds the
    programs DOS.dat names (`key`), asked only when the other rules leave several. Raises
    NoStart."""
    found = programs(files)
    if not found:
        raise NoStart("no DOS program to start", [])
    if len(found) == 1:
        return found[0], "the only program"
    bats = [p for p in found if p.endswith(".BAT")]
    run_by = {p: set() for p in found}
    for b in bats:
        for o in _runs(files[b], [p for p in found if p != b]):
            run_by[o].add(b)
    tops = [b for b in bats if not run_by[b] and _runs(files[b], [p for p in found if p != b])]
    if len(tops) == 1:
        return tops[0], "the batch file that runs the rest"
    left = [p for p in found if not run_by[p]] or found
    depth = min(p.count("/") for p in left)
    near = [p for p in left if p.count("/") == depth]
    if len(near) == 1:
        return near[0], "the only program nearest the top"
    want = plain(name)
    if len(want) >= 3:
        same = [p for p in near if _stem(p) == want[:8] or (len(_stem(p)) >= 3 and want.startswith(_stem(p)))]
        if len(same) == 1:
            return same[0], "named as the dump is"
    for word in LAUNCHERS:
        hit = [p for p in near if _stem(p) == word]
        if len(hit) == 1:
            return hit[0], f"named {word}"
    if named:
        for among in (near, left):
            hit = [p for p in among if key(files[p]) in named]
            if len(hit) == 1:
                return hit[0], "the one DOS.dat names"
    raise NoStart(f"{len(near)} programs and no way to choose: {', '.join(near[:8])}"
                  f"{' ...' if len(near) > 8 else ''}; name one with a script's start", near)


@dataclass
class Start:
    """How the game is started: `how` is script, conf, bat, program or boot; `path` the
    program (DOS path, backslashes, from the root of its `drive`) and `args` its arguments,
    for script and program; `why` the rule that chose it; `mounts` the game's disk images
    mounted first (drives), for script, program and boot."""
    how: str
    path: str = ""
    args: str = ""
    why: str = ""
    options: dict[str, str] = field(default_factory=dict)   # core options it needs
    added: dict[str, str] = field(default_factory=dict)     # files the runner put in (DOS path -> sha1)
    drive: str = "C"                                        # the drive the program is on
    mounts: list[Mount] = field(default_factory=list)

    def recipe(self) -> dict:
        return {"how": self.how, "path": self.path, "args": self.args,
                **({"drive": self.drive} if self.drive != "C" else {}),
                **({"mounts": [[m.letter, m.path.replace("/", "\\"), m.kind] for m in self.mounts]}
                   if self.mounts else {}),
                **({"added": dict(sorted(self.added.items()))} if self.added else {})}


def autoexec(conf: bytes) -> bool:
    """Whether a dosbox.conf runs anything: a line in its [autoexec] that DOSBox Pure reads
    (not empty, not a comment). A conf with none only sets the machine up, and DOSBox Pure
    then runs the DOSBOX.BAT beside it."""
    section = None
    for line in whole(conf).decode("latin-1").splitlines():
        line = line.strip()
        if not line or line[0] in "%#":
            continue
        if line.startswith("["):
            section = line[1:line.find("]")].strip().lower() if "]" in line else section
        elif section == "autoexec":
            return True
    return False


def start(files: dict[str, bytes], name: str, wanted: str | None = None,
          named: set[str] | frozenset[str] = frozenset()) -> Start:
    """What starts the game: a script's `wanted` ("GAMES\\KILO\\KILO.BAT" with any
    arguments after it, or a program on a disk image, "D:\\GAME.EXE"), the game's own
    dosbox.conf when it runs something (its [autoexec]), its own DOSBOX.BAT, or the program
    `choose` finds: among its own files, else on its CD (D:), else on its floppy (A:); else
    a floppy with no program on it is booted (a game that is its own system). A game's own
    dosbox.conf that runs nothing still sets the machine up (`autoexec`). Its disk images
    (drives) are mounted before a program or a script's start. `named` is for `choose`.
    Raises NoStart."""
    mounts = drives(files)
    conf = {"dosbox_pure_conf": "inside"} if "DOSBOX.CONF" in files else {}
    if wanted:
        path, _, args = wanted.strip().partition(" ")
        drive, key = "C", path.replace("\\", "/").lstrip("/").upper()
        if re.match(r"[A-Z]:", key):
            drive, key = key[0], key[2:].lstrip("/")
        on = files if drive == "C" else next((m.files for m in mounts if m.letter == drive), {})
        if key not in on:
            raise NoStart(f"the script's start {path} isn't in the dump", programs(files))
        return Start("script", key.replace("/", "\\"), args.strip(), "the script", dict(conf),
                     drive=drive, mounts=mounts)
    if conf and autoexec(files["DOSBOX.CONF"]):
        return Start("conf", why="its own dosbox.conf", options=conf)
    if "DOSBOX.BAT" in files:
        return Start("bat", "DOSBOX.BAT", why="its own DOSBOX.BAT", options=conf)
    settings = "; its own dosbox.conf's settings" if conf else ""
    try:
        path, why = choose(files, name, named)
        return Start("program", path.replace("/", "\\"), "", why + settings, dict(conf), mounts=mounts)
    except NoStart as e:
        if programs(files) or not mounts:
            raise
        first = e
    for m in mounts:
        if programs(m.files):
            path, why = choose(m.files, name, named)
            return Start("program", path.replace("/", "\\"), "", f"{why}, on its {'CD' if m.kind == 'iso' else 'floppy'}"
                         + settings, dict(conf), drive=m.letter, mounts=mounts)
    floppy = next((m for m in mounts if m.kind == "floppy"), None)
    if floppy is not None:
        return Start("boot", why="a floppy with no program on it: booted" + settings, options=dict(conf),
                     drive="A", mounts=[floppy])
    raise first


# The machine's clock, set before the game starts. DOSBox starts its BIOS tick count and
# DOS date from the host's clock, so a game that seeds its random numbers from the timer
# (SaysWho's sequence) played differently on every run. CLOCK is a 23-byte program the
# runner adds beside the game: INT 1Ah function 01h sets the tick count to 0 (midnight),
# INT 21h function 2Bh the date to CLOCK_DATE, and it exits. The CMOS clock can't be set
# from inside (DOSBox Pure ignores writes to it and reads the host's time on every read):
# the runner pins the core's own time() to midnight of the same day instead (core.Core.clock,
# systems.System.clock), so a game that reads the CMOS sees 1990 too.
CLOCK_NAME = "PDCLOCK.COM"
CLOCK_DATE = (1990, 1, 1)
CLOCK = bytes([
    0xB4, 0x01, 0x31, 0xC9, 0x31, 0xD2, 0xCD, 0x1A,        # mov ah,1; xor cx,cx; xor dx,dx; int 1Ah
    0xB4, 0x2B, 0xB9, *CLOCK_DATE[0].to_bytes(2, "little"),  # mov ah,2Bh; mov cx,year
    0xBA, CLOCK_DATE[2], CLOCK_DATE[1], 0xCD, 0x21,           # mov dx,month:day; int 21h
    0xB8, 0x00, 0x4C, 0xCD, 0x21])                          # mov ax,4C00h; int 21h


def batch(s: Start) -> bytes:
    """The DOSBOX.BAT that starts a program: set the clock (CLOCK), mount the game's disk
    images (IMGMOUNT, from the zip's own drive C:), go to the program's drive and folder,
    run it; or boot the floppy (BOOT reads the image itself)."""
    lines = ["@echo off", f"\\{CLOCK_NAME}"]
    if s.how == "boot":
        lines.append(f"BOOT \\{s.mounts[0].path.replace('/', chr(92))}")
        return ("\r\n".join(lines) + "\r\n").encode("latin-1")
    for m in s.mounts:
        lines.append(f"IMGMOUNT {m.letter} \\{m.path.replace('/', chr(92))} -t {m.kind}")
    folder, _, prog = s.path.rpartition("\\")
    call = "call " if prog.endswith(".BAT") else ""
    if s.drive != "C":
        lines.append(f"{s.drive}:")
    lines += [f"cd \\{folder}", f"{call}{prog}{' ' + s.args if s.args else ''}"]
    return ("\r\n".join(lines) + "\r\n").encode("latin-1")


# CWSDPMI, the DPMI host a DJGPP program loads from its own folder when nothing else
# provides one: without it the program stops at "Load error: no DPMI". FreeDOS's packages of
# DJGPP games leave it out (Empong, Kraptor, Wing, EW Snake, NGE Nibbles), though a copy as
# its makers shipped it usually has it. It is Charles W Sandmann's freeware, free to pass on
# unmodified with word of where its source is; the repository holds no program, so
# scripts/build-cores fetches it from DJGPP's own site, checked against these hashes, into
# the cores folder (dpmi_host), and `launch` adds it to a dump that needs it. The dump's hash
# is its own files' (manifest), so adding it changes nothing there; the recipe says it was
# added (Start.added).
DPMI_NAME = "CWSDPMI.EXE"
CWSDPMI = {
    "url": "https://www.delorie.com/pub/djgpp/current/v2misc/csdpmi7b.zip",   # release 7, 2010
    "zip_sha256": "deacda0488e1cdd7c4a9f32fab45662b34c0ed6b2d7d4d13bc07041b62004a8c",
    "exe": "bin/CWSDPMI.EXE", "exe_sha1": "93762883ad7f2e293d69e418aab574aae2914efc",
    "doc": "bin/cwsdpmi.doc",   # its terms, kept beside it
    "source": "https://www.delorie.com/pub/djgpp/current/v2misc/csdpmi7s.zip",
}


def djgpp(data: bytes) -> bool:
    """Whether a program is a DJGPP one whose stub loads CWSDPMI.EXE when no DPMI host is
    running (the stub's own words, in its first 2 KB)."""
    head = data[:2048]
    return head[:2] == b"MZ" and b"go32stub" in head and DPMI_NAME.encode() in head


def dpmi_folders(files: dict[str, bytes]) -> list[str]:
    """The folders (as `canonical` names them, "" for the top) of the DJGPP programs that
    would stop for want of CWSDPMI: none when the dump has a CWSDPMI.EXE anywhere, as the
    game's own batch files may know where it is."""
    if any(n.rsplit("/", 1)[-1] == DPMI_NAME for n in files):
        return []
    return sorted({n.rpartition("/")[0] for n, d in files.items() if n.endswith(".EXE") and djgpp(d)})


def dpmi_host(folder: str | Path) -> bytes | None:
    """CWSDPMI.EXE from a cores folder, when it is the pinned one (CWSDPMI); else None."""
    try:
        data = (Path(folder) / DPMI_NAME).read_bytes()
    except OSError:
        return None
    return data if hashlib.sha1(data).hexdigest() == CWSDPMI["exe_sha1"] else None


def launch(files: dict[str, bytes], name: str, wanted: str | None = None,
           dpmi: bytes | None = None, named: set[str] | frozenset[str] = frozenset()) -> tuple[bytes, Start]:
    """The zip the core gets (dosz) and how it starts the game, as launch_files gives them."""
    files, s = launch_files(files, name, wanted, dpmi, named)
    return dosz(files), s


def launch_files(files: dict[str, bytes], name: str, wanted: str | None = None,
                 dpmi: bytes | None = None, named: set[str] | frozenset[str] = frozenset()) -> tuple[dict, Start]:
    """The files of the zip the core gets and how it starts the game: the files and CLOCK, with a
    DOSBOX.BAT added (or put in place of the game's) when a program is to be started, or
    CLOCK run first from the game's own, and with `dpmi` (CWSDPMI.EXE) beside each DJGPP
    program that needs it (dpmi_folders). Raises NoStart. A game's own dosbox.conf that runs
    something runs its autoexec with CLOCK first (on C:, where its relative paths then
    point). `named` holds the programs DOS.dat names, for `choose`."""
    s = start(files, name, wanted, named)
    if dpmi is not None:
        added = {f"{folder}/{DPMI_NAME}".lstrip("/"): dpmi for folder in dpmi_folders(files)}
        if added:
            files = dict(files, **added)
            s.added = {p.replace("/", "\\"): hashlib.sha1(dpmi).hexdigest() for p in added}
    if s.how in ("script", "program", "boot"):
        files = dict(files, **{"DOSBOX.BAT": batch(s), CLOCK_NAME: CLOCK})
    elif s.how == "conf":
        files = dict(files, **{"DOSBOX.CONF": with_clock(files["DOSBOX.CONF"]), CLOCK_NAME: CLOCK})
    elif s.how == "bat":
        files = dict(files, **{"DOSBOX.BAT": f"@\\{CLOCK_NAME}\r\n".encode() + whole(files["DOSBOX.BAT"]),
                               CLOCK_NAME: CLOCK})
    return files, s


def with_clock(conf: bytes) -> bytes:
    """A dosbox.conf with CLOCK run first in its autoexec, from C: (the game's zip), which it
    then stays on: a conf written for DOSBox mounts C: itself, which DOSBox Pure has done."""
    lines = whole(conf).decode("latin-1").splitlines()
    at = next(i for i, l in enumerate(lines) if l.strip().lower().startswith("[autoexec]"))
    lines[at + 1:at + 1] = [f"@C:\\{CLOCK_NAME}", "@C:"]
    return ("\r\n".join(lines) + "\r\n").encode("latin-1")


# -- the screen's text ---------------------------------------------------------------

# The first 8 hex digits of the sha256 of each printable character's rows (! to ~, in
# order) in DOSBox's VGA font, by the font's height; a row is a byte, its top bit the
# leftmost pixel.
_PRINTS = {
    16: """
147bbcb6 093c66e8 02883b33 5c558178 304d594e fc996dba 0b46291d 12f3e737 0962b5c1
e50142c6 cbae1129 01434a4b bc1af034 1935cf01 9f70b2c6 c45a06b9 285d11a4 5b1d5220
57a8a535 e82b8790 51475db1 7bf09439 936bb7af b8591164 2d122d2c 8e4e1d0a 21777f7c
bf877905 ed27ed5c 710b9976 b539ec31 283bba4c db27b092 d1aba32f 75cb7e76 02ca12bd
66b6c39b efbf88dd 5eab838d efcc60a1 1e878bb2 9fe2e2fc 81a475b7 9f009d98 1b57a4fc
cd03fe56 bcbecfeb 1131f55c fb870f30 76df97b0 be0a6510 1881130d 8b509e6d 03597a7d
2ecd5853 678a2192 6647fc06 b789188a 1248182f caa28681 a881a11e 07f1219f 200b1d8d
bbbb6e4c 16285526 2a67f8a1 41e8e4f3 9cabcd26 cedde8f2 008edaea c6bbc2d6 feb8a978
d9e470af d8152f6f 72105a56 0be2541a c5593647 ad3ee273 4b968c6b 10d933ec fb63e75e
c0e6a6dd 660e054c 6595a07b 5bb2ba9c a3861649 3ad12b10 c6f3439d b24f3204 13b3aa84
89d599e8 2a4f06f3 5625cc3a 8f406bd3
""",
    14: """
b3a05d2a 240133f8 b3983a16 3073e197 ca2488da 5e124cd8 dac969b2 feb4f37e 51051e4f
81633250 56d6760f a0831acd fdef798a 7797f2cb e0a46013 638ceef8 27ab91f7 42e81dfb
852ff5b8 51c0ed0e fefabd14 4b9bc1bf b591c15a 6840de76 e9f2e53b 083eded5 8ecbf2fa
01188b3a 4dd405c3 5038b40c 881bc179 f22053df 7777ee9b bb346544 d395fadc 35e638ea
010c8c50 df42aeae 3d064032 eb5bd30c 6f3a10b5 0c223a84 6b5c0719 7899a427 eac18157
f6222116 f59e2c18 6a52edee 5b8f66c5 04798ab8 e3b3f997 aa315c0a 5b145f55 901e0e18
c46670a1 9148c34c 9ffc0c3d b4dbd04c 748bcead 397c3e21 44021fc9 4e220f31 7a967643
343afed8 66760faf dcfdca6c cea36135 c3517cf9 e6901530 e143ddec ff21d8c8 9c0dde1e
ad7c0558 7830d9af acc3133b 6ea358cd fc33efb9 20504c36 e27ae910 4f47a50c b6f55e86
f2b97595 023073ef 29471fa4 a31cb623 8380ddb0 df60672d 15916981 dddf1d76 e45fa397
6e783bb5 cb4a1cdd 6a3ab005 e7716749
""",
    8: """
43fe5744 ed513c9c 24ecb070 5877c03f cef6f610 3bf47dc6 811e61a4 5f5baa59 9e1df79a
31e48050 55ef4a5c 248c36c5 edcabf2c 9fa505d2 3f589154 02a7d65f 646a48c4 3ad04510
0d2ae738 39b1250a 79c6ab75 f6155198 63e1118b e9833ea6 41018d2e 46ccb574 8690a975
c3f64e42 45bfa372 a1b18a5b 0bc2c1c6 6fc4e68e b6df1d9e df20b842 f719b1a9 915b11da
586de96b 39c041a2 ca649120 c381f4ac 12464c5d 9dec1327 f0c33056 980eba0f fcd1771e
c2c37afb d16075e6 42a265af 930e3051 30525da3 e347ab5b f959d014 08856ebb 82e0d2c7
2ab97121 d93c5fe0 8b2b6abd a3f70520 f2a1ede5 e15cc9c5 f367f800 a2212f4d b8862208
d6ce1033 fdd32172 5077120d f38c0bdf c4a6bd63 64bd8696 2f58db27 0d5ae985 f7452062
0d3cd6dd 04061413 9712f916 b60b3b9a e556c327 86e9f1a2 9533153e 1af06019 2e0a16ef
37eba277 83727df3 71918554 c5d8b7bb be4dcf5a a911780b dffd86df c3da57a4 e13e9833
3cc8693e d07563c7 94d57ff3 2a0fc8e1
""",
}

FONT: dict[int, dict[str, str]] = {h: dict(zip(s.split(), map(chr, range(33, 127)))) for h, s in _PRINTS.items()}

# The box-drawing characters, code page 437's 179 to 218 in the same fonts: the frames
# drawn round a page of text, neither letters nor picture.
_BOX = {
    16: """
dcd40b25 0dba19b8 697a244a c318e0f5 63be0cfd ecdfc984 cedee88a 6d719c54 4ac8a557 20ca0e9d
945c472d c3ed979f 028cf691 5ea41ccf 5d3d9de2 f0c7c8b4 9da28e72 4f8c41de f43600ff 9686df6d
59fa0899 2b0d1504 4c341954 a30c7100 8333cec5 e5ac9500 1ea1c436 3a34bfc6 79321268 6002f1af
e81cba01 ce8f6359 8f1e25bc 6db4287c ffe1b8b8 57d70d4b d7127547 17ef446c b784d395 8ff76eba
""",
    14: """
8e340d05 432d631c 8ac5c2fc 6d19763b 723a296b 48f06582 68fee681 bfccc446 107958f5 de8d23bb
b1014a9e 478b65bf b2d7b79d b51faaf3 f5883c3f ee06ecbe 7604d757 906df4b7 04d54d71 7a3d8259
500f4d19 51115017 d9b0c31a 861f8384 de7a347a 4af5a310 cf3605cd 6f4dc977 4f029288 5e8747c8
c039ba3d fa744ff5 7b03078b a0fafcd1 7f1a613c 481870d1 f7c5bff6 98de73db 4cd3a980 e6658277
""",
    8: """
7c36ddd8 7fd9db32 e0a95329 5a869a5d 7e62a575 80d1ed4c 9cf5562a cf1aa821 1a378a65 6af31b4d
86f561a3 07a9e033 0f137c89 4e901375 ebd16afb 96c01fe7 2f7cdf05 21c0512c e1f8fa7e f87f1267
5ad8720e b36917af edcf624a 1f33dd0e d0be2cac 389b75db a287aba4 ae5182bf 95b5b77e e9dd0fba
8aee96bb b12c76ee 61a4db30 a5a1bcd7 914f2f47 df574ea7 ab8f7554 10e1fffc 97e82c05 01d4d2bd
""",
}
BOX: dict[int, frozenset[str]] = {h: frozenset(s.split()) for h, s in _BOX.items()}
FEWEST = 4   # letters a screen needs before its text is read at all


def glyph(rows: bytes) -> str:
    """A character cell's fingerprint, as FONT keeps them."""
    return hashlib.sha256(rows).hexdigest()[:8]


def heights(height: int) -> tuple[int, ...]:
    """The font heights a screen this tall may be written in: 8 by 14 in 350 lines (EGA),
    8 by 8 in 200 or fewer (CGA, 320 by 200), else 8 by 16 or 8 by 8 (text in 400 lines,
    80 by 50, the BIOS writing in a graphics mode)."""
    if height == 350:
        return (14,)
    return (8,) if height <= 200 else (16, 8)


def read(pixels, width: int, height: int, rows: int) -> tuple[list[str], int, int]:
    """The screen's text in a font `rows` tall: its lines (a cell that isn't a letter of
    FONT reads as a space), the cells showing a letter, and the cells showing anything
    else: two colours or more, not counting the box-drawing characters (BOX) framing a
    page. In text mode (350 or 400 lines) a cell of one colour is a space on a coloured
    background and counts for nothing, so a setup screen's coloured bars don't outweigh
    its words; in a graphics mode one other than the screen's commonest colour is picture
    (SaysWho's four flat squares). A 720 wide screen (9-dot text) is read 9 pixels a
    cell, its first 8."""
    step = 9 if width in (360, 720) else 8
    font, box = FONT.get(rows, {}), BOX.get(rows, frozenset())
    back = None
    if height not in (350, 400):
        counts = Counter(pixels[::7])
        back = counts.most_common(1)[0][0] if counts else None
    lines, letters, filled = [], 0, 0
    for top in range(0, height - rows + 1, rows):
        line = []
        for left in range(0, width - step + 1, step):
            cell = [pixels[(top + y) * width + left:(top + y) * width + left + 8] for y in range(rows)]
            colours = {c for r in cell for c in r}
            ch = " "
            if len(colours) == 2:
                for ink in colours:
                    fp = glyph(bytes(sum(128 >> x for x, c in enumerate(r) if c == ink) for r in cell))
                    if fp in font:
                        ch = font[fp]
                        letters += 1
                        break
                    if fp in box:
                        ch = None
                        break
            if ch is None:
                ch = " "
            elif len(colours) > 1 or (back is not None and colours != {back}):
                filled += 1
            line.append(ch)
        lines.append("".join(line).rstrip())
    return lines, letters, filled


def letters(pixels, width: int, height: int) -> tuple[int, int]:
    """How much of a screen is the VGA font's printable characters: (cells showing one,
    cells showing anything), in the font size that finds the most. The same two numbers
    frames.text_page gives, so takes.is_text reads them."""
    best = (0, 0)
    for rows in heights(height):
        _, n, filled = read(pixels, width, height, rows)
        if n > best[0] or not best[1]:
            best = (n, filled)
    return best


def _cell(pixels, width: int, top: int, left: int, rows: int) -> list:
    return [pixels[(top + y) * width + left:(top + y) * width + left + 8] for y in range(rows)]


def _wordy(cell: list, font: dict, box: frozenset) -> bool:
    """Whether a cell shows a letter of `font` or a box-drawing character of `box`."""
    colours = {c for r in cell for c in r}
    if len(colours) != 2:
        return False
    for ink in colours:
        fp = glyph(bytes(sum(128 >> x for x, c in enumerate(r) if c == ink) for r in cell))
        if fp in font or fp in box:
            return True
    return False


def changed_words(a, b, width: int, height: int) -> tuple[int, int]:
    """What changed between two screens of one size, by the character cells of the font size
    that reads the most letters on either (heights): (cells that changed showing a letter or
    a box-drawing character on either screen, the other cells that changed). A setup question
    printing the arrow keys, or a menu's bar moving down its words, changes words; a player
    walking across a board of words (ZZT) or a highlight moving over a board's squares
    (Senet) changes the rest."""
    step = 9 if width in (360, 720) else 8
    best = (0, 0, -1)
    for rows in heights(height):
        font, box = FONT.get(rows, {}), BOX.get(rows, frozenset())
        words = other = read_letters = 0
        for top in range(0, height - rows + 1, rows):
            for left in range(0, width - step + 1, step):
                ca, cb = _cell(a, width, top, left, rows), _cell(b, width, top, left, rows)
                wa, wb = _wordy(ca, font, box), _wordy(cb, font, box)
                read_letters += wa + wb
                if ca != cb:
                    if wa or wb:
                        words += 1
                    else:
                        other += 1
        if read_letters > best[2]:
            best = (words, other, read_letters)
    return best[0], best[1]


def text(ram, width: int, height: int, rgb) -> str:
    """The screen's text for the walker (walk.Walk.text): its lines, in the font size that
    reads the most letters; empty when fewer than FEWEST read. `ram` is unused: DOSBox Pure
    doesn't share the machine's memory, and the BIOS font is on the screen anyway."""
    best, most = "", FEWEST - 1
    for rows in heights(height):
        lines, n, _ = read(rgb, width, height, rows)
        if n > most:
            best, most = "\n".join(lines).rstrip("\n"), n
    return best
