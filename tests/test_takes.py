"""Several takes and the rules that turn bad ones down (design section 7). No core is loaded."""

import json
import tempfile
import unittest
from array import array
from pathlib import Path

from picturedisc import pick, run, takes, verdicts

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
        self.assertEqual(self.snap(bg=0.96, colours=2), ["blank"])
        self.assertEqual(self.snap(fade=True), ["fade"])
        self.assertEqual(self.snap(apart=0.2), ["title"])
        self.assertEqual(self.snap(logo=0.8), ["title"])
        self.assertEqual(self.snap(moves=0.3), ["still"])
        self.assertEqual(self.snap(repeats=False), ["unstable"])
        self.assertEqual(self.snap(glyphs=60, filled=80), ["text"])
        self.assertEqual(self.snap(answers=False), ["story"])
        sig = "123" * 192
        self.assertEqual(takes.judge(dict(SNAP, screen=sig), "snap", [(sig, "READY")]), ["boot"])

    def test_a_sparse_screen_is_not_blank(self):
        """Nearly all one colour but showing SPARSE colours or more (DOS Defender's ship and
        stars on grey) is play; a prompt or a black screen shows fewer. A title is blank by
        its one colour alone (Mirror Magic's loading page of a few words)."""
        self.assertEqual(self.snap(bg=0.9975, colours=takes.SPARSE), [])
        self.assertEqual(self.snap(bg=0.9975, colours=takes.SPARSE - 1), ["blank"])
        self.assertEqual(takes.judge(dict(TITLE, bg=0.98, colours=13), "title"), ["blank"])
        s = takes.Sample(6, 0.98, 0.01, 13, 0.0, array("I", [0] * 4))
        self.assertFalse(s.blank())
        self.assertTrue(s.blank_title())

    def test_play_that_stops_moving_after_it(self):
        """A frame of moving play after which the screen holds still (a pause box going up,
        Block Drop's on the walk's Space) is still, though it moved before; with no samples
        after it, or play going on, it passes."""
        self.assertEqual(self.snap(goes_on=0.1), ["still"])
        self.assertEqual(self.snap(goes_on=0.3), [])
        self.assertEqual(self.snap(goes_on=0.0, steady=True, fallback=True), [])  # a still game: its own rule
        samples = [takes.Sample(f, 0.5, 0.3, 8, 0.05 if f <= 300 else 0.0, array("I", [f % 7] * 4))
                   for f in range(6, 600, 6)]
        facts = {c.frame: c.facts for c in takes.judged(None, [], {"walk": samples}, 60)}
        self.assertEqual(facts[240]["goes_on"], 1.0)
        self.assertEqual(facts[300]["goes_on"], 0.0)
        self.assertNotIn("goes_on", facts[594])

    def test_the_still_fallback_keeps_still_screens(self):
        self.assertEqual(self.snap(moves=0.1, steady=True, fallback=True), [])
        self.assertEqual(self.snap(moves=0.1, steady=False, fallback=True), ["still"])

    def test_play_on_a_board_of_words(self):
        # ZZT's board reads as a page of words, but a poke moved something other than words.
        self.assertEqual(self.snap(glyphs=191, filled=208, plays=True), [])
        self.assertEqual(takes.judge(dict(TITLE, glyphs=191, filled=208, plays=True, alone=False), "title"), ["text"])

    def test_a_title_drawn_in_tiles_is_not_a_page(self):
        # Ninja Gaiden's title: its name in big letters drawn in tiles over four lines of
        # credits, 153 glyph cells of 241. A page of text as gameplay or as a title a walk
        # found, a title when Start left it.
        self.assertEqual(self.snap(glyphs=153, filled=241), ["text"])
        self.assertEqual(takes.judge(dict(TITLE, glyphs=153, filled=241, alone=False), "title"), ["text"])
        self.assertEqual(takes.judge(dict(TITLE, glyphs=153, filled=241, alone=False, start=True), "title"), [])
        # Hatris's copyright page, which Start left too, is one.
        self.assertEqual(takes.judge(dict(TITLE, glyphs=131, filled=134, alone=False, start=True), "title"), ["text"])

    def test_a_few_words_are_not_a_page(self):
        self.assertEqual(self.snap(glyphs=11, filled=11), [])

    def test_titles(self):
        self.assertEqual(takes.judge(TITLE, "title"), [])
        self.assertEqual(takes.judge(dict(TITLE, bg=0.98), "title"), ["blank"])
        # A page of text is a title when it is the only one (Libbet's), else not.
        page = dict(TITLE, glyphs=146, filled=146)
        self.assertEqual(takes.judge(dict(page, alone=True), "title"), [])
        self.assertEqual(takes.judge(dict(page, alone=False), "title"), ["text"])

    def test_a_crack_intro_is_a_wrong_title(self):
        """Its words (takes.CRACKED) alone, or PRESENTS or GREETINGS over raster bars in the
        border; never a publisher's PRESENTS or a credits page's greets on a plain border, nor
        play that shows such a word (04a34b6d)."""
        self.assertEqual(takes.intro_words("BERT PROUDLY PRESENTS\nZONE 7\nGREETINGS TO ALL PIRATES! greetings"),
                         ["PRESENTS", "GREETINGS"])
        self.assertEqual(takes.intro_words("CRACK DOWN\nPRESENTLY"), [])
        for words, bars, wrong in ((["CRACKED"], 0, True), (["TRAINER"], 0, True), (["PRESENTS"], 8, True),
                                   (["GREETINGS"], 5, True), (["PRESENTS"], 2, False), (["PRESENTS"], 0, False),
                                   (["GREETS"], 1, False), ([], 8, False)):
            with self.subTest(words=words, bars=bars):
                facts = dict(TITLE, words=words, bars=bars, alone=True)
                self.assertEqual(takes.judge(facts, "title"), ["wrong"] if wrong else [])
        self.assertEqual(self.snap(words=["GREETINGS"], bars=8), [])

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


class VerdictTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.work = Path(self.tmp.name)
        sha1 = "ab" * 20
        rep = self.work / "takes" / "nes" / sha1[:2] / f"{sha1}.json"
        rep.parent.mkdir(parents=True)
        rep.write_text(json.dumps({"takes": [
            {"kind": "snap", "take": "1" * 16, "facts": dict(SNAP)},
            {"kind": "snap", "take": "2" * 16, "facts": dict(SNAP, glyphs=50, filled=60)}],
            "rejects": [{"kind": "snap", "take": "3" * 16, "facts": dict(SNAP, fade=True)}]}))
        self.lines = [f"nes\t{sha1}\tsnap\t{'1' * 16}\tok\t\t\t2026-12-15",
                      f"nes\t{sha1}\tsnap\t{'2' * 16}\tbad\ttext\t#4\t2026-12-15",
                      f"nes\t{sha1}\tsnap\t{'3' * 16}\tok\t\t\t2026-12-15",
                      f"nes\t{sha1}\ttitle\t*\tnone\tboot\t\t2026-12-15",
                      f"nes\t{'cd' * 20}\tsnap\t{'4' * 16}\tbad\tstory\t\t2026-12-15"]

    def tearDown(self):
        self.tmp.cleanup()

    def test_replay_counts_catches_and_wrong_rejects(self):
        path = self.work / "verdicts.tsv"
        path.write_text("# Picture Disc verdicts, format 1\n" + "\n".join(self.lines) + "\n")
        r = verdicts.replay(self.work, verdicts.read(path))
        self.assertEqual([v.take[0] for v, _ in r["caught"]], ["2"])
        self.assertEqual([v.take[0] for v, _ in r["passed"]], ["1"])
        self.assertEqual([(v.take[0], why) for v, why in r["wrong"]], [("3", ["fade"])])
        self.assertEqual([v.take[0] for v, _ in r["gone"]], ["4"])

    def test_bad_lines_fail(self):
        good = self.lines[0].split("\t")
        for k, bad in ((4, "fine"), (5, "ugly"), (2, "gameplay"), (1, "abc")):
            cells = list(good)
            cells[k] = bad
            path = self.work / "verdicts.tsv"
            path.write_text("\t".join(cells) + "\n")
            with self.subTest(bad), self.assertRaises(ValueError):
                verdicts.read(path)


class ScreensFileTest(unittest.TestCase):
    def test_reads_signatures_and_names(self):
        with tempfile.NamedTemporaryFile("w", suffix=".tsv", delete=False) as f:
            f.write("# known bad screens\n" + "1" * 576 + "\tREADY prompt\n\n" + "2" * 576 + "\n")
        self.assertEqual(run.read_screens(f.name), [("1" * 576, "READY prompt"), ("2" * 576, "known screen")])
        self.assertEqual(run.read_screens(None), [])


if __name__ == "__main__":
    unittest.main()
