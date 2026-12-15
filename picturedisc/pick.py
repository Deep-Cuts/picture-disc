"""Running a game to pick its title and a gameplay frame, by rule (design section 6).

The child (run.py) hands over a loaded core. A pad game is booted untouched
for 40 seconds with a state every second; the Start probe (probe.py) finds
the title; a second line of play branches from the title's state, presses
Start and plays 45 seconds by the reactive policy (play.py). A walk or a
script is one line with its own presses. Gameplay candidates come from the
attract demo (the untouched boot after the title) and from the lines with
input, where a candidate must also answer a poke (takes.py).

Nothing keeps frames: each line keeps its samples' measures and signatures
and a state a second, and the chosen frames are rendered again by
restoring the nearest state and running to them with the line's buttons.
A rendered frame whose signature isn't the sample's is reported (`repeats`
false); rejecting it as `unstable` is phase 4.

Every answer the core gave the pickers (probes, pokes, effects) goes into
`record`, which `--timeline` writes out, so tests can replay the decisions
from a fixture without a core.
"""

from __future__ import annotations

from . import frames, probe, takes
from .core import CoreError
from .play import PLAY_SECONDS, Policy
from .run import SAMPLE


class Line:
    """One line of play from power-on: the buttons on each frame, its own samples (after
    `start`), and the states saved on it (a parent's up to `start` included)."""

    def __init__(self, name: str, start: int = 0, pressed: dict | None = None,
                 states: dict | None = None, prev=None):
        self.name = name
        self.start = start
        self.at = start
        self.pressed: dict[int, frozenset[str]] = dict(pressed or {})
        self.states: dict[int, bytes] = dict(states or {})
        self.grids: dict[int, list] = {}
        self.prev = prev
        self.samples: list[takes.Sample] = []
        self.index: dict[int, int] = {}

    def press(self, frame: int, buttons: str, hold: int) -> None:
        for g in range(frame, frame + hold):
            self.pressed[g] = self.pressed.get(g, frozenset()) | frozenset(buttons.split("+"))

    def inputs(self) -> list[list]:
        """The buttons as script inputs, [frame, button, hold], one per button and run."""
        out = []
        for b in sorted({b for v in self.pressed.values() for b in v}):
            frames_ = sorted(f for f, v in self.pressed.items() if b in v)
            first = last = frames_[0]
            for f in frames_[1:] + [None]:
                if f is not None and f == last + 1:
                    last = f
                    continue
                out.append([first, b, last - first + 1])
                if f is not None:
                    first = last = f
        return sorted(out)


class Session:
    def __init__(self, core, fps: float, system):
        self.core = core
        self.fps = round(fps)
        self.every = SAMPLE * max(1, round(fps / SAMPLE))  # state frames: on a sample, about a second apart
        self.system = system
        self.record = {"probes": {}, "pokes": {}, "effects": {}}
        self.size = None
        self.palette: dict[int, int] = {}   # colour -> its number in signatures

    # -- running -----------------------------------------------------------------

    def _run(self, frames_: int, pressed: frozenset = frozenset()) -> None:
        self.core.run(frames_, pressed)

    def _restore(self, line: Line, before: int) -> int:
        """Restore the latest state of `line` at or before `before`; returns its frame."""
        t = max((f for f in line.states if f <= before), default=None)
        if t is None:
            raise CoreError(f"no state on {line.name} before frame {before}")
        self.core.restore(line.states[t])
        return t

    def goto(self, line: Line, frame: int) -> None:
        """Put the core on `line` just after running `frame` (from a state before it)."""
        t = self._restore(line, frame - 1)
        for f in range(t + 1, frame + 1):
            self._run(1, line.pressed.get(f, frozenset()))

    def _screen(self):
        fr = self.core.frame
        px = frames.to_rgb(fr)
        self.size = (fr.width, fr.height)
        return fr, px

    def extend(self, line: Line, upto: int, observer=None) -> None:
        """Run `line` on to frame `upto`, sampling every SAMPLE frames and saving a state
        every `every` (and one at power-on). `observer.observe(frame, grid)` may add presses
        from the next frame."""
        if line.at == 0 and 0 not in line.states:
            try:
                line.states[0] = self.core.save()
            except CoreError:
                pass
        for f in range(line.at + 1, upto + 1):
            self._run(1, line.pressed.get(f, frozenset()))
            if f % SAMPLE == 0 and self.core.frame is not None:
                fr, px = self._screen()
                m, grid = frames.measures(px, fr.width, fr.height, line.prev)
                line.prev = grid
                line.index[f] = len(line.samples)
                line.samples.append(takes.Sample(f, m["bg"], m["detail"], m["colours"], m["diff"],
                                                 takes.signature(px, fr.width, fr.height, self.palette)))
                if observer is not None:
                    for start, buttons, hold in observer.observe(f, grid):
                        line.press(start, buttons, hold)
            if f % self.every == 0:
                try:
                    line.states[f] = self.core.save()
                    line.grids[f] = line.prev
                except CoreError:
                    pass
        line.at = upto

    def fork(self, line: Line, at: int, name: str) -> Line:
        """A new line that shares `line`'s first `at` frames (a state frame) and goes on from there."""
        new = Line(name, at, {f: b for f, b in line.pressed.items() if f <= at},
                   {f: s for f, s in line.states.items() if f <= at}, line.grids.get(at))
        new.grids = {f: g for f, g in line.grids.items() if f <= at}
        self.core.restore(line.states[at])
        return new

    # -- the answers the pickers ask for ----------------------------------------------

    def probe(self, boot: Line, t: int) -> tuple[int, ...]:
        """The screen PRESS + AFTER frames on from state t with Start held for PRESS."""
        self.core.restore(boot.states[t])
        self._run(probe.PRESS, frozenset({"start"}))
        self._run(probe.AFTER)
        _, px = self._screen()
        sig = takes.signature(px, *self.size, self.palette)
        self.record["probes"][t] = sig
        return sig

    def poke(self, line: Line, i: int) -> bool:
        """Whether the game answers the pad at sample i: from the state a second or more
        before it, hold Right up to its frame, then Left from the same state; the two
        frames differ, in any pixel (a crosshair is a few pixels). Titles, story pages,
        cutscenes and a paused game run the same either way."""
        s = line.samples[i].frame
        try:
            t = self._restore(line, s - self.fps)
        except CoreError:
            return self._keep("pokes", line, s, False)
        self._run(s - t, frozenset({"right"}))
        right = self.core.frame.data
        self.core.restore(line.states[t])
        self._run(s - t, frozenset({"left"}))
        return self._keep("pokes", line, s, self.core.frame.data != right)

    def effect(self, line: Line, press: list) -> float | None:
        """How far the screen a little after `press` is from the screen with nothing
        pressed from the press on (probe.AFTER frames after letting go, on a sample)."""
        p, hold = press[0], press[2]
        j = -(-(p + hold + probe.AFTER) // SAMPLE) * SAMPLE
        if j not in line.index:
            return self._keep("effects", line, p, None)
        t = self._restore(line, p - 1)
        for f in range(t + 1, p):
            self._run(1, line.pressed.get(f, frozenset()))
        self._run(j - p + 1)
        _, px = self._screen()
        value = takes.differ(takes.signature(px, *self.size, self.palette), line.samples[line.index[j]].sig)
        return self._keep("effects", line, p, round(value, 4))

    def _keep(self, kind: str, line: Line, frame: int, value):
        self.record[kind].setdefault(line.name, {})[frame] = value
        return value

    def render(self, line: Line, frame: int) -> dict:
        """The frame again, as a take: PNG bytes, id, and whether it matched its sample."""
        self.goto(line, frame)
        fr, px = self._screen()
        repeats = takes.signature(px, fr.width, fr.height, self.palette) == line.samples[line.index[frame]].sig
        if self.system.greys:
            px = frames.snap_greys(px)
        return {"width": fr.width, "height": fr.height, "pixels": px, "repeats": repeats}


def choose(ranked: list[takes.Candidate], fps: int, poke) -> tuple[takes.Candidate | None, list]:
    """The best candidate that passes: on the boot line (an attract demo) as it is, on a
    line with input only once it answers a poke (`poke(line, index)`). A failed poke rules
    out the candidates within a second of it (the same screen, most likely); at most
    takes.POKES pokes."""
    tried, failed = [], []
    for c in ranked:
        if c.line == "boot":
            return c, tried
        if any(c.line == line and abs(c.frame - f) <= fps for line, f in failed):
            continue
        if len(tried) >= takes.POKES:
            break
        ok = poke(c.line, c.index)
        tried.append({"line": c.line, "frame": c.frame, "score": c.score, "answers": ok})
        if ok:
            return c, tried
        failed.append((c.line, c.frame))
    return None, tried


def gameplay(lines: dict[str, list[takes.Sample]], fps: int, title: dict | None, title_line: str,
             after: dict[str, int], poke) -> dict:
    """The gameplay pick, given the title: candidates on every line, ranked, then poked."""
    samples = lines[title_line]
    tsample = samples[title["index"]] if title else None
    cells = takes.logo(samples, title["index"], fps) if title else []
    ranked = takes.candidates(tsample, cells, lines, fps, after)
    snap, tried = choose(ranked, fps, poke)
    return {"title": title, "title_line": title_line if title else None,
            "logo_cells": len(cells), "candidates": len(ranked),
            "ranked": [{"line": c.line, "frame": c.frame, "score": c.score, "moving": c.moving,
                        "parts": c.parts} for c in ranked[:8]],
            "snap": snap, "poked": tried}


def decide_pad(boot: list[takes.Sample], states: list[int], fps: int, probe_at, play_from) -> dict:
    """A pad game's picks. `probe_at(t)` answers the Start probe; `play_from(t)` plays from
    state t and returns the played line's samples and a poke for any line."""
    title = probe.pad_title(boot, states, fps, probe_at)
    branch = title["state"] if title else states[-1]
    played, poke = play_from(branch)
    lines = {"boot": boot, "played": played}
    result = gameplay(lines, fps, title, "boot", {"boot": title["frame"] if title else boot[-1].frame,
                                                  "played": branch + probe.PRESS}, poke)
    result["branch"] = branch
    return result


def decide_line(name: str, samples: list[takes.Sample], presses: list[list], fps: int, first: bool,
                poke, effect) -> dict:
    """The picks on a line with its own presses (a walk or a script)."""
    play = probe.first_play(samples, presses, fps, lambda i: poke(name, i))
    title = probe.title_from_presses(samples, presses, fps, play, effect, first)
    after = samples[play].frame - 1 if play is not None else title["frame"] if title else 0
    result = gameplay({name: samples}, fps, title, name, {name: after}, poke)
    result["play"] = samples[play].frame if play is not None else None
    return result


def pad(session: Session, boot_frames: int) -> dict:
    """Probe, play and pick for a pad game booted untouched."""
    fps = session.fps
    boot = Line("boot")
    session.extend(boot, boot_frames)
    lines = {"boot": boot}

    def play_from(branch: int):
        played = session.fork(boot, branch, "played")
        played.press(branch + 1, "start", probe.PRESS)
        session.extend(played, branch + PLAY_SECONDS * fps, Policy(fps, branch + probe.PRESS + 1, SAMPLE))
        lines["played"] = played
        return played.samples, lambda name, i: session.poke(lines[name], i)

    result = decide_pad(boot.samples, sorted(boot.states), fps, lambda t: session.probe(boot, t), play_from)
    result["lines"] = lines
    return result


def walked(session: Session, line: Line, upto: int, observer=None, presses=None,
           first: bool = True) -> dict:
    """Pick for a line with its own presses: a walk (observer) or a script."""
    session.extend(line, upto, observer)
    presses = presses if presses is not None else observer.inputs
    result = decide_line(line.name, line.samples, presses, session.fps, first,
                         lambda name, i: session.poke(line, i), lambda p: session.effect(line, p))
    result["lines"] = {line.name: line}
    return result


# -- fixtures ------------------------------------------------------------------------

def fixture(session: Session, result: dict, policy: str, inputs: list, first: bool) -> dict:
    """What the pickers read and what the core told them (`--timeline`): a test fixture,
    which `replay` decides again with no core."""
    lines = result["lines"]
    probes = session.record["probes"]
    title, snap = result["title"], result["snap"]
    return {
        "system": session.system.id, "fps": session.fps, "policy": policy, "first": first,
        "inputs": inputs,
        "lines": {n: {"start": l.start, "states": sorted(l.states), "samples": takes.pack(l.samples)}
                  for n, l in lines.items()},
        "probes": takes.pack([takes.Sample(t, 0, 0, 0, 0, probes[t]) for t in sorted(probes)]),
        "pokes": {n: {str(f): v for f, v in d.items()} for n, d in session.record["pokes"].items()},
        "effects": {n: {str(f): v for f, v in d.items()} for n, d in session.record["effects"].items()},
        "picked": picked(result),
    }


def picked(result: dict) -> dict:
    """The decisions in a result, as plain data."""
    title, snap = result["title"], result["snap"]
    return {"title": title and {"line": result["title_line"], "frame": title["frame"], "how": title["how"]},
            "snap": snap and {"line": snap.line, "frame": snap.frame}}


def replay(data: dict) -> dict:
    """Decide again from a fixture: the same code as a capture, the core's answers read
    back from what it said then. An answer the fixture lacks raises KeyError: the
    decisions asked the core something new."""
    fps = data["fps"]
    lines = {n: takes.unpack(l["samples"]) for n, l in data["lines"].items()}
    probes = {s.frame: s.sig for s in takes.unpack(data["probes"])}

    def poke(name, i):
        return data["pokes"][name][str(lines[name][i].frame)]

    if data["policy"] == "play":
        boot = lines["boot"]
        start = data["lines"]["played"]["start"]

        def play_from(branch):
            if branch != start:
                raise KeyError(f"played from {start} then, {branch} now")
            return lines["played"], poke
        return decide_pad(boot, data["lines"]["boot"]["states"], fps, lambda t: probes[t], play_from)
    name = next(iter(lines))
    return decide_line(name, lines[name], data["inputs"], fps, data["first"], poke,
                       lambda p: data["effects"][name][str(p[0])])
