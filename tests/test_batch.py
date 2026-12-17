"""Scanning a library folder and capturing it in batches, with made-up dumps and a fake capture.

No core runs here except in BatchOnCoresTest, which captures the homebrew
test ROMs and is skipped when the cores aren't there.
"""

import contextlib
import hashlib
import io
import json
import os
import shutil
import tempfile
import threading
import time
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from picturedisc import batch, cli, library, lists, run

ROMS = Path(__file__).resolve().parent / "roms"


def sha1(data: bytes) -> str:
    return hashlib.sha1(data).hexdigest()


class Fixture(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.lib, self.work = root / "library", root / "work"
        self.lib.mkdir()
        self.work.mkdir()

    def tearDown(self):
        self.tmp.cleanup()

    def put(self, name: str, data: bytes) -> Path:
        p = self.lib / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data)
        return p

    def listed(self, system: str, lst: str, *hashes: str) -> None:
        from picturedisc import systems
        lists._write(lists.kept(self.work, lst, systems.SYSTEMS[system].lists[0]), "test", "0" * 40,
                     sorted(hashes))


class ScanTest(Fixture):
    def test_hashes_each_file_once(self):
        self.put("a.gb", b"game a")
        self.put("sub/b.nes", b"NES\x1a" + b"\0" * 12 + b"game b")
        self.put(".hidden/c.gb", b"game c")
        self.put("notes.txt", b"not a game")
        with mock.patch.object(library, "read", wraps=library.read) as read:
            found = library.scan(self.lib, self.work)
            self.assertEqual(read.call_count, 2)
            self.assertEqual([(f.system, f.sha1) for f in found],
                             [("gb", sha1(b"game a")), ("nes", sha1(b"NES\x1a" + b"\0" * 12 + b"game b"))])
            self.assertEqual(found[1].headerless, sha1(b"game b"))
            self.assertIsNone(found[0].headerless)
            library.scan(self.lib, self.work)
            self.assertEqual(read.call_count, 2, "a file not changed is not read again")
            p = self.lib / "a.gb"
            os.utime(p, ns=(p.stat().st_atime_ns, p.stat().st_mtime_ns + 10**9))
            library.scan(self.lib, self.work)
            self.assertEqual(read.call_count, 3, "a file whose time changed is read again")
        lines = (self.work / "hashes.jsonl").read_text().splitlines()
        self.assertEqual(len(lines), 2, "one line a file once a scan is done")
        self.assertEqual(library.Hashes(self.work).sha1(sha1(b"game a")), [str(p.resolve())])

    def test_a_line_cut_short_is_read_again(self):
        self.put("a.gb", b"game a")
        library.scan(self.lib, self.work)
        h = self.work / "hashes.jsonl"
        h.write_text(h.read_text()[:-20])
        with mock.patch.object(library, "read", wraps=library.read) as read:
            found = library.scan(self.lib, self.work)
        self.assertEqual(read.call_count, 1)
        self.assertEqual(found[0].sha1, sha1(b"game a"))

    def test_zips_and_systems(self):
        with zipfile.ZipFile(self.lib / "one.zip", "w") as z:
            z.writestr("readme.txt", "hi")
            z.writestr("Game.gb", b"zipped game")
        with zipfile.ZipFile(self.lib / "nes.zip", "w") as z:
            z.writestr("Game.nes", b"a nes game")
        with zipfile.ZipFile(self.lib / "two.zip", "w") as z:
            z.writestr("a.gb", b"a")
            z.writestr("b.gb", b"b")
        library.scan(self.lib, self.work, "gb")
        self.put("big.gb", b"x" * 100)
        with mock.patch.object(library, "READ_LIMIT", 99):  # the zips were read before: not again
            found = library.scan(self.lib, self.work, "gb")
        by = {Path(f.path).name: f for f in found}
        self.assertEqual(sorted(by), ["big.gb", "one.zip", "two.zip"], "a zip with no gb game is left out")
        self.assertEqual((by["one.zip"].sha1, by["one.zip"].bytes), (sha1(b"zipped game"), 11))
        self.assertIn("not one", by["two.zip"].error)
        self.assertIn("MB", by["big.gb"].error)
        found = library.scan(self.lib, self.work)  # any system: the NES zip too
        self.assertIn("nes", {f.system for f in found})


def report(sha: str, system: str = "gb", cpu: float = 0.01, ok: bool = True, **more) -> dict:
    if not ok:
        return {"ok": False, "system": system, "sha1": sha, "error": "crashed", "detail": "child ended by SIGSEGV",
                "wall": cpu, **more}
    return {"ok": True, "system": system, "sha1": sha, "recipe": {"runner": run.RUNNER}, "recipe_id": "0" * 12,
            "picks": {}, "takes": [{"kind": "title", "frame": 60, "take": "a" * 16}], "rejects": [],
            "cpu": {"total": cpu}, "wall": cpu, "peak_mb": 50.0, **more}


class FakeCapture:
    """Stands in for run.capture: writes a PNG-named file and returns a report."""

    def __init__(self, results=None):
        self.results = results or {}  # file name -> function(sha1) -> report
        self.calls = []

    def __call__(self, core, rom, out, system, seconds, at, script, walk, screens=None, started=None,
                 programs=None):
        name = Path(rom).name
        self.calls.append({"rom": name, "system": system, "seconds": seconds, "script": script, "walk": walk,
                           "core": Path(core).name, **({"programs": programs} if programs else {})})
        if started:
            started(self)
        Path(out).mkdir(parents=True, exist_ok=True)
        (Path(out) / ("a" * 16 + ".png")).write_bytes(b"png")
        data = library.read(rom, system).data
        make = self.results.get(name)
        return make(sha1(data)) if make else report(sha1(data), system)

    killed = 0

    def kill(self):
        FakeCapture.killed += 1


class BatchTest(Fixture):
    def setUp(self):
        super().setUp()
        self.cores = self.work / "cores"

    def plan(self, now=None):
        found = library.scan(self.lib, self.work)
        return batch.plan(found, self.work, lists.Lists(self.work), now)

    def batch(self, capture, **kw):
        kw.setdefault("pace", 0)
        return batch.Batch(self.work, self.cores, log=lambda m: None, capture=capture, **kw)

    def test_captures_whats_missing_listed_first(self):
        self.put("b.gb", b"game b")
        self.put("a.gb", b"game a")
        self.put("copy/a.gb", b"game a")
        self.listed("gb", "no-intro", sha1(b"game b"))
        dumps = self.plan()
        self.assertEqual(len(dumps), 2, "a copy is one dump")
        todo = batch.todo(dumps)
        self.assertEqual([Path(d.path).name for d in todo], ["b.gb", "a.gb"])
        self.assertEqual([d.list for d in todo], ["no-intro", None])
        fake = FakeCapture()
        rows = self.batch(fake).run(todo)
        self.assertEqual([r["result"] for r in rows], ["ok", "ok"])
        self.assertEqual(fake.calls[0]["seconds"], 75.0)
        self.assertEqual(fake.calls[0]["core"], "gambatte_libretro.so")
        saved = json.loads(batch.report_path(self.work, "gb", sha1(b"game b")).read_text())
        self.assertEqual(saved["list"], "no-intro")
        self.assertEqual({d.state for d in self.plan()}, {"captured"})
        runs = batch.read_runs(self.work)
        self.assertEqual(sorted(r["sha1"] for r in runs), sorted([sha1(b"game b"), sha1(b"game a")]))
        self.assertTrue(all(int(r["wrote"]) > 0 for r in runs))
        self.assertEqual(batch.todo(self.plan()), [], "a second batch has nothing to do")

    def test_a_dos_capture_gets_the_dos_dat_list(self):
        """A DOS capture is handed the kept DOS.dat list, to choose among several programs
        (dos.choose); a capture of another system isn't, nor one with no list kept."""
        import io
        import zipfile
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as z:
            z.writestr("GAME.EXE", b"MZ" + bytes(62))
        self.put("game.zip", buf.getvalue())
        self.put("a.gb", b"game a")
        fake = FakeCapture()
        self.batch(fake).run(batch.todo(self.plan()))
        self.assertEqual([c.get("programs") for c in fake.calls], [None, None])
        kept = lists.kept(self.work, lists.PROGRAMS, "DOS")
        lists._write(kept, "DOS.dat", "0" * 40, ["00000000:1"], lists.PROGRAM_HEADER)
        for p in (self.work / "takes").rglob("*.json"):
            p.unlink()
        fake = FakeCapture()
        self.batch(fake).run(batch.todo(self.plan()))
        self.assertEqual(sorted((c["system"], c.get("programs")) for c in fake.calls),
                         [("dos", kept), ("gb", None)])

    def test_a_games_sides_are_captured_as_one(self):
        self.put("Viz/Viz (Side 1).d64", b"side one")
        self.put("Viz/Viz (Side 2).d64", b"side two")
        self.put("Other (Side 2).d64", b"alone")
        dumps = {Path(d.path).name: d for d in self.plan()}
        first = dumps[f"{sha1(b'side one')}.m3u"]
        self.assertEqual((first.sha1, first.state), (sha1(b"side one"), "missing"))
        self.assertEqual(Path(first.path).parent, self.work / "sets" / "c64")
        self.assertEqual([d.data for d in library.read(first.path).disks], [b"side one", b"side two"])
        self.assertEqual(dumps["Viz (Side 2).d64"].state, "side")
        self.assertEqual(dumps["Other (Side 2).d64"].state, "missing")   # no side 1: captured alone
        self.assertEqual([Path(d.path).suffix for d in batch.todo(list(dumps.values()))], [".d64", ".m3u"])

    def test_a_failure_waits_a_week_then_a_month(self):
        self.put("a.gb", b"game a")
        fake = FakeCapture({"a.gb": lambda s: report(s, ok=False)})
        self.batch(fake).run(batch.todo(self.plan()))
        d, = self.plan()
        self.assertEqual((d.state, d.tries), ("waiting", 1))
        now = time.time()
        self.assertAlmostEqual(d.due, now + 7 * batch.DAY, delta=60)
        d, = self.plan(now + 8 * batch.DAY)
        self.assertEqual(d.state, "retry")
        self.batch(fake).run([d])
        d, = self.plan(now + 8 * batch.DAY)
        self.assertEqual((d.state, d.tries), ("waiting", 2))
        self.assertEqual(self.plan(now + 29 * batch.DAY)[0].state, "waiting")
        self.assertEqual(self.plan(now + 31 * batch.DAY)[0].state, "retry")
        self.assertEqual([r["tries"] for r in batch.read_runs(self.work)], ["1", "2"])

    def test_what_counts_as_captured(self):
        self.put("a.gb", b"game a")
        sha = sha1(b"game a")
        path = batch.report_path(self.work, "gb", sha)
        path.parent.mkdir(parents=True)
        path.write_text(json.dumps(report(sha)))
        self.assertEqual(self.plan()[0].state, "captured")
        with mock.patch.object(run, "RUNNER", run.RUNNER + 1):
            self.assertEqual(self.plan()[0].state, "missing", "captured by an older runner")
        path.write_text(json.dumps({"ok": False, "error": "no core"}))
        self.assertEqual(self.plan()[0].state, "missing", "not the dump's fault")
        path.write_text("{half a rep")
        self.assertEqual(self.plan()[0].state, "missing")
        path.write_text(json.dumps(report(sha)))
        script = batch.script_path(self.work, "gb", sha)
        script.parent.mkdir(parents=True)
        script.write_text(json.dumps({"inputs": [[100, "start", 6]]}))
        os.utime(path, (time.time() - 60, time.time() - 60))
        d, = self.plan()
        self.assertEqual(d.state, "missing", "a script newer than the capture")
        fake = FakeCapture()
        self.batch(fake).run([d])
        self.assertEqual(fake.calls[0]["script"], script)
        self.assertFalse(fake.calls[0]["walk"])
        self.assertEqual(self.plan()[0].state, "captured")

    def test_computers_walk_for_their_length(self):
        self.put("game.prg", b"\x01\x08 a c64 game")
        fake = FakeCapture()
        self.batch(fake).run(batch.todo(self.plan()))
        self.assertEqual((fake.calls[0]["walk"], fake.calls[0]["seconds"]), (True, 120.0))
        self.batch(fake, seconds=30).run([self.plan()[0]])
        self.assertEqual(fake.calls[1]["seconds"], 30)

    def test_a_file_changed_under_it(self):
        self.put("a.gb", b"game a")
        d, = self.plan()
        fake = FakeCapture({"a.gb": lambda s: report(sha1(b"something else"))})
        self.batch(fake).run([d])
        saved = json.loads(batch.report_path(self.work, "gb", d.sha1).read_text())
        self.assertEqual(saved["error"], "changed")
        self.assertFalse((self.work / "frames" / "gb" / d.sha1).exists())

    def test_a_stop_throws_away_what_was_running(self):
        for n in range(4):
            self.put(f"{n}.gb", b"game %d" % n)
        b = None

        def stop_here(s):
            b.halt()  # as a Ctrl-C while this dump's child runs
            return report(s)
        fake = FakeCapture({"1.gb": stop_here})
        b = self.batch(fake, jobs=1)
        FakeCapture.killed = 0
        rows = b.run(batch.todo(self.plan()))
        self.assertTrue(b.stopped)
        self.assertEqual(FakeCapture.killed, 1, "the running child is killed")
        self.assertEqual(len(rows), 1)
        self.assertEqual([f["rom"] for f in fake.calls], ["0.gb", "1.gb"], "nothing starts after a stop")
        self.assertEqual(sorted(d.state for d in self.plan()), ["captured", "missing", "missing", "missing"])
        self.assertFalse((self.work / "frames" / "gb" / sha1(b"game 1")).exists())
        self.assertEqual(len(batch.read_runs(self.work)), 1)

    def test_sigterm_stops_it(self):
        for n in range(3):
            self.put(f"{n}.gb", b"game %d" % n)

        def slow(s):
            time.sleep(0.3)
            return report(s)
        fake = FakeCapture({f"{n}.gb": slow for n in range(3)})
        b = self.batch(fake, jobs=1)
        threading.Timer(0.1, lambda: os.kill(os.getpid(), 15)).start()
        rows = b.run(batch.todo(self.plan()))
        self.assertTrue(b.stopped)
        self.assertEqual(rows, [])

    def test_paced_by_cpu(self):
        for n in range(2):
            self.put(f"{n}.gb", b"game %d" % n)
        waits = []

        class Event(threading.Event):
            def wait(self, timeout=None):
                waits.append(timeout)
                return False
        fake = FakeCapture({"0.gb": lambda s: report(s, cpu=2.0), "1.gb": lambda s: report(s, cpu=3.0)})
        b = self.batch(fake, jobs=1, pace=0.5)
        b.stop = Event()
        b.run(batch.todo(self.plan()))
        self.assertEqual(waits, [1.0, 1.5])

    def test_cost(self):
        rows = [batch.runs_row(report("a" * 40, cpu=c), 0, 1000, 2000) for c in (1.0, 2.0, 3.0)]
        rows.append(batch.runs_row(report("b" * 40, ok=False, cpu=4.0), 1, 1000, 500))
        text = "\n".join(batch.cost([{k: str(v) for k, v in r.items()} for r in rows]))
        self.assertIn("gb: 4 attempts, 1 dump captured, 1 failed", text)
        self.assertIn("median 2.0 s", text)
        self.assertIn("in all 10.0 s of CPU", text)
        self.assertIn("failures: 1 crashed", text)


class CommandTest(Fixture):
    def cli(self, *argv) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = cli.main([*argv, "--work", str(self.work)])
        return code, out.getvalue(), err.getvalue()

    def test_scan_and_batch_say_what_they_do(self):
        self.put("a.gb", b"game a")
        self.put("a copy.gb", b"game a")
        code, out, _ = self.cli("scan", str(self.lib))
        self.assertEqual(code, 0)
        self.assertIn("gb: 2 files, 1 dump (1 is a copy)", out)
        self.assertIn("no lists read for gb yet", out)
        self.listed("gb", "tosec", sha1(b"game a"))
        code, out, _ = self.cli("scan", str(self.lib), "--each")
        self.assertEqual(out.split("\t")[:4], ["missing", "gb", sha1(b"game a"), "tosec"])
        code, out, err = self.cli("batch", str(self.lib), "--cores", str(self.work / "none"))
        self.assertEqual(code, 1)
        self.assertIn("no gambatte_libretro.so", err)
        self.assertIn("listed 1 (tosec 1), unlisted 0", out)


class BatchOnCoresTest(Fixture):
    """The homebrew test ROMs through a batch, with real cores."""

    def test_the_test_roms(self):
        cores = cli.cores_folder(None, cli.work_folder())
        if not (cores / "gambatte_libretro.so").is_file():
            self.skipTest(f"no gambatte_libretro.so in {cores}")
        shutil.copy(ROMS / "libbet" / "libbet.gb", self.lib)
        shutil.copy(ROMS / "libbet" / "libbet.gb", self.lib / "libbet again.gb")
        found = library.scan(self.lib, self.work)
        rows = batch.Batch(self.work, cores, jobs=2, pace=0, log=lambda m: None).run(
            batch.todo(batch.plan(found, self.work, lists.Lists(self.work))))
        self.assertEqual([r["result"] for r in rows], ["ok"])
        sha = sha1((ROMS / "libbet" / "libbet.gb").read_bytes())
        saved = json.loads(batch.report_path(self.work, "gb", sha).read_text())
        # The same takes as a capture of it alone (test_pick.py).
        self.assertEqual([t["take"] for t in saved["takes"]], ["fa741a1d6fa17351", "d1137061b7b6a731"])
        for t in saved["takes"]:
            self.assertTrue((self.work / "frames" / "gb" / sha / f"{t['take']}.png").is_file())


if __name__ == "__main__":
    unittest.main()


class AlternateCoreTest(unittest.TestCase):
    """--core names a core a system runs as an alternate (systems.System.alternates): the
    C64's fast vice_x64. Other systems keep their own, and a core no system offers is refused."""

    def test_the_systems_that_offer_it_run_it(self):
        b = batch.Batch(Path("/w"), Path("/cores"), log=lambda m: None, alternate="vice_x64")
        self.assertEqual(b.core("c64"), Path("/cores/vice_x64_libretro.so"))
        self.assertEqual(b.core("nes"), Path("/cores/fceumm_libretro.so"))
        plain = batch.Batch(Path("/w"), Path("/cores"), log=lambda m: None)
        self.assertEqual(plain.core("c64"), Path("/cores/vice_x64sc_libretro.so"))

    def test_a_core_no_system_offers_is_refused(self):
        from picturedisc import cli
        self.assertEqual(cli.alternate("vice_x64", "c64"), "vice_x64")
        self.assertEqual(cli.alternate("vice_x64", None), "vice_x64")
        self.assertIsNone(cli.alternate(None, "nes"))
        with self.assertRaises(ValueError):
            cli.alternate("vice_x64", "nes")
        with self.assertRaises(ValueError):
            cli.alternate("vice_x128", None)
