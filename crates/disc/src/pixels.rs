//! Frames as 0xRRGGBB pixels: conversion, the per-sample measures and signature, the
//! pixel rules (pages of text, border bars, known screens), the take id, PNG.
//!
//! Counts are exact integers, and the float arithmetic after them runs in a fixed order,
//! rounded as Python's `round()`: the numbers in reports and fixtures go back to the first
//! build, in Python, and stay comparable. A frame is `width * height` u32s, row by row.
//!
//! Speed (docs/rust.md, "Where pixels are touched"): a sample frame is converted once, at
//! the measures' step, into a buffer the `Sampler` keeps; one pass over the step-2 grid
//! gives `bg`, `detail` and `diff`, and the signature is read off the same grid (every
//! 4th pixel from 2 lies on it). Colours are counted in a bitset, runs of one colour
//! skipped a chunk at a time. Neighbour comparisons are plain loops over slices that the
//! compiler vectorises. Nothing is allocated per sample once the buffers have grown.

use flate2::write::ZlibEncoder;
use flate2::{Compression, Crc};
use sha2::{Digest, Sha256};

mod dither;

pub use crate::rotate::{decode_png, rotate, rotate_png};
pub use dither::{settled_signature, undither, DITHER};

use crate::json::round;
use retro::{Frame, PIXEL_0RGB1555, PIXEL_RGB565, PIXEL_XRGB8888};

/// The measures look at every second pixel each way.
pub const GRID: usize = 2;
/// A bg share at or over this is a blank screen.
pub const BLANK: f64 = 0.97;
/// The signature: every 4th pixel each way, from the 2nd (takes::SIG).
pub const SIG: usize = 4;
/// The consoles' and computers' character cell.
pub const TILE: usize = 8;
/// Pixels at each edge a page of text is judged without: borders, a status bar.
pub const TEXT_MARGIN: usize = 16;
pub const SCREEN_COLS: usize = 16;
pub const SCREEN_ROWS: usize = 12;
pub const SCREEN_BITS: u32 = 3;
/// Rows a colour has to cover in the border to count as a bar (bars).
pub const STRIPE: usize = 2;

// -- conversion ----------------------------------------------------------------------

/// How far apart the pixels the measures read are: 2 for a frame `halve` wide or wider
/// (a DOS game's 640 by 400 text mode, read as 320 by 200), else 1.
pub fn step(width: u32, halve: u32) -> usize {
    if halve > 0 && width >= halve {
        2
    } else {
        1
    }
}

#[inline(always)]
fn rgb565(p: u32) -> u32 {
    let (r, g, b) = (p >> 11, (p >> 5) & 0x3F, p & 0x1F);
    (((r << 3) | (r >> 2)) << 16) | (((g << 2) | (g >> 4)) << 8) | ((b << 3) | (b >> 2))
}

#[inline(always)]
fn rgb1555(p: u32) -> u32 {
    let (r, g, b) = ((p >> 10) & 0x1F, (p >> 5) & 0x1F, p & 0x1F);
    (((r << 3) | (r >> 2)) << 16) | (((g << 3) | (g >> 2)) << 8) | ((b << 3) | (b >> 2))
}

/// One row of a core's frame as 0xRRGGBB, every `every`-th pixel, appended to `out`.
fn convert_row(row: &[u8], format: u32, every: usize, out: &mut Vec<u32>) {
    match (format, every) {
        (PIXEL_XRGB8888, 1) => out.extend(row.as_chunks::<4>().0.iter().map(|&c| u32::from_ne_bytes(c) & 0xFF_FFFF)),
        (PIXEL_XRGB8888, _) => out.extend(row.as_chunks::<4>().0.iter().step_by(every).map(|&c| u32::from_ne_bytes(c) & 0xFF_FFFF)),
        (PIXEL_RGB565, 1) => out.extend(row.as_chunks::<2>().0.iter().map(|&c| rgb565(u16::from_ne_bytes(c) as u32))),
        (PIXEL_RGB565, _) => out.extend(row.as_chunks::<2>().0.iter().step_by(every).map(|&c| rgb565(u16::from_ne_bytes(c) as u32))),
        (_, 1) => out.extend(row.as_chunks::<2>().0.iter().map(|&c| rgb1555(u16::from_ne_bytes(c) as u32))),
        _ => out.extend(row.as_chunks::<2>().0.iter().step_by(every).map(|&c| rgb1555(u16::from_ne_bytes(c) as u32))),
    }
}

/// What the measures read of a core's frame: every `every`-th pixel each way of the
/// rectangle at (x0, y0), `width` by `height` of those pixels. A frame `halve` wide or
/// wider is read at every second pixel, whole; any other the system's `inner` size in
/// its middle (a Spectrum's screen inside its border), or whole when it has none or the
/// frame can't hold it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub x0: usize,
    pub y0: usize,
    pub width: usize,
    pub height: usize,
    pub every: usize,
}

impl View {
    pub fn of(width: u32, height: u32, halve: u32, inner: Option<(usize, usize)>) -> View {
        let (fw, fh) = (width as usize, height as usize);
        let every = step(width, halve);
        if every > 1 {
            return View { x0: 0, y0: 0, width: fw.div_ceil(every), height: fh.div_ceil(every), every };
        }
        match inner {
            Some((w, h)) if (fw, fh) != (w, h) && fw >= w && fh >= h => {
                View { x0: (fw - w) / 2, y0: (fh - h) / 2, width: w, height: h, every: 1 }
            }
            _ => View { x0: 0, y0: 0, width: fw, height: fh, every: 1 },
        }
    }

    /// The whole frame, every pixel.
    pub fn whole(width: u32, height: u32) -> View {
        View { x0: 0, y0: 0, width: width as usize, height: height as usize, every: 1 }
    }

    /// Whether this view is the frame as it is (no border cut off, no pixels skipped).
    pub fn is_whole(&self, frame_width: u32, frame_height: u32) -> bool {
        self.every == 1 && (self.width, self.height) == (frame_width as usize, frame_height as usize)
    }
}

/// `view` of a core's frame (any of libretro's three formats, any pitch) as 0xRRGGBB,
/// into `out` (cleared first, its memory kept).
pub fn convert(frame: &Frame, view: View, out: &mut Vec<u32>) -> Result<(), String> {
    let size = match frame.format {
        PIXEL_XRGB8888 => 4,
        PIXEL_RGB565 | PIXEL_0RGB1555 => 2,
        f => return Err(format!("unknown pixel format {f}")),
    };
    out.clear();
    out.reserve(view.width * view.height);
    // The last pixel a row reads, plus one: a short last row of a skipped pixel is fine.
    let span = if view.width == 0 { 0 } else { ((view.width - 1) * view.every + 1) * size };
    for y in 0..view.height {
        let at = (view.y0 + y * view.every) * frame.pitch + view.x0 * size;
        let row = frame.data.get(at..at + span).ok_or("a frame shorter than its size")?;
        convert_row(row, frame.format, view.every, out);
    }
    Ok(())
}

/// A core's frame (any of libretro's three formats, any pitch) as 0xRRGGBB ints; with `every`,
/// only every `every`-th pixel each way (a frame `every` times smaller).
pub fn to_rgb(frame: &Frame, every: usize) -> Result<Vec<u32>, String> {
    let view = View { x0: 0, y0: 0, width: (frame.width as usize).div_ceil(every), height: (frame.height as usize).div_ceil(every), every };
    let mut out = Vec::new();
    convert(frame, view, &mut out)?;
    Ok(out)
}

// -- counting colours ------------------------------------------------------------------

/// The distinct colours of a run of pixels: a bit for each of the 2^24 colours, cleared
/// after each count by the bits it set. Pixels go a chunk at a time, and a chunk all of
/// the colour last seen costs one vectorised comparison.
#[derive(Default)]
pub struct ColourSet {
    bits: Vec<u64>,
    touched: Vec<u32>,
    wide: Vec<u32>, // values past 24 bits (none come from a core), kept apart
}

const CHUNK: usize = 16;

impl ColourSet {
    #[inline(always)]
    fn insert(&mut self, p: u32) {
        if p > 0xFF_FFFF {
            if !self.wide.contains(&p) {
                self.wide.push(p);
            }
            return;
        }
        let (word, bit) = ((p >> 6) as usize, 1u64 << (p & 63));
        if self.bits[word] & bit == 0 {
            self.bits[word] |= bit;
            self.touched.push(p);
        }
    }

    fn fill(&mut self, px: &[u32]) {
        if self.bits.is_empty() {
            self.bits = vec![0; 1 << 18];
        }
        let mut last = u32::MAX;
        let (chunks, rest) = px.as_chunks::<CHUNK>();
        for chunk in chunks {
            if chunk.iter().fold(0, |acc, &p| acc | (p ^ last)) == 0 {
                continue;
            }
            for &p in chunk {
                if p != last {
                    last = p;
                    self.insert(p);
                }
            }
        }
        for &p in rest {
            if p != last {
                last = p;
                self.insert(p);
            }
        }
    }

    fn clear(&mut self) {
        for &p in &self.touched {
            self.bits[(p >> 6) as usize] = 0;
        }
        self.touched.clear();
        self.wide.clear();
    }

    /// How many distinct colours `px` holds (`len(set(px))`).
    pub fn count(&mut self, px: &[u32]) -> usize {
        self.fill(px);
        let n = self.touched.len() + self.wide.len();
        self.clear();
        n
    }

    /// The distinct colours of `px`, in no order.
    pub fn distinct(&mut self, px: &[u32]) -> Vec<u32> {
        self.fill(px);
        let mut out = self.touched.clone();
        out.extend_from_slice(&self.wide);
        self.clear();
        out
    }
}

#[inline(always)]
fn hash(k: u32, bits: u32) -> usize {
    (k.wrapping_mul(0x9E37_79B1) >> (32 - bits)) as usize
}

/// Colours and how often each shows, in the order first seen: Python's Counter, for its
/// most_common(1), whose tie goes to the colour seen first. Open addressing; cleared by
/// the slots it used.
pub struct Tally {
    keys: Vec<u32>,
    counts: Vec<u32>,
    seen: Vec<u32>, // slots, in the order their colours were first seen
    bits: u32,
}

impl Default for Tally {
    fn default() -> Self {
        Tally { keys: vec![0; 64], counts: vec![0; 64], seen: Vec::new(), bits: 6 }
    }
}

impl Tally {
    #[inline]
    pub fn add(&mut self, k: u32, n: u32) {
        let mask = self.keys.len() - 1;
        let mut s = hash(k, self.bits);
        loop {
            if self.counts[s] == 0 {
                self.keys[s] = k;
                self.counts[s] = n;
                self.seen.push(s as u32);
                if self.seen.len() * 2 > self.keys.len() {
                    self.grow();
                }
                return;
            }
            if self.keys[s] == k {
                self.counts[s] += n;
                return;
            }
            s = (s + 1) & mask;
        }
    }

    fn grow(&mut self) {
        let old: Vec<(u32, u32)> = self.seen.iter().map(|&s| (self.keys[s as usize], self.counts[s as usize])).collect();
        self.bits += 1;
        self.keys = vec![0; 1 << self.bits];
        self.counts = vec![0; 1 << self.bits];
        self.seen.clear();
        for (k, n) in old {
            self.add(k, n);
        }
    }

    /// Count every pixel of `px`, a run of one colour at a time.
    pub fn add_all(&mut self, px: &[u32]) {
        let Some(&first) = px.first() else { return };
        let (mut last, mut run) = (first, 0u32);
        let (chunks, rest) = px.as_chunks::<CHUNK>();
        for chunk in chunks {
            if chunk.iter().fold(0, |acc, &p| acc | (p ^ last)) == 0 {
                run += CHUNK as u32;
                continue;
            }
            for &p in chunk {
                if p == last {
                    run += 1;
                } else {
                    self.add(last, run);
                    (last, run) = (p, 1);
                }
            }
        }
        for &p in rest {
            if p == last {
                run += 1;
            } else {
                self.add(last, run);
                (last, run) = (p, 1);
            }
        }
        self.add(last, run);
    }

    /// The most common colour and its count; a tie goes to the colour seen first.
    pub fn most_common(&self) -> Option<(u32, usize)> {
        let mut best: Option<(u32, u32)> = None;
        for &s in &self.seen {
            let n = self.counts[s as usize];
            if best.is_none_or(|(_, b)| n > b) {
                best = Some((self.keys[s as usize], n));
            }
        }
        best.map(|(k, n)| (k, n as usize))
    }

    pub fn len(&self) -> usize {
        self.seen.len()
    }

    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }

    pub fn clear(&mut self) {
        for &s in &self.seen {
            self.counts[s as usize] = 0;
        }
        self.seen.clear();
    }
}

/// Colour to its number in signatures, numbered in the order a run first sees them
/// (Session.palette): kept for the whole run.
pub struct Palette {
    keys: Vec<u32>,
    numbers: Vec<u32>, // the number plus one; 0 is an empty slot
    len: u32,
    bits: u32,
    last: (u32, u32),
}

impl Default for Palette {
    fn default() -> Self {
        Palette { keys: vec![0; 64], numbers: vec![0; 64], len: 0, bits: 6, last: (u32::MAX, 0) }
    }
}

impl Palette {
    /// The number of colour `c`, given the next one if it is new.
    #[inline]
    pub fn number(&mut self, c: u32) -> u32 {
        if c == self.last.0 {
            return self.last.1;
        }
        let mask = self.keys.len() - 1;
        let mut s = hash(c, self.bits);
        loop {
            if self.numbers[s] == 0 {
                self.keys[s] = c;
                self.len += 1;
                self.numbers[s] = self.len;
                let n = self.len - 1;
                if self.len as usize * 2 > self.keys.len() {
                    self.grow();
                }
                self.last = (c, n);
                return n;
            }
            if self.keys[s] == c {
                let n = self.numbers[s] - 1;
                self.last = (c, n);
                return n;
            }
            s = (s + 1) & mask;
        }
    }

    fn grow(&mut self) {
        let old: Vec<(u32, u32)> = self.keys.iter().zip(&self.numbers).filter(|(_, &n)| n > 0).map(|(&k, &n)| (k, n)).collect();
        self.bits += 1;
        self.keys = vec![0; 1 << self.bits];
        self.numbers = vec![0; 1 << self.bits];
        let mask = self.keys.len() - 1;
        for (k, n) in old {
            let mut s = hash(k, self.bits);
            while self.numbers[s] != 0 {
                s = (s + 1) & mask;
            }
            self.keys[s] = k;
            self.numbers[s] = n;
        }
    }

    /// How many colours have a number.
    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

// -- Game Boy greys ------------------------------------------------------------------

/// libretro-thumbnails' four greys.
pub const LIBRETRO_GREYS: [u32; 4] = [0xFFFFFF, 0xAAAAAA, 0x555555, 0x000000];

/// An original Game Boy screen in the core's greys (gambatte gives fffbff, a5a2a5,
/// 525152, 000000) snapped to libretro-thumbnails' four. Left alone unless every colour
/// is within `tolerance` of one of the four on every channel.
pub fn snap_greys(mut pixels: Vec<u32>, tolerance: i32) -> Vec<u32> {
    let colours = ColourSet::default().distinct(&pixels);
    let mut mapping: Vec<(u32, u32)> = Vec::with_capacity(colours.len());
    for c in colours {
        let near = |g: u32| [16, 8, 0].iter().all(|s| (((c >> s) & 0xFF) as i32 - ((g >> s) & 0xFF) as i32).abs() <= tolerance);
        match LIBRETRO_GREYS.iter().find(|&&g| near(g)) {
            Some(&g) => mapping.push((c, g)),
            None => return pixels,
        }
    }
    if mapping.iter().all(|(c, g)| c == g) {
        return pixels;
    }
    let mut last = (u32::MAX, 0);
    for p in pixels.iter_mut() {
        if *p != last.0 {
            last = (*p, mapping.iter().find(|(c, _)| c == p).expect("every colour mapped").1);
        }
        *p = last.1;
    }
    pixels
}

// -- measures ------------------------------------------------------------------------

/// The size (width, height) in the middle of a frame: a Spectrum's screen inside its
/// border. The frame as it is with no size, or one it can't hold.
pub fn inner(pixels: &[u32], width: usize, height: usize, size: Option<(usize, usize)>) -> (Vec<u32>, usize, usize) {
    let Some((w, h)) = size else { return (pixels.to_vec(), width, height) };
    if (width, height) == (w, h) || width < w || height < h {
        return (pixels.to_vec(), width, height);
    }
    let (x0, y0) = ((width - w) / 2, (height - h) / 2);
    let mut out = Vec::with_capacity(w * h);
    for y in y0..y0 + h {
        out.extend_from_slice(&pixels[y * width + x0..y * width + x0 + w]);
    }
    (out, w, h)
}

/// Every GRID-th pixel each way, row by row: what the measures compare, and what a
/// sample keeps for the next one's diff.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<u32>,
}

impl Grid {
    pub fn row(&self, y: usize) -> &[u32] {
        &self.cells[y * self.width..(y + 1) * self.width]
    }

    /// Every `step`-th pixel each way of `pixels`, into this grid's memory.
    pub fn fill(&mut self, pixels: &[u32], width: usize, height: usize, step: usize) {
        self.width = width.div_ceil(step);
        self.height = height.div_ceil(step);
        self.cells.clear();
        self.cells.reserve(self.width * self.height);
        for y in (0..height).step_by(step) {
            let row = &pixels[y * width..(y + 1) * width];
            if step == 2 {
                // Pairs, the first of each: a shuffle the compiler vectorises.
                let (pairs, rest) = row.as_chunks::<2>();
                self.cells.extend(pairs.iter().map(|p| p[0]));
                self.cells.extend_from_slice(rest);
            } else {
                self.cells.extend(row.iter().step_by(step));
            }
        }
    }

    /// Python's list of rows, for tests and fixtures.
    pub fn rows(&self) -> Vec<Vec<u32>> {
        (0..self.height).map(|y| self.row(y).to_vec()).collect()
    }
}

/// Every `step`-th pixel each way.
pub fn grid(pixels: &[u32], width: usize, height: usize, step: usize) -> Grid {
    let mut g = Grid::default();
    g.fill(pixels, width, height, step);
    g
}

/// One sample's measures (design section 6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures {
    pub bg: f64,
    pub detail: f64,
    pub colours: usize,
    pub diff: f64,
}

/// How many places two slices differ, over the shorter's length; vectorised.
#[inline]
pub fn ne_count(a: &[u32], b: &[u32]) -> usize {
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    let mut total = 0usize;
    for (ca, cb) in a.chunks(4096).zip(b.chunks(4096)) {
        total += ca.iter().zip(cb).map(|(x, y)| (x != y) as u32).sum::<u32>() as usize;
    }
    total
}

/// The measures of a frame's pixels: reused memory for its conversion, its colours and
/// its grid's counts. One a run (or a line of the pickers' runs).
#[derive(Default)]
pub struct Sampler {
    /// The pixels the last `read` converted, `width` by `height`.
    pub px: Vec<u32>,
    pub width: usize,
    pub height: usize,
    colours: ColourSet,
    tally: Tally,
}

impl Sampler {
    /// Convert what `view` reads of a core's frame into `px`.
    pub fn read(&mut self, frame: &Frame, view: View) -> Result<(), String> {
        convert(frame, view, &mut self.px)?;
        (self.width, self.height) = (view.width, view.height);
        Ok(())
    }

    /// The measures of the pixels last read, this sample's grid written into `grid`.
    pub fn measure(&mut self, previous: Option<&Grid>, cell: usize, grid: &mut Grid) -> Measures {
        let (px, w, h) = (&self.px[..], self.width, self.height);
        measure_with(px, w, h, previous, cell, grid, &mut self.colours, &mut self.tally)
    }

    /// The measures of any pixels, through this sampler's memory.
    pub fn measure_pixels(
        &mut self,
        px: &[u32],
        width: usize,
        height: usize,
        previous: Option<&Grid>,
        cell: usize,
        grid: &mut Grid,
    ) -> Measures {
        measure_with(px, width, height, previous, cell, grid, &mut self.colours, &mut self.tally)
    }

    /// How many distinct colours `px` holds.
    pub fn colours(&mut self, px: &[u32]) -> usize {
        self.colours.count(px)
    }

    /// The pixel rules' tally, for text_page_with.
    pub fn tally(&mut self) -> &mut Tally {
        &mut self.tally
    }
}

#[allow(clippy::too_many_arguments)]
fn measure_with(
    px: &[u32],
    width: usize,
    height: usize,
    previous: Option<&Grid>,
    cell: usize,
    g: &mut Grid,
    colours: &mut ColourSet,
    tally: &mut Tally,
) -> Measures {
    g.fill(px, width, height, GRID);
    let (gw, gh) = (g.width, g.height);
    let cells = g.cells.len();
    tally.clear();
    tally.add_all(&g.cells);
    let top = tally.most_common();
    tally.clear();
    let mut bg = match top {
        Some((_, n)) if cells > 0 => n as f64 / cells as f64,
        _ => 1.0,
    };
    if cell > 0 && cells > 0 {
        bg = empty_cells(g, top.map_or(0, |t| t.0), (cell / GRID).max(1));
    }
    // Neighbours across: every pair of the flat grid, less the pairs that wrap a row.
    let (mut pairs, mut differ) = (0usize, 0usize);
    if cells > 0 {
        pairs = gh * (gw - 1) + (gh - 1) * gw;
        differ = ne_count(&g.cells[..cells - 1], &g.cells[1..]);
        for y in 1..gh {
            differ -= (g.cells[y * gw - 1] != g.cells[y * gw]) as usize;
        }
        differ += ne_count(&g.cells[..cells - gw], &g.cells[gw..]);
    }
    let diff = match previous {
        Some(p) if p.height == gh => {
            let changed = if p.width == gw { ne_count(&g.cells, &p.cells) } else { (0..gh).map(|y| ne_count(g.row(y), p.row(y))).sum() };
            changed as f64 / cells as f64
        }
        _ => 1.0,
    };
    Measures {
        bg: round(bg, 4),
        detail: if pairs > 0 { round(differ as f64 / pairs as f64, 4) } else { 0.0 },
        colours: colours.count(px),
        diff: round(diff, 4),
    }
}

/// The per-sample measures (design section 6) and this sample's grid, for the next diff.
///
/// bg: share of the grid in its most common colour (BLANK and up is blank); with `cell`,
///   the share of the cell-by-cell squares holding nothing but that colour (empty_cells).
/// detail: share of neighbouring grid cells, across and down, that differ.
/// colours: distinct colours in the whole frame.
/// diff: share of grid cells that changed since `previous` (1.0 with none).
pub fn measures(pixels: &[u32], width: usize, height: usize, previous: Option<&Grid>, cell: usize) -> (Measures, Grid) {
    let mut g = Grid::default();
    let m = measure_with(pixels, width, height, previous, cell, &mut g, &mut ColourSet::default(), &mut Tally::default());
    (m, g)
}

/// The share of the k by k squares of grid `g` that hold only the colour `top`. A
/// Spectrum's menu of a few words on black is 2% ink by pixels, blank by BLANK, and 8 to
/// 12% of its 8 by 8 attribute cells.
pub fn empty_cells(g: &Grid, top: u32, k: usize) -> f64 {
    let (rows, cols) = (g.height / k, if g.height > 0 { g.width / k } else { 0 });
    if rows == 0 || cols == 0 {
        return 1.0;
    }
    let mut band = vec![false; cols * k];
    let mut empty = 0usize;
    for cy in 0..rows {
        band.iter_mut().for_each(|b| *b = false);
        for y in cy * k..(cy + 1) * k {
            for (b, &v) in band.iter_mut().zip(g.row(y)) {
                *b |= v != top;
            }
        }
        empty += band.chunks_exact(k).filter(|c| !c.iter().any(|&b| b)).count();
    }
    empty as f64 / (rows * cols) as f64
}

/// The signature off a sample's grid: its every second cell each way from the second,
/// which is every SIG-th pixel from SIG / 2 (takes::signature), into `out`.
pub fn grid_signature(g: &Grid, palette: &mut Palette, out: &mut Vec<u32>) {
    out.clear();
    for y in (1..g.height).step_by(2) {
        out.extend(g.row(y).iter().skip(1).step_by(2).map(|&c| palette.number(c)));
    }
}

/// The colour at every `step`-th pixel each way, from half a step in, row by row, each as
/// its number in `palette` (takes::signature).
pub fn signature(pixels: &[u32], width: usize, height: usize, palette: &mut Palette, step: usize) -> Vec<u32> {
    let half = step / 2;
    let mut out = Vec::with_capacity(height.div_ceil(step) * width.div_ceil(step));
    for y in (half..height).step_by(step) {
        out.extend(pixels[y * width..(y + 1) * width].iter().skip(half).step_by(step).map(|&c| palette.number(c)));
    }
    out
}

// -- identity --------------------------------------------------------------------------

/// Pixels as packed R, G, B bytes.
pub fn rgb_bytes(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 3);
    for p in pixels {
        out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
    }
    out
}

/// A take's id: the first 16 hex digits of the sha256 of its width and height (two big-endian
/// 32-bit ints) and its RGB pixels. It doesn't depend on the PNG encoder, the recipe or the
/// rank, so the same picture has the same id anywhere.
pub fn take_id(width: u32, height: u32, pixels: &[u32]) -> String {
    let mut h = Sha256::new();
    h.update(width.to_be_bytes());
    h.update(height.to_be_bytes());
    let mut buf = [0u8; 3 * 1024];
    for chunk in pixels.chunks(1024) {
        for (b, p) in buf.as_chunks_mut::<3>().0.iter_mut().zip(chunk) {
            b.copy_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
        }
        h.update(&buf[..chunk.len() * 3]);
    }
    hex(&h.finalize())[..16].to_string()
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 15) as usize] as char);
    }
    s
}

/// The line every frame carries in its PNG (design section 10).
pub fn credit(system: &str, sha1: &str) -> String {
    format!("Captured by Picture Disc from a verified dump, {system} sha1:{sha1}. The game belongs to its publisher.")
}

// -- PNG -------------------------------------------------------------------------------

pub(crate) fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = Crc::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.sum().to_be_bytes());
}

/// The sorted distinct colours of `pixels`, or None past `limit` of them.
fn palette_of(pixels: &[u32], limit: usize) -> Option<Vec<u32>> {
    let mut out: Vec<u32> = Vec::new();
    let mut last = u32::MAX;
    for &p in pixels {
        if p == last {
            continue;
        }
        last = p;
        if let Err(at) = out.binary_search(&p) {
            if out.len() == limit {
                return None;
            }
            out.insert(at, p);
        }
    }
    Some(out)
}

/// A PNG written with zlib alone, indexed at 1, 2, 4 or 8
/// bits when the frame has 256 colours or fewer, else 8-bit RGB; `comment` in a tEXt
/// chunk with the keyword Comment. zlib level 9 through the system's zlib (flate2's zlib
/// backend): miniz_oxide writes other bytes.
pub fn png(width: u32, height: u32, pixels: &[u32], comment: Option<&str>) -> Result<Vec<u8>, String> {
    let (w, h) = (width as usize, height as usize);
    if pixels.len() != w * h {
        return Err("pixel count doesn't match the size".into());
    }
    let mut raw = Vec::new();
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    let mut extra = Vec::new();
    if let Some(palette) = palette_of(pixels, 256) {
        let depth = match palette.len() {
            0..=2 => 1,
            3..=4 => 2,
            5..=16 => 4,
            _ => 8,
        };
        let per = 8 / depth;
        raw.reserve(h * (1 + w.div_ceil(per)));
        let mut last = (u32::MAX, 0u8);
        let mut index = |p: u32| {
            if p != last.0 {
                last = (p, palette.binary_search(&p).expect("in the palette") as u8);
            }
            last.1
        };
        for y in 0..h {
            raw.push(0);
            let row = &pixels[y * w..(y + 1) * w];
            if depth == 8 {
                raw.extend(row.iter().map(|&p| index(p)));
                continue;
            }
            for group in row.chunks(per) {
                let mut byte = 0u8;
                for (i, &p) in group.iter().enumerate() {
                    byte |= index(p) << (8 - depth * (i + 1));
                }
                raw.push(byte);
            }
        }
        header.extend_from_slice(&[depth as u8, 3, 0, 0, 0]);
        chunk(&mut extra, b"PLTE", &rgb_bytes(&palette));
    } else {
        raw.reserve(h * (1 + 3 * w));
        for row in pixels.chunks(w.max(1)).take(h) {
            raw.push(0);
            for p in row {
                raw.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
            }
        }
        header.extend_from_slice(&[8, 2, 0, 0, 0]);
    }
    if let Some(c) = comment.filter(|c| !c.is_empty()) {
        let mut text = b"Comment\0".to_vec();
        for ch in c.chars() {
            text.push(u8::try_from(ch as u32).map_err(|_| "a comment outside latin-1")?);
        }
        chunk(&mut extra, b"tEXt", &text);
    }
    let mut z = ZlibEncoder::new(Vec::new(), Compression::new(9));
    std::io::Write::write_all(&mut z, &raw).map_err(|e| e.to_string())?;
    let idat = z.finish().map_err(|e| e.to_string())?;
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    out.extend_from_slice(&extra);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", b"");
    Ok(out)
}

// -- aspect scaling --------------------------------------------------------------------------

const MIN_SCALED_WIDTH: u32 = 640;

/// Target dimensions for scaling a native `width` x `height` frame to `aspect` (display width /
/// display height). Returns `(width, height)` unchanged when `aspect` is unset, out of bounds, or
/// within 2% of native square-pixel ratio. Never shrinks either axis, and snaps small widths up to
/// an integer multiple reaching at least 640 px so horizontal pixels stay crisp.
pub fn aspect_size(width: u32, height: u32, aspect: f32) -> (u32, u32) {
    if width == 0 || height == 0 || !aspect.is_finite() || !(0.25..=4.0).contains(&aspect) {
        return (width, height);
    }
    let ar = f64::from(aspect);
    let native = f64::from(width) / f64::from(height);
    if (ar / native - 1.0).abs() < 0.02 {
        return (width, height);
    }
    let (mut dw, mut dh) = if ar < native {
        (width, (f64::from(width) / ar).round().max(f64::from(height)) as u32)
    } else {
        ((f64::from(height) * ar).round().max(f64::from(width)) as u32, height)
    };
    if dw < MIN_SCALED_WIDTH {
        let k = MIN_SCALED_WIDTH.div_ceil(width);
        let kw = width.saturating_mul(k);
        let kh = (f64::from(kw) / ar).round() as u32;
        if kh >= height {
            (dw, dh) = (kw, kh);
        }
    }
    (dw, dh)
}

/// For each output index `d` in `0..dst` (with `dst >= src`), the one or two source indices it
/// covers and their exact integer weights summing to `src`.
fn box_spans(src: usize, dst: usize) -> Vec<(usize, usize, u64, u64)> {
    (0..dst)
        .map(|d| {
            let x0 = d * src;
            let x1 = x0 + src;
            let s0 = x0 / dst;
            let s1 = (x1 - 1) / dst;
            if s0 == s1 {
                (s0, s0, src as u64, 0)
            } else {
                let b = s1 * dst;
                (s0, s1, (b - x0) as u64, (x1 - b) as u64)
            }
        })
        .collect()
}

fn blend_rgb(a: u32, b: u32, w0: u64, w1: u64, total: u64) -> u32 {
    if w1 == 0 || a == b {
        return a;
    }
    let half = total / 2;
    let ch = |shift: u32| -> u32 {
        let c0 = u64::from((a >> shift) & 0xFF);
        let c1 = u64::from((b >> shift) & 0xFF);
        ((c0 * w0 + c1 * w1 + half) / total) as u32
    };
    (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

/// Scale `pixels` (`width` x `height` 0xRRGGBB) to CRT display aspect ratio `aspect` using
/// separable exact integer area-coverage (box) upscaling. Returns `(width, height, pixels)`
/// unchanged when `aspect_size` matches native dimensions.
pub fn scale_aspect(width: u32, height: u32, pixels: Vec<u32>, aspect: f32) -> (u32, u32, Vec<u32>) {
    let (dw, dh) = aspect_size(width, height, aspect);
    if (dw, dh) == (width, height) {
        return (width, height, pixels);
    }
    let (sw, sh, dw_u, dh_u) = (width as usize, height as usize, dw as usize, dh as usize);
    let horiz = if dw_u != sw {
        let spans = box_spans(sw, dw_u);
        let total = sw as u64;
        let mut out = vec![0u32; dw_u * sh];
        for y in 0..sh {
            let src = &pixels[y * sw..(y + 1) * sw];
            let dst = &mut out[y * dw_u..(y + 1) * dw_u];
            for (d, &(s0, s1, w0, w1)) in dst.iter_mut().zip(&spans) {
                *d = blend_rgb(src[s0], src[s1], w0, w1, total);
            }
        }
        out
    } else {
        pixels
    };
    let out = if dh_u != sh {
        let spans = box_spans(sh, dh_u);
        let total = sh as u64;
        let mut out = vec![0u32; dw_u * dh_u];
        for (dy, &(s0, s1, w0, w1)) in spans.iter().enumerate() {
            let row0 = &horiz[s0 * dw_u..(s0 + 1) * dw_u];
            let row1 = &horiz[s1 * dw_u..(s1 + 1) * dw_u];
            let dst = &mut out[dy * dw_u..(dy + 1) * dw_u];
            if w1 == 0 {
                dst.copy_from_slice(row0);
            } else {
                for (d, (&a, &b)) in dst.iter_mut().zip(row0.iter().zip(row1)) {
                    *d = blend_rgb(a, b, w0, w1, total);
                }
            }
        }
        out
    } else {
        horiz
    };
    (dw, dh, out)
}

// -- pixel rules: pages of text and known screens --------------------------------------------

/// How much of a screen is font glyphs, without knowing the font: (glyph cells, cells
/// with anything on them), over 8 by 8 cells. A glyph cell holds the screen's most common
/// colour and one other, the other covering 4 to 40 of its 64 pixels: a letter.
///
/// The cells start where the text does: the row and column, of the eight, with the least
/// on them is the gap between letters. Cells within TEXT_MARGIN of an edge aren't counted.
pub fn text_page(pixels: &[u32], width: usize, height: usize) -> (usize, usize) {
    text_page_with(pixels, width, height, &mut Tally::default())
}

/// text_page through a reused tally.
pub fn text_page_with(pixels: &[u32], width: usize, height: usize, tally: &mut Tally) -> (usize, usize) {
    let page = page(pixels, width, height, tally);
    (page.glyphs, page.filled)
}

/// What a screen's 8 by 8 cells show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// Cells one colour's ink fills as a font's glyph would.
    pub glyphs: usize,
    /// Cells with anything in them.
    pub filled: usize,
    /// Cells that stand in words: WORD or more letter shapes side by side, WORD of them
    /// different. A tile repeated along a row is a glyph by its ink, never a word.
    pub letters: usize,
    /// Rows of cells with a word in them.
    pub lines: usize,
}

/// A word's least cells, and its least different ones.
const WORD: usize = 3;

/// The cells of one row that stand in words, from each cell's letter shape (None for a cell
/// that isn't one).
pub fn words_in(row: &[Option<u64>]) -> usize {
    row.split(Option::is_none)
        .filter(|run| {
            let mut seen: Vec<&Option<u64>> = run.iter().collect();
            seen.sort_unstable();
            seen.dedup();
            seen.len() >= WORD
        })
        .map(<[_]>::len)
        .sum()
}

/// text_page's two counts, and how much of the screen stands in words.
pub fn page(pixels: &[u32], width: usize, height: usize, tally: &mut Tally) -> Page {
    tally.clear();
    tally.add_all(pixels);
    let bg = tally.most_common().map_or(0, |t| t.0);
    tally.clear();
    let (mut rows, mut cols) = ([0usize; TILE], [0usize; TILE]);
    for y in 0..height {
        let line = &pixels[y * width..(y + 1) * width];
        let mut acc = [0u32; TILE];
        let (parts, rest) = line.as_chunks::<TILE>();
        for part in parts {
            for (a, &c) in acc.iter_mut().zip(part) {
                *a += (c != bg) as u32;
            }
        }
        for (a, &c) in acc.iter_mut().zip(rest) {
            *a += (c != bg) as u32;
        }
        let mut on = 0usize;
        for (col, a) in cols.iter_mut().zip(acc) {
            *col += a as usize;
            on += a as usize;
        }
        rows[y % TILE] += on;
    }
    let least = |v: &[usize; TILE]| (0..TILE).min_by_key(|&i| v[i]).expect("eight");
    let oy = (least(&rows) + 1) % TILE;
    let ox = (least(&cols) + 1) % TILE;
    let first_y = oy + (TEXT_MARGIN - oy).div_ceil(TILE) * TILE;
    let first_x = ox + (TEXT_MARGIN - ox).div_ceil(TILE) * TILE;
    let mut out = Page::default();
    let mut row: Vec<Option<u64>> = Vec::new();
    let mut ty = first_y;
    while ty + TEXT_MARGIN + TILE <= height {
        let mut tx = first_x;
        row.clear();
        while tx + TEXT_MARGIN + TILE <= width {
            let (mut mask, mut other, mut many) = (0u64, None, false);
            for y in ty..ty + TILE {
                for &c in &pixels[y * width + tx..y * width + tx + TILE] {
                    mask = mask << 1 | u64::from(c != bg);
                    if c != bg {
                        match other {
                            None => other = Some(c),
                            Some(o) if o != c => many = true,
                            _ => {}
                        }
                    }
                }
            }
            if mask != 0 {
                out.filled += 1;
                if !many && (4..=40).contains(&mask.count_ones()) {
                    out.glyphs += 1;
                }
            }
            row.push((!many && crate::zx::letter(mask)).then_some(mask));
            tx += TILE;
        }
        let words = words_in(&row);
        out.letters += words;
        out.lines += usize::from(words > 0);
        ty += TILE;
    }
    out
}

/// How many colours stripe the border: the colours that fill STRIPE rows or more of the `side`
/// pixels at each edge, each such row one colour across both. A game keeps its border one
/// colour, or two with a split for its panel; a crack intro rolls raster bars through it, a line
/// of colour every few rows. Rows a sprite or a mid-line change cuts across aren't counted. 0
/// with no border to look at.
pub fn bars(pixels: &[u32], width: usize, height: usize, side: usize) -> usize {
    if side == 0 || 2 * side >= width {
        return 0;
    }
    let mut rows: Vec<(u32, usize)> = Vec::new();
    for y in 0..height {
        let left = &pixels[y * width..y * width + side];
        let right = &pixels[(y + 1) * width - side..(y + 1) * width];
        let c = left[0];
        if left.iter().all(|&p| p == c) && right.iter().all(|&p| p == c) {
            match rows.iter_mut().find(|(k, _)| *k == c) {
                Some(e) => e.1 += 1,
                None => rows.push((c, 1)),
            }
        }
    }
    rows.iter().filter(|(_, n)| *n >= STRIPE).count()
}

/// A screen's coarse signature, for known bad screens (a machine's READY prompt, a core's boot
/// logo): the frame shrunk to a 16 by 12 grid of mean colours, three bits a channel, as 576
/// octal digits (red, green, blue of each cell, row by row). Kept whole rather than hashed, so a
/// match can allow a few cells to differ: a blinking cursor moves its cell's mean across a step
/// more often than not.
pub fn screen(pixels: &[u32], width: usize, height: usize) -> String {
    let mut out = String::with_capacity(3 * SCREEN_COLS * SCREEN_ROWS);
    let shift = 8 - SCREEN_BITS;
    for gy in 0..SCREEN_ROWS {
        let (y0, y1) = (gy * height / SCREEN_ROWS, (gy + 1) * height / SCREEN_ROWS);
        for gx in 0..SCREEN_COLS {
            let (x0, x1) = (gx * width / SCREEN_COLS, (gx + 1) * width / SCREEN_COLS);
            let (mut r, mut g, mut b) = (0u64, 0u64, 0u64);
            for y in y0..y1 {
                for &c in &pixels[y * width + x0..y * width + x1] {
                    r += (c >> 16) as u64;
                    g += ((c >> 8) & 0xFF) as u64;
                    b += (c & 0xFF) as u64;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            if n == 0 {
                out.push_str("000");
                continue;
            }
            for v in [r, g, b] {
                out.push(char::from_digit(((v / n) >> shift) as u32, 10).unwrap_or('?'));
            }
        }
    }
    out
}

/// How many of two coarse signatures' cells differ (all of them when the sizes don't match).
pub fn screens_apart(a: &str, b: &str) -> usize {
    let cells = SCREEN_COLS * SCREEN_ROWS;
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != 3 * cells || b.len() != 3 * cells {
        return cells;
    }
    a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0).filter(|(x, y)| x != y).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame16(format: u32, rows: &[&[u16]], pad: usize) -> (Vec<u8>, u32, u32, usize) {
        let mut data = Vec::new();
        for r in rows {
            for p in *r {
                data.extend_from_slice(&p.to_ne_bytes());
            }
            data.extend(std::iter::repeat_n(0xEE, pad));
        }
        let _ = format;
        (data, rows[0].len() as u32, rows.len() as u32, rows[0].len() * 2 + pad)
    }

    #[test]
    fn test_xrgb8888_ignores_the_x_byte_and_the_pitch() {
        let mut data = Vec::new();
        for r in [[0xFF123456u32, 0x00ABCDEF], [0x7F000000, 0x00FFFFFF]] {
            for p in r {
                data.extend_from_slice(&p.to_ne_bytes());
            }
            data.extend([0x99; 8]);
        }
        let f = Frame { width: 2, height: 2, pitch: 16, format: PIXEL_XRGB8888, aspect: 0.0, data: &data };
        assert_eq!(to_rgb(&f, 1).unwrap(), vec![0x123456, 0xABCDEF, 0x000000, 0xFFFFFF]);
    }

    #[test]
    fn test_rgb565() {
        let (data, w, h, pitch) = frame16(PIXEL_RGB565, &[&[0xFFFF, 0xF800, 0x07E0, 0x001F, 0x0000]], 2);
        let f = Frame { width: w, height: h, pitch, format: PIXEL_RGB565, aspect: 0.0, data: &data };
        assert_eq!(to_rgb(&f, 1).unwrap(), vec![0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x000000]);
    }

    #[test]
    fn test_0rgb1555() {
        let (data, w, h, pitch) = frame16(PIXEL_0RGB1555, &[&[0x7FFF, 0x7C00, 0x03E0, 0x001F, 0x4210]], 0);
        let f = Frame { width: w, height: h, pitch, format: PIXEL_0RGB1555, aspect: 0.0, data: &data };
        assert_eq!(to_rgb(&f, 1).unwrap(), vec![0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x848484]);
    }

    #[test]
    fn test_unknown_format() {
        let data = [0u8; 4];
        assert!(to_rgb(&Frame { width: 1, height: 1, pitch: 4, format: 7, aspect: 0.0, data: &data }, 1).is_err());
    }

    #[test]
    fn every_other_pixel_of_an_odd_width() {
        // A frame 5 wide read at every second pixel: columns 0, 2, 4 of rows 0 and 2.
        let px: Vec<u16> = (0..15).collect();
        let data: Vec<u8> = px.iter().flat_map(|p| p.to_ne_bytes()).collect();
        let f = Frame { width: 5, height: 3, pitch: 10, format: PIXEL_RGB565, aspect: 0.0, data: &data };
        let want: Vec<u32> = [0u32, 2, 4, 10, 12, 14].iter().map(|&p| rgb565(p)).collect();
        assert_eq!(to_rgb(&f, 2).unwrap(), want);
        let view = View::of(5, 3, 4, None);
        assert_eq!(view, View { x0: 0, y0: 0, width: 3, height: 2, every: 2 });
    }

    #[test]
    fn a_view_inside_the_border() {
        let px: Vec<u32> = (0..48).collect();
        let data: Vec<u8> = px.iter().flat_map(|p| p.to_ne_bytes()).collect();
        let f = Frame { width: 8, height: 6, pitch: 32, format: PIXEL_XRGB8888, aspect: 0.0, data: &data };
        let view = View::of(8, 6, 0, Some((4, 2)));
        let mut s = Sampler::default();
        s.read(&f, view).unwrap();
        assert_eq!(inner(&px, 8, 6, Some((4, 2))), (s.px.clone(), 4, 2));
        assert_eq!(View::of(8, 6, 0, Some((10, 2))), View::whole(8, 6));
    }

    #[test]
    fn test_gambatte_greys_snap_to_libretros() {
        let gb = vec![0xFFFBFF, 0xA5A2A5, 0x525152, 0x000000];
        assert_eq!(snap_greys(gb, 8), vec![0xFFFFFF, 0xAAAAAA, 0x555555, 0x000000]);
    }

    #[test]
    fn test_colour_screens_are_left_alone() {
        let px = vec![0xFFFBFF, 0xA5A2A5, 0x3366CC];
        assert_eq!(snap_greys(px.clone(), 8), px);
    }

    #[test]
    fn test_gbc_white_is_not_a_grey() {
        let px = vec![0xF7F3F7, 0x000000];
        assert_eq!(snap_greys(px.clone(), 8), px);
    }

    #[test]
    fn test_blank() {
        let (m, g) = measures(&[0x112233; 16 * 8], 16, 8, None, 0);
        assert_eq!(m, Measures { bg: 1.0, detail: 0.0, colours: 1, diff: 1.0 });
        assert_eq!((g.height, g.width), (4, 8));
    }

    #[test]
    fn test_detail_and_colours() {
        let (w, h) = (8, 4);
        let mut px: Vec<u32> = (0..w * h).map(|i| if (i % w / 2) % 2 == 1 { 0xFFFFFF } else { 0 }).collect();
        px[1] = 0x123456;
        let (m, _) = measures(&px, w, h, None, 0);
        let (across, down) = (2.0 * 3.0, 4.0);
        assert_eq!(m.detail, round(across / (across + down), 4));
        assert_eq!(m.bg, 0.5);
        assert_eq!(m.colours, 3);
    }

    #[test]
    fn test_blank_by_cells() {
        let (w, h) = (64, 32);
        let mut px = vec![0u32; w * h];
        px[2 * w + 2] = 0xFFFFFF;
        px[18 * w + 42] = 0xFFFFFF;
        assert_eq!(measures(&px, w, h, None, 0).0.bg, round(1.0 - 2.0 / 512.0, 4));
        assert_eq!(measures(&px, w, h, None, 8).0.bg, round(30.0 / 32.0, 4));
        assert_eq!(measures(&vec![0; w * h], w, h, None, 8).0.bg, 1.0);
    }

    #[test]
    fn test_diff_against_the_previous_sample() {
        let a = vec![0u32; 64];
        let (_, ga) = measures(&a, 8, 8, None, 0);
        let mut b = a.clone();
        b[0] = 0xFFFFFF;
        b[2] = 0xFFFFFF;
        b[1] = 0xFFFFFF;
        assert_eq!(measures(&b, 8, 8, Some(&ga), 0).0.diff, round(2.0 / 16.0, 4));
        assert_eq!(measures(&a, 8, 8, Some(&ga), 0).0.diff, 0.0);
    }

    #[test]
    fn measures_of_a_split_screen() {
        let px: Vec<u32> = (0..32).map(|i| if i % 8 < 4 { 0 } else { 0xFFFFFF }).collect();
        let (m, g) = measures(&px, 8, 4, None, 0);
        assert_eq!((m.bg, m.colours, m.diff), (0.5, 2, 1.0));
        assert_eq!(m.detail, 0.2);
        let (m2, _) = measures(&px, 8, 4, Some(&g), 0);
        assert_eq!(m2.diff, 0.0);
    }

    #[test]
    fn a_diff_across_grids_of_other_widths_reads_their_common_columns() {
        // A grid as tall but narrower compares its own columns.
        let (_, wide) = measures(&[7u32; 12 * 4], 12, 4, None, 0);
        let mut px = vec![7u32; 8 * 4];
        px[0] = 1;
        assert_eq!(measures(&px, 8, 4, Some(&wide), 0).0.diff, round(1.0 / 8.0, 4));
        let (_, short) = measures(&[7u32; 8 * 2], 8, 2, None, 0);
        assert_eq!(measures(&px, 8, 4, Some(&short), 0).0.diff, 1.0);
    }

    #[test]
    fn the_grid_signature_is_every_fourth_pixel_from_the_second() {
        for (w, h) in [(13, 9), (16, 12), (17, 6), (3, 3), (2, 2)] {
            let px: Vec<u32> = (0..(w * h) as u32).map(|i| i.wrapping_mul(2654435761) % 7).collect();
            let (mut a, mut b) = (Palette::default(), Palette::default());
            let want = signature(&px, w, h, &mut a, SIG);
            let mut got = Vec::new();
            grid_signature(&grid(&px, w, h, GRID), &mut b, &mut got);
            assert_eq!(got, want, "{w} by {h}");
        }
    }

    #[test]
    fn colours_are_numbered_in_the_order_seen() {
        let mut p = Palette::default();
        let got: Vec<u32> = (0..500u32).map(|i| p.number(i * 7919 % 300)).collect();
        let mut order: Vec<u32> = Vec::new();
        let want: Vec<u32> = (0..500u32)
            .map(|i| {
                let c = i * 7919 % 300;
                order.iter().position(|&o| o == c).unwrap_or_else(|| {
                    order.push(c);
                    order.len() - 1
                }) as u32
            })
            .collect();
        assert_eq!(got, want);
        assert_eq!(p.len(), 300);
    }

    #[test]
    fn the_most_common_colour_ties_to_the_first_seen() {
        let mut t = Tally::default();
        t.add_all(&[5, 5, 9, 9, 1]);
        assert_eq!(t.most_common(), Some((5, 2)));
        t.clear();
        t.add_all(&(0..1000).map(|i| i % 97).collect::<Vec<u32>>());
        assert_eq!(t.most_common(), Some((0, 11)));
        assert_eq!(ColourSet::default().count(&[0x1000000, 3, 3, 0x1000000, 0xFFFFFF]), 3);
    }

    #[test]
    fn test_is_the_hash_of_size_and_rgb() {
        let px = [0x010203, 0xA0B0C0, 0xFFFFFF, 0x000000, 0x123456, 0x654321];
        let mut h = Sha256::new();
        h.update([0, 0, 0, 3, 0, 0, 0, 2]);
        h.update(rgb_bytes(&px));
        assert_eq!(take_id(3, 2, &px), hex(&h.finalize())[..16]);
        let big: Vec<u32> = (0..5000).collect();
        let mut h = Sha256::new();
        h.update([0, 0, 0, 100, 0, 0, 0, 50]);
        h.update(rgb_bytes(&big));
        assert_eq!(take_id(100, 50, &big), hex(&h.finalize())[..16]);
    }

    #[test]
    fn test_shape_and_pixels_matter() {
        let px = [1, 2, 3, 4, 5, 6];
        assert_ne!(take_id(3, 2, &px), take_id(2, 3, &px));
        assert_ne!(take_id(3, 2, &px), take_id(3, 2, &[1, 2, 3, 4, 5, 7]));
    }

    #[test]
    fn test_size_mismatch() {
        assert!(png(2, 2, &[0, 0, 0], None).is_err());
    }

    #[test]
    fn png_header() {
        let p = png(4, 4, &[0x102030; 16], Some("hi")).unwrap();
        assert_eq!(&p[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&p[24..26], &[1, 3]); // 1 bit, indexed
    }

    /// A picture of these colours, and its PNG read back the same: the PNG.
    fn round_trip(colours: &[u32], w: usize, h: usize) -> Vec<u8> {
        let px: Vec<u32> = (0..h).flat_map(|y| (0..w).map(move |x| x * 7 + y * 3)).map(|k| colours[k % colours.len()]).collect();
        let p = png(w as u32, h as u32, &px, Some("a comment")).unwrap();
        assert_eq!(crate::dev::read_png(&p).unwrap(), (w, h, px));
        assert_eq!(comment(&p).as_deref(), Some("a comment"));
        p
    }

    /// The PNG's Comment text chunk.
    fn comment(png: &[u8]) -> Option<String> {
        let at = png.windows(12).position(|w| w == b"tEXtComment\0")?;
        let n = u32::from_be_bytes(png[at - 4..at].try_into().unwrap()) as usize;
        Some(String::from_utf8(png[at + 12..at + 4 + n].to_vec()).unwrap())
    }

    #[test]
    fn test_indexed_depths() {
        for (n, depth) in [(1u32, 1u8), (2, 1), (3, 2), (4, 2), (5, 4), (16, 4), (17, 8), (256, 8)] {
            let colours: Vec<u32> = (0..n).map(|i| (i << 16) | ((255 - i) << 8) | ((i * 7) & 255)).collect();
            let p = round_trip(&colours, 37, 11);
            assert_eq!((p[24], p[25]), (depth, 3), "{n} colours");
        }
    }

    #[test]
    fn test_rgb_past_256_colours() {
        let p = round_trip(&(0..300).map(|i| i * 97).collect::<Vec<_>>(), 40, 20);
        assert_eq!((p[24], p[25]), (8, 2));
        assert!(!p.windows(4).any(|w| w == b"PLTE"));
    }

    #[test]
    fn test_no_comment() {
        let p = png(2, 1, &[0, 0xFFFFFF], None).unwrap();
        assert!(!p.windows(4).any(|w| w == b"tEXt"));
    }

    #[test]
    fn test_small_like_libretros() {
        // A Game Boy screen in four greys, as libretro-thumbnails keeps them: 2 bits, a few
        // hundred bytes.
        let greys = [0xFFFFFF, 0xAAAAAA, 0x555555, 0x000000];
        let px: Vec<u32> = (0..144).flat_map(|y| (0..160).map(move |x| greys[(x / 8 + y / 8) % 4])).collect();
        let p = png(160, 144, &px, None).unwrap();
        assert_eq!(p[24], 2);
        assert!(p.len() < 1000, "{}", p.len());
    }

    #[test]
    fn test_credit() {
        let sha1 = "ab".repeat(20);
        assert_eq!(
            credit("nes", &sha1),
            format!("Captured by Picture Disc from a verified dump, nes sha1:{sha1}. The game belongs to its publisher.")
        );
        let line = credit("nes", &sha1);
        assert_eq!(comment(&png(4, 4, &[0; 16], Some(&line)).unwrap()), Some(line));
    }

    // A 5 by 7 font of four letters, enough to fill a screen with words.
    fn glyph(ch: char) -> [&'static str; 7] {
        match ch {
            'A' => ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
            'B' => ["11110", "10001", "11110", "10001", "10001", "10001", "11110"],
            'E' => ["11111", "10000", "11110", "10000", "10000", "10000", "11111"],
            _ => ["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
        }
    }

    fn text_screen(width: usize, height: usize, lines: &[&str], at: (usize, usize)) -> Vec<u32> {
        let (ink, paper) = (0x6C5EB5, 0x352879);
        let mut px = vec![paper; width * height];
        for (row, words) in lines.iter().enumerate() {
            for (col, ch) in words.chars().enumerate() {
                if ch == ' ' {
                    continue;
                }
                for (dy, bits) in glyph(ch).iter().enumerate() {
                    for (dx, bit) in bits.chars().enumerate() {
                        if bit == '1' {
                            px[(at.1 + row * 16 + dy) * width + at.0 + col * 8 + dx + 1] = ink;
                        }
                    }
                }
            }
        }
        px
    }

    #[test]
    fn test_a_page_of_words_is_text() {
        let px = text_screen(256, 240, &["BEAT A BAT TEA BET"; 10], (16, 24));
        let (glyphs, filled) = text_page(&px, 256, 240);
        assert_eq!(glyphs, filled);
        assert!(glyphs > 100);
    }

    #[test]
    fn test_tiles_in_a_row_are_no_word() {
        let words = page(&text_screen(256, 240, &["BEAT A BAT TEA BET"; 10], (16, 24)), 256, 240, &mut Tally::default());
        assert_eq!(words.lines, 10);
        assert!(words.letters as f64 > 0.8 * words.filled as f64);
        let tiles = page(&text_screen(256, 240, &["AAAAAAAAA BABABABA"; 10], (16, 24)), 256, 240, &mut Tally::default());
        assert_eq!((tiles.glyphs, tiles.letters, tiles.lines), (tiles.filled, 0, 0));
        assert_eq!(words_in(&[Some(1), Some(2), Some(3), None, Some(1), Some(1), Some(1), None, Some(4)]), 3);
    }

    #[test]
    fn test_text_off_the_tile_grid_lines_up() {
        let px = text_screen(384, 272, &["BEAT A BAT TEA BET"; 8], (35, 43));
        let (glyphs, filled) = text_page(&px, 384, 272);
        assert!(glyphs as f64 > 0.9 * filled as f64);
    }

    #[test]
    fn test_a_picture_isnt_text() {
        let px: Vec<u32> = (0..144).flat_map(|y| (0..160).map(move |x| (x / 8 * 0x102030 + y / 8 * 0x030201) & 0xFFFFFF)).collect();
        let (glyphs, filled) = text_page(&px, 160, 144);
        assert!((glyphs as f64) < 0.1 * filled as f64);
    }

    #[test]
    fn test_a_frame_around_the_page_doesnt_count() {
        let mut px = text_screen(256, 240, &["BEAT A BAT TEA BET"; 10], (16, 24));
        for y in 0..240 {
            for x in (0..12).chain(244..256) {
                px[y * 256 + x] = [0xF080A0, 0x80A0F0][(x + y) % 2];
            }
        }
        let (glyphs, filled) = text_page(&px, 256, 240);
        assert_eq!(glyphs, filled);
    }

    fn bordered(border: impl Fn(usize) -> u32) -> Vec<u32> {
        let mut px = Vec::new();
        for y in 0..40 {
            let mut row = vec![border(y); 64];
            row[8..56].iter_mut().for_each(|p| *p = 0);
            px.extend(row);
        }
        px
    }

    #[test]
    fn test_one_colour_and_a_split_are_no_bars() {
        assert_eq!(bars(&bordered(|_| 0x6C5EB5), 64, 40, 8), 1);
        assert_eq!(bars(&bordered(|y| if y < 30 { 0x6C5EB5 } else { 0x352879 }), 64, 40, 8), 2);
    }

    #[test]
    fn test_bars_rolling_through() {
        let colours = [0x352879, 0x6C5EB5, 0x70A4B2, 0xFFFFFF, 0x9A6759, 0xB8C76F];
        let mut px = bordered(|y| colours[(y / 3) % colours.len()]);
        assert_eq!(bars(&px, 64, 40, 8), 6);
        px[5 * 64 + 2] = 0x123456;
        assert_eq!(bars(&px, 64, 40, 8), 6);
        assert_eq!(bars(&px, 64, 40, 0), 0);
    }

    #[test]
    fn test_a_blinking_cursor_stays_the_same_screen() {
        let page = text_screen(384, 272, &["BEAT A BAT", "TEA", "BET"], (32, 35));
        let mut on = page.clone();
        for y in 35 + 48..35 + 56 {
            for x in 32..40 {
                on[y * 384 + x] = 0x6C5EB5;
            }
        }
        let (a, b) = (screen(&page, 384, 272), screen(&on, 384, 272));
        assert_eq!(a.len(), 576);
        assert_ne!(a, b);
        assert!(screens_apart(&a, &b) > 0);
        assert!(screens_apart(&a, &b) <= 2);
    }

    #[test]
    fn test_another_screen_is_far() {
        let a = screen(&text_screen(256, 240, &["BEAT"; 4], (16, 24)), 256, 240);
        let b = screen(&text_screen(256, 240, &["TEA BAT BET A"; 12], (16, 24)), 256, 240);
        assert!(screens_apart(&a, &b) > 20);
        assert_eq!(screens_apart(&a, "123"), 192);
    }

    #[test]
    fn test_aspect_size_table_and_edges() {
        let four_three = 4.0f32 / 3.0;
        let cases = [
            ((320, 200), four_three, (640, 480)),
            ((640, 400), four_three, (640, 480)),
            ((320, 400), four_three, (640, 480)),
            ((640, 200), four_three, (640, 480)),
            ((640, 350), four_three, (640, 480)),
            ((360, 480), four_three, (640, 480)),
            ((336, 350), 1.40, (672, 480)),
            ((360, 240), four_three, (720, 540)),
            ((720, 400), four_three, (720, 540)),
            ((640, 480), four_three, (640, 480)),
            ((320, 240), four_three, (320, 240)),
            ((256, 224), 256.0 / 224.0, (256, 224)),
            ((640, 441), 640.0 / 441.0, (640, 441)),
        ];
        for ((w, h), ar, want) in cases {
            assert_eq!(aspect_size(w, h, ar), want, "{w}x{h} @ {ar}");
        }
        // Invalid, out-of-range, or within 2% of native ratio pass through unchanged.
        for bad in [0.0, -1.0, 0.1, 100.0, f32::NAN, f32::INFINITY] {
            assert_eq!(aspect_size(320, 200, bad), (320, 200));
        }
        assert_eq!(aspect_size(320, 200, 1.60 * 1.015), (320, 200));
        assert_eq!(aspect_size(0, 200, four_three), (0, 200));
    }

    #[test]
    fn test_scale_aspect_exact_box_filter() {
        // Passthrough returns the original pixels untouched.
        let square = vec![0x112233, 0x445566, 0x778899, 0xAABBCC];
        assert_eq!(scale_aspect(2, 2, square.clone(), 1.0), (2, 2, square));

        // Integer 2x horizontal scaling produces exact pairs with zero blending.
        let row: Vec<u32> = (0..320u32).map(|x| if x % 2 == 0 { 0xFF0000 } else { 0x0000FF }).collect();
        let px: Vec<u32> = std::iter::repeat_n(row, 200).flatten().collect();
        let (dw, dh, out) = scale_aspect(320, 200, px, 4.0 / 3.0);
        assert_eq!((dw, dh, out.len()), (640, 480, 640 * 480));
        for &c in &out {
            assert!(c == 0xFF0000 || c == 0x0000FF, "unexpected blended colour {c:#08x}");
        }
        assert_eq!(&out[..4], &[0xFF0000, 0xFF0000, 0x0000FF, 0x0000FF]);

        // Vertical 5 -> 6 (like 400 -> 480) matches exact area-coverage weights.
        let vals = [0u32, 50, 100, 150, 200];
        let src: Vec<u32> = vals.iter().flat_map(|&v| std::iter::repeat_n((v << 16) | (v << 8) | v, 640)).collect();
        let (dw, dh, out) = scale_aspect(640, 400, (0..80).flat_map(|_| src.iter().copied()).collect(), 4.0 / 3.0);
        assert_eq!((dw, dh), (640, 480));
        let col: Vec<u32> = (0..6).map(|y| out[y * 640] & 0xFF).collect();
        assert_eq!(col, [0, 40, 80, 120, 160, 200]);

        // Solid colour stays solid across both axes, and output sizes match for DOS modes.
        for (w, h, ar, want) in [
            (320, 200, 4.0 / 3.0, (640, 480)),
            (360, 480, 4.0 / 3.0, (640, 480)),
            (336, 350, 1.40, (672, 480)),
            (640, 200, 4.0 / 3.0, (640, 480)),
            (640, 350, 4.0 / 3.0, (640, 480)),
        ] {
            let (dw, dh, out) = scale_aspect(w, h, vec![0x345678; (w * h) as usize], ar);
            assert_eq!((dw, dh, out.len()), (want.0, want.1, (want.0 * want.1) as usize));
            assert!(out.iter().all(|&c| c == 0x345678));
        }
    }
}
