//! Pure-pixel detectors for broken or noisy computer frames (decrunch snow and
//! C64 BASIC-blue PETSCII garbage screens).

use std::collections::HashSet;

use crate::pixels::Tally;

const C64_CORE_W: usize = 320;
const C64_CORE_H: usize = 200;

const C64_LIGHT_BLUE: [u32; 2] = [0x8274E8, 0x6C5EB5];
const C64_DARK_BLUE: [u32; 2] = [0x4436A9, 0x352879];

/// Hash an 8x8 tile's 64 pixels with 64-bit FNV-1a.
fn hash_tile(tile: &[u32; 64]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for &p in tile {
        for b in p.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01B3);
        }
    }
    h
}

/// Whether a frame shows raw VRAM or colour-RAM decrunch snow: nearly every 8x8
/// tile is unique, with high vertical pixel transitions and either random
/// adjacent tile foreground colours or many tiles holding > 4 colours.
pub fn decrunch_snow(pixels: &[u32], width: usize, height: usize) -> bool {
    if width < 256 || height < 192 || pixels.len() != width * height {
        return false;
    }
    let (cx0, cy0, cw, ch) = if width >= C64_CORE_W && height >= C64_CORE_H {
        ((width - C64_CORE_W) / 2, (height - C64_CORE_H) / 2, C64_CORE_W, C64_CORE_H)
    } else {
        (16, 16, width - 32, height - 32)
    };
    let (tc, tr) = (cw / 8, ch / 8);
    let total = tc * tr;
    if total == 0 {
        return false;
    }
    let mut tally = Tally::default();
    tally.add_all(pixels);
    let bg = tally.most_common().map_or(0, |t| t.0);

    let mut seen: HashSet<u64> = HashSet::with_capacity(total);
    let mut tile_fg: Vec<Option<u32>> = Vec::with_capacity(total);
    let mut v_diff = 0usize;
    let mut gt4 = 0usize;
    let mut tile = [0u32; 64];
    let mut tile_colours = [0u32; 5];
    let mut fg_tally = Tally::default();

    for ty in 0..tr {
        for tx in 0..tc {
            let mut n_col = 0usize;
            let mut overflow = false;
            fg_tally.clear();
            for r in 0..8 {
                let src = (cy0 + ty * 8 + r) * width + cx0 + tx * 8;
                let row = &pixels[src..src + 8];
                tile[r * 8..(r + 1) * 8].copy_from_slice(row);
                for &p in row {
                    if !overflow && !tile_colours[..n_col].contains(&p) {
                        tile_colours[n_col] = p;
                        n_col += 1;
                        if n_col == 5 {
                            overflow = true;
                        }
                    }
                    if p != bg {
                        fg_tally.add(p, 1);
                    }
                }
                if r > 0 {
                    let prev = &tile[(r - 1) * 8..r * 8];
                    let curr = &tile[r * 8..(r + 1) * 8];
                    v_diff += prev.iter().zip(curr).filter(|(a, b)| a != b).count();
                }
            }
            seen.insert(hash_tile(&tile));
            if overflow {
                gt4 += 1;
            }
            tile_fg.push(fg_tally.most_common().map(|t| t.0));
        }
    }

    let uniq_t = seen.len() as f64 / total as f64;
    let v_tr = v_diff as f64 / (total * 56) as f64;
    let t_gt4 = gt4 as f64 / total as f64;
    if uniq_t >= 0.95 && t_gt4 >= 0.11 {
        return true;
    }
    if uniq_t < 0.90 || v_tr < 0.35 {
        return false;
    }

    let (mut h_adj, mut h_diff, mut v_adj, mut v_fdiff) = (0usize, 0usize, 0usize, 0usize);
    for ty in 0..tr {
        for tx in 0..tc {
            let Some(cur) = tile_fg[ty * tc + tx] else { continue };
            if tx + 1 < tc {
                if let Some(right) = tile_fg[ty * tc + tx + 1] {
                    h_adj += 1;
                    h_diff += usize::from(cur != right);
                }
            }
            if ty + 1 < tr {
                if let Some(down) = tile_fg[(ty + 1) * tc + tx] {
                    v_adj += 1;
                    v_fdiff += usize::from(cur != down);
                }
            }
        }
    }
    let fg_hd = h_diff as f64 / h_adj.max(1) as f64;
    let fg_vd = v_fdiff as f64 / v_adj.max(1) as f64;
    fg_hd >= 0.48 && fg_vd >= 0.60
}

/// Whether a C64 frame sits inside the machine's BASIC blues while holding dense
/// PETSCII or crashed-VIC garbage rather than readable BASIC text or clean art.
pub fn c64_petscii_garbage(pixels: &[u32], width: usize, height: usize, glyphs: usize, letters: usize, colours: usize) -> bool {
    if width <= C64_CORE_W || height <= C64_CORE_H || pixels.len() != width * height {
        return false;
    }
    if colours < 3 || glyphs < 220 || letters * 10 > 3 * glyphs {
        return false;
    }
    let (cx0, cy0) = ((width - C64_CORE_W) / 2, (height - C64_CORE_H) / 2);
    let (mut blues, mut b_lb, mut b_total, mut c_db, mut c_total) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for y in 0..height {
        let in_y = (cy0..cy0 + C64_CORE_H).contains(&y);
        let row = &pixels[y * width..(y + 1) * width];
        for (x, &p) in row.iter().enumerate() {
            let lb = C64_LIGHT_BLUE.contains(&p);
            let db = C64_DARK_BLUE.contains(&p);
            if lb || db {
                blues += 1;
            }
            if in_y && (cx0..cx0 + C64_CORE_W).contains(&x) {
                c_total += 1;
                c_db += usize::from(db);
            } else {
                b_total += 1;
                b_lb += usize::from(lb);
            }
        }
    }
    let total = (width * height) as f64;
    blues as f64 >= 0.70 * total && b_lb as f64 >= 0.60 * b_total.max(1) as f64 && c_db as f64 >= 0.45 * c_total.max(1) as f64
}

/// Whether a rendered native frame is noise or crashed machine garbage for `system`.
pub fn is_noise(system: &str, pixels: &[u32], width: usize, height: usize, glyphs: usize, letters: usize, colours: usize) -> bool {
    system == "c64" && (decrunch_snow(pixels, width, height) || c64_petscii_garbage(pixels, width, height, glyphs, letters, colours))
}

#[cfg(test)]
mod tests {
    use super::*;

    const C64_WIDTH: usize = 384;
    const C64_HEIGHT: usize = 272;
    const C64_CORE_X0: usize = 32;
    const C64_CORE_Y0: usize = 36;

    fn c64_basic_frame(extra: impl Fn(usize, usize) -> Option<u32>) -> Vec<u32> {
        let mut px = vec![C64_LIGHT_BLUE[0]; C64_WIDTH * C64_HEIGHT];
        for y in C64_CORE_Y0..C64_CORE_Y0 + C64_CORE_H {
            for x in C64_CORE_X0..C64_CORE_X0 + C64_CORE_W {
                px[y * C64_WIDTH + x] = extra(x, y).unwrap_or(C64_DARK_BLUE[0]);
            }
        }
        px
    }

    #[test]
    fn decrunch_snow_detects_random_tiles_and_spares_clean_art() {
        let (w, h) = (C64_WIDTH, C64_HEIGHT);
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        let palette = [
            0x000000u32,
            0xFFFFFF,
            0x68372B,
            0x70A4B2,
            0x6F3D86,
            0x588D43,
            0x352879,
            0xB8C76F,
            0x6F4F25,
            0x433900,
            0x9A6759,
            0x444444,
            0x6C6C6C,
            0x9AD284,
            0x6C5EB5,
            0x959595,
        ];
        let snow: Vec<u32> = (0..w * h)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                palette[(seed as usize) % palette.len()]
            })
            .collect();
        assert!(decrunch_snow(&snow, w, h));
        assert!(is_noise("c64", &snow, w, h, 0, 0, 16));
        assert!(!is_noise("zx", &snow, w, h, 0, 0, 16));

        let art: Vec<u32> = (0..h).flat_map(|y| (0..w).map(move |x| palette[((x / 32) + (y / 32)) % palette.len()])).collect();
        assert!(!decrunch_snow(&art, w, h));
    }

    #[test]
    fn c64_petscii_garbage_catches_dense_non_text_and_spares_basic_text_and_art() {
        let px = c64_basic_frame(|x, y| ((x + y) % 13 == 0 && y < 140).then_some(0x575757));
        assert!(c64_petscii_garbage(&px, C64_WIDTH, C64_HEIGHT, 350, 90, 3));
        assert!(!c64_petscii_garbage(&px, C64_WIDTH, C64_HEIGHT, 300, 220, 2));
        assert!(!c64_petscii_garbage(&px, C64_WIDTH, C64_HEIGHT, 150, 40, 5));
    }
}
