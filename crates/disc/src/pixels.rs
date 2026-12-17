//! Frames as 0xRRGGBB pixels: conversion, the per-sample measures, the take id, PNG.
//!
//! As picturedisc/frames.py, word for word where a number comes out of it. A frame is
//! `width * height` u32s, row by row. The measures here are the plain port; task
//! f2ecae53 makes them one pass over the sample grid and adds the pixel rules.

use std::collections::HashMap;

use flate2::write::ZlibEncoder;
use flate2::{Compression, Crc};
use sha2::{Digest, Sha256};

use crate::json::round;
use retro::{Frame, PIXEL_0RGB1555, PIXEL_RGB565, PIXEL_XRGB8888};

/// The measures look at every second pixel each way.
pub const GRID: usize = 2;

/// How far apart the pixels the measures read are: 2 for a frame `halve` wide or wider
/// (a DOS game's 640 by 400 text mode, read as 320 by 200), else 1.
pub fn step(width: u32, halve: u32) -> usize {
    if halve > 0 && width >= halve {
        2
    } else {
        1
    }
}

fn widen16(p: u16, format: u32) -> u32 {
    let p = p as u32;
    let (r, g, b) = if format == PIXEL_RGB565 {
        let (r, g, b) = (p >> 11, (p >> 5) & 0x3F, p & 0x1F);
        ((r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2))
    } else {
        let (r, g, b) = ((p >> 10) & 0x1F, (p >> 5) & 0x1F, p & 0x1F);
        ((r << 3) | (r >> 2), (g << 3) | (g >> 2), (b << 3) | (b >> 2))
    };
    (r << 16) | (g << 8) | b
}

/// A core's frame (any of libretro's three formats, any pitch) as 0xRRGGBB; with
/// `every`, only every `every`-th pixel each way.
pub fn to_rgb(frame: &Frame, every: usize) -> Result<Vec<u32>, String> {
    let size = match frame.format {
        PIXEL_XRGB8888 => 4,
        PIXEL_RGB565 | PIXEL_0RGB1555 => 2,
        f => return Err(format!("unknown pixel format {f}")),
    };
    let (w, h) = (frame.width as usize, frame.height as usize);
    let mut out = Vec::with_capacity(w.div_ceil(every) * h.div_ceil(every));
    for y in (0..h).step_by(every) {
        let row = frame.data.get(y * frame.pitch..y * frame.pitch + w * size).ok_or("a frame shorter than its size")?;
        for x in (0..w).step_by(every) {
            let at = x * size;
            out.push(if size == 4 {
                u32::from_ne_bytes(row[at..at + 4].try_into().expect("4 bytes")) & 0xFF_FFFF
            } else {
                widen16(u16::from_ne_bytes(row[at..at + 2].try_into().expect("2 bytes")), frame.format)
            });
        }
    }
    Ok(out)
}

/// libretro-thumbnails' four greys.
pub const LIBRETRO_GREYS: [u32; 4] = [0xFFFFFF, 0xAAAAAA, 0x555555, 0x000000];

/// An original Game Boy screen in the core's greys snapped to libretro-thumbnails' four.
/// Left alone unless every colour is within `tolerance` of one of the four on every channel.
pub fn snap_greys(pixels: Vec<u32>, tolerance: i32) -> Vec<u32> {
    let mut mapping: HashMap<u32, u32> = HashMap::new();
    for &c in &pixels {
        if mapping.contains_key(&c) {
            continue;
        }
        let near = |g: u32| [16, 8, 0].iter().all(|s| (((c >> s) & 0xFF) as i32 - ((g >> s) & 0xFF) as i32).abs() <= tolerance);
        match LIBRETRO_GREYS.iter().find(|&&g| near(g)) {
            Some(&g) => mapping.insert(c, g),
            None => return pixels,
        };
    }
    if mapping.iter().all(|(c, g)| c == g) {
        return pixels;
    }
    pixels.iter().map(|p| mapping[p]).collect()
}

/// The `size` (width, height) in the middle of a frame: a Spectrum's screen inside its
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

/// Every `step`-th pixel each way, as rows.
pub type Grid = Vec<Vec<u32>>;

pub fn grid(pixels: &[u32], width: usize, height: usize, step: usize) -> Grid {
    (0..height).step_by(step).map(|y| pixels[y * width..(y + 1) * width].iter().step_by(step).copied().collect()).collect()
}

/// One sample's measures (design section 6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures {
    pub bg: f64,
    pub detail: f64,
    pub colours: usize,
    pub diff: f64,
}

/// The most common colour of the grid and how often it shows; a tie goes to the colour
/// seen first, as Python's Counter.most_common(1).
fn most_common(g: &Grid) -> Option<(u32, usize)> {
    let mut counts: HashMap<u32, (usize, usize)> = HashMap::new();
    for (order, &c) in g.iter().flatten().enumerate() {
        counts.entry(c).or_insert((0, order)).0 += 1;
    }
    counts.into_iter().max_by(|a, b| a.1 .0.cmp(&b.1 .0).then(b.1 .1.cmp(&a.1 .1))).map(|(c, (n, _))| (c, n))
}

/// The per-sample measures and this sample's grid, for the next diff: `bg` the share of
/// the grid in its most common colour (with `cell`, the share of cell-by-cell squares
/// holding nothing else), `detail` the share of neighbouring grid cells that differ,
/// `colours` the distinct colours in the frame, `diff` the share of grid cells changed
/// since `previous`.
pub fn measures(pixels: &[u32], width: usize, height: usize, previous: Option<&Grid>, cell: usize) -> (Measures, Grid) {
    let g = grid(pixels, width, height, GRID);
    let cells: usize = g.iter().map(Vec::len).sum();
    let top = most_common(&g);
    let mut bg = match top {
        Some((_, n)) if cells > 0 => n as f64 / cells as f64,
        _ => 1.0,
    };
    if cell > 0 && cells > 0 {
        bg = empty_cells(&g, top.map_or(0, |t| t.0), (cell / GRID).max(1));
    }
    let (mut pairs, mut differ) = (0usize, 0usize);
    for (i, r) in g.iter().enumerate() {
        pairs += r.len().saturating_sub(1);
        differ += r.windows(2).filter(|w| w[0] != w[1]).count();
        if let Some(next) = g.get(i + 1) {
            pairs += r.len();
            differ += r.iter().zip(next).filter(|(a, b)| a != b).count();
        }
    }
    let diff = match previous {
        Some(p) if p.len() == g.len() => {
            let changed: usize = g.iter().zip(p).map(|(r, q)| r.iter().zip(q).filter(|(a, b)| a != b).count()).sum();
            changed as f64 / cells as f64
        }
        _ => 1.0,
    };
    let mut seen: Vec<u32> = pixels.to_vec();
    seen.sort_unstable();
    seen.dedup();
    let m = Measures {
        bg: round(bg, 4),
        detail: if pairs > 0 { round(differ as f64 / pairs as f64, 4) } else { 0.0 },
        colours: seen.len(),
        diff: round(diff, 4),
    };
    (m, g)
}

/// The share of the k by k squares of grid `g` that hold only the colour `top`.
pub fn empty_cells(g: &Grid, top: u32, k: usize) -> f64 {
    let rows = g.len() / k;
    let cols = g.first().map_or(0, |r| r.len() / k);
    if rows == 0 || cols == 0 {
        return 1.0;
    }
    let mut empty = 0usize;
    for cy in 0..rows {
        let band_rows = &g[cy * k..(cy + 1) * k];
        let width = band_rows.iter().map(|r| r.len().min(cols * k)).min().unwrap_or(0);
        let band: Vec<bool> = (0..width).map(|x| band_rows.iter().any(|r| r[x] != top)).collect();
        empty += (0..cols).filter(|cx| !band.get(cx * k..((cx + 1) * k).min(band.len())).unwrap_or(&[]).iter().any(|&b| b)).count();
    }
    empty as f64 / (rows * cols) as f64
}

/// Pixels as packed R, G, B bytes.
pub fn rgb_bytes(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 3);
    for p in pixels {
        out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
    }
    out
}

/// A take's id: the first 16 hex digits of the sha256 of its width and height (two
/// big-endian 32-bit ints) and its RGB pixels.
pub fn take_id(width: u32, height: u32, pixels: &[u32]) -> String {
    let mut h = Sha256::new();
    h.update(width.to_be_bytes());
    h.update(height.to_be_bytes());
    h.update(rgb_bytes(pixels));
    hex(&h.finalize())[..16].to_string()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The line every frame carries in its PNG (design section 10).
pub fn credit(system: &str, sha1: &str) -> String {
    format!("Captured by Picture Disc from a verified dump, {system} sha1:{sha1}. The game belongs to its publisher.")
}

fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = Crc::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.sum().to_be_bytes());
}

/// A PNG written with zlib alone, byte for byte as frames.png: indexed at 1, 2, 4 or 8
/// bits when the frame has 256 colours or fewer, else 8-bit RGB; `comment` in a tEXt
/// chunk with the keyword Comment. zlib level 9 through the system's zlib (flate2's zlib
/// backend): miniz_oxide writes other bytes.
pub fn png(width: u32, height: u32, pixels: &[u32], comment: Option<&str>) -> Result<Vec<u8>, String> {
    let (w, h) = (width as usize, height as usize);
    if pixels.len() != w * h {
        return Err("pixel count doesn't match the size".into());
    }
    let mut palette = pixels.to_vec();
    palette.sort_unstable();
    palette.dedup();
    let mut raw = Vec::new();
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    let mut extra = Vec::new();
    if palette.len() <= 256 {
        let depth = match palette.len() {
            0..=2 => 1,
            3..=4 => 2,
            5..=16 => 4,
            _ => 8,
        };
        let index: HashMap<u32, u8> = palette.iter().enumerate().map(|(i, &c)| (c, i as u8)).collect();
        let per = 8 / depth;
        for y in 0..h {
            raw.push(0);
            let row = &pixels[y * w..(y + 1) * w];
            if depth == 8 {
                raw.extend(row.iter().map(|p| index[p]));
                continue;
            }
            for group in row.chunks(per) {
                let mut byte = 0u8;
                for (i, p) in group.iter().enumerate() {
                    byte |= index[p] << (8 - depth * (i + 1));
                }
                raw.push(byte);
            }
        }
        header.extend_from_slice(&[depth as u8, 3, 0, 0, 0]);
        chunk(&mut extra, b"PLTE", &rgb_bytes(&palette));
    } else {
        let rgb = rgb_bytes(pixels);
        for y in 0..h {
            raw.push(0);
            raw.extend_from_slice(&rgb[y * w * 3..(y + 1) * w * 3]);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion() {
        let data: Vec<u8> = [0xF800u16, 0x07E0, 0x001F, 0xFFFF].iter().flat_map(|p| p.to_ne_bytes()).collect();
        let f = Frame { width: 2, height: 2, pitch: 4, format: PIXEL_RGB565, data: &data };
        assert_eq!(to_rgb(&f, 1).unwrap(), vec![0xFF0000, 0x00FF00, 0x0000FF, 0xFFFFFF]);
        assert_eq!(to_rgb(&f, 2).unwrap(), vec![0xFF0000]);
        let data: Vec<u8> = [0x7C00u16, 0x03E0].iter().flat_map(|p| p.to_ne_bytes()).collect();
        let f = Frame { width: 2, height: 1, pitch: 4, format: PIXEL_0RGB1555, data: &data };
        assert_eq!(to_rgb(&f, 1).unwrap(), vec![0xFF0000, 0x00FF00]);
    }

    #[test]
    fn greys() {
        let gb = vec![0xFFFBFF, 0xA5A2A5, 0x525152, 0x000000];
        assert_eq!(snap_greys(gb, 8), LIBRETRO_GREYS.to_vec());
        assert_eq!(snap_greys(vec![0xFF0000, 0x000000], 8), vec![0xFF0000, 0x000000]);
    }

    #[test]
    fn measures_of_a_split_screen() {
        // Left half black, right half white, 8 by 4.
        let px: Vec<u32> = (0..32).map(|i| if i % 8 < 4 { 0 } else { 0xFFFFFF }).collect();
        let (m, g) = measures(&px, 8, 4, None, 0);
        assert_eq!((m.bg, m.colours, m.diff), (0.5, 2, 1.0));
        assert_eq!(m.detail, 0.2); // frames.measures gives 0.2
        let (m2, _) = measures(&px, 8, 4, Some(&g), 0);
        assert_eq!(m2.diff, 0.0);
    }

    #[test]
    fn png_header() {
        let px = vec![0x102030; 16];
        let p = png(4, 4, &px, Some("hi")).unwrap();
        assert_eq!(&p[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&p[24..26], &[1, 3]); // 1 bit, indexed
        assert_eq!(take_id(1, 1, &[0]), take_id(1, 1, &[0]));
    }
}
