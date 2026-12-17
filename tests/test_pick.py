"""Picking the title and a gameplay frame by rule (pick.py, probe.py, takes.py, play.py).

No core is loaded. The fixtures in tests/fixtures are the test ROMs' runs under
the pinned cores, recorded by scripts/record-fixtures: every sample's measures
and signature and every answer the core gave (probes, pokes, effects). The
picks are decided again from them here. The walker's case, an animated title
it can't get past, runs on a made-up game (fakecore.py).
"""

import json
import unittest
from array import array
from pathlib import Path

from fakecore import FakeCore

from picturedisc import pick, play, probe, systems, takes, walk

FIXTURES = Path(__file__).resolve().parent / "fixtures"

# What each test ROM's run picks (2026-12-15, the pinned gambatte and fceumm). Looked at
# by eye: every title is the game's own title page; every gameplay frame is play (the DOS
# picks at the end are the exception, and say so).
EXPECTED = {
    # The title page with its story; the puzzle floor through the still fallback.
    "libbet": ({"line": "boot", "frame": 408, "how": "probe"}, {"line": "played", "frame": 588}),
    # The logo over the city. No gameplay, rightly: the city moving behind the logo is the
    # title (the logo rule), and the save and new-city menus need choices blind presses
    # don't make.
    "ucity": ({"line": "boot", "frame": 60, "how": "probe"}, None),
    # The "Press Start Button" page; missiles over the town, after the poke turned down
    # the tutorial panel that scored above them.
    "thwaite": ({"line": "boot", "frame": 12, "how": "probe"}, {"line": "played", "frame": 318}),
    # The squirrel title; running through the first level.
    "nova": ({"line": "boot", "frame": 18, "how": "probe"}, {"line": "played", "frame": 2364}),
    # Thwaite again as a script (the pad policy's own presses), picked as a walk is.
    "thwaite-script": ({"line": "script", "frame": 12, "how": "first screen left"},
                       {"line": "script", "frame": 318}),
    # The Spectrum (the pinned fuse, 120 s). Snake by its per-dump script (tests/scripts/zx):
    # its menu, the screen Enter left, and the snake halfway round the field, grown by what
    # it ate.
    "snake": ({"line": "script", "frame": 282, "how": "last screen left"}, {"line": "script", "frame": 2874}),
    # Snake as a .z80 snapshot made from its tape (tests/zxsnap.py), walked: its menu, the
    # screen Enter left, and the first level at skill 5.
    "snakez80": ({"line": "walk", "frame": 546, "how": "last screen left"}, {"line": "walk", "frame": 654}),
    # A World of One-Way, walked: its menu, a few words on black, and its first level.
    "oneway": ({"line": "walk", "frame": 1224, "how": "last screen left"}, {"line": "walk", "frame": 1422}),
    # 666, walked: a page of its tutorial in its own font, the one-pick title (the takes
    # below turn it down as text and keep the loading screen), and the bike ride.
    "666": ({"line": "walk", "frame": 2832, "how": "last screen left"}, {"line": "walk", "frame": 2940}),
    # DOS (the pinned dosbox_pure, 90 s, walked). The one-pick rule's title is the last
    # screen a press left; the takes below are what a run keeps (see docs/dos.md).
    # ZZT: the demo world's title board, and the player on its first board (2026-12-16: a
    # poke's changed cells are read, not the whole board of words).
    "zzt": ({"line": "walk", "frame": 1620, "how": "last screen left"}, {"line": "walk", "frame": 3468}),
    # Says Who: its S logo holding still, and the board waiting for its first sequence,
    # which answers right and left (2026-12-16).
    "sayswho": ({"line": "walk", "frame": 90, "how": "still"}, {"line": "walk", "frame": 942}),
    # Smiley and Senet have no title page: their first screen is play, so no title.
    "smiley": (None, {"line": "walk", "frame": 426}),
    # Mistral: the last screen a press left before play would be, a suspect's dossier; no
    # play (its menus' bars, up and down, stay where they are left: pick.Session._goes_on).
    "mistral": ({"line": "walk", "frame": 810, "how": "last screen left"}, None),
    "senet": (None, {"line": "walk", "frame": 804}),
    # Zmiy: the last screen a press left, after the walk quit it.
    "zmiy": ({"line": "walk", "frame": 5394, "how": "last press"}, None),
    # Block Drop: its "click to start" page left, and its stack answering the mouse.
    "blkdrop": ({"line": "walk", "frame": 540, "how": "last screen left"}, {"line": "walk", "frame": 6288}),
    # The C64 (the pinned vice_x64sc, 120 s, walked), on a made-up game behind a made-up
    # crack intro (tests/c64prog.py). Space leaves the intro, fire the title: the title is
    # the last screen left before play, and play is the ball under the falling blocks.
    "c64-hop": ({"line": "walk", "frame": 576, "how": "last screen left"}, {"line": "walk", "frame": 888}),
    # The same with the game's title cut: the one-pick rule's title is the crack intro, which
    # the takes turn down (below).
    "c64-hopcut": ({"line": "walk", "frame": 462, "how": "last screen left"}, {"line": "walk", "frame": 726}),
}


# The takes each run keeps, [kind, rank, line, frame, take id], and the takes it reports
# turning down, [kind, line, frame, reasons, take id] (2026-12-15, looked at by eye).
TAKES = {
    # Libbet's only title is its page of text, kept as the one title there is. Its puzzle floor
    # looks the same all through, so one gameplay take; the floor fading in is turned down.
    "libbet": ([["title", 1, "boot", 408, "fa741a1d6fa17351"], ["snap", 1, "played", 588, "d1137061b7b6a731"]],
               [["snap", "played", 438, ["fade", "still"], "854c7a29ac763bad"]]),
    # The logo over the city. The menu of words Start leads to isn't looked at: the logo passed
    # (pick.Walk.titles' spare titles, 2026-12-17). The city behind the logo shows the title;
    # the save-slot pages after it are blank black screens of words.
    "ucity": ([["title", 1, "boot", 60, "f2d186eafe5b0a40"]],
              [["snap", "boot", 1110, ["title", "still"], "a968ff1a80b14e61"],
               ["snap", "boot", 2070, ["title", "still"], "3492ba49b4fa2f7a"],
               ["snap", "boot", 72, ["fade", "title", "still"], "3cb0868508a563f2"],
               ["snap", "played", 204, ["blank", "fade", "text"], "fce7729501bbb092"],
               ["snap", "played", 408, ["blank", "fade", "text"], "c031e43288e4eba6"]]),
    # The "thwaite" logo menu Start leads to, over the copyright page the probe found (text).
    # Two gameplay takes: missiles over the whole town, and later over what is left of it. The
    # rest of the night looks too like one or the other (VARIETY); the tutorial panel doesn't
    # answer the pad (story).
    "thwaite": ([["title", 1, "landing", 210, "49db4e2819688d5d"], ["snap", 1, "played", 318, "f98d3090caf063a6"],
                 ["snap", 2, "played", 2376, "efa0e73e774c44f6"]],
                [["title", "boot", 12, ["text"], "ee08422ed1f59892"],
                 ["snap", "played", 150, ["story"], "868b012dda27283c"],
                 ["snap", "played", 444, ["duplicate"], "5f3ae2aef6494060"],
                 ["snap", "played", 2634, ["duplicate"], "027819593ff109a6"]]),
    # The squirrel title (the main menu after it, a page of words, isn't looked at); three
    # stretches of the first level. The story pages before play are turned down as blank (white pages, a few
    # words), still and text; set against the title only where either shows something
    # (takes.apart, 2026-12-16), they no longer look like it.
    "nova": ([["title", 1, "boot", 18, "d6ee6bf875df716c"], ["snap", 1, "played", 2364, "9caa0223fc2484a4"],
              ["snap", 2, "played", 2586, "f94ca58836a2c09c"], ["snap", 3, "played", 2154, "d1b2ea7575796f45"]],
             [["snap", "played", 2370, ["duplicate"], "af0398a0ae84d956"],
              ["snap", "played", 2592, ["duplicate"], "ab6b75a1114bd0f4"],
              ["snap", "played", 2058, ["fade"], "4a9fe2c940f7d9dd"],
              ["snap", "played", 102, ["fade", "still", "text"], "4c2b5c66fa6116af"],
              ["snap", "played", 360, ["still", "text"], "490899eae92785de"],
              ["snap", "played", 1092, ["blank", "fade", "still", "text"], "cb6e550fd62093f2"],
              ["snap", "played", 1590, ["blank", "fade", "still", "text"], "b55ea5599b197d91"]]),
    # As a script there is no Start probe to find the logo menu: the copyright page is the one
    # title, kept though it is a page of text.
    "thwaite-script": ([["title", 1, "script", 12, "ee08422ed1f59892"], ["snap", 1, "script", 318, "f98d3090caf063a6"],
                        ["snap", 2, "script", 2376, "efa0e73e774c44f6"]],
                       [["snap", "script", 312, ["duplicate"], "2d2158b02c1b9c3a"],
                        ["snap", "script", 2634, ["duplicate"], "027819593ff109a6"]]),
    # Snake: one gameplay take, as walked: a small snake on an empty field looks the same all
    # round (VARIETY).
    "snake": ([["title", 1, "script", 282, "1e09e34fcb3d8612"], ["snap", 1, "script", 2874, "3beca70e070c03a3"]],
              [["snap", "script", 2898, ["duplicate"], "ed9055c8f82e2e67"]]),
    # Snake's snapshot, walked: the same menu as the tape's, and the first level. The snake
    # runs into the wall as the walk doesn't steer: the rest is a game over (still).
    "snakez80": ([["title", 1, "walk", 546, "1e09e34fcb3d8612"], ["snap", 1, "walk", 654, "5bb8537e8c625a24"]],
                 [["snap", "walk", 672, ["duplicate"], "4a6a02c3da53d0f8"],
                  ["snap", "walk", 1260, ["still"], "0343e41123b829f0"],
                  ["snap", "walk", 1428, ["still"], "fa7e30534fb97a6a"]]),
    # One-Way's menu was blank by pixels (2% ink), and its ASM 2021 contest splash the title.
    # Its menu cycles its title's colours, which no longer counts as a press taking, so the
    # walk gets to 1 (Start) and the first level.
    "oneway": ([["title", 1, "walk", 1224, "2470d2b0a35e60c7"], ["snap", 1, "walk", 1422, "a1af39f4ba23d0ea"]],
               [["snap", "walk", 1428, ["duplicate"], "b28dc77ebb3b2b77"]]),
    # 666: the loading screen, which shows for one frame, and the bike ride. The tutorial
    # page the press before play left is words in the game's own font (text, 2026-12-16).
    "666": ([["title", 1, "loading", 5, "40673260a28dd8c8"], ["snap", 1, "walk", 2940, "b699581544dd3db7"]],
            [["title", "walk", 2832, ["text"], "cacc4427063fdf5f"],
             ["snap", "walk", 2964, ["duplicate"], "ee40f17b83dc2bb7"]]),
    # DOS. ZZT: the demo world's title board with its menu, and the player standing on the
    # demo's first board, a board of words a poke answered (2026-12-16). The About page is
    # a page of words (text).
    "zzt": ([["title", 1, "walk", 1620, "d69b3dd0887ae239"], ["snap", 1, "walk", 3468, "b08e6b3018190e8a"]],
            [["title", "walk", 1398, ["text"], "9a57f3c337ca078a"],
             ["snap", "walk", 3498, ["duplicate", "text"], "296b9d7c4dc71bbf"]]),
    # Says Who: the S logo, still before the walk's first key, and the board waiting for
    # its first sequence (2026-12-16; it was kept as a second title). The board lit or
    # saying "incorrect" doesn't answer (story).
    "sayswho": ([["title", 1, "walk", 90, "7ab77b40261acc15"], ["snap", 1, "walk", 942, "5f4a5e638bb9231b"]],
                [["snap", "walk", 618, ["story"], "34443b677fb61a21"],
                 ["snap", "walk", 1932, ["story"], "204c9c6ae7d2b8c3"],
                 ["snap", "walk", 210, ["fade", "still"], "13c5941c91714c6d"]]),
    # Smiley has no title page: its play screen holding still was the title, and its later
    # play was turned down as looking like it. Now the first play drops that title
    # (pick.decide_line's play_itself) and four takes of play are kept (2026-12-16).
    "smiley": ([["snap", 1, "walk", 426, "d0c322c5aac9a5cf"], ["snap", 2, "walk", 1176, "5939c173cc413f31"],
                ["snap", 3, "walk", 1542, "957a14e6356002cd"], ["snap", 4, "walk", 2160, "6446d9cdd4cf4753"]],
               [["snap", "walk", 432, ["duplicate"], "cb6a381404a54f09"],
                ["snap", "walk", 1188, ["duplicate"], "063abeda21575721"]]),
    # Mistral: its main menu; the second title is a suspect's dossier (a miss). The sound card
    # question is turned down as text. A turn-based game of menus: no gameplay, as up and
    # down move their bars, which stay where they are left (pick.Session._goes_on).
    "mistral": ([["title", 1, "walk", 510, "4f4f649bbdafe77a"], ["title", 2, "walk", 810, "16ca41c7aba92dd4"]],
                [["title", "walk", 288, ["duplicate", "text"], "16b1275a640cbdb5"],
                 ["snap", "walk", 1098, ["title"], "6c3f25e1e8b5586d"],
                 ["snap", "walk", 1320, ["still"], "3a652cf473d4a7c7"],
                 ["snap", "walk", 1608, ["title", "still"], "d319a55b186b7ea3"]]),
    # Senet has no title page: the board was the title. Now it is play (its highlight answers
    # a poke), kept with the walk's refused move in the bottom line (a small miss).
    "senet": ([["snap", 1, "walk", 804, "3980f5ce94dbd8ea"]],
              [["snap", "walk", 822, ["duplicate", "unstable", "text"], "0c493d91af18d5ca"]]),
    # Zmiy has no title page: the snake's start stands in. The walk quits it to the DOS
    # prompt (the core is revived from its state); no gameplay.
    "zmiy": ([["title", 1, "walk", 78, "f893a882a72e2a9e"]],
             [["title", "walk", 4284, ["unstable"], "f3049e7f392bb662"],
              ["title", "walk", 954, ["text"], "c980f612e466e36b"],
              ["snap", "walk", 5466, ["blank", "fade", "title", "unstable", "text"], "0ea12f59d1c00585"]]),
    # Block Drop: its "click to start" page, held still before a key, and its stack answering
    # clicks (pick.Session._click). Its "game paused" box, as the walk's Space pauses it, is
    # turned down as still: the play stops moving after it (takes.GOES_ON, 2026-12-16).
    "blkdrop": ([["title", 1, "walk", 462, "8ad84a93adeaa801"], ["snap", 1, "walk", 6288, "f4b98bd5e708e2fa"]],
                [["snap", "walk", 6240, ["duplicate"], "294099184855a4c3"],
                 ["snap", "walk", 3930, ["still"], "a566113177cd069c"]]),
    # The made-up C64 game: its title (HOP in blocks), the ball under the falling blocks. Play
    # looks the same all through (VARIETY).
    "c64-hop": ([["title", 1, "walk", 576, "0da839f3eb2d2dd0"], ["snap", 1, "walk", 888, "0101ba9e0e698fd8"]],
                [["snap", "walk", 2484, ["duplicate"], "8ab514b52ac77053"]]),
    # With its title cut, the crack intro is the only title found, and it is turned down as
    # wrong (CRACKED and GREETINGS, PRESENTS over raster bars): no title (2026-12-16).
    "c64-hopcut": ([["snap", 1, "walk", 726, "0101ba9e0e698fd8"]],
                   [["title", "walk", 462, ["wrong"], "e1392a0bd9c1ffcb"],
                    ["snap", "walk", 2322, ["duplicate"], "8ab514b52ac77053"]]),
}


def fixture(name: str) -> dict:
    return json.loads((FIXTURES / f"{name}.json").read_text())


def sample(frame, sig, bg=0.5, detail=0.3, colours=8, diff=0.0):
    return takes.Sample(frame, bg, detail, colours, diff, array("I", sig))


class FixtureTest(unittest.TestCase):
    def test_each_fixture_picks_what_it_did(self):
        self.assertEqual(sorted(EXPECTED), sorted(p.stem for p in FIXTURES.glob("*.json")))
        for name, (title, snap) in EXPECTED.items():
            with self.subTest(name):
                data = fixture(name)
                got = pick.picked(pick.replay(data))
                self.assertEqual(got, {"title": title, "snap": snap})
                self.assertEqual(got, data["picked"], "the fixture was recorded with other picks")

    def test_each_fixture_keeps_its_takes(self):
        for name, (kept, turned) in TAKES.items():
            with self.subTest(name):
                data = fixture(name)
                got = pick.summary(pick.replay(data))
                self.assertEqual(got, {"takes": kept, "rejects": turned})
                self.assertEqual(got, data["takes"], "the fixture was recorded with other takes")

    def test_up_to_two_titles_and_four_gameplay_takes(self):
        for name in TAKES:
            r = pick.replay(fixture(name))
            kinds = [t["kind"] for t in r["takes"]]
            self.assertLessEqual(kinds.count("title"), takes.TITLES)
            self.assertLessEqual(kinds.count("snap"), takes.SNAPS)
            self.assertEqual(len({t["facts"]["take"] for t in r["takes"]}), len(r["takes"]))
            for t in r["rejects"]:
                self.assertTrue(set(t["reasons"]) <= set(takes.REASONS))
                self.assertEqual(t["reason"], t["reasons"][0])

    def test_a_known_bad_screen_is_turned_down(self):
        # Name Thwaite's logo menu a known bad screen: it goes as `boot`, and the copyright
        # page, a page of text, is the title after all, being the only one left.
        data = fixture("thwaite")
        menu = data["looks"]["landing"]["210"]["screen"]
        r = pick.summary(pick.replay(data, screens=[(menu, "made-up bad screen")]))
        self.assertIn(["title", "landing", 210, ["boot"], "49db4e2819688d5d"], r["rejects"])
        self.assertEqual(r["takes"][0], ["title", 1, "boot", 12, "ee08422ed1f59892"])

    def test_a_crack_intro_is_never_kept_as_a_title(self):
        # The made-up intro's words, as read from the C64's screen memory, and its raster bars.
        data = fixture("c64-hopcut")
        intro = data["looks"]["walk"]["462"]
        self.assertEqual((intro["words"], intro["bars"]), (["PRESENTS", "CRACKED", "GREETINGS"], 8))
        # Without the words it would have been kept, as the one title there is.
        for facts in data["looks"]["walk"].values():
            facts.pop("words", None)
        r = pick.summary(pick.replay(data))
        self.assertEqual(r["takes"][0], ["title", 1, "walk", 462, "e1392a0bd9c1ffcb"])
        # PRESENTS alone over the bars is enough; PRESENTS on a plain border isn't.
        intro["words"] = ["PRESENTS"]
        self.assertNotIn("title", [t[0] for t in pick.summary(pick.replay(data))["takes"]])
        intro["bars"] = 1
        self.assertEqual(pick.summary(pick.replay(data))["takes"][0][:4], ["title", 1, "walk", 462])

    def test_a_story_panel_doesnt_answer_the_pad(self):
        # Thwaite's tutorial panel ("Move the crosshair...") scores above the missiles,
        # as the experiment found; held Right and held Left run it the same.
        r = pick.replay(fixture("thwaite"))
        self.assertEqual(r["ranked"][0]["frame"], 150)
        self.assertGreater(r["ranked"][0]["score"], r["snap"].score)
        self.assertFalse(r["poked"][0]["answers"])
        self.assertTrue(r["poked"][-1]["answers"])

    def test_the_city_behind_the_logo_isnt_gameplay(self):
        r = pick.replay(fixture("ucity"))
        self.assertGreater(r["logo_cells"], 0)
        self.assertEqual(r["candidates"], 0)

    def test_a_puzzle_comes_through_the_still_fallback(self):
        r = pick.replay(fixture("libbet"))
        self.assertFalse(r["snap"].moving)

    def test_an_answer_the_fixture_lacks_fails_loudly(self):
        data = fixture("nova")
        data["pokes"] = {}
        with self.assertRaises(KeyError):
            pick.replay(data)

    def test_pack_round_trips(self):
        samples = [sample(6, [0, 1, 2, 300]), sample(12, [5, 5, 5, 70000], diff=0.25)]
        self.assertEqual(takes.unpack(takes.pack(samples)), samples)

    def test_pack_round_trips_signatures_of_two_sizes(self):
        """A DOS game changes its screen's size; its signatures change length with it."""
        samples = [sample(6, [0, 1, 2, 300]), sample(12, [5, 5]), sample(18, [7, 8, 9])]
        packed = takes.pack(samples)
        self.assertEqual(packed["lens"], [4, 2, 3])
        self.assertEqual(takes.unpack(packed), samples)
        self.assertNotIn("lens", takes.pack(samples[:1]))


class ProbeTest(unittest.TestCase):
    FPS = 60

    def boot(self):
        """A logo for two seconds, then the title for good."""
        logo, title = [1] * 50 + [0] * 50, [2] * 50 + [0] * 50
        return [sample(f, logo if f <= 120 else title, diff=1.0 if f in (6, 126) else 0.0)
                for f in range(6, 2401, 6)]

    def test_a_skipped_logo_isnt_the_title(self):
        boot = self.boot()
        menu = [3] * 50 + [0] * 50

        def probe_at(t):  # Start skips the logo to the title, and leaves the title for a menu
            return array("I", [2] * 50 + [0] * 50) if t <= 120 else array("I", menu)
        title = probe.start_probe(boot, list(range(0, 2401, 60)), self.FPS, probe_at)
        self.assertEqual(title["state"], 180)  # 60 and 120 only cut the logo short
        self.assertGreater(title["frame"], 120)

    def test_an_intro_skipped_to_a_title_that_sparkles_isnt_the_title(self):
        """Link's Awakening: Start skips the storm to the title, whose sparkles and waves
        leave it 10% off the title the boot itself reaches later (2026-12-17)."""
        boot = self.boot()
        sparkling = [2] * 40 + [5] * 10 + [0] * 50
        menu = [3] * 50 + [0] * 50

        def probe_at(t):
            return array("I", sparkling) if t <= 120 else array("I", menu)
        title = probe.start_probe(boot, list(range(0, 2401, 60)), self.FPS, probe_at)
        self.assertEqual(title["state"], 180)
        self.assertGreater(title["frame"], 120)

    def test_a_screen_is_poked_again_only_after_the_press_that_showed_it(self):
        # A made-up menu: a screen moving in place (A) until 1 at frame 300 shows another (B),
        # which answers the pad only 3 s after the press (a menu that takes its time). 0 at
        # 900 doesn't take: B shows on, so it isn't poked again after that press.
        presses = [[300, "k:1", 6], [900, "k:0", 6]]
        a, b = [1] * 50 + [0] * 50, [2] * 50 + [0] * 50
        samples = [sample(f, a if f < 306 else b, diff=0.1) for f in range(6, 1501, 6)]

        def first(answers_from):
            poked = []

            def poke(i):
                poked.append(samples[i].frame)
                return samples[i].frame >= answers_from
            i = probe.first_play(samples, presses, self.FPS, poke)
            return (samples[i].frame if i is not None else None), poked
        self.assertEqual(first(480), (486, [60, 180, 366, 486]))
        self.assertEqual(first(10 ** 6), (None, [60, 180, 366, 486]))

    def test_start_that_never_acts_falls_back_to_the_still_title(self):
        boot = self.boot()
        title = probe.pad_title(boot, list(range(0, 2401, 60)), self.FPS, lambda t: boot[t // 6 + 14].sig)
        self.assertEqual(title["how"], "still")
        self.assertGreater(title["frame"], 120)
        self.assertEqual(title["state"] % 60, 0)

    def test_play_that_loads_by_itself_has_the_menu_before_it_for_title(self):
        # HesGames: fire on the event list starts a load, the event comes up a minute
        # later, and the script's first presses in it (made before the poke finds play)
        # barely change its screen. No press left a screen; the menu is the title, not
        # the archer at rest.
        menu, event = [3] * 50 + [0] * 50, [4] * 80 + [0] * 20
        samples = [sample(f, menu if f < 600 else event) for f in range(6, 1201, 6)]
        presses = [[300, "b", 25], [700, "right", 30]]
        play = next(i for i, s in enumerate(samples) if s.frame >= 760)
        title = probe.title_from_presses(samples, presses, self.FPS, play, lambda p: 0.0, False)
        self.assertLess(title["frame"], 300)
        self.assertEqual(title["how"], "last press")


class CandidateTest(unittest.TestCase):
    FPS = 60

    def test_rules(self):
        title = sample(60, [1] * 40 + [9] * 60)

        def moving(frames, head):
            return [sample(f, [head] * 40 + [(f // 6 + k) % 7 for k in range(60)], diff=0.1) for f in frames]
        lines = {"played": moving(range(600, 1201, 6), 5)
                 + [sample(f, [0] * 100, bg=1.0, colours=1, diff=0.5) for f in range(1206, 1261, 6)]  # a fade
                 + moving(range(1266, 1801, 6), 5)
                 + moving(range(1806, 2401, 6), 1)}   # the title's logo back over moving play
        ranked = takes.candidates(title, list(range(40)), lines, self.FPS)
        frames = {c.frame for c in ranked}
        self.assertIn(600, frames)
        self.assertTrue(all(600 <= f <= 1140 or 1326 <= f <= 1800 for f in frames), sorted(frames))
        self.assertTrue(all(c.moving for c in ranked))
        later = takes.candidates(title, list(range(40)), lines, self.FPS, {"played": 1500})
        self.assertTrue(later and all(c.frame > 1500 for c in later))

    def test_logo_is_the_fixed_part_less_the_background(self):
        # Cells 0-19 a fixed logo, 20-39 moving, the rest the sky.
        samples = [sample(f, [3] * 10 + [4] * 10 + [(f // 6 + k) % 5 + 5 for k in range(20)] + [0] * 60,
                          diff=0.05) for f in range(6, 600, 6)]
        self.assertEqual(takes.logo(samples, 20, self.FPS), list(range(20)))

    def test_a_frame_round_the_screen_isnt_the_logo(self):
        # A made-up title 16 cells by 12: a red frame (2) round the screen, a logo (3) five
        # cells by two, the rest black (0). The frame is a straight run across or down half
        # the screen or more; the logo's rows are under that.
        w, h = 16, 12
        frame = {n for n in range(w * h) if n // w in (0, h - 1) or n % w in (0, w - 1)}
        logo = {r * w + c for r in (4, 5) for c in range(5, 10)}

        def title(colour):
            return [2 if n in frame else colour if n in logo else 0 for n in range(w * h)]
        self.assertEqual(takes.frame_lines(sorted(frame | logo), w, h), frame)
        held = [sample(f, title(3), diff=0.05) for f in range(6, 600, 6)]
        self.assertEqual(takes.logo(held, 20, self.FPS, w), sorted(logo))
        self.assertEqual(takes.logo(held, 20, self.FPS), sorted(frame | logo))
        # A logo cycling its colours leaves only the frame fixed, and the frame is no logo
        # (a Spectrum title, 2026-12-15): the title then has none.
        cycling = [sample(f, title(3 + f // 6 % 4), diff=0.05) for f in range(6, 600, 6)]
        self.assertEqual(takes.logo(cycling, 20, self.FPS, w), [])
        self.assertEqual(takes.logo(cycling, 20, self.FPS), sorted(frame))

    def test_a_blink_now_and_then_holds_still(self):
        # A dungeon view's health bars blink, 5% of the screen every 1.5 s: steady. A screen
        # changing that much every other sample, or once by a cut, isn't.
        def around(diffs):
            return [sample(6 * k, [0], diff=d) for k, d in enumerate(diffs)]
        blink = [0.0] * 6 + [0.048] + [0.0] * 9
        self.assertTrue(takes.steady(around(blink)))
        self.assertTrue(takes.steady(around([0.0] * 16)))
        self.assertFalse(takes.steady(around([0.0, 0.048] * 8)))
        self.assertFalse(takes.steady(around([0.0] * 6 + [0.4] + [0.0] * 9)))

    def test_still_title_takes_the_longest_detailed_screen(self):
        samples = [sample(f, [1] * 10, detail=0.1, diff=0.0) for f in range(6, 300, 6)]
        samples += [sample(f, [2] * 10, detail=0.4, diff=0.2 if f == 300 else 0.0) for f in range(300, 900, 6)]
        self.assertGreaterEqual(samples[takes.still_title(samples, self.FPS)].frame, 300)


class PolicyTest(unittest.TestCase):
    FPS = 60

    def drive(self, policy, screen_at, frames):
        presses = []
        for f in range(6, frames + 1, 6):
            presses += policy.observe(f, screen_at(f, presses))
        return presses

    def test_a_frozen_page_gets_a_then_start(self):
        page = [[1] * 40 for _ in range(30)]
        presses = self.drive(play.Policy(self.FPS, 1), lambda f, p: page, 4 * self.FPS)
        starts = [p for p in presses if p[1] == "start"]
        self.assertTrue(starts)
        self.assertIn([starts[0][0] - self.FPS // 2, "a", play.TAP], presses)

    def test_a_page_that_answers_a_gets_no_start(self):
        def at(f, presses):
            pressed_a = [p for p in presses if p[1] == "a" and p[0] > 2 * self.FPS]
            return [[2 if pressed_a else 1] * 40 for _ in range(30)]
        presses = self.drive(play.Policy(self.FPS, 1), at, 4 * self.FPS)
        self.assertNotIn("start", [b for _, b, _ in presses])

    def test_slow_play_is_not_still(self):
        # A few cells creep every sample, under 3% a second (Thwaite's night sky).
        def at(f, presses):
            g = [[0] * 40 for _ in range(30)]
            g[(f // 6) % 30][(f // 60) % 40] = 1
            return g
        presses = self.drive(play.Policy(self.FPS, 1), at, 10 * self.FPS)
        self.assertNotIn("start", [b for _, b, _ in presses])
        self.assertIn("right", [b for _, b, _ in presses])


class WalkPickTest(unittest.TestCase):
    """The walker leaves "play or an animated title?" to frame picking. A made-up C64-like
    game at 50 fps: a crack intro (Space leaves it), a title (Fire starts the game, or
    nothing does), play (the pad moves a player)."""
    FPS = 50.0

    def walk(self, core, seconds):
        session = pick.Session(core, self.FPS, systems.SYSTEMS["c64"])
        walker = walk.Walker(walk.WALKS["c64"], self.FPS)
        result = pick.walked(session, pick.Line("walk"), round(seconds * self.FPS), walker, first=False)
        return session, result

    def scene(self, session, result, frame):
        session.goto(result["lines"]["walk"], frame)
        return session.core.s["scene"]

    def test_play_after_an_intro_and_a_title(self):
        session, r = self.walk(FakeCore(), 40)
        self.assertIsNotNone(r["play"])
        self.assertEqual(r["title"]["how"], "last screen left")
        self.assertEqual(self.scene(session, r, r["title"]["frame"]), "title")  # not the crack intro
        self.assertEqual(self.scene(session, r, r["snap"].frame), "play")

    def test_an_animated_title_it_cant_leave_is_the_title_and_not_play(self):
        session, r = self.walk(FakeCore(starts=False), 60)
        self.assertIsNone(r["play"])
        self.assertIsNone(r["snap"])
        self.assertEqual(self.scene(session, r, r["title"]["frame"]), "title")

    def test_a_title_moving_all_over_still_doesnt_answer(self):
        # No fixed logo for the logo rule to catch: only the poke tells it from play.
        session, r = self.walk(FakeCore(starts=False, logo=False), 40)
        self.assertIsNone(r["snap"])
        self.assertTrue(r["poked"])
        self.assertFalse(any(p["answers"] for p in r["poked"]))


if __name__ == "__main__":
    unittest.main()
