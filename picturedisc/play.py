"""The reactive pad policy: play 45 seconds from the title by what the screen does.

From local-capture.md section 5, for pad games (GB, GBC, NES):

- When the screen has held still for two seconds (a menu, a dialogue, a
  "press A" page, a pause), press A, then A, then Start, one every half
  second, and look again. Still means the screen went nowhere over one
  second and two, and stood frozen in at least half the samples of those
  two seconds: Thwaite's night sky changes under 3% a second while missiles
  creep down it, and calling that still paused the game every few seconds
  (2026-12-15). A press the screen answers ends the round early.
- While it moves, play: hold Right (Left one block in four, three seconds a
  block), tap A every 24 frames and B every 60.

Start is never pressed on a timer during play: that paused Nova and Thwaite
in the experiment. The computers' keyboard policies are their own (walk.py
for the C64). Fed every sample's grid in frame order by `observe`, like the
walker, which returns the presses to make from the next frame on.
"""

from __future__ import annotations

from collections import deque

from .walk import differ

PLAY_SECONDS = 45
STILL = 0.03      # a screen changing in no more than this share over one second and two is still
TAP = 6           # frames a tap is held
A_EVERY, B_EVERY = 24, 60
BLOCK = 3.0       # seconds of Right (or Left) at a time


class Policy:
    def __init__(self, fps: float, start: int, every: int = 6):
        self.fps = round(fps)
        self.start = start          # the first frame it may press on
        self.every = every          # frames between samples
        self._seen: deque[tuple[int, list[list[int]]]] = deque()
        self._frozen: deque[tuple[int, bool]] = deque()  # (frame, same as the sample before)
        self._round: list[str] = []  # the still round's presses still to come
        self._before = None         # the screen before the round's first press
        self._next = start          # the frame the round's next press is due
        self._quiet = start         # no new round before this frame
        self.rounds = 0             # still rounds started

    def _ago(self, f: int, seconds: float):
        want, best = f - round(seconds * self.fps), None
        for frame, g in self._seen:
            if frame > want:
                break
            best = g
        return best

    def observe(self, f: int, grid: list[list[int]], whole=None) -> list[list]:
        one, two = self._ago(f, 1.0), self._ago(f, 2.0)
        self._frozen.append((f, bool(self._seen) and self._seen[-1][1] == grid))
        self._seen.append((f, grid))
        while self._seen[0][0] < f - 3 * self.fps:
            self._seen.popleft()
        while self._frozen[0][0] <= f - 2 * self.fps:
            self._frozen.popleft()
        nxt = f + 1
        if nxt < self.start:
            return []
        if self._round:  # in a still round: the next press when it's due, unless the last one took
            if nxt < self._next:
                return []
            if differ(grid, self._before) > STILL:
                self._round = []
                self._quiet = nxt + 2 * self.fps
            else:
                buttons = self._round.pop(0)
                self._next = nxt + self.fps // 2
                if not self._round:
                    self._quiet = self._next + 2 * self.fps
                return [[nxt, buttons, TAP]]
        still = one is not None and two is not None and \
            differ(grid, one) <= STILL and differ(grid, two) <= STILL and \
            2 * sum(same for _, same in self._frozen) >= len(self._frozen)
        if still and nxt >= self._quiet:
            self.rounds += 1
            self._before = grid
            self._round = ["a", "start"]
            self._next = nxt + self.fps // 2
            return [[nxt, "a", TAP]]
        if nxt < self._next:
            return []
        block = (nxt - self.start) // round(BLOCK * self.fps)
        presses = [[nxt, "left" if block % 4 == 3 else "right", self.every]]
        for g in range(nxt, nxt + self.every):
            if (g - self.start) % A_EVERY == 0:
                presses.append([g, "a", TAP])
            if (g - self.start) % B_EVERY == 0:
                presses.append([g, "b", TAP])
        return presses
