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


if __name__ == "__main__":
    unittest.main()
