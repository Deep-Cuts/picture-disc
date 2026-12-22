//! The front page of `picture-disc review`: which systems are ready to look at, which are being
//! worked on, and which haven't been started (docs/review.md, "The front page").
//!
//! A system's stage and the words beside it come from a file kept by hand, board.toml. How far the
//! review is comes from the work folder each time the page loads, by the review page's own rule for
//! a game that is done (sheet.html, `reviewed`), so a game that gets new pictures counts as left again.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::verdicts::{self, Verdict};
use crate::{cache, games, sheet};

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
}

/// Count the games of `reports` (sheet::reports) by the marks on them.
pub fn count(reports: &[Value], marks: &[Verdict]) -> Count {
    let mut on: BTreeMap<(&str, &str), Vec<&Verdict>> = BTreeMap::new();
    for v in marks {
        on.entry((&v.system, &v.sha1)).or_default().push(v);
    }
    let mut c = Count { games: reports.len() as u64, ..Count::default() };
    for r in reports {
        let of = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("");
        let marks = on.get(&(of("system"), of("sha1"))).map_or(&[][..], Vec::as_slice);
        let kept: BTreeSet<(&str, &str, bool)> = ["takes", "contributed"]
            .iter()
            .filter_map(|k| r.get(*k)?.as_array())
            .flatten()
            .filter_map(|t| Some((t.get("kind")?.as_str()?, t.get("take")?.as_str()?, t.get("how").is_some_and(|h| h == "by hand"))))
            .collect();
        // None fit doesn't cover a picture found by hand afterwards (sheet.html, `byHand`).
        let marked =
            |kind: &str, take: &str, hand: bool| marks.iter().any(|v| v.kind == kind && (v.take == take || (v.take == "*" && !hand)));
        if !kept.iter().all(|&(kind, take, hand)| marked(kind, take, hand)) {
            c.left += 1;
            c.again += u64::from(!marks.is_empty());
        } else if !marks.is_empty() {
            c.reviewed += 1;
            let [title, gameplay] = KINDS.map(|k| marks.iter().any(|v| v.kind == k && (v.verdict == "none" || v.more())));
            c.title += u64::from(title);
            c.gameplay += u64::from(gameplay);
            c.unfinished += u64::from(title || gameplay);
        }
    }
    c
}

/// Zero-allocation equivalent of `count` over cached `SlimReport`s and indexed marks.
pub fn count_slim(reports: &[(&sheet::SlimReport, Option<&str>)], marks_by_sys: &sheet::MarksBySys) -> Count {
    let mut c = Count { games: reports.len() as u64, ..Count::default() };
    for &(r, _) in reports {
        let marks = marks_by_sys.get(&r.system).and_then(|m| m.get(&r.sha1)).map_or(&[][..], Vec::as_slice);
        // None fit doesn't cover a picture found by hand afterwards (sheet.html, `byHand`).
        let marked =
            |kind: &str, take: &str, hand: bool| marks.iter().any(|v| v.kind == kind && (v.take == take || (v.take == "*" && !hand)));
        let all_marked = r.takes.iter().chain(&r.contributed).all(|t| {
            let (Some(kind), Some(take)) = (t.kind.as_deref(), t.take.as_deref()) else { return true };
            let hand = t.how.as_deref() == Some("by hand");
            marked(kind, take, hand)
        });
        if !all_marked {
            c.left += 1;
            c.again += u64::from(!marks.is_empty());
        } else if !marks.is_empty() {
            c.reviewed += 1;
            let [title, gameplay] = KINDS.map(|k| marks.iter().any(|v| v.kind == k && (v.verdict == "none" || v.more())));
            c.title += u64::from(title);
            c.gameplay += u64::from(gameplay);
            c.unfinished += u64::from(title || gameplay);
        }
    }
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

type LoadedSystem = (Arc<Vec<sheet::SlimReport>>, u64, cache::FileStamp, Option<Arc<Vec<games::Play>>>);

fn row_fingerprint(set_stamp: cache::FileStamp, systems: &[(&str, &LoadedSystem)], sys_hash: &HashMap<String, [u8; 32]>) -> [u8; 32] {
    let mut h = Sha256::new();
    set_stamp.update_hash(&mut h);
    for &(sys, (_, gen, games_stamp, _)) in systems {
        h.update(sys.as_bytes());
        h.update([0]);
        h.update(gen.to_le_bytes());
        games_stamp.update_hash(&mut h);
        h.update(sys_hash.get(sys).copied().unwrap_or([0u8; 32]));
        h.update([1]);
    }
    h.finalize().into()
}

/// The front page, from the board file and the work folder, using `cache` so unique systems are
/// refreshed at most once per request with bounded parallelism.
pub fn page_cached(file: &Path, work: &Path, by_game: bool, cache: &cache::ReviewCache, counts: &Counts) -> Result<String, String> {
    let said = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
    let board: Board = toml::from_str(&std::fs::read_to_string(file).map_err(|e| said(&e))?).map_err(|e| said(&e))?;
    let changed = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let v = cache.verdicts(work)?;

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
    let unique_systems: Vec<String> = unique_set.into_iter().collect();
    let loaded_vec: Vec<Result<(String, LoadedSystem), String>> = if unique_systems.len() > 1 {
        let hands = std::thread::available_parallelism().map_or(1, usize::from).min(4).min(unique_systems.len());
        let share = unique_systems.len().div_ceil(hands).max(1);
        std::thread::scope(|s| {
            let workers: Vec<_> = unique_systems
                .chunks(share)
                .map(|chunk| {
                    s.spawn(move || {
                        chunk
                            .iter()
                            .map(|sys| {
                                let (reps, gen) = cache.reports(work, sys);
                                let (gstamp, plays) = if by_game { cache.games(work, sys)? } else { (cache::FileStamp::default(), None) };
                                Ok((sys.clone(), (reps, gen, gstamp, plays)))
                            })
                            .collect::<Vec<Result<_, String>>>()
                    })
                })
                .collect();
            workers.into_iter().flat_map(|t| t.join().unwrap_or_else(|_| vec![Err("counting stopped".into())])).collect()
        })
    } else {
        unique_systems
            .iter()
            .map(|sys| {
                let (reps, gen) = cache.reports(work, sys);
                let (gstamp, plays) = if by_game { cache.games(work, sys)? } else { (cache::FileStamp::default(), None) };
                Ok((sys.clone(), (reps, gen, gstamp, plays)))
            })
            .collect()
    };
    let mut loaded: HashMap<String, LoadedSystem> = HashMap::with_capacity(loaded_vec.len());
    for item in loaded_vec {
        let (sys, data) = item?;
        loaded.insert(sys, data);
    }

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
                    let print = row_fingerprint(*set_stamp, &sys_refs, &v.sys_hash);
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
                            for &(sys, (reps, gen, gstamp, plays)) in &sys_refs {
                                if by_game {
                                    let vhash = v.sys_hash.get(sys).copied().unwrap_or([0u8; 32]);
                                    let marks = v.by_sys.get(sys).map(Arc::as_ref);
                                    let idx =
                                        cache.by_game_indices(sys, reps, *gen, *gstamp, plays.as_deref().map(Vec::as_slice), vhash, marks);
                                    for &(i, _) in idx.iter() {
                                        let r = &reps[i];
                                        pool.insert((r.system.as_str(), r.sha1.as_str()), r);
                                    }
                                } else {
                                    for r in reps.iter() {
                                        pool.insert((r.system.as_str(), r.sha1.as_str()), r);
                                    }
                                }
                            }
                            let filtered: Vec<(&sheet::SlimReport, Option<&str>)> =
                                want.iter().filter_map(|(s, h)| pool.remove(&(s.as_str(), h.as_str())).map(|r| (r, None))).collect();
                            let c = count_slim(&filtered, &v.by_sys);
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
                e.set.as_deref().map(|s| cache::FileStamp::of(&work.join("review").join(format!("{s}.txt")))).unwrap_or_default();
            let print = row_fingerprint(set_stamp, &[(id, data)], &v.sys_hash);
            let key = (id.to_string(), e.set.clone());
            let kept = counts.rows.lock().unwrap_or_else(|e| e.into_inner()).get(&key).filter(|(p, _)| *p == print).map(|(_, c)| c.clone());
            let c = match kept {
                Some(c) => c,
                None => {
                    let (reps, gen, gstamp, plays) = data;
                    let idx_opt = if by_game {
                        let vhash = v.sys_hash.get(id).copied().unwrap_or([0u8; 32]);
                        let marks = v.by_sys.get(id).map(Arc::as_ref);
                        Some(cache.by_game_indices(id, reps, *gen, *gstamp, plays.as_deref().map(Vec::as_slice), vhash, marks))
                    } else {
                        None
                    };
                    let base_list: Vec<&sheet::SlimReport> = match &idx_opt {
                        Some(idx) => idx.iter().map(|&(i, _)| &reps[i]).collect(),
                        None => reps.iter().collect(),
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
                        want.iter().filter_map(|s| by_sha.remove(s.as_str()).map(|r| (r, None))).collect()
                    } else {
                        base_list.into_iter().map(|r| (r, None)).collect()
                    };
                    let c = count_slim(&filtered, &v.by_sys);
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
    let data = json!({"systems": systems, "changed": changed.map(|t| t.as_secs())});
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
        let want = Count { games: 8, reviewed: 4, left: 3, again: 2, title: 2, gameplay: 1, unfinished: 3 };
        assert_eq!(count(&reports, &marks), want);

        let slim: Vec<sheet::SlimReport> = reports.iter().map(|r| serde_json::from_value(r.clone()).expect("slim report")).collect();
        let slim_refs: Vec<(&sheet::SlimReport, Option<&str>)> = slim.iter().map(|r| (r, None)).collect();
        let mut inner: HashMap<String, Vec<Verdict>> = HashMap::new();
        for m in &marks {
            inner.entry(m.sha1.clone()).or_default().push(m.clone());
        }
        let mut by_sys: sheet::MarksBySys = HashMap::new();
        by_sys.insert("gb".into(), Arc::new(inner));
        assert_eq!(count_slim(&slim_refs, &by_sys), want);
    }
}
