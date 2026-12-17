"""The pinned cores (cores/cores.toml), the build records beside built cores, and,
when cores built at their pins are there, the test ROMs' frames at those pins."""

import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from picturedisc import cli, cores, dos, library, run, systems
from picturedisc import core as cores_module

import pngread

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
# 666's first title is the tape's loading screen. Snake's tape runs by its script; its
# .z80 snapshot (tests/zxsnap.py) is walked.
PINNED_WALKS = {
    "snake/snake-1.01.tzx": ((282, "1e09e34fcb3d8612"), (2874, "3beca70e070c03a3")),
    "snakez80/snake-1.01.z80": ((546, "1e09e34fcb3d8612"), (654, "5bb8537e8c625a24")),
    "oneway/Wow.tap": ((1224, "2470d2b0a35e60c7"), (1422, "a1af39f4ba23d0ea")),
    "666/sixsixsixsix.tap": ((5, "40673260a28dd8c8"), (2940, "b699581544dd3db7")),
    "zzt/RecOfZZT.zip": ((1620, "d69b3dd0887ae239"), (3468, "b08e6b3018190e8a")),
    "sayswho/sayswho.zip": ((90, "7ab77b40261acc15"), (942, "5f4a5e638bb9231b")),
    "smiley/smiley.zip": (None, (426, "d0c322c5aac9a5cf")),
    "mistral/mistral.zip": ((510, "4f4f649bbdafe77a"), None),
    "senet/senet.zip": (None, (804, "3980f5ce94dbd8ea")),
    "zmiy/zmiy.zip": ((78, "f893a882a72e2a9e"), None),
    "blkdrop/blkdrop.zip": ((462, "8ad84a93adeaa801"), (6288, "f4b98bd5e708e2fa")),
}
# The made-up C64 game behind its made-up crack intro (tests/c64prog.py), walked for 120 s
# under the pinned vice_x64sc: the first title's and gameplay take's (frame, take id). Cut of
# its title, the intro is turned down and there is none.
PINNED_MADE = {
    "c64-hop": ((576, "0da839f3eb2d2dd0"), (888, "0101ba9e0e698fd8")),
    "c64-hopcut": (None, (726, "0101ba9e0e698fd8")),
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
            for name in (s.core, *s.alternates):
                self.assertIn(name, pins, s.id)
                self.assertIn(s.id, pins[name]["systems"])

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
                        good.replace('licence_file = "COPYING"\n', ""), good + 'patches = ["a.patch"]\n',
                        good + 'patches = [{ file = "s/a.patch", sha256 = "abc", changes_frames = false }]\n'):
                path.write_text(bad)
                with self.assertRaises(ValueError):
                    cores.pins(path)


    def test_only_patches_that_change_frames_make_another_pin(self):
        # As crates/disc/tests/cores.rs checks it.
        pure, keys = {"name": "1-pure.patch", "sha256": "b" * 12}, {"name": "2-keys.patch", "sha256": "c" * 12}
        pin = {"commit": "a" * 40, "patches": [
            {"file": "s/1-pure.patch", "sha256": "b" * 64, "changes_frames": False},
            {"file": "s/2-keys.patch", "sha256": "c" * 64, "changes_frames": True}]}
        for patches, good in (([pure, keys], True), ([keys], True), ([pure], False), (None, False),
                              ([keys, dict(pure, name="3-else.patch")], False), ([keys, dict(pure, sha256="b")], False),
                              ([keys, dict(pure, sha256="c" * 12)], False), ("patched", False), (["x"], False)):
            with self.subTest(patches=patches):
                self.assertEqual(cores.at_pin(pin, "a" * 40, patches), good)
        self.assertFalse(cores.at_pin(pin, "d" * 40, [pure, keys]))
        self.assertFalse(cores.at_pin(None, None))
        self.assertTrue(cores.at_pin(cores.pins()["vice_x64sc"], cores.pins()["vice_x64sc"]["commit"]))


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

    def test_a_recipe_names_the_patches_in_the_core(self):
        # A core `picture-disc-rs cores build` patched; one built without any says nothing.
        digest = hashlib.sha256(b"not really a core").hexdigest()
        self.write_record(commit="c" * 40, sha256=digest, patches=[{"name": "0001-a.patch", "sha256": "d" * 64}])
        self.assertEqual(cores.recipe_patches(self.so),
                         {"core_patches": [{"name": "0001-a.patch", "sha256": "d" * 12}]})
        self.write_record(commit="c" * 40, sha256=digest)
        self.assertEqual(cores.recipe_patches(self.so), {})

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
                # Every kept take is its recipe's frame from power-on, a title Start led to too
                # (Thwaite's, on the landing line): the index's recipe and frame make it again.
                made = {}
                for t in r["takes"]:
                    made.setdefault(run.recipe_id(run.take_recipe(r, t)), (run.take_recipe(r, t), []))[1].append(t)
                for rid, (recipe, takes) in made.items():
                    with tempfile.TemporaryDirectory() as out:
                        script = Path(out) / "script.json"
                        script.write_text(json.dumps({"options": recipe["options"], "inputs": recipe["inputs"]}))
                        last = max(t["frame"] for t in takes)
                        again = run.capture(core, ROMS / rom, Path(out) / "frames", seconds=last / 50 + 1,
                                            at=[t["frame"] for t in takes], script=script)
                    self.assertEqual({f["frame"]: f["take"] for f in again["frames"]},
                                     {t["frame"]: t["take"] for t in takes}, f"recipe {rid}")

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

    def test_pinned_cores_walk_the_made_up_c64_game(self):
        import c64prog
        core = cli.core_path(CORES, systems.SYSTEMS["c64"])
        if not core.is_file() or cores.commit(core) != cores.pins()["vice_x64sc"]["commit"]:
            self.skipTest(f"no {core.name} built at its pin in {CORES}")
        for name, (title, snap) in PINNED_MADE.items():
            with self.subTest(name), tempfile.TemporaryDirectory() as tmp:
                game = Path(tmp) / "hop.prg"
                game.write_bytes(c64prog.prg(title=name == "c64-hop"))
                r = run.capture(core, game, Path(tmp) / "frames", seconds=120, walk=True)
                self.assertTrue(r["ok"], r)
                fixture = json.loads((ROMS.parent / "fixtures" / f"{name}.json").read_text())
                self.assertEqual([[t["kind"], t["rank"], t["line"], t["frame"], t["take"]] for t in r["takes"]],
                                 fixture["takes"]["takes"], "the takes the fixture was recorded with")
                first = {k: next(((t["frame"], t["take"]) for t in r["takes"] if t["kind"] == k), None)
                         for k in ("title", "snap")}
                self.assertEqual((first["title"], first["snap"]), (title, snap))
                # Run again from power-on in another process, the recipe gives every take.
                self.assertEqual(r["again"]["agree"], len(r["takes"]), r["again"])
                self.assertNotIn("may_drift", r["recipe"])

    def test_the_fast_c64_walks_the_made_up_game_and_repeats(self):
        """vice_x64, the C64's alternate: its walk reaches the game's title and play, and run
        again from power-on in another process it gives every take (VICERC's [C64] section)."""
        import c64prog
        core = cli.core_path(CORES, systems.SYSTEMS["c64"], "vice_x64")
        if not core.is_file() or cores.commit(core) != cores.pins()["vice_x64"]["commit"]:
            self.skipTest(f"no {core.name} built at its pin in {CORES}")
        with tempfile.TemporaryDirectory() as tmp:
            game = Path(tmp) / "hop.prg"
            game.write_bytes(c64prog.prg())
            r = run.capture(core, game, Path(tmp) / "frames", seconds=120, walk=True)
            self.assertTrue(r["ok"], r)
            self.assertEqual(r["recipe"]["core"], "vice_x64")
            self.assertEqual(r["core"]["pixel_format"], "XRGB8888")
            self.assertEqual({t["kind"] for t in r["takes"]}, {"title", "snap"})
            self.assertEqual(r["again"]["agree"], len(r["takes"]), r["again"])

    def test_c64_runs_repeat_after_a_key_press(self):
        """The made-up game's intro left by Space and its title by fire, run three times in
        three processes a second apart: the same frames after each press. Before the clock
        was pinned, VICE's random key delays gave two outcomes, 4 runs to 2 (2026-12-16)."""
        import time
        import c64prog
        core = cli.core_path(CORES, systems.SYSTEMS["c64"])
        if not core.is_file() or cores.commit(core) != cores.pins()["vice_x64sc"]["commit"]:
            self.skipTest(f"no {core.name} built at its pin in {CORES}")
        with tempfile.TemporaryDirectory() as tmp:
            game, script = Path(tmp) / "hop.prg", Path(tmp) / "script.json"
            game.write_bytes(c64prog.prg())
            script.write_text(json.dumps({"inputs": [[463, "k:space", 6], [625, "b", 25]]}))
            runs = []
            for n in range(3):
                if n:
                    time.sleep(1.1)   # the host's clock on to another second
                r = run.capture(core, game, Path(tmp) / "frames", seconds=50, at=[700, 1200, 2400], script=script)
                self.assertTrue(r["ok"], r)
                runs.append([f["take"] for f in r["frames"]])
        self.assertEqual(runs[0], runs[1])
        self.assertEqual(runs[0], runs[2])
        self.assertEqual(r["recipe"]["clock"], "1990-01-01")

    def test_the_dos_clock_is_pinned(self):
        """A program reading the CMOS clock (ports 70h and 71h) reads 1990-01-01 at midnight
        and on by the frames run, not the host's time: RTC.COM prints its date and time
        over and over, as YY-MM-DD HH:MM:SS in BCD."""
        core = cli.core_path(CORES, systems.SYSTEMS["dos"])
        if not core.is_file() or cores.commit(core) != cores.pins()["dosbox_pure"]["commit"]:
            self.skipTest(f"no {core.name} built at its pin in {CORES}")
        self.assertEqual(set(cores_module.got_slots(core, ("time", "localtime"))), {"time", "localtime"})
        with tempfile.TemporaryDirectory() as tmp:
            game = Path(tmp) / "rtc"
            game.mkdir()
            (game / "RTC.COM").write_bytes(RTC)
            r = run.capture(core, game, Path(tmp) / "frames", system="dos", seconds=36, at=[2400])
            self.assertTrue(r["ok"], r)
            png = pngread.read((Path(tmp) / "frames" / r["frames"][0]["file"]).read_bytes())
        self.assertEqual(r["recipe"]["clock"], "1990-01-01")
        self.assertIn("90-01-01 00:00:34", dos.text(None, png["width"], png["height"], png["pixels"]))
        self.assertEqual(r["frames"][0]["take"], "a5265ed7db47d154")

    def test_dos_disk_images_and_confs(self):
        """RTC.COM run from a CD image (an .iso, and a .cue with a raw track), from a floppy
        image, by a game's own dosbox.conf, and with a conf that only sets the machine up
        (EGA: 350 lines); and a floppy with no program, booted. Each image made by
        tests/diskimages.py: no freely licensed DOS game comes on one."""
        core = cli.core_path(CORES, systems.SYSTEMS["dos"])
        if not core.is_file() or cores.commit(core) != cores.pins()["dosbox_pure"]["commit"]:
            self.skipTest(f"no {core.name} built at its pin in {CORES}")
        import diskimages
        cd = diskimages.iso({"RTC.COM": RTC})
        cases = {
            "iso": ({"GAME.ISO": cd}, {"how": "program", "drive": "D", "mounts": [["D", "GAME.ISO", "iso"]]}),
            "cue": ({"GAME.CUE": b'FILE "GAME.BIN" BINARY\r\n  TRACK 01 MODE1/2352\r\n    INDEX 01 00:00:00\r\n',
                     "GAME.BIN": diskimages.raw_track(cd)}, {"drive": "D", "mounts": [["D", "GAME.CUE", "iso"]]}),
            "floppy": ({"DISK1.IMG": diskimages.floppy({"RTC.COM": RTC})}, {"drive": "A"}),
            "boot": ({"BOOT.IMG": diskimages.floppy({}, diskimages.BOOTED)}, {"how": "boot"}),
            "conf": ({"DOSBOX.CONF": b"[autoexec]\r\nmount c .\r\nc:\r\ncd BIN\r\nRTC.COM\r\n", "BIN/RTC.COM": RTC},
                     {"how": "conf"}),
            "settings": ({"DOSBOX.CONF": b"[dosbox]\r\nmachine=ega\r\n", "RTC.COM": RTC}, {"how": "program", "path": "RTC.COM"}),
        }
        for name, (files, start) in cases.items():
            with self.subTest(name), tempfile.TemporaryDirectory() as tmp:
                game = Path(tmp) / "game"
                for path, data in files.items():
                    (game / path).parent.mkdir(parents=True, exist_ok=True)
                    (game / path).write_bytes(data)
                r = run.capture(core, game, Path(tmp) / "frames", system="dos", seconds=36, at=[2400])
                self.assertTrue(r["ok"], r)
                self.assertEqual({k: r["recipe"]["start"].get(k) for k in start}, start)
                png = pngread.read((Path(tmp) / "frames" / r["frames"][0]["file"]).read_bytes())
                text = dos.text(None, png["width"], png["height"], png["pixels"])
                self.assertRegex(text, "BOOTED$" if name == "boot" else r"90-01-01 00:00:3\d")
                self.assertEqual(png["height"], 350 if name == "settings" else 400)


    def test_dos_cd_over_the_memory_cap(self):
        """RTC.COM run from a CD image of 800 MB, over the child's 768 MB memory cap (run.MEMORY_MB)
        as well as dos.UNPACKED: the image is read where it lies and copied into the core's zip
        a piece at a time (845c0baf). The image is RTC.COM's CD with nothing after it, a sparse
        file, so it takes no room."""
        core = cli.core_path(CORES, systems.SYSTEMS["dos"])
        if not core.is_file() or cores.commit(core) != cores.pins()["dosbox_pure"]["commit"]:
            self.skipTest(f"no {core.name} built at its pin in {CORES}")
        import diskimages
        with tempfile.TemporaryDirectory() as tmp:
            iso = Path(tmp) / "Game.iso"
            with open(iso, "wb") as f:
                f.write(diskimages.iso({"RTC.COM": RTC}))
                f.truncate(800 * 1024 * 1024)
            r = run.capture(core, iso, Path(tmp) / "frames", system="dos", seconds=36, at=[2400])
            self.assertTrue(r["ok"], r)
            self.assertEqual({k: r["recipe"]["start"].get(k) for k in ("drive", "path")}, {"drive": "D", "path": "RTC.COM"})
            self.assertGreater(r["bytes"], 800 * 1024 * 1024)
            png = pngread.read((Path(tmp) / "frames" / r["frames"][0]["file"]).read_bytes())
        self.assertRegex(dos.text(None, png["width"], png["height"], png["pixels"]), r"90-01-01 00:00:3\d")

# RTC.COM: reads the CMOS's year, month, day, hours, minutes and seconds (registers 9, 8, 7,
# 4, 2, 0) and prints each byte's two BCD digits through INT 21h, then a carriage return,
# until a key is down (INT 16h function 1). Assembled from:
#   start: mov al,9 / call show / mov dl,'-' / call put ... mov al,0 / call show
#          mov dl,13 / call put / mov ah,1 / int 16h / jz start / mov ax,4C00h / int 21h
#   show:  out 70h,al / in al,71h / mov ah,al / shr al,4 / call digit / mov al,ah / and al,0Fh
#   digit: add al,'0' / mov dl,al
#   put:   push ax / mov ah,2 / int 21h / pop ax / ret
RTC = bytes.fromhex(
    "b009e84200b22de85100b008e83800b22de84700b007e82e00b220e83d00b004"
    "e82400b23ae83300b002e81a00b23ae82900b000e81000b20de81f00b401cd16"
    "74beb8004ccd21e670e47188c4c0e804e8040088e0240f043088c250b402cd21"
    "58c3")


if __name__ == "__main__":
    unittest.main()
