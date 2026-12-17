//! Snake as a .z80 snapshot, made from its own tape (tests/zxsnap.py): the core's state (Fuse
//! saves an SZX snapshot) rewritten as a 48K .z80, version 3. RAM and registers only, none
//! of the ROM.

use std::io::Read;

/// The frames the tape is run for: loaded, and the game's menu up.
pub const FRAMES: u32 = 250;

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

/// An SZX file's block: (id, body).
type Chunk<'a> = (&'a [u8], &'a [u8]);

fn chunks(szx: &[u8]) -> Result<Vec<Chunk<'_>>, String> {
    if !szx.starts_with(b"ZXST") {
        return Err("not an SZX snapshot".into());
    }
    let (mut out, mut i) = (Vec::new(), 8);
    while i + 8 <= szx.len() {
        let id = &szx[i..i + 4];
        if id == [0; 4] {
            break; // the core's state is padded to a fixed size
        }
        let size = u32::from_le_bytes(szx[i + 4..i + 8].try_into().unwrap()) as usize;
        out.push((id, &szx[i + 8..(i + 8 + size).min(szx.len())]));
        i += 8 + size;
    }
    Ok(out)
}

/// A 48K SZX snapshot as a .z80, version 3, its pages stored uncompressed.
pub fn szx_to_z80(szx: &[u8]) -> Result<Vec<u8>, String> {
    let (mut regs, mut border) = (None, 0);
    let mut pages: std::collections::BTreeMap<u8, Vec<u8>> = Default::default();
    for (id, body) in chunks(szx)? {
        match id {
            b"Z80R" => regs = Some(body),
            b"SPCR" => border = body[0],
            b"RAMP" => {
                let mut ram = Vec::new();
                if u16_at(body, 0) & 1 == 1 {
                    flate2::read::ZlibDecoder::new(&body[3..]).read_to_end(&mut ram).map_err(|e| e.to_string())?;
                } else {
                    ram.extend_from_slice(&body[3..]);
                }
                pages.insert(body[2], ram);
            }
            _ => {}
        }
    }
    let Some(regs) = regs.filter(|_| [0, 2, 5].iter().all(|p| pages.contains_key(p))) else {
        return Err("not a 48K snapshot".into());
    };
    let w: Vec<u16> = (0..12).map(|k| u16_at(regs, 2 * k)).collect();
    let [af, bc, de, hl, af2, bc2, de2, hl2, ix, iy, sp, pc] = w[..] else { unreachable!() };
    let (i, r, iff1, iff2, im) = (regs[24], regs[25], regs[26], regs[27], regs[28]);
    let mut out = Vec::new();
    out.extend([(af >> 8) as u8, af as u8]);
    for v in [bc, hl, 0, sp] {
        out.extend(v.to_le_bytes()); // PC 0: the extra header follows
    }
    out.extend([i, r & 0x7F, (r >> 7) | (border & 7) << 1]);
    for v in [de, bc2, de2, hl2] {
        out.extend(v.to_le_bytes());
    }
    out.extend([(af2 >> 8) as u8, af2 as u8]);
    for v in [iy, ix] {
        out.extend(v.to_le_bytes());
    }
    out.extend([u8::from(iff1 != 0), u8::from(iff2 != 0), im & 3]);
    let mut extra = [0u8; 54]; // version 3: PC, then hardware 0 (a 48K), the rest left 0
    extra[..2].copy_from_slice(&pc.to_le_bytes());
    out.extend((extra.len() as u16).to_le_bytes());
    out.extend(extra);
    for (page, ram) in [(8u8, 5u8), (4, 2), (5, 0)] {
        // 0x4000, 0x8000 and 0xC000
        out.extend([0xFF, 0xFF, page]);
        out.extend(&pages[&ram]);
    }
    Ok(out)
}
