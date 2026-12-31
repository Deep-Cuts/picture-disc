//! Capturing game by game: which files are one game, and which of them to try next.
//!
//! An old computer's library holds the same game many times over, beside second sides that don't
//! start by themselves, loose pieces and tools: 13,000 C64 files were 4,500 games (2026-12-18).
//! `batch --by-game` plays a game's best copy and goes on to its next one only when no copy yet
//! gave a title and gameplay both. A picture marked bad in `<work>/verdicts.tsv` is none, so a
//! batch after a review plays the next copy of the games it turned down. What a game is comes from
//!
//! - `<work>/games/<system>.tsv`, when there is one: a line a file, `kind, game, sha1s, name`, in
//!   the order to try them (Liner Notes writes it: `linernotes games SYSTEM`). `sha1s` are the
//!   file's, then its later disks', which are put in the drive with it as one playlist. The kind
//!   `other` is a file that may hold a game (a collection's disk, one nothing names): those are
//!   played after every game, each whatever the others gave. A file the list doesn't name is
//!   left out.
//! - else the library's folders: the files below one folder are one game, a first side before a
//!   second, and a file in no folder is a game of its own.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::batch::{self, Dump};
use crate::complete;
use crate::library::{self, File, DISKS_MOST};
use crate::systems;
use crate::verdicts::{self, Verdict};

/// The title and disc number a file name marks: "Game (USA) (Disc 2).cue", "Game (NA - Disc B -
/// Bonus).chd", "game cd2.iso". The title is what comes before the bracket that holds the mark,
/// else before the mark, so what each disc says of itself ("(Claire Disc)") doesn't part them.
pub fn disc_of(name: &str) -> Option<(String, u32)> {
    let stem = Path::new(name).file_stem()?.to_string_lossy().to_lowercase();
    let s = stem.as_bytes();
    let word = |i: usize| s.get(i).is_some_and(u8::is_ascii_alphanumeric);
    for at in 0..s.len() {
        let Some(len) = ["disc", "disk", "cd"].iter().find(|k| s[at..].starts_with(k.as_bytes())).map(|k| k.len()) else {
            continue;
        };
        if at > 0 && word(at - 1) {
            continue;
        }
        let mut i = at + len;
        while s.get(i).is_some_and(|c| *c == b' ' || *c == b'_') {
            i += 1;
        }
        let digits = s[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        let number = match s.get(i) {
            Some(_) if (1..=2).contains(&digits) && !word(i + digits) => stem[i..i + digits].parse().ok()?,
            // "Disc B", never "CD-i" or "Disc-F"
            Some(c @ b'a'..=b'h') if len == 4 && i > at + len && !word(i + 1) => u32::from(c - b'a') + 1,
            _ => continue,
        };
        let before = &stem[..at];
        let end = before.rfind(['(', '[']).filter(|&open| !before[open..].contains([')', ']'])).unwrap_or(at);
        let title = stem[..end].trim_end_matches([' ', '-', '_']);
        return (!title.is_empty()).then(|| (title.to_string(), number));
    }
    None
}

/// The later discs among these files, each (key, folder, name): those whose title in that folder
/// is also there with a lower disc number. A game on several discs is one game, its first disc's;
/// the others are never captured, picked or shown.
pub fn later_discs<'a, K>(files: impl IntoIterator<Item = (K, &'a str, &'a str)>) -> Vec<K> {
    let marked: Vec<(K, (&str, String), u32)> =
        files.into_iter().filter_map(|(k, folder, name)| disc_of(name).map(|(title, n)| (k, (folder, title), n))).collect();
    let mut first: HashMap<&(&str, String), u32> = HashMap::new();
    for (_, set, n) in &marked {
        let low = first.entry(set).or_insert(*n);
        *low = (*low).min(*n);
    }
    let later: Vec<bool> = marked.iter().map(|(_, set, n)| *n > first[set]).collect();
    marked.into_iter().zip(later).filter(|(_, later)| *later).map(|((k, _, _), _)| k).collect()
}

/// Whether a system's games come on discs, so that later_discs applies to it.
pub fn on_discs(system: &str) -> bool {
    systems::get(system).is_some_and(|s| s.disc)
}

/// The later disks of a floppy system's games, which the library's own file names show. The
/// Amiga's and the Apple II's: their disks boot from the first, while a C64 side may be a game
/// of its own.
pub fn later_disks(work: &Path, system: &str) -> HashSet<String> {
    if system != "amiga" && system != "apple2" {
        return HashSet::new();
    }
    library::Hashes::new(work).later_disks(system)
}

/// The folder a disc's game is in: its own, or the one above when each disc has a folder.
pub fn disc_folder(path: &str) -> &str {
    let parent = |p: &str| p.rfind('/').unwrap_or(0);
    let own = &path[..parent(path)];
    let name = &own[own.rfind('/').map_or(0, |i| i + 1)..];
    // (a folder has no extension for disc_of to take off)
    if disc_of(&format!("{name}.cue")).is_some() {
        &own[..parent(own)]
    } else {
        own
    }
}

/// The later discs among a system's reports in the work folder, by sha1, for the passes that
/// play or pick over reports.
pub fn later_reports(work: &Path, system: &str) -> HashSet<String> {
    if !on_discs(system) {
        return later_disks(work, system);
    }
    let mut names: Vec<(String, String)> = Vec::new();
    for folder in std::fs::read_dir(work.join("takes").join(system)).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(folder.path()).into_iter().flatten().flatten() {
            let Some(sha1) = f.file_name().to_str().and_then(|n| n.strip_suffix(".json")).map(String::from) else { continue };
            if let Some(name) = batch::read_report(work, system, &sha1).and_then(|r| r["name"].as_str().map(String::from)) {
                names.push((sha1, name));
            }
        }
    }
    later_discs(names.iter().map(|(sha1, name)| (sha1.clone(), "", name.as_str()))).into_iter().collect()
}

/// One file to play, in its place in the order.
#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    /// Whether it is known to be a game's; else it waits for all that are.
    pub known: bool,
    /// The same for every copy of a game.
    pub game: String,
    /// The file's sha1, then its later disks'.
    pub sha1s: Vec<String>,
    /// The game's name, as the list gives it.
    pub name: String,
}

/// A system's list in the work folder.
pub fn list_path(work: &Path, system: &str) -> PathBuf {
    work.join("games").join(format!("{system}.tsv"))
}

/// Read a games list; the error names the line.
pub fn read(text: &str) -> Result<Vec<Play>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
        let cells: Vec<&str> = line.split('\t').collect();
        let bad = |why: &str| Err(format!("line {}: {why}", n + 1));
        let [kind, game, sha1s, name] = cells[..] else { return bad("not kind, game, sha1s, name") };
        if !["game", "other"].contains(&kind) {
            return bad("the kind is neither game nor other");
        }
        let sha1s: Vec<String> = sha1s.split(',').map(String::from).collect();
        if sha1s.iter().any(|s| s.len() != 40 || !s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))) {
            return bad("not a sha1");
        }
        out.push(Play { known: kind == "game", game: game.into(), sha1s, name: name.into() });
    }
    Ok(out)
}

/// Where each dump's file is in the library: (system, sha1) to the first path read without an error.
type Paths<'a> = HashMap<(&'a str, &'a str), &'a str>;

fn paths(found: &[File]) -> Paths<'_> {
    let mut out = HashMap::new();
    for f in found.iter().filter(|f| f.error.as_deref().is_none_or(str::is_empty)) {
        if let (Some(system), Some(sha1)) = (f.system.as_deref(), f.sha1.as_deref()) {
            out.entry((system, sha1)).or_insert(f.path.as_str());
        }
    }
    out
}

/// The games of a library with no list, by the folders under `root`.
fn folders(dumps: &[Dump], system: &str, paths: &Paths, root: &Path) -> Vec<Play> {
    let mut rows: Vec<(String, u32, &str, &str)> = dumps
        .iter()
        .filter(|d| d.system == system && d.state != "side")
        .map(|d| {
            let path = paths[&(system, d.sha1.as_str())];
            let inside = Path::new(path).strip_prefix(root).unwrap_or(Path::new(path));
            let game = inside.components().next().map_or(String::new(), |c| c.as_os_str().to_string_lossy().into_owned());
            (game, library::side_of(path).map_or(1, |(_, side)| side), path, d.sha1.as_str())
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(game, _, _, sha1)| Play { known: true, name: game.clone(), game, sha1s: vec![sha1.into()] }).collect()
}

/// The work folder's verdicts, by dump: (system, sha1).
type Marks = HashMap<(String, String), Vec<Verdict>>;

fn marks(work: &Path) -> Result<Marks, String> {
    let path = work.join("verdicts.tsv");
    let mut out = Marks::new();
    if path.is_file() {
        for v in verdicts::read(&path)? {
            out.entry((v.system.clone(), v.sha1.clone())).or_default().push(v);
        }
    }
    Ok(out)
}

/// Whether a report has a take of this kind after the marks on it (verdicts::ranked): one the rules
/// kept that nobody marked bad, or one a person brought back or moved from the other kind.
fn kept(report: &Value, kind: &str, marks: &Marks) -> bool {
    let word = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mine = marks.get(&(word(&report["system"]), word(&report["sha1"]))).map_or(&[][..], Vec::as_slice);
    report["ok"] == true && verdicts::ranked(report, mine).iter().any(|t| t["kind"] == kind)
}

/// Whether a report has a title and gameplay both, and no mark says it still needs a real one.
fn both(report: &Value, marks: &Marks) -> bool {
    let word = |k: &str| report[k].as_str().unwrap_or("").to_string();
    let more = marks.get(&(word("system"), word("sha1"))).is_some_and(|m| m.iter().any(Verdict::more));
    !more && kept(report, "title", marks) && kept(report, "snap", marks)
}

/// Map of `sha1 -> matched game name` for every `known` (`kind == "game"`) row in
/// `<work>/games/<system>.tsv`. Empty when the file is absent.
pub fn known_names(work: &Path, system: &str) -> Result<HashMap<String, String>, String> {
    let mut out = HashMap::new();
    if let Some(plays) = read_file(work, system)? {
        for p in plays.into_iter().filter(|p| p.known) {
            out.entry(p.sha1s[0].clone()).or_insert(p.name);
        }
    }
    Ok(out)
}

/// Read a system's games list from `<work>/games/<system>.tsv`, if present.
pub fn read_file(work: &Path, system: &str) -> Result<Option<Vec<Play>>, String> {
    let list = list_path(work, system);
    if !list.is_file() {
        return Ok(None);
    }
    let said = |e: String| format!("{}: {e}", list.display());
    Ok(Some(read(&std::fs::read_to_string(&list).map_err(|e| said(e.to_string()))?).map_err(said)?))
}

/// Whether a slim report has at least one take of `kind` after applying `mine` (exact equivalent
/// of `verdicts::ranked(report, mine).iter().any(|t| t["kind"] == kind)`).
pub fn has_ranked_slim(report: &crate::sheet::SlimReport, kind: &str, mine: &[Verdict]) -> bool {
    if !report.ok {
        return false;
    }
    let said = |take: &str| mine.iter().rev().find(|v| v.kind == kind && v.take == take).map(|v| v.verdict.as_str());
    if said("*") == Some("none") {
        return false;
    }
    if report.takes.iter().any(|t| t.kind.as_deref() == Some(kind) && said(t.take.as_deref().unwrap_or("")) != Some("bad")) {
        return true;
    }
    if report
        .rejects
        .iter()
        .chain(&report.contributed)
        .any(|t| t.kind.as_deref() == Some(kind) && matches!(said(t.take.as_deref().unwrap_or("")), Some("ok" | "best")))
    {
        return true;
    }
    report
        .takes
        .iter()
        .chain(&report.rejects)
        .chain(&report.contributed)
        .any(|t| t.kind.as_deref() != Some(kind) && matches!(said(t.take.as_deref().unwrap_or("")), Some("ok" | "best")))
}

fn both_slim(report: &crate::sheet::SlimReport, mine: &[Verdict]) -> bool {
    let more = mine.iter().any(Verdict::more);
    !more && has_ranked_slim(report, "title", mine) && has_ranked_slim(report, "snap", mine)
}

/// Zero-clone equivalent of `one_a_game` for one system's sorted `SlimReport` slice.
/// Returns `(index_into_reports, optional_name_override)` pairs in display order.
pub fn one_a_game_indices(
    reports: &[crate::sheet::SlimReport],
    plays: Option<&[Play]>,
    marks: Option<&HashMap<String, Vec<Verdict>>>,
) -> Vec<(usize, Option<String>)> {
    let later: HashSet<usize> = if reports.first().is_some_and(|r| on_discs(&r.system)) {
        later_discs(reports.iter().enumerate().map(|(i, r)| (i, "", r.name.as_str()))).into_iter().collect()
    } else {
        HashSet::new()
    };
    let Some(plays) = plays else {
        return (0..reports.len()).filter(|i| !later.contains(i)).map(|i| (i, None)).collect();
    };
    let by: HashMap<&str, usize> = reports.iter().enumerate().map(|(i, r)| (r.sha1.as_str(), i)).collect();
    let mut games: Vec<(&Play, Vec<usize>)> = Vec::new();
    let mut place: HashMap<&str, usize> = HashMap::new();
    for p in plays {
        let Some(&idx) = by.get(p.sha1s[0].as_str()).filter(|i| !later.contains(i)) else { continue };
        match place.get(p.game.as_str()).filter(|_| p.known) {
            Some(&g) => games[g].1.push(idx),
            None => {
                if p.known {
                    place.insert(&p.game, games.len());
                }
                games.push((p, vec![idx]));
            }
        }
    }
    let mine_of = |idx: usize| marks.and_then(|m| m.get(&reports[idx].sha1)).map_or(&[][..], Vec::as_slice);
    let mut out = Vec::with_capacity(games.len());
    for (p, copies) in games {
        let first = |kind: &str| copies.iter().position(|&idx| has_ranked_slim(&reports[idx], kind, mine_of(idx)));
        let show: BTreeSet<usize> = match copies.iter().position(|&idx| both_slim(&reports[idx], mine_of(idx))) {
            Some(i) => [i].into(),
            None => first("title").into_iter().chain(first("snap")).collect(),
        };
        let show = if show.is_empty() { [0].into() } else { show };
        for i in show {
            out.push((copies[i], Some(p.name.clone())));
        }
    }
    out
}

/// A system's reports without its later discs.
fn first_discs(reports: Vec<Value>, system: &str) -> Vec<Value> {
    if !on_discs(system) {
        return reports;
    }
    let name = |r: &Value| r["name"].as_str().unwrap_or("").to_string();
    let names: Vec<String> = reports.iter().map(name).collect();
    let later: HashSet<usize> = later_discs(names.iter().enumerate().map(|(i, n)| (i, "", n.as_str()))).into_iter().collect();
    reports.into_iter().enumerate().filter(|(i, _)| !later.contains(i)).map(|(_, r)| r).collect()
}

/// The reports to look at for each game, in its list's order and by its name there: the copy that
/// gave a title and gameplay both; else the first with a title and the first with gameplay; else
/// the first that was captured. A report of a system with no list is kept as it is, and one its
/// list doesn't name is left out.
pub fn one_a_game(reports: Vec<Value>, work: &Path) -> Result<Vec<Value>, String> {
    let systems: BTreeSet<String> = reports.iter().filter_map(|r| r["system"].as_str().map(String::from)).collect();
    let marks = marks(work)?;
    let mut out = Vec::new();
    let mut left = reports;
    for system in systems {
        let (mine, rest): (Vec<Value>, Vec<Value>) = left.into_iter().partition(|r| r["system"] == system.as_str());
        left = rest;
        let mut mine = first_discs(mine, &system);
        let later = later_disks(work, &system);
        mine.retain(|r| !later.contains(r["sha1"].as_str().unwrap_or("")));
        let list = list_path(work, &system);
        if !list.is_file() {
            out.extend(mine);
            continue;
        }
        let said = |e: String| format!("{}: {e}", list.display());
        let plays = read(&std::fs::read_to_string(&list).map_err(|e| said(e.to_string()))?).map_err(said)?;
        let by: HashMap<&str, &Value> = mine.iter().filter_map(|r| Some((r["sha1"].as_str()?, r))).collect();
        let mut games: Vec<(&Play, Vec<&Value>)> = Vec::new();
        let mut place: HashMap<&str, usize> = HashMap::new();
        for p in &plays {
            let Some(&r) = by.get(p.sha1s[0].as_str()) else { continue };
            match place.get(p.game.as_str()).filter(|_| p.known) {
                Some(&g) => games[g].1.push(r),
                None => {
                    if p.known {
                        place.insert(&p.game, games.len());
                    }
                    games.push((p, vec![r]));
                }
            }
        }
        for (p, copies) in games {
            let first = |kind: &str| copies.iter().position(|r| kept(r, kind, &marks));
            let show: BTreeSet<usize> = match copies.iter().position(|r| both(r, &marks)) {
                Some(i) => [i].into(),
                None => first("title").into_iter().chain(first("snap")).collect(),
            };
            let show = if show.is_empty() { [0].into() } else { show };
            for i in show {
                let mut r = copies[i].clone();
                let orig = r["name"].as_str().unwrap_or("").to_string();
                if !orig.is_empty() && orig != p.name {
                    r["file"] = orig.into();
                }
                r["name"] = p.name.as_str().into();
                out.push(r);
            }
        }
    }
    Ok(out)
}

/// One game of a system: its copies' places among the batch's dumps, best first.
struct Game {
    system: String,
    known: bool,
    copies: Vec<usize>,
}

/// The games of one batch, and what is known of them so far.
pub struct Games {
    games: Vec<Game>,
    at: HashMap<(String, String), usize>,
    /// Dumps that gave a title and gameplay both.
    both: HashSet<usize>,
    marks: Marks,
    /// The dumps marked complete (complete.rs).
    complete: BTreeSet<(String, String)>,
    /// Dumps this batch has played: none is played twice, whatever became of it.
    played: HashSet<usize>,
}

impl Games {
    /// The games among the dumps batch::plan made of the files found under `root`. Puts each
    /// listed game's later disks in a playlist with its first.
    pub fn new(found: &[File], dumps: &mut [Dump], root: &Path, work: &Path, now: f64) -> Result<Games, String> {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let paths = paths(found);
        let at: HashMap<(String, String), usize> = dumps.iter().enumerate().map(|(i, d)| ((d.system.clone(), d.sha1.clone()), i)).collect();
        let ids: BTreeSet<String> = dumps.iter().map(|d| d.system.clone()).collect();
        let mut games: Vec<Game> = Vec::new();
        for system in ids {
            let list = list_path(work, &system);
            let plays = if list.is_file() {
                let said = |e: String| format!("{}: {e}", list.display());
                let plays = read(&std::fs::read_to_string(&list).map_err(|e| said(e.to_string()))?).map_err(said)?;
                listed(&plays, &system, &paths, dumps, &at, work, now).map_err(|e| said(e.to_string()))?;
                plays
            } else {
                folders(dumps, &system, &paths, &root)
            };
            let mut place: HashMap<&str, usize> = HashMap::new();
            for p in &plays {
                let Some(&i) = at.get(&(system.clone(), p.sha1s[0].clone())) else { continue };
                match place.get(p.game.as_str()).filter(|_| p.known) {
                    Some(&g) => games[g].copies.push(i),
                    None => {
                        if p.known {
                            place.insert(&p.game, games.len());
                        }
                        games.push(Game { system: system.clone(), known: p.known, copies: vec![i] });
                    }
                }
            }
        }
        let complete = complete::set(work);
        let mut out = Games { games, at, both: HashSet::new(), marks: marks(work)?, complete, played: HashSet::new() };
        for (i, d) in dumps.iter().enumerate() {
            out.look(i, d, work);
        }
        Ok(out)
    }

    fn look(&mut self, i: usize, d: &Dump, work: &Path) {
        // A dump marked complete has all there is, whatever is left to mark or capture of it.
        if self.complete.contains(&(d.system.clone(), d.sha1.clone()))
            || (d.state == "captured" && batch::read_report(work, &d.system, &d.sha1).is_some_and(|r| both(&r, &self.marks)))
        {
            self.both.insert(i);
        }
    }

    /// Read what these dumps' captures left.
    pub fn captured(&mut self, played: &[Dump], dumps: &mut [Dump], work: &Path, now: f64) {
        for d in played {
            let i = self.at[&(d.system.clone(), d.sha1.clone())];
            self.played.insert(i);
            (dumps[i].state, dumps[i].tries, dumps[i].due) = batch::state(work, &d.system, &d.sha1, now);
            self.look(i, &dumps[i], work);
        }
    }

    /// A game's next copy to play: none once one gave both pictures, or all were played.
    fn copy(&self, g: &Game, dumps: &[Dump]) -> Option<usize> {
        let left = |i: &&usize| ["missing", "retry"].contains(&dumps[**i].state) && !self.played.contains(i);
        if g.copies.iter().any(|i| self.both.contains(i)) {
            return None;
        }
        g.copies.iter().find(left).copied()
    }

    /// Keep only the games a share takes, by their first copy (share.rs).
    pub fn share(&mut self, share: crate::share::Share, dumps: &[Dump]) {
        self.games.retain(|g| g.copies.first().is_some_and(|i| share.takes(&dumps[*i].sha1)));
    }

    /// How many dumps the games left hold.
    pub fn shared(&self) -> usize {
        self.games.iter().map(|g| g.copies.len()).sum()
    }

    /// The dumps to capture now: each known game's next copy, else the other files.
    pub fn next(&self, dumps: &[Dump]) -> Vec<Dump> {
        let of = |known: bool| -> Vec<Dump> {
            self.games.iter().filter(|g| g.known == known).filter_map(|g| self.copy(g, dumps)).map(|i| dumps[i].clone()).collect()
        };
        Some(of(true)).filter(|d| !d.is_empty()).unwrap_or_else(|| of(false))
    }

    /// A line a system: its games, those with both pictures from one copy, and what is left.
    pub fn summary(&self, dumps: &[Dump]) -> Vec<String> {
        let c = |n: usize| crate::cli::commas(n as u64);
        let systems: BTreeSet<&str> = self.games.iter().map(|g| g.system.as_str()).collect();
        systems
            .into_iter()
            .map(|system| {
                let of = |known: bool| self.games.iter().filter(move |g| g.system == system && g.known == known);
                let left = |known: bool| of(known).filter(|g| self.copy(g, dumps).is_some()).count();
                let both = of(true).filter(|g| g.copies.iter().any(|i| self.both.contains(i))).count();
                format!(
                    "{system} by game: {} games, {} with a title and gameplay, {} with a copy left to play; {} other files, {} left to play",
                    c(of(true).count()),
                    c(both),
                    c(left(true)),
                    c(of(false).count()),
                    c(left(false))
                )
            })
            .collect()
    }
}

/// Make a system's dumps fit its list: every file it plays is played as itself, with its later
/// disks in a playlist behind it, whatever the files' names say.
fn listed(
    plays: &[Play],
    system: &str,
    paths: &Paths,
    dumps: &mut [Dump],
    at: &HashMap<(String, String), usize>,
    work: &Path,
    now: f64,
) -> std::io::Result<()> {
    let of = |sha1: &str| at.get(&(system.to_string(), sha1.to_string())).copied();
    let kind = |p: &str| Path::new(p).extension().map(|e| e.to_ascii_lowercase());
    let sides = systems::get(system).is_some_and(|s| s.sides);
    for p in plays {
        let Some(i) = of(&p.sha1s[0]) else { continue };
        let first = paths[&(system, p.sha1s[0].as_str())];
        let mut disks = vec![PathBuf::from(first)];
        let later = p.sha1s[1..].iter().filter(|_| sides).filter_map(|s| paths.get(&(system, s.as_str())));
        disks.extend(later.filter(|l| kind(l) == kind(first)).take(DISKS_MOST - 1).map(PathBuf::from));
        dumps[i].path = first.to_string();
        if disks.len() > 1 {
            let m3u = work.join("sets").join(system).join(format!("{}.m3u", p.sha1s[0]));
            std::fs::create_dir_all(m3u.parent().expect("a folder"))?;
            library::playlist(&disks, &m3u)?;
            dumps[i].path = m3u.to_string_lossy().into_owned();
        }
        if dumps[i].state == "side" {
            (dumps[i].state, dumps[i].tries, dumps[i].due) = batch::state(work, system, &p.sha1s[0], now);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_games_later_discs_are_not_games() {
        // Names from the live library that showed, and were played, as games of their own.
        let files = [
            "Final Fantasy VII (USA) (Disc 1).cue",
            "Final Fantasy VII (USA) (Disc 2).cue",
            "Resident Evil 2 (USA) (Disc 1) (Leon Disc).cue",
            "Resident Evil 2 (USA) (Disc 2) (Claire Disc).cue",
            "Fahrenheit (Sega CD 32X) (Key - NA - Disc 1).chd",
            "Fahrenheit (Sega CD 32X) (32X - NA - Disc 2).chd",
            "resident evil 0 cd1.gcm",
            "resident evil 0 cd2.gcm",
            "Sherlock Holmes (NA - Disc A).chd",
            "Sherlock Holmes (NA - Disc B).chd",
            // no disc 1 beside it, and marks that aren't discs
            "Eve (JP - Disc 4 - Premium Disc).chd",
            "Xploder CD9000 (EU).chd",
            "South_Park_Rally_USA_DC-ECHELON.cdi",
        ];
        let later = later_discs(files.iter().enumerate().map(|(i, n)| (i, "", *n)));
        assert_eq!(later, [1, 3, 5, 7, 9]);
        assert_eq!(disc_folder("/l/FF VII/FF VII (Disc 2)/FF VII (Disc 2).cue"), "/l/FF VII");
        assert_eq!(disc_folder("/l/FF VII/FF VII (Disc 2).chd"), "/l/FF VII");

        // The review's counts, with no games list.
        let report = |c: char, name: &str| -> crate::sheet::SlimReport {
            serde_json::from_value(json!({"ok": true, "system": "psx", "sha1": c.to_string().repeat(40), "name": name})).unwrap()
        };
        let reports = [report('a', files[0]), report('b', files[1])];
        assert_eq!(one_a_game_indices(&reports, None, None), [(0, None)]);
    }

    #[test]
    fn has_ranked_slim_and_one_a_game_indices_match_value_path() {
        let sha = |c: char| c.to_string().repeat(40);
        let mk_report = |s: &str, kept: &[(&str, &str)], rejects: &[(&str, &str)], contrib: &[(&str, &str)]| {
            let takes: Vec<Value> = kept.iter().enumerate().map(|(i, (k, t))| json!({"kind": k, "take": t, "rank": i + 1})).collect();
            let rejects: Vec<Value> = rejects.iter().map(|(k, t)| json!({"kind": k, "take": t, "reason": "fade"})).collect();
            let contrib: Vec<Value> = contrib.iter().map(|(k, t)| json!({"kind": k, "take": t, "by": "dev"})).collect();
            json!({"ok": true, "system": "c64", "sha1": s, "name": "raw", "takes": takes, "rejects": rejects, "contributed": contrib})
        };
        let mk_v = |s: &str, kind: &str, take: &str, verdict: &str, r: &str| Verdict {
            system: "c64".into(),
            sha1: s.into(),
            kind: kind.into(),
            take: take.into(),
            verdict: verdict.into(),
            reason: String::new(),
            r#ref: r.into(),
            day: "2026-12-22".into(),
        };

        let r_a = mk_report(&sha('a'), &[("title", "t1")], &[("snap", "r1")], &[]); // snap resurrected
        let r_b = mk_report(&sha('b'), &[("title", "t2"), ("snap", "s2")], &[], &[]); // snap marked bad -> title only
        let r_c = mk_report(&sha('c'), &[("title", "t3"), ("snap", "s3")], &[], &[]); // title none, snap moved to title -> both
        let r_d = mk_report(&sha('d'), &[("title", "t4"), ("snap", "s4")], &[], &[]); // more on snap -> not both
        let r_e = mk_report(&sha('e'), &[("title", "t5"), ("snap", "s5")], &[], &[]); // clean both
        let r_f = mk_report(&sha('f'), &[], &[], &[("snap", "c1")]); // contributed snap brought back

        let values = vec![r_a, r_b, r_c, r_d, r_e, r_f];
        let slim: Vec<crate::sheet::SlimReport> = values.iter().map(|r| serde_json::from_value(r.clone()).unwrap()).collect();
        let all_marks = vec![
            mk_v(&sha('a'), "snap", "r1", "ok", ""),
            mk_v(&sha('b'), "snap", "s2", "bad", ""),
            mk_v(&sha('c'), "title", "*", "none", ""),
            mk_v(&sha('c'), "title", "s3", "best", ""),
            mk_v(&sha('d'), "snap", "s4", "best", "more"),
            mk_v(&sha('f'), "snap", "c1", "ok", ""),
        ];
        let mut by_sha: HashMap<String, Vec<Verdict>> = HashMap::new();
        for m in &all_marks {
            by_sha.entry(m.sha1.clone()).or_default().push(m.clone());
        }

        for (rv, rs) in values.iter().zip(&slim) {
            let s = rs.sha1.as_str();
            let mine = by_sha.get(s).map_or(&[][..], Vec::as_slice);
            for kind in ["title", "snap"] {
                let want = verdicts::ranked(rv, mine).iter().any(|t| t["kind"] == kind);
                assert_eq!(has_ranked_slim(rs, kind, mine), want, "sha={s} kind={kind}");
            }
        }

        let plays = vec![
            Play { known: true, game: "g1".into(), sha1s: vec![sha('b')], name: "Game 1".into() },
            Play { known: true, game: "g1".into(), sha1s: vec![sha('d')], name: "Game 1".into() },
            Play { known: true, game: "g1".into(), sha1s: vec![sha('a')], name: "Game 1".into() },
            Play { known: true, game: "g2".into(), sha1s: vec![sha('c')], name: "Game 2".into() },
            Play { known: true, game: "g2".into(), sha1s: vec![sha('e')], name: "Game 2".into() },
            Play { known: false, game: "other".into(), sha1s: vec![sha('f')], name: "Other".into() },
        ];
        let work = std::env::temp_dir().join(format!("pd-games-slim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(work.join("games")).unwrap();
        let tsv: String =
            plays.iter().map(|p| format!("{}\t{}\t{}\t{}\n", if p.known { "game" } else { "other" }, p.game, p.sha1s[0], p.name)).collect();
        std::fs::write(list_path(&work, "c64"), tsv).unwrap();
        verdicts::write(&work.join("verdicts.tsv"), &all_marks).unwrap();

        let want = one_a_game(values, &work).unwrap();
        let got_idx = one_a_game_indices(&slim, Some(&plays), Some(&by_sha));
        let got: Vec<(&str, &str)> = got_idx.iter().map(|(i, n)| (slim[*i].sha1.as_str(), n.as_deref().unwrap())).collect();
        let want_pairs: Vec<(&str, &str)> = want.iter().map(|r| (r["sha1"].as_str().unwrap(), r["name"].as_str().unwrap())).collect();
        assert_eq!(got, want_pairs);
        let _ = std::fs::remove_dir_all(&work);
    }
}
