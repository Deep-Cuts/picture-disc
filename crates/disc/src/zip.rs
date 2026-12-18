//! Zips by hand on flate2: reading a member, and writing the stored `.dosz` byte for byte
//! as Python 3.14's `zipfile` writes it (dos::write_dosz), so its bytes, and a DOS game's
//! frames, are the ones the first build, in Python, gave.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flate2::read::DeflateDecoder;
use flate2::Crc;

/// Characters 128 to 255 of code page 437, the zip format's own encoding of a name.
const CP437: &str =
    "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

fn cp437(raw: &[u8]) -> String {
    let high: Vec<char> = CP437.chars().collect();
    raw.iter().map(|&b| if b < 128 { b as char } else { high[b as usize - 128] }).collect()
}

/// One member as the central directory lists it.
#[derive(Clone, Debug)]
pub struct Member {
    pub name: String,
    pub flags: u16,
    pub method: u16,
    pub crc: u32,
    pub compressed: u64,
    pub size: u64,
    pub header_offset: u64,
}

impl Member {
    pub fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
}

/// A zip open for reading.
pub struct Zip {
    path: PathBuf,
    file: File,
    pub members: Vec<Member>,
}

fn bad(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("bad zip: {}", why.into()))
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}

fn le64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().expect("8 bytes"))
}

impl Zip {
    pub fn open(path: &Path) -> io::Result<Zip> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let tail_len = len.min(65_557);
        file.seek(SeekFrom::Start(len - tail_len))?;
        let mut tail = vec![0; tail_len as usize];
        file.read_exact(&mut tail)?;
        let end = (0..tail.len().saturating_sub(21))
            .rev()
            .find(|&i| &tail[i..i + 4] == b"PK\x05\x06")
            .ok_or_else(|| bad("File is not a zip file"))?;
        let mut count = le16(&tail, end + 10) as u64;
        let mut size = le32(&tail, end + 12) as u64;
        let mut offset = le32(&tail, end + 16) as u64;
        if end >= 20 && &tail[end - 20..end - 16] == b"PK\x06\x07" {
            let at = le64(&tail, end - 12);
            let mut rec = [0u8; 56];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut rec)?;
            if &rec[..4] != b"PK\x06\x06" {
                return Err(bad("no zip64 end record"));
            }
            count = le64(&rec, 32);
            size = le64(&rec, 40);
            offset = le64(&rec, 48);
        }
        // An archive with bytes before it (a self-extractor) is read where it lands.
        let concat = (len - tail_len + end as u64).saturating_sub(size + offset);
        let mut dir = vec![0; size as usize];
        file.seek(SeekFrom::Start(offset + concat))?;
        file.read_exact(&mut dir).map_err(|_| bad("Truncated central directory"))?;
        let mut members = Vec::new();
        let mut at = 0;
        for _ in 0..count {
            if at + 46 > dir.len() || &dir[at..at + 4] != b"PK\x01\x02" {
                return Err(bad("Bad magic number for central directory"));
            }
            let flags = le16(&dir, at + 8);
            let (n, e, c) = (le16(&dir, at + 28) as usize, le16(&dir, at + 30) as usize, le16(&dir, at + 32) as usize);
            let raw = dir.get(at + 46..at + 46 + n).ok_or_else(|| bad("Truncated central directory"))?;
            let mut name = if flags & 0x800 != 0 { String::from_utf8_lossy(raw).into_owned() } else { cp437(raw) };
            if let Some(nul) = name.find('\0') {
                name.truncate(nul);
            }
            let mut m = Member {
                name,
                flags,
                method: le16(&dir, at + 10),
                crc: le32(&dir, at + 16),
                compressed: le32(&dir, at + 20) as u64,
                size: le32(&dir, at + 24) as u64,
                header_offset: le32(&dir, at + 42) as u64,
            };
            let extra = dir.get(at + 46 + n..at + 46 + n + e).unwrap_or(&[]);
            zip64(&mut m, extra);
            m.header_offset += concat;
            members.push(m);
            at += 46 + n + e + c;
        }
        Ok(Zip { path: path.to_path_buf(), file, members })
    }

    /// Where a member's bytes start: after its local header.
    pub fn data_at(&mut self, m: &Member) -> io::Result<u64> {
        let mut head = [0u8; 30];
        self.file.seek(SeekFrom::Start(m.header_offset))?;
        self.file.read_exact(&mut head)?;
        if &head[..4] != b"PK\x03\x04" {
            return Err(bad(format!("no local header for {}", m.name)));
        }
        Ok(m.header_offset + 30 + le16(&head, 26) as u64 + le16(&head, 28) as u64)
    }

    /// A member's bytes, inflated and checked against its CRC.
    pub fn read(&mut self, m: &Member) -> io::Result<Vec<u8>> {
        if m.flags & 1 != 0 {
            return Err(bad(format!("{} is encrypted", m.name)));
        }
        let at = self.data_at(m)?;
        self.file.seek(SeekFrom::Start(at))?;
        let raw = (&mut self.file).take(m.compressed);
        let mut out = Vec::with_capacity(m.size as usize);
        match m.method {
            0 => raw.take(m.size).read_to_end(&mut out)?,
            8 => DeflateDecoder::new(raw).read_to_end(&mut out).map_err(|e| bad(format!("Error -3 while decompressing data: {e}")))?,
            other => return Err(bad(format!("compression method {other} not supported"))),
        };
        if out.len() as u64 != m.size {
            return Err(bad(format!("{} is cut short", m.name)));
        }
        let mut crc = Crc::new();
        crc.update(&out);
        if crc.sum() != m.crc {
            return Err(bad(format!("Bad CRC-32 for file '{}'", m.name)));
        }
        Ok(out)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn zip64(m: &mut Member, mut extra: &[u8]) {
    while extra.len() >= 4 {
        let (id, len) = (le16(extra, 0), le16(extra, 2) as usize);
        let body = extra.get(4..4 + len).unwrap_or(&[]);
        if id == 1 {
            let mut at = 0;
            for field in [&mut m.size, &mut m.compressed, &mut m.header_offset] {
                if *field == 0xFFFF_FFFF && at + 8 <= body.len() {
                    *field = le64(body, at);
                    at += 8;
                }
            }
        }
        extra = extra.get(4 + len..).unwrap_or(&[]);
    }
}

/// One file of a stored zip being written: its name and where its bytes come from.
pub struct Entry<'a> {
    pub name: &'a str,
    pub size: u64,
    pub pieces: Box<dyn Iterator<Item = io::Result<Vec<u8>>> + 'a>,
}

const LIMIT: u64 = (1 << 31) - 1; // zipfile's ZIP64_LIMIT
const DOSDATE: u16 = 1 << 5 | 1; // 1980-01-01
const DOSTIME: u16 = 0;

fn encode_name(name: &str) -> (Vec<u8>, u16) {
    if name.is_ascii() {
        (name.as_bytes().to_vec(), 0)
    } else {
        (name.as_bytes().to_vec(), 0x800)
    }
}

fn local_header(name: &[u8], flags: u16, crc: u32, size: u64, zip64: bool) -> Vec<u8> {
    let mut h = Vec::with_capacity(30 + name.len() + 20);
    let (version, shown, extra) = if zip64 {
        let mut e = vec![1, 0, 16, 0];
        e.extend_from_slice(&size.to_le_bytes());
        e.extend_from_slice(&size.to_le_bytes());
        (45u16, 0xFFFF_FFFFu32, e)
    } else {
        (20, size as u32, Vec::new())
    };
    h.extend_from_slice(b"PK\x03\x04");
    h.extend_from_slice(&[version as u8, 0]); // extract version, reserved
    for v in [flags, 0, DOSTIME, DOSDATE] {
        h.extend_from_slice(&v.to_le_bytes());
    }
    h.extend_from_slice(&crc.to_le_bytes());
    h.extend_from_slice(&shown.to_le_bytes());
    h.extend_from_slice(&shown.to_le_bytes());
    h.extend_from_slice(&(name.len() as u16).to_le_bytes());
    h.extend_from_slice(&(extra.len() as u16).to_le_bytes());
    h.extend_from_slice(name);
    h.extend_from_slice(&extra);
    h
}

/// Write a stored zip of these files, in their order, every one dated 1980-01-01 with the
/// DOS archive bit, to a seekable `out`: the bytes Python's
/// `ZipFile(out, "w", ZIP_STORED, allowZip64=True)` writes with `z.open(info, "w")`.
pub fn write_stored<W: Write + Seek>(entries: Vec<Entry>, out: &mut W) -> io::Result<()> {
    let start = out.stream_position()?;
    let mut central = Vec::new();
    let mut count = 0u64;
    for mut e in entries {
        let (name, flags) = encode_name(e.name);
        let zip64 = e.size >= 1 << 31;
        let offset = out.stream_position()? - start;
        out.write_all(&local_header(&name, flags, 0, 0, zip64))?;
        let mut crc = Crc::new();
        let mut size = 0u64;
        for piece in e.pieces.by_ref() {
            let piece = piece?;
            crc.update(&piece);
            size += piece.len() as u64;
            out.write_all(&piece)?;
        }
        if !zip64 && size > LIMIT {
            return Err(io::Error::other("File size too large, try using force_zip64"));
        }
        let end = out.stream_position()?;
        out.seek(SeekFrom::Start(start + offset))?;
        out.write_all(&local_header(&name, flags, crc.sum(), size, zip64))?;
        out.seek(SeekFrom::Start(end))?;
        let mut more = Vec::new();
        let big = size > LIMIT;
        if big {
            more.extend([size, size]);
        }
        if offset > LIMIT {
            more.push(offset);
        }
        let mut extra = Vec::new();
        if !more.is_empty() {
            extra.extend_from_slice(&1u16.to_le_bytes());
            extra.extend_from_slice(&(8 * more.len() as u16).to_le_bytes());
            for v in &more {
                extra.extend_from_slice(&v.to_le_bytes());
            }
        }
        let version: u16 = if !more.is_empty() || zip64 { 45 } else { 20 };
        let shown = if big { 0xFFFF_FFFF } else { size as u32 };
        central.extend_from_slice(b"PK\x01\x02");
        central.push(version as u8);
        central.push(0); // create_system: MS-DOS
        for v in [version, flags, 0, DOSTIME, DOSDATE] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&crc.sum().to_le_bytes());
        central.extend_from_slice(&shown.to_le_bytes());
        central.extend_from_slice(&shown.to_le_bytes());
        for v in [name.len() as u16, extra.len() as u16, 0, 0, 0] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&0x20u32.to_le_bytes()); // the DOS archive bit, nothing else
        central.extend_from_slice(&(if offset > LIMIT { 0xFFFF_FFFF } else { offset as u32 }).to_le_bytes());
        central.extend_from_slice(&name);
        central.extend_from_slice(&extra);
        count += 1;
    }
    let dir_at = out.stream_position()? - start;
    out.write_all(&central)?;
    let dir_size = central.len() as u64;
    if count > 0xFFFF || dir_at > LIMIT || dir_size > LIMIT {
        let rec_at = out.stream_position()? - start;
        let mut r = b"PK\x06\x06".to_vec();
        r.extend_from_slice(&44u64.to_le_bytes());
        r.extend_from_slice(&45u16.to_le_bytes());
        r.extend_from_slice(&45u16.to_le_bytes());
        r.extend_from_slice(&0u32.to_le_bytes());
        r.extend_from_slice(&0u32.to_le_bytes());
        for v in [count, count, dir_size, dir_at] {
            r.extend_from_slice(&v.to_le_bytes());
        }
        r.extend_from_slice(b"PK\x06\x07");
        r.extend_from_slice(&0u32.to_le_bytes());
        r.extend_from_slice(&rec_at.to_le_bytes());
        r.extend_from_slice(&1u32.to_le_bytes());
        out.write_all(&r)?;
    }
    let mut end = b"PK\x05\x06".to_vec();
    for v in [0u16, 0, count.min(0xFFFF) as u16, count.min(0xFFFF) as u16] {
        end.extend_from_slice(&v.to_le_bytes());
    }
    end.extend_from_slice(&(dir_size.min(0xFFFF_FFFF) as u32).to_le_bytes());
    end.extend_from_slice(&(dir_at.min(0xFFFF_FFFF) as u32).to_le_bytes());
    end.extend_from_slice(&0u16.to_le_bytes());
    out.write_all(&end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn stored_as_python_writes_it() {
        // dosz of {"A.EXE": b"MZhello", "SUB/B.TXT": b"world\n"}, as Python 3.14 writes it.
        let want = unhex("504b030414000000000000002100cdb197e5070000000700000005000000412e4558454d5a68656c6c6f504b030414000000000000002100a86138dd0600000006000000090000005355422f422e545854776f726c640a504b0102140014000000000000002100cdb197e50700000007000000050000000000000000002000000000000000412e455845504b0102140014000000000000002100a86138dd060000000600000009000000000000000000200000002a0000005355422f422e545854504b050600000000020002006a000000570000000000");
        let files: [(&str, &[u8]); 2] = [("A.EXE", b"MZhello"), ("SUB/B.TXT", b"world\n")];
        let entries =
            files.iter().map(|(n, d)| Entry { name: n, size: d.len() as u64, pieces: Box::new(std::iter::once(Ok(d.to_vec()))) }).collect();
        let mut out = io::Cursor::new(Vec::new());
        write_stored(entries, &mut out).unwrap();
        assert_eq!(out.into_inner(), want);
    }

    #[test]
    fn reads_deflated_and_names() {
        // Python 3.14: x/Y.txt deflated, a folder d/, and é.TXT with the UTF-8 flag.
        let data = unhex("504b03041400000008001668915d84b8c4d0090000002c01000007000000782f592e7478744b4c4a4e1c45c42100504b03041400000008001668915d00000000020000000000000002000000642f0300504b03041400000808001668915d27ae00f5030000000100000006000000c3a92e5458542b0400504b010214031400000008001668915d84b8c4d0090000002c010000070000000000000000000000800100000000782f592e747874504b010214031400000008001668915d000000000200000000000000020000000000000000001000fd412e000000642f504b010214031400000808001668915d27ae00f50300000001000000060000000000000000000000800150000000c3a92e545854504b0506000000000300030099000000770000000000");
        let dir = std::env::temp_dir().join(format!("pd-zip-test-{}", std::process::id()));
        std::fs::write(&dir, &data).unwrap();
        let mut z = Zip::open(&dir).unwrap();
        let names: Vec<String> = z.members.iter().map(|m| m.name.clone()).collect();
        assert_eq!(names, ["x/Y.txt", "d/", "é.TXT"]);
        assert!(z.members[1].is_dir());
        let m = z.members[0].clone();
        assert_eq!(z.read(&m).unwrap(), b"abc".repeat(100));
        let m = z.members[2].clone();
        assert_eq!(z.read(&m).unwrap(), b"q");
        std::fs::remove_file(&dir).unwrap();
        assert_eq!(cp437(b"\x82\xe1"), "éß");
    }
}
