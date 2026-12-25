//! The walk's C64 readers know a PAL frame; an NTSC one is put in its shape.

use std::borrow::Cow;

use super::{background, TOPS};

/// A C64 frame with its screen where a PAL one has it (VICE's 384 by 272, the screen from row
/// 35): an NTSC frame (247 rows, from row 23) with border rows added above and below. None for
/// any other size.
pub(super) fn pal_shaped(width: usize, rgb: &[u32]) -> Option<Cow<'_, [u32]>> {
    const PAL: usize = 272;
    const NTSC: usize = 247;
    const ABOVE: usize = 35 - 23;
    if width != 384 {
        return None;
    }
    if rgb.len() == width * PAL {
        return Some(Cow::Borrowed(rgb));
    }
    if rgb.len() != width * NTSC {
        return None;
    }
    let mut out = Vec::with_capacity(width * PAL);
    out.extend((0..ABOVE).flat_map(|_| rgb[..width].iter().copied()));
    out.extend_from_slice(rgb);
    out.extend((0..PAL - NTSC - ABOVE).flat_map(|_| rgb[rgb.len() - width..].iter().copied()));
    Some(Cow::Owned(out))
}

/// Under this many of the C64's cells drawn is next to nothing: a READY, what the walk typed
/// after it, a loader's one line.
pub(super) const SPARE: usize = 40;

/// How many of the C64's characters have something drawn in them, leaving out the outermost, which
/// a narrowed border covers. None for a frame that isn't VICE's.
pub(super) fn c64_cells(width: usize, rgb: &[u32]) -> Option<usize> {
    let rgb = &pal_shaped(width, rgb)?[..];
    let (top, left) = (TOPS[0], 32);
    let back = background(rgb, width, top, left, 320);
    let drawn = |r: usize, c: usize| {
        (r * 8..r * 8 + 8).any(|y| {
            let at = (top + y) * width + left + c * 8;
            rgb[at..at + 8].iter().any(|&v| v != back)
        })
    };
    Some((1..24).flat_map(|r| (1..39).map(move |c| (r, c))).filter(|&(r, c)| drawn(r, c)).count())
}
