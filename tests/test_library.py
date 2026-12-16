"""Dumps are made of a few made-up bytes here; no ROM is read."""

import hashlib
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from picturedisc import library


class ReadTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def zip(self, name, members):
        p = self.dir / name
        with zipfile.ZipFile(p, "w") as z:
            for n, data in members.items():
                z.writestr(n, data)
        return p

    def test_plain_file(self):
        p = self.dir / "Game.nes"
        p.write_bytes(b"NES\x1a" + b"\0" * 60)
        d = library.read(p)
        self.assertEqual((d.name, d.system.id), ("Game.nes", "nes"))
        self.assertEqual(d.sha1, hashlib.sha1(p.read_bytes()).hexdigest())

    def test_zip_is_hashed_by_its_game(self):
        p = self.zip("Game.zip", {"readme.txt": b"hi", "sub/Game.gb": b"game bytes"})
        d = library.read(p)
        self.assertEqual((d.name, d.data, d.system.id), ("Game.gb", b"game bytes", "gb"))
        self.assertEqual(d.sha1, hashlib.sha1(b"game bytes").hexdigest())

    def test_zip_with_two_games(self):
        p = self.zip("Two.zip", {"a.gb": b"a", "b.nes": b"b"})
        with self.assertRaises(library.DumpError):
            library.read(p)
        self.assertEqual(library.read(p, "nes").data, b"b")

    def test_unknown_extension_needs_a_system(self):
        p = self.dir / "game.rom"
        p.write_bytes(b"x")
        self.assertIsNone(library.read(p).system)
        self.assertEqual(library.read(p, "gb").system.id, "gb")

    def test_limits(self):
        p = self.dir / "Big.nes"
        p.write_bytes(b"x" * 100)
        with mock.patch.object(library, "READ_LIMIT", 99), self.assertRaises(library.DumpError):
            library.read(p)
        z = self.zip("Big.zip", {"big.gb": b"x" * 100})
        with mock.patch.object(library, "ZIP_MEMBER_LIMIT", 99), self.assertRaises(library.DumpError):
            library.read(z)

    def test_missing_and_bad_zip(self):
        with self.assertRaises(library.DumpError):
            library.read(self.dir / "gone.nes")
        bad = self.dir / "bad.zip"
        bad.write_bytes(b"not a zip")
        with self.assertRaises(library.DumpError):
            library.read(bad)

    def test_a_playlist_of_disks(self):
        for n, data in (("Game (Side 1).d64", b"one"), ("Game (Side 2).d64", b"two")):
            (self.dir / n).write_bytes(data)
        m3u = library.playlist([self.dir / "Game (Side 1).d64", self.dir / "Game (Side 2).d64"], self.dir / "g.m3u")
        d = library.read(m3u)
        self.assertEqual((d.name, d.data, d.system.id), ("Game (Side 1).d64", b"one", "c64"))
        self.assertEqual(d.sha1, hashlib.sha1(b"one").hexdigest())
        self.assertEqual([x.data for x in d.disks], [b"one", b"two"])
        (self.dir / "rel.m3u").write_text("# sides\nGame (Side 1).d64\n\nGame (Side 2).d64\n")
        self.assertEqual(len(library.read(self.dir / "rel.m3u").disks), 2)
        (self.dir / "x.gb").write_bytes(b"gb")
        for bad in ("", "Game (Side 1).d64\nx.gb\n", "gone.d64\n", "rel.m3u\n"):
            (self.dir / "bad.m3u").write_text(bad)
            with self.subTest(bad), self.assertRaises(library.DumpError):
                library.read(self.dir / "bad.m3u")


class SidesTest(unittest.TestCase):
    def test_side_of(self):
        self.assertEqual(library.side_of("Street Rod (Side 2).d64"), ("street rod", 2))
        self.assertEqual(library.side_of("Mm1 (Side B).d64"), ("mm1", 2))
        self.assertEqual(library.side_of("Curse of the Azure Bonds (Disk 3).d64"), ("curse of the azure bonds", 3))
        self.assertEqual(library.side_of("Game (Disk 1 of 2).d64"), ("game", 1))
        self.assertEqual(library.side_of("Ski Or Die Side2.d64"), ("ski or die", 2))
        self.assertEqual(library.side_of("Katakis Side II.d64"), ("katakis", 2))
        self.assertEqual(library.side_of("Airborne Ranger-side2 Microprose.d64"), ("airborne ranger microprose", 2))
        for name in ("Darkside.d64", "Inside Out.d64", "6 a Side Soccer.t64", "Disk97a.d64", "Disk 847.d64",
                     "Mm2sidee.d64", "Star Ranger-disk.t64", "Street Rod 1.d64", "Disk 2 -.d64"):
            with self.subTest(name):
                self.assertIsNone(library.side_of(name))

    def test_sets(self):
        found = library.sets(["/l/Viz/Viz (Side 2).d64", "/l/Viz/Viz (Side 1).d64", "/l/Other.d64",
                              "/l/Mm1/Mm1 (Side B).d64", "/l/Mm1/Mm1 (Side A).d64", "/l/Mm1/Mm1 (Side C).d64",
                              "/l/Curse/Curse (Disk 2).d64", "/l/Curse/Curse (Disk 3).d64",   # no disk 1
                              "/l/Ski Or Die Side2.d64", "/l/Ski Or Die/Ski Or Die (Side 1).d64"])  # two folders
        self.assertEqual([[p.name for p in s] for s in found],
                         [["Mm1 (Side A).d64", "Mm1 (Side B).d64", "Mm1 (Side C).d64"],
                          ["Viz (Side 1).d64", "Viz (Side 2).d64"]])


if __name__ == "__main__":
    unittest.main()
