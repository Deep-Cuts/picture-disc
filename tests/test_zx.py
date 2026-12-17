"""The Spectrum: tapes and loading screens, the ROM font check, the keyboard, the walker's
keys and its wait for a tape. No core is loaded; tapes and screens are made up here."""

import dataclasses
import json
import tempfile
from array import array
import unittest
import zipfile
from pathlib import Path
from unittest import mock

from picturedisc import core, frames, library, run, systems, takes, walk, zx

ZX = systems.SYSTEMS["zx"]


def screen_bytes(ink: int = 7, paper: int = 0, pattern: int = 0xAA, rows: range = range(192)) -> bytes:
    """A 6912-byte screen: `pattern` on the rows named, ink on paper everywhere."""
    bitmap = bytearray(6144)
    for y in rows:
        for x in range(32):
            bitmap[((y & 0xC0) << 5) | ((y & 7) << 8) | ((y & 0x38) << 2) | x] = pattern
    return bytes(bitmap) + bytes([ink | paper << 3]) * 768


def tap_block(flag: int, data: bytes) -> bytes:
    body = bytes([flag]) + data
    check = 0
    for b in body:
        check ^= b
    body += bytes([check])
    return len(body).to_bytes(2, "little") + body


def tape(*blocks: bytes) -> bytes:
    return b"".join(tap_block(0xFF, b) for b in blocks)


def tzx(*blocks: bytes) -> bytes:
    """A TZX with a text block, then each block as a standard speed block, then a pause."""
    out = bytearray(zx.TZX_MAGIC + b"\x01\x14")
    out += b"\x30\x05hello"
    for b in blocks:
        body = tap_block(0xFF, b)[2:]
        out += b"\x10" + (1000).to_bytes(2, "little") + len(body).to_bytes(2, "little") + body
    out += b"\x20\x00\x00"
    return bytes(out)


class Frame:
    """core.Frame for the watch: RGB565 words, with a border of `border` pixels around 256x192."""

    def __init__(self, scr: bytes | None, flashed: bool = False, border: tuple[int, int] = (32, 24)):
        bx, by = border
        self.width, self.height = 256 + 2 * bx, 192 + 2 * by
        self.pitch, self.format = self.width * 2, core.PIXEL_RGB565
        words = [0x0010] * (self.width * self.height)   # a dark blue border
        if scr is not None:
            for y in range(192):
                for x in range(256):
                    words[(by + y) * self.width + bx + x] = 0x1000 + zx.colour(scr, x, y, flashed)
        self.data = b"".join(w.to_bytes(2, "little") for w in words)


class TapeTest(unittest.TestCase):
    def test_tap_blocks(self):
        data = tape(b"abc", b"de")
        self.assertEqual(zx.tap_blocks(data), [b"\xffabc" + bytes([0xFF ^ 97 ^ 98 ^ 99]), b"\xffde" + bytes([0xFF ^ 100 ^ 101])])
        with self.assertRaises(zx.TapeError):
            zx.tap_blocks(data[:-1])

    def test_tzx_steps_over_other_blocks(self):
        scr = screen_bytes()
        found = zx.tzx_blocks(tzx(b"loader", scr))
        self.assertEqual([len(b) for b in found], [8, 6914])
        with self.assertRaises(zx.TapeError):
            zx.tzx_blocks(b"not a tape")
        with self.assertRaises(zx.TapeError):
            zx.tzx_blocks(zx.TZX_MAGIC + b"\x01\x14\x99")   # a block id it doesn't know

    def test_loading_screens(self):
        scr = screen_bytes()
        self.assertEqual(zx.loading_screens("game.tap", tape(b"basic", scr, b"code" * 100)), [scr])
        self.assertEqual(zx.loading_screens("GAME.TZX", tzx(b"basic", scr)), [scr])
        # Blank screens, other lengths, snapshots and tapes this can't read have none.
        self.assertEqual(zx.loading_screens("game.tap", tape(bytes(6912), b"x" * 6911)), [])
        self.assertEqual(zx.loading_screens("game.z80", tape(scr)), [])
        self.assertEqual(zx.loading_screens("game.tap", b"\xff\xff\x00"), [])
        self.assertEqual(zx.loading_screens("game.tzx", tzx(b"basic", scr) + b"\x30"), [])   # cut off at a text block

    def test_a_screen_in_colour_with_nothing_drawn_is_a_picture(self):
        scr = bytearray(screen_bytes(pattern=0))
        scr[6144:6144 + 100] = bytes([2 << 3]) * 100   # red paper on part of it
        self.assertTrue(zx.picture(bytes(scr)))
        self.assertFalse(zx.picture(screen_bytes(pattern=0)))

    def test_colour(self):
        scr = bytearray(screen_bytes(ink=2, paper=5, pattern=0x80))
        self.assertEqual(zx.colour(scr, 0, 0), 2)     # the set bit: ink
        self.assertEqual(zx.colour(scr, 1, 0), 5)     # the rest: paper
        scr[6144] = 0x40 | 0x80 | 2 | 5 << 3          # bright and flashing
        self.assertEqual(zx.colour(scr, 0, 0), 10)
        self.assertEqual(zx.colour(scr, 0, 0, flashed=True), 13)
        scr[6144] = 0x40                              # bright black is black
        self.assertEqual(zx.colour(scr, 1, 0), 0)


class WatchTest(unittest.TestCase):
    def setUp(self):
        self.scr = screen_bytes(ink=6, paper=1, pattern=0x3C, rows=range(40, 150))

    def watch(self, shows, until=100):
        """Feed frames 1..until: `shows(f)` says which screen frame f shows (None: the border alone)."""
        w = zx.Watch([self.scr], until)
        saves = []
        for f in range(1, until + 1):
            w.seen(f, Frame(shows(f)), lambda f=f: saves.append(f) or f"state {f}".encode())
        return w, saves

    def test_two_frames_running_and_the_state_before(self):
        w, saves = self.watch(lambda f: self.scr if 10 <= f <= 15 else None)
        self.assertEqual((w.found, w.screen, w.state), (11, 0, b"state 10"))
        self.assertEqual(saves, list(range(1, 12)))   # a state every frame until it is found

    def test_one_frame_with_the_state_before_it(self):
        # 666's loader shows its screen for one frame: the game's code clears it the next.
        w, _ = self.watch(lambda f: self.scr if f in (10, 12) else None)
        self.assertEqual((w.found, w.screen, w.state), (10, 0, b"state 9"))
        w = zx.Watch([self.scr], 100)   # no state from the frame before: not kept
        w.seen(1, Frame(self.scr), lambda: b"s")
        w.seen(2, Frame(None), lambda: b"s")
        self.assertIsNone(w.found)

    def test_another_screen_or_a_late_one_is_not_it(self):
        other = screen_bytes(ink=2, paper=0, pattern=0x0F)
        w, _ = self.watch(lambda f: other)
        self.assertIsNone(w.found)
        w, _ = self.watch(lambda f: self.scr if f > 80 else None, until=50)
        self.assertIsNone(w.found)

    def test_flashing_cells_are_left_out(self):
        scr = bytearray(self.scr)
        scr[6144:6144 + 64] = bytes([0x80 | 6 | 1 << 3]) * 64
        self.scr = bytes(scr)
        w, _ = self.watch(lambda f: self.scr if f >= 5 else None)
        self.assertEqual(w.found, 6)
        w = zx.Watch([self.scr], 10)
        for f in (1, 2):
            w.seen(f, Frame(self.scr, flashed=True), lambda: b"s")
        self.assertEqual(w.found, 2)

    def test_any_border(self):
        w = zx.Watch([self.scr], 10)
        for f in (1, 2):
            w.seen(f, Frame(self.scr, border=(48, 48)), lambda: b"s")
        self.assertEqual(w.found, 2)

    def test_colours_must_map_one_to_one(self):
        pts = [(0, 0, 1), (1, 0, 2), (2, 0, 1), (3, 0, 2)]
        self.assertTrue(zx.match(pts, lambda x, y: 10 + x % 2))
        self.assertFalse(zx.match(pts, lambda x, y: 10))        # two colours shown as one
        self.assertFalse(zx.match([(0, 0, 1)], lambda x, y: 10))  # one colour proves nothing


class RomTextTest(unittest.TestCase):
    """The ROM font itself isn't here, so a made-up character stands in for it."""

    GLYPH = bytes([0x00, 0x1E, 0x21, 0x21, 0x3F, 0x21, 0x21, 0x00])

    def page(self, cells: int, other: int = 0, border: int = 0x0000C0):
        w, h = 320, 240
        px = [border] * (w * h)
        n = 0
        for cy in range(24):
            for cx in range(32):
                for y in range(8):
                    for x in range(8):
                        on = n < cells and self.GLYPH[y] & (128 >> x)
                        blob = cells <= n < cells + other and x < 4
                        px[(24 + cy * 8 + y) * w + 32 + cx * 8 + x] = 0xFFFFFF if on or blob else 0x000000
                n += 1
        return px, w, h

    def test_cells_in_the_font(self):
        with mock.patch.object(zx, "ROM_FONT", frozenset({zx.glyph(self.GLYPH)})):
            self.assertEqual(zx.rom_text(*self.page(30)), (30, 30))
            self.assertEqual(zx.rom_text(*self.page(30, other=40)), (30, 70))
            px, w, h = self.page(5)
            inverse = [0xFFFFFF if p == 0 else 0 if p == 0xFFFFFF else p for p in px]
            self.assertEqual(zx.rom_text(inverse, w, h)[0], 5)   # INVERSE or a flash: either colour is ink
        self.assertEqual(zx.rom_text(*self.page(30)), (0, 30))     # not the ROM's font

    def test_basics_own_screen(self):
        # A listing: the ROM's font, black on BASIC's white, border and all. A game's page in
        # the ROM's font but its own colours, or in its own font, isn't the machine's.
        white = 0xC6C3C6   # Fuse Standard's white in the core's 16-bit pixels
        listing = [white] * 100 + [0] * 20
        self.assertTrue(zx.basic_screen(listing, 87, 87))
        self.assertTrue(zx.basic_screen([0xC6C6C6] * 100 + [0] * 20, 87, 87))
        self.assertFalse(zx.basic_screen([0xFFFFFF] * 100 + [0] * 20, 87, 87))   # bright white
        self.assertFalse(zx.basic_screen(listing, 80, 87))
        self.assertFalse(zx.basic_screen(listing, 0, 0))
        self.assertFalse(zx.basic_screen([0x0000C6] * 100 + [0] * 20, 87, 87))

    def test_the_fingerprints(self):
        self.assertEqual(len(zx.ROM_FONT), 95)
        self.assertTrue(all(len(f) == 10 for f in zx.ROM_FONT))
        self.assertNotIn(zx.glyph(bytes(8)), zx.ROM_FONT)   # space is no character
        self.assertEqual(zx.rom_text([0] * 100, 10, 10), (0, 0))


class FontTextTest(unittest.TestCase):
    """A page of words in a game's own font, which isn't the ROM's, still reads as text."""

    @staticmethod
    def letter(k: int) -> bytes:
        # A made-up font: each letter's own two bars, in columns 1 to 6, rows 1 to 6.
        rows = [0] * 8
        for y in range(1, 7):
            rows[y] = 0x40 >> (k % 6) | 0x02 << (k // 6 % 5)
        rows[1 + k % 5] |= 0x3E
        return bytes(rows)

    def screen(self, cells: dict):
        w, h = 320, 240
        px = [0x0000C0] * (w * h)
        for cy in range(24):
            for cx in range(32):
                rows = cells.get((cx, cy))
                for y in range(8):
                    for x in range(8):
                        on = rows is not None and rows[y] & (128 >> x)
                        px[(24 + cy * 8 + y) * w + 32 + cx * 8 + x] = 0xC0C000 if on else 0
        return px, w, h

    def test_a_page_of_words_in_its_own_font(self):
        words = "the quick brown fox jumps over the lazy dog and runs away from the hen"
        cells = {}
        for line in range(4):
            for i, ch in enumerate(words):
                if ch != " ":
                    cells[(1 + i % 30, 2 + 2 * line + i // 30 * 8)] = self.letter(ord(ch) - 97)
        glyphs, filled = zx.font_text(*self.screen(cells))
        self.assertEqual(zx.rom_text(*self.screen(cells)), (0, filled))
        self.assertGreaterEqual(glyphs, 0.9 * filled)
        self.assertTrue(takes.is_text({"glyphs": glyphs, "filled": filled}))

    def test_tiles_and_pills_arent(self):
        # A maze: walls that run on into the cells beside them, and the same pill over and over.
        wall = bytes([0xFF, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0xFF])
        pill = bytes([0, 0, 0, 0x18, 0x18, 0, 0, 0])
        cells = {(x, y): wall for x in range(32) for y in (0, 23)}
        cells.update({(x, y): pill for x in range(1, 31) for y in range(2, 22, 2)})
        glyphs, filled = zx.font_text(*self.screen(cells))
        self.assertEqual(glyphs, 0)
        self.assertFalse(takes.is_text({"glyphs": glyphs, "filled": filled}))
        self.assertFalse(zx.letter(wall, 28))
        self.assertTrue(zx.letter(self.letter(3), 12))


class SnapshotTest(unittest.TestCase):
    """Snake's test snapshot is an SZX as Fuse saves it, rewritten as a .z80 (tests/zxsnap.py)."""

    def test_szx_to_z80(self):
        import struct
        import zlib
        import zxsnap
        regs = struct.pack("<12H", 0x1234, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0xFF00, 0x8000) + bytes([0x3F, 0x85, 1, 1, 1])
        block = lambda cid, body: cid + struct.pack("<I", len(body)) + body
        ram = {n: bytes([n]) * 16384 for n in (0, 2, 5)}
        szx = b"ZXST\x01\x05\x01\x00" + block(b"Z80R", regs + bytes(8)) + block(b"SPCR", bytes([2, 0, 0, 0]))
        szx += block(b"RAMP", struct.pack("<HB", 1, 5) + zlib.compress(ram[5]))
        szx += b"".join(block(b"RAMP", struct.pack("<HB", 0, n) + ram[n]) for n in (2, 0)) + bytes(16)
        z80 = zxsnap.szx_to_z80(szx)
        self.assertEqual(z80[:2], b"\x12\x34")                       # A, F
        self.assertEqual(struct.unpack_from("<H", z80, 6)[0], 0)     # PC 0: version 2 or later
        self.assertEqual(struct.unpack_from("<H", z80, 8)[0], 0xFF00)  # SP
        self.assertEqual((z80[11], z80[12]), (0x05, 1 | 2 << 1))     # R's low bits; R's bit 7, border 2
        self.assertEqual(struct.unpack_from("<HH", z80, 30), (54, 0x8000))   # version 3, PC
        self.assertEqual(len(z80), 32 + 54 + 3 * (3 + 16384))
        at = 32 + 54
        self.assertEqual([z80[at + k * 16387 + 2] for k in range(3)], [8, 4, 5])   # 0x4000, 0x8000, 0xC000
        self.assertEqual(z80[at + 3:at + 6], bytes([5]) * 3)   # page 5 (the screen) at 0x4000
        with self.assertRaises(ValueError):
            zxsnap.szx_to_z80(b"ZXST\x01\x05\x01\x00" + block(b"Z80R", regs))


class KeyboardTest(unittest.TestCase):
    """The frontend's answers to a Spectrum core's keyboard and joysticks, on a Core made without a core."""

    def core(self, pads=(1,), wiring=None):
        c = core.Core.__new__(core.Core)
        c.pads, c.wiring = pads, wiring or {}
        c.pressed, c.held, c._second, c._keyboard, c._down = set(), False, False, None, set()
        c.lib = mock.Mock()
        return c

    def test_keys_and_ports(self):
        c = self.core(wiring=ZX.wiring)
        seen = []
        c.lib.retro_run.side_effect = lambda: seen.append((
            c._input(1, core.DEVICE_JOYPAD, 0, core.BUTTONS["right"]),
            c._input(0, core.DEVICE_JOYPAD, 0, core.BUTTONS["right"]),
            c._input(2, core.DEVICE_KEYBOARD, 0, ord("p")),
            c._input(2, core.DEVICE_KEYBOARD, 0, ord("d")),
            c._input(2, core.DEVICE_KEYBOARD, 0, 13)))
        c.run(1, frozenset({"right"}))
        c.run(1, frozenset({"k:return"}))
        c.run(1)
        self.assertEqual(seen, [(1, 0, 1, 1, 0), (0, 0, 0, 0, 1), (0, 0, 0, 0, 0)])
        c.lib.retro_set_controller_port_device.assert_not_called()   # Fuse's port 1 stays a Kempston

    def test_a_restore_lets_go_first(self):
        c = self.core()
        c.held = False
        held = []
        c.lib.retro_run.side_effect = lambda: held.append(sorted(i for _, _, i in c.pressed))
        c.lib.retro_unserialize.return_value = True
        c.run(2, frozenset({"k:d"}))
        c.restore(b"state")
        c.restore(b"state")
        self.assertEqual(held, [[ord("d")], [ord("d")], []])   # one idle frame, before the first restore only
        c.run(1)
        c.restore(b"state")
        self.assertEqual(len(held), 4)

    def test_the_spectrum_shifts(self):
        self.assertEqual(core.control("k:shift"), (0, core.DEVICE_KEYBOARD, 304))   # Caps Shift
        self.assertEqual(core.control("k:ctrl"), (0, core.DEVICE_KEYBOARD, 306))    # Symbol Shift


class ChangedWordsTest(unittest.TestCase):
    """What a poke changed, by cell: letters (a menu's choice toggled, ParaZXland's) or the rest."""

    page = FontTextTest.screen
    letter = staticmethod(FontTextTest.letter)
    WORDS = "the quick brown fox jumps over the lazy dog and runs away from the hen"

    def font_page(self, extra: dict):
        cells = {(1 + i % 30, 2 + i // 30): self.letter(ord(ch) - 97) for i, ch in enumerate(self.WORDS) if ch != " "}
        cells.update(extra)
        return self.page(cells)

    def test_a_choice_toggled_in_the_games_own_font(self):
        (a, w, h), (b, _, _) = self.font_page({(5, 20): self.letter(3)}), self.font_page({(5, 20): self.letter(4)})
        self.assertEqual(zx.changed_words(a, b, w, h), (1, 0))

    def test_a_sprite_moving_on_a_screen_without_words(self):
        man = bytes([0x18, 0x18, 0x7E, 0x18, 0x18, 0x24, 0x42, 0])
        (a, w, h), (b, _, _) = self.page({(5, 20): man}), self.page({(6, 20): man})
        words, other = zx.changed_words(a, b, w, h)
        self.assertEqual((words, other), (0, 2))

    def test_a_character_of_the_roms_font(self):
        with mock.patch.object(zx, "ROM_FONT", frozenset({zx.glyph(RomTextTest.GLYPH)})):
            (a, w, h), (b, _, _) = RomTextTest().page(3), RomTextTest().page(4)
            self.assertEqual(zx.changed_words(a, b, w, h), (1, 0))
        self.assertEqual(zx.changed_words(a, a, w, h), (0, 0))


class ZXSystemTest(unittest.TestCase):
    def test_files(self):
        for name in ("game.tzx", "game.z80", "game.sna", "game.szx"):
            self.assertEqual(systems.by_extension(name).id, "zx", name)
        self.assertEqual(ZX.core, "fuse")
        self.assertEqual(ZX.lists, ("Sinclair - ZX Spectrum",))

    def test_a_scan_keeps_each_machine_to_its_own_tapes(self):
        with tempfile.TemporaryDirectory() as tmp:
            spectrum, c64 = Path(tmp) / "snake.tap", Path(tmp) / "zone7.tap"
            spectrum.write_bytes(tape(b"abc"))
            c64.write_bytes(b"C64-TAPE-RAW\x01\x00\x00\x00" + bytes(20))
            self.assertEqual(library.read(spectrum).system.id, "zx")
            self.assertEqual(library.read(c64).system.id, "c64")
            self.assertEqual(library.read(spectrum, "zx").system.id, "zx")
            with self.assertRaises(library.NoGame):
                library.read(spectrum, "c64")
            with self.assertRaises(library.NoGame):
                library.read(c64, "zx")
            z = Path(tmp) / "snake.zip"
            with zipfile.ZipFile(z, "w") as f:
                f.write(spectrum, "Snake (1.01).tap")
            self.assertEqual(library.read(z).system.id, "zx")

    def test_a_script_may_press_keys(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "s.json"
            path.write_text(json.dumps({"inputs": [[100, "k:1", 6], [200, "k:0+a", 6]]}))
            self.assertEqual(run.read_script(path)["inputs"], [[100, "k:1", 6], [200, "k:0+a", 6]])
            path.write_text(json.dumps({"inputs": [[100, "key_1", 6]]}))
            with self.assertRaises(ValueError):
                run.read_script(path)

    def test_the_recipe_says_how_the_pad_was_wired(self):
        self.assertEqual(run.wiring(systems.SYSTEMS["nes"], "x.nes"), {})
        w = run.wiring(ZX, "Snake (128K).TZX")
        self.assertEqual(w["pads"], [1])
        self.assertEqual(w["wiring"]["right"], ["k:p", "k:d"])
        self.assertEqual(w["content_name"], "game.tzx")
        self.assertEqual(run.content_name(systems.SYSTEMS["c64"], "Zone7.prg"), "Zone7.prg")

    def test_inner(self):
        px = list(range(320 * 240))
        inner, w, h = frames.inner(px, 320, 240, (256, 192))
        self.assertEqual((w, h, len(inner)), (256, 192, 256 * 192))
        self.assertEqual(inner[0], 24 * 320 + 32)
        self.assertIs(frames.inner(px, 320, 240, None)[0], px)
        self.assertIs(frames.inner(px, 200, 100, (256, 192))[0], px)


class Keyed:
    """A made-up Spectrum game read only from number keys, 256 by 192 with no border: a menu
    where holding 1 for 10 frames starts it and holding 2 opens another page, or with
    `play`, a ship that 7 moves right and 6 left for as long as they are held, or with
    `skills`, Snake's menu: a number key picks a skill level, the lowest of those down, and
    a mark shows it."""

    def __init__(self, play: bool, skills: bool = False):
        self.s = {"scene": "skills" if skills else "play" if play else "menu", "x": 100, "held": 0}
        self.frame = None

    def run(self, frames: int = 1, pressed=frozenset()) -> None:
        for _ in range(frames):
            s = self.s
            if s["scene"] == "skills":
                down = sorted(int(b[2:]) for b in pressed if b[2:].isdigit() and b[2:] != "0")
                if down:
                    s["x"] = 20 * down[0]
            elif s["scene"] == "play":
                s["x"] += ("k:7" in pressed) - ("k:6" in pressed)
            elif s["scene"] == "menu":
                key = "k:1" if "k:1" in pressed else "k:2" if "k:2" in pressed else None
                s["held"] = s["held"] + 1 if key else 0
                if s["held"] >= 10:
                    s["scene"] = "level" if key == "k:1" else "password"
        px = [0] * (256 * 192)
        if self.s["scene"] == "skills":
            for y in range(40, 60):
                px[y * 256 + 60:y * 256 + 200] = [0x00C000] * 140
            for y in range(70, 76):
                px[y * 256 + self.s["x"]:y * 256 + self.s["x"] + 8] = [0xC0C0C0] * 8
        elif self.s["scene"] == "menu":
            for y in range(40, 60):
                px[y * 256 + 60:y * 256 + 200] = [0x00C000] * 140
        elif self.s["scene"] in ("level", "password"):
            colour = 0xC00000 if self.s["scene"] == "level" else 0x0000C0
            for y in range(0, 192, 2):
                px[y * 256:(y + 1) * 256] = [colour] * 256
        else:
            for y in range(90, 98):
                px[y * 256 + self.s["x"]:y * 256 + self.s["x"] + 8] = [0xC0C000] * 8
        self.frame = mock.Mock(width=256, height=192, pitch=1024, format=core.PIXEL_XRGB8888,
                               data=array("I", px).tobytes())

    def save(self) -> bytes:
        return json.dumps(self.s).encode()

    def restore(self, state: bytes) -> None:
        self.s = json.loads(state)


class Drawing:
    """A made-up compiled-BASIC menu, 256 by 192: it draws itself a row of 8 a step, a step
    every 6 frames, and its loop runs slower while a key is down (every 8 frames with
    Right, 10 with Left), as ParaZXland's did. With `play`, a ship Right moves right and
    Left left."""

    def __init__(self, play: bool = False):
        self.s = {"rows": 0, "tick": 0, "x": 100, "play": play}
        self.frame = None

    def run(self, frames: int = 1, pressed=frozenset()) -> None:
        for _ in range(frames):
            s = self.s
            if s["play"]:
                s["x"] += ("right" in pressed) - ("left" in pressed)
                continue
            s["tick"] += 1
            every = 8 if "right" in pressed else 10 if "left" in pressed else 6
            if s["tick"] >= every:
                s["tick"], s["rows"] = 0, min(24, s["rows"] + 1)
        px = [0] * (256 * 192)
        for y in range(8 * self.s["rows"]):
            px[y * 256 + 40:y * 256 + 216:3] = [0xC0C0C0] * len(range(40, 216, 3))
        if self.s["play"]:
            for y in range(90, 98):
                px[y * 256 + self.s["x"]:y * 256 + self.s["x"] + 8] = [0xC0C000] * 8
        self.frame = mock.Mock(width=256, height=192, pitch=1024, format=core.PIXEL_XRGB8888,
                               data=array("I", px).tobytes())

    def save(self) -> bytes:
        return json.dumps(self.s).encode()

    def restore(self, state: bytes) -> None:
        self.s = json.loads(state)


class DrawingPokeTest(unittest.TestCase):
    """A screen the keys only put out of step with itself doesn't answer (2026-12-16)."""

    def poke(self, play: bool, at: int) -> bool:
        from picturedisc import pick
        session = pick.Session(Drawing(play), 50, ZX)
        line = pick.Line("walk")
        session.extend(line, at)
        return session.poke(line, len(line.samples) - 1)

    def test_a_menu_drawing_itself_doesnt_answer(self):
        # Held from frame 100 to 150, Right has it 22 rows down and Left 21, where pressing
        # nothing left it full: two screens that differ, both of them screens it drew by
        # itself on the way.
        self.assertFalse(self.poke(False, 150))

    def test_play_still_answers(self):
        self.assertTrue(self.poke(True, 150))


class Rare:
    """A made-up game that reads its keys only every 1.5 s, 256 by 192, holding still in
    between: a party that Right moves on a step, Left back, as 3D Dungeon's view did."""

    def __init__(self):
        self.s = {"f": 0, "x": 100}
        self.frame = None

    def run(self, frames: int = 1, pressed=frozenset()) -> None:
        for _ in range(frames):
            self.s["f"] += 1
            if self.s["f"] % 75 == 0:
                self.s["x"] += 8 * (("right" in pressed) - ("left" in pressed))
        px = [0] * (256 * 192)
        for y in range(40, 150):
            px[y * 256 + 40:y * 256 + 216] = [0xC00000] * 176
        for y in range(90, 98):
            px[y * 256 + self.s["x"]:y * 256 + self.s["x"] + 8] = [0xC0C000] * 8
        self.frame = mock.Mock(width=256, height=192, pitch=1024, format=core.PIXEL_XRGB8888,
                               data=array("I", px).tobytes())

    def save(self) -> bytes:
        return json.dumps(self.s).encode()

    def restore(self, state: bytes) -> None:
        self.s = json.loads(state)


class LongerPokeTest(unittest.TestCase):
    """A still screen no pair answered is poked again, held a second longer (2026-12-16)."""

    def poke(self, system) -> bool:
        from picturedisc import pick
        session = pick.Session(Rare(), 50, system)
        line = pick.Line("walk")
        session.extend(line, 294)
        # States are 48 frames apart: from the one at 240 to 294 the game never reads its
        # keys (at 225 and 300); from 144 it does, at 150 and 225.
        return session.poke(line, len(line.samples) - 1)

    def test_a_game_that_reads_its_keys_now_and_then(self):
        self.assertTrue(ZX.poke_longer)
        self.assertTrue(self.poke(ZX))
        self.assertFalse(self.poke(dataclasses.replace(ZX, poke_longer=False)))


class NumberKeyPokeTest(unittest.TestCase):
    """The last poke pairs are the cursor and Sinclair joysticks' number keys, which a menu
    reads as its choices."""

    def poke(self, play: bool, skills: bool = False, presses=()) -> bool:
        from picturedisc import pick
        session = pick.Session(Keyed(play, skills), 50, ZX)
        line = pick.Line("script")
        for p in presses:
            line.press(*p)
        session.extend(line, 300)
        return session.poke(line, len(line.samples) - 1)

    def test_a_scripts_own_number_key_isnt_held_with_the_pokes(self):
        # Snake's script pressed 1 (its skill level) in the second before the poke: held
        # over it, the poke's 2 lost to the 1 while both were down, so tapping 2 and holding
        # it differed, and the menu answered (2026-12-16). A pair is held after it now.
        self.assertFalse(self.poke(False, skills=True, presses=[(260, "k:1", 6)]))
        self.assertFalse(self.poke(False, skills=True))

    def test_play_on_sinclair_keys_answers(self):
        self.assertTrue(self.poke(play=True))

    def test_a_menus_number_choices_dont(self):
        self.assertFalse(self.poke(play=False))

    def test_the_pairs(self):
        from picturedisc import pick
        self.assertEqual(ZX.pokes[:2], (("right", "left"), ("up", "down")))
        self.assertTrue(all(pick.numbers(a) and pick.numbers(b) for a, b in ZX.pokes[2:]))
        self.assertFalse(pick.numbers("right") or pick.numbers("k:p+k:d"))


class SpectrumWalkTest(unittest.TestCase):
    W, H = 160, 120

    def grid(self, border: int, paper: int = 0, stripes: tuple[int, ...] = ()) -> list[list[int]]:
        g = []
        for y in range(self.H):
            colour = stripes[(y // 3) % len(stripes)] if stripes else border
            g.append([paper if 16 <= x < 144 and 12 <= y < 108 else colour for x in range(self.W)])
        return g

    def test_waits_while_the_tape_loads(self):
        w = walk.Walker(walk.WALKS["zx"], 50)
        presses = []
        for f in range(6, 60 * 50, 6):
            loading = f < 40 * 50
            g = self.grid(0, stripes=(2, 5) if loading else ())
            if not loading:
                g[50][40:120] = [6] * 80   # the game's title, not a flat screen
            whole = g
            inner = [r[16:144] for r in g[12:108]]
            presses += w.observe(f, inner, whole)
        self.assertTrue(presses)
        self.assertGreaterEqual(presses[0][0], 40 * 50)
        self.assertEqual(presses[0][1], "k:space")
        self.assertTrue(w.ran)

    def test_a_press_took_by_what_shows(self):
        title = [[0] * 128 for _ in range(96)]
        for y in range(10, 20):
            title[y][20:100] = [6] * 80        # a logo
        play = [[0] * 128 for _ in range(96)]
        play[2][2:10] = [7] * 8                # a score
        play[90][60:64] = [5] * 4              # a ship
        self.assertLess(walk.differ(title, play), walk.TOOK)
        self.assertGreater(walk.shown_apart(title, play), walk.TOOK)
        self.assertEqual(walk.shown_apart(title, title), 0.0)
        self.assertEqual(walk.shown_apart([[0]], [[0]]), 0.0)

    def test_a_menu_cycling_its_colours_takes_no_press(self):
        # A few words lit a quarter at a time, the light moving on every second, change half
        # of what shows by themselves: a press there took only when it changes more than that.
        def menu(f, chosen=False):
            g = [[0] * 128 for _ in range(96)]
            for y in range(10, 14):
                g[y][20:100] = [3 if (x - 20) // 20 == (f // 50) % 4 else 2 for x in range(20, 100)]
            if chosen:
                for y in range(40, 90):
                    g[y][10:118] = [4] * 108
            return g
        w = walk.Walker(walk.WALKS["zx"], 50)
        chose = None
        for f in range(6, 40 * 50, 6):
            presses = w.observe(f, menu(f, chose is not None and f > chose), None)
            if chose is None and any(p[1] == "k:return" for p in presses):
                chose = presses[0][0]
        self.assertEqual([p["buttons"] for p in w.log[:3]], ["k:space", "a", "k:return"])
        self.assertEqual([p["took"] for p in w.log[:3]], [False, False, True])
        self.assertGreater(w.log[0]["change"], walk.TOOK)
        self.assertGreaterEqual(w.log[0]["idle"], w.log[0]["change"])

    def test_the_moves_are_keys_and_fire(self):
        moves = [m for m, _ in walk.WALKS["zx"].moves]
        self.assertEqual(moves[:3], ["k:space", "a", "k:return"])
        for m in moves:
            for b in m.replace(",", "+").split("+"):
                core.control(b)   # KeyError on a name the core doesn't know


if __name__ == "__main__":
    unittest.main()
