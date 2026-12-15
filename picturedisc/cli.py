"""`picture-disc <command>`: the suite's command line."""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path

from . import library, lists, run, systems
from .walk import WALKS


def work_folder(arg: str | None = None) -> Path:
    """--work, else PICTURE_DISC_WORK, else ~/.local/share/picture-disc."""
    if arg:
        return Path(arg).expanduser()
    env = os.environ.get("PICTURE_DISC_WORK")
    return Path(env).expanduser() if env else Path.home() / ".local/share/picture-disc"


def cores_folder(arg: str | None, work: Path) -> Path:
    """--cores, else PICTURE_DISC_CORES, else <work>/cores."""
    if arg:
        return Path(arg).expanduser()
    env = os.environ.get("PICTURE_DISC_CORES")
    return Path(env).expanduser() if env else work / "cores"


def core_path(cores: Path, system: systems.System) -> Path:
    return cores / f"{system.core}_libretro.so"


def capture_one(path: Path, work: Path, cores: Path, system: str | None,
                seconds: float, at: list[int], script: str | None = None, walk: bool = False) -> dict:
    """Capture one file into the work folder: its frames under frames/<system>/<sha1>/,
    its report under takes/<system>/<sha1[:2]>/<sha1>.json. Returns the report."""
    try:
        dump = library.read(path, system)
    except library.DumpError as e:
        return {"ok": False, "error": "unreadable", "detail": str(e)}
    if dump.system is None:
        return {"ok": False, "error": "unreadable", "detail": "no system for this file; use --system"}
    sid, sha1 = dump.system.id, dump.sha1
    core = core_path(cores, dump.system)
    try:
        run.read_script(script)  # a bad script fails here, before a core is started
        bad_script = None
    except (OSError, ValueError) as e:
        bad_script = str(e)
    if bad_script is not None:
        report = {"ok": False, "error": "script", "detail": bad_script}
    elif walk and (script or sid not in WALKS):
        report = {"ok": False, "error": "walk", "detail": "no walk for this system" if not script
                  else "a walk and a script don't go together"}
    elif not core.is_file():
        report = {"ok": False, "error": "no core", "detail": f"{core} isn't there"}
    else:
        screens = work / "screens" / f"{sid}.tsv"
        report = run.capture(core, path, work / "frames" / sid / sha1, sid, seconds, at, script, walk,
                             screens=screens if screens.is_file() else None)
    report.setdefault("system", sid)
    report.setdefault("sha1", sha1)
    dest = work / "takes" / sid / sha1[:2] / f"{sha1}.json"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(json.dumps(report, indent=1) + "\n")
    return report


def cmd_capture(args) -> int:
    work = work_folder(args.work)
    cores = cores_folder(args.cores, work)
    failed = 0
    for name in args.files:
        r = capture_one(Path(name), work, cores, args.system, args.seconds, args.at, args.script, args.walk)
        head = f"{r.get('system', '?')} {r.get('sha1', '?' * 40)[:12]} {Path(name).name}"
        if r.get("ok") and "picks" in r:
            said = []
            for kind, word in (("title", "title"), ("snap", "gameplay")):
                kept = [t for t in r["takes"] if t["kind"] == kind]
                said.append(f"{word} " + " ".join(f"{t['frame']} ({t['take']})" for t in kept) if kept
                            else f"no {word}")
            why = {}
            for t in r["rejects"]:
                why[t["reason"]] = why.get(t["reason"], 0) + 1
            if why:
                said.append("turned down " + ", ".join(f"{n} {reason}" for reason, n in why.items()))
            print(f"{head}: {'; '.join(said)}; {r['cpu']['total']:.2f} s CPU, recipe {r['recipe_id']}")
        elif r.get("ok"):
            n = len(r.get("frames", []))
            print(f"{head}: {n} frame{'s' * (n != 1)}, {r['cpu']['total']:.2f} s CPU, recipe {r['recipe_id']}")
        else:
            failed += 1
            print(f"{head}: {r['error']} ({r.get('detail', '')})", file=sys.stderr)
    return 1 if failed else 0


def cmd_lists(args) -> int:
    work = work_folder(args.work)
    try:
        done = lists.update(work, args.system or None)
    except (OSError, ValueError) as e:
        print(f"lists: can't read libretro-database: {e}", file=sys.stderr)
        return 1
    print(f"lists: {len(done['fetched'])} fetched, {len(done['same'])} unchanged"
          + (f", {len(done['gone'])} gone: {', '.join(done['gone'])}" if done["gone"] else ""))
    return 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="picture-disc", description=__doc__.split(":")[1].strip())
    sub = ap.add_subparsers(dest="command", required=True)
    c = sub.add_parser("capture", help="capture one or more files into the work folder")
    c.add_argument("files", nargs="+", metavar="FILE")
    c.add_argument("--system", choices=sorted(systems.SYSTEMS), help="when the extension doesn't say")
    c.add_argument("--cores", help="folder of <core>_libretro.so files (or PICTURE_DISC_CORES)")
    c.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
    c.add_argument("--seconds", type=float, default=run.BOOT_SECONDS, help="boot length")
    c.add_argument("--at", type=int, action="append", default=[], metavar="FRAME",
                   help="frame to keep (repeatable); default: pick the title and a gameplay frame")
    c.add_argument("--script", metavar="FILE",
                   help="hand-written policy: core options to pin and buttons to hold (JSON)")
    c.add_argument("--walk", action="store_true",
                   help="press through intros and menus by what the screen does (C64)")
    c.set_defaults(fn=cmd_capture)

    lp = sub.add_parser("lists", help="the dump lists (libretro-database's DATs)")
    lsub = lp.add_subparsers(dest="action", required=True)
    u = lsub.add_parser("update", help="fetch the DATs whose blob sha moved; keep their sha1s only")
    u.add_argument("--system", action="append", choices=sorted(systems.SYSTEMS), help="only these (repeatable)")
    u.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
    u.set_defaults(fn=cmd_lists)
    args = ap.parse_args(argv)
    return args.fn(args)
