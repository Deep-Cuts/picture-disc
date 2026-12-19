//! The screen's text (`text`, `letters`, `changed_words`).
//!
//! A DOS program that writes through the BIOS draws its characters from the VGA card's own font:
//! 8 by 16 in the 80 by 25 text mode, 8 by 14 on an EGA, 8 by 8 in 320 by 200. DOSBox Pure draws
//! text mode 640 pixels wide, so the cells sit on an 8 pixel grid from the top left. FONT keeps
//! a fingerprint of each printable character of DOSBox's font in those three sizes (never the
//! font: only the first 4 bytes of the sha256 of its rows, a row a byte, its top bit the
//! leftmost pixel), so a cell can be read as a letter. A page of words (a prompt, a setup menu,
//! a DOS error) is mostly letters; a text mode title drawn in blocks, shades and lines (ANSI
//! art) is not, so it is kept as a title while the page of words is turned down as `text`. The
//! box-drawing characters (BOX) framing a page count for neither, and in text mode a cell of one
//! colour for nothing, so a framed dialog on a coloured screen still reads as the page of words
//! it is. Games that print through the BIOS in a graphics mode use the same font, so their words
//! are read too.

use sha2::{Digest, Sha256};

use crate::pixels::Tally;

/// Letters a screen needs before its text is read at all.
const FEWEST: usize = 4;

/// What a cell shows in a font: a printable character, a box-drawing character (the frame
/// round a page of words, neither letters nor picture), or neither.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shows {
    Letter(u8),
    Box,
    Neither,
}

struct Font {
    rows: usize,
    /// The printable characters, ! to ~, in order.
    prints: &'static [u32; 94],
    /// Code page 437's 179 to 218.
    boxes: &'static [u32; 40],
}

impl Font {
    fn of(&self, rows: &[u8]) -> Shows {
        let d = Sha256::digest(rows);
        let print = u32::from_be_bytes([d[0], d[1], d[2], d[3]]);
        if let Some(i) = self.prints.iter().position(|&p| p == print) {
            return Shows::Letter(b'!' + i as u8);
        }
        if self.boxes.contains(&print) {
            return Shows::Box;
        }
        Shows::Neither
    }
}

/// DOSBox's fonts, 8 by 16, 8 by 8 and 8 by 14: the two a tall screen may be in, in the order
/// they are tried, then the EGA's.
#[rustfmt::skip]
static FONTS: [Font; 3] = [
    Font {
        rows: 16,
        prints: &[
            0x147bbcb6, 0x093c66e8, 0x02883b33, 0x5c558178, 0x304d594e, 0xfc996dba, 0x0b46291d, 0x12f3e737, 0x0962b5c1, 0xe50142c6,
            0xcbae1129, 0x01434a4b, 0xbc1af034, 0x1935cf01, 0x9f70b2c6, 0xc45a06b9, 0x285d11a4, 0x5b1d5220, 0x57a8a535, 0xe82b8790,
            0x51475db1, 0x7bf09439, 0x936bb7af, 0xb8591164, 0x2d122d2c, 0x8e4e1d0a, 0x21777f7c, 0xbf877905, 0xed27ed5c, 0x710b9976,
            0xb539ec31, 0x283bba4c, 0xdb27b092, 0xd1aba32f, 0x75cb7e76, 0x02ca12bd, 0x66b6c39b, 0xefbf88dd, 0x5eab838d, 0xefcc60a1,
            0x1e878bb2, 0x9fe2e2fc, 0x81a475b7, 0x9f009d98, 0x1b57a4fc, 0xcd03fe56, 0xbcbecfeb, 0x1131f55c, 0xfb870f30, 0x76df97b0,
            0xbe0a6510, 0x1881130d, 0x8b509e6d, 0x03597a7d, 0x2ecd5853, 0x678a2192, 0x6647fc06, 0xb789188a, 0x1248182f, 0xcaa28681,
            0xa881a11e, 0x07f1219f, 0x200b1d8d, 0xbbbb6e4c, 0x16285526, 0x2a67f8a1, 0x41e8e4f3, 0x9cabcd26, 0xcedde8f2, 0x008edaea,
            0xc6bbc2d6, 0xfeb8a978, 0xd9e470af, 0xd8152f6f, 0x72105a56, 0x0be2541a, 0xc5593647, 0xad3ee273, 0x4b968c6b, 0x10d933ec,
            0xfb63e75e, 0xc0e6a6dd, 0x660e054c, 0x6595a07b, 0x5bb2ba9c, 0xa3861649, 0x3ad12b10, 0xc6f3439d, 0xb24f3204, 0x13b3aa84,
            0x89d599e8, 0x2a4f06f3, 0x5625cc3a, 0x8f406bd3,
        ],
        boxes: &[
            0xdcd40b25, 0x0dba19b8, 0x697a244a, 0xc318e0f5, 0x63be0cfd, 0xecdfc984, 0xcedee88a, 0x6d719c54, 0x4ac8a557, 0x20ca0e9d,
            0x945c472d, 0xc3ed979f, 0x028cf691, 0x5ea41ccf, 0x5d3d9de2, 0xf0c7c8b4, 0x9da28e72, 0x4f8c41de, 0xf43600ff, 0x9686df6d,
            0x59fa0899, 0x2b0d1504, 0x4c341954, 0xa30c7100, 0x8333cec5, 0xe5ac9500, 0x1ea1c436, 0x3a34bfc6, 0x79321268, 0x6002f1af,
            0xe81cba01, 0xce8f6359, 0x8f1e25bc, 0x6db4287c, 0xffe1b8b8, 0x57d70d4b, 0xd7127547, 0x17ef446c, 0xb784d395, 0x8ff76eba,
        ],
    },
    Font {
        rows: 8,
        prints: &[
            0x43fe5744, 0xed513c9c, 0x24ecb070, 0x5877c03f, 0xcef6f610, 0x3bf47dc6, 0x811e61a4, 0x5f5baa59, 0x9e1df79a, 0x31e48050,
            0x55ef4a5c, 0x248c36c5, 0xedcabf2c, 0x9fa505d2, 0x3f589154, 0x02a7d65f, 0x646a48c4, 0x3ad04510, 0x0d2ae738, 0x39b1250a,
            0x79c6ab75, 0xf6155198, 0x63e1118b, 0xe9833ea6, 0x41018d2e, 0x46ccb574, 0x8690a975, 0xc3f64e42, 0x45bfa372, 0xa1b18a5b,
            0x0bc2c1c6, 0x6fc4e68e, 0xb6df1d9e, 0xdf20b842, 0xf719b1a9, 0x915b11da, 0x586de96b, 0x39c041a2, 0xca649120, 0xc381f4ac,
            0x12464c5d, 0x9dec1327, 0xf0c33056, 0x980eba0f, 0xfcd1771e, 0xc2c37afb, 0xd16075e6, 0x42a265af, 0x930e3051, 0x30525da3,
            0xe347ab5b, 0xf959d014, 0x08856ebb, 0x82e0d2c7, 0x2ab97121, 0xd93c5fe0, 0x8b2b6abd, 0xa3f70520, 0xf2a1ede5, 0xe15cc9c5,
            0xf367f800, 0xa2212f4d, 0xb8862208, 0xd6ce1033, 0xfdd32172, 0x5077120d, 0xf38c0bdf, 0xc4a6bd63, 0x64bd8696, 0x2f58db27,
            0x0d5ae985, 0xf7452062, 0x0d3cd6dd, 0x04061413, 0x9712f916, 0xb60b3b9a, 0xe556c327, 0x86e9f1a2, 0x9533153e, 0x1af06019,
            0x2e0a16ef, 0x37eba277, 0x83727df3, 0x71918554, 0xc5d8b7bb, 0xbe4dcf5a, 0xa911780b, 0xdffd86df, 0xc3da57a4, 0xe13e9833,
            0x3cc8693e, 0xd07563c7, 0x94d57ff3, 0x2a0fc8e1,
        ],
        boxes: &[
            0x7c36ddd8, 0x7fd9db32, 0xe0a95329, 0x5a869a5d, 0x7e62a575, 0x80d1ed4c, 0x9cf5562a, 0xcf1aa821, 0x1a378a65, 0x6af31b4d,
            0x86f561a3, 0x07a9e033, 0x0f137c89, 0x4e901375, 0xebd16afb, 0x96c01fe7, 0x2f7cdf05, 0x21c0512c, 0xe1f8fa7e, 0xf87f1267,
            0x5ad8720e, 0xb36917af, 0xedcf624a, 0x1f33dd0e, 0xd0be2cac, 0x389b75db, 0xa287aba4, 0xae5182bf, 0x95b5b77e, 0xe9dd0fba,
            0x8aee96bb, 0xb12c76ee, 0x61a4db30, 0xa5a1bcd7, 0x914f2f47, 0xdf574ea7, 0xab8f7554, 0x10e1fffc, 0x97e82c05, 0x01d4d2bd,
        ],
    },
    Font {
        rows: 14,
        prints: &[
            0xb3a05d2a, 0x240133f8, 0xb3983a16, 0x3073e197, 0xca2488da, 0x5e124cd8, 0xdac969b2, 0xfeb4f37e, 0x51051e4f, 0x81633250,
            0x56d6760f, 0xa0831acd, 0xfdef798a, 0x7797f2cb, 0xe0a46013, 0x638ceef8, 0x27ab91f7, 0x42e81dfb, 0x852ff5b8, 0x51c0ed0e,
            0xfefabd14, 0x4b9bc1bf, 0xb591c15a, 0x6840de76, 0xe9f2e53b, 0x083eded5, 0x8ecbf2fa, 0x01188b3a, 0x4dd405c3, 0x5038b40c,
            0x881bc179, 0xf22053df, 0x7777ee9b, 0xbb346544, 0xd395fadc, 0x35e638ea, 0x010c8c50, 0xdf42aeae, 0x3d064032, 0xeb5bd30c,
            0x6f3a10b5, 0x0c223a84, 0x6b5c0719, 0x7899a427, 0xeac18157, 0xf6222116, 0xf59e2c18, 0x6a52edee, 0x5b8f66c5, 0x04798ab8,
            0xe3b3f997, 0xaa315c0a, 0x5b145f55, 0x901e0e18, 0xc46670a1, 0x9148c34c, 0x9ffc0c3d, 0xb4dbd04c, 0x748bcead, 0x397c3e21,
            0x44021fc9, 0x4e220f31, 0x7a967643, 0x343afed8, 0x66760faf, 0xdcfdca6c, 0xcea36135, 0xc3517cf9, 0xe6901530, 0xe143ddec,
            0xff21d8c8, 0x9c0dde1e, 0xad7c0558, 0x7830d9af, 0xacc3133b, 0x6ea358cd, 0xfc33efb9, 0x20504c36, 0xe27ae910, 0x4f47a50c,
            0xb6f55e86, 0xf2b97595, 0x023073ef, 0x29471fa4, 0xa31cb623, 0x8380ddb0, 0xdf60672d, 0x15916981, 0xdddf1d76, 0xe45fa397,
            0x6e783bb5, 0xcb4a1cdd, 0x6a3ab005, 0xe7716749,
        ],
        boxes: &[
            0x8e340d05, 0x432d631c, 0x8ac5c2fc, 0x6d19763b, 0x723a296b, 0x48f06582, 0x68fee681, 0xbfccc446, 0x107958f5, 0xde8d23bb,
            0xb1014a9e, 0x478b65bf, 0xb2d7b79d, 0xb51faaf3, 0xf5883c3f, 0xee06ecbe, 0x7604d757, 0x906df4b7, 0x04d54d71, 0x7a3d8259,
            0x500f4d19, 0x51115017, 0xd9b0c31a, 0x861f8384, 0xde7a347a, 0x4af5a310, 0xcf3605cd, 0x6f4dc977, 0x4f029288, 0x5e8747c8,
            0xc039ba3d, 0xfa744ff5, 0x7b03078b, 0xa0fafcd1, 0x7f1a613c, 0x481870d1, 0xf7c5bff6, 0x98de73db, 0x4cd3a980, 0xe6658277,
        ],
    },
];

/// The fonts a screen this tall may be written in: 8 by 14 in 350 lines (EGA), 8 by 8 in 200
/// or fewer (CGA, 320 by 200), else 8 by 16 or 8 by 8.
fn fonts(height: usize) -> &'static [Font] {
    match height {
        350 => &FONTS[2..],
        0..=200 => &FONTS[1..2],
        _ => &FONTS[..2],
    }
}

/// A screen: its pixels and size.
#[derive(Clone, Copy)]
struct Screen<'a> {
    px: &'a [u32],
    width: usize,
    height: usize,
}

impl<'a> Screen<'a> {
    /// Pixels from one cell to the next across: 9 on a 720 wide screen (9-dot text), else 8.
    fn step(&self) -> usize {
        if self.width == 360 || self.width == 720 {
            9
        } else {
            8
        }
    }

    /// Where each cell of a font `rows` tall starts, a line of cells at a time.
    fn tops(&self, rows: usize) -> impl Iterator<Item = usize> {
        (0..(self.height + 1).saturating_sub(rows)).step_by(rows)
    }

    fn lefts(&self) -> impl Iterator<Item = usize> {
        (0..(self.width + 1).saturating_sub(self.step())).step_by(self.step())
    }

    fn cell(&self, top: usize, left: usize, rows: usize) -> impl Iterator<Item = &'a [u32]> + Clone + use<'a> {
        let (px, width) = (self.px, self.width);
        (top..top + rows).map(move |y| &px[y * width + left..y * width + left + 8])
    }

    /// A cell's first colour, whether it has others, and what it shows in a font: a
    /// character when its two colours make one, either way round (no character of a font is
    /// another's inverse, so the order they are tried in doesn't matter).
    fn shows(&self, top: usize, left: usize, font: &Font) -> (u32, bool, Shows) {
        let first = self.px[top * self.width + left];
        let (mut other, mut on) = (None, [0u8; 16]);
        for (y, row) in self.cell(top, left, font.rows).enumerate() {
            for &c in row {
                on[y] = on[y] << 1 | (c != first) as u8;
                if c != first && *other.get_or_insert(c) != c {
                    return (first, true, Shows::Neither);
                }
            }
        }
        if other.is_none() {
            return (first, false, Shows::Neither);
        }
        let mut what = font.of(&on[..font.rows]);
        if what == Shows::Neither {
            what = font.of(&on.map(|b| !b)[..font.rows]);
        }
        (first, true, what)
    }

    /// The screen's commonest colour, read every seventh pixel; None in text mode (350 or
    /// 400 lines), where a cell of one colour is a space on a coloured background.
    fn back(&self) -> Option<u32> {
        if self.height == 350 || self.height == 400 {
            return None;
        }
        let mut tally = Tally::default();
        for &c in self.px.iter().step_by(7) {
            tally.add(c, 1);
        }
        tally.most_common().map(|t| t.0)
    }

    /// The screen's text in a font `rows` tall: its lines (a cell that isn't a letter of FONT
    /// reads as a space), the cells showing a letter, and the cells showing anything else: two
    /// colours or more, not counting the box-drawing characters (BOX) framing a page. In text
    /// mode (350 or 400 lines) a cell of one colour is a space on a coloured background and
    /// counts for nothing, so a setup screen's coloured bars don't outweigh its words; in a
    /// graphics mode one other than the screen's commonest colour is picture (SaysWho's four
    /// flat squares). A 720 wide screen (9-dot text) is read 9 pixels a cell, its first 8.
    fn read(&self, font: &Font, back: Option<u32>) -> (Vec<String>, usize, usize) {
        let (mut lines, mut letters, mut filled) = (Vec::new(), 0, 0);
        for top in self.tops(font.rows) {
            let mut line = String::new();
            for left in self.lefts() {
                let (first, more, what) = self.shows(top, left, font);
                if let Shows::Letter(c) = what {
                    line.push(c as char);
                    letters += 1;
                } else {
                    line.push(' ');
                }
                filled += (what != Shows::Box && (more || back.is_some_and(|b| b != first))) as usize;
            }
            line.truncate(line.trim_end().len());
            lines.push(line);
        }
        (lines, letters, filled)
    }
}

/// How much of a screen is the VGA font's printable characters: (cells showing one, cells
/// showing anything), in the font size that finds the most.
pub fn letters(px: &[u32], width: usize, height: usize) -> (usize, usize) {
    let s = Screen { px, width, height };
    let back = s.back();
    let mut best = (0, 0);
    for font in fonts(height) {
        let (_, n, filled) = s.read(font, back);
        if n > best.0 || best.1 == 0 {
            best = (n, filled);
        }
    }
    best
}

/// What changed between two screens of one size, by the character cells of the font size
/// that reads the most letters on either: (cells that changed showing a letter or a
/// box-drawing character on either screen, the other cells that changed).
pub fn changed_words(a: &[u32], b: &[u32], width: usize, height: usize) -> (usize, usize) {
    let (a, b) = (Screen { px: a, width, height }, Screen { px: b, width, height });
    let mut best: Option<(usize, usize, usize)> = None;
    for font in fonts(height) {
        let (mut words, mut other, mut read) = (0, 0, 0);
        for top in a.tops(font.rows) {
            for left in a.lefts() {
                let same = a.cell(top, left, font.rows).eq(b.cell(top, left, font.rows));
                let wa = a.shows(top, left, font).2 != Shows::Neither;
                let wb = if same { wa } else { b.shows(top, left, font).2 != Shows::Neither };
                read += wa as usize + wb as usize;
                if !same {
                    *if wa || wb { &mut words } else { &mut other } += 1;
                }
            }
        }
        if best.is_none_or(|(_, _, most)| read > most) {
            best = Some((words, other, read));
        }
    }
    best.map_or((0, 0), |(words, other, _)| (words, other))
}

/// Whether a screen's text is DOSBox's banner, in a dozen colours and up until a program clears
/// it: nine of the library's games had it for their only title (2026-12-18).
pub fn banner(text: &str) -> bool {
    text.to_lowercase().contains("welcome to dosbox")
}

/// The screen's text for the walker (Walk.text): its lines, in the font size that reads the most
/// letters; empty when fewer than FEWEST read. `ram` is unused: DOSBox Pure doesn't share the
/// machine's memory, and the BIOS font is on the screen anyway.
pub fn text(px: &[u32], width: usize, height: usize) -> String {
    let s = Screen { px, width, height };
    let (mut best, mut most) = (String::new(), FEWEST - 1);
    for font in fonts(height) {
        let (lines, n, _) = s.read(font, None);
        if n > most {
            (best, most) = (lines.join("\n").trim_end_matches('\n').to_string(), n);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_heights() {
        let rows = |height: usize| fonts(height).iter().map(|f| f.rows).collect::<Vec<_>>();
        assert_eq!((rows(350), rows(200), rows(400), rows(600)), (vec![14], vec![8], vec![16, 8], vec![16, 8]));
        // No box-drawing character is one of the printable ones.
        assert!(FONTS.iter().all(|f| f.boxes.iter().all(|b| !f.prints.contains(b))));
    }
}
