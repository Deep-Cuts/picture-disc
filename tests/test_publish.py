"""Publishing reviewed frames into a scratch masters from a made-up work folder; nothing runs a core
or reaches GitHub."""

import contextlib
import hashlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from picturedisc import batch, cli, cores, frames, lists, publish, run, systems, takedowns, verdicts

A, B, C = "aa" * 20, "bb" * 20, "cc" * 20
BARE = "dd" * 20          # B's sha1 without its iNES header
DAY = "2026-12-15"
ROOT = Path(__file__).resolve().parent.parent
LINER_NOTES = Path(os.environ.get("LINER_NOTES", ROOT.parent / "liner-notes"))
FAIR_USE = """## Fair use

Pictures ship only as fair use, for criticism, review, news reporting or teaching, never for
commercial use. We claim no rights in them. A takedown request is honoured at once.
"""
WITHDRAWN_HEADER = "# The takedown log: kind, system, key, day, ref, why\n"


def picture(n: int, width=256, height=240) -> list[int]:
    return [(n * 0x10101 + (i % 7) * 0x20) & 0xFFFFFF for i in range(width * height)]


class Work:
    """A work folder with reports, PNGs, lists and verdicts, and a scratch masters beside it."""

    def __init__(self, root: Path):
        self.work, self.repo = root / "work", root / "masters"
        for d in ("data", "frames", "verdicts"):
            (self.repo / d).mkdir(parents=True)
            (self.repo / d / ".gitkeep").write_text("")
        (self.repo / "README.md").write_text("# Masters\n\n" + FAIR_USE)
        (self.repo / "withdrawn.tsv").write_text(WITHDRAWN_HEADER)
        self.n = 0

    def dump(self, system: str, sha1: str, kept: list[str], rejects: list[str] = (), commit: str | None = None,
             credit: str | None = None, png: bool = True) -> dict[str, str]:
        """A captured dump: `kept` and `rejects` are kinds; returns take ids by "<kind><n>"."""
        core = systems.SYSTEMS[system].core
        recipe = {"runner": run.RUNNER, "core": core, "core_commit": commit or cores.pins()[core]["commit"],
                  "options": {}, "inputs": [], "bios": None}
        ids, report = {}, {"ok": True, "system": system, "sha1": sha1, "name": "secret file name.nes",
                           "recipe": recipe, "recipe_id": run.recipe_id(recipe), "takes": [], "rejects": []}
        ranks: dict[str, int] = {}
        for i, kind in enumerate(list(kept) + list(rejects)):
            self.n += 1
            w, h = (160, 144) if system in ("gb", "gbc") else (256, 240)
            px = picture(self.n, w, h)
            take = frames.take_id(w, h, px)
            row = {"kind": kind, "frame": 60 * self.n, "line": "played", "take": take, "facts": {}}
            if i < len(kept):
                ranks[kind] = ranks.get(kind, 0) + 1
                row["rank"] = ranks[kind]
                ids[f"{kind}{ranks[kind]}"] = take
                report["takes"].append(row)
            else:
                row.update(reason="text", reasons=["text"])
                ids[f"reject-{kind}"] = take
                report["rejects"].append(row)
            if png:
                out = self.work / "frames" / system / sha1 / f"{take}.png"
                out.parent.mkdir(parents=True, exist_ok=True)
                out.write_bytes(frames.png(w, h, px, credit if credit is not None else frames.credit(system, sha1)))
        batch.save_report(self.work, report)
        return ids

    def listed(self, system: str, lst: str, *hashes: str) -> None:
        lists._write(lists.kept(self.work, lst, systems.SYSTEMS[system].lists[0]), "test", "0" * 40, sorted(hashes))

    def verdict(self, system, sha1, kind, take, v, reason="", ref="", repo=True) -> None:
        """A verdict in masters (under Liner Notes' id, as publish writes them) or the work folder's list."""
        lid = systems.liner_notes_id(system) if repo else system
        path = self.repo / "verdicts" / f"{lid}.tsv" if repo else self.work / "verdicts.tsv"
        old = verdicts.read(path) if path.is_file() else []
        verdicts.write(path, verdicts.merge(old, [verdicts.Verdict(lid, sha1, kind, take, v, reason, ref, DAY)]))

    def withdraw(self, system: str, key: str, kind: str = "frame") -> None:
        with (self.repo / "withdrawn.tsv").open("a") as f:
            f.write(f"{kind}\t{system}\t{key}\t{DAY}\t#9\ta test\n")

    def publish(self, **kw) -> publish.Published:
        kw.setdefault("repo", self.repo)
        return publish.build(self.work, day=DAY, **kw)

    def manifest(self, lid: str) -> list[dict]:
        lines = (self.repo / "frames" / f"{lid}.tsv").read_text().splitlines()
        assert lines[0] == publish.MANIFEST_HEADER
        return [dict(zip(publish.MANIFEST, line.split("\t"))) for line in lines[1:]]

    def pngs(self) -> list[str]:
        return sorted(p.relative_to(self.repo / "frames").as_posix() for p in (self.repo / "frames").rglob("*.png"))


class PublishTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.w = Work(Path(self.tmp.name))
        w = self.w
        self.a = w.dump("nes", A, ["title", "snap", "snap", "snap"], ["snap"])
        self.b = w.dump("nes", B, ["title", "snap"])
        self.c = w.dump("gb", C, ["title", "snap"])
        w.listed("nes", "no-intro", A, BARE)
        w.listed("gb", "tosec", C)
        hashes = {"path": "/lib/b.nes", "size": 1, "mtime": 1, "want": "", "sha1": B, "system": "nes",
                  "headerless": BARE, "bytes": 1, "error": None}
        (w.work / "hashes.jsonl").write_text(json.dumps(hashes) + "\n")
        for sha1, ids, system in ((A, self.a, "nes"), (B, self.b, "nes"), (C, self.c, "gb")):
            for key, take in ids.items():
                if not key.startswith("reject"):
                    w.verdict(system, sha1, key.rstrip("0123456789"), take, "ok")

    def tearDown(self):
        self.tmp.cleanup()

    def test_frames_manifest_and_verdicts_in_masters(self):
        w = self.w
        pub = w.publish()
        self.assertEqual(sorted(p.name for p in (w.repo / "frames").iterdir()), [".gitkeep", "gb", "gb.tsv", "nes", "nes.tsv"])
        rows = w.manifest("gb") + w.manifest("nes")
        self.assertEqual([(r["system"], r["sha1"], r["kind"], r["rank"]) for r in rows],
                         [("gb", C, "title", "1"), ("gb", C, "snap", "1"), ("nes", A, "title", "1"),
                          ("nes", A, "snap", "1"), ("nes", A, "snap", "2"), ("nes", A, "snap", "3"),
                          ("nes", B, "title", "1"), ("nes", B, "snap", "1")])
        b = next(r for r in rows if r["sha1"] == B)
        self.assertEqual(b["list"], "no-intro")  # by its headerless sha1
        self.assertEqual((b["width"], b["height"], b["by"]), ("256", "240", "owner"))
        self.assertEqual(w.pngs(), sorted(f"{r['system']}/{r['sha1']}/{r['take']}.png" for r in rows))
        for r in rows:
            data = (w.repo / "frames" / r["system"] / r["sha1"] / f"{r['take']}.png").read_bytes()
            self.assertEqual(data, (w.work / "frames" / r["system"] / r["sha1"] / f"{r['take']}.png").read_bytes())
            self.assertEqual((hashlib.sha256(data).hexdigest(), str(len(data))), (r["sha256"], r["bytes"]))
        self.assertNotIn("secret file name", (w.repo / "frames" / "nes.tsv").read_text())
        self.assertEqual(len(pub.added), 8)
        self.assertEqual(pub.verdicts, 8)
        self.assertEqual(len(verdicts.read(w.repo / "verdicts" / "nes.tsv")), 6)
        self.assertTrue((w.work / "refused.tsv").is_file())

    def test_again_changes_nothing(self):
        w = self.w
        w.publish()
        before = {p: p.read_bytes() for p in w.repo.rglob("*") if p.is_file()}
        pub = w.publish()
        self.assertEqual((pub.added, pub.removed), ([], []))
        self.assertEqual({p: p.read_bytes() for p in w.repo.rglob("*") if p.is_file()}, before)

    def test_zx_is_zxspectrum_in_masters(self):
        """Masters uses Liner Notes' ids: the manifest, the PNGs' folder, the verdicts and the
        takedown log say zxspectrum; the PNG's own credit line keeps Picture Disc's zx."""
        w, z = self.w, "e1" * 20
        ids = w.dump("zx", z, ["title", "snap"])
        w.listed("zx", "tosec", z)
        w.verdict("zx", z, "title", ids["title1"], "ok")
        w.verdict("zx", z, "snap", ids["snap1"], "best", repo=False)
        w.publish()
        self.assertEqual([(r["system"], r["take"]) for r in w.manifest("zxspectrum")],
                         [("zxspectrum", ids["title1"]), ("zxspectrum", ids["snap1"])])
        self.assertFalse((w.repo / "frames" / "zx.tsv").exists())
        png = (w.repo / "frames" / "zxspectrum" / z / f"{ids['title1']}.png").read_bytes()
        self.assertEqual(publish.png_info(png)[2], frames.credit("zx", z))
        marks = verdicts.read(w.repo / "verdicts" / "zxspectrum.tsv")
        self.assertEqual({(v.system, v.verdict) for v in marks}, {("zxspectrum", "ok"), ("zxspectrum", "best")})
        w.withdraw("zxspectrum", f"{z}/{ids['snap1']}")
        pub = w.publish()   # masters' verdicts read back under zx; the log's zxspectrum line holds
        self.assertEqual([r["take"] for r in w.manifest("zxspectrum")], [ids["title1"]])
        self.assertIn(("zx", z, "snap", ids["snap1"], "withdrawn"), pub.refused)

    def test_removes_what_no_longer_passes(self):
        w = self.w
        w.publish()
        w.verdict("nes", B, "snap", self.b["snap1"], "bad", "story")
        w.verdict("gb", C, "title", self.c["title1"], "bad", "boot")
        w.verdict("gb", C, "snap", self.c["snap1"], "bad", "text")
        pub = w.publish()
        self.assertEqual(sorted(pub.removed), sorted([f"frames/nes/{B}/{self.b['snap1']}.png",
                                                      f"frames/gb/{C}/{self.c['title1']}.png",
                                                      f"frames/gb/{C}/{self.c['snap1']}.png"]))
        self.assertFalse((w.repo / "frames" / "gb").exists())    # no take left: folder and manifest go
        self.assertFalse((w.repo / "frames" / "gb.tsv").exists())
        self.assertTrue((w.repo / "verdicts" / "gb.tsv").is_file())   # the marks stay
        self.assertNotIn(self.b["snap1"], (w.repo / "frames" / "nes.tsv").read_text())

    def test_only_the_systems_asked_for(self):
        w = self.w
        w.publish(only=["gb"])
        self.assertEqual([p.split("/")[0] for p in w.pngs()], ["gb", "gb"])
        self.assertFalse((w.repo / "frames" / "nes.tsv").exists())
        self.assertTrue((w.repo / "verdicts" / "nes.tsv").is_file())   # left as it was

    def test_a_dos_game_named_by_its_program(self):
        """A DOS dump goes in when DOS.dat names one of its programs (by crc32:size, from the
        scan's hashes.jsonl); one whose programs it doesn't name is unlisted."""
        w, named, other = self.w, "d1" * 20, "d2" * 20
        ids = w.dump("dos", named, ["title"])
        w.dump("dos", other, ["title"])
        lists._write(lists.kept(w.work, lists.PROGRAMS, "DOS"), "DOS.dat", "0" * 40, ["2d4f4a0a:249856"],
                     lists.PROGRAM_HEADER)
        with (w.work / "hashes.jsonl").open("a") as f:
            for sha1, keys in ((named, ["00000000:1", "2d4f4a0a:249856"]), (other, ["11111111:2"])):
                f.write(json.dumps({"path": f"/lib/{sha1[:2]}", "size": 1, "mtime": 1, "want": "dos", "sha1": sha1,
                                    "system": "dos", "headerless": None, "bytes": 1, "error": None,
                                    "programs": keys}) + "\n")
        w.verdict("dos", named, "title", ids["title1"], "ok")
        pub = w.publish()
        self.assertEqual([(r["sha1"], r["list"]) for r in w.manifest("dos")], [(named, "libretro-dos")])
        self.assertIn(("dos", other, "*", "*", "unlisted"), pub.refused)

    def test_a_dos_game_withdrawn_by_its_program(self):
        """A frame line keyed by a program withdraws every DOS dump that program could start,
        whatever its files' sha1; one with no system covers every system."""
        w, one, two, other = self.w, "d1" * 20, "d2" * 20, "d3" * 20
        lists._write(lists.kept(w.work, lists.PROGRAMS, "DOS"), "DOS.dat", "0" * 40,
                     ["2d4f4a0a:249856", "33333333:3"], lists.PROGRAM_HEADER)
        with (w.work / "hashes.jsonl").open("a") as f:
            for sha1, keys in ((one, ["00000000:1", "2d4f4a0a:249856"]), (two, ["2d4f4a0a:249856"]),
                               (other, ["33333333:3"])):
                ids = w.dump("dos", sha1, ["title"])
                w.verdict("dos", sha1, "title", ids["title1"], "ok")
                f.write(json.dumps({"path": f"/lib/{sha1[:2]}", "size": 1, "mtime": 1, "want": "dos", "sha1": sha1,
                                    "system": "dos", "headerless": None, "bytes": 1, "error": None,
                                    "programs": keys}) + "\n")
        w.withdraw("dos", "program:2d4f4a0a:249856")
        w.withdraw("", two)
        pub = w.publish()
        self.assertEqual([r["sha1"] for r in w.manifest("dos")], [other])
        self.assertIn(("dos", one, "*", "*", "withdrawn"), pub.refused)
        self.assertIn(("dos", two, "*", "*", "withdrawn"), pub.refused)

    def test_refuses_what_may_not_go_in(self):
        w = self.w
        d = w.dump("nes", "ee" * 20, ["title"])                       # unlisted
        e = w.dump("nes", "ef" * 20, ["title"], commit="1" * 40)      # a core not at its pin
        f = w.dump("nes", "fa" * 20, ["title"], png=False)            # no PNG
        g = w.dump("nes", "fb" * 20, ["title"], credit="someone else's")
        w.listed("nes", "no-intro", A, BARE, "ef" * 20, "fa" * 20, "fb" * 20)
        for sha1, ids in (("ee" * 20, d), ("ef" * 20, e), ("fa" * 20, f), ("fb" * 20, g)):
            w.verdict("nes", sha1, "title", ids["title1"], "ok")
        w.verdict("nes", A, "snap", self.a["snap2"], "bad", "story")   # replaces its ok
        w.verdict("nes", A, "snap", self.a["snap3"], "ok", repo=False)  # the work folder's list over masters'
        w.verdict("gb", C, "snap", "*", "none", "wrong", "#4")
        (w.repo / "verdicts" / "nes.tsv").write_text("\n".join(
            line for line in (w.repo / "verdicts" / "nes.tsv").read_text().splitlines()
            if self.a["snap1"] not in line) + "\n")                     # snap1 not reviewed
        w.withdraw("nes", f"{A}/{self.a['title1']}")
        pub = w.publish()
        why = {(sha1, take): reason for _, sha1, _, take, reason in pub.refused}
        self.assertEqual(why[("ee" * 20, "*")], "unlisted")
        self.assertEqual(why[("ef" * 20, "*")], "unpinned")
        self.assertEqual(why[("fa" * 20, f["title1"])], "no frame")
        self.assertEqual(why[("fb" * 20, g["title1"])], "credit")
        self.assertEqual(why[(A, self.a["snap2"])], "verdict")
        self.assertEqual(why[(A, self.a["snap1"])], "unreviewed")
        self.assertEqual(why[(A, self.a["title1"])], "withdrawn")
        self.assertEqual(why[(C, self.c["snap1"])], "verdict")
        rows = w.manifest("nes")
        self.assertEqual([(r["kind"], r["rank"], r["take"]) for r in rows if r["sha1"] == A],
                         [("snap", "1", self.a["snap3"])])  # ranked again from 1
        self.assertFalse(any(r["sha1"] == C and r["kind"] == "snap" for r in w.manifest("gb")))
        self.assertEqual(sorted((w.work / "refused.tsv").read_text().splitlines()[1:]),
                         sorted("\t".join(x) for x in pub.refused))
        mine = {v.take: v.verdict for v in verdicts.read(w.repo / "verdicts" / "nes.tsv") if v.sha1 == A}
        self.assertEqual(mine[self.a["snap3"]], "ok")   # the work folder's mark went into masters

    def test_each_take_names_the_recipe_that_reaches_it(self):
        w = self.w
        ids = w.dump("nes", "ab" * 20, ["title", "title", "snap"])
        path = w.work / "takes" / "nes" / "ab" / f"{'ab' * 20}.json"
        r = json.loads(path.read_text())
        r["recipe"]["inputs"] = [[61, "start", 6], [70, "right", 30]]
        r["recipe_id"] = run.recipe_id(r["recipe"])
        r["takes"][0].update(line="landing", frame=210)    # the screen Start led to from the title
        r["takes"][1].update(line="boot", frame=48)        # the untouched boot, before any press
        r["lines"] = {"boot": [], "landing": [[61, "start", 6]]}
        path.write_text(json.dumps(r))
        w.listed("nes", "no-intro", A, BARE, "ab" * 20)
        for kind, take in (("title", ids["title1"]), ("title", ids["title2"]), ("snap", ids["snap1"])):
            w.verdict("nes", "ab" * 20, kind, take, "ok")
        pub = w.publish()
        rows = {t["take"]: t for t in pub.rows if t["sha1"] == "ab" * 20}
        self.assertEqual(pub.recipes[rows[ids["title1"]]["recipe"]]["inputs"], [[61, "start", 6]])
        self.assertEqual(rows[ids["title2"]]["recipe"], r["recipe_id"])
        self.assertEqual(rows[ids["snap1"]]["recipe"], r["recipe_id"])
        del r["lines"]   # captured before reports kept each line's presses
        path.write_text(json.dumps(r))
        pub = w.publish()
        self.assertIn(("nes", "ab" * 20, "title", ids["title1"], "no line"), pub.refused)
        self.assertIn(ids["title2"], {t["take"] for t in pub.rows})

    def test_withdrawn_by_dump_and_headerless_sha1(self):
        self.w.withdraw("nes", A)
        self.w.withdraw("nes", BARE)  # B's file has another header; its headerless sha1 matches
        pub = self.w.publish()
        self.assertEqual({r["sha1"] for r in pub.rows}, {C})
        self.assertEqual(sorted((sha1, why) for _, sha1, _, _, why in pub.refused),
                         [(A, "withdrawn"), (B, "withdrawn")])
        self.assertFalse((self.w.repo / "frames" / "nes").exists())

    def test_other_kinds_and_systems_leave_frames_alone(self):
        self.w.withdraw("", "Some Title", kind="article")
        self.w.withdraw("gb", A)   # A is a NES dump
        self.assertEqual(len(self.w.publish().rows), 8)

    def test_best_first_and_a_reject_brought_back(self):
        w = self.w
        w.verdict("nes", A, "snap", self.a["snap3"], "best")
        w.verdict("nes", A, "snap", self.a["reject-snap"], "ok")
        w.publish()
        rows = [r for r in w.manifest("nes") if r["sha1"] == A and r["kind"] == "snap"]
        self.assertEqual([r["take"] for r in rows],
                         [self.a["snap3"], self.a["snap1"], self.a["snap2"], self.a["reject-snap"]])
        self.assertEqual([r["rank"] for r in rows], ["1", "2", "3", "4"])

    def test_needs_the_fair_use_framing(self):
        w = self.w
        (w.repo / "README.md").write_text("# Masters\n\nNothing about fair use here.\n")
        with self.assertRaisesRegex(publish.Refused, "Fair use"):
            w.publish()
        (w.repo / "README.md").write_text("# Masters\n\n" + FAIR_USE.replace("commercial use", "selling"))
        with self.assertRaisesRegex(publish.Refused, "not for commercial use"):
            w.publish()
        self.assertEqual(w.pngs(), [])
        self.assertEqual(publish.framing(w.repo / "nowhere"), ["masters has no README.md"])

    def test_needs_masters(self):
        (self.w.repo / "withdrawn.tsv").unlink()
        with self.assertRaisesRegex(ValueError, "isn't a masters checkout"):
            self.w.publish()
        with self.assertRaisesRegex(ValueError, "--repo"):
            publish.build(self.w.work)

    def test_a_bad_log_stops_it(self):
        with (self.w.repo / "withdrawn.tsv").open("a") as f:
            f.write(f"frame\tnes\t{A}\t{DAY}\t#9\n")   # no why
        with self.assertRaises(ValueError):
            self.w.publish()
        self.assertEqual(self.w.pngs(), [])

    def test_own_takes_unlisted_and_unreviewed_and_leaves_masters_alone(self):
        d = self.w.dump("nes", "ee" * 20, ["title"])
        out = Path(self.tmp.name) / "own"
        pub = self.w.publish(own=True, out=out)
        lines = (out / "index.tsv").read_text().splitlines()
        self.assertEqual(lines[0], publish.INDEX_HEADER)
        rows = [dict(zip(publish.INDEX, line.split("\t"))) for line in lines[1:]]
        self.assertIn(("ee" * 20, "unlisted", d["title1"]), {(r["sha1"], r["list"], r["take"]) for r in rows})
        for r in rows:
            self.assertTrue((out / r["system"] / r["sha1"] / f"{r['take']}.png").is_file())
        self.assertTrue((out / publish.OWN).is_file())
        self.assertEqual(self.w.pngs(), [])
        self.assertEqual(len(pub.added), len(rows))

    def test_cli(self):
        with contextlib.redirect_stdout(io.StringIO()) as said, contextlib.redirect_stderr(io.StringIO()):
            code = cli.main(["publish", "--work", str(self.w.work), "--repo", str(self.w.repo), "--day", DAY])
        self.assertEqual(code, 0)
        self.assertIn("8 takes of 3 dumps", said.getvalue())
        self.assertIn("commit and push masters", said.getvalue())
        (self.w.repo / "README.md").write_text("# Masters\n")
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as err:
            code = cli.main(["publish", "--work", str(self.w.work), "--repo", str(self.w.repo)])
        self.assertEqual(code, 1)
        self.assertIn("Fair use", err.getvalue())

    @unittest.skipUnless((LINER_NOTES / "linernotes" / "masters.py").is_file(),
                         "no liner-notes checkout beside this one (or LINER_NOTES)")
    def test_masters_check_passes(self):
        """Liner Notes' `press check-masters`, which masters' check.yml runs on every push, reads
        what publish wrote, and fails once the log withdraws a frame that is still there."""
        w = self.w
        w.dump("zx", "e1" * 20, ["title"])
        w.listed("zx", "tosec", "e1" * 20)
        w.verdict("zx", "e1" * 20, "title", "*", "none", "boot")
        w.publish()

        def check():
            env = dict(os.environ, LINER_NOTES_DATA=str(Path(self.tmp.name) / "ln-data"))
            return subprocess.run([sys.executable, "-m", "linernotes", "press", "check-masters", str(w.repo)],
                                  cwd=LINER_NOTES, env=env, capture_output=True, text=True)
        done = check()
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        w.withdraw("nes", f"{A}/{self.a['title1']}")
        done = check()
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("withdrawn", done.stdout + done.stderr)


GAMES_DAT = b'''clrmamepro (
\tname "Nintendo - Nintendo Entertainment System"
)

game (
\tname "Rocket Moth (USA)"
\trom ( name "Rocket Moth (USA).nes" size 16 crc 0 sha1 ''' + A.upper().encode() + b''' )
)
game (
\tname "Rocket Moth (USA)"
\trom ( name "Rocket Moth (USA).unh" size 16 crc 0 sha1 ''' + BARE.upper().encode() + b''' )
)
game (
\tname "Rocket Moth (Europe) (Rev 1)"
\trom ( name "Rocket Moth (Europe) (Rev 1).nes" size 16 crc 0 sha1 ''' + C.upper().encode() + b''' )
)
game (
\tname "Rocket Moth II (USA)"
\trom ( name "Rocket Moth II (USA).nes" size 16 crc 0 sha1 ''' + B.upper().encode() + b''' )
)
'''




class TakedownTest(unittest.TestCase):
    def test_every_dump_of_a_game(self):
        lines, names = takedowns.game_lines([GAMES_DAT], "nes", "rocket moth", "#12", DAY)
        self.assertEqual([(t.kind, t.system, t.key) for t in lines],
                         [("frame", "nes", A), ("frame", "nes", BARE), ("frame", "nes", C)])
        self.assertEqual(names, ["Rocket Moth (Europe) (Rev 1)", "Rocket Moth (USA)"])
        self.assertTrue(all("Rocket" not in t.line() for t in lines))  # IDs only in the log

    def test_no_match_suggests(self):
        lines, near = takedowns.game_lines([GAMES_DAT], "nes", "moth", "#12", DAY)
        self.assertEqual(lines, [])
        self.assertEqual(near, ["Rocket Moth", "Rocket Moth II"])

    def test_a_spectrum_line_names_liner_notes_id(self):
        dat = GAMES_DAT.replace(b".nes", b".tzx")
        lines, _ = takedowns.game_lines([dat], "zx", "rocket moth", "#12", DAY)
        self.assertEqual({t.system for t in lines}, {"zxspectrum"})

    def test_log_parses_and_checks(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "withdrawn.tsv"
            p.write_text(f"{WITHDRAWN_HEADER}frame\tnes\t{A}\t{DAY}\t#1\tthe holder, by mail\n"
                         f"frame\tgb\t{C}/{'1' * 16}\t{DAY}\tmail\t\n"
                         f"frame\t\t{B.upper()}\t{DAY}\t#2\tevery system\n"
                         f"article\t\tSome Title\t{DAY}\t#3\twhy\n"
                         f"dump\tsnes\t{A}\t{DAY}\t#4\twhy\n")
            lines = takedowns.read(p)
            self.assertEqual(takedowns.check(lines), [])
            gone = takedowns.Gone(lines)
            self.assertTrue(gone.dump("nes", None, A))
            self.assertTrue(gone.take("gb", C, "1" * 16))
            self.assertFalse(gone.dump("gb", A))
            self.assertTrue(gone.dump("c64", B))          # no system: every one, and lower case
            self.assertFalse(gone.dump("nes", "ee" * 20))
            self.assertEqual(len(takedowns.check(lines + lines[:1])), 1)
            for bad in (f"frame\tnes\t{A}\t{DAY}\t#1", f"frame\tnes\t{A[:39]}\t{DAY}\t#1\twhy",
                        f"frame\tnes\t{A}/{'1' * 15}\t{DAY}\t#1\twhy", f"frame\tnes\t{A}\tsoon\t#1\twhy",
                        f"poster\tnes\t{A}\t{DAY}\t#1\twhy", f"frame\tNES\t{A}\t{DAY}\t#1\twhy"):
                p.write_text(bad + "\n")
                with self.assertRaises(ValueError):
                    takedowns.read(p)

    def test_the_command_checks_a_log(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "withdrawn.tsv"
            p.write_text(f"frame\tnes\t{A}\t{DAY}\t#1\twhy\nframe\tnes\t{A}\t{DAY}\t#1\twhy\n")
            with contextlib.redirect_stderr(io.StringIO()) as err:
                self.assertEqual(cli.main(["takedown", "--check", str(p)]), 1)
            self.assertIn("listed twice", err.getvalue())


DOS_DAT = b'''clrmamepro (
\tname "DOS"
)

game (
\tname "Rocket Moth, The"
\treleaseyear "1991"
\tdeveloper "Moth Works"
\trom ( name "MOTH.EXE" size 4096 crc 0A0B0C0D )
)

game (
\tname "Rocket Moth, The (Shareware)"
\trom ( name "Disk1.ima" size 368640 crc 05B94499 )
)

game (
\tname "Rocket Moth, The"
\treleaseyear "1992"
\tdeveloper "Moth Works"
\trom ( name "MOTH.COM" size 512 crc FFFF0001 )
)

game (
\tname "Rocket Moth II"
\trom ( name "MOTH2.EXE" size 9000 crc 12345678 )
)
'''




class DosTakedownTest(unittest.TestCase):
    def test_every_program_of_a_game(self):
        lines, names = takedowns.game_lines([DOS_DAT], "dos", "Rocket Moth, The", "#13", DAY)
        self.assertEqual([t.key for t in lines], ["program:0a0b0c0d:4096", "program:ffff0001:512"])
        self.assertEqual(names, ["Rocket Moth, The (1991, Moth Works): MOTH.EXE",
                                 "Rocket Moth, The (1992, Moth Works): MOTH.COM",
                                 "Rocket Moth, The (Shareware): Disk1.ima, a disk image: no line"])
        self.assertTrue(all("Moth" not in t.line() for t in lines))  # IDs only in the log
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "withdrawn.tsv"
            p.write_text("".join(t.line() + "\n" for t in lines))
            gone = takedowns.Gone(takedowns.read(p))
        self.assertTrue(gone.dump("dos", "aa" * 20, programs=["11111111:1", "ffff0001:512"]))
        self.assertFalse(gone.dump("dos", "aa" * 20, programs=["12345678:9000"]))
        self.assertFalse(gone.dump("nes", "aa" * 20, programs=["ffff0001:512"]))

    def test_no_program_suggests(self):
        self.assertEqual(takedowns.game_lines([DOS_DAT], "dos", "moth", "#13", DAY),
                         ([], ["Rocket Moth II", "Rocket Moth, The"]))

    def test_a_program_line_only_for_dos(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "withdrawn.tsv"
            for good in (f"frame\tdos\tprogram:0a0b0c0d:4096\t{DAY}\t#1\twhy",
                         f"frame\t\tprogram:0A0B0C0D:4096\t{DAY}\t#1\twhy"):
                p.write_text(good + "\n")
                self.assertEqual(len(takedowns.read(p)), 1)
            for bad in (f"frame\tnes\tprogram:0a0b0c0d:4096\t{DAY}\t#1\twhy",
                        f"frame\tdos\tprogram:0a0b0c0d\t{DAY}\t#1\twhy",
                        f"frame\tdos\tprogram:0a0b0c0d:0\t{DAY}\t#1\twhy",
                        f"frame\tsnes\tprogram:0a0b0c0d:1\t{DAY}\t#1\twhy"):
                p.write_text(bad + "\n")
                with self.assertRaises(ValueError):
                    takedowns.read(p)

    def test_the_command_reads_dos_dat(self):
        with tempfile.TemporaryDirectory() as tmp:
            dat = Path(tmp) / "DOS.dat"
            dat.write_bytes(DOS_DAT)
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = cli.main(["takedown", "--game", "Rocket Moth, The", "--system", "dos", "--ref", "#13",
                                 "--day", DAY, "--dat", str(dat), "--why", "the holder's notice of 2026-12-14"])
        self.assertEqual(code, 0)
        self.assertEqual(out.getvalue().splitlines(),
                         [f"frame\tdos\tprogram:0a0b0c0d:4096\t{DAY}\t#13\tthe holder's notice of 2026-12-14",
                          f"frame\tdos\tprogram:ffff0001:512\t{DAY}\t#13\tthe holder's notice of 2026-12-14"])
        self.assertIn("2 programs from 3 entries", err.getvalue())

    def test_fetch_takes_dos_dat(self):
        asked = []
        takedowns.fetch_dats("dos", get=lambda url: asked.append(url) or DOS_DAT)
        self.assertEqual(asked, [lists.PROGRAM_RAW.format(name="DOS.dat")])


class SystemIdsTest(unittest.TestCase):
    def test_liner_notes_ids(self):
        self.assertEqual(systems.liner_notes_id("zx"), "zxspectrum")
        self.assertEqual(systems.liner_notes_id("c64"), "c64")
        self.assertEqual(systems.from_liner_notes("zxspectrum"), "zx")
        self.assertEqual(systems.from_liner_notes("nes"), "nes")
        self.assertIsNone(systems.from_liner_notes("zx"))     # not an id Liner Notes knows
        self.assertIsNone(systems.from_liner_notes("snes"))   # not one Picture Disc captures


if __name__ == "__main__":
    unittest.main()
