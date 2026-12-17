"""`picture-disc <command>`: the suite's command line."""

from __future__ import annotations

import argparse
import dataclasses
import datetime as dt
import os
import sys
from pathlib import Path

from . import batch, library, lists, publish, run, sheet, systems, takedowns, verdicts, verify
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


def core_path(cores: Path, system: systems.System, core: str | None = None) -> Path:
    """The system's core in the cores folder, or `core` when the system runs it as an
    alternate (System.alternates; any other system keeps its own)."""
    return cores / f"{systems.core_for(system, core)}_libretro.so"


def alternate(name: str | None, system: str | None) -> str | None:
    """--core checked: a core some system (the one named, when one is) runs as an alternate.
    Returns the name; ValueError otherwise."""
    if name is None:
        return None
    among = [s for s in systems.SYSTEMS.values() if system is None or s.id == system]
    if not any(name == s.core or name in s.alternates for s in among):
        offered = sorted({c for s in among for c in s.alternates})
        raise ValueError(f"no {'system' if system is None else systems.SYSTEMS[system].name} runs {name}"
                         f"{'; alternates: ' + ', '.join(offered) if offered else ''}")
    return name


def capture_one(path: Path, work: Path, cores: Path, system: str | None,
                seconds: float | None, at: list[int], script: str | None = None, walk: bool = False,
                core: str | None = None) -> dict:
    """Capture one file into the work folder: its frames under frames/<system>/<sha1>/,
    its report under takes/<system>/<sha1[:2]>/<sha1>.json. Returns the report.
    With no `seconds`, the system's own length (systems.System.seconds). A walk that
    never got going may be walked again (batch.walk_again), and a DOS game that asked for a
    joystick walked again with one (batch.joystick_again). `core` names an alternate core
    (cli.alternate), run when the dump's system runs it."""
    try:
        dump = library.read(path, system)
    except library.DumpError as e:
        return {"ok": False, "error": "unreadable", "detail": str(e)}
    if dump.system is None:
        return {"ok": False, "error": "unreadable", "detail": "no system for this file; use --system"}
    sid, sha1 = dump.system.id, dump.sha1
    core = core_path(cores, dump.system, core)
    try:
        pinned = run.read_script(script)  # a bad script fails here, before a core is started
        bad_script = None
    except (OSError, ValueError) as e:
        pinned, bad_script = None, str(e)
    if bad_script is not None:
        report = {"ok": False, "error": "script", "detail": bad_script}
    elif walk and (sid not in WALKS or pinned and pinned["inputs"]):
        report = {"ok": False, "error": "walk", "detail": "no walk for this system" if sid not in WALKS
                  else "a walk's script only pins options; the walk makes the presses"}
    elif not core.is_file():
        report = {"ok": False, "error": "no core", "detail": f"{core} isn't there"}
    else:
        screens = work / "screens" / f"{sid}.tsv"
        screens = screens if screens.is_file() else None
        named = lists.program_list(work, sid)
        out, secs = work / "frames" / sid / sha1, dump.system.seconds if seconds is None else seconds
        report = run.capture(core, path, out, sid, secs, at, script, walk, screens=screens, programs=named)
        if walk and not script:
            report = batch.walk_again(work, report, path, out, secs, lambda where, longer, pin: run.capture(
                core, path, where, sid, longer, at, pin, True, screens=screens, programs=named))
            report.setdefault("system", sid)
            report = batch.joystick_again(work, report, out, secs, lambda where, longer, pin: run.capture(
                core, path, where, sid, longer, at, pin, True, screens=screens, programs=named))
    report.setdefault("system", sid)
    report.setdefault("sha1", sha1)
    batch.save_report(work, report)
    return report


def said(r: dict) -> str:
    """What a capture's report comes to, in a line."""
    if r.get("ok") and "picks" in r:
        out = []
        for kind, word in (("title", "title"), ("snap", "gameplay")):
            kept = [t for t in r["takes"] if t["kind"] == kind]
            out.append(f"{word} " + " ".join(f"{t['frame']} ({t['take']})" for t in kept) if kept
                       else f"no {word}")
        why = {}
        for t in r["rejects"]:
            why[t["reason"]] = why.get(t["reason"], 0) + 1
        if why:
            out.append("turned down " + ", ".join(f"{n} {reason}" for reason, n in why.items()))
        return f"{'; '.join(out)}; {r['cpu']['total']:.2f} s CPU, recipe {r['recipe_id']}"
    if r.get("ok"):
        n = len(r.get("frames", []))
        return f"{n} frame{'s' * (n != 1)}, {r['cpu']['total']:.2f} s CPU, recipe {r['recipe_id']}"
    return f"{r['error']} ({r.get('detail', '')})"


def cmd_capture(args) -> int:
    work = work_folder(args.work)
    cores = cores_folder(args.cores, work)
    try:
        core = alternate(args.core, args.system)
    except ValueError as e:
        print(f"capture: {e}", file=sys.stderr)
        return 1
    failed = 0
    for name in args.files:
        r = capture_one(Path(name), work, cores, args.system, args.seconds, args.at, args.script, args.walk, core)
        head = f"{r.get('system', '?')} {r.get('sha1', '?' * 40)[:12]} {Path(name).name}"
        if not r.get("ok"):
            failed += 1
        print(f"{head}: {said(r)}", file=sys.stdout if r.get("ok") else sys.stderr)
        if args.share and r.get("ok"):
            try:
                out = verify.write_share(work, r, Path(name))
            except ValueError as e:
                failed += 1
                print(f"{head}: nothing to share: {e}", file=sys.stderr)
                continue
            print(f"{head}: shared in {out}; paste it into the \"Frames for a dump\" form on "
                  "Deep-Cuts/pressings (no picture, file name or path is in it)")
    return 1 if failed else 0


def cmd_verify(args) -> int:
    work = work_folder(args.work)
    try:
        sub = verify.parse(Path(args.submission).read_text())
    except (OSError, UnicodeDecodeError, ValueError) as e:
        print(f"verify: {args.submission}: {e}", file=sys.stderr)
        return 2
    result = verify.verify(work, cores_folder(args.cores, work), sub, args.by, args.ref or "")
    print(f"verify: {result.state}")
    for line in result.lines:
        print(f"- {line}")
    return {"in": 0, "differs": 1, "refused": 2, "waits": 3}.get(result.state, 4)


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


def _scan(args, work: Path) -> tuple[list, list, lists.Lists]:
    def progress(n):
        print(f"read {n:,} files", file=sys.stderr, flush=True)
    found = library.scan(args.folder, work, args.system, progress)
    kept = lists.Lists(work)
    return found, batch.plan(found, work, kept), kept


def cmd_scan(args) -> int:
    work = work_folder(args.work)
    if not Path(args.folder).is_dir():
        print(f"scan: {args.folder} isn't a folder", file=sys.stderr)
        return 1
    found, dumps, kept = _scan(args, work)
    if args.each:
        for d in sorted(dumps, key=lambda d: d.path):
            print("\t".join((d.state, d.system, d.sha1, d.list or "unlisted", d.path)))
        for f in found:
            if f.error:
                print("\t".join(("unreadable", f.system or "", "", f.error, f.path)))
    else:
        print("\n".join(batch.summary(found, dumps, kept)))
    return 0


def cmd_batch(args) -> int:
    work = work_folder(args.work)
    cores = cores_folder(args.cores, work)
    if not Path(args.folder).is_dir():
        print(f"batch: {args.folder} isn't a folder", file=sys.stderr)
        return 1
    try:
        core = alternate(args.core, args.system)
    except ValueError as e:
        print(f"batch: {e}", file=sys.stderr)
        return 1
    found, dumps, kept = _scan(args, work)
    print("\n".join(batch.summary(found, dumps, kept)), flush=True)
    todo = batch.todo(dumps)
    if args.limit is not None:
        todo = todo[:args.limit]
    gone = sorted({core_path(cores, systems.SYSTEMS[d.system], core).name.removesuffix("_libretro.so")
                   for d in todo if not core_path(cores, systems.SYSTEMS[d.system], core).is_file()})
    if gone:
        print(f"batch: no {', '.join(c + '_libretro.so' for c in gone)} in {cores}; "
              "build them (scripts/build-cores) or name a folder with --cores", file=sys.stderr)
        return 1
    if not todo:
        print("nothing to capture")
        return 0
    runs = batch.read_runs(work)
    left = []
    for sid in sorted({d.system for d in todo}):
        n = sum(d.system == sid for d in todo)
        each = batch.cpu_a_dump(runs, sid)
        hours = f", about {n * each * (1 + args.pace) / args.jobs / 3600:.1f} h at {each:.1f} s CPU a dump" \
            if each else ""
        left.append(f"{n:,} {sid}{hours}")
    print(f"capturing {'; '.join(left)}; {args.jobs} at a time, pace {args.pace:g}", flush=True)
    b = batch.Batch(work, cores, args.jobs, args.pace, args.seconds, log=lambda m: print(m, flush=True),
                    alternate=core)
    rows = b.run(todo)
    print("\n".join(batch.cost(rows)))
    if b.stopped:
        print(f"stopped after {len(rows):,} of {len(todo):,}; run it again to go on", file=sys.stderr)
        return 130
    return 0


def cmd_cost(args) -> int:
    rows = [r for r in batch.read_runs(work_folder(args.work)) if not args.system or r["system"] == args.system]
    print("\n".join(batch.cost(rows)) if rows else "no runs yet")
    return 0


def cmd_sheet(args) -> int:
    work = work_folder(args.work)
    try:
        path, n = sheet.build(work, args.system, args.sample, Path(args.out) if args.out else None, args.seed)
    except ValueError as e:  # a verdicts.tsv it can't read
        print(f"sheet: {e}", file=sys.stderr)
        return 1
    if not n:
        print(f"sheet: no captures{' of ' + args.system if args.system else ''} in {work} yet; "
              f"wrote an empty sheet at {path}", file=sys.stderr)
        return 1
    print(f"sheet: {n:,} dump{'s' * (n != 1)} at {path.resolve().as_uri()}")
    return 0


def _ask(question: str) -> bool:
    try:
        return input(f"{question} [y/N] ").strip().lower() in ("y", "yes")
    except EOFError:
        return False


def cmd_verdicts_import(args) -> int:
    work = work_folder(args.work)
    try:
        new = verdicts.read(args.file)
    except (OSError, ValueError) as e:
        print(f"verdicts: {e}", file=sys.stderr)
        return 1
    problems = verdicts.check(new)
    if problems:
        print("verdicts: " + "\n  ".join([f"{args.file} has lines that don't go together:"] + problems),
              file=sys.stderr)
        return 1
    path = work / "verdicts.tsv"
    try:
        old = verdicts.read(path) if path.is_file() else []
    except ValueError as e:
        print(f"verdicts: {e}", file=sys.stderr)
        return 1
    shown = verdicts.sheet_dumps(args.file)
    merged = verdicts.merge(old, new, shown)
    before = {v.key: v for v in old}
    changed = sum(before.get(v.key) != v for v in new)
    cleared = sum(1 for v in old if (v.system, v.sha1) in shown and v.key not in {n.key for n in new})
    verdicts.write(path, merged)
    counts = {}
    for v in new:
        counts[v.verdict] = counts.get(v.verdict, 0) + 1
    dumps = len({(v.system, v.sha1) for v in new})
    words = {"ok": "good", "best": "to keep", "bad": "bad", "none": "none fit"}
    print(f"verdicts: {len(new):,} read for {dumps:,} dump{'s' * (dumps != 1)} ("
          + ", ".join(f"{counts[k]} {words[k]}" for k in verdicts.VERDICTS if k in counts)
          + f"); {changed:,} new or changed" + (f", {cleared:,} cleared" if cleared else "")
          + f"; {path} has {len(merged):,}")
    boots = verdicts.boot_screens(work, merged)
    if boots:
        names = sorted({v.system for v, _ in boots})
        found = (f"{len(boots)} take{'s' * (len(boots) != 1)} marked boot show "
                 f"{'a screen' if len(boots) == 1 else 'screens'} screens/{', screens/'.join(names)}.tsv "
                 "doesn't know")
        question = f"{found}. Add {'them' if len(boots) > 1 else 'it'}, so captures turn it down from now on?"
        if args.screens == "add" or (args.screens is None and sys.stdin.isatty() and _ask(question)):
            for f in verdicts.add_screens(work, boots):
                print(f"verdicts: added to {f}")
        elif args.screens is None:
            print(f"verdicts: {found}; run again with --screens add to add them")
    r = verdicts.replay(work, merged)
    bad, good = len(r["caught"]) + len(r["missed"]), len(r["wrong"]) + len(r["passed"])
    print(f"verdicts: the rules catch {len(r['caught'])} of {bad} bad takes and turn down "
          f"{len(r['wrong'])} of {good} good ones")
    return 0


def cmd_verdicts_check(args) -> int:
    failed = 0
    for name in args.files:
        stem = Path(name).stem
        try:
            problems = verdicts.check(verdicts.read(name), stem if stem in systems.SYSTEMS else None)
        except (OSError, ValueError) as e:
            problems = [str(e)]
        for p in problems:
            print(f"{name}: {p}", file=sys.stderr)
        failed += bool(problems)
    return 1 if failed else 0


def masters_repo(arg: str | None) -> Path | None:
    """--repo, else PICTURE_DISC_MASTERS: a checkout of masters (Deep-Cuts/masters)."""
    value = arg or os.environ.get("PICTURE_DISC_MASTERS")
    return Path(value).expanduser() if value else None


def cmd_publish(args) -> int:
    work = work_folder(args.work)
    repo = masters_repo(args.repo)
    if repo is not None and not repo.is_dir():
        print(f"publish: {repo} isn't a folder", file=sys.stderr)
        return 1
    try:
        pub = publish.build(work, repo, args.system, args.own, Path(args.out) if args.out else None, args.day)
    except (ValueError, publish.Refused) as e:
        print(f"publish: {e}", file=sys.stderr)
        return 1
    dumps = len({(t["system"], t["sha1"]) for t in pub.rows})
    why = {}
    for *_, w in pub.refused:
        why[w] = why.get(w, 0) + 1
    changed = (f"{len(pub.added):,} PNGs in, {len(pub.removed):,} out, {pub.verdicts:,} verdicts"
               if not pub.own else f"{len(pub.added):,} PNGs")
    print(f"publish: {len(pub.rows):,} takes of {dumps:,} dumps in {pub.root} ({changed})"
          + (f"; refused {', '.join(f'{n} {w}' for w, n in sorted(why.items()))} ({work / 'refused.tsv'})"
             if why else ""))
    if not pub.read_withdrawn:
        print("publish: no takedown log read (name masters with --repo or PICTURE_DISC_MASTERS)", file=sys.stderr)
    if not pub.own:
        print(f"publish: look over `git -C {pub.root} status`, then commit and push masters")
    return 0


def cmd_takedown(args) -> int:
    if args.check:
        failed = 0
        for name in args.check:
            try:
                problems = takedowns.check(takedowns.read(name))
            except (OSError, ValueError) as e:
                problems = [str(e)]
            for p in problems:
                print(f"{name}: {p}", file=sys.stderr)
            failed += bool(problems)
        return 1 if failed else 0
    if not args.game or not args.system or not args.ref:
        print("takedown: --game, --system and --ref go together (or --check FILE)", file=sys.stderr)
        return 2
    try:
        dats = [Path(d).read_bytes() for d in args.dat] if args.dat else takedowns.fetch_dats(args.system)
    except OSError as e:
        print(f"takedown: can't read the DATs: {e}", file=sys.stderr)
        return 1
    day = args.day or dt.date.today().isoformat()
    found, names = takedowns.game_lines(dats, args.system, args.game, args.ref, day)
    if args.why:
        found = [dataclasses.replace(t, why=args.why) for t in found]
    if not found:
        print(f"takedown: no {args.system} game titled {args.game!r} has a dump to take down"
              + (f"; entries and titles near it: {'; '.join(names)}" if names else ""), file=sys.stderr)
        return 1
    what = "programs" if systems.SYSTEMS[args.system].programs_dat else "sha1s"
    print(f"takedown: {len(found)} {what} from {len(names)} entries: {'; '.join(names)}", file=sys.stderr)
    for t in found:
        print(t.line())
    return 0


CORE_HELP = ("run a system's alternate core instead of its own (vice_x64 for the C64); "
             "use a work folder of its own, since reports are kept by dump, not by core")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="picture-disc", description=__doc__.split(":")[1].strip())
    sub = ap.add_subparsers(dest="command", required=True)
    c = sub.add_parser("capture", help="capture one or more files into the work folder")
    c.add_argument("files", nargs="+", metavar="FILE")
    c.add_argument("--system", choices=sorted(systems.SYSTEMS), help="when the extension doesn't say")
    c.add_argument("--cores", help="folder of <core>_libretro.so files (or PICTURE_DISC_CORES)")
    c.add_argument("--core", metavar="CORE", help=CORE_HELP)
    c.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
    c.add_argument("--seconds", type=float,
                   help=f"how long to run (default {run.BOOT_SECONDS:g}, a C64 or Spectrum game 120)")
    c.add_argument("--at", type=int, action="append", default=[], metavar="FRAME",
                   help="frame to keep (repeatable); default: pick the title and a gameplay frame")
    c.add_argument("--script", metavar="FILE",
                   help="hand-written policy: core options to pin and buttons to hold (JSON)")
    c.add_argument("--walk", action="store_true",
                   help="press through intros and menus by what the screen does (C64, Spectrum)")
    c.add_argument("--share", action="store_true",
                   help="write a submission of the kept takes (frames and recipes, no picture) to "
                   "<work>/submissions/ for the form on Deep-Cuts/pressings")
    c.set_defaults(fn=cmd_capture)

    vf = sub.add_parser("verify", help="make a contributed submission's takes again from your own copy")
    vf.add_argument("submission", metavar="FILE", help="the submission's JSON, or the issue's text holding it")
    vf.add_argument("--by", required=True, metavar="LOGIN", help="the contributor's GitHub login, their credit")
    vf.add_argument("--ref", help="the issue it came by (#12), kept with the takes")
    vf.add_argument("--cores", help="folder of <core>_libretro.so files (or PICTURE_DISC_CORES)")
    vf.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
    vf.set_defaults(fn=cmd_verify)

    lp = sub.add_parser("lists", help="the dump lists (libretro-database's DATs)")
    lsub = lp.add_subparsers(dest="action", required=True)
    u = lsub.add_parser("update", help="fetch the DATs whose blob sha moved; keep their sha1s only")
    u.add_argument("--system", action="append", choices=sorted(systems.SYSTEMS), help="only these (repeatable)")
    u.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
    u.set_defaults(fn=cmd_lists)

    for name, fn, text in (("scan", cmd_scan, "hash a library folder, match the lists, say what's missing"),
                           ("batch", cmd_batch, "capture everything scan says is missing, paced, resumable")):
        b = sub.add_parser(name, help=text)
        b.add_argument("folder", metavar="DIR")
        b.add_argument("--system", choices=sorted(systems.SYSTEMS), help="only this system's files")
        b.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
        b.set_defaults(fn=fn)
        if name == "scan":
            b.add_argument("--each", action="store_true",
                           help="a line a dump: state, system, sha1, list, path (tab-separated)")
            continue
        b.add_argument("--cores", help="folder of <core>_libretro.so files (or PICTURE_DISC_CORES)")
        b.add_argument("--core", metavar="CORE", help=CORE_HELP)
        b.add_argument("--jobs", type=int, default=4, help="captures at a time (default 4)")
        b.add_argument("--pace", type=float, default=1.0,
                       help="after a capture of c CPU seconds a worker waits pace * c (default 1; 0 never waits)")
        b.add_argument("--limit", type=int, help="capture at most this many this time")
        b.add_argument("--seconds", type=float, help="how long to run each (default: the system's)")

    sh = sub.add_parser("sheet", help="write a contact sheet of takes to review (static HTML)")
    sh.add_argument("--system", choices=sorted(systems.SYSTEMS), help="only this system's dumps")
    sh.add_argument("--sample", type=int, metavar="N", help="N dumps at random, for the check before a release")
    sh.add_argument("--seed", type=int, help="the sample's random seed, to draw the same sample again")
    sh.add_argument("--out", metavar="FILE", help="where to write it (default sheet-<system>.html in the work folder)")
    sh.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
    sh.set_defaults(fn=cmd_sheet)

    vp = sub.add_parser("verdicts", help="the verdict list: import a contact sheet's, check one")
    vsub = vp.add_subparsers(dest="action", required=True)
    vi = vsub.add_parser("import", help="read the verdicts a contact sheet saved into the work folder")
    vi.add_argument("file", metavar="FILE")
    vi.add_argument("--screens", choices=("add", "skip"),
                    help="add the screens of takes marked boot to screens/<system>.tsv, or don't (default: ask)")
    vi.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
    vi.set_defaults(fn=cmd_verdicts_import)
    vc = vsub.add_parser("check", help="check verdict lists: they parse, one line a take, a file's own system")
    vc.add_argument("files", nargs="+", metavar="FILE")
    vc.set_defaults(fn=cmd_verdicts_check)

    pb = sub.add_parser("publish", help="copy the reviewed takes into masters, with the manifest and verdicts")
    pb.add_argument("--repo", metavar="DIR", help="checkout of masters (or PICTURE_DISC_MASTERS): its verdicts "
                    "and takedown log are read, its frames/ and verdicts/ written")
    pb.add_argument("--system", action="append", choices=sorted(systems.SYSTEMS), help="only these (repeatable)")
    pb.add_argument("--day", help="the day for a take with none, YYYY-MM-DD (default today, UTC)")
    pb.add_argument("--own", action="store_true",
                    help="write a folder for your own Liner Notes to --out instead: unlisted and unreviewed "
                    "takes too; never for a pressing")
    pb.add_argument("--out", metavar="DIR", help="the folder --own writes")
    pb.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
    pb.set_defaults(fn=cmd_publish)

    td = sub.add_parser("takedown", help="withdrawn.tsv frame lines for every dump of a game; check a takedown log")
    td.add_argument("--game", help="the game's title as the DATs give it, before any ( or [")
    td.add_argument("--system", choices=sorted(systems.SYSTEMS))
    td.add_argument("--ref", help="the issue (#12) or a word (mail) the notice came by")
    td.add_argument("--day", help="YYYY-MM-DD (default today)")
    td.add_argument("--dat", action="append", metavar="FILE",
                    help="read these DATs instead of fetching the system's (DOS: DOS.dat)")
    td.add_argument("--why", help="who asked and why, for the line's last field (default: what it covers)")
    td.add_argument("--check", nargs="+", metavar="FILE", help="check takedown logs (masters' withdrawn.tsv) instead")
    td.set_defaults(fn=cmd_takedown)

    k = sub.add_parser("cost", help="what the batches cost so far (runs.tsv)")
    k.add_argument("--system", choices=sorted(systems.SYSTEMS))
    k.add_argument("--work", help="work folder (or PICTURE_DISC_WORK)")
    k.set_defaults(fn=cmd_cost)
    args = ap.parse_args(argv)
    return args.fn(args)
