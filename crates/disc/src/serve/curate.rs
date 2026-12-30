//! Overview, Summary, Review list/detail, and atomic curation endpoints.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::adult;
use crate::batch;
use crate::board::{self, Count};
use crate::cache::{self, ReviewCache};
use crate::complete;
use crate::exclude;
use crate::gallery;
use crate::games;
use crate::library;
use crate::publish;
use crate::reasons;
use crate::review;
use crate::rotate;
use crate::serve::jobs;
use crate::serve::sibling::MastersSnapshot;
use crate::sheet::{self, SlimReport, SlimTake};
use crate::systems;
use crate::takes;
use crate::verdicts::{self, Verdict};
use crate::verify;

pub fn known_system(id: &str) -> bool {
    systems::get(id).is_some()
}

pub fn is_sha1(s: &str) -> bool {
    verify::is_hex(s, 40)
}

fn valid_set_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn system_todo(
    work: &Path,
    sys_id: &str,
    reports: &[SlimReport],
    plays: Option<&[games::Play]>,
    hashes_by_sys: &HashMap<String, Vec<(String, String)>>,
    excluded: &BTreeSet<String>,
    by_game: bool,
) -> u64 {
    let mut have_sha1s: HashSet<String> = reports.iter().map(|r| r.sha1.to_ascii_lowercase()).collect();
    have_sha1s.extend(jobs::report_sha1s_on_disk(work, sys_id));
    if let Some(plays) = plays {
        let mut game_seen: HashSet<&str> = HashSet::new();
        let mut game_done: HashSet<&str> = HashSet::new();
        for p in plays.iter().filter(|p| p.known) {
            if p.sha1s.iter().any(|h| excluded.contains(h)) {
                continue;
            }
            game_seen.insert(p.game.as_str());
            if p.sha1s.iter().any(|h| have_sha1s.contains(h)) {
                game_done.insert(p.game.as_str());
            }
        }
        return game_seen.difference(&game_done).count() as u64;
    }
    let Some(entries) = hashes_by_sys.get(sys_id) else {
        return 0;
    };
    let later: HashSet<String> = if games::on_discs(sys_id) {
        games::later_discs(entries.iter().filter(|(h, _)| !excluded.contains(h)).map(|(h, p)| {
            let fname = Path::new(p).file_name().and_then(|x| x.to_str()).unwrap_or(p.as_str());
            (h.clone(), games::disc_folder(p), fname)
        }))
        .into_iter()
        .collect()
    } else {
        HashSet::new()
    };
    // With no list, batch takes a folder for a game (games.rs), so a folder with a report is done.
    let game_of = |path: &str| -> String {
        match path.split_once("/library/").and_then(|(_, rest)| rest.split_once('/')) {
            Some((_, inside)) if by_game => inside.split('/').next().unwrap_or(inside).to_string(),
            _ => path.to_string(),
        }
    };
    let done: HashSet<String> = entries.iter().filter(|(sha, _)| have_sha1s.contains(sha)).map(|(_, path)| game_of(path)).collect();
    let mut todo = HashSet::new();
    for (sha, path) in entries {
        if excluded.contains(sha) || later.contains(sha) || have_sha1s.contains(sha) {
            continue;
        }
        if library::side_of(path).is_some_and(|(_, side)| side > 1) {
            continue;
        }
        let game = game_of(path);
        if !by_game || !done.contains(&game) {
            todo.insert(if by_game { game } else { sha.clone() });
        }
    }
    todo.len() as u64
}

/// Discovered systems in `<work>/takes/` merged with systems listed in `board.toml`.
pub fn overview_json(
    work: &Path,
    board_file: Option<&Path>,
    by_game: bool,
    cache: &ReviewCache,
    masters: Option<&MastersSnapshot>,
    hashes_by_sys: &HashMap<String, Vec<(String, String)>>,
) -> Result<Value, String> {
    let v = cache.verdicts(work)?;
    let s = cache.suggestions(work)?;
    let (_, adult_list) = cache.adult(work)?;
    let complete_set = complete::set(work);
    let reasons_map = reasons::by_game(work);
    let excluded = exclude::set(work);

    // Optional board.toml metadata (stages, notes, review sets).
    let board_entries: Vec<board::Entry> = match board_file.filter(|p| p.is_file()) {
        Some(p) => {
            let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
            let b: board::Board = toml::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))?;
            b.system
        }
        None => Vec::new(),
    };
    let mut board_by_sys: HashMap<String, &board::Entry> = HashMap::new();
    for e in &board_entries {
        if let Some(id) = e.id.as_deref() {
            if id != "all" && e.set.is_none() {
                board_by_sys.entry(id.to_string()).or_insert(e);
            }
        }
    }

    // Enumerate every system present under <work>/takes/ plus board-listed ones.
    let mut sys_ids: BTreeSet<String> = BTreeSet::new();
    if let Ok(rd) = std::fs::read_dir(work.join("takes")) {
        for entry in rd.flatten() {
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    if known_system(name) {
                        sys_ids.insert(name.to_string());
                    }
                }
            }
        }
    }
    for e in &board_entries {
        if let Some(id) = e.id.as_deref() {
            if known_system(id) {
                sys_ids.insert(id.to_string());
            }
        }
    }

    let mut systems_out = Vec::new();
    let mut totals = Count::default();
    let mut formulas_total = 0u64;
    let mut failed_total = 0u64;
    let mut scripts_total = 0u64;

    for sys_id in &sys_ids {
        let Some(sys_def) = systems::get(sys_id) else { continue };
        let (reports, failed, gen) = cache.reports_with_failed(work, sys_id);
        let (games_stamp, plays) = if by_game { cache.games(work, sys_id)? } else { (cache::FileStamp::default(), None) };
        let (_, formulas) = cache.formulas(work, sys_id);
        let vhash = v.sys_hash.get(sys_id).copied().unwrap_or([0u8; 32]);
        let marks = v.by_sys.get(sys_id).map(Arc::as_ref);
        let idx_opt = if by_game {
            Some(cache.by_game_indices(sys_id, &reports, gen, games_stamp, plays.as_deref().map(Vec::as_slice), vhash, marks))
        } else {
            None
        };
        let picked: Vec<(&SlimReport, Option<&str>)> = match &idx_opt {
            Some(idx) => idx.iter().map(|&(i, ref n)| (&reports[i], n.as_deref())).collect(),
            None => reports.iter().map(|r| (r, None)).collect(),
        };
        let mut fmap = HashMap::new();
        fmap.insert(sys_id.clone(), Arc::clone(&formulas));
        let mut c = board::count_slim(&picked, &v.by_sys, &s.by_sys, &complete_set, &reasons_map, &fmap);
        c.failed = failed.values().sum();
        c.failed_by = (*failed).clone();
        c.todo = system_todo(work, sys_id, &reports, plays.as_deref().map(Vec::as_slice), hashes_by_sys, &excluded, by_game);
        if let Some(ms) = masters.filter(|m| m.configured) {
            c.released = 0;
            c.staged = 0;
            c.unreleased = 0;
            for &(r, _) in &picked {
                let key = (r.system.clone(), r.sha1.clone());
                let mine = of_marks(&v.by_sys, r);
                if gallery::status(r, mine, complete_set.contains(&key), reasons_map.contains_key(&key)) == gallery::Status::Finished {
                    match ms.release_state(&r.system, &r.sha1) {
                        "released" => c.released += 1,
                        "staged" => c.staged += 1,
                        _ => c.unreleased += 1,
                    }
                }
            }
        }

        let new_picks = count_new_picks(&picked, &v.by_sys, &s.by_sys);
        let scripts_count = count_dir_json(&work.join("scripts").join(sys_id));
        scripts_total += scripts_count;

        totals.games += c.games;
        totals.finished += c.finished;
        totals.pending += c.pending;
        totals.blocked += c.blocked;
        totals.unchecked += c.unchecked;
        totals.todo += c.todo;
        totals.in_work += c.in_work;
        totals.released += c.released;
        totals.staged += c.staged;
        totals.unreleased += c.unreleased;
        totals.full += c.full;
        totals.complete += c.complete;
        totals.partial += c.partial;
        totals.suggested += c.suggested;
        totals.suggested_ready += c.suggested_ready;
        totals.suggested_short += c.suggested_short;
        totals.raw += c.raw;
        totals.formulas += c.formulas;
        totals.finished_formula += c.finished_formula;
        totals.failed += c.failed;
        for (k, n) in &c.reasons {
            *totals.reasons.entry(k.clone()).or_insert(0) += *n;
        }
        for (k, n) in &c.failed_by {
            *totals.failed_by.entry(k.clone()).or_insert(0) += *n;
        }
        formulas_total += formulas.len() as u64;
        failed_total += c.failed;

        let be = board_by_sys.get(sys_id);
        let stage = be.map(|e| e.stage).unwrap_or_else(|| infer_stage(&c));
        let note = be.map(|e| e.note.as_str()).unwrap_or("");
        systems_out.push(json!({
            "id": sys_id,
            "name": sys_def.name,
            "liner_notes_id": systems::liner_notes_id(sys_id),
            "core": sys_def.core,
            "stage": stage,
            "note": note,
            "count": c,
            "new_picks": new_picks,
            "scripts": scripts_count,
            "formulas_files": formulas.len(),
        }));
    }

    // Named review sets from board.toml and <work>/review/*.txt.
    let sets = review_sets(work, &board_entries)?;

    // Later / unstarted systems declared in board.toml (including ids not registered in this binary yet).
    let unstarted_entries: Vec<&board::Entry> =
        board_entries.iter().filter(|e| e.set.is_none() && e.id.as_deref().is_none_or(|id| id != "all" && !known_system(id))).collect();
    let unstarted_todo: u64 = unstarted_entries.iter().map(|e| e.files.unwrap_or(0)).sum();
    totals.todo += unstarted_todo;
    let unstarted: Vec<Value> = unstarted_entries
        .into_iter()
        .map(|e| json!({ "name": e.name, "id": e.id, "stage": e.stage, "note": e.note, "files": e.files }))
        .collect();

    let reason_labels: BTreeMap<&str, &str> = reasons::CODES.iter().copied().collect();
    let masters_summary = masters.map_or_else(|| json!({ "configured": false }), MastersSnapshot::summary_json);

    Ok(json!({
        "systems": systems_out,
        "unstarted": unstarted,
        "unstarted_todo": unstarted_todo,
        "sets": sets,
        "totals": totals,
        "adult": adult_list.len(),
        "formulas_total": formulas_total,
        "failed_total": failed_total,
        "scripts_total": scripts_total,
        "excluded_builtin": excluded.len(),
        "reason_labels": reason_labels,
        "masters": masters_summary,
    }))
}

fn infer_stage(c: &Count) -> board::Stage {
    if c.games == 0 {
        board::Stage::Later
    } else if c.unchecked == 0 && c.pending == 0 {
        board::Stage::Ready
    } else if c.finished > 0 || c.suggested > 0 {
        board::Stage::Working
    } else {
        board::Stage::Next
    }
}

fn count_dir_json(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).count() as u64
}

/// Count finished games not yet present in `masters` (released or staged), matching overview totals.
pub fn unreleased_games_count(work: &Path, by_game: bool, cache: &ReviewCache, masters: &MastersSnapshot) -> u64 {
    if !masters.configured {
        return 0;
    }
    let Ok(v) = cache.verdicts(work) else { return 0 };
    let complete_set = complete::set(work);
    let reasons_map = reasons::by_game(work);
    let mut n = 0u64;
    let Ok(rd) = std::fs::read_dir(work.join("takes")) else { return 0 };
    for entry in rd.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let Some(sys_id) = entry.file_name().to_str().map(String::from) else { continue };
        if !known_system(&sys_id) {
            continue;
        }
        let (reports, gen) = cache.reports(work, &sys_id);
        let (games_stamp, plays) = if by_game {
            cache.games(work, &sys_id).unwrap_or((cache::FileStamp::default(), None))
        } else {
            (cache::FileStamp::default(), None)
        };
        let vhash = v.sys_hash.get(&sys_id).copied().unwrap_or([0u8; 32]);
        let marks = v.by_sys.get(&sys_id).map(Arc::as_ref);
        let idx_opt = if by_game {
            Some(cache.by_game_indices(&sys_id, &reports, gen, games_stamp, plays.as_deref().map(Vec::as_slice), vhash, marks))
        } else {
            None
        };
        let picked: Vec<&SlimReport> = match &idx_opt {
            Some(idx) => idx.iter().map(|&(i, _)| &reports[i]).collect(),
            None => reports.iter().collect(),
        };
        for r in picked {
            let key = (r.system.clone(), r.sha1.clone());
            let mine = of_marks(&v.by_sys, r);
            if gallery::status(r, mine, complete_set.contains(&key), reasons_map.contains_key(&key)) == gallery::Status::Finished
                && masters.release_state(&r.system, &r.sha1) == "none"
            {
                n += 1;
            }
        }
    }
    n
}

fn has_new_picks(r: &SlimReport, mine: &[Verdict], suggested: &[Verdict]) -> bool {
    !mine.is_empty() && !gallery::all_marked(r, mine) && verdicts::blend_new_picks(mine, suggested).is_some()
}

fn count_new_picks(picked: &[(&SlimReport, Option<&str>)], marks: &sheet::MarksBySys, suggs: &sheet::MarksBySys) -> u64 {
    let mut n = 0u64;
    for &(r, _) in picked {
        if exclude::built_in(&r.sha1) {
            continue;
        }
        let mine = marks.get(&r.system).and_then(|m| m.get(&r.sha1)).map_or(&[][..], Vec::as_slice);
        let sg = suggs.get(&r.system).and_then(|m| m.get(&r.sha1)).map_or(&[][..], Vec::as_slice);
        if has_new_picks(r, mine, sg) {
            n += 1;
        }
    }
    n
}

pub fn review_sets(work: &Path, board_entries: &[board::Entry]) -> Result<Vec<Value>, String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for e in board_entries {
        if let Some(set_name) = e.set.as_deref() {
            let id = e.id.as_deref().unwrap_or("all");
            if seen.insert((id.to_string(), set_name.to_string())) {
                let count = if id == "all" {
                    review::read_set_all(work, set_name)?.map_or(0, |v| v.len())
                } else {
                    review::read_set(work, id, set_name)?.map_or(0, |v| v.len())
                };
                out.push(json!({
                    "name": e.name,
                    "id": id,
                    "set": set_name,
                    "stage": e.stage,
                    "note": e.note,
                    "count": count,
                }));
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(work.join("review")) {
        let mut extra = Vec::new();
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|x| x == "txt") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if valid_set_name(stem) && !seen.iter().any(|(_, s)| s == stem) {
                        extra.push(stem.to_string());
                    }
                }
            }
        }
        extra.sort();
        for stem in extra {
            let count = review::read_set_all(work, &stem)?.map_or(0, |v| v.len());
            out.push(json!({
                "name": stem,
                "id": "all",
                "set": stem,
                "stage": "ready",
                "note": "",
                "count": count,
            }));
        }
    }
    Ok(out)
}

fn of_marks<'a>(map: &'a sheet::MarksBySys, r: &SlimReport) -> &'a [Verdict] {
    map.get(&r.system).and_then(|m| m.get(&r.sha1)).map_or(&[][..], Vec::as_slice)
}

fn verdict_json(v: &Verdict) -> Value {
    json!({
        "system": v.system,
        "sha1": v.sha1,
        "kind": v.kind,
        "take": v.take,
        "verdict": v.verdict,
        "reason": v.reason,
        "ref": v.r#ref,
        "day": v.day,
    })
}

fn take_json(t: &SlimTake, rejected: bool) -> Value {
    let mut o = json!({
        "kind": t.kind,
        "take": t.take,
        "frame": t.frame,
        "rank": t.rank,
        "line": t.line,
        "how": t.how,
        "by": t.by,
        "source": t.source,
        "score": t.score,
    });
    if rejected {
        o["reason"] = json!(t.reason);
        o["reasons"] = json!(t.reasons);
    }
    o
}

/// Filterable, paginated review list payload for `/api/review/:system` (also accepts `all` and `adult`).
pub fn review_list(
    work: &Path,
    target: &str,
    by_game: bool,
    cache: &ReviewCache,
    masters: Option<&MastersSnapshot>,
    params: &HashMap<String, String>,
) -> Result<Value, (u16, String)> {
    let v = cache.verdicts(work).map_err(|e| (500, e))?;
    let s = cache.suggestions(work).map_err(|e| (500, e))?;
    let (_, adult_list) = cache.adult(work).map_err(|e| (500, e))?;
    let (_, rotate_list) = cache.rotate(work).map_err(|e| (500, e))?;
    let complete_list = complete::read(work).unwrap_or_default();
    let complete_map: HashMap<(String, String), String> = complete_list.into_iter().map(|c| ((c.system, c.sha1), c.why)).collect();
    let reasons_map = reasons::by_game(work);
    let adult_set: HashSet<(String, String)> = adult_list.iter().map(adult::Adult::key).collect();
    let rotate_map: HashMap<(String, String), u16> = rotate_list.iter().map(|r| (r.key(), r.degrees)).collect();
    let excluded = exclude::set(work);

    let set_name = params.get("set").map(String::as_str).filter(|x| !x.is_empty());
    let only_csv = params.get("only").map(String::as_str).filter(|x| !x.is_empty());
    let list_filter = params.get("list").map_or("all", String::as_str);
    let q = params.get("q").map(|x| x.trim().to_ascii_lowercase()).unwrap_or_default();
    let offset = params.get("offset").and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
    let limit = params.get("limit").and_then(|x| x.parse::<usize>().ok()).unwrap_or(200).clamp(1, 2000);

    struct LoadedSystem {
        id: String,
        reps: Arc<Vec<SlimReport>>,
        gen: u64,
        games_stamp: cache::FileStamp,
        plays: Option<cache::Plays>,
    }

    // Load candidate reports for target (`<system>`, `all`, or `adult`).
    let mut loaded: Vec<LoadedSystem> = Vec::new();
    let mut set_pairs: Option<Vec<(String, String)>> = None;
    let mut set_shas: Option<Vec<String>> = None;

    if target == "all" {
        let Some(name) = set_name else {
            return Err((400, "Missing set parameter for all-systems view.".into()));
        };
        let want = review::read_set_all(work, name).map_err(|e| (500, e))?;
        let Some(want) = want else {
            return Err((404, "No such review set.".into()));
        };
        let syss: BTreeSet<String> = want.iter().map(|(sy, _)| sy.clone()).collect();
        for sy in syss {
            let (reps, gen) = cache.reports(work, &sy);
            let (games_stamp, plays) =
                if by_game { cache.games(work, &sy).map_err(|e| (500, e))? } else { (cache::FileStamp::default(), None) };
            loaded.push(LoadedSystem { id: sy, reps, gen, games_stamp, plays });
        }
        set_pairs = Some(want);
    } else if target == "adult" {
        let syss: BTreeSet<String> = adult_set.iter().map(|(sy, _)| sy.clone()).filter(|sy| known_system(sy)).collect();
        for sy in syss {
            let (reps, gen) = cache.reports(work, &sy);
            let (games_stamp, plays) =
                if by_game { cache.games(work, &sy).map_err(|e| (500, e))? } else { (cache::FileStamp::default(), None) };
            loaded.push(LoadedSystem { id: sy, reps, gen, games_stamp, plays });
        }
    } else if known_system(target) {
        if let Some(name) = set_name {
            let want = review::read_set(work, target, name).map_err(|e| (500, e))?;
            let Some(want) = want else {
                return Err((404, "No such review set.".into()));
            };
            set_shas = Some(want);
        } else if let Some(csv) = only_csv {
            let mut want = Vec::new();
            for item in csv.split(',').map(str::trim) {
                if is_sha1(item) {
                    want.push(item.to_ascii_lowercase());
                }
            }
            if want.is_empty() {
                return Err((400, "No valid sha1s in only.".into()));
            }
            set_shas = Some(want);
        }
        let (reps, gen) = cache.reports(work, target);
        let (games_stamp, plays) =
            if by_game { cache.games(work, target).map_err(|e| (500, e))? } else { (cache::FileStamp::default(), None) };
        loaded.push(LoadedSystem { id: target.to_string(), reps, gen, games_stamp, plays });
    } else {
        return Err((404, format!("Unknown system: {target}")));
    }

    // Collect (report, optional game display name) tuples.
    let mut idxs: Vec<Option<cache::GameIndices>> = vec![None; loaded.len()];
    let mut pool: Vec<(&SlimReport, Option<&str>)> = Vec::new();
    for (ls, slot) in loaded.iter().zip(idxs.iter_mut()) {
        if target == "adult" {
            for r in ls.reps.iter() {
                if adult_set.contains(&(r.system.clone(), r.sha1.clone())) {
                    pool.push((r, None));
                }
            }
        } else if by_game {
            let vhash = v.sys_hash.get(&ls.id).copied().unwrap_or([0u8; 32]);
            let marks = v.by_sys.get(&ls.id).map(Arc::as_ref);
            *slot =
                Some(cache.by_game_indices(&ls.id, &ls.reps, ls.gen, ls.games_stamp, ls.plays.as_deref().map(Vec::as_slice), vhash, marks));
            for &(i, ref n) in slot.as_ref().unwrap().iter() {
                pool.push((&ls.reps[i], n.as_deref()));
            }
        } else {
            for r in ls.reps.iter() {
                pool.push((r, None));
            }
        }
    }

    if let Some(want) = set_pairs {
        let mut by_key: HashMap<(&str, &str), (&SlimReport, Option<&str>)> =
            pool.into_iter().map(|e| ((e.0.system.as_str(), e.0.sha1.as_str()), e)).collect();
        pool = want.iter().filter_map(|(sy, h)| by_key.remove(&(sy.as_str(), h.as_str()))).collect();
    } else if let Some(want) = set_shas {
        let mut by_sha: HashMap<&str, (&SlimReport, Option<&str>)> = pool.into_iter().map(|e| (e.0.sha1.as_str(), e)).collect();
        pool = want.iter().filter_map(|h| by_sha.remove(h.as_str())).collect();
    } else if target == "adult" {
        pool.sort_by_cached_key(|(r, n)| (n.unwrap_or(&r.name).to_lowercase(), r.system.clone()));
    }

    pool.retain(|(r, _)| !excluded.contains(&r.sha1));

    // Precompute list counts across the whole pool.
    let mut counts = json!({
        "unchecked": 0u64, "new": 0u64, "pending": 0u64, "blocked": 0u64, "finished": 0u64,
        "unreleased": 0u64, "staged": 0u64, "released": 0u64, "adult": 0u64, "all": 0u64
    });
    let mut formulas_by_sys: HashMap<String, Arc<HashSet<String>>> = HashMap::new();
    for ls in &loaded {
        let (_, fs) = cache.formulas(work, &ls.id);
        formulas_by_sys.insert(ls.id.clone(), fs);
    }

    let mut matched: Vec<(&SlimReport, Option<&str>, gallery::Status, bool, &'static str)> = Vec::new();
    for &(r, gname) in &pool {
        let key = (r.system.clone(), r.sha1.clone());
        let mine = of_marks(&v.by_sys, r);
        let sg = of_marks(&s.by_sys, r);
        let is_complete = complete_map.contains_key(&key);
        let has_reason = reasons_map.contains_key(&key);
        let st = gallery::status(r, mine, is_complete, has_reason);
        let nw = has_new_picks(r, mine, sg);
        let is_adult = adult_set.contains(&key);
        let rel = masters.filter(|m| m.configured).map_or("none", |m| m.release_state(&r.system, &r.sha1));

        let bump = |obj: &mut Value, k: &str| {
            obj[k] = json!(obj[k].as_u64().unwrap_or(0) + 1);
        };
        bump(&mut counts, "all");
        if is_adult {
            bump(&mut counts, "adult");
        }
        if nw {
            bump(&mut counts, "new");
        }
        match st {
            gallery::Status::Finished => {
                bump(&mut counts, "finished");
                if rel == "none" {
                    bump(&mut counts, "unreleased");
                }
            }
            gallery::Status::Pending => bump(&mut counts, "pending"),
            gallery::Status::Blocked => bump(&mut counts, "blocked"),
            gallery::Status::Unchecked => bump(&mut counts, "unchecked"),
        }
        if rel == "released" {
            bump(&mut counts, "released");
        } else if rel == "staged" {
            bump(&mut counts, "staged");
        }

        let in_list = match list_filter {
            "unchecked" => st == gallery::Status::Unchecked,
            "new" => nw,
            "pending" => st == gallery::Status::Pending,
            "blocked" => st == gallery::Status::Blocked,
            "finished" => st == gallery::Status::Finished,
            "unreleased" => st == gallery::Status::Finished && rel == "none",
            "staged" => rel == "staged",
            "released" => rel == "released",
            "adult" => is_adult,
            _ => true,
        };
        if !in_list {
            continue;
        }
        if !q.is_empty() {
            let disp = gname.unwrap_or(&r.name).to_ascii_lowercase();
            if !disp.contains(&q) && !r.name.to_ascii_lowercase().contains(&q) && !r.sha1.contains(&q) {
                continue;
            }
        }
        matched.push((r, gname, st, nw, rel));
    }

    let total_matched = matched.len();
    let slice = matched.into_iter().skip(offset).take(limit).collect::<Vec<_>>();
    let keys: BTreeSet<(String, String)> = slice.iter().map(|(r, ..)| (r.system.clone(), r.sha1.clone())).collect();
    let idents = sheet::identify_dumps(work, &keys);
    let release_tag = masters.and_then(|m| m.latest_pressing.as_deref());

    let mut games_out = Vec::with_capacity(slice.len());
    for (r, gname, st, nw, rel) in slice {
        let key = (r.system.clone(), r.sha1.clone());
        let mine = of_marks(&v.by_sys, r);
        let sg = of_marks(&s.by_sys, r);
        let blended = if mine.is_empty() { None } else { verdicts::blend_new_picks(mine, sg).filter(|_| !gallery::all_marked(r, mine)) };
        let shown: &[Verdict] = if mine.is_empty() { sg } else { blended.as_deref().unwrap_or(mine) };
        let picks = gallery::picks(r, shown);
        let shown_name = gname.unwrap_or(&r.name);
        let (id_src, matched_name) = match idents.get(&key) {
            Some(ident) => (ident.list.unwrap_or("unidentified"), ident.matched.as_deref()),
            None => ("unidentified", None),
        };
        let reason_val = reasons_map.get(&key).map(|rr| json!({ "code": rr.code, "label": rr.label(), "why": rr.why, "day": rr.day }));
        let has_formula = formulas_by_sys.get(&r.system).is_some_and(|fs| fs.contains(&r.sha1));
        let has_script = batch::script_path(work, &r.system, &r.sha1).is_file();
        let st_str = match st {
            gallery::Status::Finished => "finished",
            gallery::Status::Pending => "pending",
            gallery::Status::Blocked => "blocked",
            gallery::Status::Unchecked => "unchecked",
        };
        games_out.push(json!({
            "system": r.system,
            "sha1": r.sha1,
            "name": shown_name,
            "raw_file": r.name,
            "matched_name": matched_name,
            "id_source": id_src,
            "status": st_str,
            "release_state": rel,
            "release_tag": release_tag,
            "new_picks": nw,
            "adult": adult_set.contains(&key),
            "rotate": rotate_map.get(&key).copied().unwrap_or(0),
            "complete": complete_map.contains_key(&key),
            "complete_why": complete_map.get(&key),
            "reason": reason_val,
            "has_formula": has_formula,
            "has_script": has_script,
            "title_picks": picks.title,
            "play_picks": picks.play,
            "need_title": picks.need_title,
            "need_play": picks.need_play,
            "takes": r.takes.iter().map(|t| take_json(t, false)).collect::<Vec<_>>(),
            "rejects": r.rejects.iter().map(|t| take_json(t, true)).collect::<Vec<_>>(),
            "contributed": r.contributed.iter().map(|t| take_json(t, false)).collect::<Vec<_>>(),
            "marks": mine.iter().map(verdict_json).collect::<Vec<_>>(),
            "suggestions": sg.iter().map(verdict_json).collect::<Vec<_>>(),
            "av": { "width": r.av_width.unwrap_or(0), "height": r.av_height.unwrap_or(0) },
        }));
    }

    Ok(json!({
        "target": target,
        "set": set_name,
        "list": list_filter,
        "counts": counts,
        "total": total_matched,
        "offset": offset,
        "limit": limit,
        "games": games_out,
        "take_reasons": takes::REASONS,
        "reason_codes": reasons::CODES.iter().map(|(c, l)| json!({ "code": c, "label": l })).collect::<Vec<_>>(),
    }))
}

/// Full report detail, optional script, and optional formula for one dump.
pub fn game_detail(work: &Path, system: &str, sha1: &str) -> Result<Value, (u16, String)> {
    if !known_system(system) || !is_sha1(sha1) {
        return Err((400, "Invalid system or sha1.".into()));
    }
    let report = batch::read_report(work, system, sha1);
    let merged = verify::merged(work, report.as_ref(), system, sha1);
    let Some(merged) = merged else {
        return Err((404, "No report for that dump.".into()));
    };
    let script_path = batch::script_path(work, system, sha1);
    let script: Option<Value> = std::fs::read(&script_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let fpath = crate::formula::path(work, system, sha1);
    let formula: Option<Value> = std::fs::read(&fpath).ok().and_then(|b| serde_json::from_slice(&b).ok());
    Ok(json!({
        "system": system,
        "sha1": sha1,
        "report": merged,
        "script": script,
        "formula": formula,
    }))
}

#[derive(Deserialize)]
pub struct VerdictPick {
    pub take: String,
    #[serde(default)]
    pub verdict: Option<String>,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub more: bool,
}

#[derive(Deserialize)]
pub struct BadPick {
    pub kind: String,
    pub take: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Deserialize)]
pub struct VerdictsRequest {
    pub system: String,
    pub sha1: String,
    #[serde(default)]
    pub title: Vec<VerdictPick>,
    #[serde(default)]
    pub snap: Vec<VerdictPick>,
    #[serde(default)]
    pub bad: Vec<BadPick>,
    #[serde(default)]
    pub none_title: bool,
    #[serde(default)]
    pub none_snap: bool,
    #[serde(default)]
    pub clear: bool,
}

fn preserve_ref(old_raw: Option<&str>, extra: &[String]) -> String {
    let mut parts: Vec<String> = old_raw
        .unwrap_or("")
        .split_whitespace()
        .filter(|tok| *tok != "more" && !tok.strip_prefix('@').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
        .map(String::from)
        .collect();
    parts.extend(extra.iter().cloned());
    parts.join(" ")
}

pub fn save_verdicts(work: &Path, req: VerdictsRequest) -> Result<Value, (u16, String)> {
    if !known_system(&req.system) || !is_sha1(&req.sha1) {
        return Err((400, "Invalid system or sha1.".into()));
    }
    let sha1 = req.sha1.to_ascii_lowercase();
    let report = batch::read_report(work, &req.system, &sha1);
    let merged_report =
        verify::merged(work, report.as_ref(), &req.system, &sha1).ok_or_else(|| (404, "No report for that dump.".to_string()))?;
    let valid_takes: BTreeSet<String> = ["takes", "rejects", "contributed"]
        .iter()
        .flat_map(|k| merged_report[*k].as_array().into_iter().flatten())
        .filter_map(|t| t["take"].as_str().map(String::from))
        .collect();
    let day = publish::today();
    let path = work.join("verdicts.tsv");
    let old = if path.is_file() { verdicts::read(&path).map_err(|e| (500, e))? } else { Vec::new() };
    let old_bad_reason: HashMap<(String, String), String> = old
        .iter()
        .filter(|v| v.system == req.system && v.sha1 == sha1 && v.verdict == "bad")
        .map(|v| ((v.kind.clone(), v.take.clone()), v.reason.clone()))
        .collect();
    let old_ref: HashMap<(String, String), String> = old
        .iter()
        .filter(|v| v.system == req.system && v.sha1 == sha1 && !v.r#ref.is_empty())
        .map(|v| ((v.kind.clone(), v.take.clone()), v.r#ref.clone()))
        .collect();
    let req_bad_reason: HashMap<(String, String), String> =
        req.bad.iter().map(|b| ((b.kind.clone(), b.take.clone()), b.reason.clone())).collect();

    let mut new_lines: Vec<Verdict> = Vec::new();
    let mut used_takes: HashSet<(String, String)> = HashSet::new();

    if !req.clear {
        for b in &req.bad {
            if !verdicts::KINDS.contains(&b.kind.as_str()) {
                return Err((400, format!("Invalid kind: {}", b.kind)));
            }
            // Accept bad marks on takes already recorded as bad in verdicts.tsv even after a recapture drops them.
            if !valid_takes.contains(&b.take) && !old_bad_reason.contains_key(&(b.kind.clone(), b.take.clone())) {
                return Err((400, format!("Unknown take id: {}", b.take)));
            }
            if !b.reason.is_empty() && !takes::REASONS.contains(&b.reason.as_str()) {
                return Err((400, format!("Unknown reason: {}", b.reason)));
            }
        }

        let kept_of_kind = |kind: &str| -> Vec<(String, bool)> {
            ["takes", "contributed"]
                .iter()
                .flat_map(|sec| merged_report[*sec].as_array().into_iter().flatten())
                .filter(|t| t["kind"].as_str() == Some(kind))
                .filter_map(|t| {
                    let take = t["take"].as_str()?.to_string();
                    let by_hand = matches!(t["how"].as_str(), Some("by hand" | "search"));
                    Some((take, by_hand))
                })
                .collect()
        };

        let mut push_kind = |kind: &str, picks: &[VerdictPick], none_flag: bool| -> Result<(), (u16, String)> {
            let empty = none_flag || picks.is_empty();
            if empty {
                let none_key = (kind.to_string(), "*".to_string());
                new_lines.push(Verdict {
                    system: req.system.clone(),
                    sha1: sha1.clone(),
                    kind: kind.to_string(),
                    take: "*".to_string(),
                    verdict: "none".to_string(),
                    reason: String::new(),
                    r#ref: preserve_ref(old_ref.get(&none_key).map(String::as_str), &[]),
                    day: day.clone(),
                });
                // `*` does not cover `by hand` or `search` takes in gallery::all_marked; mark them bad explicitly.
                for (take, by_hand) in kept_of_kind(kind) {
                    if by_hand && used_takes.insert((kind.to_string(), take.clone())) {
                        let key = (kind.to_string(), take.clone());
                        let reason = req_bad_reason.get(&key).or_else(|| old_bad_reason.get(&key)).cloned().unwrap_or_default();
                        new_lines.push(Verdict {
                            system: req.system.clone(),
                            sha1: sha1.clone(),
                            kind: kind.to_string(),
                            take,
                            verdict: "bad".to_string(),
                            reason,
                            r#ref: preserve_ref(old_ref.get(&key).map(String::as_str), &[]),
                            day: day.clone(),
                        });
                    }
                }
                return Ok(());
            }
            for (idx, p) in picks.iter().enumerate() {
                if !valid_takes.contains(&p.take) {
                    return Err((400, format!("Unknown take id: {}", p.take)));
                }
                let key = (kind.to_string(), p.take.clone());
                if !used_takes.insert(key.clone()) {
                    return Err((400, format!("Duplicate take in {kind}: {}", p.take)));
                }
                if !p.reason.is_empty() && !takes::REASONS.contains(&p.reason.as_str()) {
                    return Err((400, format!("Unknown reason: {}", p.reason)));
                }
                let vword = if idx == 0 { "best" } else { "ok" };
                let mut refs = Vec::new();
                if idx > 0 {
                    refs.push(format!("@{}", idx + 1));
                }
                if idx == 0 && p.more {
                    refs.push("more".to_string());
                }
                new_lines.push(Verdict {
                    system: req.system.clone(),
                    sha1: sha1.clone(),
                    kind: kind.to_string(),
                    take: p.take.clone(),
                    verdict: vword.to_string(),
                    reason: String::new(),
                    r#ref: preserve_ref(old_ref.get(&key).map(String::as_str), &refs),
                    day: day.clone(),
                });
            }
            // Mirror sheet.html finish(): unselected kept takes of a non-empty kind become bad so Done finishes the game.
            for (take, _) in kept_of_kind(kind) {
                let key = (kind.to_string(), take.clone());
                if used_takes.insert(key.clone()) {
                    let reason = req_bad_reason.get(&key).or_else(|| old_bad_reason.get(&key)).cloned().unwrap_or_default();
                    new_lines.push(Verdict {
                        system: req.system.clone(),
                        sha1: sha1.clone(),
                        kind: kind.to_string(),
                        take,
                        verdict: "bad".to_string(),
                        reason,
                        r#ref: preserve_ref(old_ref.get(&key).map(String::as_str), &[]),
                        day: day.clone(),
                    });
                }
            }
            Ok(())
        };
        push_kind("title", &req.title, req.none_title)?;
        push_kind("snap", &req.snap, req.none_snap)?;

        for b in &req.bad {
            let key = (b.kind.clone(), b.take.clone());
            if used_takes.insert(key.clone()) {
                new_lines.push(Verdict {
                    system: req.system.clone(),
                    sha1: sha1.clone(),
                    kind: b.kind.clone(),
                    take: b.take.clone(),
                    verdict: "bad".to_string(),
                    reason: b.reason.clone(),
                    r#ref: preserve_ref(old_ref.get(&key).map(String::as_str), &[]),
                    day: day.clone(),
                });
            }
        }
        // Preserve existing bad rows (with reasons and custom refs) on takes not moved into title/snap.
        for ((kind, take), reason) in old_bad_reason {
            let key = (kind.clone(), take.clone());
            if used_takes.insert(key.clone()) {
                new_lines.push(Verdict {
                    system: req.system.clone(),
                    sha1: sha1.clone(),
                    kind,
                    take,
                    verdict: "bad".to_string(),
                    reason,
                    r#ref: preserve_ref(old_ref.get(&key).map(String::as_str), &[]),
                    day: day.clone(),
                });
            }
        }
    }

    let problems = verdicts::check(&new_lines, Some(&req.system));
    if !problems.is_empty() {
        return Err((400, problems.join("; ")));
    }

    let dumps = BTreeSet::from([(req.system.clone(), sha1.clone())]);
    let merged = verdicts::merge(&old, &new_lines, &dumps);
    verdicts::write(&path, &merged).map_err(|e| (500, e.to_string()))?;

    let slim: SlimReport = serde_json::from_value(merged_report).map_err(|e| (500, e.to_string()))?;
    let complete_set = complete::set(work);
    let reasons_map = reasons::by_game(work);
    let dump_key = (req.system.clone(), sha1.clone());
    let sg_path = work.join("suggestions.tsv");
    let sg_lines: Vec<Verdict> = if sg_path.is_file() {
        verdicts::read(&sg_path).unwrap_or_default().into_iter().filter(|v| v.system == req.system && v.sha1 == sha1).collect()
    } else {
        Vec::new()
    };
    let picks = gallery::picks(&slim, &new_lines);
    let st = gallery::status(&slim, &new_lines, complete_set.contains(&dump_key), reasons_map.contains_key(&dump_key));
    let st_str = match st {
        gallery::Status::Finished => "finished",
        gallery::Status::Pending => "pending",
        gallery::Status::Blocked => "blocked",
        gallery::Status::Unchecked => "unchecked",
    };
    let nw = has_new_picks(&slim, &new_lines, &sg_lines);

    Ok(json!({
        "ok": true,
        "system": req.system,
        "sha1": sha1,
        "written": new_lines.len(),
        "total_verdicts": merged.len(),
        "marks": new_lines.iter().map(verdict_json).collect::<Vec<_>>(),
        "title_picks": picks.title,
        "play_picks": picks.play,
        "need_title": picks.need_title,
        "need_play": picks.need_play,
        "status": st_str,
        "new_picks": nw,
    }))
}

#[derive(Deserialize)]
pub struct CompleteFlag {
    pub enabled: bool,
    #[serde(default)]
    pub snaps: Option<u32>,
    #[serde(default)]
    pub why: String,
}

#[derive(Deserialize)]
pub struct ReasonFlag {
    pub code: String,
    pub why: String,
}

fn deserialize_some<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
pub struct FlagsRequest {
    pub system: String,
    pub sha1: String,
    #[serde(default)]
    pub adult: Option<bool>,
    #[serde(default)]
    pub rotate: Option<u16>,
    #[serde(default)]
    pub complete: Option<CompleteFlag>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub reason: Option<Option<ReasonFlag>>,
}

/// Update any combination of adult/rotate/complete/reason flags atomically (caller holds `write_lock`).
pub fn save_flags(work: &Path, req: FlagsRequest) -> Result<Value, (u16, String)> {
    if !known_system(&req.system) || !is_sha1(&req.sha1) {
        return Err((400, "Invalid system or sha1.".into()));
    }
    // Validate every field before touching any TSV file so failures never partially write.
    if let Some(deg) = req.rotate {
        if !matches!(deg, 0 | 90 | 180 | 270) {
            return Err((400, format!("degrees must be 0, 90, 180 or 270, not {deg}")));
        }
    }
    if let Some(Some(ref r)) = req.reason {
        if reasons::label(&r.code).is_none() {
            return Err((400, format!("unknown reason code: {}", r.code)));
        }
        if r.why.replace(['\t', '\n', '\r'], " ").trim().is_empty() {
            return Err((400, "reason explanation cannot be empty".into()));
        }
    }
    let sha1 = req.sha1.to_ascii_lowercase();
    let day = publish::today();
    if let Some(is_adult) = req.adult {
        adult::toggle(work, &req.system, &sha1, is_adult, &day).map_err(|e| (400, e))?;
    }
    if let Some(deg) = req.rotate {
        rotate::set(work, &req.system, &sha1, deg, &day).map_err(|e| (400, e))?;
    }
    if let Some(c) = req.complete {
        if c.enabled {
            let snaps = c.snaps.unwrap_or(1);
            complete::set_entry(work, &req.system, &sha1, Some((snaps, &c.why)), &day).map_err(|e| (400, e))?;
        } else {
            complete::set_entry(work, &req.system, &sha1, None, &day).map_err(|e| (400, e))?;
        }
    }
    if let Some(r_opt) = req.reason {
        match r_opt {
            Some(r) => reasons::set_entry(work, &req.system, &sha1, Some((&r.code, &r.why)), &day).map_err(|e| (400, e))?,
            None => reasons::set_entry(work, &req.system, &sha1, None, &day).map_err(|e| (400, e))?,
        }
    }
    let (status_opt, new_picks_opt) = match verify::merged(work, batch::read_report(work, &req.system, &sha1).as_ref(), &req.system, &sha1)
    {
        Some(merged_report) => {
            let slim: SlimReport = serde_json::from_value(merged_report).map_err(|e| (500, e.to_string()))?;
            let vpath = work.join("verdicts.tsv");
            let mine: Vec<Verdict> = if vpath.is_file() {
                verdicts::read(&vpath).map_err(|e| (500, e))?.into_iter().filter(|v| v.system == req.system && v.sha1 == sha1).collect()
            } else {
                Vec::new()
            };
            let sg_path = work.join("suggestions.tsv");
            let sg: Vec<Verdict> = if sg_path.is_file() {
                verdicts::read(&sg_path).unwrap_or_default().into_iter().filter(|v| v.system == req.system && v.sha1 == sha1).collect()
            } else {
                Vec::new()
            };
            let complete_set = complete::set(work);
            let reasons_map = reasons::by_game(work);
            let key = (req.system.clone(), sha1.clone());
            let st = gallery::status(&slim, &mine, complete_set.contains(&key), reasons_map.contains_key(&key));
            let st_str = match st {
                gallery::Status::Finished => "finished",
                gallery::Status::Pending => "pending",
                gallery::Status::Blocked => "blocked",
                gallery::Status::Unchecked => "unchecked",
            };
            (Some(st_str), Some(has_new_picks(&slim, &mine, &sg)))
        }
        None => (None, None),
    };
    Ok(json!({ "ok": true, "system": req.system, "sha1": sha1, "status": status_opt, "new_picks": new_picks_opt }))
}

#[derive(Deserialize)]
pub struct TeachBootRequest {
    pub system: String,
    pub sha1: String,
    pub take: String,
}

/// Add a rejected/kept take's coarse screen signature to `screens/<system>.tsv`.
pub fn teach_boot_screen(work: &Path, req: TeachBootRequest) -> Result<Value, (u16, String)> {
    if !known_system(&req.system) || !is_sha1(&req.sha1) {
        return Err((400, "Invalid system or sha1.".into()));
    }
    let sha1 = req.sha1.to_ascii_lowercase();
    let report = batch::read_report(work, &req.system, &sha1).ok_or_else(|| (404, "No report for that dump.".to_string()))?;
    let entry = ["takes", "rejects"]
        .iter()
        .flat_map(|k| report[*k].as_array().into_iter().flatten())
        .find(|t| t["take"].as_str() == Some(req.take.as_str()))
        .ok_or_else(|| (404, "No such take in report.".to_string()))?;
    let sig = entry
        .get("facts")
        .and_then(|f| f.get("screen"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && !s.contains(['\t', '\n', '\r']))
        .ok_or_else(|| (400, "Take has no valid screen signature recorded.".to_string()))?;
    let existing = verdicts::screens(work, &req.system);
    if existing.iter().any(|(k, _)| k.split('~').next() == Some(sig)) || takes::known_screen(&json!({"screen": sig}), &existing).is_some() {
        return Ok(json!({ "ok": true, "already_known": true }));
    }
    let v = Verdict {
        system: req.system.clone(),
        sha1,
        kind: entry["kind"].as_str().unwrap_or("title").to_string(),
        take: req.take,
        verdict: "bad".into(),
        reason: "boot".into(),
        r#ref: String::new(),
        day: publish::today(),
    };
    let path = verdicts::add_screen(work, &v, sig).map_err(|e| (500, e.to_string()))?;
    Ok(json!({ "ok": true, "already_known": false, "file": path.display().to_string() }))
}

/// Full `verdicts replay` report with sample misses and false positives.
pub fn replay_json(work: &Path) -> Result<Value, String> {
    let path = work.join("verdicts.tsv");
    let lines = if path.is_file() { verdicts::read(&path)? } else { Vec::new() };
    let r = verdicts::replay(work, &lines);
    let bad_total = r.caught.len() + r.missed.len();
    let good_total = r.wrong.len() + r.passed.len();
    let catch_rate = if bad_total > 0 { Some((r.caught.len() as f64 / bad_total as f64) * 100.0) } else { None };
    let fmt_item = |(v, reasons): &(Verdict, Vec<&'static str>)| json!({ "system": v.system, "sha1": v.sha1, "kind": v.kind, "take": v.take, "reason": v.reason, "rule_reasons": reasons });
    Ok(json!({
        "caught": r.caught.len(),
        "missed": r.missed.len(),
        "wrong": r.wrong.len(),
        "passed": r.passed.len(),
        "gone": r.gone.len(),
        "bad_total": bad_total,
        "good_total": good_total,
        "catch_rate": catch_rate,
        "missed_samples": r.missed.iter().take(25).map(fmt_item).collect::<Vec<_>>(),
        "wrong_samples": r.wrong.iter().take(25).map(fmt_item).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_a_report_leaves_nothing_to_do_by_game() {
        let file = |sha1: &str, path: &str| (sha1.to_string(), format!("/volumes/roms/library/apple2/{path}"));
        let mut hashes = HashMap::new();
        hashes.insert("apple2".to_string(), vec![file("aa", "Eamon/Main.dsk"), file("bb", "Eamon/037.dsk"), file("cc", "New/New.dsk")]);
        let report = SlimReport { sha1: "aa".into(), ..SlimReport::default() };
        let work = Path::new("/nonexistent");
        let todo = |by_game| system_todo(work, "apple2", std::slice::from_ref(&report), None, &hashes, &BTreeSet::new(), by_game);
        assert_eq!((todo(true), todo(false)), (1, 2));
    }
}
