"""The takedown list, and every dump of a game a notice names (design section 11).

`takedowns.tsv` lives in the frames repository, one line per subject,
tab-separated: system, subject, ref, day, note (`# ` lines are comments). A
subject is `sha1:<40 hex>` (every take of a dump) or `take:<40 hex>:<16 hex>`
(one take). `publish` leaves out every subject on the list, in this release
and every later one, and copies the list into the release.

A notice names a game, not a hash. `game_lines` finds every dump of the game
in the system's DATs (libretro-database's No-Intro, Redump, TOSEC and
homebrew), so the owner can add a line for each. libretro-database's DATs
carry no clone groups, so a game is every entry whose title, the name before
its first `(` or `[`, is the one asked for: "Thwaite (World)" and
"Thwaite (World) (Rev 1)" are one game. A NES DAT lists each dump with its
header and without (`.unh`); both sha1s go on the list, and publish checks a
dump's headerless sha1 too, so a copy whose header differs is still caught.
The game's name is only printed for the owner to read, never written: the
list carries IDs, as the index does.
"""

from __future__ import annotations

import re
import urllib.error
import urllib.parse
from dataclasses import dataclass
from pathlib import Path

from . import lists, systems

HEADER = "# Picture Disc takedowns, format 1: system, subject, ref, day, note"
SUBJECT = re.compile(r"sha1:([0-9a-f]{40})|take:([0-9a-f]{40}):([0-9a-f]{16})")
DAY = re.compile(r"\d{4}-\d{2}-\d{2}")
GAME = re.compile(rb'game \(\s*name "((?:[^"\\]|\\.)*)"(.*?)\n\)', re.S)


@dataclass(frozen=True)
class Takedown:
    system: str
    subject: str
    ref: str
    day: str
    note: str

    def line(self) -> str:
        return "\t".join((self.system, self.subject, self.ref, self.day, self.note))


def read(path: str | Path) -> list[Takedown]:
    """The lines of a takedown list. Raises ValueError naming the first bad line."""
    out = []
    for n, line in enumerate(Path(path).read_text().splitlines(), 1):
        if not line.strip() or line.startswith("#"):
            continue
        cells = line.split("\t")
        cells += [""] * (5 - len(cells))
        t = Takedown(*cells[:5])
        if (len(cells) > 5 or t.system not in systems.SYSTEMS or not SUBJECT.fullmatch(t.subject)
                or not t.ref or not DAY.fullmatch(t.day)):
            raise ValueError(f"{path}:{n}: not a takedown line: {line!r}")
        out.append(t)
    return out


def check(lines: list[Takedown]) -> list[str]:
    """What is wrong with a list beyond its lines' shape: a subject listed twice."""
    seen, out = set(), []
    for t in lines:
        if (t.system, t.subject) in seen:
            out.append(f"listed twice: {t.system} {t.subject}")
        seen.add((t.system, t.subject))
    return out


class Gone:
    """What a takedown list keeps out, asked one dump or take at a time."""

    def __init__(self, lines: list[Takedown] = ()):
        self.dumps: set[tuple[str, str]] = set()
        self.takes: set[tuple[str, str, str]] = set()
        for t in lines:
            m = SUBJECT.fullmatch(t.subject)
            if m.group(1):
                self.dumps.add((t.system, m.group(1)))
            else:
                self.takes.add((t.system, m.group(2), m.group(3)))

    def dump(self, system: str, *sha1s: str | None) -> bool:
        """Whether a dump is taken down, by its sha1 or its headerless sha1."""
        return any(s and (system, s) in self.dumps for s in sha1s)

    def take(self, system: str, sha1: str, take: str) -> bool:
        return (system, sha1, take) in self.takes


def title(name: str) -> str:
    """A DAT entry's game title: its name before the first ( or [, folded for matching."""
    return re.split(r"[(\[]", name, maxsplit=1)[0].strip().casefold()


def games(dat: bytes) -> list[tuple[str, list[str]]]:
    """Every (name, sha1s) entry of a clrmamepro DAT, sha1s lower case."""
    return [(m.group(1).decode("utf-8", "replace"), [s.decode().lower() for s in lists.SHA1_RE.findall(m.group(2))])
            for m in GAME.finditer(dat)]


def fetch_dats(system: str, get=lists.fetch) -> list[bytes]:
    """The system's DATs from libretro-database, each list that has one."""
    out = []
    for lst in lists.LISTS:
        for name in systems.SYSTEMS[system].lists:
            try:
                out.append(get(lists.RAW.format(list=lst, name=urllib.parse.quote(name + ".dat"))))
            except urllib.error.HTTPError as e:
                if e.code != 404:
                    raise
    return out


def game_lines(dats: list[bytes], system: str, game: str, ref: str, day: str) -> tuple[list[Takedown], list[str]]:
    """A takedown line for every dump of `game` in these DATs, and the entry names it matched
    (for the owner to read). No match: no lines, and the names of titles that contain the
    words asked for, as suggestions."""
    want = title(game)
    sha1s, names, near = [], [], set()
    for dat in dats:
        for name, hashes in games(dat):
            t = title(name)
            if t == want:
                names.append(name)
                sha1s += [s for s in hashes if s not in sha1s]
            elif want in t:
                near.add(name.split(" (")[0])
    if not sha1s:
        return [], sorted(near)[:20]
    note = f"every dump of the game named in {ref}"
    return [Takedown(system, f"sha1:{s}", ref, day, note) for s in sha1s], sorted(set(names))
