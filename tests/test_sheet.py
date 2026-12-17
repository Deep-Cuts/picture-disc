"""The contact sheet and its verdicts: the page's data, import, the list's check, re-ranking."""

import contextlib
import io
import json
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from picturedisc import cli, frames, sheet, takes, verdicts

from test_takes import SNAP

A, B = "ab" * 20, "cd" * 20
SCREEN = "1" * (3 * frames.SCREEN_COLS * frames.SCREEN_ROWS)


def take(kind, n, rank=None, reasons=(), **facts):
    t = {"kind": kind, "frame": 60 * n, "line": "played", "take": str(n) * 16, "facts": dict(SNAP, **facts)}
    if rank is None:
        t.update(reason=reasons[0], reasons=list(reasons), score=n / 10)
    else:
        t.update(rank=rank, score=1 - rank / 10)
    return t


def verdict(sha1, kind, t, v, reason="", system="nes", ref="", day="2026-12-15"):
    return verdicts.Verdict(system, sha1, kind, t, v, reason, ref, day)


class SheetTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.work = Path(self.tmp.name)
        self.report(A, "zeta.nes", [take("title", 1, 1), take("snap", 2, 1), take("snap", 3, 2)],
                    [take("snap", 4, reasons=("fade", "still"), fade=True), take("title", 5, reasons=("text",), screen=SCREEN),
                     take("snap", 6, reasons=("blank",))])
        self.report(B, "alpha.nes", [take("title", 7, 1)], [])
        self.report("ef" * 20, "beta.gb", [take("title", 8, 1)], [], system="gb")

    def tearDown(self):
        self.tmp.cleanup()

    def report(self, sha1, name, kept, rejects, system="nes"):
        r = {"ok": True, "system": system, "sha1": sha1, "name": name,
             "av": {"width": 256, "height": 240, "fps": 60.0}, "takes": kept, "rejects": rejects}
        path = self.work / "takes" / system / sha1[:2] / f"{sha1}.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(r))
        return r

    def page(self, path):
        blob = re.search(r'<script id="data" type="application/json">(.*?)</script>', path.read_text(), re.S)
        return json.loads(blob.group(1))

    def run_cli(self, *argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = cli.main(list(argv))
        return code, out.getvalue(), err.getvalue()

    def test_the_page_holds_each_dump_kept_first_then_its_rejects_best_first(self):
        path, n = sheet.build(self.work, "nes")
        self.assertEqual((path, n), (self.work / "sheet-nes.html", 2))
        page = self.page(path)
        self.assertEqual([d["name"] for d in page["dumps"]], ["alpha.nes", "zeta.nes"])
        zeta = page["dumps"][1]
        self.assertEqual([(t["take"][0], t.get("rank"), t.get("reasons")) for t in zeta["takes"]],
                         [("1", 1, None), ("2", 1, None), ("3", 2, None), ("5", None, ["text"]),
                          ("6", None, ["blank"]), ("4", None, ["fade", "still"])])
        self.assertEqual(zeta["takes"][0]["src"], f"frames/nes/{A}/{'1' * 16}.png")
        self.assertEqual((zeta["w"], zeta["h"], page["systems"], page["header"]),
                         (256, 240, ["nes"], verdicts.HEADER))
        self.assertNotIn("__DATA__", path.read_text())

    def test_frames_are_named_from_where_the_page_is(self):
        out = self.work / "elsewhere" / "s.html"
        sheet.build(self.work, "gb", out=out)
        self.assertEqual(self.page(out)["dumps"][0]["takes"][0]["src"], f"../frames/gb/{'ef' * 20}/{'8' * 16}.png")

    @unittest.skipUnless(shutil.which("node"), "needs node")
    def test_the_page_script_parses(self):
        page = sheet.build(self.work, "nes")[0].read_text()
        script = self.work / "page.js"
        script.write_text(re.search(r"<script>\n(.*?)</script>", page, re.S).group(1))
        run = subprocess.run(["node", "--check", str(script)], capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("function show(", script.read_text())   # the quick view

    def test_a_sample_is_that_many_dumps_and_the_same_for_a_seed(self):
        _, n = sheet.build(self.work, sample=2, seed=3)
        first = [d["sha1"] for d in self.page(self.work / "sheet-all-sample.html")["dumps"]]
        sheet.build(self.work, sample=2, seed=3)
        self.assertEqual((n, len(first)), (2, 2))
        self.assertEqual([d["sha1"] for d in self.page(self.work / "sheet-all-sample.html")["dumps"]], first)

    def test_the_page_opens_with_the_marks_so_far(self):
        verdicts.write(self.work / "verdicts.tsv", [verdict(A, "snap", "2" * 16, "best", ref="#4"),
                                                    verdict("ef" * 20, "title", "8" * 16, "ok", system="gb")])
        marks = self.page(sheet.build(self.work, "nes")[0])["marks"]
        self.assertEqual(marks, {f"nes:{A}:snap:{'2' * 16}": {"verdict": "best", "reason": "", "ref": "#4",
                                                               "day": "2026-12-15"}})

    def test_import_replaces_the_marks_on_the_dumps_the_sheet_showed(self):
        verdicts.write(self.work / "verdicts.tsv", [verdict(A, "snap", "2" * 16, "ok"),
                                                    verdict(A, "snap", "3" * 16, "bad", "story"),
                                                    verdict("ef" * 20, "title", "8" * 16, "ok", system="gb")])
        saved = self.work / "saved.tsv"
        saved.write_text("\n".join([verdicts.HEADER, f"# sheet: nes:{A} nes:{B}",
                                    verdict(A, "snap", "2" * 16, "best").line(),
                                    verdict(A, "snap", "4" * 16, "bad", "fade").line(),
                                    verdict(B, "title", "*", "none", "boot").line()]) + "\n")
        code, out, _ = self.run_cli("verdicts", "import", str(saved), "--work", str(self.work))
        self.assertEqual(code, 0)
        self.assertIn("3 read for 2 dumps (1 to keep, 1 bad, 1 none fit); 3 new or changed, 1 cleared", out)
        self.assertIn("the rules catch 1 of 1 bad takes and turn down 0 of 2 good ones", out)
        got = {(v.sha1[:2], v.take[0], v.verdict) for v in verdicts.read(self.work / "verdicts.tsv")}
        self.assertEqual(got, {("ab", "2", "best"), ("ab", "4", "bad"), ("cd", "*", "none"), ("ef", "8", "ok")})
        self.assertEqual(self.run_cli("verdicts", "check", str(self.work / "verdicts.tsv"))[0], 0)

    def test_import_refuses_a_file_that_contradicts_itself(self):
        saved = self.work / "saved.tsv"
        saved.write_text(verdict(A, "snap", "2" * 16, "best").line() + "\n"
                         + verdict(A, "snap", "2" * 16, "bad", "text").line() + "\n")
        code, _, err = self.run_cli("verdicts", "import", str(saved), "--work", str(self.work))
        self.assertEqual(code, 1)
        self.assertIn("best and bad on one take", err)
        self.assertFalse((self.work / "verdicts.tsv").exists())

    def test_a_boot_mark_adds_its_screen_when_asked(self):
        saved = self.work / "saved.tsv"
        saved.write_text(verdict(A, "title", "5" * 16, "bad", "boot").line() + "\n")
        _, out, _ = self.run_cli("verdicts", "import", str(saved), "--work", str(self.work))
        self.assertIn("1 take marked boot show a screen screens/nes.tsv doesn't know; run again with --screens add", out)
        self.assertFalse((self.work / "screens" / "nes.tsv").exists())
        self.run_cli("verdicts", "import", str(saved), "--work", str(self.work), "--screens", "add")
        known = verdicts.screens(self.work, "nes")
        self.assertEqual([sig for sig, _ in known], [SCREEN])
        self.assertEqual(takes.judge(dict(SNAP, screen=SCREEN), "snap", known), ["boot"])
        _, out, _ = self.run_cli("verdicts", "import", str(saved), "--work", str(self.work), "--screens", "add")
        self.assertNotIn("added", out)  # known now: not added twice
        self.assertEqual(len(verdicts.screens(self.work, "nes")), 1)

    def test_an_empty_work_folder_says_so(self):
        with tempfile.TemporaryDirectory() as empty:
            code, _, err = self.run_cli("sheet", "--work", empty)
        self.assertEqual(code, 1)
        self.assertIn("no captures", err)


class CheckTest(unittest.TestCase):
    def test_the_lists_own_check(self):
        lines = [verdict(A, "snap", "1" * 16, "best"), verdict(A, "snap", "1" * 16, "bad", "text"),
                 verdict(A, "snap", "2" * 16, "ok"), verdict(A, "snap", "2" * 16, "ok"),
                 verdict(B, "title", "*", "none", system="gb")]
        self.assertEqual(verdicts.check(lines, "nes"), [
            f"best and bad on one take: nes {A} snap {'1' * 16}",
            f"two lines on one take: nes {A} snap {'2' * 16}",
            f"a gb line in the nes list: {B} title *"])
        self.assertEqual(verdicts.check(lines[::2]), [])


class RankedTest(unittest.TestCase):
    def test_verdicts_rerank_best_first_bad_out_none_clears_a_kind(self):
        report = {"system": "nes", "sha1": A,
                  "takes": [take("title", 1, 1), take("snap", 2, 1), take("snap", 3, 2), take("snap", 4, 3)],
                  "rejects": [take("snap", 5, reasons=("fade",)), take("snap", 6, reasons=("blank",))]}
        lines = [verdict(A, "snap", "3" * 16, "best"), verdict(A, "snap", "2" * 16, "bad", "story"),
                 verdict(A, "snap", "5" * 16, "ok"), verdict(A, "title", "*", "none"),
                 verdict(B, "snap", "4" * 16, "bad", "text")]
        self.assertEqual([(t["kind"], t["take"][0], t["rank"]) for t in verdicts.ranked(report, lines)],
                         [("snap", "3", 1), ("snap", "4", 2), ("snap", "5", 3)])
        self.assertEqual([t["take"][0] for t in verdicts.ranked(report, [])], ["1", "2", "3", "4"])


if __name__ == "__main__":
    unittest.main()
