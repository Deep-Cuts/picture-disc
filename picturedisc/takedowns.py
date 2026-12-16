"""The takedown list, and every dump of a game a notice names (design section 11).

`takedowns.tsv` lives in the frames repository, one line per subject,
tab-separated: system, subject, ref, day, note (`# ` lines are comments). A
subject is `sha1:<40 hex>` (every take of a dump), `take:<40 hex>:<16 hex>`
(one take) or, for a system named by its programs (DOS), `program:<8 hex>:<size>`
(every dump that one of the programs that could start it is: the crc32 and size
DOS.dat gives, as lists.program_keys keeps them). `publish` leaves out every
subject on the list, in this release and every later one, and copies the list
into the release (`release_text`: a program line goes in as a comment, followed
by a `sha1:` line for each dump it took down, so a reader of format 1 sees only
the subjects it knows).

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

HEADER = "# Picture Disc takedowns, format 1: system, subject, ref, day, note"
SUBJECT = re.compile(r"sha1:(?P<dump>[0-9a-f]{40})|take:(?P<of>[0-9a-f]{40}):(?P<take>[0-9a-f]{16})"
                     r"|program:(?P<program>[0-9a-f]{8}:[1-9][0-9]*)")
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
        m = SUBJECT.fullmatch(t.subject)
        if (len(cells) > 5 or t.system not in systems.SYSTEMS or not m or not t.ref or not DAY.fullmatch(t.day)
                or (m.group("program") and not systems.SYSTEMS[t.system].programs_dat)):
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
        self.programs: set[tuple[str, str]] = set()
        for t in lines:
            m = SUBJECT.fullmatch(t.subject)
            if m.group("dump"):
                self.dumps.add((t.system, m.group("dump")))
            elif m.group("program"):
                self.programs.add((t.system, m.group("program")))
            else:
                self.takes.add((t.system, m.group("of"), m.group("take")))

    def dump(self, system: str, *sha1s: str | None, programs: list[str] | tuple[str, ...] = ()) -> bool:
        """Whether a dump is taken down, by its sha1 or its headerless sha1, or (DOS) by one of
        the programs that could start it, as crc32:size (dos.program_keys)."""
        return (any(s and (system, s) in self.dumps for s in sha1s)
                or any((system, k) in self.programs for k in programs))

    def take(self, system: str, sha1: str, take: str) -> bool:
        return (system, sha1, take) in self.takes


def release_text(text: str, programs: dict[str, list[str]]) -> str:
    """A list as a release carries it: the same text, except that each `program:` line
    becomes a comment followed by a `sha1:` line for each dump of its system whose programs
    (sha1 -> crc32:size, from the scan) hold it, unless the list has that dump already.
    Liner Notes and any other reader of format 1 then see only dumps and takes. `text` is a
    list `read` took."""
    lines = []
    for raw in text.splitlines():
        cells = raw.split("\t") + [""] * 4
        lines.append(Takedown(*cells[:5]) if raw.strip() and not raw.startswith("#") else None)
    have = {(t.system, t.subject) for t in lines if t}
    out = []
    for raw, t in zip(text.splitlines(), lines):
        m = SUBJECT.fullmatch(t.subject) if t else None
        if not (m and m.group("program")):
            out.append(raw)
            continue
        out.append("# " + raw)
        for sha1 in sorted(s for s, keys in programs.items() if m.group("program") in keys):
            if (t.system, f"sha1:{sha1}") not in have:
                have.add((t.system, f"sha1:{sha1}"))
                out.append(Takedown(t.system, f"sha1:{sha1}", t.ref, t.day, f"its program {t.subject}").line())
    return "\n".join(out) + "\n" if out else ""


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
    note = f"every dump of the game named in {ref}"
    return [Takedown(system, f"sha1:{s}", ref, day, note) for s in sha1s], sorted(set(names))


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
    note = f"every dump started by a program of the game named in {ref}"
    return [Takedown(system, f"program:{k}", ref, day, note) for k in keys], sorted(set(names))
