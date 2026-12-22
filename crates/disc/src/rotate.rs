//! Display-rotation flags on dumps, held in `<work>/rotate.tsv` and published to masters.
//!
//! A line is tab-separated: `system`, `sha1`, `degrees`, `day` (`# ` lines are comments).
//! `degrees` is clockwise display rotation (`90`, `180`, or `270`). Raw captured PNGs in the work
//! folder stay untouched as the console drew them; the review page rotates them for display and
//! `publish` writes losslessly rotated PNGs into masters and `--own` folders. The work folder
//! keeps Picture Disc's system ids (`ws`, `wsc`); `publish` maps them to Liner Notes' ids
//! (`wonderswan`, `wonderswancolor`).

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

use flate2::read::ZlibDecoder;
use flate2::Crc;

use crate::json::py_repr;
use crate::pixels;
use crate::systems;
use crate::verdicts::py_lines;

pub const HEADER: &str = "# Picture Disc rotate, format 1: system, sha1, degrees, day";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Rotate {
    pub system: String,
    pub sha1: String,
    pub degrees: u16,
    pub day: String,
}

impl Rotate {
    /// What one line is about: a dump.
    pub fn key(&self) -> (String, String) {
        (self.system.clone(), self.sha1.clone())
    }

    pub fn line(&self) -> String {
        format!("{}\t{}\t{}\t{}", self.system, self.sha1, self.degrees, self.day)
    }
}

fn is_sha1_lower(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_degrees(deg: u16) -> bool {
    matches!(deg, 90 | 180 | 270)
}

fn day_ok(day: &str) -> bool {
    let b = day.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if ![0, 1, 2, 3, 5, 6, 8, 9].iter().all(|&i| b[i].is_ascii_digit()) {
        return false;
    }
    let month = (b[5] - b'0') * 10 + (b[6] - b'0');
    let dom = (b[8] - b'0') * 10 + (b[9] - b'0');
    (1..=12).contains(&month) && (1..=31).contains(&dom)
}

/// The rotate lines of a text, `path` naming it in an error. Err names the first bad line.
pub fn parse(text: &str, path: &str) -> Result<Vec<Rotate>, String> {
    let mut out = Vec::new();
    for (n, line) in py_lines(text).into_iter().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() != 4 {
            return Err(format!("{path}:{}: not a rotate line: {}", n + 1, py_repr(line)));
        }
        let Ok(degrees) = cells[2].parse::<u16>() else {
            return Err(format!("{path}:{}: not a rotate line: {}", n + 1, py_repr(line)));
        };
        let r = Rotate { system: cells[0].to_string(), sha1: cells[1].to_string(), degrees, day: cells[3].to_string() };
        if r.system.is_empty() || !is_sha1_lower(&r.sha1) || !valid_degrees(r.degrees) || !day_ok(&r.day) {
            return Err(format!("{path}:{}: not a rotate line: {}", n + 1, py_repr(line)));
        }
        out.push(r);
    }
    Ok(out)
}

/// The rotate lines of a file; a missing file gives an empty list. Err names the first bad line.
pub fn read(path: &Path) -> Result<Vec<Rotate>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    parse(&text, &path.display().to_string())
}

/// Write a rotate list, sorted by system and sha1, whole or not at all.
pub fn write(path: &Path, lines: &[Rotate]) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut sorted: Vec<&Rotate> = lines.iter().collect();
    sorted.sort_by(|a, b| (&a.system, &a.sha1).cmp(&(&b.system, &b.sha1)));
    let text: Vec<String> = std::iter::once(HEADER.to_string()).chain(sorted.iter().map(|r| r.line())).collect();
    let tmp = path.with_file_name(format!("{}.tmp", path.file_name().unwrap_or_default().to_string_lossy()));
    std::fs::write(&tmp, text.join("\n") + "\n")?;
    std::fs::rename(&tmp, path)
}

/// What is wrong with a rotate list: an unknown system, a line of another system in a file named
/// for one, a bad sha1, invalid degrees, a bad day, or two lines on one dump.
pub fn check(lines: &[Rotate], system: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    for r in lines {
        if systems::get(&r.system).is_none() {
            out.push(format!("unknown system: {} {}", r.system, r.sha1));
        } else if let Some(s) = system.filter(|s| *s != r.system) {
            out.push(format!("a {} line in the {s} list: {}", r.system, r.sha1));
        }
        if !is_sha1_lower(&r.sha1) {
            out.push(format!("not a lowercase sha1: {} {}", r.system, r.sha1));
        }
        if !valid_degrees(r.degrees) {
            out.push(format!("not 90, 180 or 270 degrees: {} {} {}", r.system, r.sha1, r.degrees));
        }
        if !day_ok(&r.day) {
            out.push(format!("not a YYYY-MM-DD day: {} {} {}", r.system, r.sha1, r.day));
        }
        if !seen.insert(r.key()) {
            out.push(format!("two lines on one dump: {} {}", r.system, r.sha1));
        }
    }
    out
}

/// Add, update, or remove `(system, sha1)` in `<work>/rotate.tsv`, written atomically.
/// `degrees == 0` removes the entry; `90`, `180`, or `270` sets it.
pub fn set(work: &Path, system: &str, sha1: &str, degrees: u16, day: &str) -> Result<(), String> {
    if systems::get(system).is_none() {
        return Err(format!("unknown system: {system}"));
    }
    let sha1 = sha1.to_ascii_lowercase();
    if !is_sha1_lower(&sha1) {
        return Err(format!("not a sha1: {sha1}"));
    }
    if !matches!(degrees, 0 | 90 | 180 | 270) {
        return Err(format!("degrees must be 0, 90, 180 or 270, not {degrees}"));
    }
    if !day_ok(day) {
        return Err(format!("not a day: {day}"));
    }
    let path = work.join("rotate.tsv");
    let mut lines = read(&path)?;
    lines.retain(|r| !(r.system == system && r.sha1 == sha1));
    if degrees != 0 {
        lines.push(Rotate { system: system.to_string(), sha1, degrees, day: day.to_string() });
    }
    write(&path, &lines).map_err(|e| e.to_string())
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i32::from(a) + i32::from(b) - i32::from(c);
    let pa = (p - i32::from(a)).abs();
    let pb = (p - i32::from(b)).abs();
    let pc = (p - i32::from(c)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Rotate an `0x00RRGGBB` pixel buffer clockwise by `0`, `90`, `180`, or `270` degrees.
pub fn rotate(width: u32, height: u32, pixels: &[u32], degrees: u16) -> Result<(u32, u32, Vec<u32>), String> {
    let (w, h) = (width as usize, height as usize);
    if pixels.len() != w * h {
        return Err("pixel count doesn't match the size".into());
    }
    match degrees {
        0 => Ok((width, height, pixels.to_vec())),
        90 => {
            let mut out = vec![0u32; w * h];
            for y in 0..h {
                for x in 0..w {
                    out[x * h + (h - 1 - y)] = pixels[y * w + x];
                }
            }
            Ok((height, width, out))
        }
        180 => {
            let mut out = vec![0u32; w * h];
            for y in 0..h {
                for x in 0..w {
                    out[(h - 1 - y) * w + (w - 1 - x)] = pixels[y * w + x];
                }
            }
            Ok((width, height, out))
        }
        270 => {
            let mut out = vec![0u32; w * h];
            for y in 0..h {
                for x in 0..w {
                    out[(w - 1 - x) * h + y] = pixels[y * w + x];
                }
            }
            Ok((height, width, out))
        }
        _ => Err(format!("degrees must be 0, 90, 180 or 270, not {degrees}")),
    }
}

/// Decode a non-interlaced PNG (8-bit RGB/RGBA or 1/2/4/8-bit indexed) into `(width, height,
/// 0x00RRGGBB pixels, tEXt Comment)`.
pub fn decode_png(data: &[u8]) -> Result<(u32, u32, Vec<u32>, Option<String>), String> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("not a PNG".into());
    }
    let mut at = 8usize;
    let mut ihdr: Option<(u32, u32, u8, u8)> = None;
    let mut plte: Option<Vec<u32>> = None;
    let mut idat = Vec::new();
    let mut comment: Option<String> = None;
    while at + 12 <= data.len() {
        let n = u32::from_be_bytes(data[at..at + 4].try_into().expect("four bytes")) as usize;
        let kind = &data[at + 4..at + 8];
        let body = data.get(at + 8..at + 8 + n).ok_or("a PNG chunk is cut short or damaged")?;
        let crc_bytes = data.get(at + 8 + n..at + 12 + n).ok_or("a PNG chunk is cut short or damaged")?;
        let crc = u32::from_be_bytes(crc_bytes.try_into().expect("four bytes"));
        let mut sum = Crc::new();
        sum.update(kind);
        sum.update(body);
        if crc != sum.sum() {
            return Err("a PNG chunk is cut short or damaged".into());
        }
        match kind {
            b"IHDR" => {
                if body.len() != 13 {
                    return Err("a PNG with a bad IHDR".into());
                }
                let w = u32::from_be_bytes(body[0..4].try_into().expect("four"));
                let h = u32::from_be_bytes(body[4..8].try_into().expect("four"));
                let (depth, color, comp, filter, interlace) = (body[8], body[9], body[10], body[11], body[12]);
                if w == 0 || h == 0 || comp != 0 || filter != 0 || interlace != 0 {
                    return Err("unsupported PNG encoding".into());
                }
                ihdr = Some((w, h, depth, color));
            }
            b"PLTE" => {
                if body.len() % 3 != 0 || body.len() > 3 * 256 {
                    return Err("a PNG with a bad PLTE".into());
                }
                plte = Some(
                    body.as_chunks::<3>().0.iter().map(|c| (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2])).collect(),
                );
            }
            b"IDAT" => idat.extend_from_slice(body),
            b"tEXt" if body.starts_with(b"Comment\0") => {
                comment = Some(body[8..].iter().map(|b| char::from(*b)).collect());
            }
            b"IEND" => break,
            _ => {}
        }
        at += 12 + n;
    }
    let (w, h, depth, color) = ihdr.ok_or("a PNG with no IHDR")?;
    let (wu, hu) = (w as usize, h as usize);
    let (row_bytes, bpp) = match (color, depth) {
        (2, 8) => (wu * 3, 3usize),
        (6, 8) => (wu * 4, 4usize),
        (3, 1 | 2 | 4 | 8) => {
            if plte.is_none() {
                return Err("indexed PNG missing PLTE".into());
            }
            let bits = wu.checked_mul(usize::from(depth)).ok_or("PNG size overflow")?;
            (bits.div_ceil(8), 1usize)
        }
        _ => return Err(format!("unsupported PNG format (color={color}, depth={depth})")),
    };
    let stride = 1usize.checked_add(row_bytes).ok_or("PNG size overflow")?;
    let expected = stride.checked_mul(hu).ok_or("PNG size overflow")?;
    let mut inflated = Vec::with_capacity(expected);
    ZlibDecoder::new(idat.as_slice()).read_to_end(&mut inflated).map_err(|e| format!("bad PNG IDAT: {e}"))?;
    if inflated.len() != expected {
        return Err(format!("unexpected PNG data size: {} != {}", inflated.len(), expected));
    }
    let mut prev = vec![0u8; row_bytes];
    let mut curr = vec![0u8; row_bytes];
    let mut pixels_out = Vec::with_capacity(wu * hu);
    for y in 0..hu {
        let src = &inflated[y * stride..(y + 1) * stride];
        let filter = src[0];
        let row = &src[1..];
        for i in 0..row_bytes {
            let a = if i >= bpp { curr[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            curr[i] = match filter {
                0 => row[i],
                1 => row[i].wrapping_add(a),
                2 => row[i].wrapping_add(b),
                3 => row[i].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => row[i].wrapping_add(paeth(a, b, c)),
                _ => return Err(format!("unsupported PNG filter {filter}")),
            };
        }
        match color {
            2 => {
                for px in curr.as_chunks::<3>().0 {
                    pixels_out.push((u32::from(px[0]) << 16) | (u32::from(px[1]) << 8) | u32::from(px[2]));
                }
            }
            6 => {
                for px in curr.as_chunks::<4>().0 {
                    pixels_out.push((u32::from(px[0]) << 16) | (u32::from(px[1]) << 8) | u32::from(px[2]));
                }
            }
            3 => {
                let palette = plte.as_ref().expect("checked");
                let per = 8 / usize::from(depth);
                let mask: u8 = if depth == 8 { 0xFF } else { (1u8 << depth) - 1 };
                for x in 0..wu {
                    let byte = curr[x / per];
                    let shift = 8 - usize::from(depth) * ((x % per) + 1);
                    let idx = usize::from((byte >> shift) & mask);
                    let c = *palette.get(idx).ok_or("PNG palette index out of range")?;
                    pixels_out.push(c);
                }
            }
            _ => unreachable!(),
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    Ok((w, h, pixels_out, comment))
}

/// Losslessly rotate a PNG clockwise by `0`, `90`, `180`, or `270` degrees, preserving its
/// `tEXt Comment` credit line.
pub fn rotate_png(data: &[u8], degrees: u16) -> Result<(Vec<u8>, u32, u32), String> {
    if !matches!(degrees, 0 | 90 | 180 | 270) {
        return Err(format!("degrees must be 0, 90, 180 or 270, not {degrees}"));
    }
    let (w, h, px, comment) = decode_png(data)?;
    if degrees == 0 {
        return Ok((data.to_vec(), w, h));
    }
    let (nw, nh, rotated) = rotate(w, h, &px, degrees)?;
    let out = pixels::png(nw, nh, &rotated, comment.as_deref())?;
    Ok((out, nw, nh))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(system: &str, ch: &str, degrees: u16, day: &str) -> Rotate {
        Rotate { system: system.into(), sha1: ch.repeat(40), degrees, day: day.into() }
    }

    #[test]
    fn parse_and_errors() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let text = format!("{HEADER}\n# note\n\nws\t{a}\t270\t2026-12-21\nwsc\t{b}\t90\t2026-01-05\n");
        let got = parse(&text, "rotate.tsv").unwrap();
        assert_eq!(got, vec![row("ws", "a", 270, "2026-12-21"), row("wsc", "b", 90, "2026-01-05")]);
        assert_eq!(got[0].line(), format!("ws\t{a}\t270\t2026-12-21"));
        assert_eq!(got[0].key(), ("ws".to_string(), a.clone()));

        for bad in [
            format!("ws\t{a}\t270"),
            format!("ws\t{a}\t270\t2026-12-21\textra"),
            format!("\t{a}\t270\t2026-12-21"),
            format!("ws\t{a}\t0\t2026-12-21"),
            format!("ws\t{a}\t45\t2026-12-21"),
            format!("ws\t{a}\tabc\t2026-12-21"),
            "ws\tshort\t270\t2026-12-21".to_string(),
            format!("ws\t{}\t270\t2026-12-21", "A".repeat(40)),
            format!("ws\t{a}\t270\t2026-13-01"),
        ] {
            assert!(parse(&bad, "rotate.tsv").is_err(), "expected err for {bad:?}");
        }
    }

    #[test]
    fn check_and_set_round_trip() {
        let dir = std::env::temp_dir().join(format!("pd-rotate-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rotate.tsv");
        assert!(read(&path).unwrap().is_empty());

        let a = "a".repeat(40);
        let b = "b".repeat(40);
        assert!(check(&[row("ws", "a", 270, "2026-12-21"), row("wsc", "b", 180, "2026-12-21")], None).is_empty());
        assert_eq!(check(&[row("nope", "a", 270, "2026-12-21")], None).len(), 1);
        assert_eq!(check(&[row("ws", "a", 270, "2026-12-21")], Some("wsc")).len(), 1);
        assert_eq!(check(&[row("ws", "a", 45, "2026-12-21")], None).len(), 1);
        assert_eq!(check(&[row("ws", "a", 270, "2026-12-21"), row("ws", "a", 90, "2026-12-21")], None).len(), 1);

        assert!(set(&dir, "nope", &a, 270, "2026-12-21").is_err());
        assert!(set(&dir, "ws", "bad", 270, "2026-12-21").is_err());
        assert!(set(&dir, "ws", &a, 45, "2026-12-21").is_err());
        assert!(set(&dir, "ws", &a, 270, "2026-00-01").is_err());

        set(&dir, "wsc", &b.to_uppercase(), 90, "2026-12-21").unwrap();
        set(&dir, "ws", &a, 270, "2026-12-21").unwrap();
        assert_eq!(read(&path).unwrap(), vec![row("ws", "a", 270, "2026-12-21"), row("wsc", "b", 90, "2026-12-21")]);

        set(&dir, "ws", &a, 180, "2026-12-22").unwrap();
        assert_eq!(read(&path).unwrap(), vec![row("ws", "a", 180, "2026-12-22"), row("wsc", "b", 90, "2026-12-21")]);

        set(&dir, "ws", &a, 0, "2026-12-22").unwrap();
        assert_eq!(read(&path).unwrap(), vec![row("wsc", "b", 90, "2026-12-21")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_rotate_pixels_and_png_round_trip() {
        use flate2::write::ZlibEncoder;
        use flate2::Compression;

        let src = vec![1u32, 2, 3, 4, 5, 6];
        assert_eq!(rotate(3, 2, &src, 0).unwrap(), (3, 2, src.clone()));
        assert_eq!(rotate(3, 2, &src, 90).unwrap(), (2, 3, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(rotate(3, 2, &src, 180).unwrap(), (3, 2, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(rotate(3, 2, &src, 270).unwrap(), (2, 3, vec![3, 6, 2, 5, 1, 4]));
        assert!(rotate(3, 2, &src, 45).is_err());

        let (w90, h90, p90) = rotate(3, 2, &src, 90).unwrap();
        assert_eq!(rotate(w90, h90, &p90, 270).unwrap(), (3, 2, src));

        for count in [2usize, 4, 12, 40, 300] {
            let (w, h) = (32u32, 16u32);
            let px: Vec<u32> = (0..(w * h) as usize).map(|i| ((i % count) as u32 * 0x050307) & 0xFFFFFF).collect();
            let note = pixels::credit("ws", &"a".repeat(40));
            let encoded = pixels::png(w, h, &px, Some(&note)).unwrap();
            let (dw, dh, decoded, got_note) = decode_png(&encoded).unwrap();
            assert_eq!((dw, dh, got_note.as_deref()), (w, h, Some(note.as_str())));
            assert_eq!(decoded, px, "round-trip mismatch for {count} colours");

            let (rot, rw, rh) = rotate_png(&encoded, 270).unwrap();
            assert_eq!((rw, rh), (h, w));
            let (dw2, dh2, dec2, note2) = decode_png(&rot).unwrap();
            assert_eq!((dw2, dh2, note2.as_deref()), (h, w, Some(note.as_str())));
            assert_eq!(dec2, rotate(w, h, &px, 270).unwrap().2);

            let (same, sw, sh) = rotate_png(&encoded, 0).unwrap();
            assert_eq!((same, sw, sh), (encoded, w, h));
        }

        let (w, h) = (4u32, 5u32);
        let rgba: Vec<u8> = (0..(w * h)).flat_map(|i| [(i * 13) as u8, (i * 29) as u8, (i * 47) as u8, 255]).collect();
        let want: Vec<u32> =
            rgba.as_chunks::<4>().0.iter().map(|c| (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2])).collect();
        let stride = (w * 4) as usize;
        let mut raw = Vec::new();
        for y in 0..h as usize {
            let filter = y as u8;
            raw.push(filter);
            for i in 0..stride {
                let cur = rgba[y * stride + i];
                let a = if i >= 4 { rgba[y * stride + i - 4] } else { 0 };
                let b = if y > 0 { rgba[(y - 1) * stride + i] } else { 0 };
                let c = if y > 0 && i >= 4 { rgba[(y - 1) * stride + i - 4] } else { 0 };
                let pred = match filter {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                    4 => paeth(a, b, c),
                    _ => unreachable!(),
                };
                raw.push(cur.wrapping_sub(pred));
            }
        }
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
        std::io::Write::write_all(&mut z, &raw).unwrap();
        let idat = z.finish().unwrap();
        let mut buf = b"\x89PNG\r\n\x1a\n".to_vec();
        pixels::chunk(&mut buf, b"IHDR", &ihdr);
        pixels::chunk(&mut buf, b"IDAT", &idat);
        pixels::chunk(&mut buf, b"IEND", b"");
        let (dw, dh, dec, _) = decode_png(&buf).unwrap();
        assert_eq!((dw, dh, dec), (w, h, want));
    }
}
