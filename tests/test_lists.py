"""The dump lists, read from made-up DATs through a fake GitHub; nothing is fetched."""

import hashlib
import json
import tempfile
import unittest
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
            if url == lists.RAW.format(list=lst, name=urllib.parse.quote(name)):
                return b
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
        self.assertFalse(kept.read("nes"))


if __name__ == "__main__":
    unittest.main()
