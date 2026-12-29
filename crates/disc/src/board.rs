//! The front page of `picture-disc review`: which systems are ready to look at, which are being
//! worked on, and which haven't been started (docs/review.md, "The front page").
//!
//! A system's stage and the words beside it come from a file kept by hand, board.toml. How many games
//! are finished, pending or not marked yet comes from the work folder each time the page loads, by
//! the gallery's own rules (gallery.rs), and each count links to that list in the gallery.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::reasons::Reason;
use crate::verdicts::{self, Verdict};
use crate::{cache, gallery, games, sheet};

const TEMPLATE: &str = include_str!("board.html");
const KINDS: [&str; 2] = ["title", "snap"];

/// Where a system is: its games can be reviewed, are being captured or worked on, or wait their turn.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Ready,
    Working,
    Next,
    Later,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    #[serde(default)]
    pub system: Vec<Entry>,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub stage: Stage,
    /// Its id here: with it the page links to its games and counts them in the work folder.
    pub id: Option<String>,
    #[serde(default)]
    pub note: String,
    /// For one captured in another work folder: its games, and those with a title and gameplay.
    pub games: Option<u64>,
    pub both: Option<u64>,
    /// For one not started: about how many files the library has.
    pub files: Option<u64>,
    /// Optional named subset under `<work>/review/<set>.txt` to show only those games.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
}

/// How far the review of a system is, a game each.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Count {
    pub games: u64,
    /// Marked, with nothing new since.
    pub reviewed: u64,
    /// Still to look at, and how many of those were marked before they got new pictures.
    pub left: u64,
    pub again: u64,
    /// Reviewed, but still without a real title or gameplay.
    pub title: u64,
    pub gameplay: u64,
    pub unfinished: u64,
    /// The gallery's lists: marked with a title and gameplay, marked but short of one, not marked.
    pub finished: u64,
    pub pending: u64,
    pub blocked: u64,
    pub unchecked: u64,
    /// Unified 5-stage pipeline counts (todo + captured, where captured = in_work + blocked + finished,
    /// and finished = unreleased + staged + released).
    pub todo: u64,
    pub in_work: u64,
    pub released: u64,
    pub staged: u64,
    pub unreleased: u64,
    /// Pipeline breakdown of finished, unchecked, formulas, failures, and block reasons.
    pub full: u64,
    pub complete: u64,
    pub partial: u64,
    pub suggested: u64,
    pub suggested_ready: u64,
    pub suggested_short: u64,
    pub raw: u64,
    pub formulas: u64,
    pub finished_formula: u64,
    pub failed: u64,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub failed_by: BTreeMap<String, u64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub reasons: BTreeMap<String, u64>,
}

/// Count the games of `reports` (sheet::reports) by the marks on them.
pub fn count(reports: &[Value], marks: &[Verdict]) -> Count {
    let slim: Vec<sheet::SlimReport> = reports.iter().filter_map(|r| serde_json::from_value(r.clone()).ok()).collect();
    let mut by_sys: HashMap<String, HashMap<String, Vec<Verdict>>> = HashMap::new();
    for v in marks {
        by_sys.entry(v.system.clone()).or_default().entry(v.sha1.clone()).or_default().push(v.clone());
    }
    let by_sys: sheet::MarksBySys = by_sys.into_iter().map(|(k, m)| (k, Arc::new(m))).collect();
    let refs: Vec<(&sheet::SlimReport, Option<&str>)> = slim.iter().map(|r| (r, None)).collect();
    count_slim(&refs, &by_sys, &HashMap::new(), &BTreeSet::new(), &BTreeMap::new(), &HashMap::new())
}

/// The counts over cached `SlimReport`s and indexed marks, a game in the gallery's lists (gallery.rs).
pub fn count_slim(
    reports: &[(&sheet::SlimReport, Option<&str>)],
    marks_by_sys: &sheet::MarksBySys,
    suggestions_by_sys: &sheet::MarksBySys,
    complete: &BTreeSet<(String, String)>,
    reasons: &BTreeMap<(String, String), Reason>,
    formulas: &HashMap<String, Arc<HashSet<String>>>,
) -> Count {
    let mut c = Count { games: reports.len() as u64, ..Count::default() };
    for &(r, _) in reports {
        let marks = marks_by_sys.get(&r.system).and_then(|m| m.get(&r.sha1)).map_or(&[][..], Vec::as_slice);
        let sugg = suggestions_by_sys.get(&r.system).and_then(|m| m.get(&r.sha1)).map_or(&[][..], Vec::as_slice);
        let done = complete.contains(&(r.system.clone(), r.sha1.clone()));
        let has_formula = formulas.get(&r.system).is_some_and(|set| set.contains(&r.sha1));
        if has_formula {
            c.formulas += 1;
        }
        if !gallery::all_marked(r, marks) {
            c.left += 1;
            c.again += u64::from(!marks.is_empty());
        } else if !marks.is_empty() {
            c.reviewed += 1;
            let [title, gameplay] = KINDS.map(|k| marks.iter().any(|v| v.kind == k && (v.verdict == "none" || v.more())));
            let (title, gameplay) = (title && !done, gameplay && !done);
            c.title += u64::from(title);
            c.gameplay += u64::from(gameplay);
            c.unfinished += u64::from(title || gameplay);
        }
        let reason = reasons.get(&(r.system.clone(), r.sha1.clone()));
        match gallery::status(r, marks, done, reason.is_some()) {
            gallery::Status::Finished => {
                c.finished += 1;
                if has_formula {
                    c.finished_formula += 1;
                }
                let p = gallery::picks(r, marks);
                if p.play.len() >= 4 {
                    c.full += 1;
                } else if done {
                    c.complete += 1;
                } else {
                    c.partial += 1;
                }
            }
            gallery::Status::Pending => c.pending += 1,
            gallery::Status::Blocked => {
                c.blocked += 1;
                if let Some(reason) = reason {
                    *c.reasons.entry(reason.code.clone()).or_insert(0) += 1;
                }
            }
            gallery::Status::Unchecked => {
                c.unchecked += 1;
                if !sugg.is_empty() {
                    c.suggested += 1;
                    let p = gallery::picks(r, sugg);
                    if !p.need_title && !p.need_play {
                        c.suggested_ready += 1;
                    } else {
                        c.suggested_short += 1;
                    }
                } else {
                    c.raw += 1;
                }
            }
        }
    }
    c.in_work = c.unchecked + c.pending;
    c.unreleased = c.finished;
    c
}

/// Counts from earlier loads, a board row each, kept with a fingerprint of what they were counted
/// from. The embedded `ReviewCache` avoids re-reading reports, games lists, and verdicts when only
/// one row or one system changed.
#[derive(Default)]
pub struct Counts {
    rows: Mutex<HashMap<Row, ([u8; 32], Count)>>,
    cache: Arc<cache::ReviewCache>,
}

/// A board row's system and set.
type Row = (String, Option<String>);

struct LoadedSystem {
    reports: Arc<Vec<sheet::SlimReport>>,
    failed: Arc<BTreeMap<String, u64>>,
    gen: u64,
    games_stamp: cache::FileStamp,
    plays: Option<Arc<Vec<games::Play>>>,
    formulas_stamp: cache::FileStamp,
    formulas: Arc<HashSet<String>>,
}

fn row_fingerprint(
    stamps: [cache::FileStamp; 3],
    systems: &[(&str, &LoadedSystem)],
    verdict_hash: &HashMap<String, [u8; 32]>,
    sugg_hash: &HashMap<String, [u8; 32]>,
) -> [u8; 32] {
    let mut h = Sha256::new();
    for stamp in stamps {
        stamp.update_hash(&mut h);
    }
    for &(sys, data) in systems {
        h.update(sys.as_bytes());
        h.update([0]);
        h.update(data.gen.to_le_bytes());
        data.games_stamp.update_hash(&mut h);
        data.formulas_stamp.update_hash(&mut h);
        h.update(verdict_hash.get(sys).copied().unwrap_or([0u8; 32]));
        h.update(sugg_hash.get(sys).copied().unwrap_or([0u8; 32]));
        h.update([1]);
    }
    h.finalize().into()
}

/// The front page, from the board file and the work folder, using `cache` so unique systems are
/// refreshed at most once per request with bounded parallelism.
pub fn page_cached(file: &Path, work: &Path, by_game: bool, cache: &cache::ReviewCache, counts: &Counts) -> Result<String, String> {
    page_cached_tab(file, work, by_game, "board", cache, counts)
}

/// The front page opened on `tab` (`"board"` or `"summary"`), using `cache` so unique systems are
/// refreshed at most once per request with bounded parallelism.
pub fn page_cached_tab(
    file: &Path,
    work: &Path,
    by_game: bool,
    tab: &str,
    cache: &cache::ReviewCache,
    counts: &Counts,
) -> Result<String, String> {
    let said = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
    let board: Board = toml::from_str(&std::fs::read_to_string(file).map_err(|e| said(&e))?).map_err(|e| said(&e))?;
    let changed = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let v = cache.verdicts(work)?;
    let s = cache.suggestions(work)?;
    let complete_stamp = cache::FileStamp::of(&work.join("complete.tsv"));
    let complete = crate::complete::set(work);
    let reasons_stamp = cache::FileStamp::of(&work.join("reasons.tsv"));
    let reasons = crate::reasons::by_game(work);

    // Read set files once and collect the unique systems referenced across all board rows.
    let mut all_sets: HashMap<String, (cache::FileStamp, Vec<(String, String)>)> = HashMap::new();
    let mut unique_set: BTreeSet<String> = BTreeSet::new();
    for e in &board.system {
        if e.id.as_deref() == Some("all") {
            let Some(set_name) = e.set.as_deref() else { continue };
            if !all_sets.contains_key(set_name) {
                let set_path = work.join("review").join(format!("{set_name}.txt"));
                let stamp = cache::FileStamp::of(&set_path);
                let want = crate::review::read_set_all(work, set_name)?.unwrap_or_default();
                for (sys, _) in &want {
                    unique_set.insert(sys.clone());
                }
                all_sets.insert(set_name.to_string(), (stamp, want));
            }
        } else if let Some(id) = e.id.as_deref().filter(|id| work.join("takes").join(id).is_dir()) {
            unique_set.insert(id.to_string());
        }
    }

    // Refresh unique systems once with bounded parallelism (at most 4 threads).
    let load_sys = |sys: &String| -> Result<(String, LoadedSystem), String> {
        let (reports, failed, gen) = cache.reports_with_failed(work, sys);
        let (games_stamp, plays) = if by_game { cache.games(work, sys)? } else { (cache::FileStamp::default(), None) };
        let (formulas_stamp, formulas) = cache.formulas(work, sys);
        Ok((sys.clone(), LoadedSystem { reports, failed, gen, games_stamp, plays, formulas_stamp, formulas }))
    };
    let unique_systems: Vec<String> = unique_set.into_iter().collect();
    let loaded_vec: Vec<Result<(String, LoadedSystem), String>> = if unique_systems.len() > 1 {
        let hands = std::thread::available_parallelism().map_or(1, usize::from).min(4).min(unique_systems.len());
        let share = unique_systems.len().div_ceil(hands).max(1);
        std::thread::scope(|sc| {
            let workers: Vec<_> = unique_systems
                .chunks(share)
                .map(|chunk| sc.spawn(move || chunk.iter().map(load_sys).collect::<Vec<Result<_, String>>>()))
                .collect();
            workers.into_iter().flat_map(|t| t.join().unwrap_or_else(|_| vec![Err("counting stopped".into())])).collect()
        })
    } else {
        unique_systems.iter().map(load_sys).collect()
    };
    let mut loaded: HashMap<String, LoadedSystem> = HashMap::with_capacity(loaded_vec.len());
    for item in loaded_vec {
        let (sys, data) = item?;
        loaded.insert(sys, data);
    }
    let formulas_map: HashMap<String, Arc<HashSet<String>>> =
        loaded.iter().map(|(sys, data)| (sys.clone(), Arc::clone(&data.formulas))).collect();

    let mut systems = Vec::with_capacity(board.system.len());
    for e in &board.system {
        let c: Option<Count> = if e.id.as_deref() == Some("all") {
            match e.set.as_deref() {
                None => None,
                Some(set_name) => {
                    let (set_stamp, want) = &all_sets[set_name];
                    let mut sys_in_set: BTreeSet<&str> = BTreeSet::new();
                    for (sys, _) in want {
                        sys_in_set.insert(sys.as_str());
                    }
                    let sys_refs: Vec<(&str, &LoadedSystem)> =
                        sys_in_set.into_iter().filter_map(|sys| Some((sys, loaded.get(sys)?))).collect();
                    let print = row_fingerprint([*set_stamp, complete_stamp, reasons_stamp], &sys_refs, &v.sys_hash, &s.sys_hash);
                    let key = ("all".to_string(), Some(set_name.to_string()));
                    let kept = counts
                        .rows
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&key)
                        .filter(|(p, _)| *p == print)
                        .map(|(_, c)| c.clone());
                    let c = match kept {
                        Some(c) => c,
                        None => {
                            let mut pool: HashMap<(&str, &str), &sheet::SlimReport> = HashMap::new();
                            for &(sys, data) in &sys_refs {
                                if by_game {
                                    let vhash = v.sys_hash.get(sys).copied().unwrap_or([0u8; 32]);
                                    let marks = v.by_sys.get(sys).map(Arc::as_ref);
                                    let idx = cache.by_game_indices(
                                        sys,
                                        &data.reports,
                                        data.gen,
                                        data.games_stamp,
                                        data.plays.as_deref().map(Vec::as_slice),
                                        vhash,
                                        marks,
                                    );
                                    for &(i, _) in idx.iter() {
                                        let r = &data.reports[i];
                                        pool.insert((r.system.as_str(), r.sha1.as_str()), r);
                                    }
                                } else {
                                    for r in data.reports.iter() {
                                        pool.insert((r.system.as_str(), r.sha1.as_str()), r);
                                    }
                                }
                            }
                            let filtered: Vec<(&sheet::SlimReport, Option<&str>)> =
                                want.iter().filter_map(|(sys, h)| pool.remove(&(sys.as_str(), h.as_str())).map(|r| (r, None))).collect();
                            let c = count_slim(&filtered, &v.by_sys, &s.by_sys, &complete, &reasons, &formulas_map);
                            counts.rows.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (print, c.clone()));
                            c
                        }
                    };
                    Some(c)
                }
            }
        } else if let Some(id) = e.id.as_deref().filter(|id| work.join("takes").join(id).is_dir()) {
            let data = &loaded[id];
            let set_stamp =
                e.set.as_deref().map(|st| cache::FileStamp::of(&work.join("review").join(format!("{st}.txt")))).unwrap_or_default();
            let print = row_fingerprint([set_stamp, complete_stamp, reasons_stamp], &[(id, data)], &v.sys_hash, &s.sys_hash);
            let key = (id.to_string(), e.set.clone());
            let kept = counts.rows.lock().unwrap_or_else(|e| e.into_inner()).get(&key).filter(|(p, _)| *p == print).map(|(_, c)| c.clone());
            let c = match kept {
                Some(c) => c,
                None => {
                    let idx_opt = if by_game {
                        let vhash = v.sys_hash.get(id).copied().unwrap_or([0u8; 32]);
                        let marks = v.by_sys.get(id).map(Arc::as_ref);
                        Some(cache.by_game_indices(
                            id,
                            &data.reports,
                            data.gen,
                            data.games_stamp,
                            data.plays.as_deref().map(Vec::as_slice),
                            vhash,
                            marks,
                        ))
                    } else {
                        None
                    };
                    let base_list: Vec<&sheet::SlimReport> = match &idx_opt {
                        Some(idx) => idx.iter().map(|&(i, _)| &data.reports[i]).collect(),
                        None => data.reports.iter().collect(),
                    };
                    let filtered: Vec<(&sheet::SlimReport, Option<&str>)> = if let Some(set_name) = e.set.as_deref() {
                        let want = crate::review::read_set(work, id, set_name)?.unwrap_or_default();
                        let want_set: HashSet<&str> = want.iter().map(String::as_str).collect();
                        let mut by_sha: HashMap<&str, &sheet::SlimReport> = HashMap::with_capacity(base_list.len());
                        for r in base_list {
                            let sha = r.sha1.as_str();
                            if want_set.contains(sha) {
                                by_sha.insert(sha, r);
                            }
                        }
                        want.iter().filter_map(|st| by_sha.remove(st.as_str()).map(|r| (r, None))).collect()
                    } else {
                        base_list.into_iter().map(|r| (r, None)).collect()
                    };
                    let mut c = count_slim(&filtered, &v.by_sys, &s.by_sys, &complete, &reasons, &formulas_map);
                    if e.set.is_none() {
                        c.failed = data.failed.values().sum();
                        c.failed_by = (*data.failed).clone();
                    }
                    counts.rows.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (print, c.clone()));
                    c
                }
            };
            Some(c)
        } else {
            None
        };
        let mut val = serde_json::to_value(e).map_err(|e| e.to_string())?;
        val["count"] = serde_json::to_value(c).map_err(|e| e.to_string())?;
        systems.push(val);
    }
    let (_, adult) = cache.adult(work)?;
    let reason_labels: BTreeMap<&str, &str> = crate::reasons::CODES.iter().copied().collect();
    let data = json!({
        "tab": tab,
        "systems": systems,
        "changed": changed.map(|t| t.as_secs()),
        "adult": adult.len(),
        "reason_labels": reason_labels,
    });
    Ok(TEMPLATE.replace("__DATA__", &data.to_string().replace("</", "<\\/")))
}

/// The front page, from the board file and the work folder.
pub fn page(file: &Path, work: &Path, by_game: bool, _marks: &[Verdict], counts: &Counts) -> Result<String, String> {
    page_cached(file, work, by_game, &counts.cache, counts)
}

/// The marks so far in a work folder.
pub fn marks(work: &Path) -> Result<Vec<Verdict>, String> {
    let path: PathBuf = work.join("verdicts.tsv");
    if path.is_file() {
        verdicts::read(&path)
    } else {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_counts_as_the_review_page_counts_it() {
        let game = |sha1: &str, takes: &[(&str, &str)]| {
            let takes: Vec<Value> = takes.iter().map(|(k, t)| json!({"kind": k, "take": t, "rank": 1})).collect();
            json!({"system": "gb", "sha1": sha1, "takes": takes, "rejects": [{"kind": "snap", "take": "r"}]})
        };
        let both = [("title", "t"), ("snap", "s")];
        let mut found = game("found", &both);
        found["takes"][0]["how"] = "by hand".into();
        let mut refused = found.clone();
        refused["sha1"] = "refused".into();
        let reports = [
            game("new", &both),
            game("done", &both),
            game("more", &both),
            game("none", &both),
            game("again", &both),
            game("bare", &[]),
            found,
            refused,
        ];
        let mark = |sha1: &str, kind: &str, take: &str, verdict: &str, r: &str| Verdict {
            system: "gb".into(),
            sha1: sha1.into(),
            kind: kind.into(),
            take: take.into(),
            verdict: verdict.into(),
            reason: String::new(),
            r#ref: r.into(),
            day: "2026-12-19".into(),
        };
        let marks = [
            mark("done", "title", "t", "best", ""),
            mark("done", "snap", "s", "bad", ""),
            mark("done", "snap", "r", "best", ""),
            mark("more", "title", "t", "best", ""),
            mark("more", "snap", "s", "best", "more"),
            mark("none", "title", "*", "none", ""),
            mark("none", "snap", "s", "best", ""),
            mark("found", "title", "*", "none", ""),
            mark("found", "snap", "s", "best", ""),
            mark("refused", "title", "*", "none", ""),
            mark("refused", "title", "t", "bad", ""),
            mark("refused", "snap", "s", "best", ""),
            mark("again", "title", "t", "best", ""),
            mark("again", "snap", "old", "best", ""),
        ];
        // "bare" has nothing to mark and no marks: neither left nor reviewed, but unchecked.
        let want = Count {
            games: 8,
            reviewed: 4,
            left: 3,
            again: 2,
            title: 2,
            gameplay: 1,
            unfinished: 3,
            finished: 1,
            pending: 3,
            blocked: 0,
            unchecked: 4,
            in_work: 7,
            unreleased: 1,
            partial: 1,
            raw: 4,
            ..Count::default()
        };
        assert_eq!(count(&reports, &marks), want);

        let slim: Vec<sheet::SlimReport> = reports.iter().map(|r| serde_json::from_value(r.clone()).expect("slim report")).collect();
        let slim_refs: Vec<(&sheet::SlimReport, Option<&str>)> = slim.iter().map(|r| (r, None)).collect();
        let mut inner: HashMap<String, Vec<Verdict>> = HashMap::new();
        for m in &marks {
            inner.entry(m.sha1.clone()).or_default().push(m.clone());
        }
        let mut by_sys: sheet::MarksBySys = HashMap::new();
        by_sys.insert("gb".into(), Arc::new(inner));
        assert_eq!(count_slim(&slim_refs, &by_sys, &HashMap::new(), &BTreeSet::new(), &BTreeMap::new(), &HashMap::new()), want);
    }

    #[test]
    fn count_slim_breaks_down_finished_unchecked_reasons_and_formulas() {
        let game = |sha1: &str, takes: &[(&str, &str)]| {
            let takes: Vec<sheet::SlimTake> = takes
                .iter()
                .enumerate()
                .map(|(i, (k, t))| sheet::SlimTake {
                    kind: Some((*k).into()),
                    take: Some((*t).into()),
                    rank: Some(i as i64 + 1),
                    ..sheet::SlimTake::default()
                })
                .collect();
            sheet::SlimReport { ok: true, system: "gb".into(), sha1: sha1.into(), takes, ..sheet::SlimReport::default() }
        };
        let mark = |sha1: &str, kind: &str, take: &str, verdict: &str, r: &str| Verdict {
            system: "gb".into(),
            sha1: sha1.into(),
            kind: kind.into(),
            take: take.into(),
            verdict: verdict.into(),
            reason: String::new(),
            r#ref: r.into(),
            day: "2026-12-28".into(),
        };
        let reports = [
            game("full", &[("title", "t"), ("snap", "s1"), ("snap", "s2"), ("snap", "s3"), ("snap", "s4")]),
            game("comp", &[("title", "t"), ("snap", "s1")]),
            game("part", &[("title", "t"), ("snap", "s1")]),
            game("pend", &[("title", "t"), ("snap", "s1")]),
            game("blk1", &[("title", "t"), ("snap", "s1")]),
            game("sred", &[("title", "t"), ("snap", "s1")]),
            game("ssht", &[("title", "t"), ("snap", "s1")]),
            game("raw1", &[("title", "t"), ("snap", "s1")]),
        ];
        let mut marks_inner: HashMap<String, Vec<Verdict>> = HashMap::new();
        for (sha, lines) in [
            (
                "full",
                vec![
                    mark("full", "title", "t", "best", ""),
                    mark("full", "snap", "s1", "best", ""),
                    mark("full", "snap", "s2", "ok", "@2"),
                    mark("full", "snap", "s3", "ok", "@3"),
                    mark("full", "snap", "s4", "ok", "@4"),
                ],
            ),
            ("comp", vec![mark("comp", "title", "t", "best", ""), mark("comp", "snap", "s1", "best", "more")]),
            ("part", vec![mark("part", "title", "t", "best", ""), mark("part", "snap", "s1", "best", "")]),
            ("pend", vec![mark("pend", "title", "t", "best", ""), mark("pend", "snap", "*", "none", "")]),
            ("blk1", vec![mark("blk1", "title", "t", "best", ""), mark("blk1", "snap", "*", "none", "")]),
        ] {
            marks_inner.insert(sha.into(), lines);
        }
        let mut sugg_inner: HashMap<String, Vec<Verdict>> = HashMap::new();
        sugg_inner.insert("sred".into(), vec![mark("sred", "title", "t", "best", ""), mark("sred", "snap", "s1", "best", "")]);
        sugg_inner.insert("ssht".into(), vec![mark("ssht", "title", "t", "best", ""), mark("ssht", "snap", "s1", "best", "more")]);

        let mut marks_by_sys = HashMap::new();
        marks_by_sys.insert("gb".into(), Arc::new(marks_inner));
        let mut sugg_by_sys = HashMap::new();
        sugg_by_sys.insert("gb".into(), Arc::new(sugg_inner));
        let complete = BTreeSet::from([("gb".into(), "comp".into())]);
        let mut reasons = BTreeMap::new();
        reasons.insert(
            ("gb".into(), "blk1".into()),
            Reason { system: "gb".into(), sha1: "blk1".into(), code: "broken".into(), why: "crashes".into(), day: "2026-12-28".into() },
        );
        let mut formulas_map = HashMap::new();
        formulas_map.insert("gb".into(), Arc::new(HashSet::from(["full".into(), "comp".into(), "raw1".into()])));
        let refs: Vec<(&sheet::SlimReport, Option<&str>)> = reports.iter().map(|r| (r, None)).collect();
        let got = count_slim(&refs, &marks_by_sys, &sugg_by_sys, &complete, &reasons, &formulas_map);

        assert_eq!(got.games, 8);
        assert_eq!(got.finished, 3);
        assert_eq!((got.full, got.complete, got.partial), (1, 1, 1));
        assert_eq!(got.pending, 1);
        assert_eq!(got.blocked, 1);
        assert_eq!(got.reasons.get("broken"), Some(&1));
        assert_eq!(got.unchecked, 3);
        assert_eq!((got.suggested, got.suggested_ready, got.suggested_short, got.raw), (2, 1, 1, 1));
        assert_eq!((got.formulas, got.finished_formula), (3, 2));
        // Conservation invariants.
        assert_eq!(got.full + got.complete + got.partial, got.finished);
        assert_eq!(got.suggested_ready + got.suggested_short, got.suggested);
        assert_eq!(got.suggested + got.raw, got.unchecked);
        assert_eq!(got.finished + got.pending + got.blocked + got.unchecked, got.games);
        assert_eq!(got.reasons.values().sum::<u64>(), got.blocked);
    }
}
