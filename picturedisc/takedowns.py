"""The takedown log, masters' `withdrawn.tsv`, and every dump of a game a notice names (design section 11).

Masters (the private Deep-Cuts/masters, Liner Notes' docs/design/masters.md section 7) keeps one
takedown log for text and frames alike, by hand: one withdrawal a line, six tab-separated fields,
`kind, system, key, day, ref, why` (`#` lines are comments). `system` is a Liner Notes id
(systems.liner_notes_id: `zxspectrum`, not `zx`), or empty for every system. Picture Disc reads its
`frame` lines, whose key is

    <sha1>                    every take of a dump (by its sha1 or, NES, its headerless sha1)
    <sha1>/<take>             one take
    program:<crc32>:<size>    (DOS) every dump that one of the programs that could start it is:
                              the crc32 and size DOS.dat gives, as lists.program_keys keeps them

and checks the other kinds (article, item, dump, picture) only for their shape, since Liner Notes
reads them. `publish` refuses to copy in a frame a line covers, and masters' check fails a push
that holds one, so a frame stays out for good even when the same dump is captured again.

A notice names a game, not a hash. `game_lines` finds every dump of the game
in the system's DATs (libretro-database's No-Intro, Redump, TOSEC and
homebrew), so the owner can add a line for each. libretro-database's DATs
carry no clone groups, so a game is every entry whose title, the name before
its first `(` or `[`, is the one asked for: "Thwaite (World)" and
"Thwaite (World) (Rev 1)" are one game. A NES DAT lists each dump with its
header and without (`.unh`); both sha1s go on the log, and publish checks a
dump's headerless sha1 too, so a copy whose header differs is still caught.
The game's name is only printed for the owner to read, never written: the
log carries IDs, as the manifest does.

A DOS game is named by its main program, not by a dump's sha1 (lists.py), and
DOS.dat's entries each name one file. So for DOS `game_lines` reads DOS.dat
and gives a `program:` line for each program of an entry titled as asked; an
entry that names a disk image gives none, since a dump is named only by its
programs (one on the image included) and one that DOS.dat doesn't name by a
program is never published.
"""

from __future__ import annotations

import re
import urllib.error
import urllib.parse
from dataclasses import dataclass
from pathlib import Path

from . import lists, systems

FIELDS = ("kind", "system", "key", "day", "ref", "why")
KINDS = ("article", "item", "dump", "picture", "frame")
FRAME_KEY = re.compile(r"(?P<dump>[0-9a-f]{40})(?:/(?P<take>[0-9a-f]{16}))?"
                       r"|program:(?P<program>[0-9a-f]{8}:[1-9][0-9]*)")
SYSTEM = re.compile(r"[a-z0-9_-]*")
DAY = re.compile(r"\d{4}-\d{2}-\d{2}")
GAME = re.compile(rb'game \(\s*name "((?:[^"\\]|\\.)*)"(.*?)\n\)', re.S)


@dataclass(frozen=True)
class Takedown:
    kind: str
    system: str   # a Liner Notes id, or "" for every system
    key: str
    day: str
    ref: str
    why: str

    def line(self) -> str:
        return "\t".join((self.kind, self.system, self.key, self.day, self.ref, self.why))


def read(path: str | Path) -> list[Takedown]:
    """The lines of a takedown log. Raises ValueError naming the first bad line: a takedown
    must never be missed quietly."""
    out = []
    for n, line in enumerate(Path(path).read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        cells = line.split("\t")
        if len(cells) != len(FIELDS):
            raise ValueError(f"{path}:{n}: a withdrawal is kind, system, key, day, ref and why, "
                             f"separated by tabs: {line!r}")
        t = Takedown(*(c.strip() for c in cells))
        if t.kind == "frame":
            t = Takedown(t.kind, t.system, t.key.lower(), t.day, t.ref, t.why)
        m = FRAME_KEY.fullmatch(t.key) if t.kind == "frame" else None
        sid = systems.from_liner_notes(t.system) if t.system else ""
        named_by_programs = sid == "" or (sid is not None and systems.SYSTEMS[sid].programs_dat)
        if (t.kind not in KINDS or not t.key or not SYSTEM.fullmatch(t.system) or not DAY.fullmatch(t.day)
                or (t.kind == "frame" and not m) or (m and m.group("program") and not named_by_programs)):
            raise ValueError(f"{path}:{n}: not a withdrawal: {line!r}")
        out.append(t)
    return out


def check(lines: list[Takedown]) -> list[str]:
    """What is wrong with a log beyond its lines' shape: a withdrawal listed twice."""
    seen, out = set(), []
    for t in lines:
        if (t.kind, t.system, t.key) in seen:
            out.append(f"listed twice: {t.kind} {t.system or '(every system)'} {t.key}")
        seen.add((t.kind, t.system, t.key))
    return out


class Gone:
    """What a takedown log keeps out of the frames, asked one dump or take at a time by
    Picture Disc's system id. A line with no system covers every system."""

    def __init__(self, lines: list[Takedown] = ()):
        self.dumps: set[tuple[str, str]] = set()
        self.takes: set[tuple[str, str, str]] = set()
        self.programs: set[tuple[str, str]] = set()
        for t in lines:
            if t.kind != "frame":
                continue
            sid = "" if not t.system else systems.from_liner_notes(t.system)
            if sid is None:   # a system Picture Disc doesn't capture
                continue
            m = FRAME_KEY.fullmatch(t.key)
            if m.group("program"):
                self.programs.add((sid, m.group("program")))
            elif m.group("take"):
                self.takes.add((sid, m.group("dump"), m.group("take")))
            else:
                self.dumps.add((sid, m.group("dump")))

    def dump(self, system: str, *sha1s: str | None, programs: list[str] | tuple[str, ...] = ()) -> bool:
        """Whether a dump is taken down, by its sha1 or its headerless sha1, or (DOS) by one of
        the programs that could start it, as crc32:size (dos.program_keys)."""
        return (any(s and ((system, s) in self.dumps or ("", s) in self.dumps) for s in sha1s)
                or any((system, k) in self.programs or ("", k) in self.programs for k in programs))

    def take(self, system: str, sha1: str, take: str) -> bool:
        return (system, sha1, take) in self.takes or ("", sha1, take) in self.takes


def title(name: str) -> str:
    """A DAT entry's game title: its name before the first ( or [, folded for matching."""
    return re.split(r"[(\[]", name, maxsplit=1)[0].strip().casefold()


def games(dat: bytes) -> list[tuple[str, list[str]]]:
    """Every (name, sha1s) entry of a clrmamepro DAT, sha1s lower case."""
    return [(m.group(1).decode("utf-8", "replace"), [s.decode().lower() for s in lists.SHA1_RE.findall(m.group(2))])
            for m in GAME.finditer(dat)]


def fetch_dats(system: str, get=lists.fetch) -> list[bytes]:
    """The system's DATs from libretro-database, each list that has one, and (DOS) the DAT
    that names its programs."""
    out = []
    if systems.SYSTEMS[system].programs_dat:
        out.append(get(lists.PROGRAM_RAW.format(name=urllib.parse.quote(systems.SYSTEMS[system].programs_dat + ".dat"))))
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
    if systems.SYSTEMS[system].programs_dat:
        return program_lines(dats, system, game, ref, day)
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
    why = f"every dump of the game named in {ref}"
    lid = systems.liner_notes_id(system)
    return [Takedown("frame", lid, s, day, ref, why) for s in sha1s], sorted(set(names))


def entries(dat: bytes) -> list[tuple[str, bytes]]:
    """Every (name, body) entry of a clrmamepro DAT, the body holding its roms."""
    return [(m.group(1).decode("utf-8", "replace"), m.group(2)) for m in GAME.finditer(dat)]


def program_lines(dats: list[bytes], system: str, game: str, ref: str, day: str) -> tuple[list[Takedown], list[str]]:
    """game_lines for a system named by its programs (DOS.dat): a `program:` line for every
    program of an entry titled as asked, and those entries as the owner reads them (title,
    year, developer, file; a disk image is marked as given no line)."""
    want = title(game)
    keys, names, near = [], [], set()
    for dat in dats:
        for name, body in entries(dat):
            t = title(name)
            if t != want:
                if want in t:
                    near.add(name.split(" (")[0])
                continue
            about = ", ".join(v.decode("utf-8", "replace") for v in (
                *(m.group(1) for m in [re.search(rb'\breleaseyear "([^"]*)"', body)] if m),
                *(m.group(1) for m in [re.search(rb'\bdeveloper "((?:[^"\\]|\\.)*)"', body)] if m)))
            for k in lists.program_keys(b"game (\n" + body + b"\n)\n"):
                if k not in keys:
                    keys.append(k)
            for rom in lists.ROM_RE.finditer(body + b"\n"):
                file = lists.ROM_NAME.search(rom.group(1))
                file = file.group(1).decode("utf-8", "replace") if file else "?"
                image = "" if file.lower().endswith((".exe", ".com", ".bat")) else ", a disk image: no line"
                names.append(f"{name} ({about}): {file}{image}" if about else f"{name}: {file}{image}")
    if not keys:
        return [], sorted(set(names)) if names else sorted(near)[:20]
    why = f"every dump started by a program of the game named in {ref}"
    lid = systems.liner_notes_id(system)
    return [Takedown("frame", lid, f"program:{k}", day, ref, why) for k in keys], sorted(set(names))
