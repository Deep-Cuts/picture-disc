//! The takedown log, masters' `withdrawn.tsv`, and every dump of a game a notice names (design
//! section 11).
//!
//! Masters (the private Deep-Cuts/masters, Liner Notes' docs/design/masters.md section 7) keeps
//! one takedown log for text and frames alike, by hand: one withdrawal a line, six tab-separated
//! fields, `kind, system, key, day, ref, why` (`#` lines are comments). `system` is a Liner
//! Notes id (systems::liner_notes_id: `zxspectrum`, not `zx`), or empty for every system.
//! Picture Disc reads its `frame` lines, whose key is
//!
//! ```text
//! <sha1>                    every take of a dump (by its sha1 or, NES, its headerless sha1)
//! <sha1>/<take>             one take
//! program:<crc32>:<size>    (DOS) every dump that one of the programs that could start it is:
//!                           the crc32 and size DOS.dat gives, as lists::program_keys keeps them
//! ```
//!
//! and checks the other kinds (article, item, dump, picture) only for their shape, since Liner
//! Notes reads them. `publish` refuses to copy in a frame a line covers, and masters' check
//! fails a push that holds one, so a frame stays out for good even when the same dump is
//! captured again.
//!
//! A notice names a game, not a hash. `game_lines` finds every dump of the game in the system's
//! DATs (libretro-database's No-Intro, Redump, TOSEC and homebrew), so the owner can add a line
//! for each. libretro-database's DATs carry no clone groups, so a game is every entry whose
//! title, the name before its first `(` or `[`, is the one asked for: "Thwaite (World)" and
//! "Thwaite (World) (Rev 1)" are one game. A NES DAT lists each dump with its header and without
//! (`.unh`); both sha1s go on the log, and publish checks a dump's headerless sha1 too, so a
//! copy whose header differs is still caught. The game's name is only printed for the owner to
//! read, never written: the log carries IDs, as the manifest does.
//!
//! A DOS game is named by its main program, not by a dump's sha1 (lists.rs), and DOS.dat's
//! entries each name one file. So for DOS `game_lines` reads DOS.dat and gives a `program:` line
//! for each program of an entry titled as asked; an entry that names a disk image gives none,
//! since a dump is named only by its programs (one on the image included) and one that DOS.dat
//! doesn't name by a program is never published.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use crate::json::py_repr;
use crate::lists::{self, FetchError};
use crate::verdicts::py_lines;
use crate::{dat, systems};

pub const FIELDS: [&str; 6] = ["kind", "system", "key", "day", "ref", "why"];
pub const KINDS: [&str; 5] = ["article", "item", "dump", "picture", "frame"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Takedown {
    pub kind: String,
    /// A Liner Notes id, or "" for every system.
    pub system: String,
    pub key: String,
    pub day: String,
    pub r#ref: String,
    pub why: String,
}

impl Takedown {
    pub fn line(&self) -> String {
        [&self.kind, &self.system, &self.key, &self.day, &self.r#ref, &self.why].map(String::as_str).join("\t")
    }
}

/// A frame key's parts: (dump, take) or a program.
#[derive(Debug, PartialEq, Eq)]
pub enum FrameKey<'a> {
    Dump(&'a str, Option<&'a str>),
    Program(&'a str),
}

fn hex_lower(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// FRAME_KEY's full match: `<40 hex>[/<16 hex>]` or `program:<8 hex>:<size>`.
pub fn frame_key(key: &str) -> Option<FrameKey<'_>> {
    if let Some(rest) = key.strip_prefix("program:") {
        let (crc, size) = rest.split_once(':')?;
        let size_ok = size.bytes().next().is_some_and(|b| (b'1'..=b'9').contains(&b)) && size.bytes().all(|b| b.is_ascii_digit());
        return (hex_lower(crc, 8) && size_ok).then_some(FrameKey::Program(rest));
    }
    let (dump, take) = match key.split_once('/') {
        Some((d, t)) => (d, Some(t)),
        None => (key, None),
    };
    (hex_lower(dump, 40) && take.is_none_or(|t| hex_lower(t, 16))).then_some(FrameKey::Dump(dump, take))
}

fn day_ok(day: &str) -> bool {
    let b = day.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && [0, 1, 2, 3, 5, 6, 8, 9].iter().all(|i| b[*i].is_ascii_digit())
}

/// The lines of a takedown log's text, `path` naming it. Err names the first bad line: a
/// takedown must never be missed quietly.
pub fn parse(text: &str, path: &str) -> Result<Vec<Takedown>, String> {
    let mut out = Vec::new();
    for (n, line) in py_lines(text).into_iter().enumerate() {
        let n = n + 1;
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() != FIELDS.len() {
            return Err(format!("{path}:{n}: a withdrawal is kind, system, key, day, ref and why, separated by tabs: {}", py_repr(line)));
        }
        let c = |i: usize| cells[i].trim().to_string();
        let mut t = Takedown { kind: c(0), system: c(1), key: c(2), day: c(3), r#ref: c(4), why: c(5) };
        if t.kind == "frame" {
            t.key = t.key.to_lowercase();
        }
        let m = if t.kind == "frame" { frame_key(&t.key) } else { None };
        let sid = if t.system.is_empty() { Some("") } else { systems::from_liner_notes(&t.system) };
        let named_by_programs = sid == Some("") || sid.and_then(systems::get).is_some_and(|s| !s.programs_dat.is_empty());
        let system_ok = t.system.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        if !KINDS.contains(&t.kind.as_str())
            || t.key.is_empty()
            || !system_ok
            || !day_ok(&t.day)
            || (t.kind == "frame" && m.is_none())
            || (matches!(m, Some(FrameKey::Program(_))) && !named_by_programs)
        {
            return Err(format!("{path}:{n}: not a withdrawal: {}", py_repr(line)));
        }
        out.push(t);
    }
    Ok(out)
}

/// The lines of a takedown log. Err names the file and the first bad line.
pub fn read(path: &Path) -> Result<Vec<Takedown>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|e| format!("{}: not UTF-8 ({e})", path.display()))?;
    parse(&text, &path.display().to_string())
}

/// What is wrong with a log beyond its lines' shape: a withdrawal listed twice.
pub fn check(lines: &[Takedown]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in lines {
        if !seen.insert((&t.kind, &t.system, &t.key)) {
            let system = if t.system.is_empty() { "(every system)" } else { &t.system };
            out.push(format!("listed twice: {} {system} {}", t.kind, t.key));
        }
    }
    out
}

/// What a takedown log keeps out of the frames, asked one dump or take at a time by
/// Picture Disc's system id. A line with no system covers every system.
#[derive(Debug, Default)]
pub struct Gone {
    dumps: HashSet<(String, String)>,
    takes: HashSet<(String, String, String)>,
    programs: HashSet<(String, String)>,
}

impl Gone {
    pub fn new(lines: &[Takedown]) -> Gone {
        let mut g = Gone::default();
        for t in lines.iter().filter(|t| t.kind == "frame") {
            // A line on a system covers the machines masters files under it.
            let mut sids: Vec<&str> =
                if t.system.is_empty() { vec![""] } else { systems::from_liner_notes(&t.system).into_iter().collect() };
            sids.extend(systems::FOLDED.iter().filter(|(_, theirs)| *theirs == t.system).map(|(ours, _)| *ours));
            for sid in sids {
                match frame_key(&t.key) {
                    Some(FrameKey::Program(p)) => g.programs.insert((sid.into(), p.into())),
                    Some(FrameKey::Dump(d, Some(take))) => g.takes.insert((sid.into(), d.into(), take.into())),
                    Some(FrameKey::Dump(d, None)) => g.dumps.insert((sid.into(), d.into())),
                    None => false,
                };
            }
        }
        g
    }

    /// Whether a dump is taken down, by its sha1 or its headerless sha1, or (DOS) by one of
    /// the programs that could start it, as crc32:size.
    pub fn dump(&self, system: &str, sha1s: &[Option<&str>], programs: &[String]) -> bool {
        let has = |set: &HashSet<(String, String)>, s: &str, k: &str| set.contains(&(s.to_string(), k.to_string()));
        sha1s.iter().flatten().filter(|s| !s.is_empty()).any(|s| has(&self.dumps, system, s) || has(&self.dumps, "", s))
            || programs.iter().any(|k| has(&self.programs, system, k) || has(&self.programs, "", k))
    }

    pub fn take(&self, system: &str, sha1: &str, take: &str) -> bool {
        let key = |s: &str| (s.to_string(), sha1.to_string(), take.to_string());
        self.takes.contains(&key(system)) || self.takes.contains(&key(""))
    }
}

/// str.casefold(), near enough: lower case, with the folds lower case lacks.
pub fn casefold(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            'ß' | 'ẞ' => out.push_str("ss"),
            'ς' => out.push('σ'),
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// A DAT entry's game title: its name before the first ( or [, folded for matching.
pub fn title(name: &str) -> String {
    let head = name.split(['(', '[']).next().unwrap_or("");
    casefold(head.trim())
}

/// Every (name, sha1s) entry of a clrmamepro DAT, sha1s lower case.
pub fn games(dat: &[u8]) -> Vec<(String, Vec<String>)> {
    dat::entries(dat).into_iter().map(|(name, body)| (name, dat::sha1s_in_order(body))).collect()
}

/// The system's DATs from libretro-database, each list that has one, and (DOS) the DAT that
/// names its programs. `get` fetches one URL.
pub fn fetch_dats(system: &str, get: impl Fn(&str) -> Result<Vec<u8>, FetchError>) -> Result<Vec<Vec<u8>>, FetchError> {
    let sys = systems::get(system).expect("a system");
    let mut out = Vec::new();
    if !sys.programs_dat.is_empty() {
        out.push(get(&lists::PROGRAM_RAW.replace("{name}", &lists::quote(&format!("{}.dat", sys.programs_dat))))?);
    }
    for lst in lists::LISTS {
        for name in sys.lists {
            let url = lists::RAW.replace("{list}", lst).replace("{name}", &lists::quote(&format!("{name}.dat")));
            match get(&url) {
                Ok(d) => out.push(d),
                Err(FetchError::Status(404)) => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(out)
}

/// The words of a name before " (", for suggestions.
fn short(name: &str) -> String {
    name.split(" (").next().unwrap_or("").to_string()
}

fn first_20(near: BTreeSet<String>) -> Vec<String> {
    near.into_iter().take(20).collect()
}

/// A takedown line for every dump of `game` in these DATs, and the entry names it matched
/// (for the owner to read). No match: no lines, and the names of titles that contain the
/// words asked for, as suggestions.
pub fn game_lines(dats: &[Vec<u8>], system: &str, game: &str, r#ref: &str, day: &str) -> (Vec<Takedown>, Vec<String>) {
    if systems::get(system).is_some_and(|s| !s.programs_dat.is_empty()) {
        return program_lines(dats, system, game, r#ref, day);
    }
    let want = title(game);
    let (mut sha1s, mut names, mut near): (Vec<String>, Vec<String>, BTreeSet<String>) = Default::default();
    for d in dats {
        for (name, hashes) in games(d) {
            let t = title(&name);
            if t == want {
                for s in hashes {
                    if !sha1s.contains(&s) {
                        sha1s.push(s);
                    }
                }
                names.push(name);
            } else if t.contains(&want) {
                near.insert(short(&name));
            }
        }
    }
    if sha1s.is_empty() {
        return (Vec::new(), first_20(near));
    }
    let why = format!("every dump of the game named in {ref}");
    let lid = systems::masters_id(system);
    let lines = sha1s
        .into_iter()
        .map(|s| Takedown { kind: "frame".into(), system: lid.into(), key: s, day: day.into(), r#ref: r#ref.into(), why: why.clone() })
        .collect();
    (lines, names.into_iter().collect::<BTreeSet<_>>().into_iter().collect())
}

/// game_lines for a system named by its programs (DOS.dat): a `program:` line for every
/// program of an entry titled as asked, and those entries as the owner reads them.
pub fn program_lines(dats: &[Vec<u8>], system: &str, game: &str, r#ref: &str, day: &str) -> (Vec<Takedown>, Vec<String>) {
    let want = title(game);
    let (mut keys, mut names, mut near): (Vec<String>, Vec<String>, BTreeSet<String>) = Default::default();
    for d in dats {
        for (name, body) in dat::entries(d) {
            let t = title(&name);
            if t != want {
                if t.contains(&want) {
                    near.insert(short(&name));
                }
                continue;
            }
            let about: Vec<String> = [dat::plain_field(body, "releaseyear"), dat::quoted_field(body, "developer")]
                .into_iter()
                .flatten()
                .map(|v| String::from_utf8_lossy(v).into_owned())
                .collect();
            let about = about.join(", ");
            let whole = [&b"game (\n"[..], body, b"\n)\n"].concat();
            for k in dat::program_keys(&whole) {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
            let padded = [body, b"\n"].concat();
            for rom in dat::roms(&padded) {
                let file = dat::quoted_field(rom, "name").map_or("?".to_string(), |f| String::from_utf8_lossy(f).into_owned());
                let image = if file.to_lowercase().ends_with(".exe")
                    || file.to_lowercase().ends_with(".com")
                    || file.to_lowercase().ends_with(".bat")
                {
                    ""
                } else {
                    ", a disk image: no line"
                };
                names.push(if about.is_empty() { format!("{name}: {file}{image}") } else { format!("{name} ({about}): {file}{image}") });
            }
        }
    }
    if keys.is_empty() {
        return (
            Vec::new(),
            if names.is_empty() { first_20(near) } else { names.into_iter().collect::<BTreeSet<_>>().into_iter().collect() },
        );
    }
    let why = format!("every dump started by a program of the game named in {ref}");
    let lid = systems::masters_id(system);
    let lines = keys
        .into_iter()
        .map(|k| Takedown {
            kind: "frame".into(),
            system: lid.into(),
            key: format!("program:{k}"),
            day: day.into(),
            r#ref: r#ref.into(),
            why: why.clone(),
        })
        .collect();
    (lines, names.into_iter().collect::<BTreeSet<_>>().into_iter().collect())
}
