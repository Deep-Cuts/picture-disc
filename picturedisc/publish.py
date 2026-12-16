"""Build a frames release from the work folder, check one, and upload it (design section 10).

`picture-disc publish` reads

- the reports and PNGs a capture left (`takes/`, `frames/`),
- the verdicts: the frames repository's `verdicts/<system>.tsv`, with the
  work folder's own `verdicts.tsv` over them (`verdicts.ranked` applies them),
- the takedown list: the frames repository's `takedowns.tsv`,
- the dump lists (`lists/`, and `hashes.jsonl` for a NES dump's headerless sha1 and a
  DOS game's programs),
- the pinned cores (`cores/cores.toml`), for the credits and to hold every
  take to a core built at its pin,

and writes a release folder whose assets are

    index.tsv.gz     one line per published take (index format 1, sorted)
    recipes.tsv.gz   each recipe the index names, by id, as canonical JSON
    <system>.tar     the system's PNGs as <system>/<sha1>/<take>.png
    takedowns.tsv    the takedown list this release honoured (a DOS program's line as the
                     dumps it took down: takedowns.release_text)
    CREDITS.md       the credit line, the cores and lists behind the frames, the licence
    SHA256SUMS       every other asset

Unpacking the tars into one folder and gunzipping the index beside them gives
the layout Liner Notes reads from `<data>/frames/` (`index.tsv` and
`<system>/<sha1>/<take>.png`). Tars and gzips are written with fixed times
and owners, so the same inputs make the same bytes.

A take goes out only when every rule lets it, and each one it doesn't is
written to `refused.tsv` beside the assets (never uploaded) with why:

    unlisted     no public dump list names its dump (design section 9)
    takedown     its dump or the take is on the takedown list (section 11)
    verdict      marked bad, or its kind marked none (section 8)
    unreviewed   nobody marked it ok or best: every take is looked at first
                 (Settled after the C64 proof of concept)
    unpinned     its core wasn't built at the pin (docs/setup.md)
    no line      its recipe can't say how to reach it: a take on the screen Start led to,
                 captured before reports kept each line's presses (run.take_recipe)
    no frame     its PNG isn't in the work folder
    credit       its PNG doesn't carry the credit line for its dump

`--own` builds a folder for your own Liner Notes instead: unlisted dumps and
unreviewed takes go in (list `unlisted`), the rest of the rules hold, and the
folder is marked so it can never be uploaded.

Uploading waits on the owner. `--upload` cuts the release on GitHub with gh
and then deletes every older release's assets, but it refuses while
`CLEARED` is False: whether frames of commercial games may be published is
the owner's question for a lawyer (Waybill f75caa64). Flipping it is a
commit of his own.
"""

from __future__ import annotations

import datetime as dt
import gzip
import hashlib
import io
import json
import os
import shutil
import struct
import subprocess
import tarfile
import zlib
from dataclasses import dataclass, field
from pathlib import Path

from . import cores, frames, library, lists, run, systems, takedowns, verdicts, verify

CLEARED = False  # the owner's legal question, Waybill f75caa64; no upload until he says so
REPO = "Deep-Cuts/picture-disc-frames"
LATEST = f"https://github.com/{REPO}/releases/latest/download/"
INDEX = ("system", "sha1", "list", "kind", "rank", "take", "width", "height", "bytes", "frame", "recipe",
         "by", "day")
INDEX_HEADER = "# Picture Disc index, format 1: " + ", ".join(INDEX)
RECIPES_HEADER = "# Picture Disc recipes, format 1: recipe, json"
REFUSED_HEADER = "# Picture Disc refused, format 1: system, sha1, kind, take, why (local, never uploaded)"
OWN = "NOT-FOR-UPLOAD"
SUMS = "SHA256SUMS"
LIST_SOURCES = {
    "no-intro": ("No-Intro", "https://no-intro.org"),
    "redump": ("Redump", "http://redump.org"),
    "tosec": ("TOSEC", "https://www.tosecdev.org"),
    "homebrew": ("libretro's homebrew list", "https://github.com/libretro/libretro-database"),
    "libretro-dos": ("libretro's DOS list (a game's main program, by its CRC32 and size)",
                     "https://github.com/libretro/libretro-database/blob/master/dat/DOS.dat"),
}
NO_RIGHTS = "We claim no rights in these frames; each game and its screens belong to their publisher."


class Refused(Exception):
    """An upload that may not happen, with why."""


@dataclass
class Release:
    folder: Path
    tag: str
    day: str
    own: bool
    rows: list[dict] = field(default_factory=list)       # index lines, as dicts
    refused: list[tuple] = field(default_factory=list)   # (system, sha1, kind, take, why)
    recipes: dict[str, dict] = field(default_factory=dict)
    assets: list[str] = field(default_factory=list)
    read_takedowns: bool = False


# -- reading the inputs ------------------------------------------------------------

def verdict_lines(work: Path, repo: Path | None) -> list[verdicts.Verdict]:
    """The frames repository's verdicts with the work folder's over them. Raises ValueError
    on a list that doesn't parse or doesn't hold together."""
    base = []
    if repo is not None:
        for p in sorted((repo / "verdicts").glob("*.tsv")):
            lines = verdicts.read(p)
            problems = verdicts.check(lines, p.stem if p.stem in systems.SYSTEMS else None)
            if problems:
                raise ValueError(f"{p}: {problems[0]}")
            base += lines
    mine = work / "verdicts.tsv"
    return verdicts.merge(base, verdicts.read(mine) if mine.is_file() else [])


def takedown_list(work: Path, repo: Path | None) -> tuple[Path | None, list[takedowns.Takedown]]:
    """The takedown list: the frames repository's, else the work folder's, else none."""
    for p in ([repo / "takedowns.tsv"] if repo is not None else []) + [work / "takedowns.tsv"]:
        if p.is_file():
            lines = takedowns.read(p)
            problems = takedowns.check(lines)
            if problems:
                raise ValueError(f"{p}: {problems[0]}")
            return p, lines
    return None, []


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


# -- building ------------------------------------------------------------------------

def build(work: Path, out: Path | None = None, repo: Path | None = None, only: list[str] | None = None,
          day: str | None = None, tag: str | None = None, own: bool = False) -> Release:
    """Write a release folder from the work folder. Returns what went in and what didn't.
    Raises ValueError when a verdict or takedown list can't be read."""
    work = Path(work)
    day = day or dt.datetime.now(dt.timezone.utc).date().isoformat()
    tag = tag or (f"own-{day}" if own else f"frames-{day[:4]}.{day[5:7]}")
    out = Path(out) if out else work / "releases" / tag
    rel = Release(out, tag, day, own)
    lines = verdict_lines(work, repo)
    td_path, td_lines = takedown_list(work, repo)
    rel.read_takedowns = td_path is not None
    gone = takedowns.Gone(td_lines)
    kept = lists.Lists(work)
    bare = headerless(work)
    progs = library.Hashes(work).programs()
    pins = cores.pins()
    marks = {(v.system, v.sha1, v.kind, v.take): v.verdict for v in lines}
    pngs: dict[str, dict[str, bytes]] = {}

    own_reports = {(r["system"], r["sha1"]): r for r in reports(work, set(only) if only else None)}
    for key in verify.every_contributed(work):
        if key not in own_reports and (not only or key[0] in only):
            own_reports[key] = None
    for (sid, sha1), r in sorted(own_reports.items()):
        r = verify.merged(work, r, sid, sha1)
        r.setdefault("_day", day)
        every = [(t["kind"], t["take"]) for t in r.get("takes", [])] + \
                [(t["kind"], t["take"]) for t in r.get("rejects", []) + r.get("contributed", [])
                 if marks.get((sid, sha1, t["kind"], t["take"])) in ("ok", "best")]

        def refuse(kind, take, why):
            rel.refused.append((sid, sha1, kind, take, why))

        lst = kept.lookup(sid, sha1, bare.get(sha1), progs.get(sha1, ()))
        if lst is None and not own:
            refuse("*", "*", "unlisted")
            continue
        if gone.dump(sid, sha1, bare.get(sha1), programs=progs.get(sha1, ())):
            refuse("*", "*", "takedown")
            continue
        recipe = r.get("recipe")
        if recipe is not None:   # the owner's capture (a dump may have only contributed takes)
            pin = pins.get(recipe.get("core"), {}).get("commit")
            if r.get("recipe_id") != run.recipe_id(recipe) or (not own and (pin is None or recipe.get("core_commit") != pin)):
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
                refuse(kind, take, "takedown")
                continue
            # The recipe that makes this take from power-on: a contributed take's own, else the
            # capture's with the presses of the line the take is on (run.take_recipe).
            made = t["recipe"] if t.get("by") else run.take_recipe(r, t)
            if not made:
                refuse(kind, take, "no line")
                continue
            pin = pins.get(made.get("core"), {}).get("commit")
            if not own and (pin is None or made.get("core_commit") != pin):   # a contributed take's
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
            pngs.setdefault(sid, {})[f"{sid}/{sha1}/{take}.png"] = data
            rid = run.recipe_id(made)
            rel.recipes[rid] = made
            rel.rows.append({"system": sid, "sha1": sha1, "list": lst or "unlisted", "kind": kind,
                             "rank": ranks[kind], "take": take, "width": w, "height": h, "bytes": len(data),
                             "frame": t["frame"], "recipe": rid, "by": t.get("by") or "owner",
                             "day": t.get("day") or r["_day"]})

    rel.rows.sort(key=lambda t: (t["system"], t["sha1"], verdicts.KINDS.index(t["kind"]), t["rank"]))
    write(rel, pngs, td_path and takedowns.release_text(td_path.read_text(), progs), pins)
    return rel


def _gzip(text: str) -> bytes:
    buf = io.BytesIO()
    with gzip.GzipFile(filename="", mode="wb", fileobj=buf, compresslevel=9, mtime=0) as f:
        f.write(text.encode())
    return buf.getvalue()


def _tar(files: dict[str, bytes], when: int) -> bytes:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        for name in sorted(files):
            info = tarfile.TarInfo(name)
            info.size, info.mtime, info.mode = len(files[name]), when, 0o644
            tar.addfile(info, io.BytesIO(files[name]))
    return buf.getvalue()


def credits(rel: Release, pins: dict[str, dict]) -> str:
    """CREDITS.md: the credit line, the cores and lists behind this release's frames, the licence."""
    used: dict[str, dict] = {}
    for rid, recipe in sorted(rel.recipes.items()):
        c = used.setdefault(recipe["core"], {"commits": set(), "takes": 0})
        c["commits"].add(recipe.get("core_commit") or "unknown")
    by_list: dict[str, set] = {}
    systems_of: dict[str, set] = {}
    for t in rel.rows:
        used[rel.recipes[t["recipe"]]["core"]]["takes"] += 1
        systems_of.setdefault(rel.recipes[t["recipe"]]["core"], set()).add(t["system"])
        by_list.setdefault(t["list"], set()).add((t["system"], t["sha1"]))
    out = [f"# Picture Disc frames, {rel.tag}", "",
           f"Built {rel.day} by Picture Disc (https://github.com/Deep-Cuts/picture-disc), runner "
           f"{run.RUNNER}: {len(rel.rows):,} takes of {len({(t['system'], t['sha1']) for t in rel.rows}):,} dumps.", ""]
    if rel.own:
        out += ["**For your own use only.** This folder was built with `--own`: it may hold unlisted dumps and",
                "takes nobody reviewed, and it is never uploaded.", ""]
    out += ["Every frame carries this line in its PNG (a `tEXt` chunk, keyword `Comment`):", "",
            "> Captured by Picture Disc from a verified dump, <system> sha1:<40 hex>. The game belongs to its",
            "> publisher.", "", NO_RIGHTS, "",
            "## Cores", "",
            "Each frame was made by a libretro core built from its source at the pinned commit on the",
            "machine that captured it. No core ships with the frames.", "",
            "| Core | Systems | Commit | Licence | Source | Takes |", "|---|---|---|---|---|---|"]
    for name, c in sorted(used.items()):
        pin = pins.get(name, {})
        commits = ", ".join(f"`{x[:12]}`" for x in sorted(c["commits"]))
        out.append(f"| {name} | {', '.join(sorted(systems_of.get(name, ())))} | {commits} | "
                   f"{pin.get('licence', 'unknown')} | {pin.get('repo', 'unknown')} | {c['takes']:,} |")
    out += ["", "## Dump lists", "",
            "A frame is published only for a dump a public list names, by its sha1 (a DOS game by the",
            "CRC32 and size of a program that starts it). The lists were read through libretro-database",
            "(https://github.com/libretro/libretro-database); only their hashes were kept, and no name",
            "from them is in this release.", "",
            "| List | Dumps | Source |", "|---|---|---|"]
    for lst in sorted(by_list):
        name, url = LIST_SOURCES.get(lst, (lst, "none: not in any public list"))
        out.append(f"| {name} | {len(by_list[lst]):,} | {url} |")
    out += ["", "## Licence", "",
            "The text files (`index.tsv.gz`, `recipes.tsv.gz`, `takedowns.tsv`, `CREDITS.md`, `SHA256SUMS`)",
            "are dedicated to the public domain under CC0 1.0",
            "(https://creativecommons.org/publicdomain/zero/1.0/). The frames get no licence from Picture",
            f"Disc. {NO_RIGHTS}", "",
            "To report a wrong frame or ask for a takedown, see https://github.com/" + REPO + ".", ""]
    return "\n".join(out)


def write(rel: Release, pngs: dict[str, dict[str, bytes]], td_text: str | None, pins: dict) -> None:
    """Write the release folder whole: into a fresh folder beside it, then moved in place."""
    tmp = rel.folder.with_name(rel.folder.name + ".tmp")
    shutil.rmtree(tmp, ignore_errors=True)
    tmp.mkdir(parents=True)
    when = int(dt.datetime.fromisoformat(rel.day).replace(tzinfo=dt.timezone.utc).timestamp())
    assets: dict[str, bytes] = {}
    assets["index.tsv.gz"] = _gzip("\n".join([INDEX_HEADER] + ["\t".join(str(t[k]) for k in INDEX)
                                                               for t in rel.rows]) + "\n")
    assets["recipes.tsv.gz"] = _gzip("\n".join([RECIPES_HEADER] + [
        f"{rid}\t{json.dumps(rel.recipes[rid], sort_keys=True, separators=(',', ':'), ensure_ascii=False)}"
        for rid in sorted(rel.recipes)]) + "\n")
    for sid in sorted(pngs):
        assets[f"{sid}.tar"] = _tar(pngs[sid], when)
    assets["takedowns.tsv"] = (td_text or takedowns.HEADER + "\n").encode()
    assets["CREDITS.md"] = credits(rel, pins).encode()
    for name, data in assets.items():
        (tmp / name).write_bytes(data)
    (tmp / SUMS).write_text("".join(f"{hashlib.sha256(assets[n]).hexdigest()}  {n}\n" for n in sorted(assets)))
    (tmp / "refused.tsv").write_text("\n".join([REFUSED_HEADER] + ["\t".join(x) for x in sorted(rel.refused)]) + "\n")
    if rel.own:
        (tmp / OWN).write_text("Built with --own: for your own Liner Notes, never uploaded.\n")
    rel.assets = sorted(assets) + [SUMS]
    if rel.folder.exists():
        shutil.rmtree(rel.folder)
    os.replace(tmp, rel.folder)


# -- checking a release folder ---------------------------------------------------------

def check(folder: Path) -> list[str]:
    """What is wrong with a release folder: sums that don't match, an index line that doesn't
    read, a PNG the index names that isn't in its tar (or one the index doesn't name), a size,
    byte count or credit that doesn't match its line, a recipe missing or not matching its id."""
    folder = Path(folder)
    out = []
    try:
        sums = dict(reversed(line.split("  ", 1)) for line in (folder / SUMS).read_text().splitlines() if line)
    except (OSError, ValueError):
        return [f"no readable {SUMS}"]
    for name, digest in sums.items():
        try:
            if hashlib.sha256((folder / name).read_bytes()).hexdigest() != digest:
                out.append(f"{name}: sha256 doesn't match {SUMS}")
        except OSError:
            out.append(f"{name}: in {SUMS} but not here")
    for name in ("index.tsv.gz", "recipes.tsv.gz", "takedowns.tsv", "CREDITS.md"):
        if name not in sums:
            out.append(f"{name}: not in {SUMS}")
    try:
        index = gzip.decompress((folder / "index.tsv.gz").read_bytes()).decode().splitlines()
        recipes = {line.split("\t", 1)[0]: json.loads(line.split("\t", 1)[1])
                   for line in gzip.decompress((folder / "recipes.tsv.gz").read_bytes()).decode().splitlines()
                   if line and not line.startswith("#")}
        takedowns.read(folder / "takedowns.tsv")
    except (OSError, ValueError, IndexError) as e:
        return out + [f"can't read the release: {e}"]
    if not index or index[0] != INDEX_HEADER:
        out.append("index.tsv.gz: not index format 1")
    for rid, recipe in recipes.items():
        if run.recipe_id(recipe) != rid:
            out.append(f"recipes.tsv.gz: {rid} isn't its recipe's id")
    tars: dict[str, dict[str, bytes]] = {}
    for p in sorted(folder.glob("*.tar")):
        with tarfile.open(p) as tar:
            tars[p.stem] = {m.name: tar.extractfile(m).read() for m in tar.getmembers() if m.isfile()}
    named, seen = set(), set()
    for n, line in enumerate(index[1:], 2):
        t = dict(zip(INDEX, line.split("\t")))
        if len(t) != len(INDEX) or len(line.split("\t")) != len(INDEX):
            out.append(f"index.tsv.gz:{n}: not {len(INDEX)} columns")
            continue
        key = (t["system"], t["sha1"], t["kind"], t["rank"])
        if key in seen:
            out.append(f"index.tsv.gz:{n}: rank {t['rank']} twice")
        seen.add(key)
        name = f"{t['system']}/{t['sha1']}/{t['take']}.png"
        named.add(name)
        data = tars.get(t["system"], {}).get(name)
        if data is None:
            out.append(f"index.tsv.gz:{n}: {name} isn't in {t['system']}.tar")
            continue
        try:
            w, h, comment = png_info(data)
        except ValueError as e:
            out.append(f"{name}: {e}")
            continue
        if (str(w), str(h), str(len(data))) != (t["width"], t["height"], t["bytes"]):
            out.append(f"{name}: size or bytes differ from the index")
        if comment != frames.credit(t["system"], t["sha1"]):
            out.append(f"{name}: no credit line for its dump")
        if t["recipe"] not in recipes:
            out.append(f"index.tsv.gz:{n}: recipe {t['recipe']} isn't in recipes.tsv.gz")
    for sid, files in tars.items():
        for name in sorted(set(files) - named):
            out.append(f"{sid}.tar: {name} isn't in the index")
    return out


# -- uploading -----------------------------------------------------------------------

def upload(folder: Path, gh=None, repo: str = REPO, cleared: bool | None = None, log=print) -> list[str]:
    """Cut the release on GitHub (`gh release create`), then delete every older release's
    assets so only the latest keeps pictures (design section 10). Returns the gh commands
    it ran. Raises Refused before anything is sent when it may not go out."""
    folder = Path(folder)
    if not (CLEARED if cleared is None else cleared):
        raise Refused("publishing frames waits on the owner's legal question (Waybill f75caa64); "
                      f"the release is built and checked in {folder}, and nothing was uploaded")
    if (folder / OWN).exists():
        raise Refused(f"{folder} was built with --own: it is never uploaded")
    problems = check(folder)
    if problems:
        raise Refused(f"{folder} doesn't check: {problems[0]}")
    gh = gh or _gh
    tag = folder.name
    assets = [str(folder / line.split("  ", 1)[1]) for line in (folder / SUMS).read_text().splitlines() if line]
    assets.append(str(folder / SUMS))
    ran = [["release", "create", tag, "--repo", repo, "--title", tag, "--notes-file",
            str(folder / "CREDITS.md"), *assets]]
    gh(ran[-1])
    log(f"publish: cut {tag} on {repo}")
    for other in json.loads(gh(["release", "list", "--repo", repo, "--limit", "1000", "--json", "tagName"])):
        if other["tagName"] == tag:
            continue
        view = json.loads(gh(["release", "view", other["tagName"], "--repo", repo, "--json", "assets"]))
        for a in view.get("assets", []):
            ran.append(["release", "delete-asset", other["tagName"], a["name"], "--repo", repo, "--yes"])
            gh(ran[-1])
        if view.get("assets"):
            log(f"publish: deleted {len(view['assets'])} assets of {other['tagName']}")
    return ran


def _gh(args: list[str]) -> str:
    return subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout
