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


if __name__ == "__main__":
    unittest.main()
