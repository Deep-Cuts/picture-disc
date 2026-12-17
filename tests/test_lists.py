"""The dump lists, read from made-up DATs through a fake GitHub; nothing is fetched."""

import hashlib
import json
import tempfile
import unittest
import urllib.error
import urllib.parse
from pathlib import Path

from picturedisc import lists

GAME = hashlib.sha1(b"a game").hexdigest()
OTHER = hashlib.sha1(b"another game").hexdigest()


def dat(*sha1s: str) -> bytes:
    games = "".join(f'game (\n\tname "Game {i} (World)"\n\trom ( name "Game {i} (World).gb" size 6 '
                    f'crc 00000000 sha1 {s.upper()} )\n)\n' for i, s in enumerate(sha1s))
    return ('clrmamepro (\n\tname "Nintendo - Game Boy"\n)\n\n' + games).encode()


class GitHub:
    """Serves listings and DATs for the URLs lists.update asks for, and counts the asks."""

    def __init__(self, files: dict[str, bytes]):
        self.files = files  # "<list>/<name>.dat": bytes
        self.asked: list[str] = []

    def __call__(self, url: str) -> bytes:
        self.asked.append(url)
        for lst in lists.LISTS:
            if url == lists.LISTING.format(list=lst):
                return json.dumps([{"name": p.split("/", 1)[1], "type": "file", "sha": lists.blob_sha(b)}
                                   for p, b in self.files.items() if p.startswith(lst + "/")]).encode()
        for p, b in self.files.items():
            lst, name = p.split("/", 1)
            if lst == "dat":
                if url == lists.PROGRAM_FILE.format(name=urllib.parse.quote(name)):
                    return json.dumps({"name": name, "type": "file", "sha": lists.blob_sha(b), "content": ""}).encode()
                if url == lists.PROGRAM_RAW.format(name=urllib.parse.quote(name)):
                    return b
            elif url == lists.RAW.format(list=lst, name=urllib.parse.quote(name)):
                return b
        if url.startswith(lists.PROGRAM_FILE.format(name="")):
            raise urllib.error.HTTPError(url, 404, "Not Found", None, None)
        raise OSError(f"404 {url}")


class ListsTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.work = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def test_sha1s_only(self):
        self.assertEqual(lists.sha1s(dat(OTHER, GAME, GAME)), sorted([GAME, OTHER]))

    def test_blob_sha_is_gits(self):
        # `git hash-object` of a file holding "hello\n".
        self.assertEqual(lists.blob_sha(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a")

    def test_update_fetches_only_what_moved(self):
        gh = GitHub({"no-intro/Nintendo - Game Boy.dat": dat(GAME)})
        done = lists.update(self.work, ["gb"], get=gh, log=lambda m: None)
        self.assertEqual(done["fetched"], ["no-intro/Nintendo - Game Boy"])
        kept = lists.kept(self.work, "no-intro", "Nintendo - Game Boy")
        self.assertNotIn("Game 0", kept.read_text(), "no name from a DAT is kept")
        self.assertEqual(len(gh.asked), 5)  # four listings and one DAT
        gh.asked.clear()
        done = lists.update(self.work, ["gb"], get=gh, log=lambda m: None)
        self.assertEqual((done["fetched"], done["same"]), ([], ["no-intro/Nintendo - Game Boy"]))
        self.assertEqual(len(gh.asked), 4)  # the listings only
        gh.files["no-intro/Nintendo - Game Boy.dat"] = dat(GAME, OTHER)
        lists.update(self.work, ["gb"], get=gh, log=lambda m: None)
        self.assertEqual(lists.Lists(self.work).lookup("gb", OTHER), "no-intro")
        del gh.files["no-intro/Nintendo - Game Boy.dat"]
        done = lists.update(self.work, ["gb"], get=gh, log=lambda m: None)
        self.assertEqual(done["gone"], ["no-intro/Nintendo - Game Boy"])
        self.assertFalse(kept.exists())

    def test_a_dat_that_isnt_the_listed_one_is_refused(self):
        gh = GitHub({"no-intro/Nintendo - Game Boy.dat": dat(GAME)})
        real = gh.__call__

        def tampered(url):
            data = real(url)
            return data + b"\n" if url.startswith("https://raw.") else data
        with self.assertRaises(ValueError):
            lists.update(self.work, ["gb"], get=tampered, log=lambda m: None)
        self.assertFalse(lists.Lists(self.work).read("gb"))

    def test_first_list_wins_and_headerless(self):
        gh = GitHub({"tosec/Nintendo - Game Boy.dat": dat(GAME, OTHER),
                     "no-intro/Nintendo - Game Boy.dat": dat(GAME)})
        lists.update(self.work, ["gb"], get=gh, log=lambda m: None)
        kept = lists.Lists(self.work)
        self.assertEqual(kept.lookup("gb", GAME), "no-intro")
        self.assertEqual(kept.lookup("gb", OTHER), "tosec")
        unknown = hashlib.sha1(b"nobody's").hexdigest()
        self.assertIsNone(kept.lookup("gb", unknown))
        self.assertEqual(kept.lookup("gb", unknown, headerless=OTHER), "tosec")
        # A NES file whose header isn't No-Intro's: TOSEC names it whole, No-Intro without
        # its header, and No-Intro comes first (every NES game of the proof set, 2026-12-17).
        self.assertEqual(kept.lookup("gb", OTHER, headerless=GAME), "no-intro")
        self.assertFalse(kept.read("nes"))

    def test_a_game_boy_dump_is_found_in_either_game_boys_list(self):
        # Pokemon Yellow, a Game Boy cart with colours, sits in rime's gbc folder as a .gbc;
        # No-Intro lists it under Game Boy (2026-12-17).
        gh = GitHub({"no-intro/Nintendo - Game Boy.dat": dat(GAME),
                     "no-intro/Nintendo - Game Boy Color.dat": dat(OTHER)})
        lists.update(self.work, ["gbc"], get=gh, log=lambda m: None)
        kept = lists.Lists(self.work)
        self.assertEqual(kept.lookup("gbc", GAME), "no-intro")
        self.assertEqual(kept.lookup("gb", OTHER), "no-intro")
        self.assertIsNone(kept.lookup("nes", GAME))


DOS_DAT = b"""clrmamepro (
\tname "DOS"
)

game (
\tname "Emeritus Pong"
\trom ( name "empong.exe" size 249856 crc 2D4F4A0A )
)

game (
\tname "Some Game"
\trom ( name "Disk1.ima" size 368640 crc 05B94499 )
)

game (
\tname "Zmiy"
\trom ( name "ZMIY.EXE" size 10698 crc 7E503DE0 )
)
"""


class ProgramsTest(unittest.TestCase):
    """DOS games, named by their programs in libretro-database's dat/DOS.dat."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.work = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def test_program_keys(self):
        # Programs only, not disk images; the DAT's names are never kept.
        self.assertEqual(lists.program_keys(DOS_DAT), ["2d4f4a0a:249856", "7e503de0:10698"])

    def test_update_and_lookup(self):
        gh = GitHub({"dat/DOS.dat": DOS_DAT})
        done = lists.update(self.work, ["dos"], get=gh, log=lambda m: None)
        self.assertEqual(done["fetched"], ["libretro-dos/DOS"])
        self.assertEqual(len(gh.asked), 2)   # the file's entry and the file; no metadat listing
        kept = lists.kept(self.work, "libretro-dos", "DOS")
        self.assertNotIn("Pong", kept.read_text())
        gh.asked.clear()
        self.assertEqual(lists.update(self.work, ["dos"], get=gh, log=lambda m: None)["same"], ["libretro-dos/DOS"])
        self.assertEqual(len(gh.asked), 1)
        found = lists.Lists(self.work)
        self.assertTrue(found.read("dos"))
        self.assertEqual(found.lookup("dos", GAME, programs=["00000000:5", "2d4f4a0a:249856"]), "libretro-dos")
        self.assertIsNone(found.lookup("dos", GAME, programs=["05b94499:368640"]))
        self.assertIsNone(found.lookup("gb", GAME, programs=["2d4f4a0a:249856"]), "DOS's list only")
        del gh.files["dat/DOS.dat"]
        self.assertEqual(lists.update(self.work, ["dos"], get=gh, log=lambda m: None)["gone"], ["libretro-dos/DOS"])
        self.assertFalse(kept.exists())

    def test_the_test_games(self):
        """Two of the six DOS test games' programs are in DOS.dat (2026-12-16): Smiley's and
        Zmiy's. ZZT's, Says Who's, Mistral's and Senet's aren't."""
        from picturedisc import dos
        roms = Path(__file__).resolve().parent / "roms"
        keys = {g: dos.program_keys(dos.canonical(dos.unpack(roms / g / f"{g}.zip")))
                for g in ("smiley", "zmiy", "mistral")}
        self.assertEqual(keys, {"smiley": ["d911d3be:54205"], "zmiy": ["7e503de0:10698"],
                                "mistral": ["74e1c3f9:299520"]})


if __name__ == "__main__":
    unittest.main()
