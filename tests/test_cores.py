"""The pinned cores (cores/cores.toml), the build records beside built cores, and,
when cores built at their pins are there, the test ROMs' frames at those pins."""

import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from picturedisc import cli, cores, library, run, systems

ROMS = Path(__file__).resolve().parent / "roms"
CORES = cli.cores_folder(None, cli.work_folder())

# Take ids of the test ROMs under the pinned cores at frames AT, pressing as
# SCRIPT does. The same on the owner's desktop (Arch, gcc 16) and in a clean
# Debian container (gcc 14), though the two builds' .so files differ
# (2026-12-15). A moved pin gives other ids only when the core's emulation
# changed: look at the frames before updating them.
PINNED_TAKES = {
    "libbet/libbet.gb": ["a1564160c8367d0c", "0f20213a3bc74f5e", "e5856b767de67788", "ec383f50da7476fc", "ec383f50da7476fc"],
    "ucity/ucity.gbc": ["f2d186eafe5b0a40", "55ee417f39a40cba", "fce7729501bbb092", "c031e43288e4eba6", "ea4ca50e092a043c"],
    "thwaite/thwaite.nes": ["ee08422ed1f59892", "ee08422ed1f59892", "7b5f7d43cd73c0a3", "02cfd7fd636ec6e0", "d6ddde28bb757597"],
    "nova/nova.nes": ["d6ee6bf875df716c", "d6ee6bf875df716c", "10902f1e1ed9eb23", "f5a996026f1266f7", "f5a996026f1266f7"],
}
AT = (60, 300, 900, 1200, 1400)
# What a capture keeps under the pinned cores, with no frames named (pick.py): the first
# title's and the first gameplay take's (frame, take id). The same takes as tests/fixtures,
# decided there again with no core (tests/test_pick.py). Looked at by eye, 2026-12-15.
PINNED_PICKS = {
    "libbet/libbet.gb": ((408, "fa741a1d6fa17351"), (588, "d1137061b7b6a731")),
    "ucity/ucity.gbc": ((60, "f2d186eafe5b0a40"), None),
    "thwaite/thwaite.nes": ((210, "49db4e2819688d5d"), (318, "f98d3090caf063a6")),
    "nova/nova.nes": ((18, "d6ee6bf875df716c"), (2364, "9caa0223fc2484a4")),
}
# The Spectrum games the same way, walked or run by their per-dump script (tests/scripts),
# 120 s each under the pinned fuse: the first title's and gameplay take's (frame, take id).
# GLAZX's and 666's first title is the tape's loading screen. 3D Dungeon has no title (test_pick.py).
PINNED_WALKS = {
    "snake/snake-1.01.tzx": ((546, "1e09e34fcb3d8612"), (654, "5bb8537e8c625a24")),
    "dungeon/dungeon_v7.z80": (None, (3936, "95796789761abc16")),
    "glazx/glazx48.tap": ((3, "dd1d0f6bd063b2a8"), (5652, "984c282c9fee616c")),
    "oneway/Wow.tap": ((1224, "2470d2b0a35e60c7"), (1422, "a1af39f4ba23d0ea")),
    "666/sixsixsixsix.tap": ((5, "40673260a28dd8c8"), (2940, "b699581544dd3db7")),
    "zzt/RecOfZZT.zip": ((1620, "d69b3dd0887ae239"), None),
    "sayswho/sayswho.zip": ((90, "7ab77b40261acc15"), None),
    "smiley/smiley.zip": ((78, "d03130abdbcc02c5"), None),
    "mistral/mistral.zip": ((510, "4f4f649bbdafe77a"), None),
    "senet/senet.zip": ((156, "cb40273ccb1271f2"), None),
    "zmiy/zmiy.zip": ((78, "f893a882a72e2a9e"), None),
}
SCRIPTS = ROMS.parent / "scripts"
SCRIPT = {"note": "Start through the title, then hold right and press A",
          "inputs": [[600, "start", 6], [800, "start", 6], [1000, "start", 6],
                     [1100, "right", 300], [1150, "a", 6], [1300, "a", 6]]}


class PinsTest(unittest.TestCase):
    def test_the_pins_parse(self):
        pins = cores.pins()
        for name, pin in pins.items():
            with self.subTest(name):
                self.assertRegex(pin["repo"], r"^https://")
                self.assertRegex(pin["committed"], r"^\d{4}-\d\d-\d\d$")
                self.assertRegex(pin["licence"], r"^GPL-[23]\.0-(only|or-later)$")
                self.assertTrue(pin["licence_file"])

    def test_every_system_runs_a_pinned_core(self):
        pins = cores.pins()
        for s in systems.SYSTEMS.values():
            self.assertIn(s.core, pins, s.id)
            self.assertIn(s.id, pins[s.core]["systems"])

    def test_no_core_that_forbids_commercial_use(self):
        for name in cores.pins():
            for nc in ("snes9x", "genesis_plus_gx", "picodrive"):
                self.assertNotIn(nc, name)

    def test_a_bad_pin_is_refused(self):
        good = ('[x]\nsystems = ["gb"]\nrepo = "https://example.org/x"\ncommit = "' + "a" * 40 + '"\n'
                'committed = "2026-12-15"\nlicence = "GPL-2.0-only"\nlicence_file = "COPYING"\n'
                'make = ["make"]\noutput = "x_libretro.so"\n')
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "cores.toml"
            path.write_text(good)
            self.assertEqual(cores.pins(path)["x"]["commit"], "a" * 40)
            for bad in (good.replace("a" * 40, "abc"), good.replace("x_libretro", "y_libretro"),
                        good.replace('make = ["make"]', 'make = "make"'), good + 'ships = true\n',
                        good.replace('licence_file = "COPYING"\n', "")):
                path.write_text(bad)
                with self.assertRaises(ValueError):
                    cores.pins(path)


class RecordTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.so = Path(self.tmp.name) / "gambatte_libretro.so"
        self.so.write_bytes(b"not really a core")

    def tearDown(self):
        self.tmp.cleanup()

    def write_record(self, **rec):
        cores.record_path(self.so).write_text(json.dumps(rec))

    def test_the_commit_of_this_very_file(self):
        self.assertEqual(cores.record_path(self.so).name, "gambatte_libretro.json")
        self.write_record(commit="c" * 40, sha256=hashlib.sha256(b"not really a core").hexdigest())
        self.assertEqual(cores.commit(self.so), "c" * 40)

    def test_no_record_no_commit(self):
        self.assertIsNone(cores.commit(self.so))
        cores.record_path(self.so).write_text("{not json")
        self.assertIsNone(cores.commit(self.so))

    def test_a_record_of_another_build_is_ignored(self):
        # A core replaced by hand (a RetroArch copy) keeps the old record beside it.
        self.write_record(commit="c" * 40, sha256="0" * 64)
        self.assertIsNone(cores.commit(self.so))


class PinnedFramesTest(unittest.TestCase):
    """The frames the pinned cores make. Skipped unless the cores folder holds
    gambatte and fceumm built at their pins (`scripts/build-cores`)."""

    def test_pinned_cores_make_the_pinned_frames(self):
        pins = cores.pins()
        for rom, takes in PINNED_TAKES.items():
            system = systems.by_extension(rom)
            core = cli.core_path(CORES, system)
            with self.subTest(rom):
                if not core.is_file() or cores.commit(core) != pins[system.core]["commit"]:
                    self.skipTest(f"no {core.name} built at its pin in {CORES}")
                with tempfile.TemporaryDirectory() as out:
                    script = Path(out) / "script.json"
                    script.write_text(json.dumps(SCRIPT))
                    # 25 s: past frame 1400 at 59.7 frames a second
                    r = run.capture(core, ROMS / rom, Path(out) / "frames", seconds=25, at=list(AT), script=script)
                self.assertTrue(r["ok"], r)
                self.assertEqual(r["recipe"]["core_commit"], pins[system.core]["commit"])
                self.assertEqual([f["frame"] for f in r["frames"]], list(AT))
                self.assertEqual([f["take"] for f in r["frames"]], takes)


    def test_pinned_cores_pick_the_pinned_takes(self):
        pins = cores.pins()
        for rom, (title, snap) in PINNED_PICKS.items():
            system = systems.by_extension(rom)
            core = cli.core_path(CORES, system)
            with self.subTest(rom):
                if not core.is_file() or cores.commit(core) != pins[system.core]["commit"]:
                    self.skipTest(f"no {core.name} built at its pin in {CORES}")
                with tempfile.TemporaryDirectory() as out:
                    r = run.capture(core, ROMS / rom, Path(out))
                    self.assertTrue(r["ok"], r)
                    self.assertEqual(sorted(p.name for p in Path(out).iterdir()),
                                     sorted({f["file"] for f in r["frames"]}))
                fixture = json.loads((ROMS.parent / "fixtures" / f"{rom.split('/')[0]}.json").read_text())
                self.assertEqual([[t["kind"], t["rank"], t["line"], t["frame"], t["take"]] for t in r["takes"]],
                                 fixture["takes"]["takes"], "the takes the fixture was recorded with")
                picks = r["picks"]
                self.assertEqual((picks["title"]["frame"], picks["title"]["take"]), title)
                self.assertEqual(picks["snap"] and (picks["snap"]["frame"], picks["snap"]["take"]), snap)
                self.assertTrue(all(f["repeats"] for f in r["frames"] if "rank" in f), "rendered again, the same frame")
                self.assertEqual(r["recipe"]["policy"], "play")
                self.assertEqual(r["recipe"]["inputs"][0], [r["timeline"]["played"]["from"] + 1, "start", 6])

    def test_pinned_cores_walk_to_the_pinned_takes(self):
        pins = cores.pins()
        for rom, (title, snap) in PINNED_WALKS.items():
            dump = library.read(ROMS / rom)
            core = cli.core_path(CORES, dump.system)
            with self.subTest(rom):
                if not core.is_file() or cores.commit(core) != pins[dump.system.core]["commit"]:
                    self.skipTest(f"no {core.name} built at its pin in {CORES}")
                script = SCRIPTS / dump.system.id / f"{dump.sha1}.json"
                with tempfile.TemporaryDirectory() as out:
                    r = run.capture(core, ROMS / rom, Path(out), seconds=dump.system.seconds,
                                    walk=not script.is_file(), script=script if script.is_file() else None)
                    self.assertTrue(r["ok"], r)
                fixture = json.loads((ROMS.parent / "fixtures" / f"{rom.split('/')[0]}.json").read_text())
                self.assertEqual([[t["kind"], t["rank"], t["line"], t["frame"], t["take"]] for t in r["takes"]],
                                 fixture["takes"]["takes"], "the takes the fixture was recorded with")
                first = {k: next(((t["frame"], t["take"]) for t in r["takes"] if t["kind"] == k), None)
                         for k in ("title", "snap")}
                self.assertEqual((first["title"], first["snap"]), (title, snap))
                self.assertTrue(all(f["repeats"] for f in r["frames"] if "rank" in f), "rendered again, the same frame")


if __name__ == "__main__":
    unittest.main()
