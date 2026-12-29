//! SAM Coupe disks MAME's driver reads or boots none of, as the MGT image it does: a SAD image,
//! an Extended CPC DSK (SamDisk's), either in a zip, and a disk with no DOS on it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::zip::Zip;

const DISK: usize = 819_200;
const SECTOR: usize = 512;
/// Data bytes of a file's sector: the last two point at the next one.
const DATA: usize = SECTOR - 2;
/// The directory: the first four tracks of side 0, 20 entries a track.
const ENTRIES: usize = 80;
const ENTRY: usize = 256;
/// A directory entry's type for a BASIC program.
const BASIC: u8 = 16;
/// Where the ROM's BOOT loads a DOS from: 20 sectors on from track 4, sector 1.
const DOS_SECTORS: usize = 20;
/// The header a CODE file of SAMDOS's 10,000 bytes opens with: type, length, start, pages.
const DOS_HEADER: [u8; 9] = [0x13, 0x10, 0x27, 0x09, 0x80, 0xff, 0xff, 0x00, 0x7d];

/// The dump at `path`, read as `data`, as an MGT image. None if it is none of the above.
pub(super) fn disk(data: &[u8], path: &Path) -> Option<Vec<u8>> {
    if data.starts_with(b"PK\x03\x04") {
        let mut zip = Zip::open(path).ok()?;
        let images: Vec<_> = zip.members.iter().filter(|m| image_name(&m.name)).cloned().collect();
        let [member] = images.as_slice() else { return None };
        return image(&zip.read(member).ok()?);
    }
    image(data)
}

fn image_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".dsk", ".mgt", ".sad"].iter().any(|e| name.ends_with(e))
}

fn image(data: &[u8]) -> Option<Vec<u8>> {
    if data.starts_with(b"Aley's disk backup") {
        return from_sad(data);
    }
    if data.starts_with(b"EXTENDED CPC DSK") {
        return from_edsk(data);
    }
    (data.len() == DISK).then(|| data.to_vec())
}

/// A SAD image (a 22-byte header, then one side after the other) as MGT (the sides of each
/// track together).
fn from_sad(sad: &[u8]) -> Option<Vec<u8>> {
    let header = sad.get(..22)?;
    let (sides, tracks, sectors) = (header[18] as usize, header[19] as usize, header[20] as usize);
    let track = sectors * header[21] as usize * 64;
    let body = sad.get(22..22 + sides * tracks * track)?;
    let order = (0..tracks).flat_map(|t| (0..sides).map(move |s| (s * tracks + t) * track));
    Some(order.flat_map(|at| &body[at..at + track]).copied().collect())
}

/// An Extended CPC DSK of the SAM's two sides of ten 512-byte sectors. Its first 80 tracks are
/// read: some are written with 82.
fn from_edsk(dsk: &[u8]) -> Option<Vec<u8>> {
    if *dsk.get(0x30)? < 80 || *dsk.get(0x31)? != 2 {
        return None;
    }
    let mut out = vec![0; DISK];
    let mut at = 256;
    for track in 0..160 {
        let size = *dsk.get(0x34 + track)? as usize * 256;
        if size == 0 {
            continue;
        }
        let head = dsk.get(at..at + 256).filter(|h| h.starts_with(b"Track-Info"))?;
        let mut data = at + 256;
        for n in 0..head[0x15] as usize {
            let info = head.get(0x18 + n * 8..0x20 + n * 8)?;
            let len = u16::from_le_bytes([info[6], info[7]]) as usize;
            let id = info[2] as usize;
            if (1..=10).contains(&id) && len >= SECTOR {
                let to = track * 10 * SECTOR + (id - 1) * SECTOR;
                out[to..to + SECTOR].copy_from_slice(dsk.get(data..data + SECTOR)?);
            }
            data += len;
        }
        at += size;
    }
    Some(out)
}

/// A sector as the disk numbers it: (track, 0 to 79 on side 0 and 128 up on side 1, sector).
type At = (u8, u8);

fn offset((track, sector): At) -> Option<usize> {
    let (cylinder, side) = ((track & 0x7f) as usize, (track >> 7) as usize);
    (cylinder < 80 && (1..=10).contains(&sector)).then(|| cylinder * 20 * SECTOR + side * 10 * SECTOR + (sector as usize - 1) * SECTOR)
}

/// Every sector a file may lie in, in the order an entry's map numbers them.
fn data_sectors() -> impl Iterator<Item = At> {
    (4..80u8).chain(128..208).flat_map(|t| (1..=10).map(move |s| (t, s)))
}

fn dos_area() -> impl Iterator<Item = At> {
    data_sectors().take(DOS_SECTORS)
}

/// Whether the ROM's BOOT finds a DOS: "BOOT" at byte 256 of the first data sector, in either
/// case and with or without bit 7.
pub(super) fn has_dos(mgt: &[u8]) -> bool {
    let at = offset((4, 1)).map(|o| o + 256);
    at.and_then(|o| mgt.get(o..o + 4)).is_some_and(|sig| sig.iter().zip(b"BOOT").all(|(a, b)| a & 0x5f == *b))
}

/// The disk with its first BASIC starter also listed as "AUTO", for a DOS (SAMDOS, MasterDOS)
/// that runs only a file of that name. None if it has one already, has another DOS, or has no
/// program that starts itself.
pub(super) fn add_auto(mgt: &[u8], samdos: bool) -> Option<Vec<u8>> {
    let entry = |n: usize| n / 20 * 20 * SECTOR + (n % 20) * ENTRY;
    let entries = || (0..ENTRIES).map(entry).filter_map(|at| mgt.get(at..at + ENTRY).map(|e| (at, e)));
    let name = |e: &[u8]| String::from_utf8_lossy(&e[1..11]).to_ascii_uppercase();
    // The DOS is the file BOOT loads, at the first data sector.
    let dos = entries().find(|(_, e)| e[0] != 0 && (e[13], e[14]) == (4, 1)).map(|(_, e)| name(e));
    // A DOS `add_dos` put there has no entry of its own.
    if !samdos && !dos.is_some_and(|d| d.starts_with("SAMDOS") || d.starts_with("MDOS")) {
        return None;
    }
    let basic: Vec<_> = entries().filter(|(_, e)| e[0] & 0x3f == BASIC).collect();
    if basic.iter().any(|(_, e)| name(e).starts_with("AUTO")) {
        return None;
    }
    // Byte 242 is 0xff for a program with no line to start at.
    let starts: Vec<_> = basic.iter().filter(|(_, e)| e[242] != 0xff).collect();
    let (from, _) = starts.iter().find(|(_, e)| name(e).starts_with("MENU")).or(starts.first())?;
    let (to, _) = entries().find(|(_, e)| e[0] == 0)?;
    let mut out = mgt.to_vec();
    out.copy_within(*from..*from + ENTRY, to);
    out[to + 1..to + 11].copy_from_slice(b"AUTO      ");
    Some(out)
}

/// The disk with `dos` (samdos2) where BOOT loads it from, what lay there moved to free sectors.
/// None if there is no room.
pub(super) fn add_dos(mgt: &[u8], dos: &[u8]) -> Option<Vec<u8>> {
    if mgt.len() != DISK || dos.len() + DOS_HEADER.len() > DOS_SECTORS * DATA {
        return None;
    }
    let mut out = mgt.to_vec();
    let entry = |n: usize| n / 20 * 20 * SECTOR + (n % 20) * ENTRY;
    // Each file's sectors, followed from its entry for as many as it says.
    let mut used = BTreeSet::new();
    for n in 0..ENTRIES {
        let e = &mgt[entry(n)..entry(n) + ENTRY];
        if e[0] == 0 {
            continue;
        }
        let mut at = (e[13], e[14]);
        for _ in 0..u16::from_be_bytes([e[11], e[12]]) {
            let Some(o) = offset(at) else { break };
            if !used.insert(at) {
                break;
            }
            at = (mgt[o + DATA], mgt[o + DATA + 1]);
        }
    }
    let area: BTreeSet<At> = dos_area().collect();
    let mut free = data_sectors().filter(|s| !area.contains(s) && !used.contains(s));
    let mut moved = BTreeMap::new();
    for from in dos_area().filter(|s| used.contains(s)) {
        let to = free.next()?;
        out.copy_within(offset(from)?..offset(from)? + SECTOR, offset(to)?);
        moved.insert(from, to);
    }
    let repoint = |out: &mut [u8], o: usize| {
        if let Some(&(t, s)) = moved.get(&(out[o], out[o + 1])) {
            (out[o], out[o + 1]) = (t, s);
        }
    };
    for &sector in &used {
        let now = *moved.get(&sector).unwrap_or(&sector);
        repoint(&mut out, offset(now)? + DATA);
    }
    let index: BTreeMap<At, usize> = data_sectors().enumerate().map(|(i, s)| (s, i)).collect();
    for n in 0..ENTRIES {
        let e = entry(n);
        if out[e] == 0 {
            continue;
        }
        repoint(&mut out, e + 13);
        for (from, to) in &moved {
            let (a, b) = (index[from], index[to]);
            if out[e + 15 + a / 8] & (1 << (a % 8)) != 0 {
                out[e + 15 + a / 8] &= !(1 << (a % 8));
                out[e + 15 + b / 8] |= 1 << (b % 8);
            }
        }
    }
    let file: Vec<u8> = DOS_HEADER.iter().chain(dos).copied().collect();
    let area: Vec<At> = dos_area().collect();
    for (i, &sector) in area.iter().enumerate() {
        let o = offset(sector)?;
        out[o..o + SECTOR].fill(0);
        let part = file.get(i * DATA..).unwrap_or(&[]);
        let part = &part[..part.len().min(DATA)];
        out[o..o + part.len()].copy_from_slice(part);
        if let Some(&(t, s)) = area.get(i + 1) {
            (out[o + DATA], out[o + DATA + 1]) = (t, s);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raw_disk_named_sad_is_taken_as_mgt() {
        let raw = vec![7u8; DISK];
        assert_eq!(image(&raw), Some(raw.clone()));
        assert_eq!(image(&raw[..1000]), None);
    }

    /// CMS's Games Collection is an Extended CPC DSK of 82 tracks (2026-12-29).
    #[test]
    fn an_extended_dsk_of_more_than_80_tracks_is_read() {
        let mut dsk = vec![0u8; 256];
        dsk[..16].copy_from_slice(b"EXTENDED CPC DSK");
        (dsk[0x30], dsk[0x31]) = (82, 2);
        assert_eq!(image(&dsk), Some(vec![0; DISK]));
    }

    /// Navy Seals and its like have a program and no DOS, so BOOT said "53 No DOS" and 15 dumps
    /// gave no picture (2026-12-29).
    #[test]
    fn a_dos_goes_on_a_disk_without_one_and_the_files_there_move() {
        let mut disk = vec![0u8; DISK];
        // A file of 30 sectors from track 4, sector 1, so it fills the DOS's place and more.
        let sectors: Vec<At> = data_sectors().take(30).collect();
        disk[0] = 0x13;
        disk[11..13].copy_from_slice(&30u16.to_be_bytes());
        (disk[13], disk[14]) = sectors[0];
        for (i, &s) in sectors.iter().enumerate() {
            let o = offset(s).unwrap();
            disk[o..o + DATA].fill(i as u8 + 1);
            (disk[o + DATA], disk[o + DATA + 1]) = sectors.get(i + 1).copied().unwrap_or((0, 0));
            disk[15 + i / 8] |= 1 << (i % 8);
        }
        assert!(!has_dos(&disk));
        let mut dos = vec![0u8; 10_000];
        dos[247..251].copy_from_slice(b"BOO\xd4");
        let out = add_dos(&disk, &dos).unwrap();
        assert!(has_dos(&out));
        let mut at = (out[13], out[14]);
        let mut read = Vec::new();
        for i in 0..30usize {
            let o = offset(at).unwrap();
            read.push(out[o]);
            assert!(!dos_area().any(|d| d == at), "sector {i} left in the DOS's place");
            let bit = data_sectors().position(|s| s == at).unwrap();
            assert!(out[15 + bit / 8] & (1 << (bit % 8)) != 0);
            at = (out[o + DATA], out[o + DATA + 1]);
        }
        assert_eq!(read, (1..=30).collect::<Vec<u8>>());
    }

    /// Hare and Hedgehog, LCD Games, Quadrato and Zenith Graphics stopped at "101 no AUTO*
    /// file" and gave no picture (2026-12-29).
    #[test]
    fn a_disk_with_no_auto_file_starts_its_menu() {
        let mut disk = vec![0u8; DISK];
        for (n, kind, name, track) in [(0, 19, "samdos2   ", 4), (1, BASIC, "first     ", 6), (2, BASIC, "MENU      ", 7)] {
            let e = n * ENTRY;
            (disk[e], disk[e + 13], disk[e + 14]) = (kind, track, 1);
            disk[e + 1..e + 11].copy_from_slice(name.as_bytes());
        }
        let out = add_auto(&disk, false).unwrap();
        let added = &out[3 * ENTRY..4 * ENTRY];
        assert_eq!((added[0], &added[1..11], added[13]), (BASIC, b"AUTO      ".as_slice(), 7));
        assert_eq!(add_auto(&out, false), None);
        // Another DOS runs what it likes.
        disk[1..11].copy_from_slice(b"DOS       ");
        assert_eq!(add_auto(&disk, false), None);
        // LCD Games had no DOS at all: the one added has no entry to name it.
        disk[0] = 0;
        assert!(add_auto(&disk, true).is_some());
    }
}
