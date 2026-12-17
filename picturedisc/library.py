"""Reading dumps from a library: one file, or the one game in a zip, and a whole folder.

A zipped file is hashed by its one game member, as Liner Notes'
`cartridge.py` does, with its limits. `scan` walks a library folder and
hashes every file a system captures, keeping each file's hashes in
`<work>/hashes.jsonl` with its size and modification time, so a folder is
read once and a scan after a stop picks up where it was. That file is also
the way back from a dump's sha1 to the library's copy of it.

A DOS game is a zip, a `.dosz` or a folder of files, hashed by its files
(dos.manifest) rather than by the zip's bytes, and handed to the core as a
zip built from them (dos.dosz). A zip with no other system's game in it is a
DOS game when it holds a DOS program; a scan for DOS also takes each folder
that holds one (or a disk image) as a game, without looking inside it for more,
and a CD or floppy image on its own (dos.drives mounts them).

A disc is keyed by its first data track (images.first_data), as Redump's DATs
in libretro-database name one and Liner Notes keys one: a `.cue` is read with
the tracks it names beside it, and a scan doesn't read those tracks again as
files of their own. DOS is the first system with discs: a DOS game that is one
CD and nothing else is keyed that way (dos.dump_key), whether it comes as the cue,
its folder or a zip.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import zipfile
from dataclasses import dataclass
from pathlib import Path

from . import dos, systems
from .images import ALONE, CD, DISK, cue_paths, first_data

READ_LIMIT = 96 * 1024 * 1024       # a file over this is not read
ZIP_MEMBER_LIMIT = 64 * 1024 * 1024  # nor a zip member over this


class DumpError(Exception):
    """The file can't be read as one dump."""


class NoGame(DumpError):
    """A zip with no game of the system asked for in it."""


@dataclass
class Dump:
    name: str      # the file's name, or the zip member's
    data: bytes
    sha1: str
    system: systems.System | None
    files: dict[str, bytes] | None = None   # a DOS game's files (dos.canonical)
    start: dict | None = None               # how a DOS game was started (dos.Start.recipe), once known
    why: str = ""                           # the rule that chose that start
    disks: list["Dump"] | None = None       # a game on several disks or sides (an .m3u), in order
    size: int = 0                           # the bytes the core was handed (run.boot: a DOS game's zip)


DISKS_MOST = 9   # images an .m3u may list
KEYED = 1        # how DOS dumps are keyed: 1, a game that is one CD by its first data track (dos.dump_key)


def read_disks(path: Path, system: str | None = None) -> Dump:
    """A game on several disks or sides: an .m3u playlist naming their files, one a line
    (relative to it, or absolute; # starts a comment), the disk it boots from first. Its
    name, data and sha1 are the first disk's, so it is listed and captured as that dump,
    and `disks` holds them all. Every file must be a dump of one system."""
    try:
        lines = path.read_text(errors="replace").splitlines()
    except OSError as e:
        raise DumpError(f"can't read: {e.strerror}") from e
    names = [l.strip() for l in lines if l.strip() and not l.lstrip().startswith("#")]
    if not names:
        raise DumpError("the playlist names no disks")
    if len(names) > DISKS_MOST:
        raise DumpError(f"the playlist names over {DISKS_MOST} disks")
    disks = []
    for n in names:
        d = read(path.parent / n, system)
        if d.files is not None or d.disks or d.system is None or (disks and d.system.id != disks[0].system.id):
            raise DumpError(f"{n} isn't a disk of the same system as the first")
        disks.append(d)
    first = disks[0]
    return Dump(first.name, first.data, first.sha1, first.system, disks=disks)


def read(path: str | Path, system: str | None = None) -> Dump:
    """Read one dump. In a zip, the one member with a known extension (or, with
    `system` given, that system's extension) is the game; none or several is an error."""
    path = Path(path)
    want = systems.SYSTEMS[system] if system else None
    if path.is_dir():
        if want is not None and want.id != "dos":
            raise NoGame(f"a folder is a DOS game, not a {want.name} one")
        return read_dos(path)
    try:
        size = path.stat().st_size
    except OSError as e:
        raise DumpError(f"can't read: {e.strerror}") from e
    if path.suffix.lower() == ".m3u":
        return read_disks(path, system)
    if path.suffix.lower() == ".dosz" or (want and want.id == "dos" and path.suffix.upper() in (".ZIP", ".CUE") + ALONE):
        return read_dos(path)
    if path.suffix.lower() == ".cue":
        return read_disc(path, want)
    if path.suffix.lower() == ".zip":
        try:
            with zipfile.ZipFile(path) as z:
                exts = (set(want.extensions) if want else systems.extensions()) - {".dosz"}
                members = [i for i in z.infolist() if not i.is_dir()
                           and Path(i.filename).suffix.lower() in exts]
                if not members and want is None and any(
                        i.filename.upper().endswith(dos.PROGRAMS) for i in z.infolist()):
                    members = None   # no other system's game, and a program: a DOS game
                elif not members:
                    raise NoGame("no game file in the zip")
                if members is not None:
                    if len(members) != 1:
                        raise DumpError(f"{len(members)} game files in the zip, not one")
                    m = members[0]
                    if m.file_size > ZIP_MEMBER_LIMIT:
                        raise DumpError(f"zip member over {ZIP_MEMBER_LIMIT >> 20} MB")
                    name, data = Path(m.filename).name, z.read(m)
        except (zipfile.BadZipFile, OSError) as e:
            raise DumpError(f"bad zip: {e}") from e
        if members is None:
            return read_dos(path, quiet=True)
    else:
        if size > READ_LIMIT:   # a file read whole; a DOS game's own limits are dos.unpack's
            raise DumpError(f"over {READ_LIMIT >> 20} MB")
        try:
            name, data = path.name, path.read_bytes()
        except OSError as e:   # a file its folder lists but this user may not open (rime's, 2026-12-17)
            raise DumpError(f"can't read: {e.strerror}") from e
    found = systems.by_extension(name, data)
    if want and found and found.id != want.id and Path(name).suffix.lower() == ".tap":
        raise NoGame(f"a {found.name} tape, not a {want.name} one")  # both call their tapes .tap
    return Dump(name, data, hashlib.sha1(data).hexdigest(), want or found)


def read_disc(path: Path, want: systems.System | None) -> Dump:
    """A disc as its cue sheet and the tracks it names (images.cue_paths), keyed by its first
    data track's sha1 (images.first_data). Its data is the cue's text: a core that runs discs
    is handed their files, not one file's bytes. Only DOS runs discs yet, by read_dos, so this
    gives a disc's key and nothing a core could run; like an ISO, a cue needs --system dos."""
    try:
        cue = path.read_bytes()
        tracks = cue_paths(path)
        first = first_data(cue.decode("latin-1"))
        if first is None:
            raise ValueError("the cue names no tracks")
        if sum(p.stat().st_size for p in set(tracks.values())) > READ_LIMIT:
            raise DumpError(f"over {READ_LIMIT >> 20} MB")
        sha1 = hashlib.sha1(tracks[first].read_bytes()).hexdigest()
    except OSError as e:
        raise DumpError(f"can't read: {e.strerror}") from e
    except ValueError as e:
        raise DumpError(str(e)) from e
    return Dump(path.name, cue, sha1, want)


def read_dos(path: Path, quiet: bool = False) -> Dump:
    """A DOS game: a zip, a .dosz, a folder, a disk image (images.ALONE) or a cue sheet with its
    tracks. Keyed by its files (dos.dump_key: by its first data track when it is one CD and nothing
    else, else dos.manifest); its data is the zip the core gets (dos.dosz), its start chosen
    later (run.boot). It needs a DOS program, among its files or on a disk image of theirs,
    or a floppy image to boot (dos.startable). With `quiet` (a zip nobody said was DOS), a
    zip with no DOS program in it is no game."""
    try:
        files = dos.canonical(dos.unpack(path))
    except OSError as e:
        raise DumpError(f"can't read: {e.strerror}") from e
    except ValueError as e:
        raise DumpError(str(e)) from e
    if not dos.startable(files):
        raise (NoGame if quiet else DumpError)("no DOS program in it")
    # The zip the core gets, when it fits in memory; a game with files left on disk (a CD
    # image, dos.OnDisk) has its zip written for the core a piece at a time (run.boot).
    data = dos.dosz(files) if all(isinstance(v, bytes) for v in files.values()) else b""
    return Dump(path.name, data, dos.dump_key(files), systems.SYSTEMS["dos"], files)


def headerless(system: systems.System | None, data: bytes) -> str | None:
    """The sha1 of a dump without its copier header, where the lists also name dumps that way
    (a NES file's 16-byte iNES header); else None."""
    if system is not None and system.id == "nes" and data[:4] == b"NES\x1a" and len(data) > 16:
        return hashlib.sha1(data[16:]).hexdigest()
    return None


# -- scanning a folder ----------------------------------------------------------------

@dataclass
class File:
    """One library file as a scan found it: its dump's hashes, or why it isn't one."""
    path: str                  # absolute
    size: int
    mtime: int                 # st_mtime_ns
    want: str                  # the --system it was read for, "" for any
    sha1: str | None = None
    system: str | None = None
    headerless: str | None = None
    bytes: int = 0             # the dump's own size (a zip's member)
    error: str | None = None   # unreadable: why; "" for a zip with no game of the system
    programs: list[str] | None = None  # a DOS game's programs as crc32:size, as DOS.dat names them (dos.program_keys)
    keyed: int = 0             # the KEYED its sha1 was made under (DOS)

    def key(self) -> str:
        return f"{self.want}\t{self.path}"


class Hashes:
    """<work>/hashes.jsonl: one line per file read, the last line for a file wins."""

    def __init__(self, work: Path):
        self.path = Path(work) / "hashes.jsonl"
        self.files: dict[str, File] = {}
        self.added = 0
        try:
            with open(self.path) as f:
                for line in f:
                    try:
                        e = File(**json.loads(line))
                    except (ValueError, TypeError):
                        continue  # a line cut short by a kill
                    self.files[e.key()] = e
        except OSError:
            pass
        self._out = None

    def get(self, path: str, want: str, size: int, mtime: int) -> File | None:
        e = self.files.get(f"{want}\t{path}")
        if e and e.system == "dos" and (e.programs is None or e.keyed < KEYED):
            return None   # read before DOS games were named by their programs, or a CD by its track: read again
        if e and (e.error or "").startswith("can't read"):
            return None   # a file it couldn't open is tried again: its permissions may be fixed, its time not
        return e if e and e.size == size and e.mtime == mtime else None

    def programs(self) -> dict[str, list[str]]:
        """sha1 -> a DOS game's programs as crc32:size (dos.program_keys)."""
        return {e.sha1: e.programs for e in self.files.values() if e.sha1 and e.programs}

    def add(self, e: File) -> None:
        if self._out is None:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            self._out = open(self.path, "a")
        self._out.write(json.dumps(e.__dict__) + "\n")
        self._out.flush()
        self.files[e.key()] = e
        self.added += 1

    def close(self) -> None:
        """Rewrite the file with one line a file, when this scan added any."""
        if self._out is None:
            return
        self._out.close()
        self._out = None
        tmp = self.path.with_suffix(".tmp")
        with open(tmp, "w") as f:
            for e in self.files.values():
                f.write(json.dumps(e.__dict__) + "\n")
        os.replace(tmp, self.path)

    def sha1(self, sha1: str) -> list[str]:
        """The library files whose dump has this sha1."""
        return sorted({e.path for e in self.files.values() if e.sha1 == sha1})


def files(folder: Path, system: str | None = None):
    """Every file under `folder` a system captures (by extension) and every zip, in name order.
    Hidden files and folders are left out. For DOS, a folder under `folder` that holds a
    program (.exe, .com, .bat) or a disk image (.iso, .cue, .img, .ima) is a game: it is
    given, and nothing inside it; and so is a CD or disk image on its own (images.ALONE),
    and a cue sheet with its tracks. A file a cue sheet in its folder names is a track of
    that disc, read with it (read_disc), and is never given on its own."""
    exts = set(systems.SYSTEMS[system].extensions) if system else systems.extensions()
    if system == "dos":
        exts |= {e.lower() for e in ALONE + (".CUE",)}
    for root, dirs, names in os.walk(folder):
        dirs[:] = sorted(d for d in dirs if not d.startswith("."))
        if system == "dos":
            games = [d for d in dirs if any(n.upper().endswith(dos.PROGRAMS + CD + DISK)
                                            for n in _names(Path(root) / d))]
            dirs[:] = [d for d in dirs if d not in games]
            for d in games:
                yield Path(root) / d
        tracks = set()
        if ".cue" in exts:
            for n in names:
                if n.lower().endswith(".cue"):
                    try:
                        tracks |= {p.name for p in cue_paths(Path(root) / n).values() if p.parent == Path(root)}
                    except (OSError, ValueError):
                        pass   # read_disc says what's wrong with it
        for n in sorted(names):
            if not n.startswith(".") and n not in tracks and Path(n).suffix.lower() in exts | {".zip"}:
                yield Path(root) / n


def _names(folder: Path) -> list[str]:
    try:
        return [e.name for e in os.scandir(folder) if e.is_file()]
    except OSError:
        return []


def stat(p: Path) -> tuple[int, int]:
    """(size, modification time in ns) of a file, or of a folder's files together (their
    sum and the newest), so a DOS game's folder reads again when any file in it changes; a
    cue sheet's with its tracks', so a disc reads again when a track changes."""
    if not p.is_dir():
        st = p.stat()
        size, newest = st.st_size, st.st_mtime_ns
        if p.suffix.lower() == ".cue":
            try:
                for q in set(cue_paths(p).values()):
                    st = q.stat()
                    size, newest = size + st.st_size, max(newest, st.st_mtime_ns)
            except ValueError:
                pass   # read_disc says what's wrong with it
        return size, newest
    size = newest = 0
    for q in p.rglob("*"):
        if q.is_file():
            st = q.stat()
            size, newest = size + st.st_size, max(newest, st.st_mtime_ns)
    return size, newest


def scan(folder: str | Path, work: Path, system: str | None = None, progress=None) -> list[File]:
    """Hash every dump under `folder` (only `system`'s, when given), reading a file again only
    when its size or time changed since the last scan. Returns them in name order, zips with
    no game of the system left out. `progress(n)` is called every 500 files read."""
    hashes = Hashes(work)
    out, fresh = [], 0
    want = system or ""
    try:
        for p in files(Path(folder).resolve(), system):
            path = str(p)
            try:
                size, mtime = stat(p)
            except OSError as e:
                out.append(File(path, 0, 0, want, error=f"can't read: {e.strerror}"))
                continue
            e = hashes.get(path, want, size, mtime)
            if e is None:
                e = File(path, size, mtime, want)
                try:
                    d = read(p, system)
                    e.sha1, e.bytes = d.sha1, len(d.data) if d.files is None else sum(map(len, d.files.values()))
                    e.system = d.system.id if d.system else None
                    e.headerless = headerless(d.system, d.data)
                    if d.files is not None:
                        e.programs, e.keyed = dos.program_keys(d.files), KEYED
                except NoGame:
                    e.error = ""
                except DumpError as x:
                    e.error = str(x)
                hashes.add(e)
                fresh += 1
                if progress and fresh % 500 == 0:
                    progress(fresh)
            if e.error != "":
                out.append(e)
    finally:
        hashes.close()
    return out


# -- a game on several disks ------------------------------------------------------------

# A file name's mark of one disk or side of several: "(Side 2)", "(Disk 1 of 2)", "(Side B)",
# "Side2", "-side2 ", "Side II". Words that only contain one (Darkside, Inside Out, Disk97a,
# a compilation's "Disk 847") aren't marks.
SIDE_MARK = re.compile(r"[\s(\[_-]*\b(?:side|disk|disc)[\s_-]*([1-9]|[a-d]|one|two|three|four|iii|ii|iv|i)"
                       r"(?:\s*of\s*[1-9])?(?![a-z0-9])[\s)\]!]*", re.I)
_SIDES = {"one": 1, "two": 2, "three": 3, "four": 4, "i": 1, "ii": 2, "iii": 3, "iv": 4,
          "a": 1, "b": 2, "c": 3, "d": 4}


def side_of(name: str) -> tuple[str, int] | None:
    """A file name's game and which of its disks or sides it is, from its mark (SIDE_MARK):
    "Street Rod (Side 2).d64" is ("street rod", 2). The game is the name without the mark
    or extension, folded to lower case and single spaces, for matching the other sides.
    None for a name with no mark, or nothing but one."""
    stem = Path(name).stem
    marks = list(SIDE_MARK.finditer(stem))
    if len(marks) != 1:
        return None
    m = marks[0]
    word = m.group(1).lower()
    side = int(word) if word.isdigit() else _SIDES[word]
    title = " ".join(re.sub(r"[^a-z0-9]+", " ", (stem[:m.start()] + " " + stem[m.end():]).lower()).split())
    return (title, side) if re.search(r"[a-z]", title) else None


def sets(paths: list[str | Path]) -> list[list[Path]]:
    """The games on several disks among these files: the files in one folder whose names
    mark the same game's sides (side_of), side 1 among them and no side twice, each set in
    side order. A file is in one set at most; files with no mark are in none."""
    found: dict[tuple, dict[int, list[Path]]] = {}
    for p in map(Path, paths):
        got = side_of(p.name)
        if got:
            found.setdefault((str(p.parent), p.suffix.lower(), got[0]), {}).setdefault(got[1], []).append(p)
    out = []
    for key, sides in sorted(found.items()):
        if 1 in sides and len(sides) > 1 and all(len(v) == 1 for v in sides.values()):
            out.append([sides[n][0] for n in sorted(sides)])
    return out


def playlist(disks: list[Path], where: Path) -> Path:
    """Write an .m3u naming these disks (read_disks), in their order, as `where`."""
    where.write_text("".join(str(Path(d).resolve()) + "\n" for d in disks))
    return where
