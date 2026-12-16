"""Frames are built here pixel by pixel; no core is loaded."""

import hashlib
import struct
import unittest
from array import array

from picturedisc import frames
from picturedisc.core import PIXEL_0RGB1555, PIXEL_RGB565, PIXEL_XRGB8888, Frame, parse_variable

from pngread import read


def frame16(fmt, rows, pad=0):
    data = b"".join(array("H", r).tobytes() + b"\xee" * pad for r in rows)
    return Frame(len(rows[0]), len(rows), len(rows[0]) * 2 + pad, fmt, data)


class ConvertTest(unittest.TestCase):
    def test_xrgb8888_ignores_the_x_byte_and_the_pitch(self):
        rows = [[0xFF123456, 0x00ABCDEF], [0x7F000000, 0x00FFFFFF]]
        data = b"".join(array("I", r).tobytes() + b"\x99" * 8 for r in rows)
        px = frames.to_rgb(Frame(2, 2, 16, PIXEL_XRGB8888, data))
        self.assertEqual(px, [0x123456, 0xABCDEF, 0x000000, 0xFFFFFF])

    def test_rgb565(self):
        px = frames.to_rgb(frame16(PIXEL_RGB565, [[0xFFFF, 0xF800, 0x07E0, 0x001F, 0x0000]], pad=2))
        self.assertEqual(px, [0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x000000])

    def test_0rgb1555(self):
        px = frames.to_rgb(frame16(PIXEL_0RGB1555, [[0x7FFF, 0x7C00, 0x03E0, 0x001F, 0x4210]]))
        self.assertEqual(px, [0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x848484])

    def test_unknown_format(self):
        with self.assertRaises(ValueError):
            frames.to_rgb(Frame(1, 1, 4, 7, b"\0" * 4))


class GreysTest(unittest.TestCase):
    def test_gambatte_greys_snap_to_libretros(self):
        px = [0xFFFBFF, 0xA5A2A5, 0x525152, 0x000000]
        self.assertEqual(frames.snap_greys(px), [0xFFFFFF, 0xAAAAAA, 0x555555, 0x000000])

    def test_colour_screens_are_left_alone(self):
        px = [0xFFFBFF, 0xA5A2A5, 0x3366CC]
        self.assertIs(frames.snap_greys(px), px)

    def test_gbc_white_is_not_a_grey(self):
        px = [0xF7F3F7, 0x000000]  # gambatte's colour-corrected GBC white, measured on Libbet
        self.assertIs(frames.snap_greys(px), px)


class MeasuresTest(unittest.TestCase):
    def test_blank(self):
        m, g = frames.measures([0x112233] * 16 * 8, 16, 8)
        self.assertEqual(m, {"bg": 1.0, "detail": 0.0, "colours": 1, "diff": 1.0})
        self.assertEqual(len(g), 4)
        self.assertEqual(len(g[0]), 8)

    def test_detail_and_colours(self):
        # Vertical stripes two pixels wide: every grid cell differs from the next across,
        # none from the one below.
        w, h = 8, 4
        px = [0xFFFFFF if (x // 2) % 2 else 0x000000 for y in range(h) for x in range(w)]
        px[1] = 0x123456  # off the grid: counts as a colour, not in the grid measures
        m, _ = frames.measures(px, w, h)
        across, down = 2 * 3, 4 * 1
        self.assertEqual(m["detail"], round(across / (across + down), 4))
        self.assertEqual(m["bg"], 0.5)
        self.assertEqual(m["colours"], 3)

    def test_blank_by_cells(self):
        # A few words on black: 2 cells of 32 hold a dot each, so by pixels it is blank and
        # by 8 by 8 cells it isn't.
        w, h = 64, 32
        px = [0] * (w * h)
        px[2 * w + 2] = px[18 * w + 42] = 0xFFFFFF
        self.assertEqual(frames.measures(px, w, h)[0]["bg"], round(1 - 2 / 512, 4))
        self.assertEqual(frames.measures(px, w, h, cell=8)[0]["bg"], round(30 / 32, 4))
        self.assertEqual(frames.measures([0] * (w * h), w, h, cell=8)[0]["bg"], 1.0)

    def test_diff_against_the_previous_sample(self):
        a = [0] * 64
        _, ga = frames.measures(a, 8, 8)
        b = list(a)
        b[0] = b[2] = 0xFFFFFF  # two grid cells
        b[1] = 0xFFFFFF         # off the grid
        m, _ = frames.measures(b, 8, 8, ga)
        self.assertEqual(m["diff"], round(2 / 16, 4))
        m, _ = frames.measures(a, 8, 8, ga)
        self.assertEqual(m["diff"], 0.0)


class TakeIdTest(unittest.TestCase):
    def test_is_the_hash_of_size_and_rgb(self):
        px = [0x010203, 0xA0B0C0, 0xFFFFFF, 0x000000, 0x123456, 0x654321]
        rgb = b"".join(bytes(((p >> 16) & 255, (p >> 8) & 255, p & 255)) for p in px)
        want = hashlib.sha256(struct.pack(">II", 3, 2) + rgb).hexdigest()[:16]
        self.assertEqual(frames.take_id(3, 2, px), want)
        self.assertEqual(len(want), 16)

    def test_shape_and_pixels_matter(self):
        px = [1, 2, 3, 4, 5, 6]
        self.assertNotEqual(frames.take_id(3, 2, px), frames.take_id(2, 3, px))
        self.assertNotEqual(frames.take_id(3, 2, px), frames.take_id(3, 2, [1, 2, 3, 4, 5, 7]))


class PngTest(unittest.TestCase):
    def roundtrip(self, colours, w=37, h=11):
        px = [colours[(x * 7 + y * 3) % len(colours)] for y in range(h) for x in range(w)]
        data = frames.png(w, h, px, "a comment")
        img = read(data)
        self.assertEqual((img["width"], img["height"]), (w, h))
        self.assertEqual(img["pixels"], px)
        self.assertEqual(img["text"], {"Comment": "a comment"})
        return img

    def test_indexed_depths(self):
        for n, depth in ((1, 1), (2, 1), (3, 2), (4, 2), (5, 4), (16, 4), (17, 8), (256, 8)):
            with self.subTest(colours=n):
                img = self.roundtrip([(i << 16) | ((255 - i) << 8) | (i * 7 & 255) for i in range(n)])
                self.assertEqual((img["colour_type"], img["depth"]), (3, depth))
                self.assertEqual(len(img["palette"]), n)

    def test_rgb_past_256_colours(self):
        img = self.roundtrip([i * 97 for i in range(300)], w=40, h=20)
        self.assertEqual((img["colour_type"], img["depth"]), (2, 8))
        self.assertEqual(img["palette"], [])

    def test_no_comment(self):
        data = frames.png(2, 1, [0, 0xFFFFFF])
        self.assertEqual(read(data)["text"], {})

    def test_size_mismatch(self):
        with self.assertRaises(ValueError):
            frames.png(2, 2, [0, 0, 0])

    def test_credit(self):
        sha1 = "ab" * 20
        line = frames.credit("nes", sha1)
        self.assertEqual(line, f"Captured by Picture Disc from a verified dump, nes sha1:{sha1}. "
                               "The game belongs to its publisher.")
        data = frames.png(4, 4, [0] * 16, line)
        self.assertEqual(read(data)["text"]["Comment"], line)

    def test_small_like_libretros(self):
        # A Game Boy screen in four greys, as libretro-thumbnails keeps them: 2 bits, a few hundred bytes.
        px = [frames.LIBRETRO_GREYS[(x // 8 + y // 8) % 4] for y in range(144) for x in range(160)]
        data = frames.png(160, 144, px)
        self.assertEqual(read(data)["depth"], 2)
        self.assertLess(len(data), 1000)


class VariableTest(unittest.TestCase):
    def test_first_value_is_the_default(self):
        self.assertEqual(parse_variable("Top overscan; 8|0|4"), ("Top overscan", ["8", "0", "4"]))
        self.assertEqual(parse_variable("Odd"), ("Odd", []))


# A 5 by 7 font of four letters, enough to fill a screen with words.
FONT = {"A": ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
        "B": ["11110", "10001", "11110", "10001", "10001", "10001", "11110"],
        "E": ["11111", "10000", "11110", "10000", "10000", "10000", "11111"],
        "T": ["11111", "00100", "00100", "00100", "00100", "00100", "00100"]}


def text_screen(width, height, lines, ink=0x6C5EB5, paper=0x352879, at=(0, 0)):
    """A page of 8 by 8 letters from `at`, a line of text every second row of cells."""
    px = [paper] * (width * height)
    for row, words in enumerate(lines):
        for col, ch in enumerate(words):
            if ch == " ":
                continue
            for dy, bits in enumerate(FONT[ch]):
                for dx, bit in enumerate(bits):
                    if bit == "1":
                        px[(at[1] + row * 16 + dy) * width + at[0] + col * 8 + dx + 1] = ink
    return px


class TextPageTest(unittest.TestCase):
    def test_a_page_of_words_is_text(self):
        px = text_screen(256, 240, ["BEAT A BAT TEA BET"] * 10, at=(16, 24))
        glyphs, filled = frames.text_page(px, 256, 240)
        self.assertEqual(glyphs, filled)
        self.assertGreater(glyphs, 100)

    def test_text_off_the_tile_grid_lines_up(self):
        # A C64 screen's text starts inside its border, not at (0, 0).
        px = text_screen(384, 272, ["BEAT A BAT TEA BET"] * 8, at=(35, 43))
        glyphs, filled = frames.text_page(px, 384, 272)
        self.assertGreater(glyphs, 0.9 * filled)

    def test_a_picture_isnt_text(self):
        # Blocks of three colours and solid fills: a logo, a scene.
        px = [(x // 8 * 0x102030 + y // 8 * 0x030201) & 0xFFFFFF for y in range(144) for x in range(160)]
        glyphs, filled = frames.text_page(px, 160, 144)
        self.assertLess(glyphs, 0.1 * filled)

    def test_a_frame_around_the_page_doesnt_count(self):
        px = text_screen(256, 240, ["BEAT A BAT TEA BET"] * 10, at=(16, 24))
        for y in range(240):
            for x in list(range(0, 12)) + list(range(244, 256)):
                px[y * 256 + x] = (0xF080A0, 0x80A0F0)[(x + y) % 2]  # a patterned border, as Nova's menu
        glyphs, filled = frames.text_page(px, 256, 240)
        self.assertEqual(glyphs, filled)


class BarsTest(unittest.TestCase):
    """Raster bars in the border (frames.bars), on a 64 by 40 frame with 8 pixels of border."""

    @staticmethod
    def frame(border) -> list[int]:
        px = []
        for y in range(40):
            row = [border(y)] * 64
            row[8:56] = [0x000000] * 48
            px += row
        return px

    def test_one_colour_and_a_split_are_no_bars(self):
        self.assertEqual(frames.bars(self.frame(lambda y: 0x6C5EB5), 64, 40, 8), 1)
        self.assertEqual(frames.bars(self.frame(lambda y: 0x6C5EB5 if y < 30 else 0x352879), 64, 40, 8), 2)

    def test_bars_rolling_through(self):
        colours = (0x352879, 0x6C5EB5, 0x70A4B2, 0xFFFFFF, 0x9A6759, 0xB8C76F)
        px = self.frame(lambda y: colours[(y // 3) % len(colours)])
        self.assertEqual(frames.bars(px, 64, 40, 8), 6)
        px[5 * 64 + 2] = 0x123456  # a row a change cuts across isn't counted
        self.assertEqual(frames.bars(px, 64, 40, 8), 6)
        self.assertEqual(frames.bars(px, 64, 40, 0), 0)


class ScreenTest(unittest.TestCase):
    def test_a_blinking_cursor_stays_the_same_screen(self):
        # The C64's READY prompt with its cursor on and off. The cursor's cell moves its mean
        # across a step, so a hash of the grid would change; the match allows a few cells.
        page = text_screen(384, 272, ["BEAT A BAT", "TEA", "BET"], at=(32, 35))
        on = list(page)
        for y in range(35 + 48, 35 + 56):
            for x in range(32, 40):
                on[y * 384 + x] = 0x6C5EB5
        a, b = frames.screen(page, 384, 272), frames.screen(on, 384, 272)
        self.assertEqual(len(a), 576)
        self.assertNotEqual(a, b)
        self.assertGreater(frames.screens_apart(a, b), 0)
        self.assertLessEqual(frames.screens_apart(a, b), 2)

    def test_another_screen_is_far(self):
        a = frames.screen(text_screen(256, 240, ["BEAT"] * 4, at=(16, 24)), 256, 240)
        b = frames.screen(text_screen(256, 240, ["TEA BAT BET A"] * 12, at=(16, 24)), 256, 240)
        self.assertGreater(frames.screens_apart(a, b), 20)
        self.assertEqual(frames.screens_apart(a, "123"), 192)


if __name__ == "__main__":
    unittest.main()
