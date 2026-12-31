//! Reading dumps from a library: one file, or the one game in a zip, and a whole folder.
//!
//! A zipped file is hashed by its one game member, as Liner Notes' `cartridge.py` does, with its
//! limits. `scan` walks a library folder and hashes every file a system captures, keeping each
//! file's hashes in `<work>/hashes.jsonl` with its size and modification time, so a folder is
//! read once and a scan after a stop picks up where it was. That file is also the way back from
//! a dump's sha1 to the library's copy of it.
//!
//! A DOS game is a zip, a `.dosz` or a folder of files, hashed by its files (dos::manifest)
//! rather than by the zip's bytes, and handed to the core as a zip built from them (dos::dosz).
//! A zip with no other system's game in it is a DOS game when it holds a DOS program; a scan for
//! DOS also takes each folder that holds one (or a disk image) as a game, without looking inside
//! it for more, and a CD or floppy image on its own (dos::drives mounts them).
//!
//! A disc is keyed by its first data track (images::first_data), as Redump's DATs in
//! libretro-database name one and Liner Notes keys one: a `.cue` is read with the tracks it
//! names beside it, and a scan doesn't read those tracks again as files of their own. DOS is the
//! first system with discs: a DOS game that is one CD and nothing else is keyed that way
//! (dos::dump_key), whether it comes as the cue, its folder or a zip.

use std::path::Path;

use sha1::{Digest, Sha1};

use crate::dos::{self, Files};
use crate::images;
use crate::pixels::hex;
use crate::systems::{self, System};
use crate::zip::Zip;

/// A file over this is not read.
pub const READ_LIMIT: u64 = 96 * 1024 * 1024;
/// A disc image (.cue tracks or .chd) over this is not hashed.
pub const DISC_READ_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
/// A one-file disc image is hashed as it is read and never held, so a DVD's fits too.
const DISC_HASH_LIMIT: u64 = 9 * 1024 * 1024 * 1024;
/// Nor a zip member over this.
pub const ZIP_MEMBER_LIMIT: u64 = 64 * 1024 * 1024;
/// The largest zip member looked into for being text (read).
const TEXT_LIMIT: u64 = 64 << 10;
/// Images an .m3u may list.
pub const DISKS_MOST: usize = 9;

/// The file can't be read as one dump; `no_game` for a zip with no game of the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DumpError {
    pub detail: String,
    pub no_game: bool,
}

fn dump_error<T>(detail: impl Into<String>) -> Result<T, DumpError> {
    Err(DumpError { detail: detail.into(), no_game: false })
}

fn no_game<T>(detail: impl Into<String>) -> Result<T, DumpError> {
    Err(DumpError { detail: detail.into(), no_game: true })
}

/// An OS error's words as Python's `strerror` gives them.
pub fn strerror(e: &std::io::Error) -> String {
    let s = e.to_string();
    match s.rfind(" (os error ") {
        Some(at) => s[..at].to_string(),
        None => s,
    }
}

pub struct Dump {
    /// The file's name, or the zip member's.
    pub name: String,
    pub data: Vec<u8>,
    pub sha1: String,
    pub system: Option<&'static System>,
    /// A DOS game's files.
    pub files: Option<Files>,
    /// A game on several disks or sides (an .m3u), in order.
    pub disks: Option<Vec<Dump>>,
}

pub(crate) fn sha1(data: &[u8]) -> String {
    hex(&Sha1::digest(data))
}

fn sha1_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn suffix(name: &str) -> String {
    let base = Path::new(name).file_name().map_or(String::new(), |b| b.to_string_lossy().into_owned());
    match base.rfind('.') {
        Some(at) if at > 0 && at + 1 < base.len() => base[at..].to_string(),
        _ => String::new(),
    }
}

/// Read one dump. In a zip, the one member with a known extension (or, with `system`
/// given, that system's extension) is the game; none or several is an error.
pub fn read(path: &Path, system: Option<&str>) -> Result<Dump, DumpError> {
    let want = system.and_then(systems::get);
    if path.is_dir() {
        if let Some(w) = want.filter(|w| w.folders) {
            return read_folder(path, w);
        }
        if let Some(w) = want.filter(|w| w.id != "dos") {
            return no_game(format!("a folder is a DOS game, not a {} one", w.name));
        }
        return read_dos(path, false);
    }
    let size = match std::fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) => return dump_error(format!("can't read: {}", strerror(&e))),
    };
    let ext = suffix(&path.to_string_lossy());
    let (lower, upper) = (ext.to_lowercase(), ext.to_uppercase());
    if lower == ".m3u" {
        return read_disks(path, system);
    }
    if lower == ".dosz"
        || (want.is_some_and(|w| w.id == "dos") && (upper == ".ZIP" || upper == ".CUE" || dos::ALONE.contains(&upper.as_str())))
    {
        return read_dos(path, false);
    }
    if lower == ".cue" {
        return read_disc(path, want);
    }
    if lower == ".gdi" {
        return read_gdi(path, want);
    }
    if want.is_some_and(|w| w.whole_zip) && lower == ".zip" {
        if size > DISC_READ_LIMIT {
            return dump_error(format!("over {} MB", DISC_READ_LIMIT >> 20));
        }
        let data = std::fs::read(path).map_err(|e| DumpError { detail: format!("can't read: {}", strerror(&e)), no_game: false })?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let sha1 = sha1(&data);
        return Ok(Dump { name, data, sha1, system: want, files: None, disks: None });
    }
    if [".chd", ".cdi", ".iso", ".gcm", ".rvz"].contains(&lower.as_str()) && want.is_some_and(|w| w.disc) {
        if size > DISC_HASH_LIMIT {
            return dump_error(format!("over {} MB", DISC_HASH_LIMIT >> 20));
        }
        let cant = |e: std::io::Error| DumpError { detail: format!("can't read: {}", strerror(&e)), no_game: false };
        let sha1 = sha1_file(path).map_err(cant)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        return Ok(Dump { name, data: Vec::new(), sha1, system: want, files: None, disks: None });
    }
    let (name, data) = if lower == ".zip" {
        let zip_err =
            |e: std::io::Error| DumpError { detail: format!("bad zip: {}", e.to_string().trim_start_matches("bad zip: ")), no_game: false };
        let mut z = Zip::open(path).map_err(zip_err)?;
        let exts: Vec<&str> = match want {
            Some(w) => w.extensions.to_vec(),
            None => systems::extensions(),
        };
        let mut members: Vec<_> = z
            .members
            .iter()
            .filter(|m| !m.is_dir() && exts.iter().any(|e| *e != ".dosz" && suffix(&m.name).to_lowercase() == *e))
            .cloned()
            .collect();
        let program = want.is_none() && z.members.iter().any(|m| dos::PROGRAMS.iter().any(|p| m.name.to_uppercase().ends_with(p)));
        if program {
            // Beside a program, text under another system's extension is no game: FreeDOS's
            // APPINFO/NAME.SV (its Swedish description) is not a Supervision cartridge.
            members.retain(|m| m.size > TEXT_LIMIT || z.read(m).map_or(true, |d| d.contains(&0)));
        }
        if members.is_empty() {
            if program {
                return read_dos(path, true); // no other system's game, and a program: a DOS game
            }
            return no_game("no game file in the zip");
        }
        if members.len() != 1 {
            return dump_error(format!("{} game files in the zip, not one", members.len()));
        }
        let m = &members[0];
        if m.size > ZIP_MEMBER_LIMIT {
            return dump_error(format!("zip member over {} MB", ZIP_MEMBER_LIMIT >> 20));
        }
        let name = Path::new(&m.name).file_name().map_or(m.name.clone(), |n| n.to_string_lossy().into_owned());
        (name, z.read(m).map_err(zip_err)?)
    } else {
        if size > READ_LIMIT {
            return dump_error(format!("over {} MB", READ_LIMIT >> 20));
        }
        match std::fs::read(path) {
            Ok(d) => (path.file_name().unwrap_or_default().to_string_lossy().into_owned(), d),
            Err(e) => return dump_error(format!("can't read: {}", strerror(&e))),
        }
    };
    let found = systems::by_extension(&name, Some(&data));
    if let (Some(w), Some(f)) = (want, found) {
        if f.id != w.id && suffix(&name).to_lowercase() == ".tap" {
            return no_game(format!("a {} tape, not a {} one", f.name, w.name));
        }
    }
    let sha1 = sha1(&data);
    Ok(Dump { name, data, sha1, system: want.or(found), files: None, disks: None })
}

/// A disc as its cue sheet and the tracks it names (images::cue_paths), keyed by its first data
/// track's sha1 (images::first_data). Its data is the cue's text: a core that runs discs is
/// handed their files, not one file's bytes. Only DOS runs discs yet, by read_dos, so this gives
/// a disc's key and nothing a core could run; like an ISO, a cue needs --system dos.
pub fn read_disc(path: &Path, want: Option<&'static System>) -> Result<Dump, DumpError> {
    let cant = |e: std::io::Error| DumpError { detail: format!("can't read: {}", strerror(&e)), no_game: false };
    let cue = std::fs::read(path).map_err(cant)?;
    let tracks = match images::cue_paths(path).map_err(cant)? {
        Ok(t) => t,
        Err(why) => return dump_error(why),
    };
    let Some(first) = images::first_data(&images::latin1(&cue)) else { return dump_error("the cue names no tracks") };
    let mut seen: Vec<&std::path::PathBuf> = Vec::new();
    let mut total = 0u64;
    for (_, p) in &tracks {
        if !seen.contains(&p) {
            seen.push(p);
            total += std::fs::metadata(p).map_err(cant)?.len();
        }
    }
    if total > DISC_READ_LIMIT {
        return dump_error(format!("over {} MB", DISC_READ_LIMIT >> 20));
    }
    let track = &tracks.iter().find(|(n, _)| *n == first).expect("the first data track is one the cue names").1;
    let sha1 = sha1_file(track).map_err(cant)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(Dump { name, data: cue, sha1, system: want, files: None, disks: None })
}

/// A game that is a folder of files, run where it lies (System.folders), keyed by the sha1 of a
/// line a file, `<sha1> <path in the folder>`, in path order. No dump list names one.
fn read_folder(path: &Path, system: &'static System) -> Result<Dump, DumpError> {
    let cant = |e: std::io::Error| DumpError { detail: format!("can't read: {}", strerror(&e)), no_game: false };
    let files = folder_files(path).map_err(cant)?;
    if files.is_empty() {
        return no_game("an empty folder");
    }
    let mut manifest = String::new();
    for f in &files {
        let inside = f.strip_prefix(path).unwrap_or(f).to_string_lossy();
        manifest.push_str(&format!("{} {inside}\n", sha1_file(f).map_err(cant)?));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(Dump { name, data: Vec::new(), sha1: sha1(manifest.as_bytes()), system: Some(system), files: None, disks: None })
}

/// Every file under a folder, in path order; hidden ones and links to folders left out.
pub fn folder_files(folder: &Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir)? {
            let e = e?;
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if p.is_file() {
                out.push(p);
            } else if p.is_dir() && !p.is_symlink() {
                stack.push(p);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// A GD-ROM as its .gdi and the track files it names, keyed by the game's own first data
/// track (images::gdi_first_data). Its data is the .gdi's text.
fn read_gdi(path: &Path, want: Option<&'static System>) -> Result<Dump, DumpError> {
    let cant = |e: std::io::Error| DumpError { detail: format!("can't read: {}", strerror(&e)), no_game: false };
    let gdi = std::fs::read(path).map_err(cant)?;
    let tracks = images::gdi_tracks(&images::latin1(&gdi));
    let Some(first) = images::gdi_first_data(&tracks) else { return dump_error("the gdi names no data track") };
    if first.contains(['/', '\\']) || first.is_empty() {
        return dump_error("the gdi's track isn't beside it");
    }
    let track = path.parent().unwrap_or(Path::new("")).join(first);
    let sha1 = sha1_file(&track).map_err(cant)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(Dump { name, data: gdi, sha1, system: want, files: None, disks: None })
}

/// A game on several disks or sides: an .m3u playlist naming their files, one a line (relative
/// to it, or absolute; # starts a comment), the disk it boots from first. Its name, data and
/// sha1 are the first disk's, so it is listed and captured as that dump, and `disks` holds them
/// all. Every file must be a dump of one system.
pub fn read_disks(path: &Path, system: Option<&str>) -> Result<Dump, DumpError> {
    let text = match std::fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => return dump_error(format!("can't read: {}", strerror(&e))),
    };
    let names: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    if names.is_empty() {
        return dump_error("the playlist names no disks");
    }
    if names.len() > DISKS_MOST {
        return dump_error(format!("the playlist names over {DISKS_MOST} disks"));
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut disks: Vec<Dump> = Vec::new();
    for n in names {
        let d = read(&parent.join(n), system)?;
        let first = disks.first().and_then(|f| f.system).map(|s| s.id);
        if d.files.is_some() || d.disks.is_some() || d.system.is_none() || first.is_some_and(|f| Some(f) != d.system.map(|s| s.id)) {
            return dump_error(format!("{n} isn't a disk of the same system as the first"));
        }
        disks.push(d);
    }
    let f = &disks[0];
    Ok(Dump { name: f.name.clone(), data: f.data.clone(), sha1: f.sha1.clone(), system: f.system, files: None, disks: Some(disks) })
}

/// A game on several tapes, as one: each later tape after the first, a TZX without its header
/// (the deck plays it on as one longer tape, which no core takes as a list).
pub fn joined_tape(disks: &[Dump]) -> Result<Vec<u8>, String> {
    const TZX: &[u8] = b"ZXTape!\x1a";
    const HEADER: usize = 10;
    let tzx = |d: &Dump| d.data.starts_with(TZX) && d.data.len() >= HEADER;
    let Some(first) = disks.first() else { return Err("no tapes".into()) };
    if disks.iter().any(|d| tzx(d) != tzx(first)) {
        return Err("its tapes are TAP and TZX both, which don't join".into());
    }
    let mut out = first.data.clone();
    for d in &disks[1..] {
        out.extend_from_slice(if tzx(d) { &d.data[HEADER..] } else { &d.data });
    }
    Ok(out)
}

fn dos_error(e: dos::Error) -> DumpError {
    match e {
        dos::Error::Io(e) => DumpError { detail: format!("can't read: {}", strerror(&e)), no_game: false },
        dos::Error::Value(v) => DumpError { detail: v, no_game: false },
    }
}

/// A DOS game: a zip, a .dosz, a folder, a disk image (images::ALONE) or a cue sheet with its
/// tracks. Keyed by its files (dos::dump_key: by its first data track when it is one CD and
/// nothing else, else dos::manifest); its data is the zip the core gets (dos::dosz), its start
/// chosen later (run::boot). It needs a DOS program, among its files or on a disk image of
/// theirs, or a floppy image to boot (dos::startable). With `quiet` (a zip nobody said was DOS),
/// a zip with no DOS program in it is no game.
pub fn read_dos(path: &Path, quiet: bool) -> Result<Dump, DumpError> {
    let files = dos::unpack(path).and_then(dos::canonical).map_err(dos_error)?;
    if !dos::startable(&files).map_err(dos_error)? {
        return if quiet { no_game("no DOS program in it") } else { dump_error("no DOS program in it") };
    }
    // The zip the core gets, when it fits in memory; a game with files left on disk (a CD image,
    // Data::OnDisk) has its zip written for the core a piece at a time (run::boot).
    let in_memory = files.values().all(|d| matches!(d, dos::Data::Bytes(_)));
    let data = if in_memory { dos::dosz(&files).map_err(|e| dos_error(e.into()))? } else { Vec::new() };
    let sha1 = dos::dump_key(&files).map_err(dos_error)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(Dump { name, data, sha1, system: systems::get("dos"), files: Some(files), disks: None })
}

// -- hashes.jsonl -----------------------------------------------------------------------

/// How DOS dumps are keyed: 1, a game that is one CD by its first data track (dos::dump_key).
pub const KEYED: i64 = 1;

/// One library file read by a scan: a line of hashes.jsonl, its fields in
/// the order a line is written in.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    /// Absolute.
    pub path: String,
    pub size: i64,
    /// st_mtime_ns.
    pub mtime: i64,
    /// The --system it was read for, "" for any.
    pub want: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub headerless: Option<String>,
    /// The dump's own size (a zip's member).
    #[serde(default)]
    pub bytes: i64,
    /// Unreadable: why; "" for a zip with no game of the system.
    #[serde(default)]
    pub error: Option<String>,
    /// A DOS game's programs as crc32:size, as DOS.dat names them.
    #[serde(default)]
    pub programs: Option<Vec<String>>,
    /// The KEYED its sha1 was made under (DOS).
    #[serde(default)]
    pub keyed: i64,
}

impl File {
    pub fn key(&self) -> String {
        format!("{}\t{}", self.want, self.path)
    }

    /// The line hashes.jsonl holds for it, as `json.dumps(e.__dict__)` writes it.
    pub fn line(&self) -> String {
        crate::json::dumps(&serde_json::to_value(self).expect("a file's fields are JSON"), None)
    }
}

/// `<work>/hashes.jsonl`: one line per file read, the last line for a file wins. Files keep
/// the order their first line came in.
pub struct Hashes {
    pub path: std::path::PathBuf,
    files: Vec<File>,
    index: std::collections::HashMap<String, usize>,
    pub added: usize,
    out: Option<std::fs::File>,
}

impl Hashes {
    pub fn new(work: &Path) -> Hashes {
        let mut h = Hashes { path: work.join("hashes.jsonl"), files: Vec::new(), index: Default::default(), added: 0, out: None };
        if let Ok(bytes) = std::fs::read(&h.path) {
            for line in String::from_utf8_lossy(&bytes).lines() {
                // A line cut short by a kill, or not a file's, is left out.
                if let Ok(e) = serde_json::from_str::<File>(line) {
                    h.put(e);
                }
            }
        }
        h
    }

    fn put(&mut self, e: File) {
        match self.index.get(&e.key()) {
            Some(&i) => self.files[i] = e,
            None => {
                self.index.insert(e.key(), self.files.len());
                self.files.push(e);
            }
        }
    }

    /// Every file, in the order they were first read.
    pub fn files(&self) -> &[File] {
        &self.files
    }

    /// The file's entry when it hasn't changed since it was read, and needn't be read again.
    pub fn get(&self, path: &str, want: &str, size: i64, mtime: i64) -> Option<&File> {
        let e = &self.files[*self.index.get(&format!("{want}\t{path}"))?];
        if e.system.as_deref() == Some("dos") && (e.programs.is_none() || e.keyed < KEYED) {
            return None; // read before DOS games were named by their programs, or a CD by its track
        }
        if e.error.as_deref().unwrap_or("").starts_with("can't read") {
            return None; // a file it couldn't open is tried again
        }
        (e.size == size && e.mtime == mtime).then_some(e)
    }

    /// sha1 -> a DOS game's programs as crc32:size.
    pub fn programs(&self) -> std::collections::HashMap<String, Vec<String>> {
        self.files
            .iter()
            .filter_map(|e| Some((e.sha1.clone()?, e.programs.clone().filter(|p| !p.is_empty())?)))
            .filter(|(s, _)| !s.is_empty())
            .collect()
    }

    pub fn add(&mut self, e: File) -> std::io::Result<()> {
        use std::io::Write;
        if self.out.is_none() {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            self.out = Some(std::fs::OpenOptions::new().create(true).append(true).open(&self.path)?);
        }
        let out = self.out.as_mut().expect("opened");
        out.write_all((e.line() + "\n").as_bytes())?;
        out.flush()?;
        self.put(e);
        self.added += 1;
        Ok(())
    }

    /// Rewrite the file with one line a file, when this scan added any.
    pub fn close(&mut self) -> std::io::Result<()> {
        if self.out.take().is_none() {
            return Ok(());
        }
        let tmp = self.path.with_extension("tmp");
        let text: String = self.files.iter().map(|e| e.line() + "\n").collect();
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.path)
    }

    /// The library files whose dump has this sha1, sorted, once each.
    pub fn sha1(&self, sha1: &str) -> Vec<String> {
        let paths: std::collections::BTreeSet<&String> =
            self.files.iter().filter(|e| e.sha1.as_deref() == Some(sha1)).map(|e| &e.path).collect();
        paths.into_iter().cloned().collect()
    }

    /// The dumps that are only ever a later disk of a game on several (`sets`), among the
    /// files below `/library/<system>/`, however a place mounted the library.
    pub fn later_disks(&self, system: &str) -> std::collections::HashSet<String> {
        let below = format!("/library/{system}/");
        let files: std::collections::BTreeMap<&str, &str> =
            self.files.iter().filter_map(|f| Some((f.path.split_once(&below)?.1, f.sha1.as_deref()?))).collect();
        let paths: Vec<String> = files.keys().map(|p| p.to_string()).collect();
        let (mut first, mut later) = (std::collections::HashSet::new(), std::collections::HashSet::new());
        for set in sets(&paths) {
            for (i, disk) in set.iter().enumerate() {
                if let Some(sha1) = disk.to_str().and_then(|p| files.get(p)) {
                    if i == 0 { &mut first } else { &mut later }.insert(sha1.to_string());
                }
            }
        }
        later.retain(|sha1| !first.contains(sha1));
        later
    }
}

/// The sha1 of a dump without its copier header, where the lists also name dumps that way
/// (a NES file's 16-byte iNES header or an FDS file's 16-byte fwNES header); else None.
pub fn headerless(system: Option<&System>, data: &[u8]) -> Option<String> {
    let strip = match system.map(|s| s.id) {
        Some("nes") => data.starts_with(b"NES\x1a"),
        Some("fds") => data.starts_with(b"FDS\x1a"),
        _ => false,
    };
    (strip && data.len() > 16).then(|| sha1(&data[16..]))
}

// -- scanning a folder ------------------------------------------------------------------

fn file_names(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder)
        .map(|rd| rd.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default()
}

/// Every file under `folder` a system captures (by extension) and every zip, in name order,
/// top down. Hidden files and folders are left out.
/// For DOS, a folder that holds a program or a disk image is a game, given whole, and so
/// is a CD or disk image on its own and a cue sheet with its tracks; a file a cue sheet in
/// its folder names is a track of that disc, never given on its own.
pub fn files(folder: &Path, system: Option<&str>) -> Vec<std::path::PathBuf> {
    if system.and_then(systems::get).is_some_and(|s| s.folders) {
        let mut games: Vec<std::path::PathBuf> =
            std::fs::read_dir(folder).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
        games.retain(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.') || n == "images"));
        games.sort();
        return games;
    }
    let mut exts: Vec<String> = match system.and_then(systems::get) {
        Some(s) => s.extensions.iter().map(|e| e.to_string()).collect(),
        None => systems::extensions().into_iter().map(String::from).collect(),
    };
    let dos = system == Some("dos");
    if dos {
        exts.extend(dos::ALONE.iter().chain([".CUE"].iter()).map(|e| e.to_lowercase()));
    }
    exts.push(".zip".into());
    let mut out = Vec::new();
    walk_folder(folder, &exts, dos, &mut out);
    out
}

fn walk_folder(root: &Path, exts: &[String], dos: bool, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    let (mut dirs, mut names) = (Vec::new(), Vec::new());
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if e.path().is_dir() {
            dirs.push(name);
        } else {
            names.push(name);
        }
    }
    dirs.retain(|d| !d.starts_with('.'));
    dirs.sort();
    if dos {
        let ends: Vec<&str> = dos::PROGRAMS.iter().chain([".ISO", ".CUE", ".IMG", ".IMA"].iter()).copied().collect();
        let games: Vec<String> = dirs
            .iter()
            .filter(|d| file_names(&root.join(d)).iter().any(|n| ends.iter().any(|e| n.to_uppercase().ends_with(e))))
            .cloned()
            .collect();
        dirs.retain(|d| !games.contains(d));
        out.extend(games.iter().map(|d| root.join(d)));
    }
    let mut tracks: Vec<String> = Vec::new();
    if exts.iter().any(|e| e == ".cue") {
        for n in names.iter().filter(|n| n.to_lowercase().ends_with(".cue")) {
            if let Ok(Ok(paths)) = images::cue_paths(&root.join(n)) {
                tracks.extend(
                    paths
                        .iter()
                        .filter(|(_, p)| p.parent() == Some(root))
                        .filter_map(|(_, p)| Some(p.file_name()?.to_string_lossy().into_owned())),
                );
            }
        }
    }
    names.sort();
    for n in names {
        if !n.starts_with('.') && !tracks.contains(&n) && exts.contains(&suffix(&n).to_lowercase()) {
            out.push(root.join(n));
        }
    }
    for d in dirs {
        let p = root.join(d);
        if !p.is_symlink() {
            walk_folder(&p, exts, dos, out);
        }
    }
}

fn mtime_ns(m: &std::fs::Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;
    m.mtime() * 1_000_000_000 + m.mtime_nsec()
}

/// (size, modification time in ns) of a file, or of a folder's files together (their sum and the
/// newest), so a DOS game's folder reads again when any file in it changes; a cue sheet's with
/// its tracks', so a disc reads again when a track changes.
pub fn stat(p: &Path) -> std::io::Result<(i64, i64)> {
    if !p.is_dir() {
        let m = std::fs::metadata(p)?;
        let (mut size, mut newest) = (m.len() as i64, mtime_ns(&m));
        if suffix(&p.to_string_lossy()).to_lowercase() == ".cue" {
            if let Ok(tracks) = images::cue_paths(p)? {
                let mut seen: Vec<std::path::PathBuf> = Vec::new();
                for (_, q) in tracks {
                    if !seen.contains(&q) {
                        let m = std::fs::metadata(&q)?;
                        size += m.len() as i64;
                        newest = newest.max(mtime_ns(&m));
                        seen.push(q);
                    }
                }
            }
        }
        return Ok((size, newest));
    }
    let (mut size, mut newest) = (0i64, 0i64);
    let mut stack = vec![p.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let q = e.path();
            if q.is_file() {
                let m = std::fs::metadata(&q)?;
                size += m.len() as i64;
                newest = newest.max(mtime_ns(&m));
            } else if q.is_dir() && !q.is_symlink() {
                stack.push(q);
            }
        }
    }
    Ok((size, newest))
}

/// Hash every dump under `folder` (only `system`'s, when given), reading a file again only
/// when its size or time changed since the last scan. Returns them in name order, zips with
/// no game of the system left out. `progress(n)` is called every 500 files read.
pub fn scan(folder: &Path, work: &Path, system: Option<&str>, mut progress: impl FnMut(usize)) -> std::io::Result<Vec<File>> {
    let mut hashes = Hashes::new(work);
    let mut out = Vec::new();
    let mut fresh = 0;
    let want = system.unwrap_or("").to_string();
    let root = std::fs::canonicalize(folder).unwrap_or_else(|_| std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf()));
    let blank = |path: &str, size: i64, mtime: i64| File {
        path: path.to_string(),
        size,
        mtime,
        want: want.clone(),
        sha1: None,
        system: None,
        headerless: None,
        bytes: 0,
        error: None,
        programs: None,
        keyed: 0,
    };
    let result = (|| {
        for p in files(&root, system) {
            let path = p.to_string_lossy().into_owned();
            let (size, mtime) = match stat(&p) {
                Ok(s) => s,
                Err(e) => {
                    out.push(File { error: Some(format!("can't read: {}", strerror(&e))), ..blank(&path, 0, 0) });
                    continue;
                }
            };
            let e = match hashes.get(&path, &want, size, mtime) {
                Some(e) => e.clone(),
                None => {
                    let mut e = blank(&path, size, mtime);
                    match read(&p, system) {
                        Ok(d) => {
                            e.sha1 = Some(d.sha1.clone());
                            e.bytes = match &d.files {
                                None => d.data.len() as i64,
                                Some(f) => f.values().map(|v| v.len() as i64).sum(),
                            };
                            e.system = d.system.map(|s| s.id.to_string());
                            e.headerless = headerless(d.system, &d.data);
                            if let Some(f) = &d.files {
                                match dos::program_keys(f) {
                                    Ok(k) => {
                                        e.programs = Some(k);
                                        e.keyed = KEYED;
                                    }
                                    Err(x) => {
                                        e = blank(&path, size, mtime);
                                        e.error = Some(dos_error(x).detail);
                                    }
                                }
                            }
                        }
                        Err(x) if x.no_game => e.error = Some(String::new()),
                        Err(x) => e.error = Some(x.detail),
                    }
                    hashes.add(e.clone())?;
                    fresh += 1;
                    if fresh % 500 == 0 {
                        progress(fresh);
                    }
                    e
                }
            };
            if e.error.as_deref() != Some("") {
                out.push(e);
            }
        }
        Ok(())
    })();
    let closed = hashes.close();
    result.and(closed).map(|()| out)
}

// -- a game on several disks ------------------------------------------------------------

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// SIDE_MARK at `i` of `s`, as re matches it there: its end, and the side it names.
fn side_mark_at(s: &[char], i: usize) -> Option<(usize, u32)> {
    let lead = |c: char| images::py_space(c) || "([_-".contains(c);
    // `[\s(\[_-]*` then `\b`: backtracking can only give back lead characters, and the
    // keyword after them must start at a word boundary, so the longest run decides.
    let mut j = i;
    while j < s.len() && lead(s[j]) {
        j += 1;
    }
    if j > 0 && word_char(s[j - 1]) {
        return None;
    }
    let lower: String = s[j..s.len().min(j + 4)].iter().map(char::to_ascii_lowercase).collect();
    if !["side", "disk", "disc"].contains(&lower.as_str()) {
        return None;
    }
    let mut k = j + 4;
    let sep = |c: char| images::py_space(c) || c == '_' || c == '-';
    while k < s.len() && sep(s[k]) {
        k += 1;
    }
    // `[\s_-]*` gives back separators only to start the number on one, which no
    // alternative can, so the number starts after them all.
    let rest: Vec<char> = s[k..].iter().map(char::to_ascii_lowercase).collect();
    let not_word_at = |at: usize| at >= s.len() || !s[at].is_ascii_alphanumeric();
    let alternatives: [(&str, Option<u32>); 10] = [
        ("#", None), // [0-9][0-9]?
        ("@", None), // [a-d]
        ("one", Some(1)),
        ("two", Some(2)),
        ("three", Some(3)),
        ("four", Some(4)),
        ("iii", Some(3)),
        ("ii", Some(2)),
        ("iv", Some(4)),
        ("i", Some(1)),
    ];
    for (alt, value) in alternatives {
        let (len, side) = match alt {
            // Amiga games number their disks from 0 as often as from 1, and past 9.
            "#" => {
                let digits: String = rest.iter().take(2).take_while(|c| c.is_ascii_digit()).collect();
                match digits.parse() {
                    Ok(n) => (digits.len(), n),
                    Err(_) => continue,
                }
            }
            "@" => match rest.first() {
                Some(c @ 'a'..='d') => (1, *c as u32 - 'a' as u32 + 1),
                _ => continue,
            },
            word => {
                let w: Vec<char> = word.chars().collect();
                if rest.len() < w.len() || rest[..w.len()] != w[..] {
                    continue;
                }
                (w.len(), value.expect("a word's side"))
            }
        };
        let after = k + len;
        // `(?:\s*of\s*[1-9])?` then `(?![a-z0-9])`: with the "of" part first, else without it.
        let mut ends = Vec::new();
        let mut m = after;
        while m < s.len() && images::py_space(s[m]) {
            m += 1;
        }
        if s.len() >= m + 2 && s[m].eq_ignore_ascii_case(&'o') && s[m + 1].eq_ignore_ascii_case(&'f') {
            let mut n = m + 2;
            while n < s.len() && images::py_space(s[n]) {
                n += 1;
            }
            if n < s.len() && ('1'..='9').contains(&s[n]) {
                ends.push(n + 1);
            }
        }
        ends.push(after);
        for end in ends {
            if not_word_at(end) {
                let mut e = end;
                while e < s.len() && (images::py_space(s[e]) || ")]!".contains(s[e])) {
                    e += 1;
                }
                return Some((e, side));
            }
        }
    }
    None
}

/// The disk an Amiga name ends on without saying "disk": "Bcrypt2", "Carthage01",
/// "moonstone (3)", "Oscar 1of2", "BAT - 2-2", "Utopia-b". Where it starts and ends, and which.
fn trailing_disk(stem: &[char]) -> Option<(usize, usize, u32)> {
    let mut end = stem.len();
    while end > 0 && images::py_space(stem[end - 1]) {
        end -= 1;
    }
    let digit = |i: usize| stem.get(i).and_then(|c| c.to_digit(10));
    let joiner = |i: usize| i > 0 && (images::py_space(stem[i - 1]) || stem[i - 1] == '-');
    if end > 0 && stem[end - 1] == ')' {
        let n = digit(end.checked_sub(2)?)?;
        return (end >= 3 && stem[end - 3] == '(' && n > 0).then(|| (end - 3, stem.len(), n));
    }
    if end > 1 && joiner(end - 1) {
        if let c @ 'a'..='d' = stem[end - 1].to_ascii_lowercase() {
            return (stem[end - 2] == '-').then(|| (end - 2, stem.len(), c as u32 - 'a' as u32 + 1));
        }
    }
    let last = digit(end.checked_sub(1)?)?;
    let mut start = end - 1;
    if start >= 2 && stem[start - 1].eq_ignore_ascii_case(&'f') && stem[start - 2].eq_ignore_ascii_case(&'o') {
        // "1of2": the disk is the number before it.
        start -= 3.min(start);
        return digit(start).filter(|&n| n > 0 && n <= last).map(|n| (start, stem.len(), n));
    }
    if start >= 3 && stem[start - 1] == '-' && digit(start - 2).is_some_and(|n| n > 0 && n <= last) && joiner(start - 2) {
        // "BAT - 2-2".
        start -= 2;
        return Some((start, stem.len(), digit(start)?));
    }
    if start > 0 && stem[start - 1] == '0' {
        start -= 1;
    } else if last == 0 || (start > 0 && digit(start - 1).is_some_and(|d| d > 3)) {
        // A year or a version ("Kickoff 90", "f1 94"), not a disk.
        return None;
    }
    (last > 0).then_some((start, stem.len(), last))
}

/// A mark in brackets that says more than the number: "(Disk 1 of 4 Boot)", "(Side B Scenario
/// Disk)", "(Disk 2 of 2 Side A Dungeon 1)", "(Tape 1 of 2 Side B)". The brackets' start and end,
/// and the place in the set: a disk's number, or with a side too, 16 places a disk.
fn labelled_mark(s: &[char]) -> Option<(usize, usize, u32, bool)> {
    let open = s.iter().enumerate().filter(|(_, &c)| c == '(');
    let mut found = None;
    for (start, _) in open {
        let Some(end) = s[start..].iter().position(|&c| c == ')').map(|n| start + n + 1) else { continue };
        let inside: String = s[start + 1..end - 1].iter().collect::<String>().to_ascii_lowercase();
        let Some(place) = place_in_set(&inside.split_whitespace().collect::<Vec<_>>()) else { continue };
        // Numbered tapes are their own set: a library may name the same sides "Side 1" to
        // "Side 4" beside them.
        if found.replace((start, end, place, inside.starts_with("tape"))).is_some() {
            return None;
        }
    }
    found
}

/// The place a bracket's words name: a disk or tape, "of" how many, and a side, then any label.
fn place_in_set(words: &[&str]) -> Option<u32> {
    let number = |w: &str| {
        let w = w.strip_prefix('#').unwrap_or(w);
        match w.as_bytes() {
            [c @ b'a'..=b'i'] => Some(u32::from(c - b'a') + 1),
            _ if w.len() <= 2 => w.parse().ok(),
            _ => None,
        }
    };
    let (&kind, rest) = words.split_first()?;
    if !["disk", "disc", "side", "tape"].contains(&kind) {
        return None;
    }
    let (&n, mut rest) = rest.split_first()?;
    let n: u32 = number(n)?;
    if let ["of", of, after @ ..] = rest {
        // "of 23" isn't a game's own disks: left to the plain mark.
        if !matches!(of.as_bytes(), [b'1'..=b'9']) {
            return None;
        }
        rest = after;
    }
    match rest {
        ["side", side, ..] if kind != "side" => Some(n.checked_sub(1)? * 16 + number(side)?),
        // A tape with no side is a tape's number alone, which names no disk.
        _ if kind == "tape" => None,
        _ => Some(n),
    }
}

/// A file name's game and which of its disks or sides it is, from its mark: "(Side 2)", "(Disk 1
/// of 2)", "(Side B)", "Side2", "-side2 ", "Side II". Words that only contain one (Darkside,
/// Inside Out, Disk97a, a compilation's "Disk 847") aren't marks. "Street Rod (Side 2).d64" is
/// ("street rod", 2): the game is the name without the mark or extension, folded to lower case
/// and single spaces, for matching the other sides. None for a name with no mark, or more than
/// one, or nothing but one.
pub fn side_of(name: &str) -> Option<(String, u32)> {
    let base = Path::new(name).file_name().map_or(name.to_string(), |b| b.to_string_lossy().into_owned());
    let ext = suffix(&base);
    let mut stem: Vec<char> = base[..base.len() - ext.len()].chars().collect();
    // An Amiga's disks are named "Game_Disk1.adf": there an underscore parts words, where on
    // other machines it joins the mark to the word before it.
    if ext.eq_ignore_ascii_case(".adf") || ext.eq_ignore_ascii_case(".adz") {
        for c in stem.iter_mut().filter(|c| **c == '_') {
            *c = ' ';
        }
    }
    // re.finditer: the leftmost match, then on from its end (an empty match is impossible)
    let mut marks = Vec::new();
    let mut i = 0;
    while i < stem.len() {
        match side_mark_at(&stem, i) {
            Some((end, side)) => {
                marks.push((i, end, side));
                i = end;
            }
            None => i += 1,
        }
    }
    let mut tapes = false;
    let (start, end, side) = match (labelled_mark(&stem), &marks[..]) {
        (Some((start, end, place, tape)), _) => {
            tapes = tape;
            (start, end, place)
        }
        (None, &[one]) => one,
        // An Amiga's disks are mostly numbered with no word: "hrtchi-1", "Apidya2", "Zool (1)".
        (None, []) if ext.eq_ignore_ascii_case(".adf") || ext.eq_ignore_ascii_case(".adz") => trailing_disk(&stem)?,
        _ => return None,
    };
    let joined: String = stem[..start].iter().chain([' '].iter()).chain(stem[end..].iter()).collect::<String>().to_lowercase();
    let cleaned: String = joined.chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { ' ' }).collect();
    let mut title = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if tapes {
        title.push_str(" tapes");
    }
    title.chars().any(|c| c.is_ascii_lowercase()).then_some((title, side))
}

/// The games on several disks among these files: the files in one folder whose names mark
/// the same game's sides, side 1 among them and no side twice, each set in side order.
pub fn sets(paths: &[String]) -> Vec<Vec<std::path::PathBuf>> {
    let mut out = sets_by(paths, side_of);
    out.extend(lettered_sets(paths));
    out
}

/// Amiga disks named by a letter alone ("woda", "wodb"): all of a folder's floppies, none
/// marked any other way, their names the same but for a last letter running from a.
fn lettered_sets(paths: &[String]) -> Vec<Vec<std::path::PathBuf>> {
    let mut folders: std::collections::BTreeMap<(&Path, String), Vec<(String, &Path)>> = Default::default();
    for p in paths.iter().map(Path::new) {
        let Some(name) = p.file_name().map(|n| n.to_string_lossy().to_lowercase()) else { continue };
        let ext = suffix(&name).to_string();
        if ext == ".adf" || ext == ".adz" {
            let stem = name[..name.len() - ext.len()].to_string();
            folders.entry((p.parent().unwrap_or(Path::new("")), ext)).or_default().push((stem, p));
        }
    }
    folders
        .into_values()
        .filter_map(|mut disks| {
            disks.sort();
            let first = disks[0].0.strip_suffix('a').filter(|p| !p.is_empty())?.to_string();
            let lettered = disks.iter().zip('a'..).all(|((stem, path), letter)| {
                stem.strip_suffix(letter) == Some(first.as_str()) && side_of(&path.to_string_lossy()).is_none()
            });
            (lettered && (2..=DISKS_MOST).contains(&disks.len())).then(|| disks.into_iter().map(|(_, p)| p.to_path_buf()).collect())
        })
        .collect()
}

/// `sets` for C64 disks too that only end on their number ("Tone1", "Borrowed Time 2"). Some
/// are sequels of one another: for a run that may try a pairing and see, not for saying which
/// files are one game.
pub fn numbered_sets(paths: &[String]) -> Vec<Vec<std::path::PathBuf>> {
    sets_by(paths, |name| {
        let (stem, ext) = name.rsplit_once('.')?;
        // trailing_disk takes an Amiga's extension as its word that a number alone counts.
        ["d64", "g64"].contains(&ext.to_ascii_lowercase().as_str()).then(|| side_of(name).or_else(|| side_of(&format!("{stem}.adf"))))?
    })
}

fn sets_by(paths: &[String], side: impl Fn(&str) -> Option<(String, u32)>) -> Vec<Vec<std::path::PathBuf>> {
    type Key = (String, String, String);
    let mut found: std::collections::BTreeMap<Key, std::collections::BTreeMap<u32, Vec<std::path::PathBuf>>> = Default::default();
    for p in paths {
        let p = Path::new(p);
        let name = p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        if let Some((title, side)) = side(&name) {
            let parent = p.parent().map_or(String::new(), |d| d.to_string_lossy().into_owned());
            found.entry((parent, suffix(&name).to_lowercase(), title)).or_default().entry(side).or_default().push(p.to_path_buf());
        }
    }
    found
        .into_values()
        .filter(|sides| sides.contains_key(&1) && sides.len() > 1 && sides.values().all(|v| v.len() == 1))
        .map(|sides| sides.into_values().map(|mut v| v.remove(0)).collect())
        .collect()
}

/// Write an .m3u naming these disks, in their order, as `to`.
pub fn playlist(disks: &[std::path::PathBuf], to: &Path) -> std::io::Result<()> {
    let text: String = disks.iter().map(|d| format!("{}\n", std::fs::canonicalize(d).unwrap_or_else(|_| d.clone()).display())).collect();
    std::fs::write(to, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_disk_is_not_a_game_of_its_own() {
        let dir = std::env::temp_dir().join(format!("pd-later-disks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // One library mounted at two places, and a sequel in a folder of its own.
        let lines: String = [
            ("/mnt/a/library/amiga/Agony/agony-1.adf", "one"),
            ("/mnt/a/library/amiga/Agony/agony-2.adf", "two"),
            ("/volumes/b/library/amiga/Agony/agony-1.adf", "one"),
            ("/volumes/b/library/amiga/Agony/agony-2.adf", "two"),
            ("/mnt/a/library/amiga/Zork/Zork 1.adf", "zork"),
            ("/mnt/a/library/amiga/Zork2/Zork 2.adf", "sequel"),
        ]
        .iter()
        .map(|(path, sha1)| format!("{}\n", serde_json::json!({ "path": path, "sha1": sha1, "size": 1, "mtime": 0, "want": "" })))
        .collect();
        std::fs::write(dir.join("hashes.jsonl"), lines).unwrap();
        assert_eq!(Hashes::new(&dir).later_disks("amiga"), ["two".to_string()].into());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sides() {
        // the cases it was written for, and the edges of its pattern
        let cases: &[(&str, Option<(&str, u32)>)] = &[
            ("Street Rod (Side 2).d64", Some(("street rod", 2))),
            ("Street Rod (Side 1).d64", Some(("street rod", 1))),
            ("Joe & Mac_Disk0.adf", Some(("joe mac", 0))),
            ("Jonathan_Disk10.adf", Some(("jonathan", 10))),
            ("Game (Disk 1 of 2).d64", Some(("game", 1))),
            ("Game (Side B).d64", Some(("game", 2))),
            ("GameSide2.d64", None),
            ("Game Side2.d64", Some(("game", 2))),
            ("game-side2 .d64", Some(("game", 2))),
            ("Game Side II.d64", Some(("game", 2))),
            ("Game Side III.d64", Some(("game", 3))),
            ("Game Side IV.d64", Some(("game", 4))),
            ("Game Disk One.d64", Some(("game", 1))),
            ("Darkside.d64", None),
            ("Inside Out.d64", None),
            ("Disk97a.d64", None),
            ("Compilation Disk 847.d64", None),
            ("Side 1.d64", None),
            ("Game (Side 1) (Side 2).d64", None),
            ("Game (Disk 1 of 23).d64", Some(("game of 23", 1))),
            ("Game_Side_1.d64", None),
            ("Game (Side A) [cr].d64", Some(("game cr", 1))),
            ("Game Disk E.d64", None),
            ("Game Disc 3!.d64", Some(("game", 3))),
            ("Mm1 (Side B).d64", Some(("mm1", 2))),
            ("Curse of the Azure Bonds (Disk 3).d64", Some(("curse of the azure bonds", 3))),
            ("Ski Or Die Side2.d64", Some(("ski or die", 2))),
            ("Katakis Side II.d64", Some(("katakis", 2))),
            ("Airborne Ranger-side2 Microprose.d64", Some(("airborne ranger microprose", 2))),
            ("6 a Side Soccer.t64", None),
            ("Disk 847.d64", None),
            ("Mm2sidee.d64", None),
            ("Star Ranger-disk.t64", None),
            ("Street Rod 1.d64", None),
            ("Disk 2 -.d64", None),
            ("18th_Hole_Disk2.adf", Some(("18th hole", 2))),
            ("Altered Destiny_Disk1.adf", Some(("altered destiny", 1))),
            ("Some_Game_Disk3.ADZ", Some(("some game", 3))),
            ("Game_Disk_1.adf", Some(("game", 1))),
            ("hrtchi-2.adf", Some(("hrtchi", 2))),
            ("Apidya1.adf", Some(("apidya", 1))),
            ("carthage02.adf", Some(("carthage", 2))),
            ("moonstone (3).adz", Some(("moonstone", 3))),
            ("Oscar_2of2.Adf", Some(("oscar", 2))),
            ("BAT - 1-2.adf", Some(("bat", 1))),
            ("ELVIR2-4.ADF", Some(("elvir2", 4))),
            ("Utopia-b.adf", Some(("utopia", 2))),
            ("Kickoff 90.adf", None),
            ("Utopia.adf", None),
            ("1.adf", None),
            // A label after the number, and a side after the disk.
            ("The Bard's Tale (Disk 1 of 4 Boot).dsk", Some(("the bard s tale", 1))),
            ("The Bard's Tale (Disk 2 of 4 Character).dsk", Some(("the bard s tale", 2))),
            ("Bard II (Disk 1 of 2 Side A Boot).dsk", Some(("bard ii", 1))),
            ("Bard II (Disk 1 of 2 Side B Character).dsk", Some(("bard ii", 2))),
            ("Bard II (Disk 2 of 2 Side A Dungeon 1).dsk", Some(("bard ii", 17))),
            ("Tangled Tales (Disk 1 of 2 Side B Adventure 3).nib", Some(("tangled tales", 2))),
            ("Game (Side A Master Disk).dsk", Some(("game", 1))),
            ("Game (Tape 2 of 2 Side B).tzx", Some(("game tapes", 18))),
            ("Game (Disk 847).d64", None),
        ];
        for (name, want) in cases {
            assert_eq!(side_of(name), want.map(|(t, n)| (t.to_string(), n)), "{name}");
        }
        let got = sets(&[
            "/l/a/Rod (Side 2).d64".into(),
            "/l/a/Rod (Side 1).d64".into(),
            "/l/a/Solo (Side 2).d64".into(),
            "/l/b/Rod (Side 1).d64".into(),
            "/l/a/Rod (Side 1).g64".into(),
        ]);
        assert_eq!(got, vec![vec![std::path::PathBuf::from("/l/a/Rod (Side 1).d64"), std::path::PathBuf::from("/l/a/Rod (Side 2).d64")]]);
        // test_library.test_sets
        let found = sets(&[
            "/l/Viz/Viz (Side 2).d64".into(),
            "/l/Viz/Viz (Side 1).d64".into(),
            "/l/Other.d64".into(),
            "/l/Mm1/Mm1 (Side B).d64".into(),
            "/l/Mm1/Mm1 (Side A).d64".into(),
            "/l/Mm1/Mm1 (Side C).d64".into(),
            "/l/Curse/Curse (Disk 2).d64".into(),
            "/l/Curse/Curse (Disk 3).d64".into(),
            "/l/Ski Or Die Side2.d64".into(),
            "/l/Ski Or Die/Ski Or Die (Side 1).d64".into(),
        ]);
        let names: Vec<Vec<String>> =
            found.iter().map(|s| s.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()).collect();
        assert_eq!(
            names,
            vec![vec!["Mm1 (Side A).d64", "Mm1 (Side B).d64", "Mm1 (Side C).d64"], vec!["Viz (Side 1).d64", "Viz (Side 2).d64"]]
        );
    }
    #[test]
    fn disks_named_by_a_letter_alone_are_a_set() {
        let got = |names: &[&str]| sets(&names.iter().map(|n| format!("/l/G/{n}")).collect::<Vec<_>>()).concat().len();
        assert_eq!(got(&["wodb.adf", "woda.adf"]), 2);
        assert_eq!(got(&["zool2a.adf", "zool2b.adf", "zool2c.adf"]), 3);
        // Other files beside them, or a gap: not one game's disks.
        assert_eq!(got(&["myth a.adf", "myth b.adf", "demo.adf"]), 0);
        assert_eq!(got(&["gola.adf", "golc.adf"]), 0);
    }
}
