//! Arcade sets for the pinned MAME (docs/arcade.md): the library's sets are of an older MAME, so
//! each game's set is rebuilt for this one from the same ROMs, found by their CRC-32 in any zip
//! of the folders named, and checked against MAME's own SHA-1s.
//!
//! What MAME's set of a game holds comes from its `-listxml`, the list of every machine and the
//! ROMs each needs. One zip holds everything: the game's ROMs, its BIOS's and its devices',
//! since MAME looks for a device's ROMs in the game's own zip too. The zips are stored and
//! sorted, so one library gives one set the same bytes every time.
//!
//! A game's disk images (CHDs) lie in a folder of the set's name beside its zip. They are too big
//! to copy, so the built set gets a folder of links to them, and its zip a list of their SHA-1s:
//! games whose ROMs are all their board's would otherwise build the same zip.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, BufRead, Cursor, Read};
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

use crate::pixels::hex;
use crate::reasons::Reason;
use crate::rotate::Rotate;
use crate::zip::{self, Entry, Zip};

/// The MAME whose sets these are: the pinned core's (cores.toml).
pub const VERSION: &str = "0.289";
pub const LIST_URL: &str = "https://github.com/mamedev/mame/releases/download/mame0289/mame0289lx.zip";
pub const LIST_SHA256: &str = "d5d8f40223aef8afddbb846c003402d4e348d07d3a867e6686267895ddbd2817";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rom {
    pub name: String,
    pub size: u64,
    pub crc: u32,
    pub sha1: String,
    pub region: String,
    pub bios: String,
}

impl Rom {
    /// A programmable logic chip's fuse map. MAME keeps it for the record and never reads it,
    /// so a set without its dump gets zeros the size of one (docs/arcade.md).
    pub fn logic(&self) -> bool {
        let r = self.region.rsplit(':').next().unwrap_or("").to_ascii_lowercase();
        self.size <= 8192 && (r.contains("pld") || r == "pals" || r == "pal" || r == "gals")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disk {
    pub name: String,
    /// The SHA-1 a CHD's header carries.
    pub sha1: String,
}

#[derive(Clone, Debug, Default)]
pub struct Machine {
    pub name: String,
    pub source: String,
    pub cloneof: String,
    pub romof: String,
    pub bios_set: bool,
    pub device: bool,
    pub runnable: bool,
    pub mechanical: bool,
    pub description: String,
    pub roms: Vec<Rom>,
    pub default_bios: String,
    pub disks: Vec<Disk>,
    pub devices: Vec<String>,
    /// MAME's own word on the emulation: good, imperfect or preliminary.
    pub emulation: String,
    /// Degrees clockwise the screen is turned to be seen upright.
    pub rotate: u16,
    pub gambling: bool,
    pub screens: u32,
}

impl Machine {
    /// The game it is a version of.
    pub fn parent(&self) -> &str {
        if self.cloneof.is_empty() {
            &self.name
        } else {
            &self.cloneof
        }
    }
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The value of `key` in one element's line.
fn attr<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = line;
    loop {
        let at = rest.find(key)?;
        let after = &rest[at + key.len()..];
        if at > 0 && rest.as_bytes()[at - 1] == b' ' && after.starts_with("=\"") {
            let v = &after[2..];
            return v.find('"').map(|end| &v[..end]);
        }
        rest = after;
    }
}

fn text(line: &str) -> String {
    let from = line.find('>').map_or(0, |a| a + 1);
    let to = line.rfind("</").unwrap_or(line.len()).max(from);
    unescape(&line[from..to])
}

/// MAME's machine list as `-listxml` writes it: one element a line.
pub fn parse(list: impl BufRead) -> io::Result<HashMap<String, Machine>> {
    let mut out = HashMap::new();
    let mut m: Option<Machine> = None;
    for line in list.lines() {
        let line = line?;
        let l = line.trim_start();
        let get = |k: &str| attr(l, k).map(unescape).unwrap_or_default();
        if l.starts_with("<machine ") {
            m = Some(Machine {
                name: get("name"),
                source: get("sourcefile"),
                cloneof: get("cloneof"),
                romof: get("romof"),
                bios_set: get("isbios") == "yes",
                device: get("isdevice") == "yes",
                runnable: get("runnable") != "no",
                mechanical: get("ismechanical") == "yes",
                ..Machine::default()
            });
            continue;
        }
        let Some(cur) = m.as_mut() else { continue };
        if l.starts_with("</machine>") {
            let done = m.take().expect("a machine");
            out.insert(done.name.clone(), done);
        } else if l.starts_with("<description>") {
            cur.description = text(l);
        } else if l.starts_with("<rom ") {
            // A chip nobody has dumped, or one the machine runs without, isn't asked for.
            if get("status") == "nodump" || get("optional") == "yes" || get("crc").is_empty() {
                continue;
            }
            cur.roms.push(Rom {
                name: get("name"),
                size: get("size").parse().unwrap_or(0),
                crc: u32::from_str_radix(&get("crc"), 16).unwrap_or(0),
                sha1: get("sha1"),
                region: get("region"),
                bios: get("bios"),
            });
        } else if l.starts_with("<biosset ") {
            if get("default") == "yes" {
                cur.default_bios = get("name");
            }
        } else if l.starts_with("<disk ") {
            if get("status") != "nodump" && get("optional") != "yes" {
                cur.disks.push(Disk { name: get("name"), sha1: get("sha1") });
            }
        } else if l.starts_with("<device_ref ") {
            cur.devices.push(get("name"));
        } else if l.starts_with("<driver ") {
            cur.emulation = get("emulation");
        } else if l.starts_with("<display ") {
            cur.screens += 1;
            if cur.screens == 1 {
                cur.rotate = get("rotate").parse().unwrap_or(0);
            }
        } else if l.starts_with("<control ") {
            cur.gambling |= get("type") == "gambling";
        }
    }
    Ok(out)
}

/// The pinned list, fetched into `<work>/lists/` when it isn't there.
pub fn list(work: &Path) -> Result<HashMap<String, Machine>, String> {
    let path = work.join("lists").join(format!("mame{}lx.zip", VERSION.replace('.', "")));
    let good = |p: &Path| crate::cores::sha256(p).is_ok_and(|d| d == LIST_SHA256);
    if !good(&path) {
        println!("arcade: fetching {LIST_URL}");
        let data = crate::lists::fetch(LIST_URL).map_err(|e| format!("error: {LIST_URL}: {e}"))?;
        std::fs::create_dir_all(path.parent().expect("in lists")).map_err(|e| format!("error: {e}"))?;
        std::fs::write(&path, data).map_err(|e| format!("error: {}: {e}", path.display()))?;
        if !good(&path) {
            return Err(format!("error: {} isn't the pinned list (sha256 differs)", path.display()));
        }
    }
    let bad = |e: io::Error| format!("error: {}: {e}", path.display());
    let mut z = Zip::open(&path).map_err(bad)?;
    let member = z.members.iter().find(|m| m.name.ends_with(".xml")).cloned().ok_or("error: the list's zip holds no .xml")?;
    let data = z.read(&member).map_err(bad)?;
    parse(Cursor::new(data)).map_err(bad)
}

/// A device's BIOS that a game's driver picks over the device's own default, which MAME's list
/// doesn't say: the game's parent, the device and the BIOS.
const DRIVER_BIOS: &[(&str, &str, &str)] = &[("daytona", "model1io", "epr14869c")];

/// Every ROM a machine needs: its own (of its default BIOS alone), its BIOS set's and its
/// devices', each with the machine that lists it.
pub fn needed<'a>(all: &'a HashMap<String, Machine>, m: &'a Machine) -> Vec<(&'a str, &'a Rom)> {
    fn own<'a>(m: &'a Machine, default: &'a str, out: &mut Vec<(&'a str, &'a Rom)>) {
        let default = if m.default_bios.is_empty() { default } else { &m.default_bios };
        out.extend(m.roms.iter().filter(|r| r.bios.is_empty() || default.is_empty() || r.bios == default).map(|r| (m.name.as_str(), r)));
    }
    // The BIOS a game runs is named by the set its ROMs come from.
    let mut default = m.default_bios.as_str();
    let mut up = all.get(&m.romof);
    let mut boards = Vec::new();
    let mut seen: HashSet<&str> = HashSet::from([m.name.as_str()]);
    while let Some(p) = up.filter(|p| seen.insert(&p.name)) {
        if default.is_empty() {
            default = &p.default_bios;
        }
        if p.bios_set {
            boards.push(p);
        }
        up = all.get(&p.romof);
    }
    let mut out = Vec::new();
    own(m, default, &mut out);
    for b in boards {
        own(b, default, &mut out);
    }
    for d in &m.devices {
        if let Some(d) = all.get(d).filter(|d| seen.insert(&d.name)) {
            match DRIVER_BIOS.iter().find(|(game, device, _)| *game == m.parent() && *device == d.name) {
                Some((.., bios)) => {
                    out.extend(d.roms.iter().filter(|r| r.bios.is_empty() || r.bios == *bios).map(|r| (d.name.as_str(), r)))
                }
                None => own(d, "", &mut out),
            }
        }
    }
    out
}

/// Where a ROM with these bytes is: a zip and its member.
type Roms = HashMap<(u32, u64), (PathBuf, zip::Member)>;

/// Every file of an extension under the folders, sorted folder by folder.
fn files(folders: &[PathBuf], extension: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for f in folders {
        let mut here = Vec::new();
        let mut dirs = vec![f.clone()];
        while let Some(d) = dirs.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if e.file_name().to_string_lossy().starts_with('.') {
                } else if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case(extension)) {
                    here.push(p);
                }
            }
        }
        here.sort();
        out.extend(here);
    }
    out
}

/// The SHA-1 of its contents in a CHD's header, where this MAME's list gives it (versions 4 and
/// 5; a version 3's is of its data alone).
fn chd_sha1(header: &[u8]) -> Option<String> {
    if !header.starts_with(b"MComprHD") {
        return None;
    }
    let at = match u32::from_be_bytes(header.get(12..16)?.try_into().ok()?) {
        4 => 48,
        5 => 84,
        _ => return None,
    };
    Some(hex(header.get(at..at + 20)?))
}

/// The disk images under the folders.
#[derive(Default)]
struct Chds {
    by_sha1: HashMap<String, PathBuf>,
    /// The folder's name and the file's, without `.chd`.
    by_name: HashMap<(String, String), PathBuf>,
}

impl Chds {
    fn add(&mut self, folders: &[PathBuf]) {
        for path in files(folders, "chd") {
            let mut header = Vec::new();
            if let Err(e) = std::fs::File::open(&path).and_then(|f| f.take(124).read_to_end(&mut header)) {
                eprintln!("warning: {}: {e}", path.display());
                continue;
            }
            if let Some(sha1) = chd_sha1(&header) {
                self.by_sha1.entry(sha1).or_insert_with(|| path.clone());
            }
            let folder = path.parent().and_then(Path::file_name).map_or(String::new(), |n| n.to_string_lossy().to_lowercase());
            self.by_name.entry((folder, stem(&path))).or_insert(path);
        }
    }

    /// Where each of a machine's disks is, and the names of those no folder has. A disk is the one
    /// with MAME's SHA-1, else the one of its name in the folder of the library's set, the machine
    /// or its parent: MAME runs a disk dumped again since, with a warning.
    fn find<'a>(&'a self, m: &'a Machine, set: &str) -> (Vec<(&'a Disk, &'a Path)>, Vec<String>) {
        let (mut found, mut missing) = (Vec::new(), Vec::new());
        for d in &m.disks {
            let named = || {
                let folders = [set, m.name.as_str(), m.parent()];
                folders.iter().find_map(|f| self.by_name.get(&(f.to_string(), d.name.to_lowercase())))
            };
            match self.by_sha1.get(&d.sha1).or_else(named) {
                Some(p) => found.push((d, p.as_path())),
                None => missing.push(format!("{}.chd", d.name)),
            }
        }
        (found, missing)
    }
}

/// Link a set's disks into its folder, under the names MAME asks for.
fn link_disks(folder: &Path, disks: &[(&Disk, &Path)]) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for (disk, from) in disks {
        let to = folder.join(format!("{}.chd", disk.name));
        match std::fs::remove_file(&to) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => std::os::unix::fs::symlink(std::fs::canonicalize(from)?, &to)?,
        }
    }
    Ok(())
}

fn stem(p: &Path) -> String {
    p.file_stem().map_or(String::new(), |s| s.to_string_lossy().to_lowercase())
}

/// The machine a library set is of: the one with its name when it shares a ROM with it, else the
/// one most of whose ROMs it holds (a set MAME has since renamed). Devices are never a set.
fn machine_of<'a>(
    all: &'a HashMap<String, Machine>,
    by_crc: &HashMap<u32, Vec<&'a str>>,
    name: &str,
    crcs: &BTreeSet<u32>,
) -> Option<&'a Machine> {
    let shared = |m: &Machine| m.roms.iter().filter(|r| crcs.contains(&r.crc)).count();
    let named = all.get(name).filter(|m| !m.device);
    if let Some(m) = named.filter(|m| shared(m) > 0) {
        return Some(m);
    }
    let mut hits: BTreeMap<&str, usize> = BTreeMap::new();
    for c in crcs {
        for n in by_crc.get(c).into_iter().flatten() {
            *hits.entry(n).or_default() += 1;
        }
    }
    hits.into_iter()
        .filter_map(|(n, k)| {
            let m = &all[n];
            let share = k as f64 / m.roms.len().max(1) as f64;
            (share >= 0.5).then_some((share, k, m))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then_with(|| b.2.name.cmp(&a.2.name)))
        .map(|(_, _, m)| m)
        .or(named)
}

/// The ROMs of a machine that no zip holds and that can't be left as zeros.
fn lacking(all: &HashMap<String, Machine>, m: &Machine, index: &Roms) -> Vec<String> {
    needed(all, m).iter().filter(|(_, r)| !r.logic() && !index.contains_key(&(r.crc, r.size))).map(|(_, r)| r.name.clone()).collect()
}

/// Another version of the same game that can be built whole and is mostly what the library's zip
/// holds: an older MAME's `1942` is this one's `1942a`, and the new `1942` wants dumps nobody
/// had then. The one that shares most with the zip.
fn sibling<'a>(
    all: &'a HashMap<String, Machine>,
    family: &HashMap<&str, Vec<&'a str>>,
    m: &Machine,
    crcs: &BTreeSet<u32>,
    done: &HashSet<String>,
    buildable: impl Fn(&Machine) -> bool,
) -> Option<&'a Machine> {
    family
        .get(m.parent())?
        .iter()
        .map(|n| &all[*n])
        .filter(|s| s.name != m.name && !done.contains(&s.name))
        .filter_map(|s| {
            let shared = s.roms.iter().filter(|r| crcs.contains(&r.crc)).count();
            (2 * shared >= s.roms.len() && shared > 0).then_some((shared, s))
        })
        .filter(|(_, s)| buildable(s))
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.name.cmp(&a.1.name)))
        .map(|(_, s)| s)
}

/// Why a library set gets no set of this MAME: a reason's code and words, or none.
fn refused(m: &Machine, missing: &[String], no_disk: &[String]) -> Option<(&'static str, String)> {
    if m.bios_set {
        Some(("not-a-game", "A BIOS set, not a game.".into()))
    } else if m.device || !m.runnable {
        Some(("not-a-game", "A device, not a game.".into()))
    } else if m.mechanical {
        Some(("not-a-game", "A mechanical machine: its game is not on a screen.".into()))
    } else if m.gambling {
        Some(("not-a-game", "A gambling board.".into()))
    } else if m.screens == 0 {
        Some(("not-a-game", "The machine has no screen.".into()))
    } else if !no_disk.is_empty() {
        let what = no_disk.join(", ");
        Some(("missing-media", format!("MAME {VERSION} needs its disk image (CHD), which the library has not got: {what}.")))
    } else if !missing.is_empty() {
        let shown: Vec<&str> = missing.iter().take(4).map(String::as_str).collect();
        let more = missing.len() - shown.len();
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        Some(("missing-roms", format!("MAME {VERSION} needs ROMs the library has not got: {}{more}.", shown.join(", "))))
    } else {
        None
    }
}

/// The driver files of built sets that the pinned core was built without (`SOURCES=`, the list
/// cores.toml's patch adds): the core would refuse those sets as unknown.
pub fn unbuilt_drivers<'a>(all: &'a HashMap<String, Machine>, made: &[Made]) -> BTreeSet<&'a str> {
    const LIST: &str = include_str!("../../../cores/patches/mame/0001-arcade-sources.patch");
    let listed: HashSet<&str> = LIST
        .lines()
        .filter_map(|l| l.strip_prefix("+src/"))
        .flat_map(|l| l.split(','))
        .map(|p| p.trim_start_matches("src/").trim_start_matches("mame/"))
        .collect();
    let built = made.iter().filter(|m| !m.sha1.is_empty()).filter_map(|m| all.get(&m.machine));
    built.map(|m| m.source.as_str()).filter(|s| !listed.contains(s)).collect()
}

/// What became of one library set.
#[derive(Clone, Debug, Default)]
pub struct Made {
    /// The library's file.
    pub from: PathBuf,
    /// The machine it is of; empty when MAME knows none.
    pub machine: String,
    pub parent: String,
    pub description: String,
    pub emulation: String,
    pub rotate: u16,
    /// The library file's sha1, for a set that wasn't built.
    pub from_sha1: String,
    /// The built set's sha1.
    pub sha1: String,
    pub code: String,
    pub why: String,
    /// Logic chips filled with zeros.
    pub filled: usize,
}

fn sha1_of(data: &[u8]) -> String {
    hex(&Sha1::digest(data))
}

pub struct Plan<'a> {
    /// Folders whose zips are games to build.
    pub sets: &'a [PathBuf],
    /// More of them, built afterwards with every folder's ROMs, as is a set the first ones left
    /// short. What the first folders built stays byte for byte what it was without these, and so
    /// stays the same dump.
    pub then: &'a [PathBuf],
    /// More folders to take ROMs from: BIOS and device sets.
    pub roms: &'a [PathBuf],
    /// Where the built sets go.
    pub out: &'a Path,
    /// Only these sets or machines, when any.
    pub only: &'a [String],
    /// Neo Geo sets are the neogeo system's (docs/neogeo.md).
    pub skip_neogeo: bool,
}

/// Build every set the plan names that this MAME can run.
pub fn build(all: &HashMap<String, Machine>, plan: &Plan) -> io::Result<Vec<Made>> {
    let mut index: Roms = HashMap::new();
    let mut members: HashMap<PathBuf, BTreeSet<u32>> = HashMap::new();
    let mut chds = Chds::default();
    let mut by_crc: HashMap<u32, Vec<&str>> = HashMap::new();
    for m in all.values().filter(|m| !m.device) {
        for c in m.roms.iter().map(|r| r.crc).collect::<BTreeSet<_>>() {
            by_crc.entry(c).or_default().push(&m.name);
        }
    }
    let mut family: HashMap<&str, Vec<&str>> = HashMap::new();
    for m in all.values().filter(|m| !m.device) {
        family.entry(m.parent()).or_default().push(&m.name);
    }
    std::fs::create_dir_all(plan.out)?;
    let mut done: HashSet<String> = HashSet::new();
    let mut out: Vec<Made> = Vec::new();
    let none = BTreeSet::new();
    let mut open: Option<(PathBuf, Zip)> = None;
    for (stage, folders) in [plan.sets, plan.then].into_iter().enumerate() {
        let games = files(folders, "zip");
        let more = if stage == 0 { plan.roms } else { &[] };
        chds.add(&[folders, more].concat());
        for path in games.iter().cloned().chain(files(more, "zip")) {
            let z = match Zip::open(&path) {
                Ok(z) => z,
                Err(e) => {
                    eprintln!("warning: {}: {e}", path.display());
                    continue;
                }
            };
            let crcs = members.entry(path.clone()).or_default();
            for m in z.members.iter().filter(|m| !m.is_dir()) {
                crcs.insert(m.crc);
                index.entry((m.crc, m.size)).or_insert_with(|| (path.clone(), m.clone()));
            }
        }
        // What the folders before these left short is tried again, with these folders' ROMs too.
        let short = |m: &Made| !folders.is_empty() && m.code.starts_with("missing");
        let mut todo: Vec<PathBuf> = Vec::new();
        for m in out.iter().filter(|m| short(m)) {
            done.remove(&m.machine);
            todo.push(m.from.clone());
        }
        out.retain(|m| !short(m));
        todo.extend(games);
        for path in &todo {
            let set = stem(path);
            let crcs = members.get(path).unwrap_or(&none);
            let found = machine_of(all, &by_crc, &set, crcs);
            if !plan.only.is_empty() && !plan.only.iter().any(|o| *o == set || found.is_some_and(|m| &m.name == o)) {
                continue;
            }
            let mut made = Made { from: path.clone(), ..Made::default() };
            let Some(m) = found else {
                made.from_sha1 = sha1_of(&std::fs::read(path)?);
                made.code = "missing-roms".into();
                made.why = format!("MAME {VERSION} has no set holding these ROMs.");
                out.push(made);
                continue;
            };
            if plan.skip_neogeo && m.source == "snk/neogeo.cpp" {
                continue;
            }
            let mut m = m;
            let mut missing = lacking(all, m, &index);
            if !missing.is_empty() || !chds.find(m, &set).1.is_empty() {
                if let Some(s) =
                    sibling(all, &family, m, crcs, &done, |s| refused(s, &lacking(all, s, &index), &chds.find(s, &set).1).is_none())
                {
                    (m, missing) = (s, Vec::new());
                }
            }
            // The same game may be in two folders, or under an old and a new name.
            if !done.insert(m.name.clone()) {
                continue;
            }
            made.machine = m.name.clone();
            made.parent = m.parent().to_string();
            made.description = m.description.clone();
            made.emulation = m.emulation.clone();
            made.rotate = m.rotate;
            let (disks, no_disk) = chds.find(m, &set);
            if let Some((code, why)) = refused(m, &missing, &no_disk) {
                made.from_sha1 = sha1_of(&std::fs::read(path)?);
                made.code = code.into();
                made.why = why;
                out.push(made);
                continue;
            }
            let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
            let mut short = Vec::new();
            for (owner, rom) in needed(all, m) {
                let data = match index.get(&(rom.crc, rom.size)) {
                    Some((zip_path, member)) => {
                        if open.as_ref().is_none_or(|(p, _)| p != zip_path) {
                            open = Some((zip_path.clone(), Zip::open(zip_path)?));
                        }
                        let data = open.as_mut().expect("just opened").1.read(member)?;
                        if !rom.sha1.is_empty() && sha1_of(&data) != rom.sha1 {
                            short.push(rom.name.clone());
                            continue;
                        }
                        data
                    }
                    None => {
                        made.filled += 1;
                        vec![0; rom.size as usize]
                    }
                };
                // Two chips of a board may share a name; MAME finds each by its CRC.
                let name = match files.get(&rom.name) {
                    Some(d) if *d != data => format!("{owner}/{}", rom.name),
                    _ => rom.name.clone(),
                };
                files.insert(name, data);
            }
            if !short.is_empty() {
                made.from_sha1 = sha1_of(&std::fs::read(path)?);
                made.code = "missing-roms".into();
                made.why = format!("The library's copy of {} isn't MAME {VERSION}'s dump.", short.join(", "));
                out.push(made);
                continue;
            }
            if !disks.is_empty() {
                let list: String = m.disks.iter().map(|d| format!("{}  {}/{}.chd\n", d.sha1, m.name, d.name)).collect();
                files.insert("disks.sha1".into(), list.into_bytes());
                link_disks(&plan.out.join(&m.name), &disks)?;
            }
            let entries = files
                .iter()
                .map(|(name, data)| Entry { name, size: data.len() as u64, pieces: Box::new(std::iter::once(Ok(data.clone()))) })
                .collect();
            let mut bytes = Cursor::new(Vec::new());
            zip::write_stored(entries, &mut bytes)?;
            let bytes = bytes.into_inner();
            made.sha1 = sha1_of(&bytes);
            let to = plan.out.join(format!("{}.zip", m.name));
            if std::fs::metadata(&to).map_or(true, |s| s.len() != bytes.len() as u64) || std::fs::read(&to)? != bytes {
                std::fs::write(&to, &bytes)?;
            }
            out.push(made);
        }
    }
    Ok(out)
}

/// The games list `batch --by-game` reads: a game is a parent and its versions, the parent
/// first, then the versions MAME emulates best.
pub fn games_list(made: &[Made]) -> String {
    let rank = |m: &Made| (m.machine != m.parent, ["good", "imperfect", "preliminary"].iter().position(|e| *e == m.emulation));
    let mut games: BTreeMap<&str, Vec<&Made>> = BTreeMap::new();
    for m in made.iter().filter(|m| !m.sha1.is_empty()) {
        games.entry(&m.parent).or_default().push(m);
    }
    let mut out = String::new();
    for (parent, mut sets) in games {
        sets.sort_by_key(|m| (rank(m), m.machine.clone()));
        for m in sets {
            let name = m.description.replace('\t', " ");
            out.push_str(&format!("game\t{parent}\t{}\t{name}\n", m.sha1));
        }
    }
    out
}

/// Write what the capture and the review read into the work folder: the games list, the turn of
/// each vertical game's screen, and why each set that wasn't built wasn't.
pub fn record(work: &Path, made: &[Made]) -> Result<(), String> {
    let io = |e: io::Error| format!("error: {e}");
    std::fs::create_dir_all(work.join("games")).map_err(io)?;
    std::fs::write(crate::games::list_path(work, "arcade"), games_list(made)).map_err(io)?;
    let day = crate::publish::today();

    let turns = work.join("rotate.tsv");
    let mut lines = crate::rotate::read(&turns).map_err(|e| format!("error: {e}"))?;
    let known: HashSet<(String, String)> = lines.iter().map(Rotate::key).collect();
    for m in made.iter().filter(|m| !m.sha1.is_empty() && m.rotate != 0) {
        let line = Rotate { system: "arcade".into(), sha1: m.sha1.clone(), degrees: m.rotate, day: day.clone() };
        if !known.contains(&line.key()) {
            lines.push(line);
        }
    }
    crate::rotate::write(&turns, &lines).map_err(io)?;

    let why = work.join("reasons.tsv");
    let old = std::fs::read_to_string(&why).unwrap_or_else(|_| format!("{}\n", crate::reasons::HEADER));
    let have: HashSet<String> = crate::reasons::parse(&old, "reasons.tsv")?.into_iter().map(|r| r.sha1).collect();
    let mut text = old;
    for m in made.iter().filter(|m| m.sha1.is_empty() && !have.contains(&m.from_sha1)) {
        let r = Reason { system: "arcade".into(), sha1: m.from_sha1.clone(), code: m.code.clone(), why: m.why.clone(), day: day.clone() };
        text.push_str(&r.line());
        text.push('\n');
    }
    std::fs::write(&why, text).map_err(io)?;

    let mut table = String::from("# library set, machine, parent, built sha1, code, filled logic chips, emulation, rotate, why\n");
    for m in made {
        let from = m.from.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let folder = m.from.parent().and_then(Path::file_name).map_or(String::new(), |n| n.to_string_lossy().into_owned());
        table.push_str(&format!(
            "{folder}/{from}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            m.machine, m.parent, m.sha1, m.code, m.filled, m.emulation, m.rotate, m.why
        ));
    }
    std::fs::write(work.join("arcade-sets.tsv"), table).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"<mame build="0.289">
	<machine name="board" sourcefile="a.cpp" isbios="yes">
		<description>Board &amp; BIOS</description>
		<biosset name="new" description="x" default="yes"/>
		<biosset name="old" description="y"/>
		<rom name="new.bin" bios="new" size="4" crc="00000001" sha1="aa" region="bios" offset="0"/>
		<rom name="old.bin" bios="old" size="4" crc="00000002" sha1="bb" region="bios" offset="0"/>
	</machine>
	<machine name="game" sourcefile="a.cpp" romof="board">
		<description>Game</description>
		<rom name="p.bin" size="4" crc="00000003" sha1="cc" region="maincpu" offset="0"/>
		<rom name="lost.bin" size="4" status="nodump" region="mcu" offset="0"/>
		<rom name="d.pld" size="260" crc="00000004" sha1="dd" region="board:plds" offset="0"/>
		<device_ref name="chip"/>
		<display tag="screen" type="raster" rotate="270" refresh="60"/>
		<driver status="good" emulation="good" savestate="supported"/>
	</machine>
	<machine name="chip" sourcefile="c.cpp" isdevice="yes" runnable="no">
		<description>Chip</description>
		<rom name="c.bin" size="4" crc="00000005" sha1="ee" region="chip" offset="0"/>
	</machine>
</mame>
"#;

    #[test]
    fn a_set_needs_its_own_roms_its_default_bios_and_its_devices() {
        let all = parse(Cursor::new(LIST)).unwrap();
        let game = &all["game"];
        assert_eq!((game.rotate, game.screens, game.emulation.as_str()), (270, 1, "good"));
        assert_eq!(all["board"].description, "Board & BIOS");
        let names: Vec<&str> = needed(&all, game).iter().map(|(_, r)| r.name.as_str()).collect();
        assert_eq!(names, ["p.bin", "d.pld", "new.bin", "c.bin"]);
        assert!(game.roms[1].logic() && !game.roms[0].logic());
    }

    #[test]
    fn a_disk_is_found_by_its_header_sha1_and_an_old_one_by_its_name() {
        let header = |version: u32, at: usize, byte: u8| {
            let mut h = vec![0; 124];
            h[..8].copy_from_slice(b"MComprHD");
            h[12..16].copy_from_slice(&version.to_be_bytes());
            h[at..at + 20].fill(byte);
            h
        };
        let root = std::env::temp_dir().join(format!("picture-disc-chd-{}", std::process::id()));
        std::fs::create_dir_all(root.join("game")).unwrap();
        std::fs::write(root.join("game/renamed.chd"), header(5, 84, 0xab)).unwrap();
        std::fs::write(root.join("game/old.chd"), header(3, 80, 0xcd)).unwrap();
        let disk = |name: &str, sha1: &str| Disk { name: name.into(), sha1: sha1.repeat(20) };
        let m = Machine {
            name: "clone".into(),
            cloneof: "game".into(),
            disks: vec![disk("new", "ab"), disk("old", "ee"), disk("gone", "ff")],
            ..Machine::default()
        };
        let mut chds = Chds::default();
        chds.add(std::slice::from_ref(&root));
        let (found, missing) = chds.find(&m, "set");
        let got: Vec<String> = found.iter().map(|(d, p)| format!("{}={}", d.name, stem(p))).collect();
        assert_eq!((got, missing), (vec!["new=renamed".to_string(), "old=old".to_string()], vec!["gone.chd".to_string()]));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
