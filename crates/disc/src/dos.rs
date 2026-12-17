//! DOS: a game is a folder of files, and something in it has to be started.
//!
//! The part of picturedisc/dos.py a capture needs: the game's files as DOS sees them,
//! their key, the zip the core gets, and what to start. The notes on every rule live
//! there. Disk images (a CD's ISO 9660, a floppy's FAT; images.py) are not read here
//! yet: a game with one is refused with a word saying so, until task bd3c3826 ports
//! them. The screen's text (dos.text) comes with the pickers.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use flate2::Crc;
use serde_json::Value;
use sha1::{Digest, Sha1};

use crate::json::object;
use crate::pixels::hex;
use crate::zip::{Entry, Zip};

/// The most of a game's files read into memory.
pub const UNPACKED: u64 = 64 * 1024 * 1024;
/// A file this big or bigger is read from where it lies, not into memory.
pub const BIG: u64 = 16 * 1024 * 1024;
/// The most a game's files left on disk may come to.
pub const ON_DISK: u64 = 2048 * 1024 * 1024;
const CHUNK: u64 = 1024 * 1024;
pub const PROGRAMS: [&str; 3] = [".EXE", ".COM", ".BAT"];
const CD: [&str; 2] = [".ISO", ".CUE"];
const DISK: [&str; 2] = [".IMG", ".IMA"];
pub const ALONE: [&str; 3] = [".ISO", ".IMG", ".IMA"];

const NOT_THE_GAME: &str = "SETUP INSTALL INSTAL INSTALLR UNINSTAL UNINST DEINSTAL CONFIG CONFIGUR CONFIGURE SETSOUND
SNDSETUP SOUNDSET SETBLAST SETMIDI SETUPSND SETJOY CALIBRAT SETCARD SETMODE SOUND
README READ READ_ME READTHIS READMOI LIESMICH VIEW VIEWER VIEWDOC SHOWDOC MANUAL HELP HELPME
INFO ORDER ORDERFRM REGISTER REGISTR CATALOG CATALOGU VENDOR SYSOP BBS UPGRADE PATCH
DOS4GW DOS32A PMODEW CWSDPMI CWSDSTUB UNIVBE VBEPLUS LOADFIX EMM386 HIMEM SMARTDRV MSCDEX
MOUSE CTMOUSE GMOUSE GO32 GO32-V2 PKUNZIP PKZIP UNZIP ZIP LHA ARJ RAR UNRAR LZEXE PKLITE DIET
DEBUG EDIT FORMAT SHARE KEYB MODE CHOICE XCOPY DELTREE DEICE";
const PREFIXES: [&str; 5] = ["SETUP", "INSTAL", "UNINST", "README", "CONFIG"];
const NOT_IN: &str = "SOURCE SOURCES SRC APPINFO BATLINKS LINKS DOC DOCS UTIL UTILS TOOLS DRIVER DRIVERS EXTRAS";
const LAUNCHERS: [&str; 5] = ["START", "PLAY", "GO", "RUN", "GAME"];

pub const CLOCK_NAME: &str = "PDCLOCK.COM";
/// INT 1Ah function 01h sets the tick count to 0, INT 21h function 2Bh the date to
/// 1990-01-01, and it exits (dos.CLOCK).
pub const CLOCK: [u8; 23] = [
    0xB4, 0x01, 0x31, 0xC9, 0x31, 0xD2, 0xCD, 0x1A, 0xB4, 0x2B, 0xB9, 0xC6, 0x07, 0xBA, 0x01, 0x01, 0xCD, 0x21, 0xB8, 0x00, 0x4C, 0xCD,
    0x21,
];
pub const DPMI_NAME: &str = "CWSDPMI.EXE";
pub const DPMI_SHA1: &str = "93762883ad7f2e293d69e418aab574aae2914efc";

/// A file's bytes: read, or left where they are (`size` bytes from `at` in `path`: a CD
/// image, or one stored in a zip), so a big one is never held in memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Bytes(Vec<u8>),
    OnDisk { path: PathBuf, at: u64, size: u64 },
}

impl Data {
    pub fn len(&self) -> u64 {
        match self {
            Data::Bytes(b) => b.len() as u64,
            Data::OnDisk { size, .. } => *size,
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
        }
    }

    pub fn whole(&self) -> io::Result<Vec<u8>> {
        self.slice(0, self.len())
    }

    /// The bytes a piece at a time.
    pub fn pieces(&self) -> Box<dyn Iterator<Item = io::Result<Vec<u8>>> + '_> {
        match self {
            Data::Bytes(b) => Box::new(std::iter::once(Ok(b.clone()))),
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

/// Why a game's files can't be read as one: dos.py's ValueError.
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

struct Budget {
    memory: u64,
    disk: u64,
}

impl Budget {
    /// None: the caller reads the bytes; else where they are left.
    fn take(&mut self, path: &Path, size: u64, at: u64, keep: bool) -> Result<Option<Data>, Error> {
        if size >= BIG && keep {
            self.disk += size;
            if self.disk > ON_DISK {
                return Err(Error::Value(format!("over {} MB of disk images", ON_DISK >> 20)));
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

/// A game's files as (name with / between folders, bytes): a zip's members, a folder's
/// files, or a disk image on its own.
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
        return Err(Error::Value("a cue sheet's disc isn't read by the Rust host yet".into()));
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
        let at = if stored && m.size >= BIG { z.data_at(&m)? } else { 0 };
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

/// The sha1 a DOS dump is keyed by: an ISO alone by its own sha1, else its files'.
pub fn dump_key(files: &Files) -> Result<String, Error> {
    if files.len() == 1 {
        let (name, data) = files.iter().next().expect("one");
        if name.ends_with(".ISO") {
            return Ok(sha1_of(data)?);
        }
    }
    if files.keys().filter(|n| n.ends_with(".CUE")).count() == 1 {
        return Err(Error::Value("a cue sheet's disc isn't read by the Rust host yet".into()));
    }
    Ok(manifest(files)?)
}

/// The zip the core gets, written to `out`: stored, in name order, dated 1980-01-01.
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

/// The programs that could start the game, as libretro-database's DOS.dat names a game's
/// main program (`<crc32>:<size>`, dos.program_keys). A game with disk images is refused
/// before this (startable), so only its own files are looked at.
pub fn program_keys(files: &Files) -> io::Result<Vec<String>> {
    let mut keys: Vec<String> = Vec::new();
    for p in programs(files)? {
        let k = key(&files[&p])?;
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    Ok(keys)
}

/// The disk images the game's files hold: not read by the Rust host yet.
fn has_images(files: &Files) -> bool {
    files.keys().any(|n| ends_with_any(n, &CD)) || files.iter().any(|(n, d)| ends_with_any(n, &DISK) && floppy(d.len()))
}

fn floppy(size: u64) -> bool {
    const KB: [u64; 15] = [160, 180, 200, 320, 360, 400, 640, 720, 800, 1200, 1440, 1680, 1722, 1840, 2880];
    KB.iter().any(|kb| size == kb * 1024 || size == kb * 1024 + 1024)
}

fn images_refused() -> Error {
    Error::Value("its disk images aren't read by the Rust host yet".into())
}

/// Whether a game's files can be started: a DOS program among them.
pub fn startable(files: &Files) -> Result<bool, Error> {
    for (n, d) in files {
        if ends_with_any(n, &PROGRAMS) && dos_program(n, d)? {
            return Ok(true);
        }
    }
    if has_images(files) {
        return Err(images_refused());
    }
    Ok(false)
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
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

/// The program to start and why (dos.choose).
pub fn choose(files: &Files, name: &str, named: &BTreeSet<String>) -> Result<(String, String), StartError> {
    let found = programs(files)?;
    if found.is_empty() {
        return Err(no_start("no DOS program to start".into(), Vec::new()));
    }
    if found.len() == 1 {
        return Ok((found[0].clone(), "the only program".into()));
    }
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
    let mut left: Vec<&String> = found.iter().filter(|p| run_by[p].is_empty()).collect();
    if left.is_empty() {
        left = found.iter().collect();
    }
    let depth = left.iter().map(|p| p.matches('/').count()).min().unwrap_or(0);
    let near: Vec<&String> = left.iter().copied().filter(|p| p.matches('/').count() == depth).collect();
    if near.len() == 1 {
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
    if !named.is_empty() {
        for among in [&near, &left] {
            let mut hit = Vec::new();
            for p in among.iter() {
                if named.contains(&key(&files[*p])?) {
                    hit.push(*p);
                }
            }
            if hit.len() == 1 {
                return Ok((hit[0].clone(), "the one DOS.dat names".into()));
            }
        }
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

/// How the game is started (dos.Start).
#[derive(Clone, Debug, Default)]
pub struct Start {
    pub how: String,
    pub path: String,
    pub args: String,
    pub why: String,
    pub options: BTreeMap<String, String>,
    pub added: BTreeMap<String, String>,
    pub drive: String,
}

impl Start {
    fn new(how: &str, path: &str, args: &str, why: &str, options: BTreeMap<String, String>) -> Start {
        Start { how: how.into(), path: path.into(), args: args.into(), why: why.into(), options, added: BTreeMap::new(), drive: "C".into() }
    }

    /// What the recipe says of it.
    pub fn recipe(&self) -> Value {
        let mut pairs =
            vec![("how", Value::from(self.how.clone())), ("path", self.path.clone().into()), ("args", self.args.clone().into())];
        if self.drive != "C" {
            pairs.push(("drive", self.drive.clone().into()));
        }
        if !self.added.is_empty() {
            pairs.push(("added", object(self.added.iter().map(|(k, v)| (k.clone(), Value::from(v.clone()))))));
        }
        object(pairs)
    }
}

const SPACE: &str = "\t\n\u{b}\u{c}\r\u{1c}\u{1d}\u{1e}\u{1f} \u{85}\u{a0}";

/// Python's str.strip() on text decoded as latin-1.
fn py_strip(s: &str) -> &str {
    s.trim_matches(|c| SPACE.contains(c))
}

/// Python's str.splitlines() on text decoded as latin-1.
fn py_lines(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(std::mem::take(&mut line));
            }
            '\n' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' => out.push(std::mem::take(&mut line)),
            c => line.push(c),
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// Whether a dosbox.conf runs anything: a line in its [autoexec] that isn't empty or a comment.
pub fn autoexec(conf: &Data) -> io::Result<bool> {
    let mut section: Option<String> = None;
    for line in py_lines(&latin1(&conf.whole()?)) {
        let line = py_strip(&line);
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

/// What starts the game (dos.start): a script's `wanted`, its own dosbox.conf when it runs
/// something, its own DOSBOX.BAT, or the program `choose` finds.
pub fn start(files: &Files, name: &str, wanted: Option<&str>, named: &BTreeSet<String>) -> Result<Start, StartError> {
    if has_images(files) {
        return Err(images_refused().into());
    }
    let conf: BTreeMap<String, String> =
        if files.contains_key("DOSBOX.CONF") { [("dosbox_pure_conf".to_string(), "inside".to_string())].into() } else { BTreeMap::new() };
    if let Some(wanted) = wanted.filter(|w| !w.is_empty()) {
        let trimmed = wanted.trim_matches(|c: char| c.is_whitespace());
        let (path, args) = trimmed.split_once(' ').unwrap_or((trimmed, ""));
        let mut key = path.replace('\\', "/").trim_start_matches('/').to_uppercase();
        let mut drive = "C".to_string();
        let b = key.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_uppercase() && b[1] == b':' {
            drive = key[..1].to_string();
            key = key[2..].trim_start_matches('/').to_string();
        }
        if drive != "C" || !files.contains_key(&key) {
            return Err(no_start(format!("the script's start {path} isn't in the dump"), programs(files)?));
        }
        let mut s = Start::new("script", &key.replace('/', "\\"), args.trim(), "the script", conf);
        s.drive = drive;
        return Ok(s);
    }
    if !conf.is_empty() && autoexec(&files["DOSBOX.CONF"])? {
        return Ok(Start::new("conf", "", "", "its own dosbox.conf", conf));
    }
    if files.contains_key("DOSBOX.BAT") {
        return Ok(Start::new("bat", "DOSBOX.BAT", "", "its own DOSBOX.BAT", conf));
    }
    let settings = if conf.is_empty() { "" } else { "; its own dosbox.conf's settings" };
    let (path, why) = choose(files, name, named)?;
    Ok(Start::new("program", &path.replace('/', "\\"), "", &format!("{why}{settings}"), conf))
}

/// The DOSBOX.BAT that starts a program: set the clock, go to its drive and folder, run it.
pub fn batch(s: &Start) -> Result<Vec<u8>, Error> {
    let mut lines = vec!["@echo off".to_string(), format!("\\{CLOCK_NAME}")];
    let (folder, prog) = s.path.rsplit_once('\\').unwrap_or(("", &s.path));
    let call = if prog.ends_with(".BAT") { "call " } else { "" };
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

/// Whether a program is a DJGPP one whose stub loads CWSDPMI.EXE.
fn djgpp(data: &Data) -> io::Result<bool> {
    let head = data.slice(0, 2048)?;
    let has = |w: &[u8]| head.windows(w.len()).any(|x| x == w);
    Ok(head.starts_with(b"MZ") && has(b"go32stub") && has(DPMI_NAME.as_bytes()))
}

/// The folders of the DJGPP programs that would stop for want of CWSDPMI.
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

/// A dosbox.conf with CLOCK run first in its autoexec, from C:.
fn with_clock(conf: &Data) -> Result<Vec<u8>, Error> {
    let mut lines = py_lines(&latin1(&conf.whole()?));
    let at = lines
        .iter()
        .position(|l| py_strip(l).to_lowercase().starts_with("[autoexec]"))
        .ok_or_else(|| Error::Value("no [autoexec]".into()))?;
    lines.splice(at + 1..at + 1, [format!("@C:\\{CLOCK_NAME}"), "@C:".to_string()]);
    encode_latin1(&(lines.join("\r\n") + "\r\n"))
}

/// The files of the zip the core gets and how it starts the game (dos.launch_files).
pub fn launch_files(
    files: &Files,
    name: &str,
    wanted: Option<&str>,
    dpmi: Option<&[u8]>,
    named: &BTreeSet<String>,
) -> Result<(Files, Start), StartError> {
    let mut s = start(files, name, wanted, named)?;
    let mut files = files.clone();
    if let Some(dpmi) = dpmi {
        let sum = hex(&Sha1::digest(dpmi));
        for folder in dpmi_folders(&files)? {
            let path = format!("{folder}/{DPMI_NAME}").trim_start_matches('/').to_string();
            s.added.insert(path.replace('/', "\\"), sum.clone());
            files.insert(path, Data::Bytes(dpmi.to_vec()));
        }
    }
    match s.how.as_str() {
        "script" | "program" => {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn files(list: &[(&str, &[u8])]) -> Files {
        list.iter().map(|(n, d)| (n.to_string(), Data::Bytes(d.to_vec()))).collect()
    }

    #[test]
    fn canonical_drops_one_folder_and_junk() {
        let got = canonical(vec![
            ("game/a.exe".into(), Data::Bytes(b"MZ".to_vec())),
            ("game/sub\\b.txt".into(), Data::Bytes(vec![])),
            ("game/__MACOSX/x".into(), Data::Bytes(vec![])),
            ("game/.ds_store".into(), Data::Bytes(vec![])),
        ])
        .unwrap();
        assert_eq!(got.keys().collect::<Vec<_>>(), ["A.EXE", "SUB/B.TXT"]);
    }

    #[test]
    fn choosing() {
        let none = BTreeSet::new();
        let f = files(&[("GAME.EXE", b"MZ"), ("SETUP.EXE", b"MZ"), ("DOC/READ.COM", b"")]);
        assert_eq!(choose(&f, "x.zip", &none).unwrap(), ("GAME.EXE".into(), "the only program".into()));
        let f = files(&[("RUN.BAT", b"cd x\r\nKILO.EXE\r\n"), ("KILO.EXE", b"MZ"), ("OTHER.EXE", b"MZ")]);
        assert_eq!(choose(&f, "x.zip", &none).unwrap().0, "RUN.BAT");
        let f = files(&[("SNAKE.EXE", b"MZ"), ("TOOL.EXE", b"MZ")]);
        assert_eq!(choose(&f, "Snake (1990).zip", &none).unwrap(), ("SNAKE.EXE".into(), "named as the dump is".into()));
        let f = files(&[("A.EXE", b"MZ"), ("B.EXE", b"MZ")]);
        assert!(matches!(choose(&f, "zz.zip", &none), Err(StartError::NoStart(_))));
    }

    #[test]
    fn a_program_is_started_by_a_batch_file() {
        let f = files(&[("GAMES/KILO/KILO.EXE", b"MZ")]);
        let (out, s) = launch_files(&f, "kilo.zip", None, None, &BTreeSet::new()).unwrap();
        assert_eq!(s.path, "GAMES\\KILO\\KILO.EXE");
        assert_eq!(out["DOSBOX.BAT"], Data::Bytes(b"@echo off\r\n\\PDCLOCK.COM\r\ncd \\GAMES\\KILO\r\nKILO.EXE\r\n".to_vec()));
        assert_eq!(out[CLOCK_NAME], Data::Bytes(CLOCK.to_vec()));
    }

    #[test]
    fn plain_names() {
        assert_eq!(plain("Snake (1990) [a].dosz"), "SNAKE");
        assert_eq!(plain("my-game.zip"), "MYGAME");
    }
}
