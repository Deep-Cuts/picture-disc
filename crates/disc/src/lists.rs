//! Dump lists: which public list names a dump, by its sha1 (lists.py's kept lists).
//!
//! Only the sha1s are kept: `<work>/lists/<list>/<DAT name>.tsv`, one sha1 a line under a
//! header that holds the blob sha. DOS games are named by their programs: the list
//! `libretro-dos`, kept as `<crc32>:<size>` keys under the same header. Fetching the DATs
//! (`lists update`) comes with task 0609ed14.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::systems;

/// Where a list's DAT is fetched from (lists.RAW).
pub const RAW: &str = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/{list}/{name}";
/// Where a system's program DAT is fetched from (lists.PROGRAM_RAW).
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

/// A file over HTTPS (lists.fetch): 120 s at most, any size a DAT has. rustls runs on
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
/// The list of a system that names its programs (systems.System.programs_dat).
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
                // later lists first, so the first list's name wins
                wanted.extend(LISTS.iter().rev().flat_map(|l| system.lists.iter().map(move |n| (*l, *n))));
                for (list, name) in wanted {
                    let Ok(text) = std::fs::read_to_string(kept(&self.work, list, name)) else { continue };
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
}
