"""Contributed takes: sharing a capture, checking a submission by making it again, and what
happens to the takes after. No core runs here: a made-up capture stands in for run.capture
(tests/test_cores.py makes every kept take again from its recipe under the pinned cores)."""

import contextlib
import hashlib
import io
import json
import tempfile
import unittest
from pathlib import Path

from picturedisc import batch, cli, cores, frames, library, lists, publish, run, sheet, systems, verdicts, verify

PIN = cores.pins()["fceumm"]["commit"]
DAY = "2026-12-16"


def picture(n: int) -> list[int]:
    return [(n * 0x10305 + (i % 11) * 0x40) & 0xFFFFFF for i in range(256 * 240)]


def recipe(inputs, commit=PIN, **more) -> dict:
    return {"runner": run.RUNNER, "core": "fceumm", "core_commit": commit, "core_sha256": "0" * 64,
            "options": {"fceumm_overscan_h": "0"}, "policy": "play", "inputs": inputs, "bios": None, **more}


PLAYED = [[61, "start", 6], [67, "right", 200]]


def report(lines=True) -> dict:
    """A pad capture: the title Start led to (landing), one still title on the untouched boot
    before anything was pressed, a gameplay take on the played line, and a boot frame after."""
    r = {"ok": True, "system": "nes", "sha1": "ab" * 20, "name": "Secret Name (USA).nes",
         "recipe": recipe(PLAYED), "takes": [
             {"kind": "title", "rank": 1, "line": "landing", "frame": 210, "take": "1" * 16},
             {"kind": "title", "rank": 2, "line": "boot", "frame": 48, "take": "2" * 16},
             {"kind": "snap", "rank": 1, "line": "played", "frame": 318, "take": "3" * 16, "score": 0.8},
             {"kind": "snap", "rank": 2, "line": "boot", "frame": 600, "take": "4" * 16, "score": 0.5}],
         "rejects": []}
    r["recipe_id"] = run.recipe_id(r["recipe"])
    if lines:
        r["lines"] = {"boot": [], "landing": [[61, "start", 6]]}
    return r


class RecipeTest(unittest.TestCase):
    def test_each_take_gets_the_presses_of_its_line(self):
        r = report()
        got = {t["take"][0]: run.take_recipe(r, t) for t in r["takes"]}
        self.assertIs(got["3"], r["recipe"])                    # the played line's own
        self.assertIs(got["2"], r["recipe"])                    # boot, before anything was pressed
        self.assertEqual(got["4"]["inputs"], [])                # boot, after the played line's Start
        self.assertEqual(got["1"]["inputs"], [[61, "start", 6]])
        self.assertEqual({k: v for k, v in got["1"].items() if k != "inputs"},
                         {k: v for k, v in r["recipe"].items() if k != "inputs"})

    def test_a_report_from_before_lines(self):
        r = report(lines=False)
        got = {t["take"][0]: run.take_recipe(r, t) for t in r["takes"]}
        self.assertIsNone(got["1"])                             # the landing line's press isn't known
        self.assertEqual(got["4"]["inputs"], [])                # the untouched boot is
        self.assertIs(got["3"], r["recipe"])

    def test_share(self):
        sub = verify.share(report())
        self.assertEqual(sub["format"], verify.FORMAT)
        self.assertEqual([(t["kind"], t["frame"], t["take"]) for t in sub["takes"]],
                         [("title", 210, "1" * 16), ("title", 48, "2" * 16), ("snap", 318, "3" * 16),
                          ("snap", 600, "4" * 16)])
        self.assertEqual(len(sub["recipes"]), 3)
        for t in sub["takes"]:
            self.assertEqual(run.recipe_id(sub["recipes"][t["recipe"]]), t["recipe"])
        text = json.dumps(sub)
        self.assertNotIn("Secret", text)
        self.assertNotIn("png", text)
        self.assertEqual(verify.problems(sub, cores.pins()), [])
        with self.assertRaises(ValueError):
            verify.share(dict(report(), takes=[]))

    def test_nothing_that_says_where_the_dump_is(self):
        sub = verify.share(report())
        self.assertEqual(verify.private(sub, Path("/srv/roms/Secret Name (USA).nes")), [])
        sub["recipes"][sub["takes"][0]["recipe"]]["content_name"] = "Secret Name (USA).nes"
        self.assertEqual(verify.private(sub, Path("/srv/roms/Secret Name (USA).nes")),
                         ["the file's name 'Secret Name (USA).nes'"])

    def test_parse_an_issue_body(self):
        sub = verify.share(report())
        body = ("### System\n\nnes\n\n### Submission\n\n```json\n" + json.dumps(sub, indent=1) + "\n```\n\n"
                "### Checks\n\n- [X] I captured it from my own copy\n")
        self.assertEqual(verify.parse(body), sub)
        self.assertEqual(verify.parse(json.dumps(sub)), sub)
        with self.assertRaises(ValueError):
            verify.parse("no json here")

    def test_problems(self):
        pins = cores.pins()
        sub = verify.share(report())
        self.assertEqual(verify.problems(dict(sub, format="x"), pins), ["not a submission of format "
                                                                        f"{verify.FORMAT!r}"])
        bad = json.loads(json.dumps(sub))
        rid = bad["takes"][0]["recipe"]
        bad["recipes"][rid]["inputs"] = []                     # no longer its id's recipe
        self.assertEqual(verify.problems(bad, pins), [f"recipe {rid}: isn't the recipe its id names"])
        other = recipe(PLAYED, commit="1" * 40)
        rid = run.recipe_id(other)
        odd = dict(sub, recipes={rid: other}, takes=[dict(sub["takes"][2], recipe=rid)])
        self.assertRegex(verify.problems(odd, pins)[0], "wasn't built at the pin")
        patched = recipe(PLAYED, core_patches=[{"name": "0009-mine.patch", "sha256": "0" * 12}])
        rid = run.recipe_id(patched)                          # one the pin doesn't list could give other frames
        odd = dict(sub, recipes={rid: patched}, takes=[dict(sub["takes"][2], recipe=rid)])
        self.assertRegex(verify.problems(odd, pins)[0], "wasn't built at the pin")
        old = recipe(PLAYED, runner=0)
        rid = run.recipe_id(old)
        self.assertRegex(verify.problems(dict(sub, recipes={rid: old}, takes=[dict(sub["takes"][2], recipe=rid)]),
                                         pins)[0], "made by runner 0")
        self.assertRegex(verify.problems(dict(sub, takes=[dict(sub["takes"][0], take="xyz")]), pins)[0],
                         "a take is its kind")

    def test_a_dos_recipe_starts_what_it_started(self):
        r = recipe([], start={"how": "program", "path": "GAMES\\KILO.EXE", "args": "-x", "drive": "D"})
        self.assertEqual(verify.script(r)["start"], "D:\\GAMES\\KILO.EXE -x")
        r = recipe([], start={"how": "conf", "path": "", "args": ""}, joystick=True)
        self.assertNotIn("start", verify.script(r))        # the same rules choose it again
        self.assertTrue(verify.script(r)["joystick"])


class VerifyTest(unittest.TestCase):
    """The owner's work folder: a copy of the dump, the lists, a core at its pin."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.work, self.cores = root / "work", root / "cores"
        self.rom = root / "library" / "My Copy.nes"
        self.rom.parent.mkdir()
        self.rom.write_bytes(b"NES\x1a" + bytes(range(200)))
        self.sha1 = hashlib.sha1(self.rom.read_bytes()).hexdigest()
        library.scan(self.rom.parent, self.work)
        lists._write(lists.kept(self.work, "no-intro", systems.SYSTEMS["nes"].lists[0]), "test", "0" * 40,
                     [self.sha1])
        self.cores.mkdir()
        so = self.cores / "fceumm_libretro.so"
        so.write_bytes(b"not a core")
        cores.record_path(so).write_text(json.dumps({"sha256": cores.sha256(so), "commit": PIN}))
        r = report()
        r["sha1"] = self.sha1
        self.sub = verify.share(r)
        self.pictures = {"1" * 16: 1, "2" * 16: 2, "3" * 16: 3, "4" * 16: 4}
        self.calls = []

    def tearDown(self):
        self.tmp.cleanup()

    def capture(self, core, rom, out, system, seconds, at, script, wrong=()):
        """run.capture with --at as the core would answer it: each frame's take is the
        submission's (or `wrong` ones made otherwise), its PNG written with the credit."""
        sc = json.loads(Path(script).read_text())
        self.calls.append((Path(rom).name, system, at, sc["inputs"]))
        by_frame = {t["frame"]: t["take"] for t in self.sub["takes"]}
        out.mkdir(parents=True)
        made = []
        for f in at:
            take = by_frame[f] if f not in wrong else "9" * 16
            (out / f"{take}.png").write_bytes(frames.png(256, 240, picture(self.pictures.get(take, 9)),
                                                         frames.credit(system, self.sha1)))
            made.append({"frame": f, "take": take, "file": f"{take}.png"})
        rid = next(t["recipe"] for t in self.sub["takes"] if t["frame"] == at[0])
        ran = dict(self.sub["recipes"][rid], policy="script", frames=round(seconds * 60))
        return {"ok": True, "recipe": ran, "frames": made}

    def verify(self, sub=None, capture=None, by="octo-cat"):
        return verify.verify(self.work, self.cores, sub or self.sub, by, "#7", DAY, capture or self.capture)

    def test_the_takes_go_in(self):
        r = self.verify()
        self.assertEqual(r.state, "in", r.lines)
        self.assertEqual(len(r.added), 4)
        self.assertEqual(sorted((c[0], c[1], c[2]) for c in self.calls),
                         [("My Copy.nes", "nes", [48, 318]), ("My Copy.nes", "nes", [210]),
                          ("My Copy.nes", "nes", [600])])
        got = verify.contributed(self.work, "nes", self.sha1)
        self.assertEqual([(t["take"], t["by"], t["ref"], t["day"]) for t in got["takes"]],
                         [(t, "octo-cat", "#7", DAY) for t in ("1" * 16, "2" * 16, "3" * 16, "4" * 16)])
        self.assertEqual(sorted(got["recipes"]), sorted(self.sub["recipes"]))
        for t in got["takes"]:
            png = self.work / "frames" / "nes" / self.sha1 / f"{t['take']}.png"
            self.assertEqual(publish.png_info(png.read_bytes())[2], frames.credit("nes", self.sha1))
        # Sent again: nothing new.
        self.assertEqual(self.verify().added, [])

    def test_what_differed(self):
        r = self.verify(capture=lambda *a: self.capture(*a, wrong=(318,)))
        self.assertEqual(r.state, "differs")
        self.assertEqual(r.lines, [f"snap {'3' * 16} at frame 318: made {'9' * 16} here"])
        self.assertFalse(verify.contributed_path(self.work, "nes", self.sha1).exists())

        def otherwise(*a):
            out = self.capture(*a)
            out["recipe"] = dict(out["recipe"], options={"fceumm_overscan_h": "8"})
            return out
        r = self.verify(capture=otherwise)
        self.assertEqual(r.state, "differs")
        self.assertIn("option fceumm_overscan_h: '0' there, '8' here", r.lines[0])

    def test_no_copy_waits(self):
        self.rom.unlink()
        r = self.verify()
        self.assertEqual(r.state, "waits")
        self.assertEqual(self.calls, [])
        self.rom.write_bytes(b"NES\x1a" + bytes(range(201)))   # another dump at that path now
        self.assertEqual(self.verify().state, "waits")

    def test_refused_and_errors(self):
        self.assertEqual(self.verify(by="not a login").state, "refused")
        lists._write(lists.kept(self.work, "no-intro", systems.SYSTEMS["nes"].lists[0]), "test", "1" * 40, [])
        r = self.verify()
        self.assertEqual(r.state, "refused")
        self.assertIn("no public dump list names", r.lines[0])
        lists._write(lists.kept(self.work, "no-intro", systems.SYSTEMS["nes"].lists[0]), "test", "2" * 40,
                     [self.sha1])
        (self.cores / "fceumm_libretro.so").write_bytes(b"another build")
        r = self.verify()
        self.assertEqual(r.state, "error")
        self.assertIn("built at its pin", r.lines[0])
        self.assertEqual(self.calls, [])

    def test_a_take_the_capture_here_already_has(self):
        own = report()
        own["sha1"] = self.sha1
        own["takes"] = own["takes"][2:3]
        batch.save_report(self.work, own)
        r = self.verify()
        self.assertEqual((r.state, r.known, len(r.added)), ("in", ["3" * 16], 3))

    def test_reviewed_then_published_with_its_credit(self):
        self.assertEqual(self.verify().state, "in")
        page = sheet.data(self.work, self.work / "sheet.html", sheet.reports(self.work), [], False)
        shown = page["dumps"][0]["takes"]
        self.assertEqual([(t["take"], t.get("by")) for t in shown],
                         [(t, "octo-cat") for t in ("1" * 16, "2" * 16, "3" * 16, "4" * 16)])
        # Unreviewed, none goes out; marked, they do, with the contributor's login and recipes.
        masters = Path(self.tmp.name) / "masters"
        masters.mkdir()
        (masters / "withdrawn.tsv").write_text("")
        (masters / "README.md").write_text("## Fair use\n\nFor criticism, review, news reporting or teaching, "
                                           "not for commercial use; no rights claimed; takedown on request.\n")
        pub = publish.build(self.work, masters, day=DAY)
        self.assertEqual(pub.rows, [])
        mine = [verdicts.Verdict("nes", self.sha1, "title", "1" * 16, "best", "", "#7", DAY),
                verdicts.Verdict("nes", self.sha1, "snap", "3" * 16, "ok", "", "#7", DAY),
                verdicts.Verdict("nes", self.sha1, "snap", "4" * 16, "bad", "title", "", DAY)]
        verdicts.write(self.work / "verdicts.tsv", mine)
        pub = publish.build(self.work, masters, day=DAY)
        self.assertEqual([(t["kind"], t["rank"], t["take"], t["frame"], t["by"], t["day"]) for t in pub.rows],
                         [("title", 1, "1" * 16, 210, "octo-cat", DAY), ("snap", 1, "3" * 16, 318, "octo-cat", DAY)])
        self.assertIn("\tocto-cat\t", (masters / "frames" / "nes.tsv").read_text())
        self.assertEqual(pub.recipes[pub.rows[0]["recipe"]]["inputs"], [[61, "start", 6]])
        # The verdicts on contributed takes aren't counted as gone by make check's replay.
        self.assertEqual(verdicts.replay(self.work, mine)["gone"], [])

    def test_the_command(self):
        sub = Path(self.tmp.name) / "issue.md"
        sub.write_text("### Submission\n\n```json\n" + json.dumps(self.sub) + "\n```\n")
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = cli.main(["verify", str(sub), "--by", "octo-cat", "--work", str(self.work),
                             "--cores", str(self.cores)])
        self.assertEqual(code, 4)   # the made-up core can't run: an error, said plainly
        self.assertIn("verify: error", out.getvalue())


if __name__ == "__main__":
    unittest.main()
