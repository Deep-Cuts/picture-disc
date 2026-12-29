//! Optional sibling integration with Liner Notes (`DC-01`) and publishing/takedown previews.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};

use crate::adult;
use crate::publish;
use crate::rotate;
use crate::takedowns;
use crate::verdicts;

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
            let reachable = agent.get(&format!("{base}/api/settings")).header("User-Agent", "picture-disc").call().is_ok()
                || agent.get(&format!("{base}/")).header("User-Agent", "picture-disc").call().is_ok();
            let mut missing_count: Option<u64> = None;
            let mut missing_by_system: BTreeMap<String, u64> = BTreeMap::new();
            if reachable {
                if let Ok(mut resp) = agent.get(&format!("{base}/api/missing?limit=1")).header("User-Agent", "picture-disc").call() {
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
                }
            }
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

/// Compute live `--own` publish diff, `refused.tsv` summary, and optional `masters` gate status.
pub fn publish_diff(work: &Path, frames_out: Option<&Path>, masters: Option<&Path>) -> Value {
    let existing = frames_out.map(read_index_takes).unwrap_or_default();
    let marks_path = work.join("verdicts.tsv");
    let marks = if marks_path.is_file() { verdicts::read(&marks_path).unwrap_or_default() } else { Vec::new() };
    let adult_count = adult::read(&work.join("adult.tsv")).map_or(0, |v| v.len());
    let rotate_count = rotate::read(&work.join("rotate.tsv")).map_or(0, |v| v.len());

    // Estimate publishable takes from reports + verdicts (without rewriting files).
    let mut bad_keys: HashSet<(String, String, String, String)> = HashSet::new();
    let mut none_kinds: HashSet<(String, String, String)> = HashSet::new();
    for v in &marks {
        if v.verdict == "bad" {
            bad_keys.insert(v.key());
        } else if v.verdict == "none" {
            none_kinds.insert((v.system.clone(), v.sha1.clone(), v.kind.clone()));
        }
    }
    let mut candidate_takes = HashSet::new();
    for r in publish::reports(work, None) {
        let (Some(sys), Some(sha)) = (r.get("system").and_then(Value::as_str), r.get("sha1").and_then(Value::as_str)) else {
            continue;
        };
        if crate::exclude::built_in(sha) {
            continue;
        }
        for t in r.get("takes").and_then(Value::as_array).into_iter().flatten() {
            let (Some(kind), Some(take)) = (t.get("kind").and_then(Value::as_str), t.get("take").and_then(Value::as_str)) else {
                continue;
            };
            if none_kinds.contains(&(sys.into(), sha.into(), kind.into()))
                || bad_keys.contains(&(sys.into(), sha.into(), kind.into(), take.into()))
            {
                continue;
            }
            candidate_takes.insert((sys.to_string(), sha.to_string(), take.to_string()));
        }
    }
    let new_takes = candidate_takes.difference(&existing).count();
    let removed_takes = existing.difference(&candidate_takes).count();

    // Refused.tsv breakdown.
    let mut refused_by: BTreeMap<String, u64> = BTreeMap::new();
    if let Ok(rows) = publish::read_refused(work) {
        for r in rows {
            *refused_by.entry(r[4].clone()).or_insert(0) += 1;
        }
    }

    // Optional masters fair-use README and withdrawn.tsv check.
    let masters_info = match masters.filter(|p| p.is_dir()) {
        Some(repo) => {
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
            json!({
                "configured": true,
                "path": repo.display().to_string(),
                "fair_use_ok": framing_issues.is_empty(),
                "fair_use_issues": framing_issues,
                "withdrawn_count": withdrawn_count,
                "withdrawn_issues": withdrawn_issues,
            })
        }
        None => json!({ "configured": false }),
    };

    json!({
        "frames_out_configured": frames_out.is_some(),
        "has_not_for_upload": frames_out.is_some_and(|d| d.join(publish::OWN).is_file()),
        "existing_takes": existing.len(),
        "candidate_takes": candidate_takes.len(),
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
