"""Dump lists: which public list names a dump, by its sha1.

libretro-database (github.com/libretro/libretro-database) carries No-Intro's,
Redump's, TOSEC's and its own homebrew DATs under `metadat/<list>/`, one
file per system, named as `systems.System.lists` gives them. `update`
lists each of those four folders through GitHub's contents API (one request
a folder) and fetches a DAT from raw.githubusercontent.com only when its
blob sha moved since it was last read, checking the bytes against that sha.

Only the sha1s are kept: `<work>/lists/<list>/<DAT name>.tsv`, one sha1 a
line under a header that holds the blob sha. No game name from a DAT is
copied anywhere (design section 9: IDs only). A NES DAT lists each dump
twice, with its 16-byte header and without (`.unh`), so a file whose header
differs from No-Intro's is still found by the sha1 of what follows it
(library.headerless).

DOS games have no dump list: libretro-database's only DOS list,
`dat/DOS.dat`, names each game's main program by its CRC32 and size, and a
DOS dump is keyed by its files (dos.manifest). So a DOS dump is named when
one of the programs that could start it (dos.programs) is a program DOS.dat
names, by `<crc32>:<size>` (dos.program_keys): the list `libretro-dos`,
kept as those keys, one a line, under the same header (`programs`). Only
.exe, .com and .bat entries are kept; DOS.dat's disk images aren't programs.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

from . import systems

LISTS = ("no-intro", "redump", "tosec", "homebrew")  # a dump two lists name counts as the first's
LISTING = "https://api.github.com/repos/libretro/libretro-database/contents/metadat/{list}"
RAW = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/{list}/{name}"
SHA1_RE = re.compile(rb"\bsha1\s+([0-9A-Fa-f]{40})\b")
HEADER = "# Picture Disc dump list, format 1: the sha1 of every dump in libretro-database's metadat/{path}\n"
PROGRAMS = "libretro-dos"   # the list of a system that names its programs (systems.System.programs_dat)
PROGRAM_FILE = "https://api.github.com/repos/libretro/libretro-database/contents/dat/{name}"
PROGRAM_RAW = "https://raw.githubusercontent.com/libretro/libretro-database/master/dat/{name}"
PROGRAM_HEADER = ("# Picture Disc dump list, format 1: the crc32:size of every program in libretro-database's "
                  "dat/{path}\n")
ROM_RE = re.compile(rb"\brom \((.*?)\)\s*\n", re.S)
ROM_NAME = re.compile(rb'\bname "((?:[^"\\]|\\.)*)"')
ROM_SIZE = re.compile(rb"\bsize (\d+)\b")
ROM_CRC = re.compile(rb"\bcrc ([0-9A-Fa-f]{8})\b")


def fetch(url: str) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "picture-disc"})
    with urllib.request.urlopen(req, timeout=120) as r:
        return r.read()


def blob_sha(data: bytes) -> str:
    """The sha GitHub lists for a file with these bytes (git's blob id)."""
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def sha1s(dat: bytes) -> list[str]:
    """Every rom sha1 a clrmamepro DAT gives, lower case, sorted, once each."""
    return sorted({m.group(1).decode().lower() for m in SHA1_RE.finditer(dat)})


def program_keys(dat: bytes) -> list[str]:
    """Every program (.exe, .com, .bat) a clrmamepro DAT names, as `<crc32>:<size>` (crc32
    lower case), sorted, once each."""
    out = set()
    for m in ROM_RE.finditer(dat):
        name, size, crc = ROM_NAME.search(m.group(1)), ROM_SIZE.search(m.group(1)), ROM_CRC.search(m.group(1))
        if name and size and crc and name.group(1).lower().endswith((b".exe", b".com", b".bat")):
            out.add(f"{crc.group(1).decode().lower()}:{int(size.group(1))}")
    return sorted(out)


def folder(work: Path) -> Path:
    return Path(work) / "lists"


def kept(work: Path, lst: str, name: str) -> Path:
    """Where one DAT's sha1s are kept: lists/<list>/<name>.tsv."""
    return folder(work) / lst / f"{name}.tsv"


def program_list(work: Path, system_id: str) -> Path | None:
    """The kept list of the programs a system's DAT names (DOS.dat), if it was fetched: what a
    capture is handed to choose among several programs (dos.choose)."""
    name = systems.SYSTEMS[system_id].programs_dat
    path = kept(work, PROGRAMS, name) if name else None
    return path if path is not None and path.is_file() else None


def read_keys(path: str | Path) -> frozenset[str]:
    """The keys of a kept list, its comment lines left out."""
    return frozenset(line for line in Path(path).read_text().splitlines() if line and not line.startswith("#"))


def blob_of(path: Path) -> str | None:
    """The blob sha a kept list was read from (its second line), or None."""
    try:
        with open(path) as f:
            f.readline()
            line = f.readline()
    except OSError:
        return None
    return line.split()[-1] if line.startswith("# blob ") else None


def _write(path: Path, source: str, blob: str, hashes: list[str], header: str = HEADER) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(header.format(path=source) + f"# blob {blob}\n" + "".join(h + "\n" for h in hashes))
    os.replace(tmp, path)


def programs(work: Path, name: str, get=fetch, log=print) -> str:
    """Bring the kept program list of one DAT in libretro-database's dat/ (DOS) up to date,
    asking GitHub for its blob sha and fetching it only when that moved. Returns
    "fetched", "same" or "gone"."""
    path = kept(work, PROGRAMS, name)
    try:
        info = json.loads(get(PROGRAM_FILE.format(name=urllib.parse.quote(name + ".dat"))))
    except urllib.error.HTTPError as e:
        e.close()
        if e.code != 404:
            raise
        info = None
    if not isinstance(info, dict) or not isinstance(info.get("sha"), str):
        if info is not None:
            raise ValueError(f"GitHub's entry for dat/{name}.dat is not a file: {str(info)[:200]}")
        if path.exists():
            path.unlink()
        return "gone"
    if blob_of(path) == info["sha"]:
        return "same"
    data = get(PROGRAM_RAW.format(name=urllib.parse.quote(name + ".dat")))
    if blob_sha(data) != info["sha"]:
        raise ValueError(f"dat/{name}.dat isn't the file GitHub listed (blob sha differs)")
    keys = program_keys(data)
    _write(path, f"{name}.dat", info["sha"], keys, PROGRAM_HEADER)
    log(f"{PROGRAMS}/{name}: {len(keys):,} programs")
    return "fetched"


def update(work: Path, system_ids: list[str] | None = None, get=fetch, log=print) -> dict:
    """Bring the kept lists of these systems (default all) up to libretro-database's.
    Returns {"fetched": [...], "same": [...], "gone": [...]}, paths as <list>/<name>.
    Raises OSError or ValueError when GitHub can't be read; what was kept stays."""
    names = {n for sid in (system_ids or systems.SYSTEMS) for n in systems.SYSTEMS[sid].lists}
    done = {"fetched": [], "same": [], "gone": []}
    for dat in sorted({systems.SYSTEMS[sid].programs_dat for sid in (system_ids or systems.SYSTEMS)} - {""}):
        done[programs(work, dat, get, log)].append(f"{PROGRAMS}/{dat}")
    if not names:
        return done
    for lst in LISTS:
        listing = json.loads(get(LISTING.format(list=lst)))
        if not isinstance(listing, list):
            raise ValueError(f"GitHub's listing of {lst} is not a list: {str(listing)[:200]}")
        blobs = {e["name"][:-4]: e["sha"] for e in listing if isinstance(e, dict) and e.get("type") == "file"
                 and str(e.get("name", "")).endswith(".dat") and isinstance(e.get("sha"), str)}
        for name in sorted(names):
            path, where = kept(work, lst, name), f"{lst}/{name}"
            if name not in blobs:
                if path.exists():
                    path.unlink()
                    done["gone"].append(where)
                continue
            if blob_of(path) == blobs[name]:
                done["same"].append(where)
                continue
            data = get(RAW.format(list=lst, name=urllib.parse.quote(name + ".dat")))
            if blob_sha(data) != blobs[name]:
                raise ValueError(f"{where}.dat isn't the file GitHub listed (blob sha differs)")
            hashes = sha1s(data)
            _write(path, f"{where}.dat", blobs[name], hashes)
            done["fetched"].append(where)
            log(f"{where}: {len(hashes):,} sha1s")
    return done


class Lists:
    """The kept lists of a work folder, read once per system."""

    def __init__(self, work: Path):
        self.work = Path(work)
        self._by_system: dict[str, dict[str, str]] = {}

    def of(self, system_id: str) -> dict[str, str]:
        """sha1 (or a program's crc32:size) -> the first list (LISTS order) that names it,
        for one system."""
        if system_id not in self._by_system:
            system = systems.SYSTEMS[system_id]
            table: dict[str, str] = {}
            wanted = [(PROGRAMS, system.programs_dat)] if system.programs_dat else []
            # later lists first, so the first list's name wins
            wanted += [(lst, name) for lst in reversed(LISTS) for name in system.lists]
            for lst, name in wanted:
                try:
                    text = kept(self.work, lst, name).read_text()
                except OSError:
                    continue
                for line in text.splitlines():
                    if line and not line.startswith("#"):
                        table[line] = lst
            self._by_system[system_id] = table
        return self._by_system[system_id]

    def read(self, system_id: str) -> bool:
        """Whether any list of this system has been fetched."""
        return bool(self.of(system_id))

    def lookup(self, system_id: str, sha1: str, headerless: str | None = None,
               programs: list[str] | tuple[str, ...] = ()) -> str | None:
        """The list that names this dump, by its sha1, else the sha1 of it without its header,
        else (DOS) one of the programs that could start it, as crc32:size."""
        table = self.of(system_id)
        found = [table[k] for k in (sha1, headerless) if k and k in table]
        if found:   # the first list by either: TOSEC names a NES file whole, No-Intro only without its header
            return min(found, key=lambda l: LISTS.index(l) if l in LISTS else len(LISTS))
        return next((table[k] for k in programs if k in table), None)
