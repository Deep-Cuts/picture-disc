//! In-memory cache shared by `picture-disc review` and `board`.
//!
//! Each cached input is validated cheaply by `FileStamp` (existence, size, mtime, ctime, inode),
//! so report JSONs are only parsed when new or modified, `verdicts.tsv` / `suggestions.tsv` are
//! only parsed when changed on disk, `one_a_game_indices` is shared across the board and every
//! subset route, and rendered gzipped HTML pages sit in a tiny LRU keyed by input signatures.
//!
//! Lock discipline: never hold two mutexes at once (other than briefly looking up a per-system
//! `Arc<Mutex<SystemReportsEntry>>` inside `systems` and dropping `systems` immediately).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};

use crate::adult::{self, Adult};
use crate::library::Hashes;
use crate::rotate::{self, Rotate};
use crate::sheet::{self, MarksBySys, SlimReport, SlimTake};
use crate::verdicts::{self, Verdict};
use crate::{games, systems, verify};

const PAGE_CACHE_MAX: usize = 4;

/// Cheap metadata fingerprint for detecting file creation, modification, replacement, or deletion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FileStamp {
    pub exists: bool,
    pub len: u64,
    pub mtime_nanos: u128,
    pub ctime_nanos: u128,
    pub ino: u64,
}

impl FileStamp {
    pub fn of(path: &Path) -> FileStamp {
        match std::fs::metadata(path) {
            Ok(m) => FileStamp::from_metadata(&m),
            Err(_) => FileStamp::default(),
        }
    }

    pub fn from_metadata(m: &std::fs::Metadata) -> FileStamp {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let mtime_nanos = (i128::from(m.mtime()) * 1_000_000_000 + i128::from(m.mtime_nsec())) as u128;
            let ctime_nanos = (i128::from(m.ctime()) * 1_000_000_000 + i128::from(m.ctime_nsec())) as u128;
            FileStamp { exists: true, len: m.len(), mtime_nanos, ctime_nanos, ino: m.ino() }
        }
        #[cfg(not(unix))]
        {
            let mtime_nanos = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default().as_nanos();
            FileStamp { exists: true, len: m.len(), mtime_nanos, ctime_nanos: 0, ino: 0 }
        }
    }

    pub fn update_hash(&self, h: &mut Sha256) {
        h.update([u8::from(self.exists)]);
        h.update(self.len.to_le_bytes());
        h.update(self.mtime_nanos.to_le_bytes());
        h.update(self.ctime_nanos.to_le_bytes());
        h.update(self.ino.to_le_bytes());
    }
}

/// Snapshot of `verdicts.tsv`, pre-indexed by system and sha1 with per-system content hashes.
#[derive(Clone)]
pub struct VerdictsSnapshot {
    pub stamp: FileStamp,
    pub lines: Arc<Vec<Verdict>>,
    pub by_sys: Arc<MarksBySys>,
    pub sys_hash: Arc<HashMap<String, [u8; 32]>>,
}

/// Snapshot of `suggestions.tsv`, pre-indexed by system and sha1 with per-system content hashes.
#[derive(Clone)]
pub struct SuggestionsSnapshot {
    pub stamp: FileStamp,
    pub by_sys: Arc<MarksBySys>,
    pub sys_hash: Arc<HashMap<String, [u8; 32]>>,
}

enum CachedTake {
    Report(Box<SlimReport>),
    Failed(String),
    Ignored,
}

struct SystemReportsEntry {
    takes: HashMap<PathBuf, (FileStamp, CachedTake)>,
    contributed: HashMap<String, (FileStamp, verify::Contributed)>,
    hashes_stamp: Option<FileStamp>,
    sorted: Arc<Vec<SlimReport>>,
    failed: Arc<BTreeMap<String, u64>>,
    gen: u64,
}

impl Default for SystemReportsEntry {
    fn default() -> Self {
        SystemReportsEntry {
            takes: HashMap::new(),
            contributed: HashMap::new(),
            hashes_stamp: None,
            sorted: Arc::new(Vec::new()),
            failed: Arc::new(BTreeMap::new()),
            gen: 0,
        }
    }
}

pub type Plays = Arc<Vec<games::Play>>;
pub type GamesEntry = (FileStamp, Option<Plays>);
pub type FormulasEntry = (FileStamp, Arc<HashSet<String>>);
pub type GameIndices = Arc<Vec<(usize, Option<String>)>>;

struct ByGameCached {
    reports_gen: u64,
    games_stamp: FileStamp,
    verdicts_hash: [u8; 32],
    indices: GameIndices,
}

struct CachedPage {
    url_key: String,
    sig: [u8; 32],
    gzip_body: Arc<Vec<u8>>,
}

/// Shared review server cache.
#[derive(Default)]
pub struct ReviewCache {
    verdicts: Mutex<Option<VerdictsSnapshot>>,
    suggestions: Mutex<Option<SuggestionsSnapshot>>,
    adult: Mutex<Option<(FileStamp, Arc<Vec<Adult>>)>>,
    rotate: Mutex<Option<(FileStamp, Arc<Vec<Rotate>>)>>,
    games: Mutex<HashMap<String, GamesEntry>>,
    formulas: Mutex<HashMap<String, FormulasEntry>>,
    systems: Mutex<HashMap<String, Arc<Mutex<SystemReportsEntry>>>>,
    by_game_cache: Mutex<HashMap<String, ByGameCached>>,
    page_cache: Mutex<VecDeque<CachedPage>>,
}

fn index_by_sys(lines: &[Verdict]) -> MarksBySys {
    let mut raw: HashMap<String, HashMap<String, Vec<Verdict>>> = HashMap::new();
    for v in lines {
        raw.entry(v.system.clone()).or_default().entry(v.sha1.clone()).or_default().push(v.clone());
    }
    raw.into_iter().map(|(sys, map)| (sys, Arc::new(map))).collect()
}

fn hash_system_map(map: &HashMap<String, Vec<Verdict>>) -> [u8; 32] {
    let mut shas: Vec<&str> = map.keys().map(String::as_str).collect();
    shas.sort_unstable();
    let mut h = Sha256::new();
    for sha in shas {
        h.update(sha.as_bytes());
        h.update([0]);
        for v in &map[sha] {
            for f in [&v.kind, &v.take, &v.verdict, &v.reason, &v.r#ref, &v.day] {
                h.update(f.as_bytes());
                h.update([0]);
            }
            h.update([1]);
        }
        h.update([2]);
    }
    h.finalize().into()
}

fn build_verdicts_snapshot(stamp: FileStamp, lines: Vec<Verdict>) -> VerdictsSnapshot {
    let by_sys = index_by_sys(&lines);
    let sys_hash: HashMap<String, [u8; 32]> = by_sys.iter().map(|(sys, map)| (sys.clone(), hash_system_map(map))).collect();
    VerdictsSnapshot { stamp, lines: Arc::new(lines), by_sys: Arc::new(by_sys), sys_hash: Arc::new(sys_hash) }
}

fn read_verdicts_file(path: &Path) -> Result<Vec<Verdict>, String> {
    if path.is_file() {
        verdicts::read(path)
    } else {
        Ok(Vec::new())
    }
}

fn read_contributed_file(path: &Path) -> verify::Contributed {
    let Some(data) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else {
        return verify::Contributed::default();
    };
    verify::Contributed {
        takes: data.get("takes").and_then(serde_json::Value::as_array).cloned().unwrap_or_default(),
        recipes: data.get("recipes").and_then(serde_json::Value::as_object).cloned().unwrap_or_default(),
    }
}

fn merge_contributed_slim(report: Option<&SlimReport>, extra: &verify::Contributed, system: &str, sha1: &str) -> Option<SlimReport> {
    if extra.takes.is_empty() {
        return report.cloned();
    }
    let mut out = match report.filter(|r| r.ok) {
        Some(r) => r.clone(),
        None => SlimReport { ok: true, system: system.to_string(), sha1: sha1.to_string(), ..SlimReport::default() },
    };
    out.contributed = extra.takes.iter().map(SlimTake::from_value).collect();
    Some(out)
}

fn scan_take_files(work: &Path, system: &str) -> Vec<(PathBuf, FileStamp)> {
    let root = work.join("takes").join(system);
    let Ok(subdirs) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out = Vec::new();
    for sub in subdirs.flatten() {
        let sub_path = sub.path();
        if !sub_path.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(sub_path) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json") {
                let stamp = e.metadata().map(|m| FileStamp::from_metadata(&m)).unwrap_or_default();
                out.push((p, stamp));
            }
        }
    }
    out
}

fn scan_contributed_files(work: &Path, system: &str) -> Vec<(String, PathBuf, FileStamp)> {
    if systems::get(system).is_none() {
        return Vec::new();
    }
    let dir = work.join("contributed").join(system);
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "json") {
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else { continue };
            if verify::is_hex(stem, 40) {
                let stamp = e.metadata().map(|m| FileStamp::from_metadata(&m)).unwrap_or_default();
                out.push((stem.to_string(), p, stamp));
            }
        }
    }
    out
}

impl ReviewCache {
    pub fn verdicts(&self, work: &Path) -> Result<VerdictsSnapshot, String> {
        let path = work.join("verdicts.tsv");
        let stamp = FileStamp::of(&path);
        let mut guard = self.verdicts.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(snap) = guard.as_ref().filter(|s| s.stamp == stamp) {
            return Ok(snap.clone());
        }
        let lines = read_verdicts_file(&path)?;
        let snap = build_verdicts_snapshot(stamp, lines);
        *guard = Some(snap.clone());
        Ok(snap)
    }

    pub fn suggestions(&self, work: &Path) -> Result<SuggestionsSnapshot, String> {
        let path = work.join("suggestions.tsv");
        let stamp = FileStamp::of(&path);
        let mut guard = self.suggestions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(snap) = guard.as_ref().filter(|s| s.stamp == stamp) {
            return Ok(snap.clone());
        }
        let lines = read_verdicts_file(&path)?;
        let by_sys = index_by_sys(&lines);
        let sys_hash: HashMap<String, [u8; 32]> = by_sys.iter().map(|(sys, map)| (sys.clone(), hash_system_map(map))).collect();
        let snap = SuggestionsSnapshot { stamp, by_sys: Arc::new(by_sys), sys_hash: Arc::new(sys_hash) };
        *guard = Some(snap.clone());
        Ok(snap)
    }

    pub fn adult(&self, work: &Path) -> Result<(FileStamp, Arc<Vec<Adult>>), String> {
        let path = work.join("adult.tsv");
        let stamp = FileStamp::of(&path);
        let mut guard = self.adult.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, entries)) = guard.as_ref().filter(|(s, _)| *s == stamp) {
            return Ok((*s, Arc::clone(entries)));
        }
        let entries = Arc::new(adult::read(&path)?);
        *guard = Some((stamp, Arc::clone(&entries)));
        Ok((stamp, entries))
    }

    pub fn rotate(&self, work: &Path) -> Result<(FileStamp, Arc<Vec<Rotate>>), String> {
        let path = work.join("rotate.tsv");
        let stamp = FileStamp::of(&path);
        let mut guard = self.rotate.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, entries)) = guard.as_ref().filter(|(s, _)| *s == stamp) {
            return Ok((*s, Arc::clone(entries)));
        }
        let entries = Arc::new(rotate::read(&path)?);
        *guard = Some((stamp, Arc::clone(&entries)));
        Ok((stamp, entries))
    }

    pub fn games(&self, work: &Path, system: &str) -> Result<GamesEntry, String> {
        let path = games::list_path(work, system);
        let stamp = FileStamp::of(&path);
        let mut guard = self.games.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, plays)) = guard.get(system).filter(|(s, _)| *s == stamp) {
            return Ok((*s, plays.clone()));
        }
        let loaded = games::read_file(work, system)?.map(Arc::new);
        guard.insert(system.to_string(), (stamp, loaded.clone()));
        Ok((stamp, loaded))
    }

    pub fn formulas(&self, work: &Path, system: &str) -> (FileStamp, Arc<HashSet<String>>) {
        let dir = work.join("formulas").join(system);
        let stamp = FileStamp::of(&dir);
        {
            let guard = self.formulas.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((s, set)) = guard.get(system).filter(|(s, _)| *s == stamp) {
                return (*s, Arc::clone(set));
            }
        }
        let mut set = HashSet::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "json") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        if verify::is_hex(stem, 40) {
                            set.insert(stem.to_ascii_lowercase());
                        }
                    }
                }
            }
        }
        let set = Arc::new(set);
        let mut guard = self.formulas.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(system.to_string(), (stamp, Arc::clone(&set)));
        (stamp, set)
    }

    fn system_lock(&self, system: &str) -> Arc<Mutex<SystemReportsEntry>> {
        let mut map = self.systems.lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(map.entry(system.to_string()).or_default())
    }

    /// Incrementally refresh and return one system's sorted `SlimReport`s and generation number.
    pub fn reports(&self, work: &Path, system: &str) -> (Arc<Vec<SlimReport>>, u64) {
        let (reps, _, gen) = self.reports_inner(work, system);
        (reps, gen)
    }

    /// Incrementally refresh and return one system's sorted `SlimReport`s, failed error counts, and generation number.
    pub fn reports_with_failed(&self, work: &Path, system: &str) -> (Arc<Vec<SlimReport>>, Arc<BTreeMap<String, u64>>, u64) {
        self.reports_inner(work, system)
    }

    fn reports_inner(&self, work: &Path, system: &str) -> (Arc<Vec<SlimReport>>, Arc<BTreeMap<String, u64>>, u64) {
        let lock = self.system_lock(system);
        let mut entry = lock.lock().unwrap_or_else(|e| e.into_inner());

        let take_files = scan_take_files(work, system);
        let mut seen_takes: HashSet<&Path> = HashSet::with_capacity(take_files.len());
        let mut to_read: Vec<(PathBuf, FileStamp)> = Vec::new();
        for (p, stamp) in &take_files {
            seen_takes.insert(p.as_path());
            if entry.takes.get(p).is_none_or(|(old, _)| *old != *stamp) {
                to_read.push((p.clone(), *stamp));
            }
        }
        let takes_removed = entry.takes.len() != seen_takes.len();

        let contrib_files = scan_contributed_files(work, system);
        let mut seen_contrib: HashSet<&str> = HashSet::with_capacity(contrib_files.len());
        let mut contrib_to_read: Vec<(String, PathBuf, FileStamp)> = Vec::new();
        for (sha, p, stamp) in &contrib_files {
            seen_contrib.insert(sha.as_str());
            if entry.contributed.get(sha).is_none_or(|(old, _)| *old != *stamp) {
                contrib_to_read.push((sha.clone(), p.clone(), *stamp));
            }
        }
        let contrib_removed = entry.contributed.len() != seen_contrib.len();

        let hashes_stamp = if !contrib_files.is_empty() { Some(FileStamp::of(&work.join("hashes.jsonl"))) } else { None };
        let hashes_changed = entry.hashes_stamp.is_some() && entry.hashes_stamp != hashes_stamp;

        if to_read.is_empty() && !takes_removed && contrib_to_read.is_empty() && !contrib_removed && !hashes_changed && entry.gen > 0 {
            return (Arc::clone(&entry.sorted), Arc::clone(&entry.failed), entry.gen);
        }

        if takes_removed {
            entry.takes.retain(|p, _| seen_takes.contains(p.as_path()));
        }
        if contrib_removed {
            entry.contributed.retain(|sha, _| seen_contrib.contains(sha.as_str()));
        }

        let parse_one = |(p, stamp): &(PathBuf, FileStamp)| {
            let parsed = match sheet::read_slim_report(p) {
                Some(r) if r.ok && (!r.takes.is_empty() || !r.rejects.is_empty()) && !r.system.is_empty() && !r.sha1.is_empty() => {
                    CachedTake::Report(Box::new(r))
                }
                Some(r) if !r.ok && !r.sha1.is_empty() => {
                    CachedTake::Failed(r.error.filter(|e| !e.is_empty()).unwrap_or_else(|| "failed".into()))
                }
                _ => CachedTake::Ignored,
            };
            (p.clone(), *stamp, parsed)
        };
        let loaded: Vec<(PathBuf, FileStamp, CachedTake)> = if to_read.len() >= 16 {
            let hands = std::thread::available_parallelism().map_or(1, usize::from).min(4);
            let share = to_read.len().div_ceil(hands).max(1);
            std::thread::scope(|s| {
                let workers: Vec<_> = to_read.chunks(share).map(|c| s.spawn(move || c.iter().map(parse_one).collect::<Vec<_>>())).collect();
                workers.into_iter().flat_map(|t| t.join().expect("report read worker")).collect()
            })
        } else {
            to_read.iter().map(parse_one).collect()
        };
        for (p, stamp, parsed) in loaded {
            entry.takes.insert(p, (stamp, parsed));
        }

        for (sha, p, stamp) in contrib_to_read {
            entry.contributed.insert(sha, (stamp, read_contributed_file(&p)));
        }

        let mut paths: Vec<&PathBuf> = entry.takes.keys().collect();
        paths.sort();
        let mut out: Vec<SlimReport> = Vec::with_capacity(paths.len());
        let mut at: HashMap<(String, String), usize> = HashMap::with_capacity(paths.len());
        let mut failed: BTreeMap<String, u64> = BTreeMap::new();
        let later = games::later_disks(work, system);
        for p in paths {
            match &entry.takes[p].1 {
                CachedTake::Report(r) => {
                    let key = (r.system.clone(), r.sha1.clone());
                    match at.get(&key) {
                        Some(&i) => out[i] = r.as_ref().clone(),
                        None => {
                            at.insert(key, out.len());
                            out.push(r.as_ref().clone());
                        }
                    }
                }
                // A later disk run on its own isn't a game that failed.
                CachedTake::Failed(_) if p.file_stem().and_then(|s| s.to_str()).is_some_and(|sha1| later.contains(sha1)) => {}
                CachedTake::Failed(err) => {
                    *failed.entry(err.clone()).or_insert(0) += 1;
                }
                CachedTake::Ignored => {}
            }
        }

        let mut hashes: Option<Hashes> = None;
        let mut contrib_keys: Vec<&String> = entry.contributed.keys().collect();
        contrib_keys.sort();
        for sha in contrib_keys {
            let extra = &entry.contributed[sha].1;
            let key = (system.to_string(), sha.clone());
            let have = at.get(&key).map(|&i| &out[i]);
            if have.is_none() && hashes.is_none() {
                hashes = Some(Hashes::new(work));
            }
            let Some(mut r) = merge_contributed_slim(have, extra, system, sha) else { continue };
            if r.name.is_empty() {
                if let Some(h) = &hashes {
                    r.name = h
                        .sha1(sha)
                        .first()
                        .map(|p| Path::new(p).file_name().unwrap_or_default().to_string_lossy().into_owned())
                        .unwrap_or_default();
                }
            }
            match at.get(&key) {
                Some(&i) => out[i] = r,
                None => {
                    at.insert(key, out.len());
                    out.push(r);
                }
            }
        }
        entry.hashes_stamp = if hashes.is_some() { hashes_stamp } else { None };

        out.retain(|r| !later.contains(&r.sha1));
        out.sort_by_cached_key(|r| (r.name.to_lowercase(), r.system.clone(), r.sha1.clone()));
        entry.sorted = Arc::new(out);
        entry.failed = Arc::new(failed);
        entry.gen += 1;
        (Arc::clone(&entry.sorted), Arc::clone(&entry.failed), entry.gen)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn by_game_indices(
        &self,
        system: &str,
        reports: &[SlimReport],
        reports_gen: u64,
        games_stamp: FileStamp,
        plays: Option<&[games::Play]>,
        verdicts_hash: [u8; 32],
        marks: Option<&HashMap<String, Vec<Verdict>>>,
    ) -> GameIndices {
        {
            let guard = self.by_game_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(c) = guard.get(system) {
                if c.reports_gen == reports_gen && c.games_stamp == games_stamp && c.verdicts_hash == verdicts_hash {
                    return Arc::clone(&c.indices);
                }
            }
        }
        let indices = Arc::new(games::one_a_game_indices(reports, plays, marks));
        let mut guard = self.by_game_cache.lock().unwrap_or_else(|e| e.into_inner());
        let replace = guard.get(system).is_none_or(|c| c.reports_gen <= reports_gen);
        if replace {
            guard.insert(system.to_string(), ByGameCached { reports_gen, games_stamp, verdicts_hash, indices: Arc::clone(&indices) });
        }
        indices
    }

    pub fn get_page(&self, url_key: &str, sig: [u8; 32]) -> Option<Arc<Vec<u8>>> {
        let mut guard = self.page_cache.lock().unwrap_or_else(|e| e.into_inner());
        let pos = guard.iter().position(|p| p.url_key == url_key && p.sig == sig)?;
        let entry = guard.remove(pos)?;
        let body = Arc::clone(&entry.gzip_body);
        guard.push_back(entry);
        Some(body)
    }

    pub fn put_page(&self, url_key: String, sig: [u8; 32], gzip_body: Arc<Vec<u8>>) {
        let mut guard = self.page_cache.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|p| p.url_key != url_key);
        guard.push_back(CachedPage { url_key, sig, gzip_body });
        while guard.len() > PAGE_CACHE_MAX {
            guard.pop_front();
        }
    }
}
