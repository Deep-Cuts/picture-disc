"""DOS: a game's files, its hash, what starts it, the screen's text and the walker's
answers. No core is loaded; the games are a few made-up files, and the one screen read
is DOSBox Pure's own prompt (fixtures/dos-prompt.png)."""

import io
import tempfile
import unittest
import zipfile
import zlib
from pathlib import Path
from unittest import mock

from picturedisc import core, dos, images, library, run, systems, walk

import diskimages
import pngread

HERE = Path(__file__).parent
EXE = b"MZ" + bytes(62)                                    # a DOS program: no new header
PE = b"MZ" + bytes(58) + (64).to_bytes(4, "little") + b"PE\0\0" + bytes(16)   # a Windows one


def zipped(members: dict[str, bytes], date=(2001, 2, 3, 4, 5, 6), how=zipfile.ZIP_DEFLATED) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", how) as z:
        for name, data in members.items():
            z.writestr(zipfile.ZipInfo(name, date), data)
    return buf.getvalue()


class FilesTest(unittest.TestCase):
    def test_canonical(self):
        files = dos.canonical([("Keen/keen1.exe", EXE), ("Keen/Data/level.dat", b"x"),
                               ("Keen/.DS_Store", b"junk"), ("__MACOSX/Keen/._keen1.exe", b"junk")])
        self.assertEqual(list(files), ["DATA/LEVEL.DAT", "KEEN1.EXE"])
        with self.assertRaises(ValueError):
            dos.canonical([("a.exe", EXE), ("A.EXE", EXE)])
        with self.assertRaises(ValueError):
            dos.canonical([("__MACOSX/x", b"")])

    def test_one_hash_however_packed(self):
        members = {"GAME/GAME.EXE": EXE, "GAME/DATA.DAT": b"data"}
        with tempfile.TemporaryDirectory() as tmp:
            a, b, folder = Path(tmp, "a.zip"), Path(tmp, "b.zip"), Path(tmp, "game")
            a.write_bytes(zipped(members))
            b.write_bytes(zipped({k.lower(): v for k, v in reversed(members.items())},
                                 date=(1999, 1, 1, 0, 0, 0), how=zipfile.ZIP_STORED))
            folder.mkdir()
            (folder / "game.exe").write_bytes(EXE)
            (folder / "data.dat").write_bytes(b"data")
            dumps = [library.read(p) for p in (a, b, folder)]
        self.assertEqual({d.sha1 for d in dumps}, {dumps[0].sha1})
        self.assertEqual({d.data for d in dumps}, {dumps[0].data})   # the zip the core gets, too
        self.assertEqual({d.system.id for d in dumps}, {"dos"})

    def test_dosz_is_stored_and_dated(self):
        data = dos.dosz({"B.DAT": b"b", "A.EXE": EXE})
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            infos = z.infolist()
        self.assertEqual([i.filename for i in infos], ["A.EXE", "B.DAT"])
        self.assertEqual({(i.compress_type, i.date_time) for i in infos}, {(zipfile.ZIP_STORED, dos.DATE)})
        self.assertEqual(dos.from_dosz(data), {"A.EXE": EXE, "B.DAT": b"b"})

    def test_manifest(self):
        import hashlib
        line = f"A.EXE\t{len(EXE)}\t{hashlib.sha1(EXE).hexdigest()}\n"
        self.assertEqual(dos.manifest({"A.EXE": EXE}), hashlib.sha1(line.encode()).hexdigest())

    def test_library(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            (tmp / "dos.zip").write_bytes(zipped({"GAME.EXE": EXE}))
            (tmp / "win.zip").write_bytes(zipped({"SETUP.TXT": b"", "WIN.EXE": PE}))
            (tmp / "nes.zip").write_bytes(zipped({"game.nes": b"NES\x1a" + bytes(60), "x.exe": EXE}))
            (tmp / "game.dosz").write_bytes(zipped({"GAME.EXE": EXE}))
            self.assertEqual(library.read(tmp / "dos.zip").system.id, "dos")
            self.assertEqual(library.read(tmp / "game.dosz").system.id, "dos")
            self.assertEqual(library.read(tmp / "nes.zip").system.id, "nes")
            with self.assertRaises(library.NoGame):
                library.read(tmp / "win.zip")
            with self.assertRaises(library.DumpError):
                library.read(tmp / "win.zip", "dos")
            folder = tmp / "games" / "keen"
            (folder / "sub").mkdir(parents=True)
            (folder / "keen.exe").write_bytes(EXE)
            (folder / "sub" / "other.exe").write_bytes(EXE)
            with self.assertRaises(library.NoGame):
                library.read(folder, "nes")
            found = [p.relative_to(tmp).as_posix() for p in library.files(tmp, "dos")]
            self.assertEqual(found, ["dos.zip", "game.dosz", "nes.zip", "win.zip", "games/keen"])
            before = library.stat(folder)
            (folder / "sub" / "other.exe").write_bytes(EXE + b"x")
            self.assertNotEqual(library.stat(folder), before)


class NamedTest(unittest.TestCase):
    def test_a_scan_keeps_the_programs(self):
        """A scan keeps a DOS game's programs as DOS.dat names them, and reads again a game
        it read before it did."""
        import json
        import zlib
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            (tmp / "lib").mkdir()
            (tmp / "lib" / "game.zip").write_bytes(zipped({"GAME.EXE": EXE, "SETUP.EXE": EXE + b"s"}))
            work = tmp / "work"
            found = library.scan(tmp / "lib", work, "dos")
            self.assertEqual(found[0].programs, [f"{zlib.crc32(EXE):08x}:{len(EXE)}"])
            self.assertEqual(library.Hashes(work).programs(), {found[0].sha1: found[0].programs})
            path = work / "hashes.jsonl"
            old = json.loads(path.read_text())
            del old["programs"]
            path.write_text(json.dumps(old) + "\n")
            self.assertIsNone(library.Hashes(work).get(old["path"], "dos", old["size"], old["mtime"]))
            self.assertEqual(library.scan(tmp / "lib", work, "dos")[0].programs, found[0].programs)


class StartTest(unittest.TestCase):
    def test_programs(self):
        files = {"GAME.EXE": EXE, "WIN.EXE": PE, "SETUP.EXE": EXE, "INSTALL.BAT": b"", "README.COM": EXE,
                 "SOURCE/GAME.EXE": EXE, "BATLINKS/GAME.BAT": b"", "DOS4GW.EXE": EXE, "DATA.DAT": b""}
        self.assertEqual(dos.programs(files), ["GAME.EXE"])
        self.assertEqual(dos.choose(files, "x.zip"), ("GAME.EXE", "the only program"))

    def test_a_batch_that_runs_the_rest(self):
        files = {"KILO.BAT": b"@echo off\r\nkfile0\r\n", "KFILE0.EXE": EXE, "KFILE1.EXE": EXE}
        self.assertEqual(dos.choose(files, "kiloblas.zip")[0], "KILO.BAT")

    def test_nearest_named_and_launchers(self):
        self.assertEqual(dos.choose({"GAME.EXE": EXE, "BIN/EDIT2.EXE": EXE}, "x")[0], "GAME.EXE")
        self.assertEqual(dos.choose({"KEEN1.EXE": EXE, "KEENED.EXE": EXE}, "Keen1 (1990).zip")[1], "named as the dump is")
        self.assertEqual(dos.choose({"START.BAT": b"", "TOOL.EXE": EXE}, "x")[1], "named START")
        with self.assertRaises(dos.NoStart) as e:
            dos.choose({"A.EXE": EXE, "B.EXE": EXE}, "x")
        self.assertEqual(e.exception.programs, ["A.EXE", "B.EXE"])
        with self.assertRaises(dos.NoStart):
            dos.choose({"README.TXT": b""}, "x")

    def test_dos_dat_names_the_start(self):
        """Of several programs the other rules leave, the one DOS.dat names (by crc32:size) starts;
        never over an earlier rule, and not when it names two or none."""
        main, editor = EXE + b"main", EXE + b"map editor"
        files = {"GAMES/LW/LW.EXE": main, "GAMES/LW/LWMAP.EXE": editor}
        self.assertEqual(dos.key(main), f"{zlib.crc32(main):08x}:{len(main)}")
        self.assertEqual(dos.choose(files, "x", {dos.key(main), "00000000:1"}),
                         ("GAMES/LW/LW.EXE", "the one DOS.dat names"))
        self.assertEqual(dos.choose(files, "liquid war.zip", {dos.key(main)})[0], "GAMES/LW/LW.EXE")  # a long name
        for named in (set(), {"00000000:1"}, {dos.key(main), dos.key(editor)}):
            with self.assertRaises(dos.NoStart):
                dos.choose(files, "x", named)
        # Deeper than the rest, still the one it names.
        deep = {"GAMES/LW/LWMAP.EXE": editor, "GAMES/LW/LWTOOL.EXE": EXE, "GAMES/LW/BIN/LW.EXE": main}
        self.assertEqual(dos.choose(deep, "x", {dos.key(main)})[0], "GAMES/LW/BIN/LW.EXE")
        # The earlier rules win: one program nearest the top, a launcher.
        self.assertEqual(dos.choose({"GAME.EXE": EXE, "BIN/EDIT.EXE": main}, "x", {dos.key(main)})[0], "GAME.EXE")
        self.assertEqual(dos.choose({"START.BAT": b"", "TOOL.EXE": main}, "x", {dos.key(main)})[1], "named START")
        data, s = dos.launch(files, "x", named=frozenset({dos.key(main)}))
        self.assertEqual((s.path, s.why), ("GAMES\\LW\\LW.EXE", "the one DOS.dat names"))
        self.assertIn(b"LW.EXE\r\n", dos.from_dosz(data)["DOSBOX.BAT"])

    def test_start(self):
        files = {"GAMES/LW/LW.EXE": EXE, "GAMES/LW/LWMAP.EXE": EXE}
        s = dos.start(files, "x", "games\\lw\\lw.exe -nosound")
        self.assertEqual((s.how, s.path, s.args), ("script", "GAMES\\LW\\LW.EXE", "-nosound"))
        with self.assertRaises(dos.NoStart):
            dos.start(files, "x", "GAMES\\LW\\NONE.EXE")
        conf = dos.start({"DOSBOX.CONF": b"[autoexec]\r\nA.EXE\r\n", "A.EXE": EXE, "B.EXE": EXE}, "x")
        self.assertEqual((conf.how, conf.options), ("conf", {"dosbox_pure_conf": "inside"}))
        # A conf that runs nothing only sets the machine up: the program is chosen as ever.
        settings = dos.start({"DOSBOX.CONF": b"[cpu]\r\ncycles=max\r\n[autoexec]\r\n# none\r\n", "A.EXE": EXE}, "x")
        self.assertEqual((settings.how, settings.path, settings.options),
                         ("program", "A.EXE", {"dosbox_pure_conf": "inside"}))
        self.assertEqual(dos.start({"DOSBOX.BAT": b"", "A.EXE": EXE, "B.EXE": EXE}, "x").how, "bat")

    def test_launch(self):
        data, s = dos.launch({"GAMES/KILO/KILO.BAT": b"kfile0", "GAMES/KILO/KFILE0.EXE": EXE}, "x")
        files = dos.from_dosz(data)
        self.assertEqual(files["DOSBOX.BAT"], b"@echo off\r\n\\PDCLOCK.COM\r\ncd \\GAMES\\KILO\r\ncall KILO.BAT\r\n")
        self.assertEqual(files["PDCLOCK.COM"], dos.CLOCK)
        self.assertEqual(s.recipe(), {"how": "program", "path": "GAMES\\KILO\\KILO.BAT", "args": ""})
        data, s = dos.launch({"DOSBOX.BAT": b"mine", "A.EXE": EXE}, "x")
        self.assertEqual(dos.from_dosz(data)["DOSBOX.BAT"], b"@\\PDCLOCK.COM\r\nmine")
        self.assertEqual(dos.batch(dos.Start("program", "GAME.EXE")),
                         b"@echo off\r\n\\PDCLOCK.COM\r\ncd \\\r\nGAME.EXE\r\n")
        data, s = dos.launch({"DOSBOX.CONF": b"[cpu]\ncycles=max\n[autoexec]\nmount c .\nA.EXE\n", "A.EXE": EXE}, "x")
        self.assertEqual(dos.from_dosz(data)["DOSBOX.CONF"],
                         b"[cpu]\r\ncycles=max\r\n[autoexec]\r\n@C:\\PDCLOCK.COM\r\n@C:\r\nmount c .\r\nA.EXE\r\n")
        self.assertEqual(s.recipe(), {"how": "conf", "path": "", "args": ""})
        data, s = dos.launch({"DOSBOX.CONF": b"[cpu]\ncycles=max\n", "A.EXE": EXE}, "x")
        self.assertEqual(dos.from_dosz(data)["DOSBOX.BAT"], b"@echo off\r\n\\PDCLOCK.COM\r\ncd \\\r\nA.EXE\r\n")
        self.assertEqual(dos.from_dosz(data)["DOSBOX.CONF"], b"[cpu]\ncycles=max\n")

    def test_autoexec(self):
        self.assertTrue(dos.autoexec(b"[autoexec]\r\nGAME\r\n"))
        self.assertTrue(dos.autoexec(b"[ AUTOEXEC ]\nGAME\n"))
        self.assertFalse(dos.autoexec(b"[cpu]\ncycles=max\n[autoexec]\n# Lines here run\n\n"))
        self.assertFalse(dos.autoexec(b"[cpu]\ncore=auto\n"))

    def test_clock(self):
        # mov ah,1; xor cx,cx; xor dx,dx; int 1Ah; mov ah,2Bh; mov cx,1990; mov dx,0101h;
        # int 21h; mov ax,4C00h; int 21h
        self.assertEqual(dos.CLOCK.hex(" "), "b4 01 31 c9 31 d2 cd 1a b4 2b b9 c6 07 ba 01 01 cd 21 b8 00 4c cd 21")
        # The core's own clock (the CMOS) is pinned to the same day.
        self.assertEqual(systems.SYSTEMS["dos"].clock, "%04d-%02d-%02d" % dos.CLOCK_DATE)
        self.assertEqual(run.wiring(systems.SYSTEMS["dos"], "x", None, True), {
            "clock": "1990-01-01", "content_name": "game.dosz"})
        self.assertNotIn("clock", run.wiring(systems.SYSTEMS["dos"], "x", None, False))


class ImagesTest(unittest.TestCase):
    """A game on its disk images (images.py, dos.drives): made here by tests/diskimages.py,
    as no freely licensed DOS game comes on one."""

    def test_iso_and_raw_track(self):
        cd = diskimages.iso({"GAME.EXE": EXE * 50, "README.TXT": b"hi"})
        self.assertEqual(images.iso_files(cd), {"GAME.EXE": EXE * 50, "README.TXT": b"hi"})
        self.assertEqual(images.iso_files(diskimages.raw_track(cd), 2352, 16)["GAME.EXE"], EXE * 50)
        with self.assertRaises(ValueError):
            images.iso_files(bytes(40 * 2048))

    def test_cue(self):
        cue = 'FILE "Game (Track 1).bin" BINARY\n  TRACK 01 MODE1/2352\nFILE "T2.BIN" BINARY\n  TRACK 02 AUDIO\n'
        self.assertEqual(images.cue_tracks(cue), [("Game (Track 1).bin", "MODE1/2352"), ("T2.BIN", "AUDIO")])
        files = {"CD/GAME.CUE": cue.encode(), "CD/GAME (TRACK 1).BIN": diskimages.raw_track(diskimages.iso({"A.EXE": EXE})),
                 "CD/T2.BIN": bytes(2352)}
        self.assertEqual(images.cue_files(cue, files, "CD/"), ["CD/GAME (TRACK 1).BIN", "CD/T2.BIN"])
        self.assertEqual(images.cd_files("CD/GAME.CUE", files), {"A.EXE": EXE})
        with self.assertRaises(ValueError):
            images.cd_files("CD/GAME.CUE", {"CD/GAME.CUE": cue.encode()})

    def test_floppy(self):
        disk = diskimages.floppy({"GAME.EXE": EXE * 20, "DATA.DAT": bytes(1500)})
        self.assertTrue(images.floppy(len(disk)))
        self.assertFalse(images.floppy(len(disk) + 512))
        self.assertEqual(images.fat_files(disk), {"DATA.DAT": bytes(1500), "GAME.EXE": EXE * 20})
        with self.assertRaises(ValueError):
            images.fat_files(bytes(len(disk)))

    def test_a_program_on_the_cd(self):
        files = {"GAME.ISO": diskimages.iso({"SETUP.EXE": EXE, "PLAY.EXE": EXE}), "README.TXT": b""}
        self.assertTrue(dos.startable(files))
        s = dos.start(files, "x")
        self.assertEqual((s.how, s.drive, s.path), ("program", "D", "PLAY.EXE"))
        self.assertEqual(s.recipe(), {"how": "program", "path": "PLAY.EXE", "args": "", "drive": "D",
                                      "mounts": [["D", "GAME.ISO", "iso"]]})
        self.assertEqual(dos.batch(s), b"@echo off\r\n\\PDCLOCK.COM\r\nIMGMOUNT D \\GAME.ISO -t iso\r\nD:\r\ncd \\\r\nPLAY.EXE\r\n")
        self.assertEqual(dos.program_keys(files), [f"{zlib.crc32(EXE):08x}:{len(EXE)}"])

    def test_the_games_own_files_first(self):
        # An install beside its CD: the installed program starts, the CD mounted for it.
        files = {"GAME/GAME.EXE": EXE, "GAME/GAME.CFG": b"", "CD/GAME.CUE": b'FILE "GAME.ISO" BINARY\n TRACK 01 MODE1/2048\n',
                 "CD/GAME.ISO": diskimages.iso({"INSTALL.EXE": EXE})}
        s = dos.start(files, "x")
        self.assertEqual((s.drive, s.path, [m.path for m in s.mounts]), ("C", "GAME\\GAME.EXE", ["CD/GAME.CUE"]))
        self.assertEqual(dos.batch(s).split(b"\r\n")[2:4], [b"IMGMOUNT D \\CD\\GAME.CUE -t iso", b"cd \\GAME"])

    def test_a_floppy(self):
        files = {"DISK1.IMA": diskimages.floppy({"GAME.EXE": EXE}), "DISK.IMG": bytes(10 * 1024 * 1024)}
        s = dos.start(files, "x")
        self.assertEqual((s.drive, s.path, [m.path for m in s.mounts]), ("A", "GAME.EXE", ["DISK1.IMA"]))
        booter = {"BOOT.IMG": diskimages.floppy({}, diskimages.BOOTED)}
        s = dos.start(booter, "x")
        self.assertEqual((s.how, s.recipe()["mounts"]), ("boot", [["A", "BOOT.IMG", "floppy"]]))
        self.assertEqual(dos.batch(s), b"@echo off\r\n\\PDCLOCK.COM\r\nBOOT \\BOOT.IMG\r\n")
        self.assertTrue(dos.startable(booter))
        self.assertFalse(dos.startable({"DISK.IMG": bytes(10 * 1024 * 1024)}))

    def test_a_script_names_a_drive(self):
        files = {"GAME.ISO": diskimages.iso({"A.EXE": EXE, "B.EXE": EXE})}
        with self.assertRaises(dos.NoStart):
            dos.start(files, "x")
        s = dos.start(files, "x", "d:\\b.exe /nosound")
        self.assertEqual((s.how, s.drive, s.path, s.args), ("script", "D", "B.EXE", "/nosound"))
        with self.assertRaises(dos.NoStart):
            dos.start(files, "x", "D:\\C.EXE")

    def test_an_unreadable_image_is_still_mounted(self):
        files = {"GAME.EXE": EXE, "GAME.ISO": bytes(40 * 2048)}
        self.assertEqual([(m.letter, m.files) for m in dos.drives(files)], [("D", {})])
        self.assertEqual(dos.start(files, "x").path, "GAME.EXE")

    def test_the_library_reads_images(self):
        with tempfile.TemporaryDirectory() as tmp:
            iso = Path(tmp) / "Game.iso"
            iso.write_bytes(diskimages.iso({"GAME.EXE": EXE}))
            (Path(tmp) / "inst").mkdir()
            (Path(tmp) / "inst" / "DISK1.IMG").write_bytes(diskimages.floppy({"GAME.EXE": EXE}))
            dump = library.read(iso, "dos")
            self.assertEqual((dump.system.id, sorted(dump.files)), ("dos", ["GAME.ISO"]))
            self.assertIsNone(library.read(iso).system)   # a CD of any system: it needs --system dos
            self.assertEqual(sorted(p.name for p in library.files(Path(tmp), "dos")), ["Game.iso", "inst"])


class OnDiskTest(unittest.TestCase):
    """A CD image over dos.UNPACKED (845c0baf): a file of dos.BIG or more stays on disk
    (dos.OnDisk), is hashed and zipped a piece at a time, and its CD's files are read from
    it as needed. BIG is made small here, so small images stand in for big ones."""

    def setUp(self):
        patch = mock.patch.object(dos, "BIG", 4096)
        patch.start()
        self.addCleanup(patch.stop)
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__("shutil").rmtree(self.tmp))

    def test_on_disk(self):
        f = self.tmp / "big.bin"
        f.write_bytes(bytes(range(256)) * 40)
        d = dos.OnDisk(f, 100, 5000)
        whole = f.read_bytes()[100:5100]
        self.assertEqual((len(d), bytes(d), d[3:9], d[0], d[-1], d[4990:9000]),
                         (5000, whole, whole[3:9], whole[0], whole[-1], whole[4990:]))
        self.assertEqual(b"".join(d.chunks(777)), whole)
        self.assertEqual(dos.sha1_of(d), dos.sha1_of(whole))
        self.assertEqual(dos.key(d), dos.key(whole))

    def test_a_folder_with_a_big_image(self):
        game = self.tmp / "game"
        game.mkdir()
        cd = diskimages.iso({"GAME.EXE": EXE, "MOVIE.DAT": bytes(range(256)) * 32})
        (game / "GAME.ISO").write_bytes(cd)
        (game / "README.TXT").write_bytes(b"hi")
        files = dos.canonical(dos.unpack(game))
        self.assertIsInstance(files["GAME.ISO"], dos.OnDisk)
        self.assertIsInstance(files["README.TXT"], bytes)
        read = {"GAME.ISO": cd, "README.TXT": b"hi"}
        self.assertEqual(dos.manifest(files), dos.manifest(read))   # the same hash, however held
        out = io.BytesIO()
        dos.write_dosz(files, out)
        self.assertEqual(out.getvalue(), dos.dosz(read))           # the same zip, byte for byte
        on_cd = dos.drives(files)[0].files
        self.assertIsInstance(on_cd["MOVIE.DAT"], dos.OnDisk)      # a big file on the CD isn't read
        self.assertEqual(bytes(on_cd["MOVIE.DAT"]), bytes(range(256)) * 32)
        self.assertEqual(on_cd["GAME.EXE"], EXE)
        self.assertEqual(dos.start(files, "x").path, "GAME.EXE")

    def test_an_image_alone_and_a_raw_track(self):
        cd = diskimages.iso({"GAME.EXE": EXE, "MOVIE.DAT": bytes(range(256)) * 32})
        iso = self.tmp / "Game.iso"
        iso.write_bytes(cd)
        dump = library.read(iso, "dos")
        self.assertEqual(dump.sha1, __import__("hashlib").sha1(cd).hexdigest())   # its first data track
        self.assertEqual(dump.data, b"")   # the zip is written for the core, not held
        raw = self.tmp / "Game.bin"
        raw.write_bytes(diskimages.raw_track(cd))
        (self.tmp / "Game.cue").write_bytes(b'FILE "Game.bin" BINARY\r\n  TRACK 01 MODE1/2352\r\n')
        files = dos.canonical(dos.unpack(self.tmp / "Game.cue"))
        movie = dos.drives(files)[0].files["MOVIE.DAT"]
        self.assertIsInstance(movie, images.Part)
        self.assertEqual((bytes(movie), movie[3000:3010], b"".join(movie.chunks(1000))),
                         (bytes(range(256)) * 32, (bytes(range(256)) * 32)[3000:3010], bytes(range(256)) * 32))
        self.assertEqual(library.read(self.tmp / "Game.cue", "dos").sha1,
                         __import__("hashlib").sha1(raw.read_bytes()).hexdigest())

    def test_a_zip(self):
        big = bytes(range(256)) * 20
        path = self.tmp / "game.zip"
        with zipfile.ZipFile(path, "w") as z:
            z.writestr(zipfile.ZipInfo("GAME.ISO"), big, compress_type=zipfile.ZIP_STORED)
            z.writestr("GAME.EXE", EXE, compress_type=zipfile.ZIP_DEFLATED)
            z.writestr("PACKED.DAT", big, compress_type=zipfile.ZIP_DEFLATED)
        files = dict(dos.unpack(path))
        self.assertIsInstance(files["GAME.ISO"], dos.OnDisk)    # stored: read where it lies
        self.assertEqual(bytes(files["GAME.ISO"]), big)
        self.assertEqual(files["PACKED.DAT"], big)              # compressed: read, counted as read

    def test_limits(self):
        game = self.tmp / "game"
        game.mkdir()
        (game / "GAME.EXE").write_bytes(EXE + bytes(200))
        (game / "A.ISO").write_bytes(bytes(5000))
        (game / "B.ISO").write_bytes(bytes(5000))
        with mock.patch.object(dos, "ON_DISK", 9000), self.assertRaisesRegex(ValueError, "disk images"):
            dos.unpack(game)
        with mock.patch.object(dos, "UNPACKED", 100), self.assertRaisesRegex(ValueError, "unpacked"):
            dos.unpack(game)   # GAME.EXE is read: it counts
        (self.tmp / "C.ISO").write_bytes(diskimages.iso({"GAME.EXE": EXE}))
        with mock.patch.object(library, "READ_LIMIT", 100):   # an image over it is still read, as DOS
            self.assertEqual(library.read(self.tmp / "C.ISO", "dos").system.id, "dos")


class DpmiTest(unittest.TestCase):
    """CWSDPMI.EXE goes beside a DJGPP program in a dump that has none."""
    STUB = b"MZ" + bytes(510) + b"go32stub, v 2.05T" + bytes(51) + b"CWSDPMI.EXE" + bytes(100)
    HOST = b"MZ cwsdpmi"

    def test_djgpp(self):
        self.assertTrue(dos.djgpp(self.STUB))
        self.assertFalse(dos.djgpp(EXE))
        self.assertFalse(dos.djgpp(bytes(3000) + self.STUB))   # only the stub, at the start

    def test_folders(self):
        files = {"GAMES/EMPONG/EMPONG.EXE": self.STUB, "GAMES/EMPONG/TOOL.EXE": EXE, "PLAY.EXE": self.STUB,
                 "BATLINKS/EMPONG.BAT": b""}
        self.assertEqual(dos.dpmi_folders(files), ["", "GAMES/EMPONG"])
        self.assertEqual(dos.dpmi_folders(dict(files, **{"BIN/CWSDPMI.EXE": self.HOST})), [])
        self.assertEqual(dos.dpmi_folders({"GAME.EXE": EXE}), [])

    def test_launch_adds_it(self):
        import hashlib
        files = {"GAMES/EMPONG/EMPONG.EXE": self.STUB}
        data, s = dos.launch(files, "empong.zip", dpmi=self.HOST)
        self.assertEqual(dos.from_dosz(data)["GAMES/EMPONG/CWSDPMI.EXE"], self.HOST)
        self.assertEqual(s.recipe(), {"how": "program", "path": "GAMES\\EMPONG\\EMPONG.EXE", "args": "",
                                      "added": {"GAMES\\EMPONG\\CWSDPMI.EXE": hashlib.sha1(self.HOST).hexdigest()}})
        data, s = dos.launch(files, "empong.zip")   # no host to hand: as it is
        self.assertNotIn("GAMES/EMPONG/CWSDPMI.EXE", dos.from_dosz(data))
        self.assertNotIn("added", s.recipe())
        # A dump that has its own keeps it, and its zip is what it was.
        own = dict(files, **{"GAMES/EMPONG/CWSDPMI.EXE": b"theirs"})
        self.assertEqual(dos.launch(own, "x", dpmi=self.HOST)[0], dos.launch(own, "x")[0])

    def test_the_host_in_the_cores_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertIsNone(dos.dpmi_host(tmp))
            (Path(tmp) / "CWSDPMI.EXE").write_bytes(self.HOST)
            self.assertIsNone(dos.dpmi_host(tmp), "not the pinned one")
            with mock.patch.dict(dos.CWSDPMI, exe_sha1=__import__("hashlib").sha1(self.HOST).hexdigest()):
                self.assertEqual(dos.dpmi_host(tmp), self.HOST)

    def test_mistral_without_its_host_runs_as_mistral(self):
        """Mistral's package has CWSDPMI.EXE beside GAME.EXE, as the pinned one: taken out and
        added back by the runner, the core gets the very zip it got."""
        rom = HERE / "roms" / "mistral" / "mistral.zip"
        files = dos.canonical(dos.unpack(rom))
        host = files.pop("GAMES/MISTRAL/CWSDPMI.EXE")
        self.assertEqual(__import__("hashlib").sha1(host).hexdigest(), dos.CWSDPMI["exe_sha1"])
        self.assertEqual(dos.dpmi_folders(files), ["GAMES/MISTRAL"])
        self.assertEqual(dos.launch(files, "mistral.zip", dpmi=host)[0],
                         dos.launch(dos.canonical(dos.unpack(rom)), "mistral.zip")[0])


class TextTest(unittest.TestCase):
    def setUp(self):
        png = pngread.read((HERE / "fixtures" / "dos-prompt.png").read_bytes())
        self.w, self.h, self.px = png["width"], png["height"], png["pixels"]

    def test_reads_the_prompt(self):
        text = dos.text(None, self.w, self.h, self.px)
        self.assertIn("Welcome to DOSBox Pure", text)
        self.assertIn("Load error: no DPMI - Get csdpmi*b.zip", text)
        self.assertRegex(text, r"(?m)^C:\\GAMES\\EMPONG>$")
        self.assertTrue(walk.machine_text(text, walk.DOS_SAID))

    def test_a_framed_page_of_words_is_text(self):
        # The banner's box-drawing frame counts for neither letters nor picture.
        glyphs, filled = dos.letters(self.px, self.w, self.h)
        self.assertEqual(glyphs, filled)
        self.assertTrue(dos.FONT[16] and dos.BOX[16].isdisjoint(dos.FONT[16]))

    def test_a_picture_is_not(self):
        noise = [(x * 7919 + y * 104729) % 0xFFFFFF for y in range(self.h) for x in range(self.w)]
        glyphs, filled = dos.letters(noise, self.w, self.h)
        self.assertEqual(glyphs, 0)
        self.assertGreater(filled, 1000)
        self.assertEqual(dos.text(None, self.w, self.h, noise), "")
        self.assertEqual(dos.letters([0] * (self.w * self.h), self.w, self.h), (0, 0))

    def test_what_changed(self):
        # A poke's two screens: the words of the prompt moving, or a few cells of anything
        # else (a player on a board, ZZT's), told apart (pick.Session._words).
        self.assertEqual(dos.changed_words(self.px, self.px, self.w, self.h), (0, 0))
        scrolled = self.px[16 * self.w:] + self.px[:16 * self.w]
        words, rest = dos.changed_words(self.px, scrolled, self.w, self.h)
        self.assertGreater(words, rest)
        player = list(self.px)
        for y in range(self.h - 32, self.h - 16):        # a cell drawn on the empty bottom row
            for x in range(320, 328):
                player[y * self.w + x] = 0xFFFF55
        self.assertEqual(dos.changed_words(self.px, player, self.w, self.h), (0, 1))

    def test_heights(self):
        self.assertEqual(dos.heights(350), (14,))
        self.assertEqual(dos.heights(200), (8,))
        self.assertEqual(dos.heights(600), (16, 8))


class WalkTest(unittest.TestCase):
    def ask(self, text):
        w = walk.WALKS["dos"]
        return walk.prompts(text, w.keyed, w.keyboard)

    def test_sound_card_menu(self):
        menu = "Select Sound Driver:\n1) IBM Sound\n2) Ad lib Sound Board\n3) OPL2LPT on LPT1\n4) No Sound"
        self.assertEqual(self.ask(menu)[:2], [("k:2", 6), ("k:1", 6)])
        self.assertEqual(self.ask("1. PC Speaker\n2. Sound Blaster\n3. None")[0], ("k:2", 6))

    def test_keyed_words(self):
        self.assertEqual(self.ask("Game controller: K)eyboard, M)ouse?"), [("k:k", 6)])
        self.assertEqual(self.ask("(C)olor or (M)onochrome?")[0], ("k:c", 6))
        self.assertEqual(self.ask("Pick a command:\n W  World:\n P  Play\n Q  Quit"), [("k:p", 6)])
        self.assertEqual(self.ask("A PLAY ON WORDS"), [])

    def test_menus_take_return(self):
        self.assertEqual(self.ask("Invisible affairs\nPlay Game\nCredits\nQuit")[0], ("k:return", 6))

    def test_the_prompt_is_the_machine(self):
        for said in ("C:\\>", "C:\\GAMES\\KILO>", "Bad command or file name", "Abort, Retry, Fail?"):
            self.assertTrue(walk.machine_text(said, walk.DOS_SAID), said)
        self.assertFalse(walk.machine_text("Press any key to start", walk.DOS_SAID))


class BatchTest(unittest.TestCase):
    def test_a_script_without_presses_is_walked(self):
        from picturedisc import batch
        with tempfile.TemporaryDirectory() as tmp:
            start, presses, bad = Path(tmp, "a.json"), Path(tmp, "b.json"), Path(tmp, "c.json")
            start.write_text('{"start": "GAMES\\\\LW\\\\LW.EXE", "note": "two programs"}')
            presses.write_text('{"inputs": [[100, "k:return", 6]]}')
            bad.write_text("{")
            self.assertTrue(batch.walked(None, "dos"))
            self.assertTrue(batch.walked(start, "dos"))
            self.assertFalse(batch.walked(presses, "dos"))
            self.assertFalse(batch.walked(bad, "dos"))
            self.assertFalse(batch.walked(None, "nes"))
            self.assertEqual(run.read_script(start)["start"], "GAMES\\LW\\LW.EXE")


class RunTest(unittest.TestCase):
    def test_system(self):
        s = systems.SYSTEMS["dos"]
        self.assertEqual((s.core, s.content, s.boot_state, s.font), ("dosbox_pure", "game.dosz", False, "dos"))
        self.assertEqual(run.content_name(s, "Keen (1990).zip"), "game.dosz")
        self.assertEqual(s.pokes, (("right", "left"), ("up", "down")))
        self.assertEqual(s.goes_on, (("up", "down"),))

    def test_errors(self):
        e = run._classify(dos.NoStart("2 programs", ["A.EXE", "B.EXE"]))
        self.assertEqual((e["error"], e["programs"]), ("launch", ["A.EXE", "B.EXE"]))
        png = pngread.read((HERE / "fixtures" / "dos-prompt.png").read_bytes())
        frame = mock.Mock(width=png["width"], height=png["height"])
        fake = mock.Mock(frame=frame)
        with mock.patch("picturedisc.frames.to_rgb", return_value=png["pixels"]):
            e = run._classify(run.NeverRan(fake, systems.SYSTEMS["dos"]))
        self.assertEqual(e["error"], "never ran")
        self.assertIn("the screen said: Load error: no DPMI", e["detail"])

    def test_save_reloads(self):
        """With reload, a state is restored as soon as it is saved."""
        c = core.Core.__new__(core.Core)
        c.reload, c.lib, c._quiet = True, mock.Mock(), mock.Mock()
        c.lib.retro_serialize_size.return_value = 4
        c.lib.retro_serialize.return_value = True
        c.lib.retro_unserialize.return_value = True
        c.save()
        c.lib.retro_unserialize.assert_called_once()
        self.assertTrue(systems.SYSTEMS["dos"].reload)

    def test_the_pinned_clock_runs_with_the_frames(self):
        """The pinned time() moves a second every clock_rate frames, between frames and once
        the core's thread is quiet; a state takes its frame count with it."""
        c = core.Core.__new__(core.Core)
        c.clock = c._now = 631152000
        c._line, c.clock_rate, c.reload, c._quiet = 0, 70.0, True, mock.Mock()
        seen = []
        for line in range(1, 142):
            c._tick(line)
            seen.append(c._seconds(None))
        self.assertEqual((seen[0], seen[69], seen[70], seen[140]), (631152000, 631152000, 631152001, 631152002))
        self.assertEqual(c._quiet.call_count, 2)
        out = __import__("ctypes").c_int64()
        self.assertEqual(c._seconds(__import__("ctypes").addressof(out)), 631152002)
        self.assertEqual(out.value, 631152002)
        c.lib = mock.Mock()
        c.lib.retro_serialize_size.return_value = 4
        c.lib.retro_serialize.return_value = True
        c.lib.retro_unserialize.return_value = True
        state = c.save()
        self.assertEqual(len(state), 4 + 8)
        c._tick(1000)
        c.held = False
        c.restore(state)
        self.assertEqual((c._line, c._now), (141, 631152002))
        self.assertEqual(c.lib.retro_unserialize.call_args[0][1], 4)

    def test_got_slots(self):
        """The GOT slots of a library's imports, from its ELF file; nothing from anything else."""
        self.assertEqual(core.got_slots(HERE / "fixtures" / "dos-prompt.png", ("time",)), {})
        so = core.Path(core.__file__)
        self.assertEqual(core.got_slots(so, ("time",)), {})

    def test_restore_revives(self):
        """A state that won't restore at the prompt does after a reset, once the game runs."""
        c = core.Core.__new__(core.Core)
        c.held, c.revive, c.reload = False, 50, False
        tries = []
        c.lib = mock.Mock()
        c.lib.retro_unserialize.side_effect = lambda buf, n: (tries.append(n), len(tries) >= 3)[1]
        c.run = mock.Mock()
        c.restore(b"state")
        c.lib.retro_reset.assert_called_once()
        self.assertEqual(c.run.call_count, 2 * core.REVIVE_EVERY)
        c.revive, tries[:] = 0, []
        c.lib.retro_unserialize.side_effect = lambda buf, n: False
        with self.assertRaises(core.CoreError):
            c.restore(b"state")


if __name__ == "__main__":
    unittest.main()


class Upright:
    """A made-up DOS screen, 320 by 200, with something moving by itself in its top corner:
    with `snake`, a snake heading right that up and down turn, going on that way when let
    go (NGE Nibbles'); else a menu whose bar up and down move a row, blinking where it
    stands (Mirror Magic's, Mistral Report's). Right and left do nothing."""

    def __init__(self, snake: bool):
        self.s = {"f": 0, "x": 40, "y": 100, "dy": 0, "row": 3, "snake": snake}
        self.frame = None

    def run(self, frames: int = 1, pressed=frozenset()) -> None:
        from array import array
        for _ in range(frames):
            s = self.s
            s["f"] += 1
            if s["snake"]:
                s["dy"] = -1 if "up" in pressed else 1 if "down" in pressed else s["dy"]
                if s["dy"]:
                    s["y"] = min(190, max(2, s["y"] + s["dy"]))
                else:
                    s["x"] = min(300, s["x"] + 1)
            elif s["f"] % 20 == 0:
                s["row"] = max(0, min(7, s["row"] + ("down" in pressed) - ("up" in pressed)))
        w, h = 320, 200
        px = [0] * (w * h)
        spin = self.s["f"] % 30
        for y in range(4, 12):
            px[y * w + 4 + spin:y * w + 12 + spin] = [0xFFFF00] * 8
        if self.s["snake"]:
            for y in range(self.s["y"], self.s["y"] + 6):
                px[y * w + self.s["x"]:y * w + self.s["x"] + 6] = [0x00FF00] * 6
        else:
            for r in range(8):
                for y in range(40 + 20 * r, 52 + 20 * r):
                    px[y * w + 100:y * w + 220] = [0x0000AA] * 120
            if self.s["f"] // 8 % 2:
                top = 40 + 20 * self.s["row"]
                for y in range(top, top + 12):
                    px[y * w + 100:y * w + 220] = [0xAA0000] * 120
        self.frame = mock.Mock(width=w, height=h, pitch=w * 4, format=core.PIXEL_XRGB8888,
                               data=array("I", px).tobytes())

    def save(self) -> bytes:
        import json
        return json.dumps(self.s).encode()

    def restore(self, state: bytes) -> None:
        import json
        self.s = json.loads(bytes(state))


class GoesOnTest(unittest.TestCase):
    """Up and down are play on DOS only when what they changed goes on changing (2026-12-16)."""

    def poke(self, snake: bool) -> bool:
        from picturedisc import pick
        session = pick.Session(Upright(snake), 60, systems.SYSTEMS["dos"])
        line = pick.Line("walk")
        session.extend(line, 300)
        return session.poke(line, len(line.samples) - 1)

    def test_a_snake_turned_goes_on(self):
        self.assertTrue(self.poke(snake=True))

    def test_a_menus_bar_stays_where_it_was_left(self):
        self.assertFalse(self.poke(snake=False))
