"""Reading dumps from a library: one file, or the one game in a zip, and a whole folder.

A zipped file is hashed by its one game member, as Liner Notes'
`cartridge.py` does, with its limits. `scan` walks a library folder and
hashes every file a system captures, keeping each file's hashes in
`<work>/hashes.jsonl` with its size and modification time, so a folder is
read once and a scan after a stop picks up where it was. That file is also
the way back from a dump's sha1 to the library's copy of it.

Discs are hashed by their first track (as Liner Notes keys them) once a
disc system is captured; none is yet.
"""

from __future__ import annotations

import hashlib
import json
import os
import zipfile
from dataclasses import dataclass
from pathlib import Path

from . import systems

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


def read(path: str | Path, system: str | None = None) -> Dump:
    """Read one dump. In a zip, the one member with a known extension (or, with
    `system` given, that system's extension) is the game; none or several is an error."""
    path = Path(path)
    want = systems.SYSTEMS[system] if system else None
    try:
        size = path.stat().st_size
    except OSError as e:
        raise DumpError(f"can't read: {e.strerror}") from e
    if size > READ_LIMIT:
        raise DumpError(f"over {READ_LIMIT >> 20} MB")
    if path.suffix.lower() == ".zip":
        try:
            with zipfile.ZipFile(path) as z:
                exts = set(want.extensions) if want else systems.extensions()
                members = [i for i in z.infolist() if not i.is_dir()
                           and Path(i.filename).suffix.lower() in exts]
                if not members:
                    raise NoGame("no game file in the zip")
                if len(members) != 1:
                    raise DumpError(f"{len(members)} game files in the zip, not one")
                m = members[0]
                if m.file_size > ZIP_MEMBER_LIMIT:
                    raise DumpError(f"zip member over {ZIP_MEMBER_LIMIT >> 20} MB")
                name, data = Path(m.filename).name, z.read(m)
        except (zipfile.BadZipFile, OSError) as e:
            raise DumpError(f"bad zip: {e}") from e
    else:
        name, data = path.name, path.read_bytes()
    found = systems.by_extension(name, data)
    if want and found and found.id != want.id and Path(name).suffix.lower() == ".tap":
        raise NoGame(f"a {found.name} tape, not a {want.name} one")  # both call their tapes .tap
    return Dump(name, data, hashlib.sha1(data).hexdigest(), want or found)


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

    def get(self, path: str, want: str, st: os.stat_result) -> File | None:
        e = self.files.get(f"{want}\t{path}")
        return e if e and e.size == st.st_size and e.mtime == st.st_mtime_ns else None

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
    Hidden files and folders are left out."""
    exts = set(systems.SYSTEMS[system].extensions) if system else systems.extensions()
    for root, dirs, names in os.walk(folder):
        dirs[:] = sorted(d for d in dirs if not d.startswith("."))
        for n in sorted(names):
            if not n.startswith(".") and Path(n).suffix.lower() in exts | {".zip"}:
                yield Path(root) / n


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
                st = p.stat()
            except OSError as e:
                out.append(File(path, 0, 0, want, error=f"can't read: {e.strerror}"))
                continue
            e = hashes.get(path, want, st)
            if e is None:
                e = File(path, st.st_size, st.st_mtime_ns, want)
                try:
                    d = read(p, system)
                    e.sha1, e.bytes = d.sha1, len(d.data)
                    e.system = d.system.id if d.system else None
                    e.headerless = headerless(d.system, d.data)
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
