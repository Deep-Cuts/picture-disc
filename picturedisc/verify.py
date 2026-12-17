"""Contributed takes: a submission, and checking one by making its takes again (design section 13).

A contributor runs `picture-disc capture --share` on their own copy of a dump.
`share` turns the capture's report into a submission: the system, the dump's
sha1, and for each kept take its kind, frame, take id and score and the
recipe that makes it (run.take_recipe), with those recipes. No picture, no
file name, no path. They paste it into the `frames-for-a-dump.yml` issue
form on Deep-Cuts/pressings.

`verify` checks one on the owner's machine, never anywhere else: the dump is
listed, the owner has a copy of it (the scan's `hashes.jsonl`, the file read
again to check its sha1), every recipe was made by this runner on a core
built at its pin, and running the owner's copy with each recipe's options and
presses from power-on gives every take's id at its frame. When all of that
holds, the takes go into `<work>/contributed/<system>/<sha1>.json` with the
contributor's GitHub login as `by`, their frames (rendered here, from the
owner's copy) beside the owner's in `frames/`. Otherwise it says what
differed. It reads no issue and writes to none: the owner hands it the
submission and the login, and answers the issue himself.

A contributed take is reviewed like any other: the contact sheet shows it
apart, and it goes into a release only when marked ok or best. A submission
that names a better frame for a dump already captured is the same check; the
owner marks the take best on the sheet.
"""

from __future__ import annotations

import datetime as dt
import json
import re
import shutil
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

from . import cores, library, lists, run, systems

FORMAT = "picture-disc submission 1"
KINDS = ("title", "snap")
HEX40 = re.compile(r"[0-9a-f]{40}")
HEX16 = re.compile(r"[0-9a-f]{16}")
HEX12 = re.compile(r"[0-9a-f]{12}")
LOGIN = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9]|-(?=[A-Za-z0-9])){0,38}")   # a GitHub login
MOST_TAKES = 12   # a submission's takes at most: a capture keeps six
# What a recipe says about how the game ran beyond its options and presses; the run here must say
# the same (run.wiring).
RAN = ("runner", "core", "core_commit", "content_name", "pads", "wiring", "clock", "disks", "joystick")


# -- a submission ---------------------------------------------------------------------

def share(report: dict) -> dict:
    """A capture's kept takes as a submission. Raises ValueError for a report with none."""
    if not report.get("ok") or not report.get("takes"):
        raise ValueError("the capture kept no takes to share")
    recipes, takes = {}, []
    for t in report["takes"]:
        recipe = run.take_recipe(report, t)
        if recipe is None:
            continue
        rid = run.recipe_id(recipe)
        recipes[rid] = recipe
        takes.append({"kind": t["kind"], "frame": t["frame"], "take": t["take"], "recipe": rid,
                      **({"score": t["score"]} if t.get("score") is not None else {})})
    if not takes:
        raise ValueError("no take of the capture can be made again from its recipe")
    return {"format": FORMAT, "system": report["system"], "sha1": report["sha1"], "takes": takes,
            "recipes": dict(sorted(recipes.items()))}


def private(sub: dict, path: Path) -> list[str]:
    """What in a submission would tell where the contributor keeps the dump: its file's name
    or its folder. Empty when nothing does."""
    text = json.dumps(sub, ensure_ascii=False)
    path = Path(path).resolve()
    out = []
    if path.name in text:
        out.append(f"the file's name {path.name!r}")
    if str(path.parent) in text:
        out.append(f"its folder {str(path.parent)!r}")
    if str(Path.home()) in text:
        out.append("your home folder")
    return out


def write_share(work: Path, report: dict, path: Path) -> Path:
    """Write a capture's submission to <work>/submissions/<system>-<sha1>.json. Raises
    ValueError when there is nothing to share, or the file's name or folder is in it."""
    sub = share(report)
    leaks = private(sub, path)
    if leaks:
        raise ValueError(f"the submission would carry {', '.join(leaks)}; nothing written")
    out = Path(work) / "submissions" / f"{sub['system']}-{sub['sha1']}.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(sub, indent=1, sort_keys=True, ensure_ascii=False) + "\n")
    return out


def parse(text: str) -> dict:
    """A submission from what was pasted: the JSON on its own, or an issue's body holding it
    (the form's ```json block, or the first { to the last }). Raises ValueError."""
    m = re.search(r"```(?:json)?\s*(\{.*\})\s*```", text, re.S)
    blob = m.group(1) if m else text[text.find("{"):text.rfind("}") + 1]
    try:
        sub = json.loads(blob)
    except ValueError as e:
        raise ValueError(f"no submission's JSON in it: {e}") from None
    if not isinstance(sub, dict):
        raise ValueError("a submission is a JSON object")
    return sub


def problems(sub: dict, pins: dict[str, dict]) -> list[str]:
    """What keeps a submission from being checked at all: its shape, a take with no recipe, a
    recipe that isn't its id's, made by another runner, by another system's core or by a
    core not built at its pin."""
    out = []
    if sub.get("format") != FORMAT:
        return [f"not a submission of format {FORMAT!r}"]
    system = systems.SYSTEMS.get(sub.get("system"))
    if system is None:
        return [f"no such system {sub.get('system')!r}"]
    if not isinstance(sub.get("sha1"), str) or not HEX40.fullmatch(sub["sha1"]):
        out.append("the sha1 isn't 40 lower-case hex digits")
    takes, recipes = sub.get("takes"), sub.get("recipes")
    if not isinstance(takes, list) or not takes or len(takes) > MOST_TAKES or not isinstance(recipes, dict):
        return out + [f"a submission has 1 to {MOST_TAKES} takes and their recipes"]
    seen = set()
    for n, t in enumerate(takes, 1):
        if not (isinstance(t, dict) and t.get("kind") in KINDS and isinstance(t.get("frame"), int)
                and t["frame"] >= 1 and isinstance(t.get("take"), str) and HEX16.fullmatch(t["take"])
                and isinstance(t.get("recipe"), str)):
            out.append(f"take {n}: a take is its kind (title or snap), frame, take id and recipe")
            continue
        if t["take"] in seen:
            out.append(f"take {n}: {t['take']} twice")
        seen.add(t["take"])
        if t["recipe"] not in recipes:
            out.append(f"take {n}: its recipe {t['recipe']} isn't in the submission")
    for rid, recipe in recipes.items():
        if not isinstance(recipe, dict) or not HEX12.fullmatch(rid) or run.recipe_id(recipe) != rid:
            out.append(f"recipe {rid}: isn't the recipe its id names")
            continue
        if recipe.get("runner") != run.RUNNER:
            out.append(f"recipe {rid}: made by runner {recipe.get('runner')}, this is runner {run.RUNNER}")
        if recipe.get("core") != system.core:
            out.append(f"recipe {rid}: core {recipe.get('core')!r}, {system.name} runs {system.core}")
            continue
        pin = pins.get(system.core)
        if not cores.at_pin(pin, recipe.get("core_commit"), recipe.get("core_patches")):
            out.append(f"recipe {rid}: its core wasn't built at the pin ({(pin or {}).get('commit', 'none')[:12]}); "
                       "scripts/build-cores builds it there")
        try:
            script(recipe)
        except ValueError as e:
            out.append(f"recipe {rid}: {e}")
    return out


def script(recipe: dict) -> dict:
    """A recipe as the script that runs it again (run.read_script's shape): its options, its
    presses, and for a DOS game the program it started, when a program or a script started it
    (a game's own dosbox.conf, DOSBOX.BAT or a floppy booted are chosen again by the same rules
    from the same files), and its joystick. Raises ValueError on one that can't be."""
    options, inputs = recipe.get("options"), recipe.get("inputs") or []
    if not isinstance(options, dict) or not all(isinstance(k, str) and isinstance(v, str) for k, v in options.items()):
        raise ValueError("its options map names to values, both strings")
    if not isinstance(inputs, list) or not all(
            isinstance(i, list) and len(i) == 3 and isinstance(i[0], int) and isinstance(i[1], str)
            and isinstance(i[2], int) and i[0] >= 1 and i[2] >= 1 for i in inputs):
        raise ValueError("its inputs are [frame, buttons, hold], frame and hold 1 or more")
    out = {"options": options, "inputs": inputs, "note": "a contributed recipe, made again"}
    start = recipe.get("start")
    if isinstance(start, dict) and start.get("how") in ("program", "script"):
        drive = start.get("drive", "C")
        out["start"] = (f"{drive}:\\" if drive != "C" else "") + start.get("path", "") + \
            (" " + start["args"] if start.get("args") else "")
    if recipe.get("joystick"):
        out["joystick"] = True
    return out


def ran_otherwise(theirs: dict, ours: dict) -> list[str]:
    """Where the run here went otherwise than the contributor's recipe says theirs did, apart
    from the presses (which it was handed): an option the core took otherwise, the wiring,
    the clock, the disks, what a DOS game started."""
    out = []
    for k in sorted(set(theirs.get("options") or {}) | set(ours.get("options") or {})):
        a, b = (theirs.get("options") or {}).get(k), (ours.get("options") or {}).get(k)
        if a != b:
            out.append(f"option {k}: {a!r} there, {b!r} here")
    for k in RAN:
        if theirs.get(k) != ours.get(k):
            out.append(f"{k}: {theirs.get(k)!r} there, {ours.get(k)!r} here")
    started = lambda r: {k: v for k, v in (r.get("start") or {}).items() if k not in ("how", "why")}
    if started(theirs) != started(ours):
        out.append(f"start: {started(theirs)!r} there, {started(ours)!r} here")
    return out


# -- contributed takes in the work folder -------------------------------------------------

def contributed_path(work: Path, system: str, sha1: str) -> Path:
    return Path(work) / "contributed" / system / f"{sha1}.json"


def contributed(work: Path, system: str, sha1: str) -> dict:
    """A dump's contributed takes: {"takes": [...], "recipes": {id: recipe}}, empty when none."""
    try:
        data = json.loads(contributed_path(work, system, sha1).read_text())
    except (OSError, ValueError):
        return {"takes": [], "recipes": {}}
    return {"takes": data.get("takes") or [], "recipes": data.get("recipes") or {}}


def every_contributed(work: Path, system: str | None = None):
    """(system, sha1) of every dump with contributed takes."""
    for p in sorted((Path(work) / "contributed").glob(f"{system or '*'}/*.json")):
        if HEX40.fullmatch(p.stem) and p.parent.name in systems.SYSTEMS:
            yield p.parent.name, p.stem


def merged(work: Path, report: dict | None, system: str, sha1: str) -> dict | None:
    """A dump's report with its contributed takes in `contributed`, each carrying its own
    recipe; a report of only those for a dump the owner hasn't captured. None for neither."""
    extra = contributed(work, system, sha1)
    if not extra["takes"]:
        return report
    out = dict(report) if report and report.get("ok") else {"ok": True, "system": system, "sha1": sha1,
                                                           "name": "", "takes": [], "rejects": []}
    out["contributed"] = [dict(t, recipe=extra["recipes"].get(t["recipe_id"]) or {}) for t in extra["takes"]]
    return out


def _add(work: Path, sub: dict, by: str, ref: str, day: str) -> None:
    path = contributed_path(work, sub["system"], sub["sha1"])
    data = contributed(work, sub["system"], sub["sha1"])
    have = {t["take"] for t in data["takes"]}
    for t in sub["takes"]:
        if t["take"] in have:
            continue
        data["takes"].append({"kind": t["kind"], "frame": t["frame"], "take": t["take"], "line": "contributed",
                              "recipe_id": t["recipe"], "by": by, "ref": ref, "day": day,
                              **({"score": t["score"]} if isinstance(t.get("score"), (int, float)) else {})})
        data["recipes"][t["recipe"]] = sub["recipes"][t["recipe"]]
    data["recipes"] = dict(sorted(data["recipes"].items()))
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n")
    tmp.replace(path)


# -- verifying ----------------------------------------------------------------------------

@dataclass
class Result:
    """What a check came to. `state` is `in` (the takes went in), `differs` (a take or the run
    differed), `refused` (the submission can't be checked: its shape, its runner or core, an
    unlisted dump), `waits` (no copy of the dump here) or `error` (no core here, a run that
    failed)."""
    state: str
    lines: list[str] = field(default_factory=list)   # what to tell the contributor, a line each
    added: list[str] = field(default_factory=list)   # the take ids that went in
    known: list[str] = field(default_factory=list)   # takes already here: the owner's capture's, or sent before


def copies(work: Path, system: str, sha1: str) -> list[Path]:
    """The owner's files of this dump that still read as it (the scan's hashes, read again)."""
    out = []
    for p in library.Hashes(work).sha1(sha1):
        try:
            d = library.read(Path(p), system)
        except (library.DumpError, OSError):
            continue
        if d.sha1 == sha1 and d.system is not None and d.system.id == system:
            out.append(Path(p))
    return out


def verify(work: Path, cores_dir: Path, sub: dict, by: str, ref: str = "", day: str | None = None,
           capture=None, pins: dict | None = None) -> Result:
    """Check a submission by making its takes again from the owner's own copy (module doc).
    `capture` stands in for run.capture in the tests."""
    work, day = Path(work), day or dt.datetime.now(dt.timezone.utc).date().isoformat()
    if not LOGIN.fullmatch(by or ""):
        return Result("refused", [f"{by!r} isn't a GitHub login"])
    pins = cores.pins() if pins is None else pins
    bad = problems(sub, pins)
    if bad:
        return Result("refused", bad)
    system = systems.SYSTEMS[sub["system"]]
    sid, sha1 = system.id, sub["sha1"]
    hashes = library.Hashes(work)
    entry = next((e for e in hashes.files.values() if e.sha1 == sha1 and e.system == sid), None)
    listed = lists.Lists(work).lookup(sid, sha1, entry and entry.headerless, (entry and entry.programs) or ())
    if listed is None:
        return Result("refused", [f"no public dump list names {sid} {sha1} (or no copy of it was scanned "
                                  "here to say which programs start it): only listed dumps are published"])
    found = copies(work, sid, sha1)
    if not found:
        return Result("waits", [f"there's no copy of {sid} {sha1} here yet: the submission waits until there is"])
    rom = found[0]
    core = cores_dir / f"{system.core}_libretro.so"
    pin = pins[system.core]
    rec = (cores.record(core) or {}) if core.is_file() else {}
    if not cores.at_pin(pin, rec.get("commit"), rec.get("patches")):
        return Result("error", [f"{core} isn't {system.core} built at its pin {pin['commit'][:12]}: "
                                "scripts/build-cores builds it"])
    capture = capture or run.capture
    lines, ran = [], {}
    with tempfile.TemporaryDirectory(prefix="picture-disc-verify-") as tmp:
        for rid, recipe in sub["recipes"].items():
            takes = [t for t in sub["takes"] if t["recipe"] == rid]
            if not takes:
                continue
            frames_ = sorted({t["frame"] for t in takes})
            path = Path(tmp) / f"{rid}.json"
            path.write_text(json.dumps(script(recipe)))
            out = Path(tmp) / rid
            # Seconds enough for the last frame at the slowest rate a core runs (50 a second).
            report = capture(core, rom, out, sid, frames_[-1] / 50 + 1, frames_, path)
            if not report.get("ok"):
                return Result("error", [f"recipe {rid} didn't run here: {report.get('error')} "
                                        f"({report.get('detail', '')})"])
            for d in ran_otherwise(recipe, report.get("recipe") or {}):
                lines.append(f"recipe {rid}: {d}")
            got = {f["frame"]: f for f in report.get("frames", [])}
            for t in takes:
                f = got.get(t["frame"])
                if f is None:
                    lines.append(f"{t['kind']} {t['take']} at frame {t['frame']}: no frame there here")
                elif f["take"] != t["take"]:
                    lines.append(f"{t['kind']} {t['take']} at frame {t['frame']}: made {f['take']} here"
                                 + (" (its recipe may drift: a run from power-on can give a near neighbour)"
                                    if recipe.get("may_drift") else ""))
                else:
                    ran[t["take"]] = dict(f, png=out / f["file"])
        if lines:
            return Result("differs", lines)
        own = library_report(work, sid, sha1)
        known = {t["take"] for t in (own or {}).get("takes", []) + (own or {}).get("rejects", [])}
        sent = {t["take"] for t in contributed(work, sid, sha1)["takes"]}
        dest = work / "frames" / sid / sha1
        dest.mkdir(parents=True, exist_ok=True)
        fresh = [t for t in sub["takes"] if t["take"] not in known | sent]
        for t in fresh:
            shutil.copyfile(ran[t["take"]]["png"], dest / f"{t['take']}.png")
        if fresh:
            _add(work, dict(sub, takes=fresh), by, ref, day)
    result = Result("in", added=[t["take"] for t in fresh],
                    known=sorted((known | sent) & {t["take"] for t in sub["takes"]}))
    result.lines = [f"Made {len(sub['takes'])} take{'s' * (len(sub['takes']) != 1)} of {sid} {sha1} again "
                    f"from a copy here, frame for frame, with {len(sub['recipes'])} recipe"
                    f"{'s' * (len(sub['recipes']) != 1)}: every take id matched."]
    if result.added:
        result.lines.append(f"{len(result.added)} went in, credited to {by}; each is looked at before a release.")
    if result.known:
        result.lines.append(f"{len(result.known)} were here already, from a capture here or sent before: "
                            f"{', '.join(result.known)}.")
    return result


def library_report(work: Path, system: str, sha1: str) -> dict | None:
    path = Path(work) / "takes" / system / sha1[:2] / f"{sha1}.json"
    try:
        r = json.loads(path.read_text())
    except (OSError, ValueError):
        return None
    return r if r.get("ok") else None
