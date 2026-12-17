"""Publish reviewed frames into masters (design section 10; Liner Notes' docs/design/masters.md section 6).

Masters is the private Deep-Cuts/masters, everything a Liner Notes pressing is made from.
`picture-disc publish --repo ~/Sites/masters` reads

- the reports and PNGs a capture left (`takes/`, `frames/`),
- the verdicts: masters' `verdicts/<system>.tsv`, with the work folder's own
  `verdicts.tsv` over them (`verdicts.ranked` applies them),
- the takedown log: masters' `withdrawn.tsv`, its `frame` lines (takedowns.py),
- the dump lists (`lists/`, and `hashes.jsonl` for a NES dump's headerless sha1 and a
  DOS game's programs),
- the pinned cores (`cores/cores.toml`), to hold every take to a core built at its pin,

and writes into masters, for each system it publishes:

    frames/<system>/<sha1>/<take>.png  each take that passes, its PNG as capture wrote it
    frames/<system>.tsv                the manifest: index format 1 with the PNG's sha256 added,
                                       sorted by sha1, kind (title first), rank and take
    verdicts/<system>.tsv              the verdicts, masters' and the work folder's together

and removes the PNGs of takes that no longer pass. The system ids there are Liner Notes'
(systems.liner_notes_id: `zxspectrum`, not `zx`), as masters' check (Liner Notes' `press
check-masters`) reads them; each PNG's credit line keeps Picture Disc's. The owner commits and
pushes; nothing here runs git.

A take goes in only when every rule lets it, and each one it doesn't is written to
`<work>/refused.tsv` (never into masters) with why:

    unlisted     no public dump list names its dump (design section 9)
    withdrawn    masters' takedown log covers its dump or the take (section 11)
    verdict      marked bad, or its kind marked none (section 8)
    unreviewed   nobody marked it ok or best: every take is looked at first
                 (Settled after the C64 proof of concept)
    unpinned     its core wasn't built at the pin (docs/setup.md)
    no line      its recipe can't say how to reach it: a take on the screen Start led to,
                 captured before reports kept each line's presses (run.take_recipe)
    no frame     its PNG isn't in the work folder
    credit       its PNG doesn't carry the credit line for its dump

Pictures reach the public only as fair use (the owner's ruling, Waybill f75caa64; masters.md
section 8), so before it writes anything `framing` checks that masters says so: its README has a
"Fair use" section naming the purposes, that no rights are claimed, that the pictures are not for
commercial use and how one is taken down. Publish refuses a masters without it.

`--own --out DIR` writes a folder for your own Liner Notes instead (`index.tsv` and
`<system>/<sha1>/<take>.png`, as Liner Notes' frames.py reads it): unlisted dumps and unreviewed
takes go in (list `unlisted`), the other rules hold, it writes nothing into masters, and a
NOT-FOR-UPLOAD file marks it so a pressing build refuses it.
"""

from __future__ import annotations

import datetime as dt
import hashlib
import json
import os
import re
import shutil
import struct
import zlib
from dataclasses import dataclass, field, replace
from pathlib import Path

from . import cores, frames, library, lists, run, systems, takedowns, verdicts, verify

INDEX = ("system", "sha1", "list", "kind", "rank", "take", "width", "height", "bytes", "frame", "recipe",
         "by", "day")
INDEX_HEADER = "# Picture Disc index, format 1: " + ", ".join(INDEX)
MANIFEST = INDEX + ("sha256",)
MANIFEST_HEADER = "# Picture Disc index, format 1: " + ", ".join(MANIFEST)
REFUSED_HEADER = "# Picture Disc refused, format 1: system, sha1, kind, take, why (local, never published)"
OWN = "NOT-FOR-UPLOAD"
WITHDRAWN = "withdrawn.tsv"
# What masters' README must say under its "Fair use" heading before a frame is copied in
# (masters.md section 8), each as words found in it, case and line breaks aside.
FAIR_USE = {
    "the purposes": ("criticism", "review", "news reporting", "teaching"),
    "that no rights are claimed": ("no rights",),
    "that they are not for commercial use": ("commercial use",),
    "how one is taken down": ("takedown",),
}


class Refused(Exception):
    """A publish that may not happen, with why."""


@dataclass
class Published:
    root: Path                       # masters, or the --own folder
    own: bool
    rows: list[dict] = field(default_factory=list)       # manifest lines, as dicts
    refused: list[tuple] = field(default_factory=list)   # (system, sha1, kind, take, why)
    recipes: dict[str, dict] = field(default_factory=dict)
    added: list[str] = field(default_factory=list)       # PNGs written, relative to root
    removed: list[str] = field(default_factory=list)     # PNGs taken out, relative to root
    verdicts: int = 0                                     # verdict lines written
    read_withdrawn: bool = False


# -- reading the inputs ------------------------------------------------------------

def framing(repo: Path) -> list[str]:
    """What masters' README doesn't yet say of the fair-use framing (masters.md section 8):
    nothing when it is in place."""
    try:
        text = (Path(repo) / "README.md").read_text(encoding="utf-8")
    except OSError:
        return ["masters has no README.md"]
    m = re.search(r"^## Fair use\s*$(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not m:
        return ['its README has no "## Fair use" section']
    said = " ".join(m.group(1).lower().split())
    return [f"its Fair use section doesn't say {what}" for what, words in FAIR_USE.items()
            if not all(w in said for w in words)]


def verdict_lines(work: Path, repo: Path | None) -> list[verdicts.Verdict]:
    """Masters' verdicts, by Picture Disc's ids, with the work folder's over them. Raises
    ValueError on a list that doesn't parse or doesn't hold together."""
    base = []
    if repo is not None:
        for p in sorted((repo / "verdicts").glob("*.tsv")):
            lines = [replace(v, system=systems.from_liner_notes(v.system) or v.system) for v in verdicts.read(p)]
            problems = verdicts.check(lines, systems.from_liner_notes(p.stem))
            if problems:
                raise ValueError(f"{p}: {problems[0]}")
            base += lines
    mine = work / "verdicts.tsv"
    return verdicts.merge(base, verdicts.read(mine) if mine.is_file() else [])


def takedown_log(repo: Path | None) -> list[takedowns.Takedown] | None:
    """Masters' takedown log, or None with no masters. Raises ValueError on one that doesn't read."""
    if repo is None:
        return None
    p = repo / WITHDRAWN
    lines = takedowns.read(p)
    problems = takedowns.check(lines)
    if problems:
        raise ValueError(f"{p}: {problems[0]}")
    return lines


def headerless(work: Path) -> dict[str, str]:
    """sha1 -> the sha1 without its header, for the dumps a scan read (NES)."""
    return {e.sha1: e.headerless for e in library.Hashes(work).files.values() if e.sha1 and e.headerless}


def reports(work: Path, only: set[str] | None = None):
    """Every captured dump's report, by system and sha1."""
    for p in sorted((work / "takes").glob("*/*/*.json")):
        if only and p.parts[-3] not in only:
            continue
        try:
            r = json.loads(p.read_text())
        except (OSError, ValueError):
            continue
        if r.get("ok") and r.get("system") in systems.SYSTEMS and len(r.get("sha1") or "") == 40:
            r["_day"] = dt.datetime.fromtimestamp(p.stat().st_mtime, dt.timezone.utc).date().isoformat()
            yield r


def png_info(data: bytes) -> tuple[int, int, str | None]:
    """A PNG's width, height and tEXt Comment. Raises ValueError on a file that isn't one."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    at, size, comment = 8, None, None
    while at + 8 <= len(data):
        n, kind = struct.unpack(">I4s", data[at:at + 8])
        body = data[at + 8:at + 8 + n]
        if len(body) != n or struct.unpack(">I", data[at + 8 + n:at + 12 + n] or b"\0\0\0\0")[0] \
                != zlib.crc32(kind + body):
            raise ValueError("a PNG chunk is cut short or damaged")
        if kind == b"IHDR":
            size = struct.unpack(">II", body[:8])
        elif kind == b"tEXt" and body.startswith(b"Comment\0"):
            comment = body[8:].decode("latin-1")
        elif kind == b"IEND":
            break
        at += 12 + n
    if size is None:
        raise ValueError("a PNG with no IHDR")
    return size[0], size[1], comment


# -- choosing ------------------------------------------------------------------------

def build(work: Path, repo: Path | None = None, only: list[str] | None = None, own: bool = False,
          out: Path | None = None, day: str | None = None) -> Published:
    """Publish the takes that pass into masters at `repo` or, with `own`, into the folder `out`.
    Returns what went in and what didn't. Raises ValueError when masters, a verdict list or the
    takedown log can't be read, and Refused when masters lacks the fair-use framing."""
    work = Path(work)
    day = day or dt.datetime.now(dt.timezone.utc).date().isoformat()
    if repo is not None:
        repo = Path(repo)
        if not (repo / WITHDRAWN).is_file():
            raise ValueError(f"{repo} isn't a masters checkout: it has no {WITHDRAWN}")
    if own:
        if out is None:
            raise ValueError("--own writes a folder of its own: name it with --out")
    elif repo is None:
        raise ValueError("publish writes into masters: name a checkout with --repo")
    else:
        missing = framing(repo)
        if missing:
            raise Refused(f"masters doesn't say what the pictures are for yet ({'; '.join(missing)}): "
                          "its README's Fair use section (Liner Notes' docs/design/masters.md section 8) "
                          "comes before any frame goes in")
    pub = Published(Path(out) if own else repo, own)
    lines = verdict_lines(work, repo)
    log = takedown_log(repo)
    pub.read_withdrawn = log is not None
    gone = takedowns.Gone(log or [])
    kept = lists.Lists(work)
    bare = headerless(work)
    progs = library.Hashes(work).programs()
    pins = cores.pins()
    marks = {(v.system, v.sha1, v.kind, v.take): v.verdict for v in lines}
    pngs: dict[str, bytes] = {}

    own_reports = {(r["system"], r["sha1"]): r for r in reports(work, set(only) if only else None)}
    for key in verify.every_contributed(work):
        if key not in own_reports and (not only or key[0] in only):
            own_reports[key] = None
    for (sid, sha1), r in sorted(own_reports.items()):
        r = verify.merged(work, r, sid, sha1)
        r.setdefault("_day", day)
        lid = systems.liner_notes_id(sid)
        every = [(t["kind"], t["take"]) for t in r.get("takes", [])] + \
                [(t["kind"], t["take"]) for t in r.get("rejects", []) + r.get("contributed", [])
                 if marks.get((sid, sha1, t["kind"], t["take"])) in ("ok", "best")]

        def refuse(kind, take, why):
            pub.refused.append((sid, sha1, kind, take, why))

        lst = kept.lookup(sid, sha1, bare.get(sha1), progs.get(sha1, ()))
        if lst is None and not own:
            refuse("*", "*", "unlisted")
            continue
        if gone.dump(sid, sha1, bare.get(sha1), programs=progs.get(sha1, ())):
            refuse("*", "*", "withdrawn")
            continue
        recipe = r.get("recipe")
        if recipe is not None:   # the owner's capture (a dump may have only contributed takes)
            pinned = cores.at_pin(pins.get(recipe.get("core")), recipe.get("core_commit"), recipe.get("core_patches"))
            if r.get("recipe_id") != run.recipe_id(recipe) or (not own and not pinned):
                refuse("*", "*", "unpinned")
                continue
        ranked = verdicts.ranked(r, lines)
        left = {(t["kind"], t["take"]) for t in ranked}
        for kind, take in every:
            if (kind, take) not in left:
                refuse(kind, take, "verdict")
        ranks: dict[str, int] = {}
        for t in ranked:
            kind, take = t["kind"], t["take"]
            if not own and marks.get((sid, sha1, kind, take)) not in ("ok", "best"):
                refuse(kind, take, "unreviewed")
                continue
            if gone.take(sid, sha1, take):
                refuse(kind, take, "withdrawn")
                continue
            # The recipe that makes this take from power-on: a contributed take's own, else the
            # capture's with the presses of the line the take is on (run.take_recipe).
            made = t["recipe"] if t.get("by") else run.take_recipe(r, t)
            if not made:
                refuse(kind, take, "no line")
                continue
            pinned = cores.at_pin(pins.get(made.get("core")), made.get("core_commit"), made.get("core_patches"))
            if not own and not pinned:   # a contributed take's
                refuse(kind, take, "unpinned")
                continue
            try:
                data = (work / "frames" / sid / sha1 / f"{take}.png").read_bytes()
                w, h, comment = png_info(data)
            except (OSError, ValueError):
                refuse(kind, take, "no frame")
                continue
            if comment != frames.credit(sid, sha1):
                refuse(kind, take, "credit")
                continue
            ranks[kind] = ranks.get(kind, 0) + 1
            pngs[f"{lid}/{sha1}/{take}.png"] = data
            rid = run.recipe_id(made)
            pub.recipes[rid] = made
            pub.rows.append({"system": lid, "sha1": sha1, "list": lst or "unlisted", "kind": kind,
                             "rank": ranks[kind], "take": take, "width": w, "height": h, "bytes": len(data),
                             "frame": t["frame"], "recipe": rid, "by": t.get("by") or "owner",
                             "day": t.get("day") or r["_day"], "sha256": hashlib.sha256(data).hexdigest()})

    pub.rows.sort(key=lambda t: (t["system"], t["sha1"], verdicts.KINDS.index(t["kind"]), t["rank"], t["take"]))
    (work / "refused.tsv").parent.mkdir(parents=True, exist_ok=True)
    (work / "refused.tsv").write_text("\n".join([REFUSED_HEADER] + ["\t".join(x) for x in sorted(pub.refused)]) + "\n")
    if own:
        write_own(pub, pngs)
    else:
        write_masters(pub, pngs, lines, only or sorted(systems.SYSTEMS))
    return pub


# -- writing -------------------------------------------------------------------------

def _write(path: Path, data: bytes) -> None:
    """Write a file whole or not at all."""
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_bytes(data)
    os.replace(tmp, path)


def _lines(header: str, columns: tuple[str, ...], rows: list[dict]) -> bytes:
    return ("\n".join([header] + ["\t".join(str(t[k]) for k in columns) for t in rows]) + "\n").encode()


def write_masters(pub: Published, pngs: dict[str, bytes], lines: list[verdicts.Verdict], only: list[str]) -> None:
    """Bring masters' frames and verdicts of each system in `only` to what was chosen: PNGs
    copied in (only those that differ), the ones no take names removed, the manifest and the
    verdict list written whole. A system with no take loses its manifest and folder."""
    root = pub.root
    for sid in sorted(only):
        lid = systems.liner_notes_id(sid)
        folder = root / "frames" / lid
        rows = [t for t in pub.rows if t["system"] == lid]
        want = {f"{lid}/{t['sha1']}/{t['take']}.png" for t in rows}
        if folder.is_dir():
            for p in sorted(folder.rglob("*")):
                rel = p.relative_to(root / "frames").as_posix()
                if p.is_file() and rel not in want and not any(x.startswith(".") for x in p.relative_to(folder).parts):
                    p.unlink()
                    pub.removed.append(f"frames/{rel}")
            for d in sorted((d for d in folder.rglob("*") if d.is_dir()), key=lambda d: -len(d.parts)):
                if not any(d.iterdir()):
                    d.rmdir()
        for name in sorted(want):
            p = root / "frames" / name
            if not p.is_file() or p.read_bytes() != pngs[name]:
                _write(p, pngs[name])
                pub.added.append(f"frames/{name}")
        manifest = root / "frames" / f"{lid}.tsv"
        if rows:
            _write(manifest, _lines(MANIFEST_HEADER, MANIFEST, rows))
        elif manifest.exists():
            manifest.unlink()
        if folder.is_dir() and not any(folder.iterdir()):
            folder.rmdir()
        mine = sorted((replace(v, system=lid) for v in lines if v.system == sid), key=lambda v: v.key)
        path = root / "verdicts" / f"{lid}.tsv"
        if mine:
            _write(path, ("\n".join([verdicts.HEADER] + [v.line() for v in mine]) + "\n").encode())
        elif path.exists():
            path.unlink()
        pub.verdicts += len(mine)


def write_own(pub: Published, pngs: dict[str, bytes]) -> None:
    """Write the --own folder whole: into a fresh folder beside it, then moved in place."""
    folder = pub.root
    tmp = folder.with_name(folder.name + ".tmp")
    shutil.rmtree(tmp, ignore_errors=True)
    tmp.mkdir(parents=True)
    (tmp / "index.tsv").write_bytes(_lines(INDEX_HEADER, INDEX, pub.rows))
    for name, data in sorted(pngs.items()):
        (tmp / name).parent.mkdir(parents=True, exist_ok=True)
        (tmp / name).write_bytes(data)
    (tmp / OWN).write_text("Built with --own: for your own Liner Notes, never for a pressing.\n")
    pub.added = sorted(pngs)
    if folder.exists():
        shutil.rmtree(folder)
    os.replace(tmp, folder)
