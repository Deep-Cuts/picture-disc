"""People's verdicts on takes, and the rules run again over them (design sections 7 and 8).

A verdict line is tab-separated: system, sha1, kind, take, verdict, reason, ref, day
(`# ` lines are comments). `verdict` is ok, best, bad or none; `reason` is from
takes.REASONS. The owner's own verdicts wait in the work folder's verdicts.tsv
until `picture-disc publish` writes them into masters' verdicts/<system>.tsv
(there under Liner Notes' system ids, publish.py).

`check` is the list's own check (`verdicts check`, and masters' check reads the same): every line
parses, a file named for a system holds only that system, one line per take,
no `best` and `bad` on one take. `merge` is `picture-disc verdicts import`: a
contact sheet's file joins the work folder's list, a take's new line replacing
its old one. `ranked` applies verdicts to a dump's takes for publishing.

`replay` judges every take with an ok, best or bad verdict again from the facts
its dump's report saved (takes.judge, with the work folder's known screens), so
a rule change is measured on real takes: how many bad takes the rules catch, and
how many good ones they turn down. `duplicate` depends on the takes around it
and isn't replayed; a take judged only a duplicate counts as passing.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from pathlib import Path

from . import takes

KINDS = ("title", "snap")
VERDICTS = ("ok", "best", "bad", "none")
HEADER = "# Picture Disc verdicts, format 1: system, sha1, kind, take, verdict, reason, ref, day"
SHEET = "# sheet: "   # a contact sheet's file names the dumps it showed: system:sha1, space-separated


@dataclass(frozen=True)
class Verdict:
    system: str
    sha1: str
    kind: str
    take: str
    verdict: str
    reason: str
    ref: str
    day: str

    @property
    def key(self) -> tuple[str, str, str, str]:
        """What one line is about: a take, or every take of a kind (`none`, take `*`)."""
        return self.system, self.sha1, self.kind, self.take

    def line(self) -> str:
        return "\t".join((self.system, self.sha1, self.kind, self.take, self.verdict, self.reason,
                          self.ref, self.day))


def read(path: str | Path) -> list[Verdict]:
    """The verdict lines of a file. Raises ValueError naming the first bad line."""
    out = []
    for n, line in enumerate(Path(path).read_text().splitlines(), 1):
        if not line.strip() or line.startswith("#"):
            continue
        cells = line.split("\t")
        cells += [""] * (8 - len(cells))
        v = Verdict(*cells[:8])
        if (len(cells) > 8 or len(v.sha1) != 40 or v.kind not in KINDS or v.verdict not in VERDICTS
                or (v.reason and v.reason not in takes.REASONS) or not v.take
                or (v.take == "*") != (v.verdict == "none")):
            raise ValueError(f"{path}:{n}: not a verdict line: {line!r}")
        out.append(v)
    return out


def sheet_dumps(path: str | Path) -> set[tuple[str, str]]:
    """The (system, sha1) of every dump a contact sheet's file says it showed."""
    out = set()
    for line in Path(path).read_text().splitlines():
        if line.startswith(SHEET):
            for word in line[len(SHEET):].split():
                system, _, sha1 = word.partition(":")
                if system and len(sha1) == 40:
                    out.add((system, sha1))
    return out


def check(lines: list[Verdict], system: str | None = None) -> list[str]:
    """What is wrong with a verdict list beyond its lines' own shape: a line of another
    system in a file named for one, two lines on one take, `best` and `bad` on one take."""
    out, seen = [], {}
    for v in lines:
        if system is not None and v.system != system:
            out.append(f"a {v.system} line in the {system} list: {v.sha1} {v.kind} {v.take}")
        if v.key in seen:
            both = {seen[v.key], v.verdict}
            what = "best and bad" if both == {"best", "bad"} else "two lines"
            out.append(f"{what} on one take: {v.system} {v.sha1} {v.kind} {v.take}")
        seen[v.key] = v.verdict
    return out


def write(path: str | Path, lines: list[Verdict]) -> None:
    """Write a verdict list, sorted by system, dump, kind and take, whole or not at all."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text("\n".join([HEADER] + [v.line() for v in sorted(lines, key=lambda v: v.key)]) + "\n")
    tmp.replace(path)


def merge(old: list[Verdict], new: list[Verdict], dumps: set[tuple[str, str]] = frozenset()) -> list[Verdict]:
    """The work folder's list after importing `new`: the old lines on `dumps` (the dumps a
    contact sheet showed, whose marks the sheet's file holds whole) go, and a new line
    replaces an old one on the same take."""
    keep = {v.key: v for v in old if (v.system, v.sha1) not in dumps}
    for v in new:
        keep[v.key] = v
    return list(keep.values())


def ranked(report: dict, lines: list[Verdict]) -> list[dict]:
    """A dump's takes after the verdicts on them (design section 7, How they are ranked):
    `none` drops every take of its kind, `bad` drops a take, `ok` or `best` brings back a
    take the rules turned down (after the kept ones), and `best` goes first. Each take
    comes back with its new rank, 1 first in each kind. A contributed take (verify.merged)
    comes back as a turned-down one does, after them."""
    mine = {(v.kind, v.take): v.verdict for v in lines
            if v.system == report.get("system") and v.sha1 == report.get("sha1")}
    out = []
    for kind in KINDS:
        if mine.get((kind, "*")) == "none":
            continue
        kept = sorted((t for t in report.get("takes", []) if t["kind"] == kind), key=lambda t: t["rank"])
        back = [t for t in report.get("rejects", []) + report.get("contributed", [])
                if t["kind"] == kind and mine.get((kind, t["take"])) in ("ok", "best")]
        these = [t for t in kept + back if mine.get((kind, t["take"])) != "bad"]
        these.sort(key=lambda t: mine.get((kind, t["take"])) != "best")
        out += [dict(t, rank=n) for n, t in enumerate(these, 1)]
    return out


def report(work: Path, system: str, sha1: str) -> dict | None:
    path = work / "takes" / system / sha1[:2] / f"{sha1}.json"
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return None


def screens(work: Path, system: str) -> list[tuple[str, str]]:
    from .run import read_screens
    path = work / "screens" / f"{system}.tsv"
    return read_screens(path) if path.is_file() else []


def replay(work: Path, lines: list[Verdict]) -> dict:
    """Judge each take with an ok, best or bad verdict again. Returns the counts and the
    takes behind them: `caught` and `missed` (bad takes the rules do and don't turn
    down), `wrong` and `passed` (good takes they do and don't), `gone` (no report or no
    such take in it)."""
    out = {"caught": [], "missed": [], "wrong": [], "passed": [], "gone": []}
    known: dict[str, list] = {}
    for v in lines:
        if v.verdict == "none":
            continue
        r = report(work, v.system, v.sha1)
        entry = None
        if r is not None:
            entry = next((t for t in r.get("takes", []) + r.get("rejects", [])
                          if t["take"] == v.take and t["kind"] == v.kind), None)
        if entry is None:
            from .verify import contributed
            if not any(t["take"] == v.take for t in contributed(work, v.system, v.sha1)["takes"]):
                out["gone"].append((v, []))   # a contributed take has no facts to judge: left out
            continue
        if v.system not in known:
            known[v.system] = screens(work, v.system)
        reasons = takes.judge(entry["facts"], v.kind, known[v.system])
        good = v.verdict in ("ok", "best")
        out[("wrong" if reasons else "passed") if good else ("caught" if reasons else "missed")].append((v, reasons))
    return out


def boot_screens(work: Path, lines: list[Verdict]) -> list[tuple[Verdict, str]]:
    """The takes marked bad as `boot` whose screen screens/<system>.tsv doesn't know yet,
    each with its coarse signature (one per screen)."""
    out, known = [], {}
    for v in lines:
        if v.verdict != "bad" or v.reason != "boot":
            continue
        r = report(work, v.system, v.sha1)
        entry = r and next((t for t in r.get("takes", []) + r.get("rejects", []) if t["take"] == v.take), None)
        sig = entry and entry.get("facts", {}).get("screen")
        if not sig:
            continue
        if v.system not in known:
            known[v.system] = screens(work, v.system)
        if takes.known_screen({"screen": sig}, known[v.system]):
            continue
        known[v.system].append((sig, v.take))
        out.append((v, sig))
    return out


def add_screens(work: Path, found: list[tuple[Verdict, str]]) -> list[Path]:
    """Add each screen to its system's screens/<system>.tsv, named for the take it came
    from, so capture turns it down as `boot` from then on. Returns the files written."""
    wrote = []
    for v, sig in found:
        path = work / "screens" / f"{v.system}.tsv"
        path.parent.mkdir(parents=True, exist_ok=True)
        head = "" if path.is_file() else "# Known bad screens: coarse signature, name (design section 7)\n"
        with path.open("a") as f:
            f.write(f"{head}{sig}\tmarked boot on {v.sha1[:12]} take {v.take}, {v.day}\n")
        if path not in wrote:
            wrote.append(path)
    return wrote
