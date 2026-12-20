//! A CD made from a dump's own files (a script's `cd`).
//!
//! Many a game on CD is kept as a folder: its files copied off the disc, the disc itself gone.
//! The game still asks DOS's CD driver (MSCDEX) for its disc, or looks for drive D. `image`
//! makes an ISO 9660 image of those files, with the label the game looks for, which the runner
//! puts beside them and mounts as any other CD image. The files aren't held in memory: the image
//! is a Data::Joined of the parts it is made of.

use super::*;

/// The image's name in the files the core gets.
pub const NAME: &str = "PDCD.ISO";
const SECTOR: u64 = 2048;

/// Bytes made of others put end to end: read a part at a time, never whole.
#[derive(Debug, PartialEq, Eq)]
pub struct Joined {
    /// Where each part starts, and the part.
    parts: Vec<(u64, Data)>,
    size: u64,
}

impl Joined {
    pub fn new(data: Vec<Data>) -> Joined {
        let (mut parts, mut size) = (Vec::with_capacity(data.len()), 0);
        for d in data.into_iter().filter(|d| !d.is_empty()) {
            let at = size;
            size += d.len();
            parts.push((at, d));
        }
        Joined { parts, size }
    }

    pub fn len(&self) -> u64 {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    /// Bytes `start..end`, inside the whole.
    pub fn slice(&self, start: u64, end: u64) -> io::Result<Vec<u8>> {
        let mut out = Vec::with_capacity((end - start) as usize);
        let from = self.parts.partition_point(|(at, d)| at + d.len() <= start);
        for (at, d) in self.parts[from..].iter().take_while(|(at, _)| *at < end) {
            out.extend(d.slice(start.saturating_sub(*at), end - at)?);
        }
        Ok(out)
    }
}

/// A folder as the image holds it: its names, each a file's path in `files` or a folder's number.
#[derive(Default)]
struct Folder<'a> {
    entries: BTreeMap<String, Entry<'a>>,
    parent: usize,
    lba: u64,
}

enum Entry<'a> {
    File(&'a Data, u64),
    Folder(usize),
}

/// A name as a level 1 disc may hold it, 8 characters and 3, not in `taken`.
fn short(name: &str, taken: &BTreeMap<String, Entry>) -> String {
    let clean = |s: &str| -> String { s.chars().filter(|c| c.is_ascii_graphic() && !"./\\;:*?\"<>|".contains(*c)).collect() };
    let (stem, ext) = name.rsplit_once('.').map_or((name, ""), |(s, e)| (s, e));
    let (stem, ext) = (clean(stem), clean(ext));
    let ext: String = ext.chars().take(3).collect();
    let made = |stem: &str| if ext.is_empty() { stem.to_string() } else { format!("{stem}.{ext}") };
    let whole = made(&stem);
    if stem.len() <= 8 && !stem.is_empty() && !taken.contains_key(&whole) {
        return whole;
    }
    (1..)
        .map(|n| made(&format!("{}~{n}", stem.chars().take(7 - n.to_string().len()).collect::<String>())))
        .find(|n| !taken.contains_key(n))
        .expect("a free name")
}

fn both16(n: u16) -> [u8; 4] {
    let (l, b) = (n.to_le_bytes(), n.to_be_bytes());
    [l[0], l[1], b[0], b[1]]
}

fn both32(n: u32) -> [u8; 8] {
    let mut out = [0; 8];
    out[..4].copy_from_slice(&n.to_le_bytes());
    out[4..].copy_from_slice(&n.to_be_bytes());
    out
}

/// A directory record; every file is dated 1990-01-01, the day the machine's clock is set to.
fn record(name: &[u8], lba: u64, size: u64, folder: bool) -> Vec<u8> {
    let pad = name.len().is_multiple_of(2);
    let mut r = vec![(33 + name.len() + pad as usize) as u8, 0];
    r.extend(both32(lba as u32));
    r.extend(both32(size as u32));
    r.extend([90, 1, 1, 0, 0, 0, 0, if folder { 2 } else { 0 }, 0, 0]);
    r.extend(both16(1));
    r.push(name.len() as u8);
    r.extend(name);
    r.resize(r.len() + pad as usize, 0);
    r
}

/// A folder's records, none across a sector's end, padded to whole sectors.
fn listing(folders: &[Folder], n: usize, sizes: &[u64]) -> Vec<u8> {
    let f = &folders[n];
    let mut rows = vec![record(&[0], f.lba, sizes[n], true), record(&[1], folders[f.parent].lba, sizes[f.parent], true)];
    for (name, e) in &f.entries {
        rows.push(match e {
            Entry::File(d, lba) => {
                record(format!("{name}{};1", if name.contains('.') { "" } else { "." }).as_bytes(), *lba, d.len(), false)
            }
            Entry::Folder(k) => record(name.as_bytes(), folders[*k].lba, sizes[*k], true),
        });
    }
    let mut out: Vec<u8> = Vec::new();
    for r in rows {
        let left = SECTOR as usize - out.len() % SECTOR as usize;
        if r.len() > left {
            out.resize(out.len() + left, 0);
        }
        out.extend(r);
    }
    out.resize(out.len().next_multiple_of(SECTOR as usize), 0);
    out
}

fn path_table(folders: &[Folder], names: &[Vec<u8>], big: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for (f, name) in folders.iter().zip(names) {
        out.extend([name.len() as u8, 0]);
        let (lba, parent) = (f.lba as u32, f.parent as u16 + 1);
        if big {
            out.extend(lba.to_be_bytes());
            out.extend(parent.to_be_bytes());
        } else {
            out.extend(lba.to_le_bytes());
            out.extend(parent.to_le_bytes());
        }
        out.extend(name);
        out.resize(out.len().next_multiple_of(2), 0);
    }
    out
}

/// An ISO 9660 image of the files in `folder` of a dump ("" for all of them), its volume named
/// `label`. An Error::Value when the folder holds none.
pub fn image(files: &Files, folder: &str, label: &str) -> Result<Data, Error> {
    let inside = if folder.is_empty() { String::new() } else { format!("{folder}/") };
    // Folder by folder, a parent before its own, as the path table wants them.
    let mut folders: Vec<Folder> = vec![Folder::default()];
    let mut names: Vec<Vec<u8>> = vec![vec![0]];
    let mut known: BTreeMap<String, usize> = BTreeMap::from([(String::new(), 0)]);
    let mut paths: Vec<(&str, &Data)> = files.iter().filter_map(|(n, d)| Some((n.strip_prefix(&inside)?, d))).collect();
    if paths.is_empty() {
        return Err(Error::Value(format!("no files in {folder} to make a CD of")));
    }
    paths.sort_by_key(|(p, _)| (p.matches('/').count(), *p));
    for (path, data) in paths {
        let (above, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut at = 0;
        let mut whole = String::new();
        for part in above.split('/').filter(|p| !p.is_empty()) {
            whole = format!("{whole}/{part}");
            at = match known.get(&whole) {
                Some(&k) => k,
                None => {
                    let k = folders.len();
                    let short = short(part, &folders[at].entries);
                    names.push(short.clone().into_bytes());
                    folders[at].entries.insert(short, Entry::Folder(k));
                    folders.push(Folder { parent: at, ..Folder::default() });
                    known.insert(whole.clone(), k);
                    k
                }
            };
        }
        let name = short(name, &folders[at].entries);
        folders[at].entries.insert(name, Entry::File(data, 0));
    }
    // Where everything goes: 16 empty sectors, the volume, its end, two path tables, the folders, the files.
    let sizes: Vec<u64> = (0..folders.len()).map(|n| listing(&folders, n, &vec![0; folders.len()]).len() as u64).collect();
    let table = path_table(&folders, &names, false).len() as u64;
    let tables = table.div_ceil(SECTOR);
    let mut next = 18 + 2 * tables;
    for (f, size) in folders.iter_mut().zip(&sizes) {
        f.lba = next;
        next += size / SECTOR;
    }
    let mut contents: Vec<Data> = Vec::new();
    for f in &mut folders {
        for e in f.entries.values_mut() {
            if let Entry::File(d, lba) = e {
                *lba = next;
                next += d.len().div_ceil(SECTOR);
                contents.push(d.clone());
                contents.push(Data::Bytes(vec![0; (d.len().next_multiple_of(SECTOR) - d.len()) as usize]));
            }
        }
    }
    let mut head = vec![0; 16 * SECTOR as usize];
    head.extend(volume(&folders[0], sizes[0], next, table, tables, label));
    head.extend(b"\xffCD001\x01");
    head.resize(18 * SECTOR as usize, 0);
    for big in [false, true] {
        head.extend(path_table(&folders, &names, big));
        head.resize(head.len().next_multiple_of(SECTOR as usize), 0);
    }
    for n in 0..folders.len() {
        head.extend(listing(&folders, n, &sizes));
    }
    contents.insert(0, Data::Bytes(head));
    Ok(Data::Joined(Arc::new(Joined::new(contents))))
}

/// The primary volume descriptor.
fn volume(root: &Folder, size: u64, sectors: u64, table: u64, tables: u64, label: &str) -> Vec<u8> {
    let mut v = b"\x01CD001\x01\x00".to_vec();
    let text = |v: &mut Vec<u8>, s: &str, n: usize| v.extend(s.bytes().chain(std::iter::repeat(b' ')).take(n));
    text(&mut v, "", 32);
    text(&mut v, label, 32);
    v.extend([0; 8]);
    v.extend(both32(sectors as u32));
    v.extend([0; 32]);
    for n in [1, 1, SECTOR as u16] {
        v.extend(both16(n));
    }
    v.extend(both32(table as u32));
    v.extend(18u32.to_le_bytes());
    v.extend([0; 4]);
    v.extend((18 + tables as u32).to_be_bytes());
    v.extend([0; 4]);
    v.extend(record(&[0], root.lba, size, true));
    text(&mut v, "", 128 * 4 + 37 * 3);
    for _ in 0..4 {
        v.extend(b"1990010100000000\x00");
    }
    v.extend([1, 0]);
    v.resize(SECTOR as usize, 0);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_and_read() {
        let mut files = Files::new();
        for k in 0..60 {
            files.insert(format!("CD/ART/PIC{k}.DAT"), Data::Bytes(vec![k as u8; 3000 + k]));
        }
        files.insert("CD/GAME.EXE".into(), Data::Bytes(b"MZ game".to_vec()));
        files.insert("CD/EMPTY".into(), Data::Bytes(Vec::new()));
        files.insert("CD/ART/DEEP/A LONG NAME.TEXT".into(), Data::Bytes(b"long".to_vec()));
        files.insert("CD/ART/DEEP/A LONG NAMED.TEXT".into(), Data::Bytes(b"longer".to_vec()));
        files.insert("PLAY.EXE".into(), Data::Bytes(b"MZ".to_vec()));
        let iso = image(&files, "CD", "THE GAME").unwrap();
        assert_eq!(iso.len() % SECTOR, 0);
        let whole = iso.whole().unwrap();
        assert_eq!(whole.len() as u64, iso.len());
        assert_eq!(iso.pieces().map(|p| p.unwrap()).collect::<Vec<_>>().concat(), whole);
        assert_eq!(&whole[16 * 2048 + 40..16 * 2048 + 49], b"THE GAME ");
        assert_eq!(u32::from_le_bytes(whole[16 * 2048 + 80..16 * 2048 + 84].try_into().unwrap()) as u64 * SECTOR, iso.len());
        let back = images::iso_files(&iso, 2048, 0).unwrap();
        assert_eq!(back.len(), 64);
        assert_eq!(back["ART/PIC59.DAT"].whole().unwrap(), vec![59; 3059]);
        assert_eq!(back["GAME.EXE"].whole().unwrap(), b"MZ game");
        assert!(back["EMPTY"].is_empty());
        assert_eq!(back["ART/DEEP/ALONGN~1.TEX"].whole().unwrap(), b"long");
        assert_eq!(back["ART/DEEP/ALONGN~2.TEX"].whole().unwrap(), b"longer");
        assert!(image(&files, "NONE", "").is_err());
        assert_eq!(images::iso_files(&image(&files, "", "").unwrap(), 2048, 0).unwrap().len(), 65);
    }
}
