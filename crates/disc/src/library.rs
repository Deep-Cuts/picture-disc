//! Reading dumps: one file, the one game in a zip, a DOS game's files, a set of disks.
//!
//! As picturedisc/library.py's `read`. Scanning a library folder comes with task 0609ed14.

use std::path::Path;

use sha1::{Digest, Sha1};

use crate::dos::{self, Files};
use crate::pixels::hex;
use crate::systems::{self, System};
use crate::zip::Zip;

/// A file over this is not read.
pub const READ_LIMIT: u64 = 96 * 1024 * 1024;
/// Nor a zip member over this.
pub const ZIP_MEMBER_LIMIT: u64 = 64 * 1024 * 1024;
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

fn sha1(data: &[u8]) -> String {
    hex(&Sha1::digest(data))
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
        return dump_error("a cue sheet's disc isn't read by the Rust host yet");
    }
    let (name, data) = if lower == ".zip" {
        let zip_err =
            |e: std::io::Error| DumpError { detail: format!("bad zip: {}", e.to_string().trim_start_matches("bad zip: ")), no_game: false };
        let mut z = Zip::open(path).map_err(zip_err)?;
        let exts: Vec<&str> = match want {
            Some(w) => w.extensions.to_vec(),
            None => systems::extensions(),
        };
        let members: Vec<_> = z
            .members
            .iter()
            .filter(|m| !m.is_dir() && exts.iter().any(|e| *e != ".dosz" && suffix(&m.name).to_lowercase() == *e))
            .cloned()
            .collect();
        if members.is_empty() {
            if want.is_none() && z.members.iter().any(|m| dos::PROGRAMS.iter().any(|p| m.name.to_uppercase().ends_with(p))) {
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

/// A game on several disks or sides: an .m3u naming their files, one a line, the disk it
/// boots from first. Its name, data and sha1 are the first disk's.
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

/// A DOS game: a zip, a .dosz, a folder or a disk image, keyed by its files.
pub fn read_dos(path: &Path, quiet: bool) -> Result<Dump, DumpError> {
    let mapped = |e: dos::Error| match e {
        dos::Error::Io(e) => DumpError { detail: format!("can't read: {}", strerror(&e)), no_game: false },
        dos::Error::Value(v) => DumpError { detail: v, no_game: false },
    };
    let files = dos::unpack(path).and_then(dos::canonical).map_err(mapped)?;
    if !dos::startable(&files).map_err(mapped)? {
        return if quiet { no_game("no DOS program in it") } else { dump_error("no DOS program in it") };
    }
    let in_memory = files.values().all(|d| matches!(d, dos::Data::Bytes(_)));
    let data = if in_memory { dos::dosz(&files).map_err(|e| mapped(e.into()))? } else { Vec::new() };
    let sha1 = dos::dump_key(&files).map_err(mapped)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(Dump { name, data, sha1, system: systems::get("dos"), files: Some(files), disks: None })
}

// -- hashes.jsonl -----------------------------------------------------------------------

/// How DOS dumps are keyed: 1, a game that is one CD by its first data track (dos.dump_key).
pub const KEYED: i64 = 1;

/// One library file read by a scan: a line of hashes.jsonl (library.File), its fields in
/// the Python version's order, which is the order a line is written in.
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
/// the order their first line came in, as the Python version's dict does.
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
}
