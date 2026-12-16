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

    def test_timeout(self):
        r = run.supervise(child("import time; time.sleep(60)"), wall_seconds=0.5)
        self.assertEqual((r["ok"], r["error"]), (False, "timed out"))
        self.assertLess(r["wall"], 10)

    def test_no_report(self):
        r = run.supervise(child("print('hello')"))
        self.assertEqual((r["ok"], r["error"]), (False, "bad report"))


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


if __name__ == "__main__":
    unittest.main()
