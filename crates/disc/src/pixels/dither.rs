//! A picture dithered afresh every frame (System.dithered): its samples are measured and its
//! signature read past the noise (docs/n64.md).

use super::{signature, Grid, Measures, Palette, Sampler, GRID, SIG};
use crate::json::round;

/// How far a channel of a dithered picture (System.dithered) may differ from the sample before
/// and still be the same colour. The Nintendo 64 draws its dither afresh every frame: a menu
/// nothing moves on changed 84% of its pixels by one step, and one whose game has the gamma
/// dither on by up to 18 where it is dark (1 in 1000 by more; 26 games, 2026-12-25).
pub const DITHER: u32 = 20;
/// ... and the squares, this many pixels a side, whose mean colour stands for them.
const DITHER_BLOCK: usize = 4;
/// ... in levels this wide a channel.
const DITHER_LEVELS: u32 = 0xE0E0E0;

/// Take a picture's dither out: each square of DITHER_BLOCK pixels becomes its mean colour, to
/// the nearest of eight levels a channel below it. What is left of the noise moves a few
/// colours in a hundred across a level, and a still screen compares as one.
pub fn undither(pixels: &mut [u32], width: usize, height: usize) {
    for y0 in (0..height).step_by(DITHER_BLOCK) {
        let y1 = (y0 + DITHER_BLOCK).min(height);
        for x0 in (0..width).step_by(DITHER_BLOCK) {
            let x1 = (x0 + DITHER_BLOCK).min(width);
            let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
            for y in y0..y1 {
                for &c in &pixels[y * width + x0..y * width + x1] {
                    r += (c >> 16) & 0xFF;
                    g += (c >> 8) & 0xFF;
                    b += c & 0xFF;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let mean = ((r / n) << 16 | (g / n) << 8 | (b / n)) & DITHER_LEVELS;
            for y in y0..y1 {
                pixels[y * width + x0..y * width + x1].fill(mean);
            }
        }
    }
}

/// The share of a grid's cells where a channel differs from `previous` by more than DITHER
/// (1.0 when their heights differ, as for measures).
fn changed_past_dither(previous: &Grid, g: &Grid) -> f64 {
    if previous.height != g.height || g.cells.is_empty() {
        return 1.0;
    }
    let apart = |a: u32, b: u32| [16, 8, 0].iter().any(|s| ((a >> s) & 0xFF).abs_diff((b >> s) & 0xFF) > DITHER);
    let changed: usize = (0..g.height).map(|y| g.row(y).iter().zip(previous.row(y)).filter(|&(&a, &b)| apart(a, b)).count()).sum();
    changed as f64 / g.cells.len() as f64
}

impl Sampler {
    /// The measures of a dithered picture last read: `diff` counts the cells that changed by
    /// more than DITHER since `previous`, the rest is read off the picture with its dither taken
    /// out, which this leaves in `px`. `raw` gets the grid as drawn, the next sample's
    /// `previous`, and `grid` the one without the dither.
    pub fn measure_dithered(&mut self, previous: Option<&Grid>, cell: usize, raw: &mut Grid, grid: &mut Grid) -> Measures {
        raw.fill(&self.px, self.width, self.height, GRID);
        let diff = previous.map_or(1.0, |p| round(changed_past_dither(p, raw), 4));
        undither(&mut self.px, self.width, self.height);
        Measures { diff, ..self.measure(None, cell, grid) }
    }
}

/// The signature of a picture as its system's samples have it: with its dither taken out on a
/// dithered one (System.dithered).
pub fn settled_signature(pixels: &[u32], width: usize, height: usize, palette: &mut Palette, dithered: bool) -> Vec<u32> {
    if !dithered {
        return signature(pixels, width, height, palette, SIG);
    }
    let mut clean = pixels.to_vec();
    undither(&mut clean, width, height);
    signature(&clean, width, height, palette, SIG)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dither_drawn_afresh_isnt_a_change() {
        // A dark half and a lit one, the dark one dithered by up to 18 and the lit one by 1.
        let drawn = |seed: u32| -> Vec<u32> {
            (0..64 * 48u32)
                .map(|i| {
                    let noise = (seed.wrapping_add(i).wrapping_mul(0x9E37_79B9) >> 20) & 0xFF;
                    if i % 64 < 32 {
                        0x040404 + (noise % 15) * 0x010101
                    } else {
                        0x86A6C6 + (noise % 2) * 0x010101
                    }
                })
                .collect()
        };
        let (mut sampler, mut raw, mut clean) = (Sampler::default(), Grid::default(), Grid::default());
        let mut measure = |px: &[u32], previous: Option<&Grid>, raw: &mut Grid| {
            (sampler.px, sampler.width, sampler.height) = (px.to_vec(), 64, 48);
            sampler.measure_dithered(previous, 0, raw, &mut clean)
        };
        let first = measure(&drawn(1), None, &mut raw);
        let kept = raw.clone();
        let next = measure(&drawn(2), Some(&kept), &mut raw);
        // Without the dither the picture is its two halves, and nothing changed.
        assert_eq!((first.diff, next.diff), (1.0, 0.0));
        assert_eq!((next.bg, next.colours), (0.5, 2));
        // A quarter of it redrawn is a quarter changed.
        let mut moved = drawn(3);
        moved[..64 * 12].iter_mut().for_each(|p| *p = 0xE02020);
        let kept = raw.clone();
        assert_eq!(measure(&moved, Some(&kept), &mut raw).diff, 0.25);
        // The signatures of the two dithers are one.
        let mut palette = Palette::default();
        let sig = |p: &[u32], palette: &mut Palette| settled_signature(p, 64, 48, palette, true);
        assert_eq!(sig(&drawn(1), &mut palette), sig(&drawn(2), &mut palette));
        assert_ne!(settled_signature(&drawn(1), 64, 48, &mut palette, false), settled_signature(&drawn(2), 64, 48, &mut palette, false));
    }
}
