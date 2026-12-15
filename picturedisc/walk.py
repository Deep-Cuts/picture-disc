"""The walker: presses its way through a computer game's intros and menus into play.

A computer game (C64 first) waits on keys a pad's Start can't give: space
past a crack intro, fire held long enough to notice, Return after a typed
answer, a number from a menu, F1 or F7. The walker tries a short list of
such moves, one at a time, reading the screen between them:

- It waits until the program runs: until the screen differs from the one
  REFERENCE seconds after power-on (the machine's READY and LOADING) in
  STARTED of the grid, or LATEST has gone by. A key pressed while a tape
  loads is typed into the keyboard buffer and spoils the RUN that starts
  the game.
- It presses when the screen has settled (no more than SETTLED of the grid
  changes over a second and over two), or when PATIENCE has gone by since
  the last press with nothing better to go on (a crack intro scrolls for
  ever).
- A press took when, within JUDGE of letting go, the screen came to differ
  from the one before the press in TOOK of the grid or more. Then the list
  starts over from its first move; when it didn't, the next move is tried.
- It never decides it is in play: it stops after MOST presses. A press in
  play seldom does harm, while calling a moving title play stopped the walk
  on Zone 7's title (2026-12-15); telling the two apart is frame picking's
  job (design section 6).

Every press is recorded as a script input (`run.read_script`'s
[frame, buttons, hold]), so a walk is replayed by its recipe without the
walker. The design's general play policy (play.py, phase 3) is for pads;
this is the per-system keyboard policy it leaves to each computer.
"""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass, field

REFERENCE = 3.0  # the screen this many seconds after power-on is the machine's own (READY, LOAD)
STARTED = 0.30   # the program runs once the screen differs this much from that one
LATEST = 30.0    # seconds after which the walk starts even if that screen never left
SETTLED = 0.08   # a screen changing in no more than this share of the grid is still
TOOK = 0.15      # a press took when the screen then came to differ this much from before it
JUDGE = 3.0      # seconds after letting go that a press has to show it took
PATIENCE = 6.0   # seconds without a still screen before pressing anyway
MOST = 16        # presses at most


@dataclass(frozen=True)
class Walk:
    """A system's moves: (buttons, hold in frames), tried in order, and the core options
    that make those buttons the keys they stand for."""
    moves: tuple[tuple[str, int], ...]
    options: dict[str, str] = field(default_factory=dict)


WALKS = {
    # vice_mapper_x is Space and r2 Return by the core's defaults; fire (b) is held half a
    # second because some games (Dirk's Escape) miss a short tap.
    "c64": Walk(moves=(("x", 6), ("b", 25), ("r2", 6), ("start", 6), ("a", 6), ("y", 6)),
                options={"vice_mapper_start": "RETROK_F1", "vice_mapper_a": "RETROK_F7",
                         "vice_mapper_y": "RETROK_1"}),
}


def differ(a: list[list[int]], b: list[list[int]]) -> float:
    """Share of grid cells that differ between two grids of one size (1.0 when they don't match)."""
    cells = sum(len(r) for r in a)
    if not cells or len(a) != len(b):
        return 1.0
    return sum(x != y for ra, rb in zip(a, b) for x, y in zip(ra, rb)) / cells


class Walker:
    """Fed every sample's grid in frame order by `observe`, which returns the presses to
    make from the next frame on. `inputs` is the walk so far, as script inputs; `log`
    says why each press was made and whether it took."""

    def __init__(self, walk: Walk, fps: float):
        self.moves = walk.moves
        self.fps = fps
        self.inputs: list[list] = []
        self.log: list[dict] = []
        self._next = 0
        self._seen: deque[tuple[int, list[list[int]]]] = deque()  # the last few seconds' grids
        self._ref: list[list[int]] | None = None
        self._start: int | None = None   # the frame the program was seen running
        self._last: int | None = None    # the frame of the last press
        self._before: list[list[int]] | None = None
        self._from = self._until = 0     # the frames a pending press is judged over
        self._change = 0.0

    def _frames(self, seconds: float) -> int:
        return round(seconds * self.fps)

    def _ago(self, f: int, seconds: float) -> list[list[int]] | None:
        """The newest grid at least `seconds` older than frame f."""
        want, best = f - self._frames(seconds), None
        for frame, g in self._seen:
            if frame > want:
                break
            best = g
        return best

    def observe(self, f: int, grid: list[list[int]]) -> list[list]:
        one, two = self._ago(f, 1.0), self._ago(f, 2.0)
        self._seen.append((f, grid))
        while self._seen[0][0] < f - self._frames(3.0):
            self._seen.popleft()
        if self._ref is None:
            if f >= self._frames(REFERENCE):
                self._ref = grid
            return []
        if self._start is None:
            if differ(grid, self._ref) < STARTED and f < self._frames(LATEST):
                return []
            self._start = f
        if len(self.inputs) >= MOST:
            return []
        if self._before is not None:  # a press waiting for its verdict
            if f >= self._from:
                self._change = max(self._change, differ(self._before, grid))
            if f < self._until:
                return []
            took = self._change >= TOOK
            self.log[-1].update(took=took, change=round(self._change, 3))
            self._next = 0 if took else (self._next + 1) % len(self.moves)
            self._before = None
        since = f - (self._last if self._last is not None else self._start)
        settled = one is not None and two is not None and \
            differ(grid, one) <= SETTLED and differ(grid, two) <= SETTLED
        if not (settled and since >= self._frames(2.0)) and since < self._frames(PATIENCE):
            return []
        buttons, hold = self.moves[self._next]
        press = [f + 1, buttons, hold]
        self.inputs.append(press)
        self.log.append({"frame": f + 1, "buttons": buttons, "hold": hold,
                         "why": "still" if settled else "patience", "took": None})
        self._last, self._before, self._change = f + 1, grid, 0.0
        self._from, self._until = f + 1 + hold, f + 1 + hold + self._frames(JUDGE)
        return [press]
