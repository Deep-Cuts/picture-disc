"""Reading a dump from a library: one file, or the one game in a zip.

A zipped file is hashed by its one game member, as Liner Notes'
`cartridge.py` does, with its limits. Batch scanning and the dump lists
come later (design phase 5); this is what `capture` needs to read one file.
"""

from __future__ import annotations

import hashlib
import zipfile
from dataclasses import dataclass
from pathlib import Path

from . import systems

READ_LIMIT = 96 * 1024 * 1024       # a file over this is not read
ZIP_MEMBER_LIMIT = 64 * 1024 * 1024  # nor a zip member over this


class DumpError(Exception):
    """The file can't be read as one dump."""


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
    return Dump(name, data, hashlib.sha1(data).hexdigest(), want or systems.by_extension(name))
