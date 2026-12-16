"""A made-up game that quacks like core.Core, for the pickers' tests: no libretro.

Three scenes, drawn in XRGB8888 at 96x64:

- intro: colour bars rolling down, like a crack intro; Space (k:space, or x as
  VICE maps it on the pad) leaves it.
- title: a fixed logo and a bouncing ball, or with `logo=False` a pattern
  that moves all over; Fire (b) starts the game when `starts`, else nothing
  ever leaves it. It ignores the pad.
- play: a player Right and Left move, under clouds that drift by themselves.

Deterministic, with save states, so pick.Session can branch, poke and render.
"""

import pickle
from array import array

from picturedisc.core import PIXEL_XRGB8888

W, H = 96, 64
BARS = (0xC03030, 0xE0A020, 0x30A050, 0x2060C0, 0xA040C0, 0xF0F0F0)


class Frame:
    """core.Frame with its pixels drawn only when asked for."""
    format = PIXEL_XRGB8888
    width, height, pitch = W, H, W * 4

    def __init__(self, state: dict, logo: bool):
        self._state, self._logo, self._data = state, logo, None

    @property
    def data(self) -> bytes:
        if self._data is None:
            self._data = array("I", draw(self._state, self._logo)).tobytes()
        return self._data


def draw(s: dict, logo: bool) -> list[int]:
    t = s["t"]
    px = [0x101020] * (W * H)
    if s["scene"] == "intro":
        for y in range(H):
            px[y * W:(y + 1) * W] = [BARS[((y + t // 6) // 16) % len(BARS)]] * W
    elif s["scene"] == "title":
        if logo:
            for y in range(8, 28):  # big letters: stripes the ball never touches
                for x in range(8, 88):
                    if (x // 4 + y // 4) % 2:
                        px[y * W + x] = 0xF0D040
            bx = 8 + (t // 2) % 72
            for y in range(40, 48):
                px[y * W + bx:y * W + bx + 8] = [0xF04040] * 8
        else:  # a demo-like swirl that moves all over and answers nothing
            for y in range(0, H, 2):
                for x in range((y + t) % 8, W - 1, 8):  # two wide: every sample of the grid sees it
                    px[y * W + x] = px[y * W + x + 1] = 0x40C0F0
    else:
        for y in range(48, H):
            px[y * W:(y + 1) * W] = [0x30A030] * W
        for k in range(3):  # clouds drifting left on their own
            cx = (k * 37 - t // 3) % W
            for y in range(8 + 6 * k, 12 + 6 * k):
                for x in range(cx, min(cx + 14, W)):
                    px[y * W + x] = 0xF0F0F0
        px_x = s["x"]
        for y in range(40, 48):
            px[y * W + px_x:y * W + px_x + 8] = [0xE04040] * 8
    return px


class FakeCore:
    def __init__(self, starts: bool = True, logo: bool = True):
        self.starts, self.logo = starts, logo
        self.s = {"scene": "intro", "t": 0, "x": 40}
        self.frame = None
        self.frames_run = 0

    def run(self, frames: int = 1, pressed=frozenset()) -> None:
        for _ in range(frames):
            s = self.s
            s["t"] += 1
            if s["scene"] == "intro" and ("k:space" in pressed or "x" in pressed):
                s.update(scene="title", t=0)
            elif s["scene"] == "title" and self.starts and "b" in pressed:
                s.update(scene="play", t=0)
            elif s["scene"] == "play":
                if "right" in pressed:
                    s["x"] = min(s["x"] + 1, W - 8)
                if "left" in pressed:
                    s["x"] = max(s["x"] - 1, 0)
            self.frames_run += 1
        self.frame = Frame(dict(self.s), self.logo)

    def save(self) -> bytes:
        return pickle.dumps(self.s)

    def restore(self, state: bytes) -> None:
        self.s = pickle.loads(state)

    def ram(self) -> None:
        return None   # no memory to read the screen's text from
