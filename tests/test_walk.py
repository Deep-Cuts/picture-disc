"""The walker, fed made-up screens; no core is loaded."""

import tempfile
import unittest
from pathlib import Path

from picturedisc import cli, walk

FPS = 50
W, H = 40, 30  # grid cells


def screen(v: int, band: tuple[int, int] | None = None, w: int = 0) -> list[list[int]]:
    """A grid all `v`, or with rows band[0]..band[1] set to `w`."""
    return [[w if band and band[0] <= y <= band[1] else v] * W for y in range(H)]


def drive(walker: walk.Walker, frames: int, screen_at, react=None) -> list[list]:
    """Feed a sample every 6th frame up to `frames`. `screen_at(f, presses)` gives the
    screen at frame f, given the presses so far. Returns every press made."""
    presses = []
    for f in range(6, frames + 1, 6):
        presses += walker.observe(f, screen_at(f, presses))
    return presses


def walker() -> walk.Walker:
    return walk.Walker(walk.WALKS["c64"], FPS)


READY, TITLE, GAME = 1, 2, 3


class WalkTest(unittest.TestCase):
    def test_no_press_while_the_machine_loads(self):
        w = walker()
        presses = drive(w, int(walk.LATEST * FPS) - 6, lambda f, p: screen(READY))
        self.assertEqual(presses, [])

    def test_presses_anyway_after_latest(self):
        w = walker()
        presses = drive(w, int((walk.LATEST + 3) * FPS), lambda f, p: screen(READY))
        self.assertTrue(presses)
        self.assertGreaterEqual(presses[0][0], walk.LATEST * FPS)

    def test_space_first_on_a_still_title(self):
        w = walker()
        presses = drive(w, 15 * FPS, lambda f, p: screen(READY) if f < 5 * FPS else screen(TITLE))
        self.assertEqual(presses[0][1:], ["x", 6])
        self.assertGreaterEqual(presses[0][0], 7 * FPS)  # two seconds after the program ran
        self.assertEqual(w.log[0]["why"], "still")

    def test_moves_on_when_a_press_does_nothing(self):
        w = walker()
        drive(w, 30 * FPS, lambda f, p: screen(READY) if f < 5 * FPS else screen(TITLE))
        buttons = [b for _, b, _ in w.inputs]
        self.assertEqual(buttons[:4], ["x", "b", "r2", "start"])
        self.assertTrue(all(e["took"] is False for e in w.log[:-1]))

    def test_starts_over_after_a_press_takes(self):
        def at(f, presses):
            if f < 5 * FPS:
                return screen(READY)
            fired = [p for p in presses if p[1] == "b"]
            return screen(GAME) if fired and f > fired[0][0] + 30 else screen(TITLE)
        w = walker()
        drive(w, 20 * FPS, at)
        self.assertEqual([b for _, b, _ in w.inputs[:3]], ["x", "b", "x"])
        self.assertTrue(w.log[1]["took"])

    def test_patience_on_a_screen_that_never_settles(self):
        def at(f, presses):
            if f < 5 * FPS:
                return screen(READY)
            return screen(TITLE, (25, 28), w=f)  # one text line changing all the time
        w = walker()
        drive(w, 40 * FPS, at)
        self.assertGreaterEqual(len(w.inputs), 4)
        self.assertEqual(w.log[0]["why"], "patience")

    def test_most_presses(self):
        w = walker()
        drive(w, 600 * FPS, lambda f, p: screen(READY) if f < 5 * FPS else screen(TITLE))
        self.assertEqual(len(w.inputs), walk.MOST)

    def test_presses_read_as_a_script(self):
        w = walker()
        drive(w, 30 * FPS, lambda f, p: screen(READY) if f < 5 * FPS else screen(TITLE))
        from picturedisc import run
        import json
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"options": walk.WALKS["c64"].options, "inputs": w.inputs}, f)
        self.assertEqual(run.read_script(f.name)["inputs"], w.inputs)


class WalkCommandTest(unittest.TestCase):
    def test_no_walk_for_a_system_without_moves(self):
        rom = next(Path(__file__).parent.joinpath("roms").rglob("*.gb"))
        with tempfile.TemporaryDirectory() as work:
            r = cli.capture_one(rom, Path(work), Path(work), None, 1, [], None, walk=True)
        self.assertFalse(r["ok"])
        self.assertEqual(r["error"], "walk")


if __name__ == "__main__":
    unittest.main()
