//! The walk's C64 readers know a PAL frame; an NTSC one is put in its shape.

use std::borrow::Cow;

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
