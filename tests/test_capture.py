"""The runner on the homebrew test ROMs in tests/roms, through real cores.

Skipped when the cores aren't there: name a folder of <core>_libretro.so
files with PICTURE_DISC_CORES, or keep them in <work folder>/cores.
"""

import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from picturedisc import cli, frames, run, systems

from pngread import read

ROMS = Path(__file__).resolve().parent / "roms"
CORES = cli.cores_folder(None, cli.work_folder())
GAMES = {  # folder: (file, system, native size)
    "libbet": ("libbet.gb", "gb", (160, 144)),
    "ucity": ("ucity.gbc", "gbc", (160, 144)),
    "thwaite": ("thwaite.nes", "nes", (256, 240)),
    "nova": ("nova.nes", "nes", (256, 240)),
}


def core_for(system: str) -> Path:
    return cli.core_path(CORES, systems.SYSTEMS[system])


class CaptureTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.out = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def capture(self, folder, seconds=12, at=(300, 600), script=None):
        name, system, _ = GAMES[folder]
        core = core_for(system)
        if not core.is_file():
            self.skipTest(f"no {core.name} in {CORES}")
        return run.capture(core, ROMS / folder / name, self.out / folder, seconds=seconds, at=list(at),
                           script=script)

    def test_each_rom_boots_to_native_frames(self):
        for folder, (name, system, size) in GAMES.items():
            with self.subTest(folder):
                r = self.capture(folder)
                self.assertTrue(r["ok"], r)
                sha1 = hashlib.sha1((ROMS / folder / name).read_bytes()).hexdigest()
                self.assertEqual((r["system"], r["sha1"]), (system, sha1))
                self.assertEqual([f["frame"] for f in r["frames"]], [300, 600])
                for f in r["frames"]:
                    img = read((self.out / folder / f["file"]).read_bytes())
                    self.assertEqual((img["width"], img["height"]), size)
                    self.assertEqual(img["colour_type"], 3, "a GB or NES screen is indexed")
                    self.assertEqual(frames.take_id(*size, img["pixels"]), f["take"])
                    self.assertEqual(img["text"]["Comment"], frames.credit(system, sha1))
                    self.assertLess(f["bytes"], 8000)
                # The samples run every 6th frame from power-on.
                samples = r["timeline"]["samples"]
                self.assertEqual(samples[0][0], run.SAMPLE)
                self.assertEqual(samples[-1][0] - samples[-2][0], run.SAMPLE)
                self.assertTrue(r["state"]["repeats"], "a restored state must run to the same frame")
                self.assertEqual(r["limits"]["sched"], "idle")
                self.assertRegex(r["recipe_id"], r"^[0-9a-f]{12}$")
                self.assertEqual(r["core"]["pins_missed"], [])
                for k, v in systems.SYSTEMS[system].options.items():
                    self.assertEqual(r["recipe"]["options"][k], v)

    def test_same_dump_same_frames(self):
        a = self.capture("thwaite", seconds=8, at=(450,))
        b = self.capture("thwaite", seconds=8, at=(450,))
        self.assertTrue(a["ok"] and b["ok"])
        self.assertEqual(a["frames"][0]["take"], b["frames"][0]["take"])
        self.assertEqual(a["recipe_id"], b["recipe_id"])
        self.assertEqual(a["timeline"], b["timeline"])

    def test_a_press_after_the_state_still_repeats(self):
        # 25 s on the NES: the state is saved at frame 751, and Start at 800 falls inside the
        # 60 frames the check runs again. The check must hold it too (2026-12-15: it didn't).
        script = self.out / "start.json"
        script.write_text(json.dumps({"inputs": [[800, "start", 6]]}))
        for folder in ("thwaite", "nova"):
            with self.subTest(folder):
                r = self.capture(folder, seconds=25, at=(900,), script=script)
                self.assertTrue(r["ok"], r)
                self.assertTrue(r["state"]["repeats"])

    def test_title_screens_show(self):
        # Each game is on its title well before 10 s; a title has something on it.
        for folder in GAMES:
            with self.subTest(folder):
                r = self.capture(folder, seconds=10, at=())
                last = r["timeline"]["samples"][-1]
                bg, detail = last[1], last[2]
                self.assertLess(bg, frames.BLANK)
                self.assertGreater(detail, 0.01)


if __name__ == "__main__":
    unittest.main()
