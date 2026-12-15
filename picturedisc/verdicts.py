"""People's verdicts on takes, and the rules run again over them (design sections 7 and 8).

A verdict line is tab-separated: system, sha1, kind, take, verdict, reason, ref, day
(`# ` lines are comments). `verdict` is ok, best, bad or none; `reason` is from
takes.REASONS. The owner's own verdicts wait in the work folder's verdicts.tsv
until they are committed to the frames repository.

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
            out["gone"].append((v, []))
            continue
        if v.system not in known:
            known[v.system] = screens(work, v.system)
        reasons = takes.judge(entry["facts"], v.kind, known[v.system])
        good = v.verdict in ("ok", "best")
        out[("wrong" if reasons else "passed") if good else ("caught" if reasons else "missed")].append((v, reasons))
    return out
