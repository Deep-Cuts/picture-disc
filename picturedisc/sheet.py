"""The contact sheet: a static HTML page of takes to review, and its verdicts (design section 8).

`build` writes one HTML file into the work folder: for each dump, its kept takes
in rank order and the takes the rules turned down (dimmed, with their reasons),
each kind apart. The owner marks a take good, picks the one to keep, or marks it
bad with a reason, by key or by click; the page keeps the marks in the
browser's storage until **Save verdicts** downloads them as a verdict list
(verdicts.py's format, with a `# sheet:` line naming the dumps shown). No
server: `picture-disc verdicts import` reads the download into the work folder's
verdicts.tsv, where `make check` and publishing read them.

The page opens in a quick view, one game at a time (G marks its kept takes
good, B bad, and it moves on), and draws the whole sheet only as it scrolls,
so a whole system's sheet opens at once (docs/review.md).

The frames stay where capture wrote them; the page names them by relative path,
so it opens from the work folder and stays small for a whole library. The
verdicts already in verdicts.tsv are written into the page, so a sheet opens
with what was marked before.
"""

from __future__ import annotations

import json
import os
import random
import secrets
import time
from pathlib import Path

from . import verdicts, verify

TEMPLATE = Path(__file__).with_name("sheet.html")


def reports(work: Path, system: str | None = None) -> list[dict]:
    """Every captured dump's report with takes (or rejects) in the work folder, with the takes
    contributors sent for it (verify.merged), and a dump with only those, by name."""
    out = {}
    for path in sorted((work / "takes").glob(f"{system or '*'}/*/*.json")):
        try:
            r = json.loads(path.read_text())
        except (OSError, ValueError):
            continue
        if r.get("ok") and (r.get("takes") or r.get("rejects")):
            out[(r["system"], r["sha1"])] = r
    hashes = None
    for key in verify.every_contributed(work, system):
        if key not in out and hashes is None:
            from .library import Hashes
            hashes = Hashes(work)
        r = out[key] = verify.merged(work, out.get(key), *key)
        if not r.get("name") and hashes is not None:   # only sent takes: named for the copy here
            r["name"] = next((Path(p).name for p in hashes.sha1(key[1])), "")
    return sorted(out.values(), key=lambda r: ((r.get("name") or "").lower(), r["system"], r["sha1"]))


def _take(t: dict, src: str) -> dict:
    out = {"kind": t["kind"], "take": t["take"], "frame": t["frame"], "line": t["line"], "src": src}
    if "rank" in t:
        out["rank"] = t["rank"]
    elif t.get("by"):
        out["by"] = t["by"]
    else:
        out["reasons"] = t.get("reasons") or [t["reason"]]
    for k in ("how", "source", "score"):
        if t.get(k) is not None:
            out[k] = t[k]
    return out


def data(work: Path, out: Path, picked: list[dict], marks: list[verdicts.Verdict], sample: bool) -> dict:
    """What the page shows: the dumps, their takes with each frame's path from the page,
    and the marks so far on them."""
    shown = {(r["system"], r["sha1"]) for r in picked}
    dumps = []
    for r in picked:
        frames = work.resolve() / "frames" / r["system"] / r["sha1"]
        rel = Path(os.path.relpath(frames, out.parent)).as_posix()
        rejects = sorted(r.get("rejects", []), key=lambda t: (t["kind"] != "title", -(t.get("score") or 0)))
        takes = [_take(t, f"{rel}/{t['take']}.png") for t in r.get("takes", []) + rejects + r.get("contributed", [])]
        av = r.get("av") or {}
        dumps.append({"system": r["system"], "sha1": r["sha1"], "name": r.get("name") or "",
                      "w": av.get("width", 256), "h": av.get("height", 240), "fps": av.get("fps", 60),
                      "takes": takes})
    return {"id": f"{int(time.time())}-{secrets.token_hex(4)}", "header": verdicts.HEADER, "sample": sample,
            "systems": sorted({d["system"] for d in dumps}), "dumps": dumps,
            "marks": {":".join(v.key): {"verdict": v.verdict, "reason": v.reason, "ref": v.ref, "day": v.day}
                      for v in marks if (v.system, v.sha1) in shown}}


def build(work: Path, system: str | None = None, sample: int | None = None, out: Path | None = None,
          seed: int | None = None) -> tuple[Path, int]:
    """Write the contact sheet; returns its path and how many dumps it shows. `sample`
    picks that many dumps at random (the 200-take check before a first release)."""
    picked = reports(work, system)
    if sample is not None and sample < len(picked):
        keep = {id(r) for r in random.Random(seed).sample(picked, sample)}
        picked = [r for r in picked if id(r) in keep]
    out = Path(out) if out else work / f"sheet-{system or 'all'}{'-sample' if sample else ''}.html"
    path = work / "verdicts.tsv"
    marks = verdicts.read(path) if path.is_file() else []
    page = data(work, out.resolve(), picked, marks, sample is not None)
    blob = json.dumps(page, separators=(",", ":")).replace("</", "<\\/")
    title = f"Picture Disc contact sheet: {system or 'every system'}"
    html = TEMPLATE.read_text().replace("__TITLE__", title).replace("__DATA__", blob)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(html)
    return out, len(picked)
