//! Dump lists: which public list names a dump, by its sha1.
//!
//! libretro-database (github.com/libretro/libretro-database) carries No-Intro's, Redump's,
//! TOSEC's and its own homebrew DATs under `metadat/<list>/`, one file per system, named as
//! `System.lists` gives them. `update` lists each of those four folders through GitHub's
//! contents API (one request a folder) and fetches a DAT from raw.githubusercontent.com only
//! when its blob sha moved since it was last read, checking the bytes against that sha.
//!
//! Only the sha1s are kept: `<work>/lists/<list>/<DAT name>.tsv`, one sha1 a line under a header
//! that holds the blob sha. No game name from a DAT is copied anywhere (design section 9: IDs
//! only). A NES DAT lists each dump twice, with its 16-byte header and without (`.unh`), so a
//! file whose header differs from No-Intro's is still found by the sha1 of what follows it
//! (library::headerless).
//!
//! DOS games have no dump list: libretro-database's only DOS list, `dat/DOS.dat`, names each
//! game's main program by its CRC32 and size, and a DOS dump is keyed by its files
//! (dos::manifest). So a DOS dump is named when one of the programs that could start it
//! (dos::programs) is a program DOS.dat names, by `<crc32>:<size>` (dos::program_keys): the list
//! `libretro-dos`, kept as those keys, one a line, under the same header (`programs`). Only
//! .exe, .com and .bat entries are kept; DOS.dat's disk images aren't programs.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::systems;

/// Where a list's DAT is fetched from.
pub const RAW: &str = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/{list}/{name}";
/// Where a system's program DAT is fetched from.
pub const PROGRAM_RAW: &str = "https://raw.githubusercontent.com/libretro/libretro-database/master/dat/{name}";

/// Why a fetch failed: the server's status, or anything else.
#[derive(Debug)]
pub enum FetchError {
    Status(u16),
    Other(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            FetchError::Status(code) => write!(f, "HTTP Error {code}"),
            FetchError::Other(e) => write!(f, "{e}"),
        }
    }
}

/// A file over HTTPS: 120 s at most, any size a DAT has. rustls runs on
/// ring, whose provider rustls deprecates for lacking post-quantum key exchange; what comes
/// this way is public and checked by its hash (CWSDPMI) or blob sha (lists), and the other
/// provider, aws-lc, is a C library (docs/rust.md, "Dependencies").
#[allow(deprecated)]
pub fn fetch(url: &str) -> Result<Vec<u8>, FetchError> {
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(120))).tls_config(tls).build().into();
    match agent.get(url).header("User-Agent", "picture-disc").call() {
        Ok(mut r) => r.body_mut().with_config().limit(1 << 30).read_to_vec().map_err(|e| FetchError::Other(e.to_string())),
        Err(ureq::Error::StatusCode(code)) => Err(FetchError::Status(code)),
        Err(e) => Err(FetchError::Other(e.to_string())),
    }
}

/// urllib.parse.quote(s): every byte but letters, digits, `_.-~` and `/` as %XX.
pub fn quote(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A dump two lists name counts as the first's.
pub const LISTS: [&str; 4] = ["no-intro", "redump", "tosec", "homebrew"];
pub const HEADER: &str = "# Picture Disc dump list, format 1: the sha1 of every dump in libretro-database's metadat/{path}\n";
/// TOSEC's own DATs, read from a folder of them (tosecdev.org's pack, unzipped): libretro-database
/// has no TOSEC list for the C64 or the Amiga. Kept as lists/tosec-pack/<name>.tsv and looked up
/// as `tosec`, beside the libretro copy that `update` keeps and removes.
pub const PACK: &str = "tosec-pack";
pub const PACK_HEADER: &str = "# Picture Disc dump list, format 1: the sha1 of every dump in TOSEC's own DATs: {path}\n";
/// The name every TOSEC DAT of a system starts with. "Apple II - " leaves out the IIGS's.
pub const TOSEC_NAMES: [(&str, &str); 6] = [
    ("c64", "Commodore C64 - "),
    ("amiga", "Commodore Amiga - "),
    ("zx", "Sinclair ZX Spectrum - "),
    ("apple2", "Apple II - "),
    ("msx", "MSX MSX - "),
    ("samcoupe", "MGT Sam Coupe - "),
];
/// The list of a system that names its programs (System.programs_dat).
pub const PROGRAMS: &str = "libretro-dos";
pub const PROGRAM_HEADER: &str = "# Picture Disc dump list, format 1: the crc32:size of every program in libretro-database's dat/{path}\n";

pub fn folder(work: &Path) -> PathBuf {
    work.join("lists")
}

/// Where one DAT's sha1s are kept: lists/<list>/<name>.tsv.
pub fn kept(work: &Path, list: &str, name: &str) -> PathBuf {
    folder(work).join(list).join(format!("{name}.tsv"))
}

/// The kept list of the programs a system's DAT names (DOS.dat), if it was fetched.
pub fn program_list(work: &Path, system_id: &str) -> Option<PathBuf> {
    let name = systems::get(system_id)?.programs_dat;
    let path = (!name.is_empty()).then(|| kept(work, PROGRAMS, name))?;
    path.is_file().then_some(path)
}

/// The keys of a kept list, its comment lines left out.
pub fn read_keys(path: &Path) -> std::io::Result<BTreeSet<String>> {
    Ok(std::fs::read_to_string(path)?.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect())
}

/// The blob sha a kept list was read from (its second line), or None.
pub fn blob_of(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.split_inclusive('\n').nth(1)?;
    line.starts_with("# blob ").then(|| line.split_whitespace().last().unwrap_or("").to_string())
}

/// Write a kept list whole or not at all: `header` with `{path}` as `source`, the blob
/// sha, then a key a line.
pub fn write(path: &Path, source: &str, blob: &str, keys: &[String], header: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = header.replace("{path}", source) + &format!("# blob {blob}\n");
    for k in keys {
        text.push_str(k);
        text.push('\n');
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// Where GitHub lists a list's folder.
pub const LISTING: &str = "https://api.github.com/repos/libretro/libretro-database/contents/metadat/{list}";
/// Where GitHub lists a program DAT.
pub const PROGRAM_FILE: &str = "https://api.github.com/repos/libretro/libretro-database/contents/dat/{name}";

/// The sha GitHub lists for a file with these bytes (git's blob id).
pub fn blob_sha(data: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(format!("blob {}\0", data.len()).as_bytes());
    h.update(data);
    crate::pixels::hex(&h.finalize())
}

/// Why a list couldn't be brought up to date: GitHub couldn't be read, or gave something
/// other than it should.
#[derive(Debug)]
pub struct UpdateError(pub String);

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<FetchError> for UpdateError {
    fn from(e: FetchError) -> Self {
        UpdateError(e.to_string())
    }
}

impl From<std::io::Error> for UpdateError {
    fn from(e: std::io::Error) -> Self {
        UpdateError(crate::library::strerror(&e))
    }
}

fn parse(data: &[u8]) -> Result<serde_json::Value, UpdateError> {
    serde_json::from_slice(data).map_err(|e| UpdateError(e.to_string()))
}

/// Python's str() of a JSON value, cut to 200 characters, for a message.
fn shown(v: &serde_json::Value) -> String {
    crate::json::py_repr_value(v).chars().take(200).collect()
}

/// What `update` did: paths as <list>/<name>.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub fetched: Vec<String>,
    pub same: Vec<String>,
    pub gone: Vec<String>,
}

/// A fetcher: the bytes at a URL.
pub type Get<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>, FetchError>;

/// Bring the kept program list of one DAT in libretro-database's dat/ (DOS) up to date,
/// asking GitHub for its blob sha and fetching it only when that moved. Returns
/// "fetched", "same" or "gone".
pub fn programs(work: &Path, name: &str, get: Get, log: &mut dyn FnMut(String)) -> Result<&'static str, UpdateError> {
    let path = kept(work, PROGRAMS, name);
    let file = quote(&format!("{name}.dat"));
    let info = match get(&PROGRAM_FILE.replace("{name}", &file)) {
        Ok(b) => Some(parse(&b)?),
        Err(FetchError::Status(404)) => None,
        Err(e) => return Err(e.into()),
    };
    let sha = info.as_ref().and_then(|i| i.as_object()).and_then(|o| o.get("sha")).and_then(|s| s.as_str()).map(String::from);
    let Some(sha) = sha else {
        if let Some(i) = info {
            return Err(UpdateError(format!("GitHub's entry for dat/{name}.dat is not a file: {}", shown(&i))));
        }
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        return Ok("gone");
    };
    if blob_of(&path).as_deref() == Some(sha.as_str()) {
        return Ok("same");
    }
    let data = get(&PROGRAM_RAW.replace("{name}", &file))?;
    if blob_sha(&data) != sha {
        return Err(UpdateError(format!("dat/{name}.dat isn't the file GitHub listed (blob sha differs)")));
    }
    let keys = crate::dat::program_keys(&data);
    write(&path, &format!("{name}.dat"), &sha, &keys, PROGRAM_HEADER)?;
    log(format!("{PROGRAMS}/{name}: {} programs", crate::cli::commas(keys.len() as u64)));
    Ok("fetched")
}

/// Every .dat file under a folder, by its path, sorted.
fn dat_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            dat_files(&p, out)?;
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dat")) {
            out.push(p);
        }
    }
    out.sort();
    Ok(())
}

/// Keep the sha1s of TOSEC's own DATs under `dir` for these systems (default every one TOSEC_NAMES
/// has), one kept list a system under its first list's name. A system none of whose DATs is there
/// keeps what it had. Returns (system, DATs read, sha1s kept) for each system written.
pub fn read_pack(work: &Path, dir: &Path, system_ids: &[String]) -> std::io::Result<Vec<(&'static str, usize, usize)>> {
    let mut files = Vec::new();
    dat_files(dir, &mut files)?;
    let mut done = Vec::new();
    for (id, prefix) in TOSEC_NAMES {
        if !system_ids.is_empty() && !system_ids.iter().any(|s| s == id) {
            continue;
        }
        let Some(system) = systems::get(id) else { continue };
        let mine: Vec<&PathBuf> = files.iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(prefix))).collect();
        if mine.is_empty() {
            continue;
        }
        let mut keys = BTreeSet::new();
        let mut names = Vec::new();
        for p in &mine {
            let data = std::fs::read(p)?;
            keys.extend(crate::dat::xml_sha1s(&data));
            keys.extend(crate::dat::sha1s(&data));
            names.push(p.file_name().unwrap_or_default().to_string_lossy().into_owned());
        }
        let keys: Vec<String> = keys.into_iter().collect();
        // The DATs' names carry TOSEC's release of each: their hash says when the pack moved.
        let blob = blob_sha(names.join("\n").as_bytes());
        let source = format!("{} DATs named \"{}...\"", mine.len(), prefix.trim_end_matches(" - "));
        write(&kept(work, PACK, system.lists[0]), &source, &blob, &keys, PACK_HEADER)?;
        done.push((id, mine.len(), keys.len()));
    }
    Ok(done)
}

/// Bring the kept lists of these systems (default all) up to libretro-database's. Returns
/// {"fetched": [...], "same": [...], "gone": [...]}, paths as <list>/<name>, or
/// an error when GitHub can't be read; what was kept stays.
pub fn update(work: &Path, system_ids: &[String], get: Get, log: &mut dyn FnMut(String)) -> Result<Done, UpdateError> {
    let chosen: Vec<&systems::System> = if system_ids.is_empty() {
        systems::systems().iter().collect()
    } else {
        system_ids.iter().filter_map(|id| systems::get(id)).collect()
    };
    let names: BTreeSet<&str> = chosen.iter().flat_map(|s| s.lists.iter().copied()).collect();
    let dats: BTreeSet<&str> = chosen.iter().map(|s| s.programs_dat).filter(|d| !d.is_empty()).collect();
    let mut done = Done::default();
    for dat in dats {
        let what = programs(work, dat, get, log)?;
        let into = match what {
            "fetched" => &mut done.fetched,
            "same" => &mut done.same,
            _ => &mut done.gone,
        };
        into.push(format!("{PROGRAMS}/{dat}"));
    }
    if names.is_empty() {
        return Ok(done);
    }
    for list in LISTS {
        let listing = parse(&get(&LISTING.replace("{list}", list))?)?;
        let Some(entries) = listing.as_array() else {
            return Err(UpdateError(format!("GitHub's listing of {list} is not a list: {}", shown(&listing))));
        };
        let mut blobs: HashMap<String, String> = HashMap::new();
        for e in entries {
            let name = e.get("name").map_or(String::new(), crate::batch::py_str);
            if e.get("type").and_then(|t| t.as_str()) == Some("file") && name.ends_with(".dat") {
                if let Some(sha) = e.get("sha").and_then(|s| s.as_str()) {
                    blobs.insert(name[..name.len() - 4].to_string(), sha.to_string());
                }
            }
        }
        for name in &names {
            let (path, at) = (kept(work, list, name), format!("{list}/{name}"));
            let Some(blob) = blobs.get(*name) else {
                if path.exists() {
                    std::fs::remove_file(&path)?;
                    done.gone.push(at);
                }
                continue;
            };
            if blob_of(&path).as_deref() == Some(blob.as_str()) {
                done.same.push(at);
                continue;
            }
            let data = get(&RAW.replace("{list}", list).replace("{name}", &quote(&format!("{name}.dat"))))?;
            if blob_sha(&data) != *blob {
                return Err(UpdateError(format!("{at}.dat isn't the file GitHub listed (blob sha differs)")));
            }
            let hashes = crate::dat::sha1s(&data);
            write(&path, &format!("{at}.dat"), blob, &hashes, HEADER)?;
            log(format!("{at}: {} sha1s", crate::cli::commas(hashes.len() as u64)));
            done.fetched.push(at);
        }
    }
    Ok(done)
}

/// The kept lists of a work folder, read once per system.
pub struct Lists {
    work: PathBuf,
    by_system: HashMap<String, HashMap<String, &'static str>>,
}

fn rank(list: &str) -> usize {
    LISTS.iter().position(|l| *l == list).unwrap_or(LISTS.len())
}

impl Lists {
    pub fn new(work: &Path) -> Lists {
        Lists { work: work.to_path_buf(), by_system: HashMap::new() }
    }

    /// sha1 (or a program's crc32:size) -> the first list (LISTS order) that names it.
    pub fn of(&mut self, system_id: &str) -> &HashMap<String, &'static str> {
        if !self.by_system.contains_key(system_id) {
            let mut table = HashMap::new();
            if let Some(system) = systems::get(system_id) {
                let mut wanted: Vec<(&'static str, &str)> =
                    if system.programs_dat.is_empty() { Vec::new() } else { vec![(PROGRAMS, system.programs_dat)] };
                // later lists first, so the first list's name wins; TOSEC's own pack counts as tosec
                for l in LISTS.iter().rev() {
                    if *l == "tosec" {
                        wanted.extend(system.lists.iter().map(|n| (PACK, *n)));
                    }
                    wanted.extend(system.lists.iter().map(|n| (*l, *n)));
                }
                for (folder, name) in wanted {
                    let Ok(text) = std::fs::read_to_string(kept(&self.work, folder, name)) else { continue };
                    let list = if folder == PACK { "tosec" } else { folder };
                    for line in text.lines() {
                        if !line.is_empty() && !line.starts_with('#') {
                            table.insert(line.to_string(), list);
                        }
                    }
                }
            }
            self.by_system.insert(system_id.to_string(), table);
        }
        &self.by_system[system_id]
    }

    /// Whether any list of this system has been fetched.
    pub fn read(&mut self, system_id: &str) -> bool {
        !self.of(system_id).is_empty()
    }

    /// The list that names this dump, by its sha1, else the sha1 of it without its header,
    /// else (DOS) one of the programs that could start it, as crc32:size.
    pub fn lookup(&mut self, system_id: &str, sha1: &str, headerless: Option<&str>, programs: &[String]) -> Option<&'static str> {
        let table = self.of(system_id);
        let found = [Some(sha1), headerless].into_iter().flatten().filter(|k| !k.is_empty()).filter_map(|k| table.get(k).copied());
        // the first list by either: TOSEC names a NES file whole, No-Intro only without its header
        if let Some(best) = found.min_by_key(|l| rank(l)) {
            return Some(best);
        }
        programs.iter().find_map(|k| table.get(k).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_lists() {
        let dir = std::env::temp_dir().join(format!("pd-lists-{}", std::process::id()));
        let work = dir.as_path();
        let nes = systems::get("nes").unwrap();
        let (a, b, c) = ("a".repeat(40), "b".repeat(40), "c".repeat(40));
        write(&kept(work, "tosec", nes.lists[0]), &format!("tosec/{}.dat", nes.lists[0]), &"1".repeat(40), &[a.clone(), b.clone()], HEADER)
            .unwrap();
        write(&kept(work, "no-intro", nes.lists[0]), "x", &"2".repeat(40), std::slice::from_ref(&b), HEADER).unwrap();
        let text = std::fs::read_to_string(kept(work, "tosec", nes.lists[0])).unwrap();
        assert_eq!(text.lines().nth(1).unwrap(), format!("# blob {}", "1".repeat(40)));
        assert!(text.starts_with("# Picture Disc dump list, format 1: the sha1 of every dump in libretro-database's metadat/tosec/"));
        assert_eq!(blob_of(&kept(work, "tosec", nes.lists[0])), Some("1".repeat(40)));
        assert_eq!(read_keys(&kept(work, "tosec", nes.lists[0])).unwrap().len(), 2);
        let mut lists = Lists::new(work);
        assert_eq!(lists.lookup("nes", &a, None, &[]), Some("tosec"));
        assert_eq!(lists.lookup("nes", &b, None, &[]), Some("no-intro"));
        assert_eq!(lists.lookup("nes", &c, Some(&b), &[]), Some("no-intro"));
        assert_eq!(lists.lookup("nes", &a, Some(&b), &[]), Some("no-intro"));
        assert_eq!(lists.lookup("nes", &c, None, &[]), None);
        assert!(!lists.read("gb"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tosec_pack() {
        let dir = std::env::temp_dir().join(format!("pd-pack-{}", std::process::id()));
        let (work, pack) = (dir.join("work"), dir.join("pack/TOSEC"));
        std::fs::create_dir_all(&pack).unwrap();
        let rom = |sha: &str| format!("<game name=\"g\">\n\t\t<rom name=\"g.d64\" size=\"1\" crc=\"0\" sha1=\"{sha}\"/>\n\t</game>\n");
        let (a, b, c) = ("a".repeat(40), "B".repeat(40), "c".repeat(40));
        std::fs::write(pack.join("Commodore C64 - Games - [D64] (TOSEC-v2025-01-03_CM).dat"), rom(&a) + &rom(&b)).unwrap();
        std::fs::write(pack.join("Commodore C64 - Demos - [PRG] (TOSEC-v2024-01-01_CM).dat"), rom(&a)).unwrap();
        std::fs::write(pack.join("Commodore C128 - Games - [D64] (TOSEC-v2025-01-03_CM).dat"), rom(&c)).unwrap();
        let done = read_pack(&work, &dir.join("pack"), &[]).unwrap();
        assert_eq!(done, vec![("c64", 2, 2)]);
        let c64 = systems::get("c64").unwrap();
        assert_eq!(read_keys(&kept(&work, PACK, c64.lists[0])).unwrap().into_iter().collect::<Vec<_>>(), vec![a.clone(), b.to_lowercase()]);
        let mut lists = Lists::new(&work);
        assert_eq!(lists.lookup("c64", &a, None, &[]), Some("tosec"));
        assert_eq!(lists.lookup("c64", &c, None, &[]), None);
        // No-Intro still comes first
        write(&kept(&work, "no-intro", c64.lists[0]), "x", "1", std::slice::from_ref(&a), HEADER).unwrap();
        assert_eq!(Lists::new(&work).lookup("c64", &a, None, &[]), Some("no-intro"));
        // a system with no DAT in the pack keeps what it had
        assert!(read_pack(&work, &dir.join("pack"), &["zx".to_string()]).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn updates() {
        // update against a made-up GitHub: fetched, then the same, then gone
        let dir = std::env::temp_dir().join(format!("pd-update-{}", std::process::id()));
        let gb = systems::get("gb").unwrap();
        let dat = format!("game (\n\trom ( name \"x.gb\" sha1 {} )\n)\n", "AB".repeat(20)).into_bytes();
        let blob = blob_sha(&dat);
        let listing = |with: bool| {
            let mut v = vec![serde_json::json!({"name": "README.md", "type": "file", "sha": "0"})];
            if with {
                v.push(serde_json::json!({"name": format!("{}.dat", gb.lists[0]), "type": "file", "sha": blob}));
            }
            serde_json::to_vec(&v).unwrap()
        };
        let there = std::cell::Cell::new(true);
        let get = |url: &str| -> Result<Vec<u8>, FetchError> {
            if url.starts_with("https://api.github.com/repos/libretro/libretro-database/contents/metadat/") {
                Ok(listing(there.get() && url.ends_with("/no-intro")))
            } else if url.starts_with("https://raw.githubusercontent.com/") && url.ends_with(&quote(&format!("{}.dat", gb.lists[0]))) {
                Ok(dat.clone())
            } else {
                Err(FetchError::Status(404))
            }
        };
        let mut logged = Vec::new();
        let ids = vec!["gb".to_string()];
        let done = update(&dir, &ids, &get, &mut |l| logged.push(l)).unwrap();
        assert_eq!(done.fetched, vec![format!("no-intro/{}", gb.lists[0])]);
        assert_eq!(logged, vec![format!("no-intro/{}: 1 sha1s", gb.lists[0])]);
        assert_eq!(read_keys(&kept(&dir, "no-intro", gb.lists[0])).unwrap().into_iter().collect::<Vec<_>>(), vec!["ab".repeat(20)]);
        let again = update(&dir, &ids, &get, &mut |_| {}).unwrap();
        assert_eq!((again.fetched.len(), again.same.len()), (0, 1));
        there.set(false);
        let gone = update(&dir, &ids, &get, &mut |_| {}).unwrap();
        assert_eq!(gone.gone, vec![format!("no-intro/{}", gb.lists[0])]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
