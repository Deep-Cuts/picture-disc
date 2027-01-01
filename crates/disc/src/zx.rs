//! The Spectrum's own things: tapes and their loading screens, and its ROM font.
//!
//! A Spectrum game on tape usually loads a picture first, the loading screen: a data block of
//! exactly 6912 bytes (the 6144 bytes of the screen's bitmap and its 768 attributes), loaded
//! straight into screen memory or somewhere else and copied there. It is the cover the player
//! looked at for the minutes the rest of the tape took, and the title a catalogue wants (design
//! section 6). With Fuse's tape traps a tape loads in a few frames, so the loading screen shows
//! only for a moment; `Watch` looks at every frame for one of the tape's screens, and the frame
//! that shows it is kept as a title, as the core drew it, border and all.
//!
//! The text check (`font_text`) reads a screen's 8 by 8 cells against the characters of the
//! Spectrum's ROM font (`rom_text`: a BASIC listing, an error report, a loader's "Program:" line
//! or the 128K's menu), and counts a game's own font by its letters repeating. Only a
//! fingerprint of each character is kept here, never the font: the ROM is Amstrad's, and no ROM
//! goes in this repository.
//!
//! Each cell is read once into a 64-bit mask (its top left pixel the highest bit, so the mask's
//! bytes are the character's rows).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::LazyLock;

use fancy_regex::Regex;
use retro::Frame;
use sha2::{Digest, Sha256};

/// A screen's bytes: its bitmap (6144) and its attributes (768).
pub const SCREEN: usize = 6912;
const BITMAP: usize = 6144;
const ATTRIBUTES: usize = 768;
/// The screen inside the border.
pub const PAPER_W: usize = 256;
pub const PAPER_H: usize = 192;
/// The watch compares every 4th pixel each way, from the 2nd.
pub const STEP: usize = 4;
/// Share of those points that agree with the tape's screen.
pub const MATCH: f64 = 0.99;
/// A tape screen with less ink or colour than this is too blank to be one.
pub const INK: f64 = 0.03;

// -- tapes ------------------------------------------------------------------------------

pub const TZX_MAGIC: &[u8; 8] = b"ZXTape!\x1a";

/// Not a tape this module can read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TapeError(pub String);

impl fmt::Display for TapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TapeError {}

fn short() -> TapeError {
    TapeError("a block runs past the end of the tape".into())
}

/// A .tap's blocks: each a 2-byte length, then the flag byte, the bytes and a checksum.
pub fn tap_blocks(data: &[u8]) -> Result<Vec<&[u8]>, TapeError> {
    let (mut out, mut i) = (Vec::new(), 0);
    while i + 2 <= data.len() {
        let n = data[i] as usize | (data[i + 1] as usize) << 8;
        out.push(data.get(i + 2..i + 2 + n).ok_or_else(short)?);
        i += 2 + n;
    }
    Ok(out)
}

/// A .tzx's data blocks, as a .tap's would be: the standard (0x10), turbo (0x11) and pure
/// data (0x14) blocks' bytes. Every other block is stepped over.
pub fn tzx_blocks(data: &[u8]) -> Result<Vec<&[u8]>, TapeError> {
    if !data.starts_with(TZX_MAGIC) {
        return Err(TapeError("no TZX header".into()));
    }
    // A little-endian number of `n` bytes.
    let le = |at: usize, n: usize| -> Result<usize, TapeError> {
        Ok(data.get(at..at + n).ok_or_else(short)?.iter().rev().fold(0, |v, &b| v << 8 | b as usize))
    };
    let (mut out, mut i) = (Vec::new(), 10);
    while i < data.len() {
        let kind = data[i];
        i += 1;
        // The bytes before a data block's length, the length's own size, or what to step over.
        let carries = match kind {
            0x10 => Some((2, 2)),
            0x11 => Some((15, 3)),
            0x14 => Some((7, 3)),
            _ => None,
        };
        if let Some((before, size)) = carries {
            let (at, n) = (i + before + size, le(i + before, size)?);
            out.push(data.get(at..at + n).ok_or_else(short)?);
            i = at + n;
            continue;
        }
        i += match kind {
            0x22 | 0x25 | 0x27 => 0,
            0x20 | 0x23 | 0x24 => 2,
            0x12 | 0x2A => 4,
            0x5A => 9,
            0x13 => 1 + 2 * le(i, 1)?,
            0x15 => 8 + le(i + 5, 3)?,
            0x18 | 0x19 | 0x2B => 4 + le(i, 4)?,
            0x21 | 0x30 => 1 + le(i, 1)?,
            0x26 => 2 + 2 * le(i, 2)?,
            0x28 | 0x32 => 2 + le(i, 2)?,
            0x31 => 2 + le(i + 1, 1)?,
            0x33 => 1 + 3 * le(i, 1)?,
            0x35 => 20 + le(i + 16, 4)?,
            _ => return Err(TapeError(format!("TZX block {kind:#04x} isn't one this reads"))),
        };
        if i > data.len() {
            return Err(short());
        }
    }
    Ok(out)
}

/// A tape's data blocks (.tap or .tzx); a snapshot or anything else has none.
pub fn blocks<'a>(name: &str, data: &'a [u8]) -> Result<Vec<&'a [u8]>, TapeError> {
    match name.rfind('.').map(|dot| name[dot..].to_lowercase()).as_deref() {
        Some(".tap") => tap_blocks(data),
        Some(".tzx") => tzx_blocks(data),
        _ => Ok(Vec::new()),
    }
}

/// The screens a tape carries: each data block of exactly SCREEN bytes after its flag (a
/// .tzx pure data block, which may have no flag, also as it is), in tape order, less any
/// too blank to be a picture. A tape this can't read has none.
pub fn loading_screens(name: &str, data: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for b in blocks(name, data).unwrap_or_default() {
        let screen = match b.len() {
            n if n == SCREEN + 2 => &b[1..=SCREEN], // flag, the screen, checksum
            SCREEN => b,                            // a pure data block with no flag
            _ => continue,
        };
        if picture(screen) && !out.iter().any(|s| s == screen) {
            out.push(screen.to_vec());
        }
    }
    out
}

/// Whether a screen holds a picture: INK or more of its bitmap set or of its cells in a
/// colour other than the most common attribute.
pub fn picture(screen: &[u8]) -> bool {
    let set: u32 = screen[..BITMAP].iter().map(|b| b.count_ones()).sum();
    let bits = set as f64 / (BITMAP * 8) as f64;
    let mut counts = [0u32; 256];
    for &a in &screen[BITMAP..] {
        counts[a as usize] += 1;
    }
    let other = 1.0 - *counts.iter().max().expect("256 counts") as f64 / ATTRIBUTES as f64;
    (INK..=1.0 - INK).contains(&bits) || other >= INK
}

// -- the screen as the machine shows it ---------------------------------------------------

/// The colour number (0 to 15, bright adds 8; bright black is black) of pixel (x, y) inside
/// the border; `flashed` swaps ink and paper in a FLASH cell, as every 16 frames.
pub fn colour(screen: &[u8], x: usize, y: usize, flashed: bool) -> u8 {
    let addr = ((y & 0xC0) << 5) | ((y & 7) << 8) | ((y & 0x38) << 2) | (x >> 3);
    let attr = screen[BITMAP + (y >> 3) * 32 + (x >> 3)];
    let ink = ((screen[addr] >> (7 - (x & 7))) & 1 == 1) != (flashed && attr & 0x80 != 0);
    let c = if ink { attr & 7 } else { (attr >> 3) & 7 };
    if attr & 0x40 != 0 && c != 0 {
        c + 8
    } else {
        c
    }
}

/// Where the 256 by 192 screen sits in a frame with its border (centred), or None.
pub fn paper(width: usize, height: usize) -> Option<(usize, usize)> {
    (width >= PAPER_W && height >= PAPER_H).then(|| ((width - PAPER_W) / 2, (height - PAPER_H) / 2))
}

/// A point of a screen the watch compares: where it is inside the border and its colour number.
pub type Point = (usize, usize, u8);

/// A core's state, shared by the frames that may need it.
type Saved = Option<Rc<Vec<u8>>>;

/// A match not yet seen twice: its frame, the state after it, which screen it shows, and
/// the state before it.
struct Held {
    frame: u64,
    state: Saved,
    screen: usize,
    before: Saved,
    colours: usize,
}

/// Looks at every frame for one of the tape's loading screens and keeps the first frame
/// that shows it whole and showed it the frame before too (`found`), with the core's state
/// from that frame before (`state`), so the frame can be made again by running one frame
/// from it. A screen that shows for one frame only is kept too, with the state from the
/// frame before it (666's loader). So the state is saved on every frame watched. Whole:
/// MATCH of the points agree with the screen under one colour for each of its colour
/// numbers (FLASH cells left out), or its 8x8 bitmap cell partitions match
/// (`matches_bitmap`) when a loader adds a small overlay or cycles attributes. It looks
/// only up to `until`, and compares a frame only when it changed.
///
/// Each frame goes `look` (the frame as the core handed it over), then `keep` (the core's
/// state after it): in two steps, since a core can't be saved while its frame is
/// borrowed.
pub struct Watch {
    until: u64,
    pub found: Option<u64>,
    /// Which of the tape's screens it showed.
    pub screen: Option<usize>,
    state: Saved,
    points: Vec<Vec<Point>>,
    cells: Vec<Vec<(usize, usize, u8)>>,
    last: Option<Vec<u8>>,
    shown: Option<usize>,
    shown_colours: usize,
    held: Option<Held>,
    /// The last frame watched, and the state after it.
    before: Option<(u64, Saved)>,
}

impl Watch {
    pub fn new(screens: &[Vec<u8>], until: u64) -> Watch {
        let points = screens
            .iter()
            .map(|screen| {
                let mut pts = Vec::new();
                for y in (STEP / 2..PAPER_H).step_by(STEP) {
                    for x in (STEP / 2..PAPER_W).step_by(STEP) {
                        if screen[BITMAP + (y >> 3) * 32 + (x >> 3)] & 0x80 == 0 {
                            pts.push((x, y, colour(screen, x, y, false)));
                        }
                    }
                }
                pts
            })
            .collect();
        let cells = screens
            .iter()
            .map(|screen| {
                let mut out = Vec::with_capacity(24 * 32);
                for cy in 0..24 {
                    for cx in 0..32 {
                        if screen[BITMAP + cy * 32 + cx] & 0x80 != 0 {
                            continue;
                        }
                        let (x, y) = (cx * 8, cy * 8);
                        let c = [
                            colour(screen, x + 2, y + 2, false),
                            colour(screen, x + 6, y + 2, false),
                            colour(screen, x + 2, y + 6, false),
                            colour(screen, x + 6, y + 6, false),
                        ];
                        let m = ((c[1] != c[0]) as u8) | (((c[2] != c[0]) as u8) << 1) | (((c[3] != c[0]) as u8) << 2);
                        out.push((x, y, m));
                    }
                }
                out
            })
            .collect();
        Watch {
            until,
            found: None,
            screen: None,
            state: None,
            points,
            cells,
            last: None,
            shown: None,
            shown_colours: 0,
            held: None,
            before: None,
        }
    }

    /// How many screens the tape carries.
    pub fn count(&self) -> usize {
        self.points.len()
    }

    /// Whether there is nothing more to look for at frame f.
    pub fn done(&self, f: u64) -> bool {
        self.found.is_some() || f > self.until || self.points.is_empty()
    }

    /// The core's state on the frame before the one found.
    pub fn state(&self) -> Option<&[u8]> {
        self.state.as_deref().map(Vec::as_slice)
    }

    /// Which of the tape's screens a frame shows, if any.
    pub fn shows(&self, frame: &Frame) -> Option<usize> {
        let (ox, oy) = paper(frame.width as usize, frame.height as usize)?;
        let value = |x: usize, y: usize| -> u32 {
            let row = (oy + y) * frame.pitch;
            if frame.format == 1 {
                let at = row + (ox + x) * 4;
                u32::from_le_bytes([frame.data[at], frame.data[at + 1], frame.data[at + 2], frame.data[at + 3]])
            } else {
                let at = row + (ox + x) * 2;
                u16::from_le_bytes([frame.data[at], frame.data[at + 1]]).into()
            }
        };
        self.points.iter().position(|pts| matches(pts, value)).or_else(|| self.cells.iter().position(|c| matches_bitmap(c, value)))
    }

    fn count_colours(&self, frame: &Frame) -> usize {
        let Some((ox, oy)) = paper(frame.width as usize, frame.height as usize) else { return 0 };
        let value = |x: usize, y: usize| -> u32 {
            let row = (oy + y) * frame.pitch;
            if frame.format == 1 {
                let at = row + (ox + x) * 4;
                u32::from_le_bytes([frame.data[at], frame.data[at + 1], frame.data[at + 2], frame.data[at + 3]])
            } else {
                let at = row + (ox + x) * 2;
                u16::from_le_bytes([frame.data[at], frame.data[at + 1]]).into()
            }
        };
        let mut seen: Vec<u32> = Vec::new();
        for y in (STEP / 2..PAPER_H).step_by(STEP) {
            for x in (STEP / 2..PAPER_W).step_by(STEP) {
                let v = value(x, y);
                if !seen.contains(&v) {
                    seen.push(v);
                }
            }
        }
        seen.len()
    }

    /// Look at a frame as the core handed it over (when not `done`).
    pub fn look(&mut self, frame: &Frame) {
        if self.last.as_deref() != Some(frame.data) {
            self.shown = self.shows(frame);
            self.shown_colours = if self.shown.is_some() { self.count_colours(frame) } else { 0 };
            let last = self.last.get_or_insert_default();
            last.clear();
            last.extend_from_slice(frame.data);
        }
    }

    /// Frame f was looked at, and `state` is the core's after it.
    pub fn keep(&mut self, f: u64, state: Option<Vec<u8>>) {
        let now: Saved = state.map(Rc::new);
        let held = self.held.take();
        let before = self.before.replace((f, now.clone()));
        let held = held.filter(|h| h.frame + 1 == f);
        match (self.shown, held) {
            (None, Some(h)) if h.before.is_some() => {
                // shown for one frame
                (self.found, self.screen, self.state) = (Some(h.frame), Some(h.screen), h.before);
            }
            (None, _) => {}
            (Some(k), Some(h)) if h.screen == k => {
                if h.colours > self.shown_colours && h.before.is_some() {
                    (self.found, self.screen, self.state) = (Some(h.frame), Some(h.screen), h.before);
                } else if h.state.is_some() {
                    (self.found, self.screen, self.state) = (Some(f), Some(k), h.state);
                }
            }
            (Some(k), _) => {
                let before = before.filter(|(b, _)| b + 1 == f).and_then(|(_, s)| s);
                self.held = Some(Held { frame: f, state: now, screen: k, before, colours: self.shown_colours });
            }
        }
    }
}

/// Whether a frame matches a screen's 8x8 bitmap cell partitions (ink vs paper inside each
/// non-FLASH cell), tolerating small loader overlays and attribute cycling/fades.
pub fn matches_bitmap(cells: &[(usize, usize, u8)], value: impl Fn(usize, usize) -> u32) -> bool {
    let (mut solid_total, mut solid_same, mut non_solid_total, mut non_solid_same) = (0usize, 0usize, 0usize, 0usize);
    for &(x, y, m) in cells {
        let v = [value(x + 2, y + 2), value(x + 6, y + 2), value(x + 2, y + 6), value(x + 6, y + 6)];
        if m == 0 {
            solid_total += 1;
            if v[0] == v[1] && v[1] == v[2] && v[2] == v[3] {
                solid_same += 1;
            }
        } else {
            non_solid_total += 1;
            let v0 = v[0];
            let k = (1..4).find(|&i| (m >> (i - 1)) & 1 != 0).expect("non-zero mask");
            let v1 = v[k];
            if v1 != v0 && (1..4).all(|j| v[j] == if (m >> (j - 1)) & 1 != 0 { v1 } else { v0 }) {
                non_solid_same += 1;
            }
        }
    }
    non_solid_total >= 64 && non_solid_same * 100 >= 92 * non_solid_total && (solid_total == 0 || solid_same * 100 >= 90 * solid_total)
}

/// Whether a frame shows a screen at `points` [(x, y, colour number)]: `value(x, y)` the frame's
/// pixel; each colour number has to show as one pixel value, the one most of its points show, at
/// MATCH of the points or more, and two colour numbers that look different on a Spectrum as two
/// values.
pub fn matches(points: &[Point], value: impl Fn(usize, usize) -> u32) -> bool {
    // Each colour number's pixel values, in the order met, and how many points show each.
    let mut seen: [Vec<(u32, usize)>; 16] = Default::default();
    for &(x, y, c) in points {
        let (v, counts) = (value(x, y), &mut seen[c as usize]);
        match counts.iter_mut().find(|e| e.0 == v) {
            Some(e) => e.1 += 1,
            None => counts.push((v, 1)),
        }
    }
    let (mut agree, mut shown) = (0usize, Vec::new());
    for counts in seen.iter().filter(|c| !c.is_empty()) {
        let most = counts.iter().map(|e| e.1).max().expect("a value");
        let v = counts.iter().find(|e| e.1 == most).expect("the most common").0;
        if shown.contains(&v) {
            return false;
        }
        agree += most;
        shown.push(v);
    }
    shown.len() >= 2 && agree as f64 >= MATCH * points.len() as f64
}

// -- the ROM font -------------------------------------------------------------------------

/// The first 10 hex digits of the sha256 of each of the 48K ROM's 95 printable characters
/// ("!" to the copyright sign, 8 bytes each from 0x3D08), the same in every Spectrum model's
/// 48K BASIC ROM. A fingerprint only: the ROM is Amstrad's, and none of it is kept here.
const ROM_FONT: &str = "
c6738923e9 8cd46eb276 b7dac98d1a 9fc4cfeb65 fafd56eb0c df01ce0952 4657dcbf8f f8a1121589
d1051d2585 44c5255a6b f595cd53a2 949ddd8791 ab6762e181 9bd40a1c1d 9410981e34 f500266f6d
d72889a3f2 218999f7ec 1f1b57edad c047af8663 9f637de36e 94317bc78c bdfa4d4811 63e5d619c0
2bc64fc8b9 903155b96b f594a21d7d 9339077e32 04af3b5203 056711c632 ca391c6b4d 255fbd68bd
4061834e63 d19d30ff78 abbb251d2f 58069c6653 3aaf1f8109 752108adfd 2fd2908367 f49b965f9c
a74bfc4b7c 7ab7ce4000 d87b52b4a5 9a807f1ccb 6545d70615 6df144691c cdbbc0215b 1b5d990c94
88eb608711 9aae100fbb 5ee73ecb88 7226d13636 ecc3921fe5 0c27ed00b8 1cab35a827 8a186a49c2
af866a7f2c 92dcce036b f5690c945f 0a950fa5da bb944d1fed 612991ecaa b8862208a1 42b507a294
5a9ca0c390 fa983e4091 d45ce1bc66 af64c8ec7a e670e33f80 e42523d15a f91dfae296 70940a515c
25be0e810b e5a4906858 215994ca77 e24f63fbb3 4b5fe5a746 7d74b6ff2b 2938d7a47a 429e70f188
39d861a51e f54b6f6f42 3a7a8bfab6 95f70670e7 fd55b1d4f5 32a30ea9b1 a0d79f7d6e f647c277c8
10b7351fca 3e9018d276 d81d4773b3 727c675112 fe8f419f0d 7848b70161 7eb9f1ffc7
";

/// A character cell's fingerprint: the first 5 bytes of its rows' sha256.
pub type Glyph = [u8; 5];

/// The fingerprint of a cell's 8 rows.
pub fn glyph(rows: [u8; 8]) -> Glyph {
    let d = Sha256::digest(rows);
    [d[0], d[1], d[2], d[3], d[4]]
}

/// A machine's font: the fingerprints of its characters.
pub struct Font(HashSet<Glyph>);

impl Font {
    pub fn new(glyphs: impl IntoIterator<Item = Glyph>) -> Font {
        Font(glyphs.into_iter().collect())
    }

    /// The Spectrum's ROM font.
    pub fn rom() -> &'static Font {
        static FONT: LazyLock<Font> = LazyLock::new(|| {
            let byte = |g: &str, k: usize| u8::from_str_radix(&g[2 * k..2 * k + 2], 16).expect("ten hex digits");
            Font::new(ROM_FONT.split_whitespace().map(|g| [0, 1, 2, 3, 4].map(|k| byte(g, k))))
        });
        &FONT
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether a cell's rows (a mask) are one of its characters.
    pub fn has(&self, rows: u64) -> bool {
        self.0.contains(&glyph(rows.to_be_bytes()))
    }
}

/// The text on a Spectrum screen in the ROM's font, in either colour of its cells: 24 rows of 32
/// characters less their trailing spaces, a cell of anything else a space. A walk reads its menus
/// by this (walk::Reader::Zx), and BASIC's own words tell its screen from a game's (basic_says).
pub fn read(pixels: &[u32], width: usize, height: usize) -> String {
    static CHARS: LazyLock<HashMap<Glyph, char>> = LazyLock::new(|| {
        let byte = |g: &str, k: usize| u8::from_str_radix(&g[2 * k..2 * k + 2], 16).expect("ten hex digits");
        // 0x60 is the pound sign and 0x7F the copyright sign.
        let chars = (0x21..=0x7Fu8).map(|c| match c {
            0x60 => '\u{a3}',
            0x7F => '\u{a9}',
            c => c as char,
        });
        ROM_FONT.split_whitespace().map(|g| [0, 1, 2, 3, 4].map(|k| byte(g, k))).zip(chars).collect()
    });
    let mut known: HashMap<u64, char> = HashMap::new();
    let mut rows: Vec<String> = Vec::new();
    for (k, px) in grid(pixels, width, height).enumerate() {
        if k % 32 == 0 {
            rows.push(String::new());
        }
        let first = px[0];
        let c = if px.iter().all(|&p| p == first) {
            ' '
        } else {
            let ink = px.iter().fold(0u64, |m, &p| m << 1 | u64::from(p == first));
            *known.entry(ink).or_insert_with(|| {
                let of = |m: u64| CHARS.get(&glyph(m.to_be_bytes())).copied();
                of(ink).or_else(|| of(!ink)).unwrap_or(' ')
            })
        };
        rows.last_mut().expect("a row").push(c);
    }
    rows.iter().map(|r| r.trim_end()).collect::<Vec<_>>().join("\n")
}

/// What only BASIC itself writes: a report ("0 OK, 0:1", "R Tape loading error, 0:1"), a
/// loader's lines ("Program: name"), the machine's copyright line, a listing's lines.
pub const BASIC_SAID: &str = r"^[0-9A-R] [A-Z][A-Z ,=]+, ?\d+:\d+|R TAPE LOADING|^\s?(?:PROGRAM|BYTES|NUMBER ARRAY|CHARACTER ARRAY): |1982 (?:SINCLAIR RESEARCH|AMSTRAD)|^\s{0,3}\d{1,4}[ >]\s?(?:REM|LET|PRINT|GO|IF|FOR|INPUT|POKE|BORDER|DATA|DIM|CLEAR|LOAD|RANDOMIZE|NEXT|PAPER|INK|CLS|PAUSE|READ|DEF|STOP|RETURN|PLOT|DRAW|BEEP|SAVE|RUN|OVER|BRIGHT|FLASH|RESTORE)\b";

/// Whether a screen's text holds BASIC's report that the program stopped on an error ("2
/// Variable not found, 3200:1"). The game's picture stays above it, so it doesn't read as the
/// machine's own screen.
pub fn crashed(text: &str) -> bool {
    crate::walk::machine_text(text, r"^[1-9A-R] [A-Z][A-Z ]+, ?\d+:\d+")
}

/// Whether a screen's text holds any of BASIC_SAID, or next to nothing (a prompt's cursor).
pub fn basic_says(text: &str) -> bool {
    text.chars().filter(|c| !c.is_whitespace()).count() < 6 || crate::walk::machine_text(text, BASIC_SAID)
}

static BASIC_PROGRAM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s{0,4}\d{1,4}[ >]\s?(?:REM|LET|PRINT|GO ?TO|GO ?SUB|IF|FOR|INPUT|POKE|BORDER|DATA|DIM|CLEAR|LOAD|RANDOMIZE|NEXT|PAPER|INK|CLS|PAUSE|READ|DEF FN|STOP|RETURN|PLOT|DRAW|BEEP|SAVE|RUN|OVER|BRIGHT|FLASH|RESTORE)\b",
    )
    .expect("basic program regex")
});

static BASIC_TYPED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\d* ?(?:NEW|SAVE|DIM|FOR|GO TO|GO SUB|INPUT|LOAD|LIST|LET|NEXT|PRINT|POKE|PLOT|RUN|RETURN|RANDOMIZE|IF|CLS|DRAW|CLEAR|COPY|CONTINUE|BORDER|BEEP|REM|PAUSE|STOP)\b .*[KLCGE?]$",
    )
    .expect("basic typed regex")
});

/// Whether ROM-font text shows a BASIC program listing (3 or more numbered statements).
pub fn basic_listing(text: &str) -> bool {
    text.lines().filter(|l| BASIC_PROGRAM.is_match(l).unwrap_or(false)).count() >= 3
}

/// Whether the bottom BASIC edit rows (21+) show a BASIC command being typed with a cursor.
pub fn basic_typing(text: &str) -> bool {
    text.lines().skip(21).any(|l| BASIC_TYPED.is_match(l.trim()).unwrap_or(false))
}

/// Whether a Spectrum frame is the machine's own BASIC screen, listing, or command prompt.
pub fn is_machine(pixels: &[u32], text: &str, rom: usize, filled: usize) -> bool {
    (basic_screen(pixels, rom, filled) && basic_says(text))
        || (rom > 0 && rom * 10 >= filled * 9 && basic_listing(text))
        || (rom > 0 && basic_typing(text))
}

/// Whether a colour is one of BASIC's own: black, or the white (not bright) of its paper
/// and border, a light grey in every palette (Fuse Standard's 0xC6C6C6, 0xC6C3C6 as the
/// core's 16-bit pixels give it).
pub fn basic_colour(c: u32) -> bool {
    let (r, g, b) = (c >> 16, (c >> 8) & 0xFF, c & 0xFF);
    c == 0 || ((0xA0..=0xE0).contains(&r) && r.abs_diff(g) <= 8 && r.abs_diff(b) <= 8)
}

/// Whether a frame is the machine's own: nothing but the ROM's font (`glyphs` of the `filled`
/// cells, as rom_text counts them) in BASIC's black on white, border and all. A snapshot of a
/// BASIC program opens on its listing (3D Dungeon's, 87 cells of 87), and a loader prints its
/// "Program:" lines so; a game's own title brings its own colours or font.
pub fn basic_screen(pixels: &[u32], glyphs: usize, filled: usize) -> bool {
    glyphs > 0 && glyphs == filled && pixels.chunk_by(|a, b| a == b).all(|run| basic_colour(run[0]))
}

/// Letter shapes, each on two cells or more, a game's own font shows on a page (font_text).
pub const FONT_SHAPES: usize = 10;

/// What one 8 by 8 cell is: whether it has two colours, whether it shows a character of the
/// ROM's font (in either colour), and else the letter shape its ink could be (`letter`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Cell {
    two: bool,
    rom: bool,
    shape: Option<u64>,
    /// The ink of a character, the ROM's or a letter shape: what words are read from.
    ink: Option<u64>,
}

/// The 768 attribute cells inside the border, row by row, each as its 64 pixels; none when
/// the frame has no paper.
fn grid(pixels: &[u32], width: usize, height: usize) -> impl Iterator<Item = [u32; 64]> + '_ {
    let at = paper(width, height);
    (0..if at.is_some() { ATTRIBUTES } else { 0 }).map(move |k| {
        let (ox, oy) = at.expect("a paper");
        let (cx, cy) = (ox + k % 32 * 8, oy + k / 32 * 8);
        let mut out = [0; 64];
        for (y, row) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let from = (cy + y) * width + cx;
            row.copy_from_slice(&pixels[from..from + 8]);
        }
        out
    })
}

fn cell(px: &[u32; 64], font: &Font) -> Cell {
    let first = px[0];
    let Some(&second) = px.iter().find(|&&p| p != first) else { return Cell::default() };
    let mut of_first = 0u64;
    for &p in px {
        if p != first && p != second {
            return Cell::default();
        }
        of_first = of_first << 1 | u64::from(p == first);
    }
    // The lower colour's ink, then the higher's.
    let (a, b) = if first < second { (of_first, !of_first) } else { (!of_first, of_first) };
    if font.has(a) || font.has(b) {
        return Cell { two: true, rom: true, shape: None, ink: Some(if font.has(a) { a } else { b }) };
    }
    let ink = if a.count_ones() <= b.count_ones() { a } else { b }; // the colour drawn less: the letter's
    let shape = letter(ink).then_some(ink);
    Cell { two: true, rom: false, shape, ink: shape }
}

/// Whether a cell's ink could be a letter of a font: 4 to 40 of its 64 pixels (as
/// pixels::text_page asks), clear of one side column and of the top or bottom row, the gaps
/// a font leaves between letters and lines.
pub fn letter(rows: u64) -> bool {
    const LEFT: u64 = 0x8080_8080_8080_8080;
    const RIGHT: u64 = 0x0101_0101_0101_0101;
    let side = rows & LEFT == 0 || rows & RIGHT == 0;
    (4..=40).contains(&rows.count_ones()) && side && (rows >> 56 == 0 || rows & 0xFF == 0)
}

/// How often each letter shape shows among a screen's cells.
fn shapes(cells: &[Cell]) -> HashMap<u64, usize> {
    let mut out = HashMap::new();
    for s in cells.iter().filter_map(|c| c.shape) {
        *out.entry(s).or_insert(0) += 1;
    }
    out
}

/// What a Spectrum screen's cells show, over the 768 inside the border.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Text {
    /// Cells showing a character of the ROM's font, in either colour of their two.
    pub rom: usize,
    /// Those, and the cells of a game's own font: a cell whose letter shape shows on another
    /// cell as well, when FONT_SHAPES shapes or more do.
    pub any: usize,
    /// Cells with two colours in them.
    pub filled: usize,
    /// Cells that stand in words, and the rows with one (pixels::Page).
    pub letters: usize,
    pub lines: usize,
}

/// Read a screen's text once for both counts: `rom_text`'s (`rom`, `filled`) and `font_text`'s
/// (`any`, `filled`), over the 768 attribute cells inside the border.
///
/// How much of a Spectrum screen is the ROM's own font: (cells showing one of its characters, in
/// either colour of their two, and cells with two colours in them), over the 768 attribute cells
/// inside the border. The same two numbers pixels::text_page gives, so the same rule
/// (takes::is_text) reads them.
///
/// How much of a Spectrum screen is words, in the ROM's font or the game's own: as rom_text,
/// with the cells of a game's own font counted as glyphs too. A font isn't known, but its
/// letters repeat: a cell whose letter shape (`letter`) shows on another cell as well counts,
/// when FONT_SHAPES shapes or more do (an alphabet, not a few tiles or pills over and over).
/// 666's tutorial page, in its own Cyrillic font, read 275 of 407 cells so and its bike ride 8
/// of 397; GLAZX's title, attribute graphics the generic glyph check read as text (228 of 355
/// cells), 3 (2026-12-16).
pub fn text(pixels: &[u32], width: usize, height: usize, font: &Font) -> Text {
    let cells: Vec<Cell> = grid(pixels, width, height).map(|c| cell(&c, font)).collect();
    let rom = cells.iter().filter(|c| c.rom).count();
    let repeated: Vec<usize> = shapes(&cells).into_values().filter(|&n| n >= 2).collect();
    let own = if repeated.len() >= FONT_SHAPES { repeated.iter().sum() } else { 0 };
    let words: Vec<usize> =
        cells.chunks(PAPER_W / 8).map(|row| crate::pixels::words_in(&row.iter().map(|c| c.ink).collect::<Vec<_>>())).collect();
    Text {
        rom,
        any: rom + own,
        filled: cells.iter().filter(|c| c.two).count(),
        letters: words.iter().sum(),
        lines: words.iter().filter(|&&n| n > 0).count(),
    }
}

/// What changed between two screens of one size, by attribute cell: (cells that changed
/// showing a letter on either screen, and the other cells that changed). A letter is a
/// character of the ROM's font, or a letter shape on a screen that shows a font of its own
/// (FONT_SHAPES shapes repeating), whether or not that shape repeats.
pub fn changed_words(a: &[u32], b: &[u32], width: usize, height: usize, font: &Font) -> (usize, usize) {
    let read = |px| -> (Vec<Cell>, bool) {
        let cells: Vec<Cell> = grid(px, width, height).map(|c| cell(&c, font)).collect();
        let own = shapes(&cells).values().filter(|&&n| n >= 2).count() >= FONT_SHAPES;
        (cells, own)
    };
    let ((ka, fa), (kb, fb)) = (read(a), read(b));
    let (mut words, mut other) = (0, 0);
    for (k, (x, y)) in grid(a, width, height).zip(grid(b, width, height)).enumerate() {
        if x == y {
            continue;
        }
        if [(ka[k], fa), (kb[k], fb)].iter().any(|(c, own)| c.rom || (c.shape.is_some() && *own)) {
            words += 1;
        } else {
            other += 1;
        }
    }
    (words, other)
}

/// The attribute cells, (row, column), where two screens of one size differ.
pub fn cells_apart(a: &[u32], b: &[u32], width: usize, height: usize) -> Vec<(usize, usize)> {
    let pairs = grid(a, width, height).zip(grid(b, width, height)).enumerate();
    pairs.filter(|(_, (x, y))| x != y).map(|(k, _)| (k / 32, k % 32)).collect()
}

/// What changed between two screens of one size, by attribute cell: (cells that changed standing in
/// a word on either, and the other cells that changed). A word is three letters or more side by side,
/// three of them different (pixels::words_in), so a player drawn as a letter is none.
pub fn words_apart(a: &[u32], b: &[u32], width: usize, height: usize, font: &Font) -> (usize, usize) {
    let inks = |px| grid(px, width, height).map(|c| cell(&c, font).ink).collect::<Vec<_>>();
    let (ka, kb) = (inks(a), inks(b));
    let (mut words, mut all) = (0, 0);
    let mut row: Vec<[Option<u64>; 2]> = Vec::new();
    for (k, (x, y)) in grid(a, width, height).zip(grid(b, width, height)).enumerate() {
        row.push(if x == y { [None; 2] } else { [ka[k], kb[k]] });
        all += usize::from(x != y);
        if row.len() == 32 {
            let of = |s: usize| crate::pixels::words_in(&row.iter().map(|c| c[s]).collect::<Vec<_>>());
            words += of(0).max(of(1));
            row.clear();
        }
    }
    (words, all - words.min(all))
}

/// The attribute cells of a screen that are a picture's: not its paper, and not words or the paper
/// of a line of them.
pub fn drawn(pixels: &[u32], width: usize, height: usize, font: &Font) -> usize {
    let squares: Vec<_> = grid(pixels, width, height).collect();
    let plain: Vec<Option<u32>> = squares.iter().map(|c| c.iter().all(|p| *p == c[0]).then_some(c[0])).collect();
    let mut papers: std::collections::BTreeMap<u32, usize> = Default::default();
    plain.iter().flatten().for_each(|&p| *papers.entry(p).or_default() += 1);
    let paper = papers.into_iter().max_by_key(|p| p.1).map(|p| p.0);
    let mut out = 0;
    for (row, plain) in squares.chunks(PAPER_W / 8).zip(plain.chunks(PAPER_W / 8)) {
        let words = crate::pixels::words_in(&row.iter().map(|c| cell(c, font).ink).collect::<Vec<_>>());
        out += plain.iter().filter(|p| p.is_none()).count().saturating_sub(words);
        if words == 0 {
            out += plain.iter().filter(|p| p.is_some() && **p != paper).count();
        }
    }
    out
}

/// The cursor BASIC waits with, from two frames sixteen apart (a FLASH cell's turn): its letter and
/// where it stands. K waits for a command at the foot of the screen; L, C, G
/// and E for an answer, with nothing after them on their line but a closing quote.
pub fn cursor(a: &[u32], b: &[u32], width: usize, height: usize) -> Option<(char, usize, usize)> {
    let text = read(a, width, height);
    let rows: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
    let (ga, gb): (Vec<_>, Vec<_>) = (grid(a, width, height).collect(), grid(b, width, height).collect());
    for (r, row) in rows.iter().enumerate().rev() {
        let end = row.len() - usize::from(row.last() == Some(&'"'));
        let Some(&c) = row[..end].last() else { continue };
        let k = r * 32 + end - 1;
        let (x, y) = (&ga[k], &gb[k]);
        let turned = x.iter().zip(y).all(|(p, q)| p != q);
        if turned && ("LCGE".contains(c) || c == 'K' && r >= 20) {
            return Some((c, r, end - 1));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_basic_error_under_a_game_is_a_crash() {
        assert!(crashed("SCORE 10\n2 Variable not found, 3200:1"));
        assert!(crashed("C Nonsense in BASIC, 440:2"));
        assert!(!crashed("0 OK, 30:1"));
        assert!(!crashed("1 PLAYER, 2 PLAYERS"));
    }

    #[test]
    fn basic_listing_and_typing_detect_non_default_paper_and_prompt() {
        let listing = "1 REM >TEST<\n10 BORDER 1\n20 PAPER 1: INK 7\n30 PRINT \"HI\"";
        assert!(basic_listing(listing));
        let blue_paper = vec![0x0000C6u32; 64];
        assert!(!basic_screen(&blue_paper, 40, 40));
        assert!(is_machine(&blue_paper, listing, 40, 40));
        assert!(!is_machine(&blue_paper, listing, 20, 40));

        let mut rows = vec![""; 22];
        rows.push("DIM deeddL");
        let typed = rows.join("\n");
        assert!(basic_typing(&typed));
        assert!(is_machine(&blue_paper, &typed, 10, 40));

        let scores = "1 PLAYER A 1000\n2 PLAYER B 900\n3 PLAYER C 800\n4 PLAYER D 700";
        assert!(!basic_listing(scores));
        assert!(!basic_typing(scores));
        assert!(!is_machine(&blue_paper, scores, 40, 40));
    }
}
