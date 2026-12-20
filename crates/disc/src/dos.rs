//! DOS: a game is a folder of files, and something in it has to be started.
//!
//! A DOS game comes as a zip (or DOSBox Pure's `.dosz`, a zip by another name) or as the folder
//! itself. DOSBox Pure mounts a zip as drive C:, so the runner hands it one, built here in
//! memory from the game's files:
//!
//! - **The files, as DOS sees them.** Names upper-cased (DOS is blind to case), a folder that holds
//!   everything else dropped (`KEEN/KEEN1.EXE` and `KEEN1.EXE` are one game), a Mac's `__MACOSX`
//!   and `.DS_Store` left out. The zip is stored, not compressed, in name order, every file dated
//!   1980-01-01, so the same files always give the same bytes. UNPACKED caps what is read into
//!   memory. A file of BIG or more (a CD image, its tracks) stays where it is and is read from
//!   there as needed (Data::OnDisk), up to ON_DISK in all, and so does any file past UNPACKED that
//!   isn't compressed: the zip is written to the core's folder a piece at a time (write_dosz), and
//!   the core reads it from there.
//! - **The dump's hash is its files', not its zip's.** No public list names a DOS zip
//!   (libretro-database's DOS.dat names a game's main program by CRC and size), and a zip's
//!   bytes change every time someone packs it again. So a DOS dump's sha1 is the sha1 of its
//!   manifest: a line for each file, its DOS path, its size and its own sha1, in name order
//!   (`manifest`). A zip, the same zip packed again and the folder it came from have one hash. A
//!   game that is one CD and nothing else is keyed by the CD's first data track instead, as a
//!   disc is (`dump_key`).
//! - **What to start** (`start`). A per-dump script's `start` first; else the game's own
//!   `dosbox.conf` when its [autoexec] runs something (DOSBox Pure reads it and runs its autoexec,
//!   CLOCK put first: `with_clock`); else a `DOSBOX.BAT` at the top, which DOSBox Pure runs; else
//!   the one program it finds: a DOS `.exe`, `.com` or `.bat` (a Windows program isn't one) that
//!   isn't a setup, installer, readme viewer, order form, DOS extender, driver or archiver
//!   (NOT_THE_GAME), and isn't in a folder of sources, documents or tools (NOT_IN). Trainers,
//!   cracks and what else was left beside a game don't count while there is another (pickers.rs).
//!   Of several, a batch file that runs another of them and that none runs is the way in; then the
//!   ones nearest the top; then the one named as the dump is; then a START, PLAY, GO, RUN or GAME;
//!   then the one program libretro-database's DOS.dat names as a game's main program, by its CRC32
//!   and size (`named`, the kept list lists::PROGRAMS); then the first of its numbered parts.
//!   Sierra's interpreter goes before the batch files beside it. Still several is `NoStart`: the
//!   dump needs a script naming one. The runner then adds a `DOSBOX.BAT` that sets the clock
//!   (CLOCK), changes to the program's folder and runs it, which DOSBox Pure starts in place of its
//!   own menu, after the DOS commands a script's `first` lists, if any. A `dosbox.conf` with no
//!   [autoexec] lines still sets the machine up (its cycles, its sound card) for that start.
//! - **Disk images** (`drives`, images.rs). A game on its disks (a CD image, a .cue with its
//!   tracks, a floppy image), alone or beside its files, has the first CD mounted as D: and the
//!   first floppy as A: by IMGMOUNT lines in that `DOSBOX.BAT` (DOSBox Pure mounts a game's
//!   images itself only when it shows its own menu). The program is looked for among the game's
//!   own files first, then on the CD, then on the floppy, by the same rules; a floppy with no
//!   program on it is booted (BOOT), as a game that is its own system. A script's `cd` makes a CD
//!   of the dump's own files, for a game that asks for the one it was copied from (iso.rs).
//!
//! The screen's text, read in the VGA card's font, is dos/text.rs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flate2::Crc;
use serde_json::Value;
use sha1::{Digest, Sha1};

use crate::images::{self, latin1, py_lines, py_space, Track};
use crate::json::object;
use crate::pixels::hex;
use crate::run::{Cd, Script};
use crate::zip::{Entry, Zip};

/// The most of a game's files read into memory.
pub const UNPACKED: u64 = 64 * 1024 * 1024;
/// A file this big or bigger is read from where it lies, not into memory.
pub const BIG: u64 = 16 * 1024 * 1024;
/// The most a game's files left on disk may come to.
pub const ON_DISK: u64 = 2048 * 1024 * 1024;
/// Read this much at a time from a file left on disk
const CHUNK: u64 = 1024 * 1024;
pub const PROGRAMS: [&str; 3] = [".EXE", ".COM", ".BAT"];
const DISK: [&str; 2] = [".IMG", ".IMA"];
/// An image that is a game by itself (a .cue needs its tracks beside it).
pub const ALONE: [&str; 3] = [".ISO", ".IMG", ".IMA"];

/// Programs that aren't the way into a game, by name without the extension: setup and install,
/// sound and joystick setup, readme viewers, order forms, DOS extenders, drivers, memory
/// managers and archivers. A name starting with one of PREFIXES counts too.
const NOT_THE_GAME: &str = "SETUP INSTALL INSTAL INSTALLR UNINSTAL UNINST DEINSTAL CONFIG CONFIGUR CONFIGURE SETSOUND
SNDSETUP SOUNDSET SETBLAST SETMIDI SETUPSND SETJOY CALIBRAT SETCARD SETMODE SOUND
README READ READ_ME READTHIS READMOI LIESMICH VIEW VIEWER VIEWDOC SHOWDOC MANUAL HELP HELPME
INFO ORDER ORDERFRM REGISTER REGISTR CATALOG CATALOGU VENDOR SYSOP BBS UPGRADE PATCH
DOS4GW DOS32A PMODEW CWSDPMI CWSDSTUB UNIVBE VBEPLUS LOADFIX EMM386 HIMEM SMARTDRV MSCDEX
MOUSE CTMOUSE GMOUSE GO32 GO32-V2 PKUNZIP PKZIP UNZIP ZIP LHA ARJ RAR UNRAR LZEXE PKLITE DIET
DEBUG EDIT FORMAT SHARE KEYB MODE CHOICE XCOPY DELTREE DEICE";
const PREFIXES: [&str; 5] = ["SETUP", "INSTAL", "UNINST", "README", "CONFIG"];
/// Folders whose programs aren't the way in: sources, documents, a FreeDOS package's APPINFO and
/// BATLINKS (whose batch files run the game from where FreeDOS installs it), tools and drivers.
const NOT_IN: &str = "SOURCE SOURCES SRC APPINFO BATLINKS LINKS DOC DOCS UTIL UTILS TOOLS DRIVER DRIVERS EXTRAS";
const LAUNCHERS: [&str; 5] = ["START", "PLAY", "GO", "RUN", "GAME"];

/// The machine's clock, set before the game starts. DOSBox starts its BIOS tick count and DOS
/// date from the host's clock, so a game that seeds its random numbers from the timer (SaysWho's
/// sequence) played differently on every run. CLOCK is a 23-byte program the runner adds beside
/// the game: INT 1Ah function 01h sets the tick count to 0 (midnight), INT 21h function 2Bh the
/// date to 1990-01-01, and it exits. The CMOS clock can't be set from inside (DOSBox Pure
/// ignores writes to it and reads the host's time on every read): the runner pins the core's own
/// time() to midnight of the same day instead (Core.clock, System.clock), so a game that reads
/// the CMOS sees 1990 too.
pub const CLOCK_NAME: &str = "PDCLOCK.COM";
/// INT 1Ah function 01h sets the tick count to 0, INT 21h function 2Bh the date to
/// 1990-01-01, and it exits.
pub const CLOCK: [u8; 23] = [
    0xB4, 0x01, 0x31, 0xC9, 0x31, 0xD2, 0xCD, 0x1A, 0xB4, 0x2B, 0xB9, 0xC6, 0x07, 0xBA, 0x01, 0x01, 0xCD, 0x21, 0xB8, 0x00, 0x4C, 0xCD,
    0x21,
];

pub mod iso;
mod pickers;
mod text;
pub use text::{banner, changed_words, letters, text};

/// CWSDPMI, the DPMI host a DJGPP program loads from its own folder when nothing else provides
/// one: without it the program stops at "Load error: no DPMI". FreeDOS's packages of DJGPP games
/// leave it out (Empong, Kraptor, Wing, EW Snake, NGE Nibbles), though a copy as its makers
/// shipped it usually has it. It is Charles W Sandmann's freeware, free to pass on unmodified
/// with word of where its source is; the repository holds no program, so `cores build` fetches
/// it from DJGPP's own site, checked against these hashes, into the cores folder (dpmi_host),
/// and `launch` adds it to a dump that needs it. The dump's hash is its own files' (manifest),
/// so adding it changes nothing there; the recipe says it was added (Start.added).
pub const DPMI_NAME: &str = "CWSDPMI.EXE";
pub const DPMI_SHA1: &str = "93762883ad7f2e293d69e418aab574aae2914efc";

/// A file's bytes left where they are: `size` bytes from `at` in the file `path` (a CD image, or
/// one stored in a zip). Or, read, its bytes; or a big file on a raw CD track, read from its
/// sectors as needed; or an image made of other files (iso.rs). A CD image is often over UNPACKED,
/// and the zip the core gets is written to its folder, so it is never held in memory (845c0baf,
/// 2026-12-16).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Bytes(Vec<u8>),
    OnDisk { path: PathBuf, at: u64, size: u64 },
    Part { track: Arc<Track>, lba: u64, size: u64 },
    Joined(Arc<iso::Joined>),
}

impl Data {
    pub fn len(&self) -> u64 {
        match self {
            Data::Bytes(b) => b.len() as u64,
            Data::OnDisk { size, .. } | Data::Part { size, .. } => *size,
            Data::Joined(j) => j.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Bytes `start..end` (clipped to the file).
    pub fn slice(&self, start: u64, end: u64) -> io::Result<Vec<u8>> {
        let end = end.min(self.len());
        if end <= start {
            return Ok(Vec::new());
        }
        match self {
            Data::Bytes(b) => Ok(b[start as usize..end as usize].to_vec()),
            Data::OnDisk { path, at, .. } => {
                let mut f = File::open(path)?;
                f.seek(SeekFrom::Start(at + start))?;
                let mut out = vec![0; (end - start) as usize];
                f.read_exact(&mut out)?;
                Ok(out)
            }
            Data::Part { track, lba, .. } => {
                let skip = start % 2048;
                Ok(track.read(lba + start / 2048, skip + end - start)?.split_off(skip as usize))
            }
            Data::Joined(j) => j.slice(start, end),
        }
    }

    pub fn whole(&self) -> io::Result<Vec<u8>> {
        self.slice(0, self.len())
    }

    /// A file's bytes a piece at a time: itself, or the chunks of one left on disk (a Data::OnDisk,
    /// a big file on a CD image, Data::Part, or an image made here, Data::Joined).
    pub fn pieces(&self) -> Box<dyn Iterator<Item = io::Result<Vec<u8>>> + '_> {
        match self {
            Data::Bytes(b) => Box::new(std::iter::once(Ok(b.clone()))),
            Data::Part { .. } | Data::Joined(_) => Box::new((0..self.len()).step_by(CHUNK as usize).map(|at| self.slice(at, at + CHUNK))),
            Data::OnDisk { path, at, size } => {
                let mut file = File::open(path).and_then(|mut f| f.seek(SeekFrom::Start(*at)).map(|_| f));
                let mut left = *size;
                let path = path.clone();
                Box::new(std::iter::from_fn(move || {
                    if left == 0 {
                        return None;
                    }
                    let f = match &mut file {
                        Ok(f) => f,
                        Err(e) => {
                            left = 0;
                            return Some(Err(io::Error::new(e.kind(), e.to_string())));
                        }
                    };
                    let mut piece = vec![0; CHUNK.min(left) as usize];
                    match f.read(&mut piece) {
                        Ok(0) => {
                            left = 0;
                            Some(Err(io::Error::other(format!("{} ends before its {size} bytes do", path.display()))))
                        }
                        Ok(n) => {
                            piece.truncate(n);
                            left -= n as u64;
                            Some(Ok(piece))
                        }
                        Err(e) => {
                            left = 0;
                            Some(Err(e))
                        }
                    }
                }))
            }
        }
    }
}

pub type Files = BTreeMap<String, Data>;

/// Why a game's files can't be read as one.
#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Value(String),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

pub fn sha1_of(data: &Data) -> io::Result<String> {
    let mut h = Sha1::new();
    for piece in data.pieces() {
        h.update(piece?);
    }
    Ok(hex(&h.finalize()))
}

fn upper_ext(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    match base.rfind('.') {
        Some(0) | None => String::new(),
        Some(dot) => base[dot..].to_uppercase(),
    }
}

/// What a game's files come to: in memory (UNPACKED at most) and left on disk (ON_DISK).
struct Budget {
    memory: u64,
    disk: u64,
}

impl Budget {
    /// None: the caller reads the bytes; else where they are left.
    fn take(&mut self, path: &Path, size: u64, at: u64, keep: bool) -> Result<Option<Data>, Error> {
        // Past what memory may hold, a file that can be read where it lies is left there too: a
        // folder of 80 MB in small files is a game like any other.
        if keep && (size >= BIG || self.memory + size > UNPACKED) {
            self.disk += size;
            if self.disk > ON_DISK {
                return Err(Error::Value(format!("over {} MB left on disk", ON_DISK >> 20)));
            }
            return Ok(Some(Data::OnDisk { path: path.to_path_buf(), at, size }));
        }
        self.memory += size;
        if self.memory > UNPACKED {
            return Err(Error::Value(format!("over {} MB unpacked", UNPACKED >> 20)));
        }
        Ok(None)
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)?.map(|e| e.map(|e| e.path())).collect::<io::Result<_>>()?;
    entries.sort();
    for p in entries {
        out.push(p.clone());
        if p.is_dir() {
            walk(&p, out)?;
        }
    }
    Ok(())
}

/// A game's files as (name with / between folders, bytes): a zip's members, a folder's files, a
/// disk image on its own (images::ALONE: the game is the image), or a cue sheet and the tracks
/// it names beside it (the game is that CD). A file of BIG or more on disk, or stored in a zip,
/// is a Data::OnDisk; the rest are read. An error for anything else, when it can't be
/// read, and past UNPACKED read or ON_DISK left on disk (a compressed zip
/// member counts as read).
pub fn unpack(path: &Path) -> Result<Vec<(String, Data)>, Error> {
    let mut out = Vec::new();
    let mut budget = Budget { memory: 0, disk: 0 };
    let mut add = |name: String, p: &Path, out: &mut Vec<(String, Data)>| -> Result<(), Error> {
        let size = std::fs::metadata(p)?.len();
        let data = match budget.take(p, size, 0, true)? {
            Some(d) => d,
            None => Data::Bytes(std::fs::read(p)?),
        };
        out.push((name, data));
        Ok(())
    };
    let ext = upper_ext(&path.to_string_lossy());
    if path.is_file() && ALONE.contains(&ext.as_str()) {
        add(path.file_name().unwrap_or_default().to_string_lossy().into_owned(), path, &mut out)?;
        return Ok(out);
    }
    if path.is_file() && ext == ".CUE" {
        let mut tracks: Vec<PathBuf> = vec![path.to_path_buf()];
        for (_, p) in images::cue_paths(path)?.map_err(Error::Value)? {
            if !tracks[1..].contains(&p) {
                tracks.push(p);
            }
        }
        let folder = path.parent().unwrap_or(Path::new(""));
        for p in tracks {
            let name = p.strip_prefix(folder).unwrap_or(&p).to_string_lossy().into_owned();
            add(name, &p, &mut out)?;
        }
        return Ok(out);
    }
    if path.is_dir() {
        let mut all = Vec::new();
        walk(path, &mut all)?;
        for p in all.iter().filter(|p| p.is_file()) {
            let rel = p.strip_prefix(path).expect("under the folder").to_string_lossy().into_owned();
            add(rel, p, &mut out)?;
        }
        return Ok(out);
    }
    let mut z =
        Zip::open(path).map_err(|e| if e.kind() == io::ErrorKind::InvalidData { Error::Value(e.to_string()) } else { Error::Io(e) })?;
    for m in z.members.clone() {
        if m.is_dir() {
            continue;
        }
        let stored = m.method == 0 && m.flags & 1 == 0;
        let at = if stored { z.data_at(&m)? } else { 0 };
        let data = match budget.take(path, m.size, at, stored)? {
            Some(d) => d,
            None => Data::Bytes(z.read(&m).map_err(|e| Error::Value(e.to_string()))?),
        };
        out.push((m.name.clone(), data));
    }
    Ok(out)
}

fn junk(name: &str) -> bool {
    let parts: Vec<&str> = name.split('/').collect();
    let last = parts.len() - 1;
    parts.iter().enumerate().any(|(i, p)| (*p == "__MACOSX" && i < last) || (i == last && (*p == ".DS_STORE" || *p == "THUMBS.DB")))
}

/// The files as DOS sees them: upper case, / between folders, junk left out, and a folder
/// that holds every file dropped.
pub fn canonical(entries: Vec<(String, Data)>) -> Result<Files, Error> {
    let mut files = Files::new();
    for (name, data) in entries {
        let name = name.replace('\\', "/").trim_start_matches('/').to_uppercase();
        if name.is_empty() || name.ends_with('/') || junk(&name) {
            continue;
        }
        if files.contains_key(&name) {
            return Err(Error::Value(format!("two files named {name}")));
        }
        files.insert(name, data);
    }
    if files.is_empty() {
        return Err(Error::Value("no files".into()));
    }
    loop {
        let tops: BTreeSet<&str> = files.keys().map(|n| n.split('/').next().unwrap_or("")).collect();
        if tops.len() != 1 || !files.keys().all(|n| n.contains('/')) {
            break;
        }
        files = files.into_iter().map(|(n, d)| (n.split_once('/').expect("has /").1.to_string(), d)).collect();
    }
    Ok(files)
}

/// The sha1 of a line per file, `path<TAB>size<TAB>sha1`, in name order.
pub fn manifest(files: &Files) -> io::Result<String> {
    let mut h = Sha1::new();
    for (name, data) in files {
        h.update(format!("{name}\t{}\t{}\n", data.len(), sha1_of(data)?));
    }
    Ok(hex(&h.finalize()))
}

/// The sha1 a DOS dump is keyed by. A game that is one CD and nothing else (an ISO, or a cue
/// sheet and the tracks it names) is keyed by its first data track, as Redump and Liner
/// Notes key a disc, however its files are named or packed. Any other game by its files.
pub fn dump_key(files: &Files) -> Result<String, Error> {
    if files.len() == 1 {
        let (name, data) = files.iter().next().expect("one");
        if name.ends_with(".ISO") {
            return Ok(sha1_of(data)?);
        }
    }
    let cues: Vec<&String> = files.keys().filter(|n| n.ends_with(".CUE")).collect();
    if let [cue] = cues[..] {
        let folder = images::folder_of(cue);
        let sheet = latin1(&files[cue].whole()?);
        let named = images::cue_files(&sheet, files, folder);
        let track = images::first_data(&sheet).and_then(|f| files.get(&images::named_path(folder, &f)));
        let whole: BTreeSet<&String> = named.iter().chain([cue]).collect();
        let tracks: BTreeSet<String> = images::cue_tracks(&sheet).into_iter().map(|(f, _)| f).collect();
        if let Some(track) = track.filter(|_| files.keys().eq(whole) && named.len() == tracks.len()) {
            return Ok(sha1_of(track)?);
        }
    }
    Ok(manifest(files)?)
}

/// dosz written to `out` (a file open for writing), a file left on disk (Data::OnDisk) copied a
/// piece at a time, so a CD image is never held in memory. The same bytes as dosz.
pub fn write_dosz<W: io::Write + Seek>(files: &Files, out: &mut W) -> io::Result<()> {
    let entries = files.iter().map(|(n, d)| Entry { name: n, size: d.len(), pieces: d.pieces() }).collect();
    crate::zip::write_stored(entries, out)
}

pub fn dosz(files: &Files) -> io::Result<Vec<u8>> {
    let mut out = io::Cursor::new(Vec::new());
    write_dosz(files, &mut out)?;
    Ok(out.into_inner())
}

/// Whether a file is a DOS program: a .com or .bat, or an .exe that is an MZ program and
/// not a Windows one.
pub fn dos_program(name: &str, data: &Data) -> io::Result<bool> {
    let ext = name.rfind('.').map(|d| name[d..].to_uppercase()).unwrap_or_default();
    if ext == ".COM" || ext == ".BAT" {
        return Ok(true);
    }
    let head = data.slice(0, 0x40)?;
    if ext != ".EXE" || !(head.starts_with(b"MZ") || head.starts_with(b"ZM")) {
        return Ok(false);
    }
    if data.len() >= 0x40 {
        let at = u32::from_le_bytes(head[0x3C..0x40].try_into().expect("4 bytes")) as u64;
        if 0x40 <= at && at + 4 <= data.len() {
            let sig = data.slice(at, at + 2)?;
            if sig == b"PE" || sig == b"NE" {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn stem(path: &str) -> &str {
    let base = path.rsplit('/').next().unwrap_or(path);
    base.rsplit_once('.').map_or(base, |(s, _)| s)
}

fn ends_with_any(name: &str, ends: &[&str]) -> bool {
    ends.iter().any(|e| name.ends_with(e))
}

/// The DOS programs that could start the game.
pub fn programs(files: &Files) -> io::Result<Vec<String>> {
    let not_the_game: BTreeSet<&str> = NOT_THE_GAME.split_whitespace().collect();
    let not_in: BTreeSet<&str> = NOT_IN.split_whitespace().collect();
    let mut out = Vec::new();
    for (name, data) in files {
        if !ends_with_any(name, &PROGRAMS) || !dos_program(name, data)? {
            continue;
        }
        let s = stem(name);
        let folders: Vec<&str> = name.split('/').collect();
        let folders = &folders[..folders.len() - 1];
        if not_the_game.contains(s) || PREFIXES.iter().any(|p| s.starts_with(p)) || folders.iter().any(|f| not_in.contains(f)) {
            continue;
        }
        out.push(name.clone());
    }
    Ok(out)
}

/// The programs that could start the game, its own and those on its disk images (`drives`),
/// as libretro-database's DOS.dat names a game's main program: `<crc32>:<size>`.
pub fn program_keys(files: &Files) -> Result<Vec<String>, Error> {
    let mounts = drives(files)?;
    let mut keys: Vec<String> = Vec::new();
    for found in std::iter::once(files).chain(mounts.iter().map(|m| &m.files)) {
        // As Python writes them: a key an earlier drive has is left out, one twice on a drive isn't.
        let before = keys.len();
        for p in programs(found)? {
            let k = key(&found[&p])?;
            if !keys[..before].contains(&k) {
                keys.push(k);
            }
        }
    }
    Ok(keys)
}

/// A disk image of the game's mounted for it: `letter` its drive (D for a CD, A for a
/// floppy), `path` the image in the game's files, `kind` IMGMOUNT's type (iso, floppy),
/// `files` what is on it (empty when it can't be read).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mount {
    pub letter: &'static str,
    pub path: String,
    pub kind: &'static str,
    pub files: Files,
}

/// The disk images in a game's files that are mounted for it, as DOSBox Pure mounts a
/// game's own: the first CD image as D: (a .CUE, else an .ISO, in name order; an ISO a cue
/// names isn't another), and the first floppy image as A: (an .IMG or .IMA of a floppy's
/// size). A hard disk image is left alone.
pub fn drives(files: &Files) -> Result<Vec<Mount>, Error> {
    let cues: Vec<&String> = files.keys().filter(|n| n.ends_with(".CUE")).collect();
    let mut named: BTreeSet<String> = BTreeSet::new();
    for c in &cues {
        named.extend(images::cue_files(&latin1(&files[*c].whole()?), files, images::folder_of(c)));
    }
    let cd = cues.first().copied().or_else(|| files.keys().find(|n| n.ends_with(".ISO") && !named.contains(*n)));
    let disk = files.iter().find(|(n, d)| ends_with_any(n, &DISK) && images::floppy(d.len())).map(|(n, _)| n);
    let mut out = Vec::new();
    type Read = fn(&str, &Files) -> Result<Files, Error>;
    let kinds: [(&str, &str, Option<&String>, Read); 2] = [("D", "iso", cd, images::cd_files), ("A", "floppy", disk, images::disk_files)];
    for (letter, kind, found, read) in kinds {
        let Some(path) = found else { continue };
        let inside = match read(path, files) {
            Ok(f) => f,
            Err(Error::Value(_)) => Files::new(),
            Err(e) => return Err(e),
        };
        out.push(Mount { letter, path: path.clone(), kind, files: inside });
    }
    Ok(out)
}

/// Whether a game's files can be started: a DOS program among them or on a disk image of
/// theirs, or a floppy image to boot.
pub fn startable(files: &Files) -> Result<bool, Error> {
    for (n, d) in files {
        if ends_with_any(n, &PROGRAMS) && dos_program(n, d)? {
            return Ok(true);
        }
    }
    for m in drives(files)? {
        if m.kind == "floppy" || !programs(&m.files)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_word(c: char) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || "_~$!#&@^-".contains(c)
}

/// Which of `others` a batch file runs: their names as words in its text.
fn runs(bat: &Data, others: &[&String]) -> io::Result<BTreeSet<String>> {
    let text = latin1(&bat.whole()?).to_uppercase();
    let words: BTreeSet<&str> = text.split(|c: char| !is_word(c)).filter(|w| !w.is_empty()).collect();
    Ok(others.iter().filter(|o| words.contains(stem(o))).map(|o| o.to_string()).collect())
}

/// A dump's name as a program's might be: its letters and digits, before any tags.
pub fn plain(name: &str) -> String {
    let base = Path::new(name).file_name().map_or(name.to_string(), |b| b.to_string_lossy().into_owned());
    let lower = base.to_lowercase();
    let base = if lower.ends_with(".dosz") {
        &base[..base.len() - 5]
    } else if lower.ends_with(".zip") {
        &base[..base.len() - 4]
    } else {
        &base[..]
    };
    let base = base.split(['(', '[']).next().unwrap_or("");
    base.to_uppercase().chars().filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).collect()
}

/// A program as DOS.dat names it: `<crc32>:<size>`.
pub fn key(data: &Data) -> io::Result<String> {
    let mut crc = Crc::new();
    for piece in data.pieces() {
        crc.update(&piece?);
    }
    Ok(format!("{:08x}:{}", crc.sum(), data.len()))
}

/// No one program to start: none, or several the rules can't choose between.
#[derive(Debug)]
pub struct NoStart {
    pub message: String,
    pub programs: Vec<String>,
}

#[derive(Debug)]
pub enum StartError {
    NoStart(NoStart),
    Error(Error),
}

impl From<io::Error> for StartError {
    fn from(e: io::Error) -> Self {
        StartError::Error(Error::Io(e))
    }
}

impl From<Error> for StartError {
    fn from(e: Error) -> Self {
        StartError::Error(e)
    }
}

fn no_start(message: String, programs: Vec<String>) -> StartError {
    StartError::NoStart(NoStart { message, programs })
}

/// The program to start and why, by the rules in the module's notes; `named` holds the programs
/// DOS.dat names (`key`), asked only when the other rules leave several. NoStart when they still do.
pub fn choose(files: &Files, name: &str, named: &BTreeSet<String>) -> Result<(String, String), StartError> {
    let found = programs(files)?;
    if found.is_empty() {
        return Err(no_start("no DOS program to start".into(), Vec::new()));
    }
    if found.len() == 1 {
        return Ok((found[0].clone(), "the only program".into()));
    }
    let games: Vec<String> = found.iter().filter(|p| !pickers::tool(p)).cloned().collect();
    let dropped = !games.is_empty() && games.len() < found.len();
    let found = if games.is_empty() { found } else { games };
    if found.len() == 1 {
        return Ok((found[0].clone(), "the only program but tools".into()));
    }
    // The one program among some that DOS.dat names.
    let known = |among: &[&String]| -> Result<Option<String>, Error> {
        let mut hit = Vec::new();
        for p in among.iter().filter(|_| !named.is_empty()) {
            if named.contains(&key(&files[*p])?) {
                hit.push(p.to_string());
            }
        }
        Ok(hit.pop().filter(|_| hit.is_empty()))
    };
    let bats: Vec<&String> = found.iter().filter(|p| p.ends_with(".BAT")).collect();
    let mut run_by: BTreeMap<&String, BTreeSet<&String>> = found.iter().map(|p| (p, BTreeSet::new())).collect();
    let mut ran: BTreeMap<&String, BTreeSet<String>> = BTreeMap::new();
    for &b in &bats {
        let others: Vec<&String> = found.iter().filter(|p| *p != b).collect();
        let r = runs(&files[b], &others)?;
        for o in &r {
            if let Some(k) = found.iter().find(|p| *p == o) {
                run_by.get_mut(k).expect("every program").insert(b);
            }
        }
        ran.insert(b, r);
    }
    let tops: Vec<&String> = bats.iter().copied().filter(|b| run_by[b].is_empty() && !ran[b].is_empty()).collect();
    if tops.len() == 1 {
        return Ok((tops[0].clone(), "the batch file that runs the rest".into()));
    }
    if let Some(p) = pickers::sierra(&found.iter().filter(|p| !p.contains('/')).collect::<Vec<_>>()) {
        return Ok((p.clone(), "Sierra's interpreter".into()));
    }
    let mut left: Vec<&String> = found.iter().filter(|p| run_by[p].is_empty()).collect();
    if left.is_empty() {
        left = found.iter().collect();
    }
    let depth = left.iter().map(|p| p.matches('/').count()).min().unwrap_or(0);
    let near: Vec<&String> = left.iter().copied().filter(|p| p.matches('/').count() == depth).collect();
    if near.len() == 1 {
        // With tools left out, a map editor can be all that is near the top: DOS.dat knows better.
        if let Some(p) = known(&left)?.filter(|_| dropped) {
            return Ok((p, "the one DOS.dat names".into()));
        }
        return Ok((near[0].clone(), "the only program nearest the top".into()));
    }
    let want = plain(name);
    if want.len() >= 3 {
        let first8: String = want.chars().take(8).collect();
        let same: Vec<&&String> =
            near.iter().filter(|p| stem(p) == first8 || (stem(p).chars().count() >= 3 && want.starts_with(stem(p)))).collect();
        if same.len() == 1 {
            return Ok(((*same[0]).clone(), "named as the dump is".into()));
        }
    }
    for word in LAUNCHERS {
        let hit: Vec<&&String> = near.iter().filter(|p| stem(p) == word).collect();
        if hit.len() == 1 {
            return Ok(((*hit[0]).clone(), format!("named {word}")));
        }
    }
    for among in [&near, &left] {
        if let Some(p) = known(among)? {
            return Ok((p, "the one DOS.dat names".into()));
        }
    }
    if let Some(p) = pickers::first_part(&near) {
        return Ok((p.clone(), "the first of its parts".into()));
    }
    let shown: Vec<&str> = near.iter().take(8).map(|s| s.as_str()).collect();
    Err(no_start(
        format!(
            "{} programs and no way to choose: {}{}; name one with a script's start",
            near.len(),
            shown.join(", "),
            if near.len() > 8 { " ..." } else { "" }
        ),
        near.iter().map(|s| s.to_string()).collect(),
    ))
}

/// How the game is started.
#[derive(Clone, Debug, Default)]
pub struct Start {
    pub how: String,
    pub path: String,
    pub args: String,
    pub why: String,
    pub options: BTreeMap<String, String>,
    pub added: BTreeMap<String, String>,
    /// The drive the program is on.
    pub drive: String,
    /// The game's disk images mounted first, for script, program and boot.
    pub mounts: Vec<Mount>,
    /// DOS command lines run before the program (a script's `first`).
    pub first: Vec<String>,
    /// The CD made of the dump's files (a script's `cd`).
    pub cd: Option<Cd>,
}

impl Start {
    fn new(how: &str, path: &str, args: &str, why: &str, options: BTreeMap<String, String>) -> Start {
        Start {
            how: how.into(),
            path: path.into(),
            args: args.into(),
            why: why.into(),
            options,
            added: BTreeMap::new(),
            drive: "C".into(),
            ..Start::default()
        }
    }

    /// What the recipe says of it.
    pub fn recipe(&self) -> Value {
        let mut pairs =
            vec![("how", Value::from(self.how.clone())), ("path", self.path.clone().into()), ("args", self.args.clone().into())];
        if self.drive != "C" {
            pairs.push(("drive", self.drive.clone().into()));
        }
        if !self.mounts.is_empty() {
            let rows = self.mounts.iter().map(|m| Value::from(vec![m.letter.to_string(), m.path.replace('/', "\\"), m.kind.to_string()]));
            pairs.push(("mounts", rows.collect()));
        }
        if !self.first.is_empty() {
            pairs.push(("first", self.first.clone().into()));
        }
        if let Some(cd) = &self.cd {
            pairs.push(("cd", object([("folder", Value::from(cd.folder.clone())), ("label", cd.label.clone().into())])));
        }
        if !self.added.is_empty() {
            pairs.push(("added", object(self.added.iter().map(|(k, v)| (k.clone(), Value::from(v.clone()))))));
        }
        object(pairs)
    }
}

/// Python's str.strip() on text decoded as latin-1.
fn py_strip(s: &str) -> &str {
    s.trim_matches(py_space)
}

/// Whether a dosbox.conf runs anything: a line in its [autoexec] that DOSBox Pure reads (not
/// empty, not a comment). A conf with none only sets the machine up, and DOSBox Pure then runs
/// the DOSBOX.BAT beside it.
pub fn autoexec(conf: &Data) -> io::Result<bool> {
    let mut section: Option<String> = None;
    for line in py_lines(&latin1(&conf.whole()?)) {
        let line = py_strip(line);
        if line.is_empty() || line.starts_with(['%', '#']) {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some(end) = rest.find(']') {
                section = Some(py_strip(&rest[..end]).to_lowercase());
            }
        } else if section.as_deref() == Some("autoexec") {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What starts the game: a script's `wanted` (a program, its drive named when
/// it is on a disk image, and any arguments), its own dosbox.conf when it runs something,
/// its own DOSBOX.BAT, or the program `choose` finds: among its own files, else on its CD,
/// else on its floppy; else a floppy with no program on it is booted.
pub fn start(files: &Files, name: &str, wanted: Option<&str>, named: &BTreeSet<String>) -> Result<Start, StartError> {
    begin(files, name, wanted, false, named)
}

/// `start`, where `made` says the script runs something first that may make the program, which
/// then needn't be there.
fn begin(files: &Files, name: &str, wanted: Option<&str>, made: bool, named: &BTreeSet<String>) -> Result<Start, StartError> {
    let mounts = drives(files)?;
    let conf: BTreeMap<String, String> =
        if files.contains_key("DOSBOX.CONF") { [("dosbox_pure_conf".to_string(), "inside".to_string())].into() } else { BTreeMap::new() };
    if let Some(wanted) = wanted.filter(|w| !w.is_empty()) {
        let trimmed = py_strip(wanted);
        let (path, args) = trimmed.split_once(' ').unwrap_or((trimmed, ""));
        let mut key = path.replace('\\', "/").trim_start_matches('/').to_uppercase();
        let mut drive = "C".to_string();
        let b = key.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_uppercase() && b[1] == b':' {
            drive = key[..1].to_string();
            key = key[2..].trim_start_matches('/').to_string();
        }
        let on = if drive == "C" { Some(files) } else { mounts.iter().find(|m| m.letter == drive).map(|m| &m.files) };
        if !made && !on.is_some_and(|f| f.contains_key(&key)) {
            return Err(no_start(format!("the script's start {path} isn't in the dump"), programs(files)?));
        }
        return Ok(Start { drive, mounts, ..Start::new("script", &key.replace('/', "\\"), py_strip(args), "the script", conf) });
    }
    if !conf.is_empty() && autoexec(&files["DOSBOX.CONF"])? {
        return Ok(Start::new("conf", "", "", "its own dosbox.conf", conf));
    }
    if files.contains_key("DOSBOX.BAT") {
        return Ok(Start::new("bat", "DOSBOX.BAT", "", "its own DOSBOX.BAT", conf));
    }
    let settings = if conf.is_empty() { "" } else { "; its own dosbox.conf's settings" };
    let first = match choose(files, name, named) {
        Ok((path, why)) => {
            return Ok(Start { mounts, ..Start::new("program", &path.replace('/', "\\"), "", &format!("{why}{settings}"), conf) });
        }
        Err(StartError::NoStart(n)) if !mounts.is_empty() && programs(files)?.is_empty() => n,
        Err(e) => return Err(e),
    };
    for m in &mounts {
        if programs(&m.files)?.is_empty() {
            continue;
        }
        let (path, why) = choose(&m.files, name, named)?;
        let why = format!("{why}, on its {}{settings}", if m.kind == "iso" { "CD" } else { "floppy" });
        return Ok(Start {
            drive: m.letter.into(),
            mounts: mounts.clone(),
            ..Start::new("program", &path.replace('/', "\\"), "", &why, conf)
        });
    }
    if let Some(m) = mounts.iter().find(|m| m.kind == "floppy") {
        let why = format!("a floppy with no program on it: booted{settings}");
        return Ok(Start { drive: "A".into(), mounts: vec![m.clone()], ..Start::new("boot", "", "", &why, conf) });
    }
    Err(StartError::NoStart(first))
}

/// The DOSBOX.BAT that starts a program: set the clock, mount the game's disk images, go to
/// the program's drive and folder, run it; or boot the floppy.
pub fn batch(s: &Start) -> Result<Vec<u8>, Error> {
    let mut lines = vec!["@echo off".to_string(), format!("\\{CLOCK_NAME}")];
    if s.how == "boot" {
        lines.push(format!("BOOT \\{}", s.mounts[0].path.replace('/', "\\")));
        return encode_latin1(&(lines.join("\r\n") + "\r\n"));
    }
    for m in &s.mounts {
        lines.push(format!("IMGMOUNT {} \\{} -t {}", m.letter, m.path.replace('/', "\\"), m.kind));
    }
    let (folder, prog) = s.path.rsplit_once('\\').unwrap_or(("", &s.path));
    let call = if prog.ends_with(".BAT") { "call " } else { "" };
    if !s.first.is_empty() {
        lines.extend(s.first.iter().cloned());
        lines.push("C:".into());
    }
    if s.drive != "C" {
        lines.push(format!("{}:", s.drive));
    }
    lines.push(format!("cd \\{folder}"));
    lines.push(format!("{call}{prog}{}", if s.args.is_empty() { String::new() } else { format!(" {}", s.args) }));
    encode_latin1(&(lines.join("\r\n") + "\r\n"))
}

fn encode_latin1(s: &str) -> Result<Vec<u8>, Error> {
    s.chars().map(|c| u8::try_from(c as u32).map_err(|_| Error::Value(format!("'latin-1' codec can't encode character {c:?}")))).collect()
}

/// Whether a program is a DJGPP one whose stub loads CWSDPMI.EXE when no DPMI host is running
/// (the stub's own words, in its first 2 KB).
fn djgpp(data: &Data) -> io::Result<bool> {
    let head = data.slice(0, 2048)?;
    let has = |w: &[u8]| head.windows(w.len()).any(|x| x == w);
    Ok(head.starts_with(b"MZ") && has(b"go32stub") && has(DPMI_NAME.as_bytes()))
}

/// The folders (as `canonical` names them, "" for the top) of the DJGPP programs that would stop
/// for want of CWSDPMI: none when the dump has a CWSDPMI.EXE anywhere, as the game's own batch
/// files may know where it is.
pub fn dpmi_folders(files: &Files) -> io::Result<Vec<String>> {
    if files.keys().any(|n| n.rsplit('/').next() == Some(DPMI_NAME)) {
        return Ok(Vec::new());
    }
    let mut out = BTreeSet::new();
    for (n, d) in files {
        if n.ends_with(".EXE") && djgpp(d)? {
            out.insert(n.rsplit_once('/').map_or("", |(f, _)| f).to_string());
        }
    }
    Ok(out.into_iter().collect())
}

/// CWSDPMI.EXE from a cores folder, when it is the pinned one.
pub fn dpmi_host(folder: &Path) -> Option<Vec<u8>> {
    let data = std::fs::read(folder.join(DPMI_NAME)).ok()?;
    (hex(&Sha1::digest(&data)) == DPMI_SHA1).then_some(data)
}

/// A dosbox.conf with CLOCK run first in its autoexec, from C: (the game's zip), which it then
/// stays on: a conf written for DOSBox mounts C: itself, which DOSBox Pure has done.
fn with_clock(conf: &Data) -> Result<Vec<u8>, Error> {
    let text = latin1(&conf.whole()?);
    let mut lines: Vec<String> = py_lines(&text).into_iter().map(String::from).collect();
    let at = lines
        .iter()
        .position(|l| py_strip(l).to_lowercase().starts_with("[autoexec]"))
        .ok_or_else(|| Error::Value("no [autoexec]".into()))?;
    lines.splice(at + 1..at + 1, [format!("@C:\\{CLOCK_NAME}"), "@C:".to_string()]);
    encode_latin1(&(lines.join("\r\n") + "\r\n"))
}

/// The files of the zip the core gets and how it starts the game: the files and CLOCK, with a
/// DOSBOX.BAT added (or put in place of the game's) when a program is to be started, or CLOCK
/// run first from the game's own, and with `dpmi` (CWSDPMI.EXE) beside each DJGPP program that
/// needs it (dpmi_folders), or NoStart. A game's own dosbox.conf that runs something runs
/// its autoexec with CLOCK first (on C:, where its relative paths then point). `named` holds the
/// programs DOS.dat names, for `choose`.
pub fn launch_files(
    files: &Files,
    name: &str,
    wanted: Option<&str>,
    dpmi: Option<&[u8]>,
    named: &BTreeSet<String>,
) -> Result<(Files, Start), StartError> {
    let script = Script { start: wanted.map(String::from), ..Script::default() };
    launch(files, name, &script, dpmi, named)
}

/// launch_files by a whole script: what it runs first, and the CD it makes of the files.
pub fn launch(
    files: &Files,
    name: &str,
    script: &Script,
    dpmi: Option<&[u8]>,
    named: &BTreeSet<String>,
) -> Result<(Files, Start), StartError> {
    let mut files = files.clone();
    if let Some(cd) = &script.cd {
        let image = iso::image(&files, &cd.folder, &cd.label)?;
        files.insert(iso::NAME.into(), image);
    }
    let mut s = begin(&files, name, script.start.as_deref(), !script.first.is_empty(), named)?;
    (s.first, s.cd) = (script.first.clone(), script.cd.clone());
    if let Some(dpmi) = dpmi {
        let sum = hex(&Sha1::digest(dpmi));
        for folder in dpmi_folders(&files)? {
            let path = format!("{folder}/{DPMI_NAME}").trim_start_matches('/').to_string();
            s.added.insert(path.replace('/', "\\"), sum.clone());
            files.insert(path, Data::Bytes(dpmi.to_vec()));
        }
    }
    match s.how.as_str() {
        "script" | "program" | "boot" => {
            files.insert("DOSBOX.BAT".into(), Data::Bytes(batch(&s)?));
        }
        "conf" => {
            let conf = with_clock(&files["DOSBOX.CONF"])?;
            files.insert("DOSBOX.CONF".into(), Data::Bytes(conf));
        }
        "bat" => {
            let mut bat = format!("@\\{CLOCK_NAME}\r\n").into_bytes();
            bat.extend(files["DOSBOX.BAT"].whole()?);
            files.insert("DOSBOX.BAT".into(), Data::Bytes(bat));
        }
        _ => {}
    }
    files.insert(CLOCK_NAME.into(), Data::Bytes(CLOCK.to_vec()));
    Ok((files, s))
}
