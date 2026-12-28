//! The files on a DOS game's disk images: a CD's ISO 9660 and a floppy's FAT.
//!
//! A DOS game may come on its disks rather than as files: a CD image (`.iso`, or a `.cue` with
//! its `.bin` tracks) or a floppy image (`.img`, `.ima`), alone or beside the files an install
//! left. DOSBox Pure mounts them (dos.rs writes the IMGMOUNT lines), but the start rules need to
//! know what is on them: which program to start, and which programs DOS.dat may name. This reads
//! them, in memory, with no tool: the ISO 9660 directories of a CD's data track (2048 bytes a
//! sector, or 2352 with 16 or 24 bytes before each sector's data on a raw track), and the FAT12
//! or FAT16 directories of a floppy (or of the first partition of a hard disk image). Anything
//! else is an error: the image is mounted all the same, and only its files go unread.

use std::collections::{BTreeSet, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::dos::{Data, Error, Files, BIG};

/// The floppy sizes DOSBox mounts as a floppy (its DiskGeometryList, in KB): 160K to 2.88M.
const FLOPPY_KB: [u64; 15] = [160, 180, 200, 320, 360, 400, 640, 720, 800, 1200, 1440, 1680, 1722, 1840, 2880];
/// Files read from one image at most: a bad directory can't loop for ever.
const MOST_FILES: usize = 4096;

fn value<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error::Value(why.into()))
}

/// Whether an image this many bytes is a floppy by its size, as DOSBox takes one, also
/// with a spare 1 KB at the end.
pub fn floppy(size: u64) -> bool {
    FLOPPY_KB.iter().any(|kb| size == kb * 1024 || size == kb * 1024 + 1024)
}

/// A name on an image as DOS sees it.
fn dos_name(raw: &[u8]) -> String {
    latin1(raw).to_uppercase()
}

fn le16(b: &[u8], at: usize) -> Result<u16, Error> {
    match b.get(at..at + 2) {
        Some(x) => Ok(u16::from_le_bytes([x[0], x[1]])),
        None => value("the image's tables end early"),
    }
}

fn le32(b: &[u8], at: usize) -> Result<u32, Error> {
    Ok(le16(b, at)? as u32 | (le16(b, at + 2)? as u32) << 16)
}

// -- CDs --------------------------------------------------------------------------------

/// A data track's 2048-byte sectors: an ISO's own, or a raw track's (`size` 2352 bytes a
/// sector, the data `skip` bytes in).
#[derive(Debug, PartialEq, Eq)]
pub struct Track {
    data: Data,
    size: u64,
    skip: u64,
}

impl Track {
    /// `length` bytes of the track's data from sector `lba` on; InvalidData when the image
    /// ends before they do.
    pub fn read(&self, lba: u64, length: u64) -> io::Result<Vec<u8>> {
        let out = if self.size == 2048 {
            self.data.slice(lba * 2048, lba * 2048 + length)?
        } else {
            let count = length.div_ceil(2048);
            let block = self.data.slice(lba * self.size, (lba + count) * self.size)?; // one read, then its sectors' data
            let mut out = Vec::with_capacity((count * 2048) as usize);
            for n in 0..count {
                let at = ((n * self.size + self.skip) as usize).min(block.len());
                out.extend_from_slice(&block[at..(at + 2048).min(block.len())]);
            }
            out.truncate(length as usize);
            out
        };
        if out.len() as u64 != length {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the image ends before a file does"));
        }
        Ok(out)
    }

    fn take(&self, lba: u64, length: u64) -> Result<Vec<u8>, Error> {
        self.read(lba, length).map_err(|e| match e.kind() {
            io::ErrorKind::InvalidData => Error::Value(e.to_string()),
            _ => Error::Io(e),
        })
    }
}

/// A file on the track: its bytes, or for one of BIG or more a stand-in that reads them as
/// needed (an ISO's left on disk is a Data::OnDisk of its own, any other a Data::Part), so a
/// CD's films and sounds aren't read to find its programs.
fn part(track: &Arc<Track>, lba: u64, length: u64) -> Result<Data, Error> {
    if length < BIG {
        return Ok(Data::Bytes(track.take(lba, length)?));
    }
    if let (2048, Data::OnDisk { path, at, size }) = (track.size, &track.data) {
        if lba * 2048 + length > *size {
            return value("the image ends before a file does");
        }
        return Ok(Data::OnDisk { path: path.clone(), at: at + lba * 2048, size: length });
    }
    Ok(Data::Part { track: track.clone(), lba, size: length })
}

/// The files of an ISO 9660 data track by their DOS paths: an ISO's whole bytes, or a raw
/// track's with its sector `size` and the `skip` before each sector's data. An Error::Value
/// when there is no ISO 9660 volume.
pub fn iso_files(data: &Data, size: u64, skip: u64) -> Result<Files, Error> {
    let track = Arc::new(Track { data: data.clone(), size, skip });
    let pvd = track.take(16, 2048)?;
    if &pvd[1..6] != b"CD001" || pvd[0] != 1 {
        return value("no ISO 9660 volume");
    }
    let root = &pvd[156..190];
    let mut out = Files::new();
    let mut todo = vec![(String::new(), le32(root, 2)? as u64, le32(root, 10)? as u64)];
    let mut seen = BTreeSet::new();
    while let Some((folder, lba, length)) = todo.pop() {
        if !seen.insert(lba) {
            continue;
        }
        let block = track.take(lba, length)?;
        let mut at = 0;
        while at < block.len() {
            let n = block[at] as usize;
            if n == 0 {
                at = (at / 2048 + 1) * 2048; // records don't cross a sector: the rest of this one is empty
                continue;
            }
            let rec = &block[at..(at + n).min(block.len())];
            at += n;
            if rec.len() < 34 {
                break;
            }
            let name = &rec[33..(33 + rec[32] as usize).min(rec.len())];
            if name == b"\x00" || name == b"\x01" {
                continue;
            }
            let name = dos_name(name);
            let path = format!("{folder}{}", name.split(';').next().unwrap_or("").trim_end_matches('.'));
            let (extent, length) = (le32(rec, 2)? as u64, le32(rec, 10)? as u64);
            if rec[25] & 2 != 0 {
                todo.push((path + "/", extent, length));
            } else {
                out.insert(path, part(&track, extent, length)?);
            }
            if out.len() > MOST_FILES {
                return value(format!("over {MOST_FILES} files"));
            }
        }
    }
    Ok(out)
}

/// The path in a game's files of one a cue sheet in `folder` names, as DOS sees it.
pub fn named_path(folder: &str, name: &str) -> String {
    format!("{folder}{}", name.replace('\\', "/")).to_uppercase()
}

/// The folder a path is in, with its / ("" at the top).
pub fn folder_of(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..at + 1])
}

/// The files a cue sheet in `folder` names, as the dump's paths, each once.
pub fn cue_files(cue: &str, files: &Files, folder: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (f, _) in cue_tracks(cue) {
        let path = named_path(folder, &f);
        if files.contains_key(&path) && !names.contains(&path) {
            names.push(path);
        }
    }
    names
}

/// The files on a CD image in a game's files: an .ISO, or a .CUE's first data track.
pub fn cd_files(path: &str, files: &Files) -> Result<Files, Error> {
    if path.ends_with(".ISO") {
        return iso_files(&files[path], 2048, 0);
    }
    for (f, mode) in cue_tracks(&latin1(&files[path].whole()?)) {
        if mode == "AUDIO" {
            continue;
        }
        let Some(track) = files.get(&named_path(folder_of(path), &f)) else { return value(format!("the cue's {f} isn't there")) };
        return match mode.as_str() {
            "MODE1/2048" | "MODE2/2048" => iso_files(track, 2048, 0),
            "MODE1/2352" => iso_files(track, 2352, 16),
            "MODE2/2352" => iso_files(track, 2352, 24),
            _ => value(format!("a {mode} track")),
        };
    }
    value("no data track")
}

// -- floppies and hard disks ------------------------------------------------------------

/// Whether a boot sector holds a FAT BIOS parameter block fat_files can read.
fn bpb(data: &[u8]) -> bool {
    if data.len() < 512 {
        return false;
    }
    let word = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
    [512, 1024, 2048, 4096].contains(&word(11))
        && data[13].is_power_of_two()
        && word(14) >= 1
        && [1, 2].contains(&data[16])
        && word(22) >= 1
        && word(17) >= 16
}

/// The files of a FAT12 or FAT16 image by their DOS paths: a floppy, or a hard disk's first
/// partition. An Error::Value for anything else (a booter's own format).
pub fn fat_files(data: &[u8]) -> Result<Files, Error> {
    let mut base = 0usize;
    if !bpb(data) {
        if data.get(510..512) != Some(b"\x55\xaa") {
            return value("no FAT volume");
        }
        for e in 0..4 {
            // a hard disk: its partitions, FAT12 and FAT16 ones
            let entry = &data[446 + 16 * e..462 + 16 * e];
            if [0x01, 0x04, 0x06, 0x0E].contains(&entry[4]) {
                base = le32(entry, 8)? as usize * 512;
                break;
            }
        }
        if base == 0 || !bpb(data.get(base..).unwrap_or(&[])) {
            return value("no FAT volume");
        }
    }
    let vol = &data[base..];
    let clip = |from: usize, to: usize| &vol[from.min(vol.len())..to.min(vol.len()).max(from.min(vol.len()))];
    let (bps, spc, reserved) = (le16(vol, 11)? as usize, vol[13] as usize, le16(vol, 14)? as usize);
    let (fats, roots, total16, spf) = (vol[16] as usize, le16(vol, 17)? as usize, le16(vol, 19)? as usize, le16(vol, 22)? as usize);
    let total = if total16 != 0 { total16 } else { le32(vol, 32)? as usize };
    let root_at = (reserved + fats * spf) * bps;
    let data_at = root_at + roots * 32;
    let clusters = ((total * bps) as i64 - data_at as i64).div_euclid((spc * bps) as i64);
    let fat = clip(reserved * bps, (reserved + spf) * bps);
    let twelve = clusters < 4085;
    if clusters >= 65525 {
        return value("FAT32");
    }
    let last = if twelve { 0xFF8 } else { 0xFFF8 };
    let next = |c: usize| -> Result<usize, Error> {
        if twelve {
            let v = le16(fat, c * 3 / 2)? as usize;
            return Ok(if c & 1 == 1 { v >> 4 } else { v & 0xFFF });
        }
        Ok(le16(fat, c * 2)? as usize)
    };
    let chain = |mut c: usize, length: Option<usize>| -> Result<Vec<u8>, Error> {
        let (mut out, mut seen) = (Vec::new(), HashSet::new());
        while (2..last).contains(&c) && length.is_none_or(|l| out.len() < l) && seen.insert(c) {
            let at = data_at + (c - 2) * spc * bps;
            out.extend_from_slice(clip(at, at + spc * bps));
            c = next(c)?;
        }
        if let Some(l) = length {
            out.truncate(l);
        }
        Ok(out)
    };
    let mut out = Files::new();
    let mut todo = vec![(String::new(), clip(root_at, data_at).to_vec())];
    while let Some((folder, entries)) = todo.pop() {
        for e in entries.as_chunks::<32>().0 {
            if e[0] == 0 {
                break;
            }
            let attr = e[11];
            if e[0] == 0xE5 || attr & 0x08 != 0 {
                continue; // deleted, the volume's label, a long name's piece
            }
            let (stem, ext) = (dos_name(&e[..8]), dos_name(&e[8..11]));
            let (stem, ext) = (stem.trim_end_matches(py_space), ext.trim_end_matches(py_space));
            if stem == "." || stem == ".." {
                continue;
            }
            let name = format!("{folder}{stem}{}{ext}", if ext.is_empty() { "" } else { "." });
            let first = le16(e, 26)? as usize;
            if attr & 0x10 != 0 {
                todo.push((name + "/", chain(first, None)?));
            } else {
                out.insert(name, Data::Bytes(chain(first, Some(le32(e, 28)? as usize))?));
            }
            if out.len() > MOST_FILES {
                return value(format!("over {MOST_FILES} files"));
            }
        }
    }
    Ok(out)
}

/// The files on a floppy or hard disk image in a game's files.
pub fn disk_files(path: &str, files: &Files) -> Result<Files, Error> {
    fat_files(&files[path].whole()?)
}

// -- cue sheets -------------------------------------------------------------------------

/// A cue sheet's tracks as (file, mode), in order: ("GAME.BIN", "MODE1/2352"), as
/// two regexes read them.
pub fn cue_tracks(cue: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for line in py_lines(cue) {
        let rest = line.trim_start_matches(py_space);
        if let Some(raw) = keyword(rest, "FILE") {
            let after = raw.trim_start_matches(py_space);
            if after.len() < raw.len() {
                // `FILE\s+(?:"([^"]+)"|(\S+))`: a quoted name of at least one character, else a word
                let quoted = after.strip_prefix('"').and_then(|q| q.find('"').filter(|&n| n > 0).map(|n| q[..n].to_string()));
                let word: String = after.chars().take_while(|c| !py_space(*c)).collect();
                let name = quoted.or_else(|| (!word.is_empty()).then_some(word));
                if let Some(name) = name {
                    current = Some(name);
                    continue;
                }
            }
        }
        if let Some(after) = keyword(rest, "TRACK") {
            // `TRACK\s+\d+\s+(\S+)`
            let a = after.trim_start_matches(py_space);
            if a.len() == after.len() {
                continue;
            }
            let digits = a.len() - a.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            if digits == 0 {
                continue;
            }
            let b = &a[digits..];
            let c = b.trim_start_matches(py_space);
            if c.len() == b.len() {
                continue;
            }
            let mode: String = c.chars().take_while(|ch| !py_space(*ch)).collect();
            if let (false, Some(file)) = (mode.is_empty(), &current) {
                out.push((file.clone(), mode.to_uppercase()));
            }
        }
    }
    out
}

/// The text after a keyword at the start of `s`, any case.
fn keyword<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let head = s.get(..word.len())?;
    head.eq_ignore_ascii_case(word).then(|| &s[word.len()..])
}

/// Python's `\s` (and str.isspace) on a character.
pub fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// str.splitlines(): every line break Python knows, the breaks left out.
pub fn py_lines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            out.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r' && chars.peek().is_some_and(|(_, n)| *n == '\n') {
                chars.next();
                end += 1;
            }
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// The file of a cue sheet's first data track (its first track, when every one is audio), as the
/// cue names it; None for a cue with no tracks. A disc is keyed by this track's sha1, as
/// libretro-database's Redump DATs name a disc and Liner Notes keys one: their one entry a disc
/// is its first data track (a PC Engine CD's Track 02, after the audio warning).
pub fn first_data(cue: &str) -> Option<String> {
    let tracks = cue_tracks(cue);
    tracks.iter().find(|(_, mode)| mode != "AUDIO").or(tracks.first()).map(|(f, _)| f.clone())
}

/// A GD-ROM's .gdi (the track count, then a line a track: number, start sector, type (4 is
/// data), sector size, file, offset) as (start, data, file). A name with spaces is quoted.
pub fn gdi_tracks(gdi: &str) -> Vec<(u64, bool, String)> {
    let mut out = Vec::new();
    for line in py_lines(gdi) {
        let line = line.trim();
        let mut head = line.split_whitespace();
        let (Some(_), Some(start), Some(kind), Some(_)) = (head.next(), head.next(), head.next(), head.next()) else { continue };
        let Some(rest) = line.splitn(5, char::is_whitespace).nth(4).map(str::trim_start) else { continue };
        let name = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next().unwrap_or(""),
            None => rest.split_whitespace().next().unwrap_or(""),
        };
        if let Ok(start) = start.parse() {
            out.push((start, kind == "4", name.to_string()));
        }
    }
    out
}

/// The track a GD-ROM is keyed by: the first data track of its high-density area (sector
/// 45000 on), which is the game's own; else its first data track.
pub fn gdi_first_data(tracks: &[(u64, bool, String)]) -> Option<&str> {
    let data = || tracks.iter().filter(|t| t.1);
    data().find(|t| t.0 >= 45000).or_else(|| data().next()).map(|t| t.2.as_str())
}

/// A cue sheet's bytes as text, each byte a character (latin-1).
pub fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// The files a cue sheet on disk names, beside it or in a folder under it: (the name as
/// the cue writes it, its path), each once, in its order. A name that differs only in case
/// from the file's finds it too. Err for a file that isn't there or isn't under the cue's
/// folder; an io::Error when the cue can't be read.
pub fn cue_paths(cue: &Path) -> std::io::Result<Result<Vec<(String, PathBuf)>, String>> {
    let text = latin1(&std::fs::read(cue)?);
    let folder = cue.parent().unwrap_or(Path::new(""));
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for (name, _) in cue_tracks(&text) {
        let rel = name.replace('\\', "/");
        let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
        if rel.starts_with('/') || parts.contains(&"..") {
            return Ok(Err(format!("the cue's {name} isn't beside it")));
        }
        let mut p = folder.to_path_buf();
        for part in &parts {
            p.push(part);
        }
        if !p.is_file() {
            let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
            let want = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let same: Vec<PathBuf> = std::fs::read_dir(&dir)
                .map(|rd| {
                    rd.flatten()
                        .map(|e| e.path())
                        .filter(|q| q.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == want) && q.is_file())
                        .collect()
                })
                .unwrap_or_default();
            if same.len() != 1 {
                return Ok(Err(format!("the cue's {name} isn't there")));
            }
            p = same.into_iter().next().expect("one");
        }
        if !out.iter().any(|(n, _)| *n == name) {
            out.push((name, p));
        } else if let Some(e) = out.iter_mut().find(|(n, _)| *n == name) {
            e.1 = p; // a dict: the later path for a name wins, in the first one's place
        }
    }
    Ok(Ok(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_sheets() {
        let cue =
            "FILE \"Game (Track 1).bin\" BINARY\r\n  TRACK 01 AUDIO\r\nFILE GAME2.BIN BINARY\n  track 2 mode1/2352\n  INDEX 01 00:00:00\n";
        assert_eq!(
            cue_tracks(cue),
            vec![("Game (Track 1).bin".to_string(), "AUDIO".to_string()), ("GAME2.BIN".to_string(), "MODE1/2352".to_string())]
        );
        assert_eq!(first_data(cue).as_deref(), Some("GAME2.BIN"));
        assert_eq!(first_data("FILE a.bin BINARY\nTRACK 01 AUDIO\n").as_deref(), Some("a.bin"));
        assert_eq!(first_data("REM nothing\n"), None);
        assert_eq!(cue_tracks("TRACK 01 MODE1/2352\n"), vec![]);
        assert_eq!(cue_tracks("FILEx a\nTRACKS 1 x\n"), vec![]);
    }

    #[test]
    fn a_gd_rom_is_keyed_by_the_games_own_track() {
        let gdi = "3\r\n1 0 4 2352 track01.bin 0\r\n2 450 0 2352 track02.raw 0\r\n3 45000 4 2352 \"track 03.bin\" 0\r\n";
        assert_eq!(gdi_first_data(&gdi_tracks(gdi)), Some("track 03.bin"));
    }

    #[test]
    fn cue_files_on_disk() {
        let dir = std::env::temp_dir().join(format!("pd-cue-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/track.BIN"), b"x").unwrap();
        std::fs::write(dir.join("a.cue"), "FILE \"sub\\track.bin\" BINARY\nTRACK 01 MODE1/2352\n").unwrap();
        let got = cue_paths(&dir.join("a.cue")).unwrap().unwrap();
        assert_eq!(got, vec![("sub\\track.bin".to_string(), dir.join("sub/track.BIN"))]);
        std::fs::write(dir.join("b.cue"), "FILE \"../x.bin\" BINARY\nTRACK 01 MODE1/2352\n").unwrap();
        assert_eq!(cue_paths(&dir.join("b.cue")).unwrap().unwrap_err(), "the cue's ../x.bin isn't beside it");
        std::fs::write(dir.join("c.cue"), "FILE gone.bin BINARY\nTRACK 01 MODE1/2352\n").unwrap();
        assert_eq!(cue_paths(&dir.join("c.cue")).unwrap().unwrap_err(), "the cue's gone.bin isn't there");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
