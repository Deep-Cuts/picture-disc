"""Publishing a frames release from a made-up work folder; nothing runs a core or reaches GitHub."""

import contextlib
import gzip
import io
import json
import re
import tarfile
import tempfile
import unittest
from pathlib import Path

from picturedisc import cli, cores, frames, lists, publish, run, systems, takedowns, verdicts

A, B, C = "aa" * 20, "bb" * 20, "cc" * 20
BARE = "dd" * 20          # B's sha1 without its iNES header
DAY = "2026-12-15"
ROOT = Path(__file__).resolve().parent.parent


def picture(n: int, width=256, height=240) -> list[int]:
    return [(n * 0x10101 + (i % 7) * 0x20) & 0xFFFFFF for i in range(width * height)]


class Work:
    """A work folder with reports, PNGs, lists, verdicts and a frames repository."""

    def __init__(self, root: Path):
        self.work, self.repo = root / "work", root / "repo"
        (self.repo / "verdicts").mkdir(parents=True)
        (self.repo / "takedowns.tsv").write_text(takedowns.HEADER + "\n")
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
        from picturedisc import batch
        batch.save_report(self.work, report)
        return ids

    def listed(self, system: str, lst: str, *hashes: str) -> None:
        lists._write(lists.kept(self.work, lst, systems.SYSTEMS[system].lists[0]), "test", "0" * 40, sorted(hashes))

    def verdict(self, system, sha1, kind, take, v, reason="", ref="", repo=True) -> None:
        path = self.repo / "verdicts" / f"{system}.tsv" if repo else self.work / "verdicts.tsv"
        old = verdicts.read(path) if path.is_file() else []
        verdicts.write(path, verdicts.merge(old, [verdicts.Verdict(system, sha1, kind, take, v, reason, ref, DAY)]))

    def takedown(self, system: str, subject: str) -> None:
        with (self.repo / "takedowns.tsv").open("a") as f:
            f.write(f"{system}\t{subject}\t#9\t{DAY}\ta test\n")

    def build(self, **kw) -> publish.Release:
        kw.setdefault("repo", self.repo)
        return publish.build(self.work, kw.pop("out", self.work / "out" / "frames-2026.12"), day=DAY, **kw)


def index_of(folder: Path) -> list[dict]:
    lines = gzip.decompress((folder / "index.tsv.gz").read_bytes()).decode().splitlines()
    assert lines[0] == publish.INDEX_HEADER
    return [dict(zip(publish.INDEX, line.split("\t"))) for line in lines[1:]]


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

    def test_release_layout_and_index(self):
        rel = self.w.build()
        names = sorted(p.name for p in rel.folder.iterdir())
        self.assertEqual(names, ["CREDITS.md", "SHA256SUMS", "gb.tar", "index.tsv.gz", "nes.tar", "recipes.tsv.gz",
                                 "refused.tsv", "takedowns.tsv"])
        self.assertEqual(publish.check(rel.folder), [])
        rows = index_of(rel.folder)
        self.assertEqual([(r["system"], r["sha1"], r["kind"], r["rank"]) for r in rows],
                         [("gb", C, "title", "1"), ("gb", C, "snap", "1"), ("nes", A, "title", "1"),
                          ("nes", A, "snap", "1"), ("nes", A, "snap", "2"), ("nes", A, "snap", "3"),
                          ("nes", B, "title", "1"), ("nes", B, "snap", "1")])
        b = next(r for r in rows if r["sha1"] == B)
        self.assertEqual(b["list"], "no-intro")  # by its headerless sha1
        self.assertEqual((b["width"], b["height"], b["by"]), ("256", "240", "owner"))
        with tarfile.open(rel.folder / "nes.tar") as tar:
            members = sorted(tar.getnames())
        self.assertEqual(members, sorted(f"nes/{r['sha1']}/{r['take']}.png" for r in rows if r["system"] == "nes"))
        recipes = gzip.decompress((rel.folder / "recipes.tsv.gz").read_bytes()).decode()
        self.assertNotIn("secret file name", recipes)
        self.assertEqual(len(recipes.splitlines()), 3)  # the header, fceumm's recipe, gambatte's
        credits = (rel.folder / "CREDITS.md").read_text()
        self.assertIn("GPL-2.0-only", credits)
        self.assertIn("https://no-intro.org", credits)
        self.assertIn(publish.NO_RIGHTS, credits)

    def test_reads_as_liner_notes_does(self):
        """Untarred and gunzipped, the release is Liner Notes' <data>/frames/ folder: index.tsv in
        format 1 and <system>/<sha1>/<take>.png (Liner Notes' linernotes/frames.py)."""
        rel = self.w.build()
        dest = Path(self.tmp.name) / "frames"
        for t in rel.folder.glob("*.tar"):
            with tarfile.open(t) as tar:
                tar.extractall(dest, filter="data")
        (dest / "index.tsv").write_bytes(gzip.decompress((rel.folder / "index.tsv.gz").read_bytes()))
        for line in (dest / "index.tsv").read_text().splitlines()[1:]:
            t = dict(zip(publish.INDEX, line.split("\t")))
            self.assertTrue((dest / t["system"] / t["sha1"] / f"{t['take']}.png").is_file())
            self.assertRegex(t["take"], r"^[0-9a-f]{16}$")

    def test_a_dos_game_named_by_its_program(self):
        """A DOS dump goes out when DOS.dat names one of its programs (by crc32:size, from the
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
        rel = w.build()
        rows = [r for r in index_of(rel.folder) if r["system"] == "dos"]
        self.assertEqual([(r["sha1"], r["list"]) for r in rows], [(named, "libretro-dos")])
        self.assertIn(("dos", other, "*", "*", "unlisted"), rel.refused)
        self.assertIn("dat/DOS.dat", (rel.folder / "CREDITS.md").read_text())

    def test_a_dos_game_taken_down_by_its_program(self):
        """A program line takes down every DOS dump that program could start, whatever its
        files' sha1; the release's copy names those dumps by sha1 and keeps the line as a comment."""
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
        w.takedown("dos", "program:2d4f4a0a:249856")
        w.takedown("dos", f"sha1:{two}")
        rel = w.build()
        self.assertEqual([r["sha1"] for r in index_of(rel.folder) if r["system"] == "dos"], [other])
        self.assertIn(("dos", one, "*", "*", "takedown"), rel.refused)
        self.assertIn(("dos", two, "*", "*", "takedown"), rel.refused)
        text = (rel.folder / "takedowns.tsv").read_text()
        self.assertNotRegex(text, r"(?m)^dos\tprogram:")
        self.assertRegex(text, r"(?m)^# dos\tprogram:2d4f4a0a:249856\t")
        self.assertEqual(sorted(t.subject for t in takedowns.read(rel.folder / "takedowns.tsv")),
                         [f"sha1:{one}", f"sha1:{two}"])  # two once: the list had it
        self.assertEqual(publish.check(rel.folder), [])

    def test_same_inputs_same_bytes(self):
        one = self.w.build(out=Path(self.tmp.name) / "one" / "frames-2026.12")
        two = self.w.build(out=Path(self.tmp.name) / "two" / "frames-2026.12")
        self.assertEqual((one.folder / "SHA256SUMS").read_text(), (two.folder / "SHA256SUMS").read_text())

    def test_refuses_what_may_not_go_out(self):
        w = self.w
        d = w.dump("nes", "ee" * 20, ["title"])                       # unlisted
        e = w.dump("nes", "ef" * 20, ["title"], commit="1" * 40)      # a core not at its pin
        f = w.dump("nes", "fa" * 20, ["title"], png=False)            # no PNG
        g = w.dump("nes", "fb" * 20, ["title"], credit="someone else's")
        w.listed("nes", "no-intro", A, BARE, "ef" * 20, "fa" * 20, "fb" * 20)
        for sha1, ids in (("ee" * 20, d), ("ef" * 20, e), ("fa" * 20, f), ("fb" * 20, g)):
            w.verdict("nes", sha1, "title", ids["title1"], "ok")
        w.verdict("nes", A, "snap", self.a["snap2"], "bad", "story")   # replaces its ok
        w.verdict("nes", A, "snap", self.a["snap3"], "ok", repo=False)  # the work folder's list over the repo's
        w.verdict("gb", C, "snap", "*", "none", "wrong", "#4")
        (w.repo / "verdicts" / "nes.tsv").write_text("\n".join(
            line for line in (w.repo / "verdicts" / "nes.tsv").read_text().splitlines()
            if self.a["snap1"] not in line) + "\n")                     # snap1 not reviewed
        w.takedown("nes", f"take:{A}:{self.a['title1']}")
        rel = w.build()
        why = {(sha1, take): reason for _, sha1, _, take, reason in rel.refused}
        self.assertEqual(why[("ee" * 20, "*")], "unlisted")
        self.assertEqual(why[("ef" * 20, "*")], "unpinned")
        self.assertEqual(why[("fa" * 20, f["title1"])], "no frame")
        self.assertEqual(why[("fb" * 20, g["title1"])], "credit")
        self.assertEqual(why[(A, self.a["snap2"])], "verdict")
        self.assertEqual(why[(A, self.a["snap1"])], "unreviewed")
        self.assertEqual(why[(A, self.a["title1"])], "takedown")
        self.assertEqual(why[(C, self.c["snap1"])], "verdict")
        rows = index_of(rel.folder)
        self.assertEqual([(r["kind"], r["rank"], r["take"]) for r in rows if r["sha1"] == A],
                         [("snap", "1", self.a["snap3"])])  # ranked again from 1
        self.assertFalse(any(r["sha1"] == C and r["kind"] == "snap" for r in rows))
        self.assertEqual(publish.check(rel.folder), [])
        self.assertEqual((rel.folder / "takedowns.tsv").read_text(), (w.repo / "takedowns.tsv").read_text())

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
        rel = w.build()
        rows = {t["take"]: t for t in rel.rows if t["sha1"] == "ab" * 20}
        self.assertEqual(rel.recipes[rows[ids["title1"]]["recipe"]]["inputs"], [[61, "start", 6]])
        self.assertEqual(rows[ids["title2"]]["recipe"], r["recipe_id"])
        self.assertEqual(rows[ids["snap1"]]["recipe"], r["recipe_id"])
        self.assertEqual(publish.check(rel.folder), [])
        del r["lines"]   # captured before reports kept each line's presses
        path.write_text(json.dumps(r))
        rel = w.build()
        self.assertIn(("nes", "ab" * 20, "title", ids["title1"], "no line"), rel.refused)
        self.assertIn(ids["title2"], {t["take"] for t in rel.rows})

    def test_takedown_by_dump_and_headerless_sha1(self):
        self.w.takedown("nes", f"sha1:{A}")
        self.w.takedown("nes", f"sha1:{BARE}")  # B's file has another header; its headerless sha1 matches
        rel = self.w.build()
        self.assertEqual({r["sha1"] for r in index_of(rel.folder)}, {C})
        self.assertEqual(sorted((sha1, why) for _, sha1, _, _, why in rel.refused),
                         [(A, "takedown"), (B, "takedown")])

    def test_best_first_and_a_reject_brought_back(self):
        w = self.w
        w.verdict("nes", A, "snap", self.a["snap3"], "best")
        w.verdict("nes", A, "snap", self.a["reject-snap"], "ok")
        rows = [r for r in index_of(w.build().folder) if r["sha1"] == A and r["kind"] == "snap"]
        self.assertEqual([r["take"] for r in rows],
                         [self.a["snap3"], self.a["snap1"], self.a["snap2"], self.a["reject-snap"]])
        self.assertEqual([r["rank"] for r in rows], ["1", "2", "3", "4"])

    def test_check_finds_a_changed_asset(self):
        rel = self.w.build()
        data = bytearray((rel.folder / "nes.tar").read_bytes())
        data[600] ^= 1
        (rel.folder / "nes.tar").write_bytes(bytes(data))
        self.assertTrue(any("nes.tar: sha256" in p for p in publish.check(rel.folder)))

    def test_own_takes_unlisted_and_unreviewed_and_never_uploads(self):
        d = self.w.dump("nes", "ee" * 20, ["title"])
        rel = self.w.build(own=True, out=Path(self.tmp.name) / "own")
        rows = index_of(rel.folder)
        self.assertIn(("ee" * 20, "unlisted", d["title1"]), {(r["sha1"], r["list"], r["take"]) for r in rows})
        self.assertIn(self.a["title1"], {r["take"] for r in rows})
        self.assertTrue((rel.folder / publish.OWN).is_file())
        with self.assertRaisesRegex(publish.Refused, "--own"):
            publish.upload(rel.folder, gh=self.fail, cleared=True)

    def fail(self, args):
        raise AssertionError(f"gh ran: {args}")

    def test_upload_waits_on_the_owner(self):
        rel = self.w.build()
        self.assertFalse(publish.CLEARED)
        with self.assertRaisesRegex(publish.Refused, "f75caa64"):
            publish.upload(rel.folder, gh=self.fail)

    def test_upload_cuts_the_release_then_empties_older_ones(self):
        rel = self.w.build()
        asked = []

        def gh(args):
            asked.append(args)
            if args[:2] == ["release", "list"]:
                return json.dumps([{"tagName": "frames-2026.12"}, {"tagName": "frames-2026.11"}])
            if args[:2] == ["release", "view"]:
                return json.dumps({"assets": [{"name": "index.tsv.gz"}, {"name": "nes.tar"}]})
            return ""
        publish.upload(rel.folder, gh=gh, cleared=True, log=lambda m: None)
        create = asked[0]
        self.assertEqual(create[:5], ["release", "create", "frames-2026.12", "--repo", publish.REPO])
        sent = sorted(Path(a).name for a in create if a.startswith("/"))
        self.assertNotIn("refused.tsv", sent)
        self.assertEqual(sent, sorted(rel.assets + ["CREDITS.md"]))  # the notes file, and every asset
        self.assertEqual([a[:4] for a in asked if "delete-asset" in a],
                         [["release", "delete-asset", "frames-2026.11", "index.tsv.gz"],
                          ["release", "delete-asset", "frames-2026.11", "nes.tar"]])
        self.assertFalse(any(a[:2] == ["release", "view"] and a[2] == "frames-2026.12" for a in asked))

    def test_cli_builds_and_upload_stops(self):
        out = Path(self.tmp.name) / "cli" / "frames-2026.12"
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()) as said, contextlib.redirect_stderr(err):
            code = cli.main(["publish", "--work", str(self.w.work), "--repo", str(self.w.repo), "--out", str(out),
                             "--day", DAY, "--upload"])
        self.assertEqual(code, 1)
        self.assertIn("8 takes of 3 dumps", said.getvalue())
        self.assertIn("f75caa64", err.getvalue())
        self.assertEqual(publish.check(out), [])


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
        self.assertEqual([t.subject for t in lines], [f"sha1:{A}", f"sha1:{BARE}", f"sha1:{C}"])
        self.assertEqual(names, ["Rocket Moth (Europe) (Rev 1)", "Rocket Moth (USA)"])
        self.assertTrue(all("Rocket" not in t.line() for t in lines))  # IDs only on the list

    def test_no_match_suggests(self):
        lines, near = takedowns.game_lines([GAMES_DAT], "nes", "moth", "#12", DAY)
        self.assertEqual(lines, [])
        self.assertEqual(near, ["Rocket Moth", "Rocket Moth II"])

    def test_list_parses_and_checks(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "takedowns.tsv"
            p.write_text(f"{takedowns.HEADER}\nnes\tsha1:{A}\t#1\t{DAY}\tnote\ngb\ttake:{C}:{'1' * 16}\tmail\t{DAY}\n")
            lines = takedowns.read(p)
            self.assertEqual(takedowns.check(lines), [])
            gone = takedowns.Gone(lines)
            self.assertTrue(gone.dump("nes", None, A))
            self.assertTrue(gone.take("gb", C, "1" * 16))
            self.assertFalse(gone.dump("gb", A))
            self.assertEqual(len(takedowns.check(lines + lines[:1])), 1)
            for bad in (f"snes\tsha1:{A}\t#1\t{DAY}", f"nes\tsha1:{A[:39]}\t#1\t{DAY}", f"nes\tsha1:{A}\t\t{DAY}",
                        f"nes\tsha1:{A}\t#1\tsoon"):
                p.write_text(bad + "\n")
                with self.assertRaises(ValueError):
                    takedowns.read(p)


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
        self.assertEqual([t.subject for t in lines], ["program:0a0b0c0d:4096", "program:ffff0001:512"])
        self.assertEqual(names, ["Rocket Moth, The (1991, Moth Works): MOTH.EXE",
                                 "Rocket Moth, The (1992, Moth Works): MOTH.COM",
                                 "Rocket Moth, The (Shareware): Disk1.ima, a disk image: no line"])
        self.assertTrue(all("Moth" not in t.line() for t in lines))  # IDs only on the list
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "takedowns.tsv"
            p.write_text(takedowns.HEADER + "\n" + "".join(t.line() + "\n" for t in lines))
            gone = takedowns.Gone(takedowns.read(p))
        self.assertTrue(gone.dump("dos", "aa" * 20, programs=["11111111:1", "ffff0001:512"]))
        self.assertFalse(gone.dump("dos", "aa" * 20, programs=["12345678:9000"]))
        self.assertFalse(gone.dump("nes", "aa" * 20, programs=["ffff0001:512"]))

    def test_no_program_suggests(self):
        self.assertEqual(takedowns.game_lines([DOS_DAT], "dos", "moth", "#13", DAY),
                         ([], ["Rocket Moth II", "Rocket Moth, The"]))

    def test_a_program_line_only_for_dos(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "takedowns.tsv"
            p.write_text(f"dos\tprogram:0a0b0c0d:4096\t#1\t{DAY}\n")
            self.assertEqual(len(takedowns.read(p)), 1)
            for bad in (f"nes\tprogram:0a0b0c0d:4096\t#1\t{DAY}", f"dos\tprogram:0a0b0c0d\t#1\t{DAY}",
                        f"dos\tprogram:0A0B0C0D:4096\t#1\t{DAY}", f"dos\tprogram:0a0b0c0d:0\t#1\t{DAY}"):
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
                                 "--day", DAY, "--dat", str(dat)])
        self.assertEqual(code, 0)
        self.assertEqual(out.getvalue().splitlines(),
                         [f"dos\tprogram:0a0b0c0d:4096\t#13\t{DAY}\tevery dump started by a program of the "
                          "game named in #13", f"dos\tprogram:ffff0001:512\t#13\t{DAY}\tevery dump started by a "
                          "program of the game named in #13"])
        self.assertIn("2 programs from 3 entries", err.getvalue())

    def test_fetch_takes_dos_dat(self):
        asked = []
        takedowns.fetch_dats("dos", get=lambda url: asked.append(url) or DOS_DAT)
        self.assertEqual(asked, [lists.PROGRAM_RAW.format(name="DOS.dat")])


class FramesRepoTest(unittest.TestCase):
    """frames-repo/ is what the owner pushes to create Deep-Cuts/picture-disc-frames."""

    def test_its_lists_parse(self):
        self.assertEqual(takedowns.read(ROOT / "frames-repo" / "takedowns.tsv"), [])

    def test_wrong_frame_form_has_the_ids_liner_notes_fills(self):
        text = (ROOT / "frames-repo" / ".github" / "ISSUE_TEMPLATE" / "wrong-frame.yml").read_text()
        self.assertEqual(re.findall(r"^\s+id: (\w+)$", text, re.M), ["system", "sha1", "take", "reason", "words"])

    def test_frames_for_a_dump_form_holds_a_submission(self):
        text = (ROOT / "frames-repo" / ".github" / "ISSUE_TEMPLATE" / "frames-for-a-dump.yml").read_text()
        self.assertEqual(re.findall(r"^\s+id: (\w+)$", text, re.M), ["system", "sha1", "submission", "checks"])
        self.assertIn("capture --share", text)

    def test_readme_gives_the_credit_line_and_assets(self):
        text = (ROOT / "frames-repo" / "README.md").read_text()
        self.assertIn(publish.NO_RIGHTS, " ".join(text.split()))
        self.assertIn(publish.INDEX_HEADER, text)
        self.assertIn(publish.LATEST + "index.tsv.gz", text)


if __name__ == "__main__":
    unittest.main()
