"""The child process and its limits, tried with small Python children; no core is loaded."""

import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

from picturedisc import run


def child(code: str) -> list[str]:
    """A child that limits itself the way the runner's does, then runs `code`."""
    return [sys.executable, "-c", "from picturedisc import run; run.limit(256, 2)\n" + code]


class SuperviseTest(unittest.TestCase):
    def test_limits_take_in_the_child(self):
        r = run.supervise(child(
            "import json, os, resource\n"
            "print(json.dumps({'ok': True, 'cwd': os.getcwd(), 'nice': os.nice(0),"
            " 'sched': os.sched_getscheduler(0) == os.SCHED_IDLE,"
            " 'as': resource.getrlimit(resource.RLIMIT_AS),"
            " 'cpu': resource.getrlimit(resource.RLIMIT_CPU),"
            " 'core': resource.getrlimit(resource.RLIMIT_CORE)}))"))
        self.assertTrue(r["ok"], r)
        self.assertEqual(r["nice"], 19)
        self.assertTrue(r["sched"])
        self.assertEqual(r["as"], [256 << 20, 256 << 20])
        self.assertEqual(r["cpu"], [2, 7])
        self.assertEqual(r["core"], [0, 0])
        # It ran in a fresh temporary folder, which is gone now.
        self.assertIn("picture-disc-", r["cwd"])
        self.assertFalse(Path(r["cwd"]).exists())

    def test_a_crash_costs_one_dump(self):
        r = run.supervise(child("import ctypes; ctypes.string_at(0)"))
        self.assertFalse(r["ok"])
        self.assertEqual(r["error"], "crashed")
        self.assertIn("SIGSEGV", r["detail"])

    def test_cpu_limit(self):
        r = run.supervise(child("while True: pass"), wall_seconds=30)
        self.assertEqual((r["ok"], r["error"]), (False, "cpu limit"))

    def test_memory_limit(self):
        r = run.supervise(child("x = bytearray(512 << 20)\nprint('{\"ok\": true}')"))
        self.assertFalse(r["ok"])
        self.assertEqual(r["error"], "bad report")
        self.assertIn("MemoryError", r["stderr"])

    def test_states_past_the_memory_limit(self):
        # Liquid War's walk kept 675 MB of states under the 768 MB cap (2026-12-16): states
        # of a megabyte or more go to a temporary file, so 384 MB of them fit under 256 MB.
        r = run.supervise(child(
            "import json\nfrom picturedisc.core import Spill\n"
            "spill = Spill()\n"
            "kept = [spill.keep(bytes([n]) * (16 << 20)) for n in range(24)]\n"
            "print(json.dumps({'ok': True, 'back': [bytes(k)[:1][0] for k in kept[::8]],"
            " 'sizes': sorted({len(k) for k in kept})}))"))
        self.assertTrue(r["ok"], r)
        self.assertEqual((r["back"], r["sizes"]), ([0, 8, 16], [16 << 20]))

    def test_timeout(self):
        r = run.supervise(child("import time; time.sleep(60)"), wall_seconds=0.5)
        self.assertEqual((r["ok"], r["error"]), (False, "timed out"))
        self.assertLess(r["wall"], 10)

    def test_no_report(self):
        r = run.supervise(child("print('hello')"))
        self.assertEqual((r["ok"], r["error"]), (False, "bad report"))


class SpillTest(unittest.TestCase):
    def test_small_states_stay_and_big_ones_come_back(self):
        from picturedisc import core
        spill = core.Spill()
        small = b"x" * 100
        self.assertIs(spill.keep(small), small)
        self.assertIsNone(spill.file)
        a, b = spill.keep(b"a" * core.SPILL), spill.keep(b"b" * (core.SPILL + 1))
        self.assertEqual((len(a), len(b)), (core.SPILL, core.SPILL + 1))
        self.assertEqual(bytes(b), b"b" * (core.SPILL + 1))
        self.assertEqual(bytes(a), b"a" * core.SPILL)
        spill.file.truncate(core.SPILL)
        with self.assertRaises(core.CoreError):
            bytes(b)


class ChildTest(unittest.TestCase):
    """The real child, up to the point a core would load."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def test_not_a_core(self):
        core = self.dir / "fake_libretro.so"
        core.write_text("not a library")
        rom = self.dir / "game.nes"
        rom.write_bytes(b"NES\x1a" + b"\0" * 60)
        r = run.capture(core, rom, self.dir / "out", seconds=1)
        self.assertEqual((r["ok"], r["error"]), (False, "no core"), r)

    def test_dos_dat_list_reaches_the_child(self):
        """With the kept DOS.dat list the child starts the program it names, where it gave the
        launch error; it gets as far as loading the core."""
        import zipfile
        from picturedisc import dos, lists
        core = self.dir / "fake_libretro.so"
        core.write_text("not a library")
        rom = self.dir / "lw.zip"
        main = b"MZ" + bytes(62) + b"main"
        with zipfile.ZipFile(rom, "w") as z:
            z.writestr("LW/LWDOS.EXE", main)
            z.writestr("LW/LWDOSMAP.EXE", b"MZ" + bytes(62) + b"map")
        r = run.capture(core, rom, self.dir / "out", "dos", seconds=1)
        self.assertEqual((r["ok"], r["error"]), (False, "launch"), r)
        named = self.dir / "DOS.tsv"
        named.write_text(lists.PROGRAM_HEADER.format(path="DOS.dat") + "# blob 0\n" + dos.key(main) + "\n")
        self.assertEqual(lists.read_keys(named), {dos.key(main)})
        r = run.capture(core, rom, self.dir / "out", "dos", seconds=1, programs=named)
        self.assertEqual((r["ok"], r["error"]), (False, "no core"), r)

    def test_unreadable_dump(self):
        rom = self.dir / "notes.txt"
        rom.write_text("hello")
        r = run.capture(self.dir / "fake_libretro.so", rom, self.dir / "out", seconds=1)
        self.assertEqual((r["ok"], r["error"]), (False, "unreadable"), r)

    def test_core_output_stays_off_the_report(self):
        # Anything printed to stdout after the redirect goes to stderr, not into the JSON.
        r = run.supervise([sys.executable, "-c",
                           "import os, sys, json\n"
                           "out = os.fdopen(os.dup(1), 'w'); os.dup2(2, 1)\n"
                           "os.write(1, b'core chatter\\n')\n"
                           "out.write(json.dumps({'ok': True})); out.flush()"])
        self.assertTrue(r["ok"], r)


class RecipeTest(unittest.TestCase):
    def test_id_is_canonical(self):
        a = {"runner": 1, "core": "fceumm", "options": {"b": "1", "a": "0"}}
        b = json.loads(json.dumps({"options": {"a": "0", "b": "1"}, "core": "fceumm", "runner": 1}))
        self.assertEqual(run.recipe_id(a), run.recipe_id(b))
        self.assertRegex(run.recipe_id(a), r"^[0-9a-f]{12}$")
        self.assertNotEqual(run.recipe_id(a), run.recipe_id({**a, "runner": 2}))


class AgainTest(unittest.TestCase):
    """run.again: a walk's or script's recipe run again from power-on, its takes compared."""

    @staticmethod
    def first() -> dict:
        recipe = {"runner": 1, "core": "vice_x64sc", "options": {"vice_autostart": "enabled"},
                  "policy": "walk", "inputs": [[463, "k:space", 6]]}
        takes = [{"kind": "title", "frame": 576, "take": "a" * 16, "facts": {}},
                 {"kind": "snap", "frame": 894, "take": "b" * 16, "facts": {}}]
        return {"ok": True, "system": "c64", "recipe": recipe, "recipe_id": run.recipe_id(recipe),
                "av": {"fps": 50.0}, "takes": takes, "cpu": {"total": 18.0}, "wall": 20.0,
                "frames": [{"frame": 576, "take": "a" * 16, "rank": 1}, {"frame": 894, "take": "b" * 16, "rank": 1},
                           {"frame": 2490, "take": "c" * 16, "reason": "duplicate"}]}

    def replay(self, takes: dict, ok: bool = True):
        def run_(script, seconds, frames):
            self.asked = (script, seconds, frames)
            if not ok:
                return {"ok": False, "error": "timed out", "detail": "no report", "wall": 180.0}
            return {"ok": True, "frames": [{"frame": f, "take": takes[f]} for f in frames],
                    "cpu": {"total": 2.0}, "wall": 2.5}
        return run_

    def test_takes_that_agree(self):
        first = self.first()
        rid = first["recipe_id"]
        r = run.again(first, self.replay({576: "a" * 16, 894: "b" * 16}))
        script, seconds, frames = self.asked
        self.assertEqual(script["options"], {"vice_autostart": "enabled"})
        self.assertEqual(script["inputs"], [[463, "k:space", 6]])
        self.assertEqual(frames, [576, 894])
        self.assertGreaterEqual(seconds * 50, 894)
        self.assertEqual(r["again"], {"ok": True, "frames": 2, "agree": 2, "takes": 2})
        self.assertNotIn("may_drift", r["recipe"])
        self.assertEqual(r["recipe_id"], rid)
        self.assertEqual((r["cpu"]["total"], r["wall"]), (20.0, 22.5))

    def test_a_take_that_drifts_is_kept_and_marked(self):
        r = run.again(self.first(), self.replay({576: "a" * 16, 894: "d" * 16}))
        self.assertEqual(r["again"]["agree"], 1)
        self.assertEqual([t["facts"].get("drifts") for t in r["takes"]], [None, True])
        self.assertEqual([f.get("drifts") for f in r["frames"]], [None, True, None])
        self.assertTrue(r["recipe"]["may_drift"])
        self.assertEqual(r["recipe_id"], run.recipe_id(r["recipe"]))

    def test_a_second_run_that_fails_says_so(self):
        r = run.again(self.first(), self.replay({}, ok=False))
        self.assertEqual(r["again"]["ok"], False)
        self.assertEqual(r["again"]["error"], "timed out")
        self.assertNotIn("may_drift", r["recipe"])

    def test_nothing_kept_nothing_to_check(self):
        first = dict(self.first(), takes=[])
        self.assertIs(run.again(first, self.replay({})), first)
        self.assertFalse(hasattr(self, "asked"))


if __name__ == "__main__":
    unittest.main()
