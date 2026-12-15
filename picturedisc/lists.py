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
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import urllib.parse
import urllib.request
from pathlib import Path

from . import systems

LISTS = ("no-intro", "redump", "tosec", "homebrew")  # a dump two lists name counts as the first's
LISTING = "https://api.github.com/repos/libretro/libretro-database/contents/metadat/{list}"
RAW = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/{list}/{name}"
SHA1_RE = re.compile(rb"\bsha1\s+([0-9A-Fa-f]{40})\b")
HEADER = "# Picture Disc dump list, format 1: the sha1 of every dump in libretro-database's metadat/{path}\n"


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


def folder(work: Path) -> Path:
    return Path(work) / "lists"


def kept(work: Path, lst: str, name: str) -> Path:
    """Where one DAT's sha1s are kept: lists/<list>/<name>.tsv."""
    return folder(work) / lst / f"{name}.tsv"


def blob_of(path: Path) -> str | None:
    """The blob sha a kept list was read from (its second line), or None."""
    try:
        with open(path) as f:
            f.readline()
            line = f.readline()
    except OSError:
        return None
    return line.split()[-1] if line.startswith("# blob ") else None


def _write(path: Path, source: str, blob: str, hashes: list[str]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(HEADER.format(path=source) + f"# blob {blob}\n" + "".join(h + "\n" for h in hashes))
    os.replace(tmp, path)


def update(work: Path, system_ids: list[str] | None = None, get=fetch, log=print) -> dict:
    """Bring the kept lists of these systems (default all) up to libretro-database's.
    Returns {"fetched": [...], "same": [...], "gone": [...]}, paths as <list>/<name>.
    Raises OSError or ValueError when GitHub can't be read; what was kept stays."""
    names = {n for sid in (system_ids or systems.SYSTEMS) for n in systems.SYSTEMS[sid].lists}
    done = {"fetched": [], "same": [], "gone": []}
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
        """sha1 -> the first list (LISTS order) that names it, for one system."""
        if system_id not in self._by_system:
            table: dict[str, str] = {}
            for lst in reversed(LISTS):  # later lists first, so the first list's name wins
                for name in systems.SYSTEMS[system_id].lists:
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

    def lookup(self, system_id: str, sha1: str, headerless: str | None = None) -> str | None:
        """The list that names this dump, by its sha1 or else the sha1 of it without its header."""
        table = self.of(system_id)
        return table.get(sha1) or (table.get(headerless) if headerless else None)
