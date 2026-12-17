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


class DiscTest(unittest.TestCase):
    """A disc is keyed by its first data track, as Redump's DATs and Liner Notes key one. The
    discs are made up here (tests/diskimages.py) under /tmp."""

    def setUp(self):
        import diskimages
        from picturedisc import images
        self.images = images
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.cd = diskimages.raw_track(diskimages.iso({"GAME.EXE": b"MZ" + bytes(62)}))
        self.audio = bytes(range(256)) * 40

    def tearDown(self):
        self.tmp.cleanup()

    def disc(self, folder: Path, data_name="Game (Track 1).bin", audio_name="Game (Track 2).bin",
             cue_name="Game.cue", on_disk=None) -> Path:
        folder.mkdir(parents=True, exist_ok=True)
        (folder / (on_disk or data_name)).write_bytes(self.cd)
        (folder / audio_name).write_bytes(self.audio)
        cue = folder / cue_name
        cue.write_text(f'FILE "{data_name}" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n'
                       f'FILE "{audio_name}" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n')
        return cue

    def test_first_data_track(self):
        pce = 'FILE "W.bin" BINARY\n TRACK 01 AUDIO\nFILE "D.bin" BINARY\n TRACK 02 MODE1/2352\n'
        self.assertEqual(self.images.first_data(pce), "D.bin")
        self.assertEqual(self.images.first_data('FILE "A.bin" BINARY\n TRACK 01 AUDIO\n'), "A.bin")
        self.assertIsNone(self.images.first_data("REM nothing\n"))

    def test_a_cue_is_keyed_by_its_first_data_track(self):
        cue = self.disc(self.dir, on_disk="game (track 1).BIN")   # case differs from the cue's: found
        d = library.read(cue)
        self.assertEqual((d.sha1, d.system), (hashlib.sha1(self.cd).hexdigest(), None))
        (self.dir / "Game (Track 2).bin").unlink()
        with self.assertRaisesRegex(library.DumpError, "isn't there"):
            library.read(cue)

    def test_a_dos_cd_has_one_key_however_it_comes(self):
        want = hashlib.sha1(self.cd).hexdigest()
        cue = self.disc(self.dir / "loose")
        renamed = self.disc(self.dir / "renamed", "CD.BIN", "AUDIO.BIN", "CD.CUE")
        z = self.dir / "Game.zip"
        with zipfile.ZipFile(z, "w") as f:
            for p in sorted((self.dir / "loose").iterdir()):
                f.write(p, f"Game/{p.name}")
        got = [library.read(p, "dos") for p in (cue, renamed, self.dir / "loose", z)]
        self.assertEqual([d.sha1 for d in got], [want] * 4)
        self.assertEqual(got[0].system.id, "dos")
        self.assertEqual(sorted(got[0].files), ["GAME (TRACK 1).BIN", "GAME (TRACK 2).BIN", "GAME.CUE"])
        # An install beside the CD makes it a game of its files.
        (self.dir / "loose" / "GAME.CFG").write_bytes(b"sound=1")
        from picturedisc import dos
        d = library.read(self.dir / "loose", "dos")
        self.assertEqual(d.sha1, dos.manifest(d.files))
        # An ISO on its own is its one track.
        import diskimages
        iso = self.dir / "Game.iso"
        iso.write_bytes(diskimages.iso({"GAME.EXE": b"MZ" + bytes(62)}))
        self.assertEqual(library.read(iso, "dos").sha1, hashlib.sha1(iso.read_bytes()).hexdigest())

    def test_a_scan_reads_a_disc_once(self):
        self.disc(self.dir)
        (self.dir / "Other.iso").write_bytes(b"\0" * 2048)
        # A cue naming an .iso track beside it: the track isn't a game of its own.
        (self.dir / "Two.cue").write_text('FILE "Two.iso" BINARY\n TRACK 01 MODE1/2048\n')
        (self.dir / "Two.iso").write_bytes(b"\0" * 2048)
        self.assertEqual([p.name for p in library.files(self.dir, "dos")], ["Game.cue", "Other.iso", "Two.cue"])
        before = library.stat(self.dir / "Game.cue")
        (self.dir / "Game (Track 2).bin").write_bytes(self.audio + b"x")
        self.assertNotEqual(library.stat(self.dir / "Game.cue"), before)

    def test_a_file_it_may_not_open_is_reported_and_tried_again(self):
        # rime's library lists 401 GB, GBC and NES files a place's user may not open
        # (2026-12-17): one of them stopped the whole scan.
        lib, work = self.dir / "lib", self.dir / "work"
        lib.mkdir()
        (lib / "A.nes").write_bytes(b"NES\x1a" + b"\0" * 60)
        (lib / "B.nes").write_bytes(b"NES\x1a" + b"\1" * 60)
        real = Path.read_bytes

        def shut(path):
            if path.name == "A.nes":
                raise PermissionError(13, "Permission denied")
            return real(path)
        with mock.patch.object(Path, "read_bytes", shut):
            found = library.scan(lib, work)
        self.assertEqual([(Path(f.path).name, f.error) for f in found],
                         [("A.nes", "can't read: Permission denied"), ("B.nes", None)])
        found = library.scan(lib, work)   # opened now, its size and time the same
        self.assertEqual([f.error for f in found], [None, None])
        self.assertTrue(all(f.sha1 for f in found))

    def test_dos_hashes_from_before_disc_keys_are_read_again(self):
        work = self.dir / "work"
        cue = self.disc(self.dir / "lib")
        found = library.scan(self.dir / "lib", work, "dos")
        self.assertEqual([(f.path, f.sha1) for f in found], [(str(cue), hashlib.sha1(self.cd).hexdigest())])
        h = library.Hashes(work)
        e = h.files[f"dos\t{cue}"]
        self.assertEqual(h.get(e.path, "dos", e.size, e.mtime), e)
        e.keyed = 0   # a line written before a CD was keyed by its track
        self.assertIsNone(h.get(e.path, "dos", e.size, e.mtime))
