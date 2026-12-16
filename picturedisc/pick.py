"""Running a game to pick its takes, by rule (design sections 6 and 7).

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
`Walk` goes down the candidates best first and keeps up to two titles and
four gameplay takes, by the rules (takes.judge) and the variety rule; a
rendered frame whose signature isn't its sample's is turned down as
`unstable`. Titles come from the probe, the screen Start leads to (`land`)
and the still fallback, and on a Spectrum tape from its loading screen
(zx.Watch, caught on its own line, `catch`).

Every answer the core gave the pickers (probes, pokes, effects, looks) goes into
`record`, which `--timeline` writes out, so tests can replay the decisions
from a fixture without a core.
"""

from __future__ import annotations

from array import array

from . import frames, probe, takes
from .core import CoreError
from .play import PLAY_SECONDS, Policy
from .run import SAMPLE

DIRECTIONS = frozenset({"up", "down", "left", "right"})
TAP = 6   # frames a key is tapped for, against holding it (Session.poke on number keys)


def numbers(buttons: str) -> bool:
    """Whether a poke's buttons are number keys (a Spectrum's cursor or Sinclair joystick),
    which a menu reads as its choices."""
    return any(b.startswith("k:") and b[2:].isdigit() for b in buttons.split("+"))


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
        self.record = {"probes": {}, "pokes": {}, "effects": {}, "looks": {}}
        self.size = None
        self.palette: dict[int, int] = {}   # colour -> its number in signatures
        self.pixels: dict[tuple[str, int], dict] = {}   # what `look` rendered, for writing PNGs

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

    def _screen(self, whole: bool = False):
        """The frame as pixels: what the measures and signatures read (the screen inside
        the border, on a system with `inner`; every second pixel of a frame `halve` wide),
        all of it (None for a halved frame unless `whole`), and the core's frame."""
        fr = self.core.frame
        every = frames.step(fr.width, self.system.halve)
        if every > 1:
            px = frames.to_rgb(fr, every)
            full = frames.to_rgb(fr) if whole else None
            self.size = (len(range(0, fr.width, every)), len(range(0, fr.height, every)))
            return px, full, fr
        full = frames.to_rgb(fr)
        px, w, h = frames.inner(full, fr.width, fr.height, self.system.inner)
        self.size = (w, h)
        return px, full, fr

    def sig_width(self) -> int | None:
        """How many cells across a signature is."""
        return len(range(takes.SIG // 2, self.size[0], takes.SIG)) if self.size else None

    def _whole(self, px, full, fr):
        """The grid of the whole frame, border and all, when the measures read less of it."""
        return None if full is None or px is full else frames.grid(full, fr.width, fr.height)

    def extend(self, line: Line, upto: int, observer=None, watch=None) -> None:
        """Run `line` on to frame `upto`, sampling every SAMPLE frames and saving a state
        every `every` (and one at power-on). `observer.observe(frame, grid, whole)` may add
        presses from the next frame (`whole` is the whole frame's grid when the measures read
        less of it, else None). `watch.seen(frame, core frame)` is shown every frame before the
        line's first press (zx.Watch looking for a loading screen)."""
        if line.at == 0 and 0 not in line.states and self.system.boot_state:
            try:
                line.states[0] = self.core.save()
            except CoreError:
                pass
        first = min(line.pressed, default=None)
        for f in range(line.at + 1, upto + 1):
            self._run(1, line.pressed.get(f, frozenset()))
            if watch is not None and (first is None or f < first):
                watch.seen(f, self.core.frame, self._save)
            # Without a state from power-on (System.boot_state), samples wait for the first
            # state: a frame before it can't be made again.
            if f % SAMPLE == 0 and self.core.frame is not None and (line.states or self.system.boot_state):
                px, full, fr = self._screen()
                m, grid = frames.measures(px, *self.size, line.prev, self.system.cells)
                line.prev = grid
                line.index[f] = len(line.samples)
                line.samples.append(takes.Sample(f, m["bg"], m["detail"], m["colours"], m["diff"],
                                                 takes.signature(px, *self.size, self.palette)))
                if observer is not None:
                    for start, buttons, hold in observer.observe(f, grid, self._whole(px, full, fr)):
                        line.press(start, buttons, hold)
                        first = start if first is None else min(first, start)
            if f % self.every == 0:
                try:
                    line.states[f] = self.core.save()
                    line.grids[f] = line.prev
                except CoreError:
                    pass
        line.at = upto

    def _save(self) -> bytes | None:
        try:
            return self.core.save()
        except CoreError:
            return None

    def catch(self, line: Line, frame: int, name: str, state: bytes | None = None) -> Line:
        """A line that shares `line`'s frames up to `frame` and has one sample, on `frame`,
        which need not be a sample frame: the moment a loading screen showed (zx.Watch).
        `state` is the core's state the frame before, when the line has none close enough
        (Fuse's from a tape still loading don't restore)."""
        if state is not None:
            t, states = frame - 1, {frame - 1: state}
        else:
            t = max(f for f in line.states if f < frame)
            states = {f: s for f, s in line.states.items() if f <= t}
        new = Line(name, t, {f: b for f, b in line.pressed.items() if f <= frame}, states)
        self.core.restore(new.states[t])
        for f in range(t + 1, frame + 1):
            self._run(1, new.pressed.get(f, frozenset()))
        px, _, _ = self._screen()
        m, new.prev = frames.measures(px, *self.size, cell=self.system.cells)
        new.index[frame] = 0
        new.samples.append(takes.Sample(frame, m["bg"], m["detail"], m["colours"], m["diff"],
                                        takes.signature(px, *self.size, self.palette)))
        new.at = frame
        return new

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
        px, _, _ = self._screen()
        sig = takes.signature(px, *self.size, self.palette)
        self.record["probes"][t] = sig
        return sig

    def poke(self, line: Line, i: int) -> bool:
        """Whether the game answers the pad at sample i: from the state a second or more
        before it, hold Right up to its frame, then Left from the same state; the two
        frames differ, in any pixel (a crosshair is a few pixels). Titles, story pages,
        cutscenes and a paused game run the same either way. A system may name more pairs
        to try when one doesn't differ (System.pokes: a snake ignores the way it is going
        and the way back; a Spectrum game may read only its cursor or Sinclair joystick),
        and may keep the line's own presses other than the directions on the way
        (System.poke_presses: the key that left a menu a moment before). A pair of number
        keys answers only when holding the key goes further than tapping it, and neither
        key, held or tapped, takes the screen probe.LEFT or more from where pressing nothing
        leaves it: a menu reads number keys as its choices (Snake's skill levels, One-Way's
        1 Start and 2 Continue), and a choice goes the same way tapped or held, or to
        another screen, while play goes on for as long as a key is held, on the same screen.
        The machine's own screen answering (a DOS question printing the arrow keys, BASIC's
        prompt typing P or O) isn't play either (`_words`)."""
        s = line.samples[i].frame
        try:
            t = self._restore(line, s - self.fps)
        except CoreError:
            return self._keep("pokes", line, s, False)
        own = {}
        if self.system.poke_presses:
            own = {f: b - DIRECTIONS for f, b in line.pressed.items() if t < f <= s}
        for k, (one, other) in enumerate(self.system.pokes):
            screens, sigs = [], []
            for held in (one, other):
                if k or screens:
                    self.core.restore(line.states[t])
                for f in range(t + 1, s + 1):
                    self._run(1, own.get(f, frozenset()) | frozenset(held.split("+")))
                screens.append(self.core.frame.data)
                if numbers(one):
                    sigs.append(self._sig())
            if screens[0] == screens[1]:
                continue
            words = self._words()
            if numbers(one):
                tapped = self._from(line, t, s, own, one, TAP)
                nothing = self._from(line, t, s, own)
                if takes.differ(tapped, sigs[0]) == 0 or \
                        any(takes.differ(sig, nothing) >= probe.LEFT for sig in (*sigs, tapped)):
                    continue  # a menu's choice: it went the same way tapped or held, or to another screen
            return self._keep("pokes", line, s, not words)
        return self._keep("pokes", line, s, False)

    def _sig(self):
        px, _, _ = self._screen()
        return takes.signature(px, *self.size, self.palette)

    def _from(self, line: Line, t: int, s: int, own: dict, keys: str = "", tap: int = 0):
        """The signature at frame s from state t with the line's `own` presses and `keys`
        held for the first `tap` frames (none: nothing more held)."""
        self.core.restore(line.states[t])
        extra = frozenset(keys.split("+")) if keys else frozenset()
        for f in range(t + 1, s + 1):
            self._run(1, own.get(f, frozenset()) | (extra if f <= t + tap else frozenset()))
        return self._sig()

    def _words(self) -> bool:
        """Whether the screen is a page of words in the machine's own font, on a system that
        reads one: on DOS a setup question or an error, which answers the arrow keys by
        printing them; on the Spectrum BASIC's own screen (zx.basic_screen), whose prompt
        types the keys a poke holds (3D Dungeon's listing, 2026-12-16). Neither is play."""
        fr = self.core.frame
        if self.system.font == "rom":
            from .zx import basic_screen, rom_text
            px = frames.to_rgb(fr)
            return basic_screen(px, *rom_text(px, fr.width, fr.height))
        if self.system.font != "dos":
            return False
        from .dos import letters
        glyphs, filled = letters(frames.to_rgb(fr), fr.width, fr.height)
        return takes.is_text({"glyphs": glyphs, "filled": filled})

    def effect(self, line: Line, press: list) -> float | None:
        """How far the screen a little after `press` is from the screen with nothing
        pressed from the press on (probe.AFTER frames after letting go, or the system's
        `settle`, on a sample)."""
        p, hold = press[0], press[2]
        after = round(self.system.settle * self.fps) if self.system.settle else probe.AFTER
        j = -(-(p + hold + after) // SAMPLE) * SAMPLE
        if j not in line.index:
            return self._keep("effects", line, p, None)
        t = self._restore(line, p - 1)
        for f in range(t + 1, p):
            self._run(1, line.pressed.get(f, frozenset()))
        self._run(j - p + 1)
        px, _, _ = self._screen()
        value = takes.differ(takes.signature(px, *self.size, self.palette), line.samples[line.index[j]].sig)
        return self._keep("effects", line, p, round(value, 4))

    def _keep(self, kind: str, line: Line, frame: int, value):
        self.record[kind].setdefault(line.name, {})[frame] = value
        return value

    def land(self, boot: Line, t: int) -> Line:
        """The screen Start leads to from the title: a line from state t with Start held
        for probe.PRESS frames, then nothing, run probe.AFTER frames and a second more (so a
        poke there starts after Start is let go). Thwaite's "Press Start Button" page leads
        to its logo menu, the better title."""
        line = self.fork(boot, t, "landing")
        line.press(t + 1, "start", probe.PRESS)
        self.extend(line, t + probe.PRESS + probe.AFTER + self.fps)
        return line

    def look(self, line: Line, frame: int) -> dict:
        """Render a frame as a take and measure what the pixel rules read: its id, whether
        it rendered the same as its sample (`repeats`), its glyph cells (frames.text_page)
        and its coarse signature (frames.screen). The pixels are kept for writing."""
        key = (line.name, frame)
        if key not in self.pixels:  # kept as 32-bit words: a Python int list is ten times the size
            r = self.render(line, frame)
            self.pixels[key] = dict(r, pixels=array("I", r["pixels"]))
        r = self.pixels[key]
        px, w, h = r["pixels"], r["width"], r["height"]
        machine = False
        if self.system.font == "rom":
            from .zx import basic_screen, rom_text
            glyphs, filled = rom_text(px, w, h)
            machine = basic_screen(px, glyphs, filled)
        elif self.system.font == "dos":
            from .dos import letters
            glyphs, filled = letters(px, w, h)
        else:
            glyphs, filled = frames.text_page(px, w, h)
        facts = {"take": frames.take_id(w, h, px), "width": w, "height": h, "repeats": r["repeats"],
                 "glyphs": glyphs, "filled": filled, "screen": frames.screen(px, w, h),
                 **({"machine": True} if machine else {})}
        return self._keep("looks", line, frame, facts)

    def render(self, line: Line, frame: int) -> dict:
        """The frame again, as a take: PNG bytes, id, and whether it matched its sample."""
        self.goto(line, frame)
        px, full, fr = self._screen(whole=True)
        repeats = takes.signature(px, *self.size, self.palette) == line.samples[line.index[frame]].sig
        if self.system.greys:
            full = frames.snap_greys(full)
        return {"width": fr.width, "height": fr.height, "pixels": full, "repeats": repeats}


def choose(ranked: list[takes.Candidate], fps: int, poke) -> tuple[takes.Candidate | None, list]:
    """The best candidate that passes: on the boot line (an attract demo) as it is, on a
    line with input only once it answers a poke (`poke(line, index)`). A failed poke rules
    out the candidates within a second of it (the same screen, most likely); at most
    takes.POKES pokes. Phase 3's one pick; `Walk` keeps several."""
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


def source(line: str) -> str:
    """Where a gameplay take came from: the attract demo (the untouched boot) or play."""
    return "attract" if line == "boot" else "played"


class Walk:
    """Down the candidates best first, keeping takes by the rules and the variety rule
    (design section 7) and reporting the best of what the rules turned down.

    `lines` gives each line's samples, `poke(line, index)` whether a frame answers the
    pad, `look(line, frame)` a rendered take's facts (Session.look), `screens` the known
    bad screens."""

    def __init__(self, lines: dict[str, list[takes.Sample]], fps: int, poke, look, screens=()):
        self.lines, self.fps, self.poke, self.look, self.screens = lines, fps, poke, look, screens
        self.kept: dict[str, list[dict]] = {"title": [], "snap": []}
        self.rejects: list[dict] = []
        self.tried: list[dict] = []
        self.failed: list[tuple[str, int]] = []
        self.looked: dict[tuple[str, str], int] = {}   # renders spent on rejects, by kind and reason

    def sig(self, t: dict):
        return self.lines[t["line"]][t["index"]].sig

    def close(self, a: dict, b: dict) -> bool:
        """Too like each other to keep both: under VARIETY apart (takes.apart), or under GAP
        seconds apart on one line."""
        if a["line"] == b["line"] and abs(a["frame"] - b["frame"]) < takes.GAP * self.fps:
            return True
        return takes.apart(self.sig(a), self.sig(b)) < takes.VARIETY

    def reject(self, t: dict, reasons: list[str]) -> None:
        """Report a turned-down take, at most REJECTS of each kind and reason, none close
        to one reported already."""
        same = [r for r in self.rejects if r["kind"] == t["kind"]]
        if sum(r["reason"] == reasons[0] for r in same) >= takes.REJECTS or any(self.close(t, r) for r in same):
            return
        if "take" not in t["facts"]:
            tries = self.looked.get((t["kind"], reasons[0]), 0)
            if tries >= 2 * takes.REJECTS:
                return  # renders spent on this reason; the rest are likely the same pictures
            self.looked[(t["kind"], reasons[0])] = tries + 1
            t["facts"].update(self.look(t["line"], t["frame"]))
            extra = [r for r in takes.judge(t["facts"], t["kind"], self.screens) if r not in reasons]
            reasons = reasons + extra
        if t["facts"]["take"] in self.ids():
            return  # the very picture is in the report already (a still puzzle's next frame)
        self.rejects.append(dict(t, reason=reasons[0], reasons=reasons))

    def ids(self, kept_only: bool = False) -> set[str]:
        out = {t["facts"]["take"] for kind in self.kept.values() for t in kind}
        return out if kept_only else out | {r["facts"]["take"] for r in self.rejects}

    def answers(self, t: dict) -> bool | None:
        """Poke a frame on a line with input; None when it can't be tried (out of pokes, or
        within a second of a failed poke)."""
        if any(t["line"] == line and abs(t["frame"] - f) <= self.fps for line, f in self.failed):
            return None
        if len(self.tried) >= takes.POKES:
            return None
        ok = self.poke(t["line"], t["index"])
        self.tried.append({"line": t["line"], "frame": t["frame"], "score": t["score"], "answers": ok})
        if not ok:
            self.failed.append((t["line"], t["frame"]))
        return ok

    def consider(self, t: dict) -> None:
        if t["line"] != "boot":   # an attract demo is taken as it is: no input made it
            ok = self.answers(t)
            if ok is None:
                return
            t["facts"]["answers"] = ok
            if not ok:
                self.reject(t, ["story"])
                return
        t["facts"].update(self.look(t["line"], t["frame"]))
        reasons = takes.judge(t["facts"], "snap", self.screens)
        if reasons:
            self.reject(t, reasons)
        else:
            self.kept["snap"].append(t)

    def snaps(self, judged: list[takes.Candidate]) -> None:
        """Up to SNAPS gameplay takes, best score first: no two close (VARIETY, GAP), and
        no more than PER_SOURCE from one source while the other has candidates left."""
        def take(c):
            return {"kind": "snap", "line": c.line, "index": c.index, "frame": c.frame, "score": c.score,
                    "moving": c.moving, "parts": c.parts, "facts": dict(c.facts), "source": source(c.line)}
        left = {"attract": 0, "played": 0}
        for c in judged:
            if not c.reasons:
                left[source(c.line)] += 1
        kept = self.kept["snap"]
        deferred = []
        for c in judged:
            if len(kept) >= takes.SNAPS:
                break
            t = take(c)
            if c.reasons:
                self.reject(t, list(c.reasons))
                continue
            left[t["source"]] -= 1
            if any(self.close(t, k) for k in kept):
                self.reject(t, ["duplicate"])
                continue
            other = "played" if t["source"] == "attract" else "attract"
            if sum(k["source"] == t["source"] for k in kept) >= takes.PER_SOURCE and left[other] > 0:
                deferred.append(t)
                continue
            self.consider(t)
        for t in deferred:
            if len(kept) >= takes.SNAPS:
                break
            if any(self.close(t, k) for k in kept):
                self.reject(t, ["duplicate"])
                continue
            self.consider(t)

    def titles(self, found: list[dict]) -> None:
        """Up to TITLES titles from `found` ({line, index, how}, best first: the probe's or
        the presses' pick, the screen Start leads to, the still fallback's). A page of text
        is a title only when no other title passes, and then only one."""
        passed = []
        for f in found:
            s = self.lines[f["line"]][f["index"]]
            t = {"kind": "title", "line": f["line"], "index": f["index"], "frame": s.frame, "how": f["how"],
                 "facts": {"bg": s.bg, "detail": s.detail, "colours": s.colours, "diff": s.diff}}
            if any(self.close(t, k) for k in passed):
                self.reject(t, ["duplicate"])
                continue
            t["facts"].update(self.look(t["line"], t["frame"]))
            reasons = takes.judge(dict(t["facts"], alone=True), "title", self.screens)
            if reasons:
                self.reject(t, reasons)
                continue
            passed.append(t)
        words = [t for t in passed if takes.is_text(t["facts"])]
        pictures = [t for t in passed if t not in words]
        keep = pictures[:takes.TITLES] or words[:1]
        for t in passed:
            t["facts"]["alone"] = not pictures
            if t in keep:
                self.kept["title"].append(t)
            elif t in words:
                self.reject(t, ["text"])
            # a third picture passed too: not bad, just past the two titles kept

    def result(self) -> dict:
        out = []
        for kind in ("title", "snap"):
            for rank, t in enumerate(self.kept[kind], 1):
                out.append(dict(t, rank=rank))
        kept = self.ids(kept_only=True)
        return {"takes": out, "rejects": [r for r in self.rejects if r["facts"]["take"] not in kept]}


def gameplay(lines: dict[str, list[takes.Sample]], fps: int, title: dict | None, title_line: str,
             after: dict[str, int], poke, look=None, found=(), screens=(), width=None) -> dict:
    """The takes, given the title: gameplay candidates on every line with their facts and
    reasons, ranked, then walked (Walk); and the titles in `found`. `look` None keeps phase
    3's single pick (choose) and no takes."""
    samples = lines[title_line]
    tsample = samples[title["index"]] if title else None
    cells = takes.logo(samples, title["index"], fps, width, title.get("press")) if title else []
    every = takes.judged(tsample, cells, {n: v for n, v in lines.items() if n not in TITLE_LINES}, fps, after)
    ranked = [c for c in every if not c.reasons]
    out = {"title": title, "title_line": title_line if title else None,
           "logo_cells": len(cells), "candidates": len(ranked),
           "ranked": [{"line": c.line, "frame": c.frame, "score": c.score, "moving": c.moving,
                       "parts": c.parts} for c in ranked[:8]]}
    if look is None:
        snap, tried = choose(ranked, fps, poke)
        return dict(out, snap=snap, poked=tried)
    walk = Walk(lines, fps, poke, look, screens)
    walk.titles(list(found))
    walk.snaps(every)
    kept = walk.result()
    first = next((t for t in kept["takes"] if t["kind"] == "snap"), None)
    snap = first and next(c for c in ranked if c.line == first["line"] and c.frame == first["frame"])
    return dict(out, snap=snap, poked=walk.tried, **kept)


# Lines that only hold titles, never gameplay: the screen Start led to, a tape's loading screen.
TITLE_LINES = ("landing", "loading")


def found_titles(lines: dict[str, list[takes.Sample]], fps: int, title: dict | None, title_line: str,
                 landing: str | None = None, play: int | None = None, left: list[dict] = ()) -> list[dict]:
    """Where titles may be, best first: a tape's loading screen (the `loading` line), the
    pick (probe or presses), the screen Start led to (`landing`, when it didn't answer the
    pad), and on an untouched boot the still fallback's pick. A line with presses gets no
    still fallback beside its pick: before play it holds menus and tutorials (Thwaite's as
    a script picked its tutorial panel). `left` are the other screens presses left before
    play (probe.screens_left), looked at before the pick: a DOS game's title is most often
    the first picture a key left, after its setup questions."""
    out = []
    if lines.get("loading"):
        out.append({"line": "loading", "index": 0, "how": "loading screen"})
    out.extend({"line": title_line, "index": f["index"], "how": f["how"]} for f in left)
    if title:
        out.append({"line": title_line, "index": title["index"], "how": title["how"]})
    if landing:
        out.append({"line": "landing", "index": len(lines["landing"]) - 1, "how": "after start"})
    if title_line == "boot" or title is None:
        samples = lines[title_line]
        i = takes.still_title(samples[:play] if play is not None else samples, fps)
        if i is not None and not (title and i == title["index"]):
            out.append({"line": title_line, "index": i, "how": "still"})
    return out


def decide_pad(boot: list[takes.Sample], states: list[int], fps: int, probe_at, play_from,
               land=None, look=None, screens=()) -> dict:
    """A pad game's takes. `probe_at(t)` answers the Start probe; `play_from(t)` plays from
    state t and returns the played line's samples and a poke for any line; `land(t)` the
    samples of the line where Start leads from state t (Session.land)."""
    title = probe.pad_title(boot, states, fps, probe_at)
    branch = title["state"] if title else states[-1]
    played, poke = play_from(branch)
    lines = {"boot": boot, "played": played}
    landing, answers = None, None
    if look is not None and land is not None and title and title["how"] == "probe":
        lines["landing"] = land(title["state"])
        if lines["landing"]:
            answers = poke("landing", len(lines["landing"]) - 1)
            landing = None if answers else "landing"
    found = found_titles(lines, fps, title, "boot", landing) if look is not None else ()
    result = gameplay(lines, fps, title, "boot", {"boot": title["frame"] if title else boot[-1].frame,
                                                  "played": branch + probe.PRESS}, poke, look, found, screens)
    result["branch"] = branch
    if answers is not None:  # the screen Start led to answers the pad: play, not a title
        result["landing"] = {"frame": lines["landing"][-1].frame, "answers": answers}
    return result


def decide_line(name: str, samples: list[takes.Sample], presses: list[list], fps: int, first: bool,
                poke, effect, look=None, screens=(), loading=None, still=False, width=None,
                left=False) -> dict:
    """The takes on a line with its own presses (a walk or a script). `loading` is the
    loading screen's line's one sample, when the tape showed one; `still` looks for play
    on still screens too (systems.System.waits); `width` is the signature's, so a frame
    drawn round the screen isn't taken for the title's logo (takes.frame_lines); `left`
    looks at every screen a press left before play as a title too (System.titles_left)."""
    play = probe.first_play(samples, presses, fps, lambda i: poke(name, i), still)
    title = probe.title_from_presses(samples, presses, fps, play, effect, first)
    after = samples[play].frame - 1 if play is not None else title["frame"] if title else 0
    lines = {name: samples, **({"loading": loading} if loading else {})}
    others = []
    if left and look is not None:
        # The screen that held still before the first key, first: a DOS game's own title
        # or logo, shown before it asks for anything (SaysWho's).
        start = min((p[0] for p in presses), default=None)
        i = takes.still_title([s for s in samples if start is None or s.frame < start], fps)
        if i is not None and not (title and i == title["index"]):
            others.append({"index": i, "frame": samples[i].frame, "how": "still before a key"})
        others += [f for f in probe.screens_left(samples, presses, fps, play, effect, title and title["index"])
                   if f["index"] != i]
    found = found_titles(lines, fps, title, name, play=play, left=others) if look is not None else ()
    result = gameplay(lines, fps, title, name, {name: after}, poke, look, found, screens, width)
    result["play"] = samples[play].frame if play is not None else None
    return result


def pad(session: Session, boot_frames: int, screens=()) -> dict:
    """Probe, play and pick the takes of a pad game booted untouched."""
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

    def land(t: int):
        lines["landing"] = session.land(boot, t)
        return lines["landing"].samples

    result = decide_pad(boot.samples, sorted(boot.states), fps, lambda t: session.probe(boot, t), play_from,
                        land, lambda name, frame: session.look(lines[name], frame), screens)
    result["lines"] = lines
    return result


def walked(session: Session, line: Line, upto: int, observer=None, presses=None,
           first: bool = True, screens=(), watch=None) -> dict:
    """Pick the takes of a line with its own presses: a walk (observer) or a script.
    `watch` (zx.Watch) looks for a tape's loading screen before the first press; the
    frame that showed it becomes the `loading` line, a title."""
    session.extend(line, upto, observer, watch)
    presses = presses if presses is not None else observer.inputs
    lines = {line.name: line}
    if watch is not None and watch.found is not None:
        lines["loading"] = session.catch(line, watch.found, "loading", watch.state)
    # The signature's width as the line ended: renders while deciding change it when a
    # game's frames change size (DOS), and the fixture must replay with this one.
    width = session.sig_width()
    result = decide_line(line.name, line.samples, presses, session.fps, first,
                         lambda name, i: session.poke(lines[name], i), lambda p: session.effect(line, p),
                         lambda name, frame: session.look(lines[name], frame), screens,
                         lines["loading"].samples if "loading" in lines else None, session.system.waits,
                         width, session.system.titles_left)
    result["lines"], result["width"] = lines, width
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
        **({"width": result.get("width", session.sig_width())} if policy != "play" else {}),
        "inputs": inputs,
        "lines": {n: {"start": l.start, "states": sorted(l.states), "samples": takes.pack(l.samples)}
                  for n, l in lines.items()},
        "probes": takes.pack([takes.Sample(t, 0, 0, 0, 0, probes[t]) for t in sorted(probes)]),
        "pokes": {n: {str(f): v for f, v in d.items()} for n, d in session.record["pokes"].items()},
        "effects": {n: {str(f): v for f, v in d.items()} for n, d in session.record["effects"].items()},
        "looks": {n: {str(f): v for f, v in d.items()} for n, d in session.record["looks"].items()},
        "picked": picked(result),
        "takes": summary(result),
    }


def picked(result: dict) -> dict:
    """The decisions in a result, as plain data."""
    title, snap = result["title"], result["snap"]
    return {"title": title and {"line": result["title_line"], "frame": title["frame"], "how": title["how"]},
            "snap": snap and {"line": snap.line, "frame": snap.frame}}


def summary(result: dict) -> dict:
    """The takes and rejects in a result as short rows: [kind, rank, line, frame, take] and
    [kind, line, frame, reasons, take]."""
    return {"takes": [[t["kind"], t["rank"], t["line"], t["frame"], t["facts"]["take"]]
                      for t in result.get("takes", [])],
            "rejects": [[t["kind"], t["line"], t["frame"], t["reasons"], t["facts"]["take"]]
                        for t in result.get("rejects", [])]}


def replay(data: dict, screens=()) -> dict:
    """Decide again from a fixture: the same code as a capture, the core's answers read
    back from what it said then. An answer the fixture lacks raises KeyError: the
    decisions asked the core something new."""
    fps = data["fps"]
    lines = {n: takes.unpack(l["samples"]) for n, l in data["lines"].items()}
    probes = {s.frame: s.sig for s in takes.unpack(data["probes"])}

    def poke(name, i):
        return data["pokes"][name][str(lines[name][i].frame)]

    def look(name, frame):
        return dict(data["looks"][name][str(frame)])

    if data["policy"] == "play":
        boot = lines["boot"]
        start = data["lines"]["played"]["start"]

        def play_from(branch):
            if branch != start:
                raise KeyError(f"played from {start} then, {branch} now")
            return lines["played"], poke

        def land(t):
            if data["lines"]["landing"]["start"] != t:
                raise KeyError(f"landed from {data['lines']['landing']['start']} then, {t} now")
            return lines["landing"]
        return decide_pad(boot, data["lines"]["boot"]["states"], fps, lambda t: probes[t], play_from,
                          land, look, screens)
    from .systems import SYSTEMS
    name = next(n for n in lines if n not in TITLE_LINES)
    return decide_line(name, lines[name], data["inputs"], fps, data["first"], poke,
                       lambda p: data["effects"][name][str(p[0])], look, screens, lines.get("loading"),
                       SYSTEMS[data["system"]].waits, data.get("width"), SYSTEMS[data["system"]].titles_left)
