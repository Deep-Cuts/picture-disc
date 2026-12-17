"""Capture a library folder by dump hash: what's missing, a few at a time, paced, resumable.

`picture-disc batch DIR` scans the folder (library.scan, which hashes a
file only once), keys each dump by its sha1, and captures every dump the
work folder has no report for, in order: listed dumps first, then the rest,
each by its path. The whole library is captured, listed or not (design,
Left open: the owner's order of 2026-12-15); the report says which list
names the dump, and publishing decides what may go out.

- **What a dump is captured with.** A script at
  `<work>/scripts/<system>/<sha1>.json` when there is one (run.read_script);
  else the system's walk (the C64's) when it has one; else the pad policy. A
  script that makes no presses (options, or a DOS game's start) is walked
  with.
  A script newer than the dump's report captures it again.
- **Workers.** `--jobs` threads, each running one child at a time
  (run.capture: idle priority, capped memory and CPU, killed at its wall
  limit).
- **Paced by its own CPU time.** After a capture that took `c` seconds of
  CPU (its wall time when the child left no report), the worker waits
  `c * pace` before its next, so four workers at pace 1 keep about two
  cores busy (design section 12).
- **Failures wait.** A dump whose capture failed (crashed, timed out, the
  core refused it) is tried again a week after its first failure and a
  month after each one since; its report counts the tries.
- **Resumable.** The work folder is the state: a dump with a report is
  done, and a report is written whole or not at all. A stop (Ctrl-C,
  SIGTERM) kills the running children and throws away what they were
  doing, so they are captured from the start next time. A capture under an
  older runner (run.RUNNER) counts as missing.
- **runs.tsv** gets a line for every attempt, and `cost` sums it up: dumps,
  CPU a dump, megabytes read and written, failures by reason.
"""

from __future__ import annotations

import json
import os
import queue
import shutil
import signal
import statistics
import threading
import time
from collections import Counter, defaultdict
from dataclasses import dataclass
from pathlib import Path

from . import library, lists, run, systems
from .walk import WALKS, joystick_said

DAY = 86400
WAITS = (7 * DAY, 30 * DAY)  # after the first failure, then after each one since
NOT_THE_DUMP = {"no core", "walk", "script"}  # a capture that failed for these is tried at once
RUNS = "runs.tsv"
RUNS_HEADER = ("# Picture Disc runs, format 1: at, system, sha1, result, tries, cpu, wall, peak_mb, "
               "read, wrote, takes, rejects, recipe\n")
FIELDS = RUNS_HEADER.split(": ", 1)[1].strip().split(", ")


@dataclass
class Dump:
    sha1: str
    system: str
    path: str               # the first library file with this dump
    bytes: int
    list: str | None        # the list that names it (lists.LISTS), None: unlisted
    state: str = "missing"  # captured, missing, retry (failed, due), waiting (failed, not due), side (library.sets)
    tries: int = 0          # failed attempts so far
    due: float = 0.0        # when a failed dump may be tried again


def report_path(work: Path, system: str, sha1: str) -> Path:
    return work / "takes" / system / sha1[:2] / f"{sha1}.json"


def save_report(work: Path, report: dict) -> Path:
    """Write a dump's report into the work folder whole or not at all, so a kill can't
    leave half a report that reads as a capture."""
    dest = report_path(work, report["system"], report["sha1"])
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(".tmp")
    tmp.write_text(json.dumps(report, indent=1) + "\n")
    os.replace(tmp, dest)
    return dest


RETRY_SECONDS = 120  # more for a walk again on slower hardware: a true 1541 loads in a minute or more


def walk_again(work: Path, first: dict, path, out: Path, seconds: float, capture) -> dict:
    """For a walk that never got the program going (it never left the machine's loading
    screen, or ended stuck: walk.Walker.stuck), walk the dump once more with its
    system's retry options pinned (walk.Walk.retry, a true 1541 for the C64) for
    RETRY_SECONDS longer, if it is a kind of dump they matter to (a drive setting does
    nothing for a cartridge). `capture(folder, seconds, script)` runs that capture
    into a folder of its own. Returns the report of the walk that got further
    (`further`), its frames left in `out` and its walk noting how the other ended
    under "other"; a tie keeps the first, since a still title is stuck on any drive."""
    rules, w = WALKS.get(first.get("system")), first.get("walk") or {}
    if not (first.get("ok") and w and rules and rules.retry
            and Path(path).suffix.lower() in rules.retry_for and (not w.get("ran") or w.get("stuck"))):
        return first
    pin = work / "scripts" / f"retry-{first['system']}.json"
    pin.parent.mkdir(parents=True, exist_ok=True)
    tmp = pin.with_name(f"{pin.name}.{os.getpid()}.{threading.get_ident()}")
    tmp.write_text(json.dumps({"options": rules.retry, "note": "a walk again: the first never got going"}))
    os.replace(tmp, pin)  # batch jobs write it side by side
    side = out.with_name(out.name + ".again")
    shutil.rmtree(side, ignore_errors=True)
    again = capture(side, seconds + RETRY_SECONDS, str(pin))
    if again.get("ok") and again.get("walk") and further(again) > further(first):
        keep, other = again, first
        shutil.rmtree(out, ignore_errors=True)
        if side.is_dir():
            side.rename(out)
    else:
        keep, other = first, again
        shutil.rmtree(side, ignore_errors=True)
    ow = other.get("walk") or {}
    keep["walk"]["other"] = {"ok": bool(other.get("ok")), "ran": ow.get("ran"), "stuck": ow.get("stuck"),
                             "took": further(other)[1],
                             "options": {k: (other.get("recipe") or {}).get("options", {}).get(k)
                                         for k in rules.retry}}
    return keep


def wants_joystick(report: dict) -> bool:
    """Whether a capture ended on a screen asking for a joystick (walk.joystick_said): a game
    that stopped at once (`never ran`) or a walk that ended stuck there. Only for a system
    that can plug one in (systems.System.joystick), and only once: a run with one isn't
    asked again."""
    system = systems.SYSTEMS.get(report.get("system") or "")
    if system is None or not system.joystick or (report.get("recipe") or {}).get("joystick"):
        return False
    if not report.get("ok"):
        text = report.get("text", "") if report.get("error") == "never ran" else ""
    else:
        w = report.get("walk") or {}
        text = (w.get("presses") or [{}])[-1].get("text", "") if w.get("stuck") else ""
    return joystick_said(text)


def joystick_again(work: Path, first: dict, out: Path, seconds: float, capture) -> dict:
    """For a DOS game that stopped asking for a joystick (wants_joystick), walk it once more
    with one plugged in (a script's "joystick", systems.System.joystick), keeping that report
    when it got further: it ran, and its walk got no less far (further). `capture(folder,
    seconds, script)` runs that capture into a folder of its own."""
    if not wants_joystick(first):
        return first
    pin = work / "scripts" / f"joystick-{first['system']}.json"
    pin.parent.mkdir(parents=True, exist_ok=True)
    tmp = pin.with_name(f"{pin.name}.{os.getpid()}.{threading.get_ident()}")
    tmp.write_text(json.dumps({"joystick": True, "note": "walked again: the game asked for a joystick"}))
    os.replace(tmp, pin)
    side = out.with_name(out.name + ".again")
    shutil.rmtree(side, ignore_errors=True)
    again = capture(side, seconds, str(pin))
    if again.get("ok") and (not first.get("ok") or further(again) >= further(first)):
        shutil.rmtree(out, ignore_errors=True)
        if side.is_dir():
            side.rename(out)
        if again.get("walk") is not None:
            again["walk"]["other"] = {"ok": bool(first.get("ok")), "joystick": False,
                                      **({"error": first["error"]} if not first.get("ok") else {})}
        return again
    shutil.rmtree(side, ignore_errors=True)
    return first


def further(report: dict) -> tuple[bool, int]:
    """How far a walk got, to choose between two: not stuck first, then how many of
    its presses took."""
    w = report.get("walk") or {}
    return (bool(w.get("ran")) and not w.get("stuck"), sum(1 for p in w.get("presses", []) if p.get("took")))


def walked(script: Path | None, system: str) -> bool:
    """Whether a dump is walked: its system has a walk and its script, if any, makes no
    presses (one that only pins options or names a DOS game's start). A script that
    can't be read is run as a script, to fail there with its reason."""
    if system not in WALKS:
        return False
    if script is None:
        return True
    try:
        data = json.loads(script.read_text())
    except (OSError, ValueError):
        return False
    return isinstance(data, dict) and not data.get("inputs")


def script_path(work: Path, system: str, sha1: str) -> Path:
    return work / "scripts" / system / f"{sha1}.json"


def state(work: Path, system: str, sha1: str, now: float) -> tuple[str, int, float]:
    """(state, tries, due) of one dump from its report in the work folder."""
    path = report_path(work, system, sha1)
    try:
        at = path.stat().st_mtime
        report = json.loads(path.read_text())
    except (OSError, ValueError):
        return "missing", 0, 0.0
    script = script_path(work, system, sha1)
    if script.is_file() and script.stat().st_mtime > at:
        return "missing", 0, 0.0
    if report.get("ok"):
        if (report.get("recipe") or {}).get("runner", run.RUNNER) < run.RUNNER:
            return "missing", 0, 0.0
        return "captured", 0, 0.0
    if report.get("error") in NOT_THE_DUMP:
        return "missing", 0, 0.0
    tries = max(1, int(report.get("tries") or 1))
    due = at + WAITS[min(tries, len(WAITS)) - 1]
    return ("retry" if now >= due else "waiting"), tries, due


def plan(found: list[library.File], work: Path, kept: lists.Lists, now: float | None = None) -> list[Dump]:
    """One Dump per sha1 of each system among the files a scan found, with its list and
    state. A dump at two paths is one dump, at the first path.

    A game on several disks (library.sets: one folder's "(Side 1)", "(Side 2)") is captured
    as one, as its first side's dump, from an .m3u of its sides the plan writes under
    <work>/sets/<system>/<sha1>.m3u (library.read_disks); its other sides are kept out
    ("side"), since a second side alone never starts."""
    now = time.time() if now is None else now
    out: dict[tuple[str, str], Dump] = {}
    by_path: dict[str, library.File] = {}
    for f in found:
        if f.error or not f.sha1 or not f.system:
            continue
        by_path[f.path] = f
        if (f.system, f.sha1) in out:
            continue
        d = Dump(f.sha1, f.system, f.path, f.bytes, kept.lookup(f.system, f.sha1, f.headerless, f.programs or ()))
        d.state, d.tries, d.due = state(work, f.system, f.sha1, now)
        out[(f.system, f.sha1)] = d
    for disks in library.sets(list(by_path)):
        files = [by_path[str(p)] for p in disks]
        first = out[(files[0].system, files[0].sha1)]
        if any(f.system != first.system or f.sha1 == first.sha1 for f in files[1:]) or first.path != files[0].path:
            continue
        m3u = work / "sets" / first.system / f"{first.sha1}.m3u"
        m3u.parent.mkdir(parents=True, exist_ok=True)
        library.playlist(disks, m3u)
        first.path = str(m3u)
        for f in files[1:]:
            out[(f.system, f.sha1)].state = "side"
    return list(out.values())


def todo(dumps: list[Dump]) -> list[Dump]:
    """The dumps to capture now, listed ones first, then by path."""
    return sorted((d for d in dumps if d.state in ("missing", "retry")), key=lambda d: (d.list is None, d.path))


def _n(n: int, word: str, plural: str | None = None) -> str:
    return f"{n:,} {word if n == 1 else plural or word + 's'}"


def summary(found: list[library.File], dumps: list[Dump], kept: lists.Lists) -> list[str]:
    """A few lines a system: files, dumps, listed by which list, captured, to capture, waiting."""
    lines = []
    for sid in sorted({d.system for d in dumps} | {f.system for f in found if f.system}):
        files = [f for f in found if f.system == sid and not f.error]
        mine = [d for d in dumps if d.system == sid]
        by_list = Counter(d.list for d in mine if d.list)
        states = Counter(d.state for d in mine)
        listed = sum(by_list.values())
        copies = len(files) - len(mine)
        lines.append(f"{sid}: {_n(len(files), 'file')}, {_n(len(mine), 'dump')}"
                     + (f" ({copies:,} {'is a copy' if copies == 1 else 'are copies'})" if copies else ""))
        if not kept.read(sid):
            lines.append(f"  no lists read for {sid} yet: picture-disc lists update")
        elif listed:
            lines.append(f"  listed {listed:,} (" + ", ".join(f"{lst} {n:,}" for lst, n in by_list.most_common())
                         + f"), unlisted {len(mine) - listed:,}")
        else:
            lines.append(f"  listed none, unlisted {len(mine):,}")
        lines.append(f"  captured {states['captured']:,}, to capture {states['missing'] + states['retry']:,}"
                     + (f" ({states['retry']:,} again after a failure)" if states["retry"] else "")
                     + (f", waiting after a failure {states['waiting']:,}" if states["waiting"] else "")
                     + (f", other sides of a game captured with its first {states['side']:,}" if states["side"] else ""))
    bad = [f for f in found if f.error]
    if bad:
        why = Counter(f.error for f in bad)
        lines.append(f"unreadable {len(bad):,}: " + ", ".join(f"{e} ({n:,})" for e, n in why.most_common(4)))
    return lines


# -- runs.tsv and the cost report ---------------------------------------------------------

def runs_row(report: dict, tries: int, dump_bytes: int, wrote: int) -> dict:
    ok = bool(report.get("ok"))
    return {
        "at": time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime()),
        "system": report.get("system", ""), "sha1": report.get("sha1", ""),
        "result": "ok" if ok else report.get("error", "failed"), "tries": tries,
        "cpu": (report.get("cpu") or {}).get("total", ""), "wall": report.get("wall", ""),
        "peak_mb": report.get("peak_mb", ""), "read": dump_bytes, "wrote": wrote,
        "takes": len(report.get("takes", [])) if ok else "", "rejects": len(report.get("rejects", [])) if ok else "",
        "recipe": report.get("recipe_id", ""),
    }


def append_run(work: Path, row: dict) -> None:
    path = work / RUNS
    new = not path.exists()
    with open(path, "a") as f:
        if new:
            f.write(RUNS_HEADER)
        f.write("\t".join(str(row[k]).replace("\t", " ") for k in FIELDS) + "\n")


def read_runs(work: Path) -> list[dict]:
    try:
        text = (work / RUNS).read_text()
    except OSError:
        return []
    rows = []
    for line in text.splitlines():
        if line and not line.startswith("#"):
            parts = line.split("\t")
            if len(parts) == len(FIELDS):
                rows.append(dict(zip(FIELDS, parts)))
    return rows


def _num(v) -> float | None:
    try:
        return float(v)
    except (TypeError, ValueError):
        return None


def cpu_a_dump(rows: list[dict], system: str) -> float | None:
    """The median CPU seconds of the system's captures that worked, or None."""
    cpus = [c for r in rows if r["system"] == system and r["result"] == "ok" and (c := _num(r["cpu"])) is not None]
    return statistics.median(cpus) if cpus else None


def _time(seconds: float) -> str:
    return f"{seconds:.1f} s" if seconds < 120 else f"{seconds / 60:.1f} min" if seconds < 7200 \
        else f"{seconds / 3600:.1f} h"


def cost(rows: list[dict]) -> list[str]:
    """What the runs cost, a few lines a system."""
    lines = []
    by = defaultdict(list)
    for r in rows:
        by[r["system"]].append(r)
    for sid in sorted(by):
        rs = by[sid]
        ok = [r for r in rs if r["result"] == "ok"]
        cpus = sorted(c for r in ok if (c := _num(r["cpu"])) is not None)
        cpu_all = sum(_num(r["cpu"]) or _num(r["wall"]) or 0 for r in rs)
        wall = sum(_num(r["wall"]) or 0 for r in rs)
        read = sum(_num(r["read"]) or 0 for r in rs) / 1e6
        wrote = sum(_num(r["wrote"]) or 0 for r in rs) / 1e6
        peak = max((_num(r["peak_mb"]) or 0 for r in rs), default=0)
        dumps = len({r["sha1"] for r in ok})
        lines.append(f"{sid}: {_n(len(rs), 'attempt')}, {_n(dumps, 'dump')} captured, {len(rs) - len(ok):,} failed")
        if cpus:
            lines.append(f"  CPU a dump: median {statistics.median(cpus):.1f} s, "
                         f"90th percentile {cpus[min(len(cpus) - 1, int(len(cpus) * 0.9))]:.1f} s, "
                         f"most {cpus[-1]:.1f} s")
        lines.append(f"  in all {_time(cpu_all)} of CPU over {_time(wall)} of captures; "
                     f"read {read:,.1f} MB, wrote {wrote:,.1f} MB; peak memory {peak:.0f} MB")
        takes = [int(t) for r in ok if (t := _num(r["takes"])) is not None]
        if takes:
            lines.append(f"  takes a dump: {sum(takes) / len(takes):.1f}, none kept on {takes.count(0):,}")
        why = Counter(r["result"] for r in rs if r["result"] != "ok")
        if why:
            lines.append("  failures: " + ", ".join(f"{n:,} {e}" for e, n in why.most_common()))
    return lines


# -- the batch ------------------------------------------------------------------------------

class Batch:
    """Capture dumps into a work folder with `jobs` workers, paced by CPU time."""

    def __init__(self, work: Path, cores: Path, jobs: int = 4, pace: float = 1.0,
                 seconds: float | None = None, log=print, capture=run.capture, alternate: str | None = None):
        """`alternate` names a core the systems that run it as an alternate run instead of
        their own (systems.System.alternates); the others keep theirs."""
        self.work, self.cores, self.jobs, self.pace = Path(work), Path(cores), max(1, jobs), pace
        self.alternate = alternate
        self.seconds, self.log, self.capture = seconds, log, capture
        self.stop = threading.Event()
        self.lock = threading.Lock()
        self.running: dict[int, object] = {}
        self.rows: list[dict] = []
        self.stopped = False
        self.total = self.done = 0

    def core(self, system: str) -> Path:
        return self.cores / f"{systems.core_for(systems.SYSTEMS[system], self.alternate)}_libretro.so"

    def run(self, dumps: list[Dump]) -> list[dict]:
        """Capture these dumps; returns a runs.tsv row for each attempt that finished.
        On Ctrl-C or SIGTERM, kills the children, keeps what finished and returns."""
        q: queue.SimpleQueue = queue.SimpleQueue()
        for d in dumps:
            q.put(d)
        self.total = len(dumps)
        threads = [threading.Thread(target=self._work, args=(q,), daemon=True)
                   for _ in range(min(self.jobs, len(dumps)))]
        main = threading.current_thread() is threading.main_thread()
        old = signal.signal(signal.SIGTERM, _interrupt) if main else None
        try:
            for t in threads:
                t.start()
            for t in threads:
                while t.is_alive():
                    t.join(0.5)
        except KeyboardInterrupt:
            self.halt()
            for t in threads:
                t.join()
        finally:
            if main:
                signal.signal(signal.SIGTERM, old)
        return self.rows

    def halt(self) -> None:
        """Stop: no new captures, and the running children killed."""
        self.stopped = True
        self.stop.set()
        with self.lock:
            for p in self.running.values():
                _kill(p)

    def _started(self, p) -> None:
        with self.lock:
            self.running[threading.get_ident()] = p
            if self.stop.is_set():
                _kill(p)

    def _work(self, q: queue.SimpleQueue) -> None:
        while not self.stop.is_set():
            try:
                d = q.get_nowait()
            except queue.Empty:
                return
            took = self.one(d)
            if took is not None and self.pace > 0:
                self.stop.wait(took * self.pace)

    def one(self, d: Dump) -> float | None:
        """Capture one dump. Returns its CPU seconds (wall when unknown), None when stopped."""
        system = systems.SYSTEMS[d.system]
        script = script_path(self.work, d.system, d.sha1)
        script = script if script.is_file() else None
        out = self.work / "frames" / d.system / d.sha1
        for left in (out, out.with_name(out.name + ".again")):  # what a stopped or older capture left
            shutil.rmtree(left, ignore_errors=True)
        screens = self.work / "screens" / f"{d.system}.tsv"
        screens = screens if screens.is_file() else None
        named = {"programs": p} if (p := lists.program_list(self.work, d.system)) else {}
        seconds, walk = system.seconds if self.seconds is None else self.seconds, walked(script, d.system)
        report = self.capture(self.core(d.system), d.path, out, d.system, seconds, [], script, walk,
                              screens=screens, started=self._started, **named)
        if walk and script is None and not self.stop.is_set():
            report = walk_again(self.work, report, d.path, out, seconds, lambda where, longer, pin: self.capture(
                self.core(d.system), d.path, where, d.system, longer, [], pin, True, screens=screens,
                started=self._started, **named))
        if walk and script is None and not self.stop.is_set():
            report.setdefault("system", d.system)
            report = joystick_again(self.work, report, out, seconds, lambda where, longer, pin: self.capture(
                self.core(d.system), d.path, where, d.system, longer, [], pin, True, screens=screens,
                started=self._started, **named))
        with self.lock:
            self.running.pop(threading.get_ident(), None)
        if self.stop.is_set():
            shutil.rmtree(out, ignore_errors=True)
            return None
        if report.get("ok") and report.get("sha1") != d.sha1:
            shutil.rmtree(out, ignore_errors=True)
            report = {"ok": False, "error": "changed", "detail": "the file changed since it was hashed",
                      "wall": report.get("wall")}
        report["system"], report["sha1"] = d.system, d.sha1
        report["list"] = d.list
        tries = d.tries + (0 if report.get("ok") else 1)
        if not report.get("ok"):
            report["tries"] = tries
        from .cli import said
        dest = save_report(self.work, report)
        wrote = dest.stat().st_size + sum(f.stat().st_size for f in out.glob("*.png")) if out.is_dir() \
            else dest.stat().st_size
        row = runs_row(report, tries, d.bytes, wrote)
        with self.lock:
            append_run(self.work, row)
            self.rows.append(row)
            self.done += 1
            self.log(f"[{self.done}/{self.total}] {d.system} {d.sha1[:12]} {Path(d.path).name}: {said(report)}")
        return (report.get("cpu") or {}).get("total") or report.get("wall") or 0.0


def _kill(p) -> None:
    try:
        p.kill()
    except (OSError, AttributeError):
        pass


def _interrupt(signum, frame):
    raise KeyboardInterrupt
