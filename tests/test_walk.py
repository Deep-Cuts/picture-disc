"""The walker, fed made-up screens; no core is loaded."""

import json
import tempfile
import unittest
from pathlib import Path

from picturedisc import cli, walk

FPS = 50
W, H = 40, 30  # grid cells


def screen(v: int, band: tuple[int, int] | None = None, w: int = 0) -> list[list[int]]:
    """A grid all `v`, or with rows band[0]..band[1] set to `w`."""
    return [[w if band and band[0] <= y <= band[1] else v] * W for y in range(H)]


def drive(walker: walk.Walker, frames: int, screen_at, react=None) -> list[list]:
    """Feed a sample every 6th frame up to `frames`. `screen_at(f, presses)` gives the
    screen at frame f, given the presses so far. Returns every press made."""
    presses = []
    for f in range(6, frames + 1, 6):
        presses += walker.observe(f, screen_at(f, presses))
    return presses


def walker() -> walk.Walker:
    return walk.Walker(walk.WALKS["c64"], FPS)


TITLE, GAME = 2, 3


def shown(v: int) -> list[list[int]]:
    """A screen of colour v with a band of something drawn on it (a flat screen is a load)."""
    return screen(v, (10, 14), w=9)


def ready() -> list[list[int]]:
    """The C64's READY screen: blue in a light blue border, a line of text."""
    blue, light = walk.WALKS["c64"].machine
    g = [[light] * W for _ in range(H)]
    for y in range(4, H - 4):
        g[y][4:W - 4] = [blue] * (W - 8)
    g[6][5:15] = [light] * 10
    return g


class WalkTest(unittest.TestCase):
    def test_no_press_while_the_machine_loads(self):
        w = walker()
        presses = drive(w, int(walk.LATEST * FPS) - 6, lambda f, p: ready())
        self.assertEqual(presses, [])

    def test_a_cartridge_starts_at_once(self):
        w = walker()
        presses = drive(w, 6 * FPS, lambda f, p: shown(TITLE))
        self.assertEqual(presses[0][1], "k:space")
        self.assertLess(presses[0][0], 6 * FPS)  # the reset, then two still seconds

    def test_waits_out_the_blank_screen_of_a_reset(self):
        w = walker()
        presses = drive(w, 15 * FPS, lambda f, p: screen(0) if f < 2 * FPS else ready() if f < 8 * FPS else shown(TITLE))
        self.assertGreaterEqual(presses[0][0], 10 * FPS)
        self.assertTrue(w.ran)

    def test_a_menu_in_the_machines_blue_is_the_game(self):
        blue = walk.WALKS["c64"].machine[0]
        w = walker()
        presses = drive(w, 10 * FPS, lambda f, p: screen(blue, (10, 12), w=7))
        self.assertTrue(presses)
        self.assertTrue(w.ran)

    def test_presses_anyway_after_latest(self):
        w = walker()
        presses = drive(w, int((walk.LATEST + 3) * FPS), lambda f, p: ready())
        self.assertTrue(presses)
        self.assertGreaterEqual(presses[0][0], walk.LATEST * FPS)
        self.assertFalse(w.ran)

    def test_space_first_on_a_still_title(self):
        w = walker()
        presses = drive(w, 15 * FPS, lambda f, p: ready() if f < 5 * FPS else shown(TITLE))
        self.assertEqual(presses[0][1:], ["k:space", 6])
        self.assertGreaterEqual(presses[0][0], 7 * FPS)  # two seconds after the program ran
        self.assertEqual(w.log[0]["why"], "still")

    def test_moves_on_when_a_press_does_nothing(self):
        w = walker()
        drive(w, 30 * FPS, lambda f, p: ready() if f < 5 * FPS else shown(TITLE))
        buttons = [b for _, b, _ in w.inputs]
        self.assertEqual(buttons[:4], ["k:space", "b", "k:return", "k:f1"])
        self.assertTrue(all(e["took"] is False for e in w.log[:-1]))

    def test_starts_over_after_a_press_takes(self):
        def at(f, presses):
            if f < 5 * FPS:
                return ready()
            fired = [p for p in presses if p[1] == "b"]
            return shown(GAME) if fired and f > fired[0][0] + 30 else shown(TITLE)
        w = walker()
        drive(w, 20 * FPS, at)
        self.assertEqual([b for _, b, _ in w.inputs[:3]], ["k:space", "b", "k:space"])
        self.assertTrue(w.log[1]["took"])

    def test_patience_on_a_screen_that_never_settles(self):
        def at(f, presses):
            if f < 5 * FPS:
                return ready()
            return screen(TITLE, (25, 28), w=f)  # one text line changing all the time
        w = walker()
        drive(w, 40 * FPS, at)
        self.assertGreaterEqual(len(w.inputs), 4)
        self.assertEqual(w.log[0]["why"], "patience")

    def test_most_presses(self):
        w = walker()
        drive(w, 600 * FPS, lambda f, p: ready() if f < 5 * FPS else shown(TITLE))
        self.assertEqual(len(w.log), walk.MOST)

    def test_a_typed_answer_is_one_press(self):
        rules = walk.Walk(moves=walk.WALKS["c64"].moves, text=lambda *seen: "ENTER YOUR NAME")
        w = walk.Walker(rules, FPS, look=lambda: (None,))
        drive(w, 600 * FPS, lambda f, p: shown(TITLE))
        self.assertEqual(len(w.log), walk.MOST)  # Lemonade ran out of keys, not presses (2026-12-15)
        self.assertGreater(len(w.inputs), walk.MOST)

    def test_presses_read_as_a_script(self):
        w = walker()
        drive(w, 30 * FPS, lambda f, p: ready() if f < 5 * FPS else shown(TITLE))
        from picturedisc import run
        import json
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"options": walk.WALKS["c64"].options, "inputs": w.inputs}, f)
        self.assertEqual(run.read_script(f.name)["inputs"], w.inputs)

    def test_waits_out_a_flat_screen(self):
        w = walker()
        presses = drive(w, 40 * FPS, lambda f, p: ready() if f < 5 * FPS else screen(TITLE))
        self.assertEqual(presses, [])  # a blank screen after the load: more loading
        self.assertTrue(w.stuck)        # and a walk that ends on it never got going
        presses = drive(walker(), 80 * FPS, lambda f, p: ready() if f < 5 * FPS else screen(TITLE))
        self.assertTrue(presses)        # but not for ever

    def test_a_picture_that_never_changes_is_stuck(self):
        w = walker()
        drive(w, 70 * FPS, lambda f, p: ready() if f < 5 * FPS else shown(TITLE))
        self.assertTrue(w.frozen)
        self.assertTrue(w.stuck)

    def test_running_out_of_presses_isnt_stuck(self):
        w = walker()
        drive(w, 600 * FPS, lambda f, p: shown(2 + len(p) % 5))  # every press takes
        self.assertEqual(len(w.log), walk.MOST)
        self.assertFalse(w.frozen)  # still since, but nothing was pressed into it

    def test_not_stuck_on_a_drawn_screen(self):
        w = walker()
        drive(w, 70 * FPS, lambda f, p: ready() if f < 5 * FPS else screen(TITLE, (10, 14), w=f // 50 % 3))
        self.assertFalse(w.stuck)  # it moves

    def test_what_the_screen_asks_comes_first(self):
        said = {"text": "PRESS S TO START"}
        rules = walk.Walk(moves=walk.WALKS["c64"].moves, text=lambda *seen: said["text"])
        w = walk.Walker(rules, FPS, look=lambda: (None,))
        drive(w, 15 * FPS, lambda f, p: shown(TITLE))
        self.assertEqual(w.inputs[0][1], "k:s")
        self.assertEqual(w.log[0]["why"], "prompt")
        self.assertEqual(w.log[0]["text"], "PRESS S TO START")
        self.assertEqual(w.inputs[1][1], "k:space")  # S did nothing: on to the list

    def test_a_typed_answer_is_its_keys_then_return(self):
        rules = walk.Walk(moves=walk.WALKS["c64"].moves, text=lambda *seen: "SKILL LEVEL (1-5)")
        w = walk.Walker(rules, FPS, look=lambda: (None,))
        drive(w, 10 * FPS, lambda f, p: shown(TITLE))
        (f1, k1, h1), (f2, k2, h2) = w.inputs[:2]
        self.assertEqual((k1, k2), ("k:1", "k:return"))
        self.assertEqual(f2, f1 + h1 + walk.GAP)
        self.assertEqual(w.log[0]["buttons"], "k:1,k:return")

    def test_a_reworded_text_screen_took(self):
        texts = iter(["DO YOU WANT HINTS (Y/N)"] + ["THE STREETS OF LONDON\nBY ALLEN WEBB AND GRANT PRIVETT"] * 99)
        rules = walk.Walk(moves=walk.WALKS["c64"].moves, text=lambda *seen: next(texts))
        w = walk.Walker(rules, FPS, look=lambda: (None,))
        drive(w, 12 * FPS, lambda f, p: shown(TITLE))  # the picture hardly changes
        self.assertEqual(w.log[0]["buttons"], "k:n,k:return")
        self.assertTrue(w.log[0]["took"])
        self.assertTrue(w.log[0]["reworded"])

    def test_the_machines_own_text_is_stuck(self):
        rules = walk.Walk(moves=walk.WALKS["c64"].moves, text=lambda *seen: "READY.\nLOAD\n?LOAD  ERROR")
        w = walk.Walker(rules, FPS, look=lambda: (None,))
        drive(w, 10 * FPS, lambda f, p: shown(TITLE))
        self.assertTrue(w.stuck)
        self.assertEqual(w.log[0]["why"], "still")  # no prompt read into BASIC's screen


    def test_a_disk_asked_for_is_swapped_in_then_the_screen_answered(self):
        said = {"text": "PLEASE INSERT SIDE 1"}

        def screen_at(f, presses):
            if any(b == "d:2" for _, b, _ in presses) and any(b == "k:space" for _, b, _ in presses):
                said["text"] = ""
                return shown(GAME)
            return shown(TITLE)
        rules = walk.Walk(moves=walk.WALKS["c64"].moves, text=lambda *seen: said["text"])
        w = walk.Walker(rules, FPS, look=lambda: (None,), disks=("3", "1"))
        drive(w, 20 * FPS, screen_at)
        self.assertEqual([p["buttons"] for p in w.log[:2]], ["d:2", "k:space"])
        self.assertEqual((w.log[0]["why"], w.log[0]["took"]), ("prompt", False))
        self.assertTrue(w.log[1]["took"])
        self.assertEqual(w.inserted, 2)
        self.assertNotIn("d:1", [p["buttons"] for p in w.log])   # side 1 stays in

    def test_one_disk_is_never_swapped(self):
        rules = walk.Walk(moves=walk.WALKS["c64"].moves, text=lambda *seen: "PLEASE INSERT SIDE 1")
        w = walk.Walker(rules, FPS, look=lambda: (None,))
        drive(w, 20 * FPS, lambda f, p: shown(TITLE))
        self.assertFalse(any(b.startswith("d:") for _, b, _ in w.inputs))


class PromptTest(unittest.TestCase):
    def test_keys_named(self):
        self.assertEqual(walk.prompts("PRESS S TO START GAME!")[0], ("k:s", 6))
        self.assertEqual(walk.prompts("PRESS F7 TO START")[0], ("k:f7", 6))
        self.assertEqual(walk.prompts("9:START PLAY\n0:ENGLISH")[0], ("k:9", 6))
        self.assertEqual(walk.prompts("PRESS A KEY"), [])

    def test_a_key_isnt_read_across_lines(self):
        self.assertNotIn(("k:5", 6), walk.prompts("4......SEMI-DECENT TYPE\n5......RATHER HEROIC"))

    def test_options_listed_by_function_key_are_left_alone(self):
        self.assertEqual(walk.prompts("F1 - UNLIMITED LIVES: N\nPRESS SPACE"), [("k:space", 6)])

    def test_yes_or_no(self):
        self.assertEqual(walk.prompts("UNLIMITED LIVES (Y/N)?")[0], ("k:n,k:return", 6))
        self.assertEqual(walk.prompts("LOADING FROM A\nCOMMODORE 1541 DISK DRIVE?\n(PRESS Y OR N)")[0],
                         ("k:y,k:return", 6))

    def test_fire_on_the_port_named(self):
        self.assertEqual(walk.prompts("PRESS FIRE")[:2], [("b", 25), ("2:b", 25)])
        self.assertEqual(walk.prompts("JOYSTICK PORT 1\nPRESS FIRE")[:2], [("2:b", 25), ("b", 25)])

    def test_a_menu_key_in_brackets(self):
        self.assertEqual(walk.prompts("(B)RIEFING,\n(I)NSTRUCTIONS OR\n(G)AME\n(K)EYBOARD OR (J)OYSTICK")[:2],
                         [("k:j", 6), ("k:g", 6)])

    def test_trigger_is_fire(self):
        self.assertEqual(walk.prompts("GPORT 1H\n** PRESS TRIGGER TO BEGIN **")[0], ("2:b", 25))

    def test_a_number(self):
        self.assertIn(("k:1,k:0,k:return", 6), walk.prompts("HOW MANY GLASSES OF LEMONADE DO YOU WISH TO MAKE?"))

    def test_a_name(self):
        self.assertIn(("k:a,k:a,k:a,k:return", 6), walk.prompts("ENTER YOUR NAME :"))

    def test_a_menu_down_to_its_start(self):
        moves = walk.prompts("BAD DUDES\n------\nLIVES : OFF\nTIME : OFF\nSTART GAME\n-----\nUSE CRSR UP/DOWN")
        self.assertEqual(moves, [("k:return", 6), ("k:down,k:return", 6), ("k:down,k:return", 6)])
        self.assertEqual(walk.prompts("TITLE\n\nSTART GAME\nSELECT JOYSTICK"), [("b", 25)])

    def test_a_click(self):
        self.assertNotIn(("m:click", 6), walk.prompts("CLICK TO START"))
        self.assertIn(("m:click", 6), walk.prompts("CLICK TO START", mouse=True))

    def test_another_disk(self):
        two = ("1", "2")
        self.assertEqual(walk.prompts("INSERT SIDE 2 AND PRESS FIRE", disks=two)[:2], [("d:2", 6), ("b", 25)])
        self.assertEqual(walk.disk_asked("PLEASE INSERT\nDISK B", two), 2)
        self.assertEqual(walk.disk_asked("PLEASE TURN THE DISK OVER", two), 2)
        self.assertEqual(walk.disk_asked("FLIP DISK", two, inserted=2), 1)
        street_rod = "[&&&&&&\\\n_ CHANGE DISK SIDE AND %\n_PRESS THE FIRE BUTTON.%\n]++++++^"
        self.assertEqual(walk.prompts(street_rod, disks=two)[:2], [("d:2", 6), ("b", 25)])
        self.assertEqual(walk.disk_asked("USE SIDE TWO", two), 2)
        # California Games' boot side is side 3, and asks for side 1: the image that says it is
        self.assertEqual(walk.disk_asked("PLEASE INSERT SIDE 1", ("3", "1", "2")), 2)
        self.assertEqual(walk.disk_asked("PLEASE INSERT SIDE 2", ("", "")), 2)   # by place, when none says

    def test_no_disk_asked(self):
        self.assertEqual(walk.prompts("INSERT SIDE 2 AND PRESS FIRE")[0], ("b", 25))   # one disk only
        self.assertIsNone(walk.disk_asked("INSERT SIDE 2", ("1", "2"), inserted=2))     # it is in
        self.assertIsNone(walk.disk_asked("INSERT SIDE 3", ("1", "2")))                 # not in the set
        self.assertIsNone(walk.disk_asked("PLEASE INSERT SIDE 1", ("3", "")))           # nor here
        for text in ("F1/NEXT DISK  F7/DISK TURBO ON OFF", "INSERT A DISK AND PRESS RETURN",
                     "THIS GAME NEEDS A DISK DRIVE", "DARKSIDE", "INSERT COIN", "PRESS FIRE TO PLAY"):
            with self.subTest(text):
                self.assertIsNone(walk.disk_asked(text, ("1", "2")))

    def test_reworded(self):
        self.assertFalse(walk.reworded("ENTER YOUR NAME :", "ENTER YOUR NAME :AAA"))
        self.assertTrue(walk.reworded("DO YOU WANT HINTS (Y/N)", "THE STREETS OF LONDON BY ALLEN WEBB"))


class ScreenTextTest(unittest.TestCase):
    """c64_text on a made-up frame: each character a shape of its own, drawn in VICE's
    384x272 picture with the text area at (32, 35)."""

    @staticmethod
    def draw(cells: bytes, right: int = 0, gaps: bool = False) -> list[int]:
        """The picture of these cells, moved `right` pixels; with `gaps`, each letter's first
        and last columns left blank, as the C64's own letters leave them."""
        rgb = [0] * (384 * 272)
        for i, ch in enumerate(cells):
            if (ch & 0x7F) in (32, 96):
                continue
            r, c = divmod(i, 40)
            for y in range(8):
                for x in range(1, 7) if gaps else range(8):
                    if (x * 7 + y * 3 + ch) % 5 < 2:
                        rgb[(35 + r * 8 + y) * 384 + 32 + right + c * 8 + x] = 1
        return rgb

    @staticmethod
    def codes(text: str) -> bytes:
        rows = [line.ljust(40)[:40] for line in text.split("\n")]
        rows += [" " * 40] * (25 - len(rows))
        return bytes(ord(ch) - 64 if "A" <= ch <= "Z" else ord(ch) for ch in "".join(rows))

    def test_reads_the_screen_wherever_it_sits(self):
        screen_ = self.codes("PRESS S TO START GAME\n\nDEFEND YOUR LUNAR MODULE")
        ram = bytearray(65536)
        ram[0x400:0x400 + 1000] = self.codes("READY.\nLOAD")  # a stale BASIC screen
        ram[0x4400:0x4400 + 1000] = screen_
        text = walk.c64_text(bytes(ram), 384, 272, self.draw(screen_))
        self.assertEqual(text.split("\n")[0], "PRESS S TO START GAME")

    def test_a_few_words_moved_right(self):
        # California Games' request for side 1, alone on the screen 7 pixels right of the
        # usual place, repeats its letters in 9 cells
        screen_ = self.codes("\n" * 10 + "          PLEASE INSERT SIDE 1")
        ram = bytearray(65536)
        ram[0x2000:0x2000 + 1000] = screen_
        self.assertEqual(walk.c64_text(bytes(ram), 384, 272, self.draw(screen_, 7, True)).strip(),
                         "PLEASE INSERT SIDE 1")
        self.assertEqual(walk.c64_text(bytes(ram), 384, 272, self.draw(screen_, 0, True)).strip(),
                         "PLEASE INSERT SIDE 1")
        self.assertEqual(walk.scrolled_right(384, self.draw(screen_, 7, True)), 7)
        few = self.codes("\n" * 10 + "          PRESS FIRE NOW")   # 6 repeated cells, drawn alike
        ram[0x2000:0x2000 + 1000] = few
        self.assertIn("PRESS FIRE NOW", walk.c64_text(bytes(ram), 384, 272, self.draw(few, 0, True)))
        fewer = self.codes("\n" * 10 + "          INSERT DISK")       # 4 repeated cells: too few
        ram[0x2000:0x2000 + 1000] = fewer
        self.assertEqual(walk.c64_text(bytes(ram), 384, 272, self.draw(fewer, 0, True)), "")

    def test_a_scroller_is_left_out(self):
        # The scroller's row moved on after the picture was drawn: memory holds it a
        # character further. The rest of a crack intro is read, that row left blank.
        shown = self.codes("THE TESTERS\nPROUDLY PRESENTS\nCRACKED BY NOBODY\nGREETINGS TO ALL TESTERS"
                           + "\n" * 19 + "HELLO TO EVERYONE WHO READS SCROLLERS")
        moved = bytearray(shown)
        moved[920:959] = shown[921:960]
        ram = bytearray(65536)
        ram[0x400:0x400 + 1000] = moved
        text = walk.c64_text(bytes(ram), 384, 272, self.draw(shown))
        self.assertEqual(text.split("\n")[:4], ["THE TESTERS", "PROUDLY PRESENTS", "CRACKED BY NOBODY",
                                                 "GREETINGS TO ALL TESTERS"])
        self.assertEqual(text.split("\n")[23], "")
        # Three rows that don't agree are too many: memory that only lines up, not the screen.
        for row in (1, 2):
            moved[row * 40:row * 40 + 39] = shown[row * 40 + 1:row * 40 + 40]
        ram[0x400:0x400 + 1000] = moved
        self.assertEqual(walk.c64_text(bytes(ram), 384, 272, self.draw(shown)), "")

    def test_memory_that_only_lines_up_is_not_read(self):
        import random
        rnd = random.Random(1)
        screen_ = bytes(rnd.choice(b"ABCDEFGHIJ") for _ in range(1000))
        ram = bytearray(65536)
        ram[0x400:0x400 + 1000] = bytes(rnd.randrange(1, 31) for _ in range(1000))  # no spaces, wrong shapes
        self.assertEqual(walk.c64_text(bytes(ram), 384, 272, self.draw(screen_)), "")


class BootTest(unittest.TestCase):
    """A disk VICE's autostart would start wrong (Walk.boot, walk.c64_boot)."""

    @staticmethod
    def disk(files: list[tuple[str, int, int]]) -> bytes:
        """A 35-track .d64 holding programs (name, load address, bytes loaded), in that
        order in the directory, each on its own run of sectors from track 1."""
        zones = [0] + [21] * 17 + [19] * 7 + [18] * 6 + [17] * 5
        img = bytearray(174848)

        def at(t, s):
            return (sum(zones[1:t]) + s) * 256
        t, s, entries = 1, 0, []
        for name, load, size in files:
            entries.append((name, t, s))
            data = bytes([load & 0xFF, load >> 8]) + bytes(size)
            while data:
                chunk, data = data[:254], data[254:]
                nt, ns = (t, s + 1) if s + 1 < zones[t] else (t + 1, 0)
                img[at(t, s):at(t, s) + 2] = bytes([nt, ns]) if data else bytes([0, len(chunk) + 1])
                img[at(t, s) + 2:at(t, s) + 2 + len(chunk)] = chunk
                t, s = nt, ns
        d = at(18, 1)
        for i, (name, ft, fs) in enumerate(entries):
            e = d + i * 32
            img[e + 2:e + 5] = bytes([0x82, ft, fs])
            img[e + 5:e + 21] = name.encode().ljust(16, b"\xa0")
        return bytes(img)

    def test_programs_in_directory_order(self):
        img = self.disk([("-THE FALL GUY", 0xFFA2, 50274), ("THE FALL GUY", 0x0102, 252)])
        self.assertEqual(walk.d64_programs(img), [("-THE FALL GUY", 0xFFA2, 50274), ("THE FALL GUY", 0x0102, 252)])
        self.assertEqual(walk.d64_programs(b"\0" * 1000), [])

    def test_a_first_program_that_cant_load_is_passed_over(self):
        img = self.disk([("-THE FALL GUY", 0xFFA2, 50274), ("THE FALL GUY", 0x0102, 252)])
        pins, inputs = walk.c64_boot("Fallguy.d64", img)
        self.assertEqual(pins, {"vice_autostart": "disabled"})
        self.assertEqual(inputs[0][:2], [walk.BOOT, "k:l"])
        self.assertEqual(inputs[4:6], [[inputs[4][0], "k:shift", 8], [inputs[4][0] + 1, "k:2", 6]])  # the quote
        keys = "".join(b[2:] if len(b) == 3 else {"k:space": " ", "k:comma": ",", "k:return": "\n"}.get(b, "")
                       for _, b, _ in inputs)
        self.assertEqual(keys, "load2the fall guy2,8,1\n")
        self.assertIs(walk.WALKS["c64"].boot, walk.c64_boot)

    def test_left_alone(self):
        fine = self.disk([("GAME", 0x0801, 30000), ("DATA", 0xC000, 100)])
        self.assertIsNone(walk.c64_boot("game.d64", fine))
        wraps = self.disk([("CODE", 0xFFA2, 5000), ("LOADER", 0x0102, 252)])
        self.assertIsNone(walk.c64_boot("game.g64", wraps))     # not a .d64
        self.assertIsNone(walk.c64_boot("game.d64", self.disk([("CODE", 0xFFA2, 5000), ("BOOT!", 0x0801, 9)])))  # no key for !
        self.assertIsNone(walk.c64_boot("game.d64", self.disk([("CODE", 0xFFA2, 5000)])))
        # Mfla's first file runs past the top too, but from $02BF it takes over on the way
        self.assertIsNone(walk.c64_boot("game.d64", self.disk([("M. FORMULA", 0x02BF, 68950), ("X", 0x0801, 9)])))

    def test_no_press_into_what_started_the_dump(self):
        first = walk.typed(walk.BOOT, 'LOAD"X",8,1\n')
        w = walk.Walker(walk.WALKS["c64"], FPS, first=first)
        end = max(f + hold for f, _, hold in first)
        presses = drive(w, 12 * FPS, lambda f, p: shown(TITLE))   # not the machine's own screen
        self.assertGreater(presses[0][0], end)
        self.assertEqual(w.inputs[:len(first)], first)


    def test_disk_sides(self):
        from picturedisc.library import Dump

        def d64(name: str, disk: bytes, ident: bytes) -> Dump:
            img = bytearray(walk.D64_SIZES[0])
            at = 357 * 256
            img[at + 0x90:at + 0xA0] = disk.ljust(16, b"\xa0")
            img[at + 0xA2:at + 0xA4] = ident
            return Dump(name, bytes(img), "", None)
        disks = [d64("California Games, Blankscores.d64", b"C.GAMES SIDE 3", b"S3"),
                 d64("Cal. Games.d64", b"CAL. GAMES", b"S1"), d64("Cal. Games 2.d64", b"CAL. GAMES", b"XY"),
                 d64("Street Rod (Side 2).d64", b"GAME DISK 2", b"SR"), d64("Other.d64", b"OTHER", b"AB")]
        self.assertEqual(walk.disk_sides(disks), ("3", "1", "2", "2", ""))
        self.assertEqual((walk.d64_name(disks[0].data), walk.d64_id(disks[0].data)), ("C.GAMES SIDE 3", "S3"))


class TapeBootTest(unittest.TestCase):
    """A tape image whose first program isn't the game (walk.t64_boot)."""

    @staticmethod
    def tape(files: list[tuple[str, int, int]]) -> bytes:
        """A .t64 holding programs (name, load address, bytes loaded), in that order in
        its directory, with a free slot after them."""
        slots = len(files) + 1
        head = b"C64S tape image file".ljust(32, b"\0") + bytes([0, 1, slots, 0, len(files), 0, 0, 0])
        head = head.ljust(64, b"\0")
        entries, body, off = b"", b"", 64 + 32 * slots
        for name, at, size in files:
            entries += (bytes([1, 0x82]) + at.to_bytes(2, "little") + (at + size).to_bytes(2, "little")
                        + b"\0\0" + (off + len(body)).to_bytes(4, "little") + b"\0" * 4
                        + name.encode().ljust(16, b" "))
            body += bytes(size)
        return head + entries + b"\0" * 32 + body

    def keys(self, inputs: list[list]) -> str:
        return "".join(b[2:] if len(b) == 3 else {"k:space": " ", "k:return": "\n", "k:escape": "^"}.get(b, "")
                       for _, b, _ in inputs)

    def test_programs_in_directory_order(self):
        img = self.tape([("OFF ROAD P./3532", 0x0801, 6073), ("S. OFF ROAD/3532", 0x0801, 36958)])
        self.assertEqual(walk.t64_programs(img), [("OFF ROAD P./3532", 0x0801, 6073), ("S. OFF ROAD/3532", 0x0801, 36958)])
        self.assertEqual(walk.t64_programs(b"\0" * 1000), [])

    def test_a_picture_before_the_game_is_stopped(self):
        img = self.tape([("OFF ROAD P./3532", 0x0801, 6073), ("S. OFF ROAD/3532", 0x0801, 36958)])
        pins, inputs = walk.c64_boot("Super Off Road Racer.t64", img)
        self.assertEqual(pins, {})  # autostart stays on: VICE presses play for it only
        self.assertEqual(inputs[0], [walk.STOPPED[0], "k:escape", walk.STOPPED[1] - walk.STOPPED[0]])
        self.assertGreater(inputs[1][0], walk.STOPPED[1])
        self.assertEqual(self.keys(inputs), "^load\n run\n")  # the next program on the tape
        self.assertEqual([f for f, _, _ in inputs], sorted(f for f, _, _ in inputs))

    def test_a_game_further_on_is_loaded_by_name(self):
        img = self.tape([("PHANTIS PIC.", 0x0801, 10917), ("NOTE", 0x0801, 900),
                         ("PHANTIS 1", 0x0801, 37999), ("PHANTIS 2", 0x0801, 40061)])
        self.assertEqual(self.keys(walk.c64_boot("Phantis 1.t64", img)[1]), "^load2phantis 12\n run\n")
        # the first big one, not the biggest: part 1 of two
        clash = self.tape([("INTRO", 0x0801, 5000), ("GAME DOCS", 0x0801, 900), ("GAME", 0x0801, 40000)])
        self.assertIsNone(walk.c64_boot("game.t64", clash))  # LOAD"GAME" would load the docs
        odd = self.tape([("INTRO", 0x0801, 5000), ("NOTE", 0x0801, 900), ("!GAME", 0x0801, 40000)])
        self.assertIsNone(walk.c64_boot("game.t64", odd))  # no key for !

    def test_left_alone(self):
        self.assertIsNone(walk.c64_boot("game.t64", self.tape([("GAME", 0x0801, 30000)])))
        # the game first, then its intro or notes; two parts of one game
        self.assertIsNone(walk.c64_boot("game.t64", self.tape([("GAME", 0x0801, 30000), ("INTRO", 0x0801, 9000)])))
        self.assertIsNone(walk.c64_boot("game.t64", self.tape([("BATMAN P.1", 0x0801, 41388), ("BATMAN P.2", 0x0801, 45338)])))
        # a game and its high scores, which load elsewhere
        self.assertIsNone(walk.c64_boot("game.t64", self.tape([("BATTY", 0x0801, 37061), ("SCORES", 0xBF82, 160)])))
        pic = self.tape([("PIC", 0x0801, 6000), ("GAME", 0x0801, 36000)])
        self.assertIsNone(walk.c64_boot("game.tap", pic))  # a tape of pulses: no directory to read


class ControlTest(unittest.TestCase):
    def test_names(self):
        from picturedisc.core import DEVICE_JOYPAD, DEVICE_KEYBOARD, control
        self.assertEqual(control("b"), (0, DEVICE_JOYPAD, 0))
        self.assertEqual(control("2:b"), (1, DEVICE_JOYPAD, 0))
        self.assertEqual(control("k:s"), (0, DEVICE_KEYBOARD, ord("s")))
        self.assertEqual(control("k:return"), (0, DEVICE_KEYBOARD, 13))
        self.assertEqual(control("k:f7"), (0, DEVICE_KEYBOARD, 288))
        with self.assertRaises(KeyError):
            control("k:nope")

    def test_the_mouse(self):
        from picturedisc.core import DEVICE_MOUSE, MOUSE_X, MOUSE_Y, control, move
        self.assertEqual(control("m:click"), (0, DEVICE_MOUSE, 2))
        self.assertEqual(control("m:rclick"), (0, DEVICE_MOUSE, 3))
        self.assertEqual((control("m:x12"), move("m:x12")), ((0, DEVICE_MOUSE, MOUSE_X), (12, 0)))
        self.assertEqual((control("m:y-8"), move("m:y-8")), ((0, DEVICE_MOUSE, MOUSE_Y), (0, -8)))
        for bad in ("m:x", "m:x0", "m:z3", "m:x1.5", "m:x99999", "k:x3"):
            with self.subTest(bad), self.assertRaises(KeyError):
                move(bad)
        with self.assertRaises(KeyError):
            control("m:wheel")

    def test_a_disk_swap(self):
        from picturedisc import run
        from picturedisc.core import DEVICE_DISK, control
        self.assertEqual(control("d:2"), (0, DEVICE_DISK, 2))
        for bad in ("d:0", "d:x", "d:100", "d:"):
            with self.subTest(bad), self.assertRaises(KeyError):
                control(bad)
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"inputs": [[5000, "d:2", 25], [6000, "k:space", 6]]}, f)
        self.assertEqual(run.read_script(f.name)["inputs"][0], [5000, "d:2", 25])

    def test_a_swap_holds_the_disk_out_then_puts_it_in(self):
        import ctypes
        from picturedisc import core as c
        drive = {"out": False, "index": 0, "calls": []}

        def eject(out):
            drive["out"] = out
            drive["calls"].append("out" if out else "in")
            return True

        def pick(i):
            drive["index"] = i
            drive["calls"].append(f"pick {i}")
            return True

        def label(i, buf, size):
            ctypes.memmove(buf, f"/tmp/side{i + 1}.d64".encode() + b"\0", 15)
            return True
        fns = (c.SetEjectFn(eject), c.GetEjectFn(lambda: drive["out"]), c.GetIndexFn(lambda: drive["index"]),
               c.SetIndexFn(pick), c.CountFn(lambda: 2), c.ReplaceFn(lambda i, info: False),
               c.AddFn(lambda: False), c.InitialFn(lambda i, path: True), c.NameFn(label), c.NameFn())
        table = c.DiskControlExt(*fns)
        core = c.Core.__new__(c.Core)
        self.assertTrue(core._answer(c.ENV_SET_DISK_CONTROL_EXT_INTERFACE, ctypes.addressof(table)))
        version = ctypes.c_uint(0)
        self.assertTrue(core._answer(c.ENV_GET_DISK_CONTROL_INTERFACE_VERSION, ctypes.addressof(version)))
        self.assertEqual((version.value, core.disks.count(), core.disks.label(1)), (1, 2, "side2.d64"))
        core.lib = type("Lib", (), {"retro_run": staticmethod(lambda: None)})()
        core.wiring, core.pads, core._second, core.reload, core._keyboard = {}, (0,), False, False, None
        core.moved, core.clock = (0, 0), None
        core.run(3, {"d:2"})
        self.assertEqual((drive["out"], drive["index"], core.pressed), (True, 1, set()))
        core.run(1, {"d:2"})   # still held: nothing more
        core.run(1)
        self.assertEqual(drive["calls"], ["out", "pick 1", "in"])
        core.run(1, {"d:3"})   # no third image: the disk stays in
        self.assertEqual(drive["calls"][-1], "in")
        self.assertFalse(drive["out"])

    def test_the_mouse_moves_only_while_held(self):
        from picturedisc.core import DEVICE_MOUSE, Core, MOUSE_X, MOUSE_Y
        core = Core.__new__(Core)
        core.pressed, core.moved, core.devices = {(0, DEVICE_MOUSE, 2)}, (5, -3), {}
        self.assertEqual((core._input(0, DEVICE_MOUSE, 0, MOUSE_X), core._input(0, DEVICE_MOUSE, 0, MOUSE_Y)), (5, -3))
        self.assertEqual(core._input(1, DEVICE_MOUSE, 0, MOUSE_X), 0)
        self.assertEqual(core._input(0, DEVICE_MOUSE, 0, 2), 1)

    def test_a_script_plugs_in_a_joystick(self):
        from picturedisc import run
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"joystick": True, "inputs": [[10, "m:x4+m:click", 6]]}, f)
        self.assertTrue(run.read_script(f.name)["joystick"])
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"joystick": "yes"}, f)
        with self.assertRaises(ValueError):
            run.read_script(f.name)

    def test_a_script_takes_keys_and_pad_2(self):
        import json
        from picturedisc import run
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"inputs": [[10, "k:s", 6], [20, "2:b+k:return", 6]]}, f)
        self.assertEqual(len(run.read_script(f.name)["inputs"]), 2)
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"inputs": [[10, "k:nope", 6]]}, f)
        with self.assertRaises(ValueError):
            run.read_script(f.name)


class WalkAgainTest(unittest.TestCase):
    def report(self, stuck: bool, took: int) -> dict:
        return {"ok": True, "system": "c64", "sha1": "0" * 40, "recipe": {"options": {}},
                "walk": {"ran": True, "stuck": stuck, "presses": [{"took": True}] * took}}

    def again(self, work: Path, first: dict, name: str, second: dict) -> tuple[dict, list]:
        from picturedisc import batch
        out, calls = work / "frames", []

        def capture(where, seconds, pin):
            calls.append((where, seconds, json.loads(Path(pin).read_text())["options"]))
            where.mkdir(parents=True)
            (where / "again.png").write_bytes(b"")
            return second
        out.mkdir()
        (out / "first.png").write_bytes(b"")
        return batch.walk_again(work, first, Path(name), out, 60, capture), calls

    def test_a_stuck_disk_is_walked_again_on_a_true_drive(self):
        with tempfile.TemporaryDirectory() as work:
            kept, calls = self.again(Path(work), self.report(True, 2), "game.d64", self.report(False, 5))
            self.assertEqual(calls[0][2], walk.WALKS["c64"].retry)
            self.assertFalse(kept["walk"]["stuck"])          # the second got further
            self.assertEqual(kept["walk"]["other"]["took"], 2)
            self.assertEqual(kept["walk"]["other"]["options"], {"vice_drive_true_emulation": None})
            self.assertEqual([p.name for p in (Path(work) / "frames").iterdir()], ["again.png"])
            self.assertFalse((Path(work) / "frames.again").exists())

    def test_a_tie_keeps_the_first_and_its_frames(self):
        with tempfile.TemporaryDirectory() as work:
            kept, calls = self.again(Path(work), self.report(True, 2), "game.d64", self.report(True, 2))
            self.assertEqual(len(calls), 1)
            self.assertEqual([p.name for p in (Path(work) / "frames").iterdir()], ["first.png"])
            self.assertFalse((Path(work) / "frames.again").exists())

    def test_not_for_a_cartridge_or_a_walk_that_got_going(self):
        with tempfile.TemporaryDirectory() as work:
            _, calls = self.again(Path(work), self.report(True, 2), "game.crt", self.report(False, 5))
            self.assertEqual(calls, [])
        with tempfile.TemporaryDirectory() as work:
            _, calls = self.again(Path(work), self.report(False, 2), "game.d64", self.report(False, 5))
            self.assertEqual(calls, [])


class JoystickTest(unittest.TestCase):
    """A DOS game that asks for a joystick is walked again with one (batch.joystick_again)."""

    SAID = "A joystick is required to play DOS Defender!"

    def test_the_words(self):
        for said in (self.SAID, "No joystick detected.", "This game requires a joystick", "Joystick not found"):
            self.assertTrue(walk.joystick_said(said), said)
        for said in ("(K)eyboard or (J)oystick?", "Calibrate joystick: move it to the top left", "JOYSTICK PORT 1"):
            self.assertFalse(walk.joystick_said(said), said)

    def test_a_game_that_never_ran_is_walked_again(self):
        from picturedisc import batch
        first = {"ok": False, "error": "never ran", "system": "dos", "text": self.SAID}
        second = {"ok": True, "system": "dos", "recipe": {"joystick": True}, "walk": {"stuck": False, "presses": []}}
        with tempfile.TemporaryDirectory() as work:
            out, calls = Path(work) / "frames", []

            def capture(where, seconds, pin):
                calls.append(json.loads(Path(pin).read_text()))
                where.mkdir(parents=True)
                return second
            kept = batch.joystick_again(Path(work), first, out, 60, capture)
            self.assertTrue(calls[0]["joystick"])
            self.assertIs(kept, second)
            self.assertEqual(kept["walk"]["other"], {"ok": False, "joystick": False, "error": "never ran"})
            self.assertTrue(out.is_dir())
            self.assertFalse(batch.wants_joystick(kept))   # asked once only

    def test_not_for_another_system_or_another_stop(self):
        from picturedisc import batch
        self.assertFalse(batch.wants_joystick({"ok": False, "error": "never ran", "system": "c64", "text": self.SAID}))
        self.assertFalse(batch.wants_joystick({"ok": False, "error": "never ran", "system": "dos", "text": "Out of memory"}))
        stuck = {"ok": True, "system": "dos", "walk": {"stuck": True, "presses": [{"text": self.SAID}]}}
        self.assertTrue(batch.wants_joystick(stuck))
        self.assertFalse(batch.wants_joystick(dict(stuck, walk={"stuck": False, "presses": [{"text": self.SAID}]})))

    def test_the_walk_tries_the_stick_first(self):
        dos = walk.WALKS["dos"]
        self.assertEqual(dos.plugged().moves[:len(dos.joystick)], dos.joystick)
        self.assertEqual(dos.plugged().moves[len(dos.joystick):], dos.moves)


class WalkCommandTest(unittest.TestCase):
    def test_no_walk_for_a_system_without_moves(self):
        rom = next(Path(__file__).parent.joinpath("roms").rglob("*.gb"))
        with tempfile.TemporaryDirectory() as work:
            r = cli.capture_one(rom, Path(work), Path(work), None, 1, [], None, walk=True)
        self.assertFalse(r["ok"])
        self.assertEqual(r["error"], "walk")

    def test_a_walks_script_only_pins_options(self):
        import json
        rom = next(Path(__file__).parent.joinpath("roms").rglob("*.gb"))
        with tempfile.TemporaryDirectory() as work:
            script = Path(work) / "s.json"
            script.write_text(json.dumps({"inputs": [[10, "k:s", 6]]}))
            r = cli.capture_one(rom, Path(work), Path(work), "c64", 1, [], str(script), walk=True)
        self.assertEqual(r["error"], "walk")
        self.assertIn("only pins options", r["detail"])


if __name__ == "__main__":
    unittest.main()
