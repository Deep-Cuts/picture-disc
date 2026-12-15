"""Several takes and the rules that turn bad ones down (design section 7). No core is loaded."""

import tempfile
import unittest
from array import array
from pathlib import Path

from picturedisc import pick, run, takes

SNAP = {"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.05, "fade": False, "moves": 0.8,
        "steady": False, "fallback": False, "apart": 0.6, "logo": 0.1}
TITLE = {"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.0}


def sample(frame, sig, diff=0.1):
    return takes.Sample(frame, 0.5, 0.3, 8, diff, array("I", sig))


class JudgeTest(unittest.TestCase):
    """Each rule, on the facts it reads."""

    def snap(self, **facts):
        return takes.judge(dict(SNAP, **facts), "snap")

    def test_a_good_frame_of_play_passes(self):
        self.assertEqual(self.snap(), [])
        self.assertEqual(self.snap(answers=True, repeats=True, glyphs=20, filled=200), [])

    def test_each_rule(self):
        self.assertEqual(self.snap(bg=0.96), ["blank"])
        self.assertEqual(self.snap(fade=True), ["fade"])
        self.assertEqual(self.snap(apart=0.2), ["title"])
        self.assertEqual(self.snap(logo=0.8), ["title"])
        self.assertEqual(self.snap(moves=0.3), ["still"])
        self.assertEqual(self.snap(repeats=False), ["unstable"])
        self.assertEqual(self.snap(glyphs=60, filled=80), ["text"])
        self.assertEqual(self.snap(answers=False), ["story"])
        sig = "123" * 192
        self.assertEqual(takes.judge(dict(SNAP, screen=sig), "snap", [(sig, "READY")]), ["boot"])

    def test_the_still_fallback_keeps_still_screens(self):
        self.assertEqual(self.snap(moves=0.1, steady=True, fallback=True), [])
        self.assertEqual(self.snap(moves=0.1, steady=False, fallback=True), ["still"])

    def test_a_few_words_are_not_a_page(self):
        self.assertEqual(self.snap(glyphs=11, filled=11), [])

    def test_titles(self):
        self.assertEqual(takes.judge(TITLE, "title"), [])
        self.assertEqual(takes.judge(dict(TITLE, bg=0.98), "title"), ["blank"])
        # A page of text is a title when it is the only one (Libbet's), else not.
        page = dict(TITLE, glyphs=146, filled=146)
        self.assertEqual(takes.judge(dict(page, alone=True), "title"), [])
        self.assertEqual(takes.judge(dict(page, alone=False), "title"), ["text"])

    def test_reasons_are_one_fixed_list(self):
        self.assertEqual(takes.REASONS, ("blank", "fade", "title", "still", "duplicate", "unstable",
                                         "boot", "text", "story", "wrong", "other"))


class ApartTest(unittest.TestCase):
    def test_counts_only_what_shows(self):
        sky = [0] * 90
        a = array("I", sky + [1] * 10)
        b = array("I", sky + [1] * 7 + [2] * 3)
        self.assertAlmostEqual(takes.differ(a, b), 0.03)
        self.assertAlmostEqual(takes.apart(a, b), 0.3)
        self.assertEqual(takes.apart(array("I", [0] * 4), array("I", [0] * 4)), 0.0)
        self.assertEqual(takes.apart(a, array("I", [1])), 1.0)


class WalkTest(unittest.TestCase):
    """The variety rule on made-up lines: every frame answers the pad and looks fine."""
    FPS = 60

    def walk(self, lines, judged, unstable=()):
        def look(name, frame):
            return {"take": f"{name}{frame}", "repeats": frame not in unstable, "glyphs": 0, "filled": 10,
                    "screen": ""}
        w = pick.Walk(lines, self.FPS, lambda name, i: True, look)
        w.snaps(judged)
        return w

    def candidate(self, line, i, frame, score):
        return takes.Candidate(line, i, frame, score, True, {}, dict(SNAP))

    def test_two_from_one_source_while_the_other_has_more(self):
        played = [sample(600 * k, [0] * 90 + [k] * 10) for k in range(1, 6)]
        boot = [sample(600 * k, [0] * 90 + [10 + k] * 10) for k in range(1, 3)]
        judged = [self.candidate("played", k, 600 * (k + 1), 0.9 - k / 100) for k in range(5)]
        judged += [self.candidate("boot", k, 600 * (k + 1), 0.5 - k / 100) for k in range(2)]
        w = self.walk({"played": played, "boot": boot}, judged)
        kept = [(t["line"], t["frame"]) for t in w.kept["snap"]]
        self.assertEqual(kept, [("played", 600), ("played", 1200), ("boot", 600), ("boot", 1200)])

    def test_close_takes_are_duplicates(self):
        # Over a sky of 90 cells: the second differs in 1 of the 10 that show something, the
        # third is under GAP seconds on.
        sky = [0] * 90
        played = [sample(600, sky + [1] * 10), sample(1200, sky + [1] * 9 + [2]),
                  sample(750, sky + [3] * 10), sample(1800, sky + [4] * 10)]
        judged = [self.candidate("played", 0, 600, 0.9), self.candidate("played", 1, 1200, 0.8),
                  self.candidate("played", 2, 750, 0.7), self.candidate("played", 3, 1800, 0.6)]
        w = self.walk({"played": played}, judged)
        self.assertEqual([t["frame"] for t in w.kept["snap"]], [600, 1800])
        self.assertEqual([(r["frame"], r["reason"]) for r in w.rejects], [(1200, "duplicate"), (750, "duplicate")])


    def test_a_frame_that_renders_otherwise_is_unstable_and_the_next_one_goes_up(self):
        played = [sample(600 * k, [0] * 90 + [k] * 10) for k in range(1, 4)]
        judged = [self.candidate("played", k, 600 * (k + 1), 0.9 - k / 100) for k in range(3)]
        w = self.walk({"played": played}, judged, unstable={600})
        self.assertEqual([t["frame"] for t in w.kept["snap"]], [1200, 1800])
        self.assertEqual([(r["frame"], r["reasons"]) for r in w.rejects], [(600, ["unstable"])])

    def test_a_poke_that_fails_is_a_story_page(self):
        played = [sample(600 * k, [0] * 90 + [k] * 10) for k in range(1, 3)]
        judged = [self.candidate("played", k, 600 * (k + 1), 0.9 - k / 100) for k in range(2)]
        w = pick.Walk({"played": played}, self.FPS, lambda name, i: i == 1,
                      lambda name, frame: {"take": str(frame), "repeats": True})
        w.snaps(judged)
        self.assertEqual([t["frame"] for t in w.kept["snap"]], [1200])
        self.assertEqual([(r["frame"], r["reason"]) for r in w.rejects], [(600, "story")])


class ScreensFileTest(unittest.TestCase):
    def test_reads_signatures_and_names(self):
        with tempfile.NamedTemporaryFile("w", suffix=".tsv", delete=False) as f:
            f.write("# known bad screens\n" + "1" * 576 + "\tREADY prompt\n\n" + "2" * 576 + "\n")
        self.assertEqual(run.read_screens(f.name), [("1" * 576, "READY prompt"), ("2" * 576, "known screen")])
        self.assertEqual(run.read_screens(None), [])


if __name__ == "__main__":
    unittest.main()
