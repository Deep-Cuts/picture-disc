//! Optional sibling integration with Liner Notes (`DC-01`) and publishing/takedown previews.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::{json, Value};

use crate::cache::{FileStamp, ReviewCache};
use crate::publish;
use crate::takedowns;

pub type FrameTakeMap = HashMap<String, HashMap<String, BTreeSet<(String, String)>>>;

/// Snapshot of a configured `Deep-Cuts/masters` checkout: fair-use/takedown gates,
/// currently staged manifests/adult lists in the worktree, and what shipped in the
/// latest `pressing/*` git tag.
#[derive(Clone, Debug, Default)]
pub struct MastersSnapshot {
    pub configured: bool,
    pub path: Option<PathBuf>,
    pub fair_use_ok: bool,
    pub fair_use_issues: Vec<String>,
    pub withdrawn_count: usize,
    pub withdrawn_issues: Vec<String>,
    pub latest_pressing: Option<String>,
    pub staged_frames: FrameTakeMap,
    pub staged_adult: HashMap<String, HashSet<String>>,
    pub released_frames: FrameTakeMap,
    pub released_adult: HashMap<String, HashSet<String>>,
    pub staged_takes: usize,
    pub released_takes: usize,
    pub staged_games_total: usize,
    pub released_games_total: usize,
}

impl MastersSnapshot {
    pub fn release_state(&self, sys: &str, sha1: &str) -> &'static str {
        let h = sha1.to_ascii_lowercase();
        let in_released = self.released_frames.get(sys).is_some_and(|m| m.contains_key(&h))
            || self.released_adult.get(sys).is_some_and(|s| s.contains(&h));
        if in_released {
            return "released";
        }
        let in_staged =
            self.staged_frames.get(sys).is_some_and(|m| m.contains_key(&h)) || self.staged_adult.get(sys).is_some_and(|s| s.contains(&h));
        if in_staged {
            "staged"
        } else {
            "none"
        }
    }

    pub fn summary_json(&self) -> Value {
        if !self.configured {
            return json!({ "configured": false });
        }
        json!({
            "configured": true,
            "path": self.path.as_ref().map(|p| p.display().to_string()),
            "fair_use_ok": self.fair_use_ok,
            "fair_use_issues": self.fair_use_issues,
            "withdrawn_count": self.withdrawn_count,
            "withdrawn_issues": self.withdrawn_issues,
            "latest_pressing": self.latest_pressing,
            "released_games": self.released_games_total,
            "released_takes": self.released_takes,
            "staged_games": self.staged_games_total,
            "staged_takes": self.staged_takes,
        })
    }
}

fn stamp_tag(parts: &mut Vec<String>, label: &str, path: &Path) {
    let st = FileStamp::of(path);
    parts.push(format!("{label}:{}:{}:{}:{}:{}", u8::from(st.exists), st.len, st.mtime_nanos, st.ctime_nanos, st.ino));
}

fn stamp_tsv_dir(parts: &mut Vec<String>, label: &str, dir: &Path) {
    let mut entries: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "tsv") {
                Some((e.file_name().to_string_lossy().into_owned(), p))
            } else {
                None
            }
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    parts.push(format!("{label}_count:{}", entries.len()));
    for (name, p) in entries {
        stamp_tag(parts, &format!("{label}/{name}"), &p);
    }
}

pub fn masters_fingerprint(masters: Option<&Path>) -> String {
    let Some(repo) = masters.filter(|p| p.is_dir()) else {
        return "none".to_string();
    };
    let mut parts = vec![repo.display().to_string()];
    let git_dir = repo.join(".git");
    let head_path = git_dir.join("HEAD");
    stamp_tag(&mut parts, "head", &head_path);
    if let Ok(head_txt) = std::fs::read_to_string(&head_path) {
        if let Some(ref_name) = head_txt.trim().strip_prefix("ref: ") {
            stamp_tag(&mut parts, "head_ref", &git_dir.join(ref_name));
        }
    }
    stamp_tag(&mut parts, "packed_refs", &git_dir.join("packed-refs"));
    stamp_tag(&mut parts, "tags_dir", &git_dir.join("refs/tags"));
    stamp_tag(&mut parts, "pressing_tags_dir", &git_dir.join("refs/tags/pressing"));
    stamp_tag(&mut parts, "readme", &repo.join("README.md"));
    stamp_tag(&mut parts, "withdrawn", &repo.join(publish::WITHDRAWN));
    stamp_tsv_dir(&mut parts, "frames", &repo.join("frames"));
    stamp_tsv_dir(&mut parts, "adult", &repo.join("adult"));
    parts.join("|")
}

fn parse_manifest_tsv(text: &str, out: &mut FrameTakeMap) {
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 6 {
            let sys = crate::systems::from_liner_notes(cols[0]).unwrap_or(cols[0]).to_string();
            let sha1 = cols[1].to_ascii_lowercase();
            let kind = cols[3].to_string();
            let take = cols[5].to_string();
            out.entry(sys).or_default().entry(sha1).or_default().insert((kind, take));
        }
    }
}

fn parse_adult_tsv(text: &str, out: &mut HashMap<String, HashSet<String>>) {
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 2 {
            let sys = crate::systems::from_liner_notes(cols[0]).unwrap_or(cols[0]).to_string();
            let sha1 = cols[1].to_ascii_lowercase();
            out.entry(sys).or_default().insert(sha1);
        }
    }
}

fn count_games_and_takes(frames: &FrameTakeMap, adult: &HashMap<String, HashSet<String>>) -> (usize, usize) {
    let mut takes = 0usize;
    let mut games: HashSet<(&str, &str)> = HashSet::new();
    for (sys, by_sha) in frames {
        for (sha, set) in by_sha {
            takes += set.len();
            games.insert((sys.as_str(), sha.as_str()));
        }
    }
    for (sys, shas) in adult {
        for sha in shas {
            games.insert((sys.as_str(), sha.as_str()));
        }
    }
    (games.len(), takes)
}

fn git_read(repo: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(["-c", "safe.directory=*", "-C"]).arg(repo).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

pub fn load_masters_snapshot(masters: Option<&Path>) -> MastersSnapshot {
    let Some(repo) = masters.filter(|p| p.is_dir()) else {
        return MastersSnapshot::default();
    };
    let framing_issues = publish::framing(repo);
    let withdrawn_path = repo.join(publish::WITHDRAWN);
    let (withdrawn_count, withdrawn_issues) = if withdrawn_path.is_file() {
        match takedowns::read(&withdrawn_path) {
            Ok(lines) => (lines.len(), takedowns::check(&lines)),
            Err(e) => (0, vec![e]),
        }
    } else {
        (0, Vec::new())
    };

    let mut staged_frames: FrameTakeMap = HashMap::new();
    if let Ok(rd) = std::fs::read_dir(repo.join("frames")) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "tsv") {
                if let Ok(text) = std::fs::read_to_string(&p) {
                    parse_manifest_tsv(&text, &mut staged_frames);
                }
            }
        }
    }
    let mut staged_adult: HashMap<String, HashSet<String>> = HashMap::new();
    if let Ok(rd) = std::fs::read_dir(repo.join("adult")) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "tsv") {
                if let Ok(text) = std::fs::read_to_string(&p) {
                    parse_adult_tsv(&text, &mut staged_adult);
                }
            }
        }
    }

    let mut latest_pressing: Option<String> = None;
    let mut released_frames: FrameTakeMap = HashMap::new();
    let mut released_adult: HashMap<String, HashSet<String>> = HashMap::new();

    if let Some(tags_out) = git_read(repo, &["tag", "-l", "pressing/*", "--sort=-version:refname"]) {
        if let Some(full_tag) = tags_out.lines().map(str::trim).find(|l| !l.is_empty()) {
            latest_pressing = Some(full_tag.strip_prefix("pressing/").unwrap_or(full_tag).to_string());
            let tag_commit = git_read(repo, &["rev-parse", &format!("{full_tag}^{{commit}}")]).map(|s| s.trim().to_string());
            let head_commit = git_read(repo, &["rev-parse", "HEAD"]).map(|s| s.trim().to_string());
            let clean_tree = git_read(repo, &["status", "--porcelain", "--", "frames/", "adult/"]).is_some_and(|s| s.trim().is_empty());
            if tag_commit.is_some() && tag_commit == head_commit && clean_tree {
                released_frames = staged_frames.clone();
                released_adult = staged_adult.clone();
            } else if let Some(tree_out) = git_read(repo, &["ls-tree", "-r", "--name-only", full_tag, "--", "frames/", "adult/"]) {
                for rel in tree_out.lines().map(str::trim).filter(|l| l.ends_with(".tsv")) {
                    let spec = format!("{full_tag}:{rel}");
                    if let Some(text) = git_read(repo, &["show", &spec]) {
                        if rel.starts_with("frames/") {
                            parse_manifest_tsv(&text, &mut released_frames);
                        } else if rel.starts_with("adult/") {
                            parse_adult_tsv(&text, &mut released_adult);
                        }
                    }
                }
            }
        }
    }

    let (staged_games_total, staged_takes) = count_games_and_takes(&staged_frames, &staged_adult);
    let (released_games_total, released_takes) = count_games_and_takes(&released_frames, &released_adult);

    MastersSnapshot {
        configured: true,
        path: Some(repo.to_path_buf()),
        fair_use_ok: framing_issues.is_empty(),
        fair_use_issues: framing_issues,
        withdrawn_count,
        withdrawn_issues,
        latest_pressing,
        staged_frames,
        staged_adult,
        released_frames,
        released_adult,
        staged_takes,
        released_takes,
        staged_games_total,
        released_games_total,
    }
}

#[allow(deprecated)]
fn http_agent(timeout: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder().timeout_global(Some(timeout)).tls_config(tls).build().into()
}

fn read_index_takes(dir: &Path) -> HashSet<(String, String, String)> {
    let Ok(text) = std::fs::read_to_string(dir.join("index.tsv")) else { return HashSet::new() };
    let mut out = HashSet::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 6 {
            let sys = crate::systems::from_liner_notes(cols[0]).unwrap_or(cols[0]);
            out.insert((sys.to_string(), cols[1].to_string(), cols[5].to_string()));
        }
    }
    out
}

/// Probe Liner Notes HTTP health/missing endpoint with a tight timeout (never fails the request).
pub fn sibling_status(liner_notes_url: Option<&str>, frames_out: Option<&Path>) -> Value {
    let frames_info = match frames_out {
        Some(dir) => {
            let exists = dir.is_dir();
            let has_guard = dir.join(publish::OWN).is_file();
            let index_count = if exists { read_index_takes(dir).len() } else { 0 };
            json!({
                "configured": true,
                "path": dir.display().to_string(),
                "exists": exists,
                "has_not_for_upload": has_guard,
                "index_takes": index_count,
            })
        }
        None => json!({ "configured": false, "exists": false, "has_not_for_upload": false, "index_takes": 0 }),
    };

    let ln_info = match liner_notes_url.filter(|u| !u.trim().is_empty()) {
        None => json!({ "configured": false, "reachable": false }),
        Some(raw) => {
            let base = raw.trim_end_matches('/');
            let agent = http_agent(Duration::from_secs(2));
            let mut missing_count: Option<u64> = None;
            let mut missing_by_system: BTreeMap<String, u64> = BTreeMap::new();
            // Probe /api/missing first: one call gives both reachability and missing_count without
            // hitting Liner Notes' slower /api/settings endpoint.
            let reachable = match agent.get(&format!("{base}/api/missing?limit=1")).header("User-Agent", "picture-disc").call() {
                Ok(mut resp) => {
                    if let Ok(text) = resp.body_mut().with_config().limit(2 << 20).read_to_string() {
                        if let Ok(v) = serde_json::from_str::<Value>(&text) {
                            missing_count = v.get("total").and_then(Value::as_u64);
                            if let Some(arr) = v.get("items").or_else(|| v.get("missing")).and_then(Value::as_array) {
                                if missing_count.is_none() {
                                    missing_count = Some(arr.len() as u64);
                                }
                                for item in arr {
                                    if let Some(sys) = item.get("system").and_then(Value::as_str) {
                                        *missing_by_system.entry(sys.to_string()).or_insert(0) += 1;
                                    }
                                }
                            }
                        }
                    }
                    true
                }
                Err(_) => agent.get(&format!("{base}/")).header("User-Agent", "picture-disc").call().is_ok(),
            };
            json!({
                "configured": true,
                "url": base,
                "reachable": reachable,
                "missing_count": missing_count,
                "missing_by_system": missing_by_system,
            })
        }
    };

    json!({
        "liner_notes": ln_info,
        "frames_out": frames_info,
    })
}

/// Compute live `--own` publish diff, `refused.tsv` summary, and optional `masters` gate/release status
/// using the shared `ReviewCache` and cached `MastersSnapshot`.
pub fn publish_diff(
    work: &Path,
    frames_out: Option<&Path>,
    masters: &MastersSnapshot,
    unreleased_games: u64,
    cache: &ReviewCache,
) -> Value {
    let existing = frames_out.map(read_index_takes).unwrap_or_default();
    let verdicts_snap = cache.verdicts(work).ok();
    let adult_count = cache.adult(work).map_or(0, |(_, v)| v.len());
    let rotate_count = cache.rotate(work).map_or(0, |(_, v)| v.len());

    let mut sys_ids: Vec<String> = std::fs::read_dir(work.join("takes"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|id| crate::systems::get(id).is_some())
        .collect();
    sys_ids.sort();

    let mut candidate_set: HashSet<(String, String, String)> = HashSet::new();
    let mut candidate_count = 0usize;
    let track_set = !existing.is_empty();

    for sys_id in &sys_ids {
        let (reps, _) = cache.reports(work, sys_id);
        let sys_marks = verdicts_snap.as_ref().and_then(|vs| vs.by_sys.get(sys_id));
        let mut seen_dump: HashSet<&str> = HashSet::new();
        for r in reps.iter() {
            if crate::exclude::built_in(&r.sha1) {
                continue;
            }
            let dump_marks = sys_marks.and_then(|m| m.get(&r.sha1)).map(Vec::as_slice).unwrap_or(&[]);
            seen_dump.clear();
            for t in &r.takes {
                let (Some(kind), Some(take)) = (t.kind.as_deref(), t.take.as_deref()) else {
                    continue;
                };
                let rejected =
                    dump_marks.iter().any(|v| v.kind == kind && ((v.verdict == "none") || (v.verdict == "bad" && v.take == take)));
                if rejected {
                    continue;
                }
                if track_set {
                    candidate_set.insert((r.system.clone(), r.sha1.clone(), take.to_string()));
                } else if seen_dump.insert(take) {
                    candidate_count += 1;
                }
            }
        }
    }
    let (candidate_takes, new_takes, removed_takes) = if track_set {
        let c = candidate_set.len();
        let n = candidate_set.difference(&existing).count();
        let rm = existing.difference(&candidate_set).count();
        (c, n, rm)
    } else {
        (candidate_count, candidate_count, 0)
    };

    // Refused.tsv breakdown.
    let mut refused_by: BTreeMap<String, u64> = BTreeMap::new();
    if let Ok(rows) = publish::read_refused(work) {
        for r in rows {
            *refused_by.entry(r[4].clone()).or_insert(0) += 1;
        }
    }

    // Optional masters fair-use README, withdrawn.tsv, and pressing release status.
    let mut masters_info = masters.summary_json();
    if masters.configured {
        masters_info["unreleased_games"] = json!(unreleased_games);
    }

    json!({
        "frames_out_configured": frames_out.is_some(),
        "has_not_for_upload": frames_out.is_some_and(|d| d.join(publish::OWN).is_file()),
        "existing_takes": existing.len(),
        "candidate_takes": candidate_takes,
        "new_takes": new_takes,
        "removed_takes": removed_takes,
        "rotations": rotate_count,
        "adult_flags": adult_count,
        "refused_by": refused_by,
        "masters": masters_info,
    })
}

/// Pull updated `games/<system>.tsv` files from a configured Liner Notes server when supported.
/// Network requests run outside `write_lock` so a slow sibling never blocks curation saves.
pub fn pull_games_from_liner_notes(work: &Path, liner_notes_url: &str, write_lock: &std::sync::Mutex<()>) -> Result<Value, String> {
    let base = liner_notes_url.trim_end_matches('/');
    let agent = http_agent(Duration::from_secs(10));
    let games_dir = work.join("games");
    let mut updated = Vec::new();
    let mut errors = Vec::new();
    let mut not_found = 0usize;
    let mut attempted = 0usize;
    for sys in crate::systems::systems() {
        attempted += 1;
        let ln_id = crate::systems::liner_notes_id(sys.id);
        let url = format!("{base}/api/captures?system={ln_id}");
        match agent.get(&url).header("User-Agent", "picture-disc").call() {
            Ok(mut resp) => match resp.body_mut().with_config().limit(16 << 20).read_to_string() {
                Ok(text) if text.starts_with("# Picture Disc games") => {
                    let wrote = {
                        let _guard = write_lock.lock().unwrap_or_else(|e| e.into_inner());
                        std::fs::create_dir_all(&games_dir).and_then(|()| {
                            let dest = games_dir.join(format!("{}.tsv", sys.id));
                            let tmp = games_dir.join(format!("{}.{}.tmp", sys.id, std::process::id()));
                            std::fs::write(&tmp, &text).and_then(|()| std::fs::rename(&tmp, &dest))
                        })
                    };
                    match wrote {
                        Ok(()) => {
                            let lines = text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).count();
                            updated.push(json!({ "system": sys.id, "rows": lines }));
                        }
                        Err(e) => errors.push(format!("{}: {e}", sys.id)),
                    }
                }
                Ok(_) => {}
                Err(e) => errors.push(format!("{}: {e}", sys.id)),
            },
            Err(ureq::Error::StatusCode(404)) => {
                not_found += 1;
            }
            Err(ureq::Error::StatusCode(code)) => {
                errors.push(format!("{}: HTTP {code}", sys.id));
            }
            Err(e) => {
                return Err(format!("Liner Notes unreachable ({}): {e}", sys.id));
            }
        }
    }
    if updated.is_empty() && not_found == attempted {
        return Err(
            "Liner Notes HTTP server does not expose /api/captures; export games/<system>.tsv with `python -m linernotes captures <system>`."
                .into(),
        );
    }
    Ok(json!({ "ok": true, "updated": updated, "errors": errors }))
}

/// Check `withdrawn.tsv` for errors.
pub fn takedown_check(masters: &Path) -> Result<Value, String> {
    let path = masters.join(publish::WITHDRAWN);
    if !path.is_file() {
        return Ok(json!({ "ok": true, "count": 0, "issues": [] }));
    }
    let lines = takedowns::read(&path)?;
    let issues = takedowns::check(&lines);
    Ok(json!({ "ok": issues.is_empty(), "count": lines.len(), "issues": issues }))
}

/// Preview `withdrawn.tsv` lines for a game title using libretro DATs.
pub fn takedown_preview(system: &str, game: &str, r#ref: &str, why: &str) -> Result<Value, String> {
    if crate::systems::get(system).is_none() || game.trim().is_empty() || r#ref.trim().is_empty() {
        return Err("system, game, and ref are required.".into());
    }
    let dats = takedowns::fetch_dats(system, crate::lists::fetch).map_err(|e| e.to_string())?;
    let day = publish::today();
    let (mut found, names) = takedowns::game_lines(&dats, system, game.trim(), r#ref.trim(), &day);
    if !why.trim().is_empty() {
        for t in &mut found {
            t.why = why.trim().replace(['\t', '\n', '\r'], " ");
        }
    }
    let lines: Vec<String> = found.iter().map(takedowns::Takedown::line).collect();
    Ok(json!({ "lines": lines, "matched_entries": names }))
}
