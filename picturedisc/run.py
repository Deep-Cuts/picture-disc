"""One dump, one core, one child process.

The caller never loads a core itself: `capture()` starts
`python3 -m picturedisc.run` for each dump and reads the JSON report it
prints. The child drops to idle priority, caps its own memory and CPU, runs
the game headless in a fresh temporary folder, writes the frames it was
asked for as PNGs and prints the report. A core that crashes, hangs or
runs out of memory costs that one dump: the parent records why and goes on.

With no frames named (`--at`), the child picks up to two titles and four
gameplay takes by rule (pick.py: the Start probe, 45 seconds of the pad
policy, candidates that must answer the pad, the variety rule, the rule
rejects) and writes them, and the best of the takes the rules turned down,
each with its reason; with frames named, it runs to them and writes them as
they are. A
script (`--script`) is the hand-written policy for a game the rules can't
yet play: core options to pin, and which buttons to hold from which frame.
It goes into the recipe whole, so the same frames can be made again. A
walk (`--walk`, walk.py) presses keys by what the screen does instead, and
its recipe records the presses it made as a script's inputs.
"""

from __future__ import annotations

import argparse
import calendar
import hashlib
import json
import os
import re
import resource
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

RUNNER = 1          # raise when a change can give other frames for the same recipe
SAMPLE = 6          # measure every 6th frame: ten samples a second
BOOT_SECONDS = 40
MEMORY_MB = 768     # RLIMIT_AS of the child
CPU_SECONDS = 120   # RLIMIT_CPU of the child; SIGXCPU past it
WALL_SECONDS = 180  # the parent's timeout, then SIGKILL
STATE_CHECK = 60    # frames run twice from one state to check restores repeat
HOST = "python"     # which build made a report (the Rust one says "rust 0.x"; docs/rust.md), outside the recipe

FATAL = {signal.SIGSEGV: "crashed", signal.SIGBUS: "crashed", signal.SIGILL: "crashed",
         signal.SIGFPE: "crashed", signal.SIGABRT: "crashed",
         signal.SIGXCPU: "cpu limit", signal.SIGKILL: "killed"}


def read_script(path: str | Path | None) -> dict | None:
    """A script file: {"options": {key: value}, "inputs": [[frame, "a+b", hold], ...]},
    and for a DOS game "start", the program to start ("GAMES\\KILO\\KILO.BAT", any
    arguments after it, or "D:\\GAME.EXE" on its CD image; dos.start), and "joystick":
    true to plug in a joystick (the second pad, "2:right", "2:b"; systems.System.joystick).
    A DOS input may click and move the mouse ("m:click", "m:x12"; core.control).

    `frame` is the first frame (from 1) the buttons are held on and `hold` how
    many frames they stay down. Raises ValueError on anything else, so a
    typo fails the capture instead of quietly pressing nothing."""
    if path is None:
        return None
    from .core import control
    data = json.loads(Path(path).read_text())
    if not isinstance(data, dict) or set(data) - {"options", "inputs", "note", "start", "joystick"}:
        raise ValueError("a script has only options, inputs, a start, a joystick and a note")
    if not isinstance(data.get("start", ""), str):
        raise ValueError("a script's start is a program's path, as a string")
    if not isinstance(data.get("joystick", False), bool):
        raise ValueError("a script's joystick is true or false")
    options = data.get("options", {})
    if not isinstance(options, dict) or not all(isinstance(k, str) and isinstance(v, str)
                                                for k, v in options.items()):
        raise ValueError("script options map names to values, both strings")
    inputs = []
    for step in data.get("inputs", []):
        if (not isinstance(step, list) or len(step) != 3 or not isinstance(step[0], int)
                or not isinstance(step[1], str) or not isinstance(step[2], int)
                or step[0] < 1 or step[2] < 1):
            raise ValueError(f"an input is [frame, buttons, hold], frame and hold 1 or more: {step!r}")
        buttons = step[1].split("+")
        for b in buttons:
            try:
                control(b)
            except KeyError:
                raise ValueError(f"no such button {b!r}: a RetroPad button (b, start, ...), "
                                 "2: and one for the second pad, or k: and a key (k:s, k:return)") from None
        inputs.append([step[0], "+".join(buttons), step[2]])
    out = {"options": dict(sorted(options.items())), "inputs": inputs, "note": str(data.get("note", ""))}
    if data.get("start"):
        out["start"] = data["start"]
    if data.get("joystick"):
        out["joystick"] = True
    return out


def held(script: dict | None) -> dict[int, frozenset[str]]:
    """Frame number -> the buttons the script holds on it."""
    down: dict[int, set[str]] = {}
    for frame, buttons, hold in (script or {}).get("inputs", []):
        for f in range(frame, frame + hold):
            down.setdefault(f, set()).update(buttons.split("+"))
    return {f: frozenset(b) for f, b in down.items()}


def recipe_id(recipe: dict) -> str:
    """The first 12 hex digits of the sha256 of the recipe's canonical JSON."""
    canon = json.dumps(recipe, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(canon.encode()).hexdigest()[:12]


def take_recipe(report: dict, take: dict) -> dict | None:
    """The recipe that makes a take: run from power-on with its presses, the take is its frame
    `frame`. A capture's recipe holds the presses of its main line (the played line, a walk's,
    a script's), and a take on another line was made with that line's (`lines` in the report:
    the untouched boot, the screen Start led to from the title). So a take whose line pressed
    what the main line did up to its frame gets the capture's recipe, and any other the same
    recipe with its own line's presses. None when its line's presses aren't known: a report
    from before `lines` was kept, for a take on the line Start led to."""
    recipe = report.get("recipe") or {}
    main = recipe.get("inputs") or []
    line = take.get("line")
    known = report.get("lines") or {}
    if line in known:
        inputs = known[line]
    elif line == "boot":
        inputs = []
    elif line == "landing":
        return None
    else:
        inputs = main   # the main line, or a tape's loading screen caught on it
    frame = take["frame"]
    upto = lambda ins: {f: b for f, b in held({"inputs": ins}).items() if f <= frame}
    return recipe if upto(inputs) == upto(main) else dict(recipe, inputs=inputs)


# -- the parent ------------------------------------------------------------------

def capture(core: str | Path, rom: str | Path, out: str | Path, system: str | None = None,
            seconds: float = BOOT_SECONDS, at: list[int] | None = None,
            script: str | Path | None = None, walk: bool = False,
            memory_mb: int = MEMORY_MB, cpu_seconds: int = CPU_SECONDS,
            wall_seconds: float = WALL_SECONDS, timeline: str | Path | None = None,
            screens: str | Path | None = None, started=None, programs: str | Path | None = None) -> dict:
    """Run one dump in a child process and return its report. `programs` is the kept list of
    the programs DOS.dat names (lists.program_list), for a DOS game with several to choose
    among (dos.choose).

    The report always has `ok`; when it is false, `error` says why in a few
    words (crashed, cpu limit, killed, timed out, unreadable, no core, load,
    core, memory, bad report) and `detail` says more. `started`, when given,
    is handed the child process (supervise).
    """
    argv = [sys.executable, "-s", "-m", "picturedisc.run", "--core", str(Path(core).resolve()),
            "--rom", str(Path(rom).resolve()), "--out", str(Path(out).resolve()),
            "--seconds", str(seconds), "--memory", str(memory_mb), "--cpu", str(cpu_seconds)]
    if system:
        argv += ["--system", system]
    for f in at or []:
        argv += ["--at", str(f)]
    if script:
        argv += ["--script", str(Path(script).resolve())]
    if walk:
        argv += ["--walk"]
    if timeline:
        argv += ["--timeline", str(Path(timeline).resolve())]
    if screens:
        argv += ["--screens", str(Path(screens).resolve())]
    if programs:
        argv += ["--programs", str(Path(programs).resolve())]
    report = supervise(argv, wall_seconds, started)
    from .systems import SYSTEMS
    if at or not (walk or script) or not report.get("ok") or not SYSTEMS[report["system"]].twice:
        return report

    def replay(script_: dict, seconds_: float, frames_: list[int]) -> dict:
        with tempfile.TemporaryDirectory(prefix="picture-disc-again-") as tmp:
            path = Path(tmp) / "script.json"
            path.write_text(json.dumps(script_))
            return capture(core, rom, Path(tmp) / "frames", system, seconds_, frames_, path,
                           memory_mb=memory_mb, cpu_seconds=cpu_seconds, wall_seconds=wall_seconds,
                           started=started, programs=programs)
    return again(report, replay)


def again(first: dict, replay) -> dict:
    """A capture's walk or script run again from power-on in a fresh process, to see that its
    recipe gives its takes (systems.System.twice: VICE's states don't hold the random numbers
    it times keys by, so a take rendered from one may not be what a run from power-on gives).
    `replay(script, seconds, frames)` runs the recipe's options and inputs as a script and
    returns that run's report with the frames named. A kept take the second run gives
    otherwise stays, its facts marked `drifts`, and its recipe `may_drift` (design, settled
    after the C64 proof of concept: a frame that drifts is still published, marked).
    `again` in the report says how many agreed; the second run's CPU and wall time are
    added to the capture's."""
    kept = first.get("takes") or []
    if not first.get("ok") or not kept:
        return first
    recipe = first["recipe"]
    frames_ = sorted({t["frame"] for t in kept})
    script = {"options": recipe["options"], "inputs": recipe.get("inputs", []),
              "note": "the recipe again, to check its takes"}
    second = replay(script, frames_[-1] / first["av"]["fps"] + 1, frames_)
    first["cpu"]["total"] = round(first["cpu"]["total"] + ((second.get("cpu") or {}).get("total") or 0), 3)
    first["wall"] = round(first.get("wall", 0) + (second.get("wall") or 0), 3)
    if not second.get("ok"):
        first["again"] = {"ok": False, "error": second.get("error"), "detail": second.get("detail")}
        return first
    got = {f["frame"]: f["take"] for f in second["frames"]}
    drifted = {t["take"] for t in kept if got.get(t["frame"]) != t["take"]}
    for t in kept:
        if t["take"] in drifted:
            t["facts"]["drifts"] = True
    for f in first.get("frames", []):
        if "rank" in f and f["take"] in drifted:
            f["drifts"] = True
    first["again"] = {"ok": True, "frames": len(frames_), "agree": len(kept) - sum(t["take"] in drifted for t in kept),
                      "takes": len(kept)}
    if drifted:
        recipe["may_drift"] = True
        first["recipe_id"] = recipe_id(recipe)
    return first


def supervise(argv: list[str], wall_seconds: float = WALL_SECONDS, started=None) -> dict:
    """Run a child in a fresh temporary folder, kill it at `wall_seconds`, and turn
    however it ended into a report. The folder is removed whatever happens.

    With `started`, the child gets a session of its own, so a Ctrl-C at the terminal
    reaches only the caller, and `started(process)` is called once it is running: a
    batch stopping kills its children itself, and throws away what they report."""
    tmp = tempfile.mkdtemp(prefix="picture-disc-")
    env = dict(os.environ, PYTHONPATH=str(Path(__file__).resolve().parent.parent),
               PYTHONDONTWRITEBYTECODE="1")
    start = time.monotonic()
    try:
        p = subprocess.Popen(argv, cwd=tmp, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, start_new_session=started is not None)
        if started is not None:
            started(p)
        try:
            stdout, stderr = p.communicate(timeout=wall_seconds)
        except subprocess.TimeoutExpired:
            p.kill()
            _, err = p.communicate()
            return _failed("timed out", f"no report after {wall_seconds:g} s", err, start)
        except BaseException:  # as subprocess.run: never leave a child behind
            p.kill()
            p.wait()
            raise
        if p.returncode < 0:
            sig = -p.returncode
            name = signal.Signals(sig).name if sig in signal.Signals._value2member_map_ else str(sig)
            return _failed(FATAL.get(sig, "killed"), f"child ended by {name}", stderr, start)
        try:
            report = json.loads(stdout)
        except ValueError:
            return _failed("bad report", f"exit {p.returncode}, no JSON on stdout", stderr, start)
        if not isinstance(report, dict) or "ok" not in report:
            return _failed("bad report", "the report has no ok", stderr, start)
        report["wall"] = round(time.monotonic() - start, 3)
        return report
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def _failed(error: str, detail: str, stderr: bytes | None, start: float) -> dict:
    tail = (stderr or b"").decode(errors="replace")[-2000:]
    return {"ok": False, "error": error, "detail": detail, "stderr": tail,
            "wall": round(time.monotonic() - start, 3)}


# -- the child --------------------------------------------------------------------

def limit(memory_mb: int = MEMORY_MB, cpu_seconds: int = CPU_SECONDS) -> dict:
    """Drop this process to idle priority and cap it. Returns what took."""
    took = {}
    try:
        os.sched_setscheduler(0, os.SCHED_IDLE, os.sched_param(0))
        took["sched"] = "idle"
    except (AttributeError, OSError):
        took["sched"] = "normal"
    took["nice"] = os.nice(19 - os.nice(0))
    mem = memory_mb * 1024 * 1024
    resource.setrlimit(resource.RLIMIT_AS, (mem, mem))
    resource.setrlimit(resource.RLIMIT_CPU, (cpu_seconds, cpu_seconds + 5))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))  # no core dumps in the temporary folder
    took["memory_mb"], took["cpu_seconds"] = memory_mb, cpu_seconds
    return took


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="picturedisc.run", description=__doc__.split("\n")[0])
    ap.add_argument("--core", required=True)
    ap.add_argument("--rom", required=True)
    ap.add_argument("--out", required=True, help="folder for the PNGs")
    ap.add_argument("--system")
    ap.add_argument("--seconds", type=float, default=BOOT_SECONDS)
    ap.add_argument("--at", type=int, action="append", default=[],
                    help="frame number to write (repeatable); default the last frame")
    ap.add_argument("--memory", type=int, default=MEMORY_MB)
    ap.add_argument("--cpu", type=int, default=CPU_SECONDS)
    ap.add_argument("--script", help="a script file: options to pin and buttons to hold")
    ap.add_argument("--walk", action="store_true", help="press through intros and menus (walk.py)")
    ap.add_argument("--timeline", help="write what the pickers read and were told here (a test fixture)")
    ap.add_argument("--screens", help="known bad screens of this system (screens/<system>.tsv)")
    ap.add_argument("--programs", help="the programs DOS.dat names (lists/libretro-dos/DOS.tsv), to choose a start")
    args = ap.parse_args(argv)
    limits = limit(args.memory, args.cpu)
    # Cores print to stdout; keep it for the report and send theirs to stderr.
    out = os.fdopen(os.dup(1), "w")
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    try:
        report = boot(args)
        report["limits"] = limits
        code = 0
    except Exception as e:  # anything raised is this dump's failure, reported, not a crash
        report, code = {"ok": False, **_classify(e)}, 2
    report["host"] = HOST
    out.write(json.dumps(report))
    out.flush()
    return code


class NeverRan(Exception):
    """A system without a state from power-on (System.boot_state) whose game never got far
    enough for one: DOS Box Pure saves states only while a program runs, so a game that
    stops at once (no DPMI host, the wrong machine) leaves nothing to pick from. What the
    screen said is kept, when the system reads its own font."""

    def __init__(self, core, system):
        self.text = ""
        fr = core.frame
        if fr is not None and system.font == "dos":
            from . import dos, frames
            self.text = dos.text(None, fr.width, fr.height, frames.to_rgb(fr))
        last = next((l for l in (re.sub(r"[A-Z]:\\[^>]*>\S*$", "", l).strip()
                                 for l in reversed(self.text.splitlines())) if l), "")
        super().__init__("the game never ran long enough to save a state"
                         + (f"; the screen said: {last}" if last else ""))


def _classify(e: Exception) -> dict:
    from .core import CoreError
    from .dos import NoStart
    from .library import DumpError
    if isinstance(e, NeverRan):
        return {"error": "never ran", "detail": str(e), **({"text": e.text} if e.text else {})}
    if isinstance(e, NoStart):
        return {"error": "launch", "detail": str(e), "programs": e.programs}
    if isinstance(e, DumpError):
        return {"error": "unreadable", "detail": str(e)}
    if isinstance(e, MemoryError):
        return {"error": "memory", "detail": "out of memory under the limit"}
    if isinstance(e, CoreError):
        kind = "no core" if str(e).startswith("can't load core") else \
            "load" if "refused the game" in str(e) else "core"
        return {"error": kind, "detail": str(e)}
    return {"error": "core", "detail": f"{type(e).__name__}: {e}"}


LOOK = 120   # --timeline with --at: the pixel rules read every LOOK-th frame from SAMPLE on


class Trace:
    """What the pixel measures and rules make of a run's frames: `--timeline` with `--at`,
    for scripts/parity to hold the Rust build to value for value (its trace.rs). Every
    sample's measures, its signature's digest and how far it is from the sample before
    (takes.differ, takes.apart); every LOOK-th frame from SAMPLE on and every frame named,
    the pixel rules (take id, frames.text_page, frames.screen, frames.bars); at the same
    samples, the title's fixed part were it the title (takes.logo)."""

    def __init__(self, system, fps: float):
        self.system, self.fps = system, round(fps)
        self.palette: dict[int, int] = {}
        self.samples, self.widths, self.rows, self.looks = [], [], [], []

    def looks_at(self, f: int) -> bool:
        return f % LOOK == SAMPLE

    @staticmethod
    def digest(sig) -> str:
        return hashlib.sha256(struct.pack(f">{len(sig)}I", *sig)).hexdigest()[:16]

    def sample(self, f: int, m: dict, px: list[int], w: int, h: int) -> None:
        from array import array

        from . import takes
        sig = takes.signature(px, w, h, self.palette)
        last = self.samples[-1].sig if self.samples else array("I")
        self.rows.append([f, m["bg"], m["detail"], m["colours"], m["diff"], self.digest(sig),
                          takes.differ(sig, last), takes.apart(sig, last)])
        self.widths.append(len(range(takes.SIG // 2, w, takes.SIG)))
        self.samples.append(takes.Sample(f, m["bg"], m["detail"], m["colours"], m["diff"], sig))

    def look(self, f: int, px: list[int], w: int, h: int) -> None:
        from . import frames
        if self.system.greys:
            px = frames.snap_greys(px)
        glyphs, filled = frames.text_page(px, w, h)
        self.looks.append({"frame": f, "take": frames.take_id(w, h, px), "glyphs": glyphs, "filled": filled,
                           "screen": frames.screen(px, w, h), "bars": frames.bars(px, w, h, self.system.border)})

    def write(self, path) -> None:
        from . import takes
        logos = [[s.frame, takes.logo(self.samples, i, self.fps, self.widths[i])]
                 for i, s in enumerate(self.samples) if self.looks_at(s.frame)]
        Path(path).write_text(json.dumps({
            "every": SAMPLE, "fps": self.fps,
            "fields": ["frame", "bg", "detail", "colours", "diff", "sig", "differ", "apart"],
            "samples": self.rows, "palette": len(self.palette), "looks": self.looks, "logos": logos}) + "\n")


def boot(args) -> dict:
    from . import cores, frames, library, systems
    from .core import PIXEL_FORMATS, Core, CoreError, sha256

    cpu0 = time.process_time()
    dump = library.read(args.rom, args.system)
    system = dump.system
    if system is None:
        raise library.DumpError("no system for this file; name one")
    script = read_script(getattr(args, "script", None))
    pressed = held(script)
    launched = {}
    if dump.files is not None:  # a DOS game: what to start, in the zip the core gets
        from . import dos, lists
        named = lists.read_keys(args.programs) if getattr(args, "programs", None) else frozenset()
        zipped, start = dos.launch_files(dump.files, dump.name, script.get("start") if script else None,
                                         dos.dpmi_host(Path(args.core).parent), named)
        dump.data = b""   # the zip is written for the core below, a piece at a time (dos.write_dosz)
        dump.start, launched = start.recipe(), start.options
        dump.why = start.why
    options = dict(system.options, **launched, **(script["options"] if script else {}))
    walker = None
    started: list[list] = []  # the inputs a walk starts its dump with (Walk.boot)
    if getattr(args, "walk", False):
        from .walk import WALKS, Walker, disk_sides, looker
        if (script and script["inputs"]) or system.id not in WALKS:
            raise ValueError("a walk is for a system with moves, and its script only pins options")
        how = WALKS[system.id].boot and WALKS[system.id].boot(dump.name, dump.data)
        pins, started = how or ({}, [])
        pressed = held({"inputs": started})
        options = dict(system.options, **WALKS[system.id].options, **launched, **pins,
                       **(script["options"] if script else {}))
    here = Path.cwd()
    moment = calendar.timegm(time.strptime(system.clock, "%Y-%m-%d")) if system.clock else None
    if script and script.get("joystick") and not system.joystick:
        raise ValueError(f"a script's joystick is for DOS, not {system.name}")
    devices = {1: system.joystick} if script and script.get("joystick") else {}
    for fname, text in system.files.items():  # the system's own settings files (VICE's vicerc)
        (here / fname).write_text(text)
    core = Core(args.core, here, options, system.pads, system.wiring, clock=moment, devices=devices)
    name = content_name(system, dump.name)
    fullpath = None
    if dump.disks:
        name = fullpath = playlist(here, system, dump.disks, core.need_fullpath)
    elif core.need_fullpath:  # a copy in the temporary folder, never the library's file
        fullpath = here / name
        if dump.files is not None:   # a DOS game's zip, its CD images copied a piece at a time
            with open(fullpath, "wb") as f:
                dos.write_dosz(zipped, f)
        else:
            fullpath.write_bytes(dump.data)
    elif dump.files is not None:
        dump.data = dos.dosz(zipped)
    core.load(dump.data, str(name), fullpath)
    dump.size = fullpath.stat().st_size if fullpath is not None and dump.files is not None else len(dump.data)
    av = core.av_info()
    core.revive, core.reload = round(system.revive * av["fps"]), system.reload
    core.clock_rate = av["fps"]
    if walker is None and getattr(args, "walk", False):
        rules = WALKS[system.id].plugged() if core.devices else WALKS[system.id]
        walker = Walker(rules, av["fps"], look=looker(core), first=started,
                        disks=disk_sides(dump.disks) if dump.disks else ())
    total = max(1, round(args.seconds * av["fps"]))
    if not args.at:
        return picked(args, core, dump, system, script, walker, av, options, cpu0)
    wanted = sorted({f for f in args.at if 1 <= f <= total} or {total})
    check_at = max(1, total // 2)
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    samples, written = [], []
    previous = None
    state = None
    state_frame = None
    emu = 0.0
    trace = Trace(system, av["fps"]) if getattr(args, "timeline", None) else None
    for f in range(1, total + 1):
        t = time.process_time()
        core.run(1, pressed.get(f, frozenset()))
        emu += time.process_time() - t
        if f == check_at:
            try:
                state = core.save()
            except CoreError:
                state = None
        if core.frame is None:
            continue
        look = trace is not None and (f in wanted or trace.looks_at(f))
        if f % SAMPLE == 0 or f in wanted or f == check_at + STATE_CHECK or look:
            fr = core.frame
            every = frames.step(fr.width, system.halve)
            px = frames.to_rgb(fr) if every == 1 or f in wanted or f == check_at + STATE_CHECK or look else None
            if f % SAMPLE == 0:
                if every > 1:
                    inner, w, h = frames.to_rgb(fr, every), len(range(0, fr.width, every)), \
                        len(range(0, fr.height, every))
                else:
                    inner, w, h = frames.inner(px, fr.width, fr.height, system.inner)
                m, previous = frames.measures(inner, w, h, previous, system.cells)
                samples.append([f, m["bg"], m["detail"], m["colours"], m["diff"]])
                if trace is not None:
                    trace.sample(f, m, inner, w, h)
                if walker:
                    whole = None if px is None or inner is px else frames.grid(px, fr.width, fr.height)
                    for start, buttons, hold in walker.observe(f, previous, whole):
                        for g in range(start, start + hold):
                            pressed[g] = pressed.get(g, frozenset()) | frozenset(buttons.split("+"))
            if f == check_at + STATE_CHECK:
                state_frame = frames.take_id(fr.width, fr.height, px)
            if look:
                trace.look(f, px, fr.width, fr.height)
            if f in wanted:
                if system.greys:
                    px = frames.snap_greys(px)
                take = frames.take_id(fr.width, fr.height, px)
                data = frames.png(fr.width, fr.height, px, frames.credit(system.id, dump.sha1))
                (out / f"{take}.png").write_bytes(data)
                written.append({"frame": f, "take": take, "width": fr.width, "height": fr.height,
                                "colours": len(set(px)), "bytes": len(data), "file": f"{take}.png"})

    if trace is not None:
        trace.write(args.timeline)
    # A restored state must run to the same frame, or nothing found later can be made again.
    states = {"bytes": len(state) if state else 0, "repeats": None}
    if state and state_frame:
        states["repeats"] = state_repeats(core, state, pressed, check_at) == state_frame

    core_sha256 = sha256(args.core)
    recipe = {"runner": RUNNER, "core": Path(args.core).name.removesuffix("_libretro.so"),
              "core_version": core.version, "core_sha256": core_sha256,
              "core_commit": cores.commit(args.core, core_sha256),  # None: not built by build-cores
              **cores.recipe_patches(args.core, core_sha256),
              "options": core.options(), "policy": "walk" if walker else "script" if script else "boot",
              "policy_version": 1, "frames": total, "bios": None,
              **wiring(system, dump.name, dump.start, core.clock is not None, bool(core.devices), dump.disks)}
    if script:
        recipe["inputs"] = script["inputs"]
    if walker:
        recipe["inputs"] = walker.inputs
    fmt = PIXEL_FORMATS.get(core.format, str(core.format))
    missed = sorted(k for k, v in options.items() if core.option(k) != v)
    refused = sorted(core.refused)
    core.close()
    usage = resource.getrusage(resource.RUSAGE_SELF)
    return {
        "ok": True, "system": system.id, "sha1": dump.sha1, "name": dump.name, "bytes": dump.size,
        **({"start": dict(dump.start, why=dump.why)} if dump.start else {}),
        "core": {"name": core.name, "version": core.version, "pixel_format": fmt, "refused": refused,
                 "pins_missed": missed},
        "av": av, "recipe": recipe, "recipe_id": recipe_id(recipe),
        "timeline": {"every": SAMPLE, "fields": ["frame", "bg", "detail", "colours", "diff"],
                     "samples": samples},
        "frames": written, "state": states,
        **({"walk": {"ran": walker.ran, "stuck": walker.stuck, "presses": walker.log}} if walker else {}),
        "cpu": {"total": round(time.process_time() - cpu0, 3), "emulation": round(emu, 3)},
        "peak_mb": round(usage.ru_maxrss / 1024, 1),
    }


def playlist(here: Path, system, disks: list, fullpath: bool) -> Path:
    """Write a game's disks into the temporary folder, each under the name the core is
    told it has (content_name; a second disk of the same name gets its place in front),
    and an .m3u naming them in order, the first disk's name with .m3u: the core loads
    them all from it and swaps between them (core.Disks). CoreError for a core that
    takes its games from memory, which can't be handed several."""
    from .core import CoreError
    if not fullpath:
        raise CoreError("core takes one game from memory, not several disks")
    names: list[str] = []
    for i, d in enumerate(disks, 1):
        n = content_name(system, d.name)
        n = f"{i}-{n}" if n in names or n.lower().endswith(".m3u") else n
        (here / n).write_bytes(d.data)
        names.append(n)
    m3u = here / (Path(names[0]).stem + ".m3u")
    m3u.write_text("".join(n + "\n" for n in names))
    return m3u


def content_name(system, name: str) -> str:
    """The name the core is told the dump has: its own, or for a system with `plain_name`
    game.<its extension> (or its `content`, a DOS game's game.dosz), so a file renamed in a
    library gives the same frames (Fuse picks a 128K for a tape whose name says 128K)."""
    if not system.plain_name:
        return name
    return system.content or "game" + Path(name).suffix.lower()


def wiring(system, name: str, start: dict | None = None, clock: bool = False, joystick: bool = False,
           disks: list | None = None) -> dict:
    """What a recipe says beyond the core's options about how the game was run, for the
    systems that need it: the ports the pad answers on, the keys held with its buttons,
    the name the core saw, what a DOS game started, the day its clock was pinned to
    (`clock`, when the core took the pin), a joystick plugged in and the sha1s of a game's
    disks, when it has several (library.read_disks). Nothing for the others, so their
    recipes keep their ids."""
    out = {}
    if disks:
        out["disks"] = [d.sha1 for d in disks]
    if start is not None:
        out["start"] = start
    if clock and system.clock:
        out["clock"] = system.clock
    if joystick:
        out["joystick"] = True
    if system.pads != (0,):
        out["pads"] = list(system.pads)
    if system.wiring:
        out["wiring"] = {b: list(keys) for b, keys in sorted(system.wiring.items())}
    if system.plain_name:
        out["content_name"] = content_name(system, name)
    return out


def state_repeats(core, state: bytes, pressed: dict[int, frozenset[str]], check_at: int) -> str:
    """Restore the state saved after frame `check_at` and run STATE_CHECK frames on, holding
    what the run held on each of them (a script's buttons, the walker's presses): the take
    id of the frame it reaches, which must be the run's own at check_at + STATE_CHECK.
    Run with nothing held, a press inside the window made the two differ though the
    restore was fine (Thwaite and Nova with Start at frame 800, 2026-12-15)."""
    from . import frames
    core.restore(state)
    for f in range(check_at + 1, check_at + STATE_CHECK + 1):
        core.run(1, pressed.get(f, frozenset()))
    fr = core.frame
    return frames.take_id(fr.width, fr.height, frames.to_rgb(fr))


def read_screens(path: str | Path | None) -> list[tuple[str, str]]:
    """Known bad screens, screens/<system>.tsv: one per line, its coarse signature
    (frames.screen) and a name, tab-separated; # starts a comment."""
    if not path:
        return []
    out = []
    for line in Path(path).read_text().splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        sig, _, name = line.partition("\t")
        out.append((sig.strip(), name.strip() or "known screen"))
    return out


def picked(args, core, dump, system, script, walker, av, options, cpu0) -> dict:
    """Pick the takes by rule (pick.py) and write them, and the rejects reported, as PNGs."""
    from . import cores, frames, pick
    from .core import PIXEL_FORMATS, sha256
    from .walk import WALKS

    session = pick.Session(core, av["fps"], system, pick.pokes(system, bool(core.devices)))
    total = max(1, round(args.seconds * av["fps"]))
    screens = read_screens(getattr(args, "screens", None))
    first = system.id not in WALKS  # a computer's dump may open on a crack intro (probe.py)
    watch = None
    if system.tapes:
        from . import zx
        tape = zx.loading_screens(dump.name, dump.data)
        watch = zx.Watch(tape, total) if tape else None
    if walker is not None:
        line = pick.Line("walk", pressed=held({"inputs": walker.inputs}))  # what it started with (Walk.boot)
        result = pick.walked(session, line, total, walker, first=first, screens=screens, watch=watch)
        policy = "walk"
    elif script:
        line = pick.Line("script", pressed=held(script))
        result = pick.walked(session, line, total, presses=script["inputs"], first=first, screens=screens,
                             watch=watch)
        policy = "script"
    else:
        result = pick.pad(session, total, screens)
        policy = "play"
    lines = result["lines"]
    if not system.boot_state and not any(line.samples for line in lines.values()):
        e = NeverRan(core, system)
        core.close()  # DOSBox Pure's thread left running keeps the child from exiting
        raise e
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    written = []
    report_takes, report_rejects = [], []
    for kept, t in [(True, t) for t in result["takes"]] + [(False, t) for t in result["rejects"]]:
        r = session.pixels[(t["line"], t["frame"])]
        take = t["facts"]["take"]
        data = frames.png(r["width"], r["height"], r["pixels"], frames.credit(system.id, dump.sha1))
        (out / f"{take}.png").write_bytes(data)
        row = {"kind": t["kind"], "frame": t["frame"], "line": t["line"], "take": take,
               **({"rank": t["rank"]} if kept else {"reason": t["reason"], "reasons": t["reasons"]}),
               **{k: t[k] for k in ("how", "source", "score", "moving", "parts") if k in t},
               "facts": {k: v for k, v in t["facts"].items() if k not in ("take", "width", "height")}}
        (report_takes if kept else report_rejects).append(row)
        written.append({"kind": t["kind"], "frame": t["frame"], "line": t["line"], "take": take,
                        "width": r["width"], "height": r["height"], "colours": len(set(r["pixels"])),
                        "bytes": len(data), "file": f"{take}.png", "repeats": r["repeats"],
                        **({"rank": t["rank"]} if kept else {"reason": t["reason"]})})
    picks = {}
    for kind in ("title", "snap"):
        best = next((t for t in report_takes if t["kind"] == kind), None)
        picks[kind] = best and {k: v for k, v in best.items() if k not in ("kind", "facts", "rank")}
    title = result["title"]
    picks.update(found=title and {"line": result["title_line"], "frame": title["frame"], "how": title["how"]},
                 candidates=result["candidates"], ranked=result["ranked"], poked=result["poked"],
                 logo_cells=result["logo_cells"], **({"landing": result["landing"]} if "landing" in result else {}))
    if watch is not None:  # the tape's loading screens, and the frame that showed one
        picks["loading"] = {"screens": watch.count, "frame": watch.found}

    last = max(line.at for line in lines.values())
    core_sha256 = sha256(args.core)
    recipe = {"runner": RUNNER, "core": Path(args.core).name.removesuffix("_libretro.so"),
              "core_version": core.version, "core_sha256": core_sha256,
              "core_commit": cores.commit(args.core, core_sha256),
              **cores.recipe_patches(args.core, core_sha256),
              "options": core.options(), "policy": policy, "policy_version": 1, "frames": last,
              "bios": None, **wiring(system, dump.name, dump.start, core.clock is not None, bool(core.devices), dump.disks)}
    inputs = walker.inputs if walker is not None else script["inputs"] if script else \
        lines["played"].inputs()
    recipe["inputs"] = inputs
    # Every other line's presses from power-on, so a take on it can be made again (take_recipe):
    # the untouched boot's none, the screen Start led to's press from the title.
    own = "walk" if walker is not None else "script" if script else "played"
    others = {n: line.inputs() for n, line in lines.items() if n != own}
    fields = ["frame", "bg", "detail", "colours", "diff"]
    main = next(line for n, line in lines.items() if n not in pick.TITLE_LINES)
    timeline = {"every": SAMPLE, "fields": fields,
                "samples": [[s.frame, s.bg, s.detail, s.colours, s.diff] for s in main.samples]}
    if "played" in lines:
        timeline["played"] = {"from": lines["played"].start, "samples": [
            [s.frame, s.bg, s.detail, s.colours, s.diff] for s in lines["played"].samples]}
    if getattr(args, "timeline", None):
        Path(args.timeline).write_text(json.dumps(pick.fixture(session, result, policy, inputs, first)) + "\n")
    states = {"bytes": len(next(iter(main.states.values()), b"")),
              "repeats": all(w["repeats"] for w in written if "rank" in w) if written else None}
    fmt = PIXEL_FORMATS.get(core.format, str(core.format))
    missed = sorted(k for k, v in options.items() if core.option(k) != v)
    refused = sorted(core.refused)
    core.close()
    usage = resource.getrusage(resource.RUSAGE_SELF)
    return {
        "ok": True, "system": system.id, "sha1": dump.sha1, "name": dump.name, "bytes": dump.size,
        **({"start": dict(dump.start, why=dump.why)} if dump.start else {}),
        "core": {"name": core.name, "version": core.version, "pixel_format": fmt, "refused": refused,
                 "pins_missed": missed},
        "av": av, "recipe": recipe, "recipe_id": recipe_id(recipe), "lines": others, "timeline": timeline,
        "picks": picks, "takes": report_takes, "rejects": report_rejects, "frames": written, "state": states,
        **({"walk": {"ran": walker.ran, "stuck": walker.stuck, "presses": walker.log}} if walker else {}),
        "cpu": {"total": round(time.process_time() - cpu0, 3)},
        "peak_mb": round(usage.ru_maxrss / 1024, 1),
    }


if __name__ == "__main__":
    code = main()
    sys.stdout.flush()
    sys.stderr.flush()
    # Leave at once: a core's own thread still running (DOSBox Pure's, when a capture
    # failed before core.close) would keep the interpreter from exiting until the timeout.
    os._exit(code)
