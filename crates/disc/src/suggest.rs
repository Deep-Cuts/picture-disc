//! `picture-disc dev suggest`: deterministic suggestions.tsv generation from capture reports.
//!
//! Reads `<work>/takes/<system>/<xx>/<sha1>.json` (post-`capture` and post-`dev more`) and emits a
//! validated `suggestions.tsv`. When a dump has fewer than `want` kept gameplay takes and
//! substitution is enabled (the default), remaining slots are filled with clean rejected
//! title/story gameplay candidates and alternate title takes ranked richest-first (`detail`).
//! Keeping substitution here instead of in `capture` leaves `report["takes"]` truthful for
//! `dev more` and `verdicts replay`.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::takes;
use crate::verdicts::{self, Verdict};

/// Default number of gameplay picks desired per dump.
pub const DEFAULT_WANT: usize = takes::SNAPS;

/// Reject reasons that must never be substituted into gameplay.
const BLOCKED_REASONS: [&str; 5] = ["boot", "wrong", "blank", "unstable", "fade"];

/// Options for `dev suggest`.
pub struct Options {
    pub work: PathBuf,
    pub system: String,
    pub only: BTreeSet<String>,
    pub out: PathBuf,
    pub merge: bool,
    pub want: usize,
    pub raw: bool,
    pub day: String,
}

fn is_clean_facts(facts: &Value) -> bool {
    !["utility", "title_prompt", "noise", "machine", "partial"].iter().any(|k| takes::truthy(facts.get(*k)))
}

fn is_by_hand(item: &Value) -> bool {
    item["how"].as_str() == Some("by hand") || item["source"].as_str() == Some("by hand")
}

/// An Amiga frame of play that is a page of words (takes::COMPUTER_LETTERS): a capture turns it
/// down, and a report from before that rule may hold it.
fn computer_text(item: &Value) -> bool {
    !is_by_hand(item) && takes::truthy(item["facts"].get("computer")) && takes::is_text(&item["facts"], "snap")
}

/// Give the takes and rejects of an Amiga report the `computer` and `parser` facts a capture
/// now records.
fn mark_computer(report: &mut Value, system: &str, sha1: &str) {
    let parser = takes::parser_game(sha1);
    if system != "amiga" {
        return;
    }
    for key in ["takes", "rejects"] {
        for item in report[key].as_array_mut().into_iter().flatten() {
            if let Some(facts) = item["facts"].as_object_mut() {
                facts.insert("computer".into(), true.into());
                if parser {
                    facts.insert("parser".into(), true.into());
                }
            }
        }
    }
}

fn metric(facts: &Value, key: &str, default: f64) -> f64 {
    facts.get(key).and_then(Value::as_f64).unwrap_or(default)
}

fn sorted_reasons(item: &Value) -> Vec<&str> {
    let mut rs: Vec<&str> = item["reasons"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    rs.sort_unstable();
    rs
}

fn verdict(system: &str, sha1: &str, kind: &str, take: &str, v: &str, r#ref: &str, day: &str) -> Verdict {
    Verdict {
        system: system.to_string(),
        sha1: sha1.to_string(),
        kind: kind.to_string(),
        take: take.to_string(),
        verdict: v.to_string(),
        reason: String::new(),
        r#ref: r#ref.to_string(),
        day: day.to_string(),
    }
}

/// Produce suggestion verdict lines for a single capture report.
pub fn suggest_report(report: &Value, system: &str, sha1: &str, want: usize, substitute: bool, day: &str) -> Vec<Verdict> {
    let takes_arr = report["takes"].as_array().map_or(&[][..], Vec::as_slice);
    let rejects_arr = report["rejects"].as_array().map_or(&[][..], Vec::as_slice);

    let mut title_items: Vec<(u64, &Value)> = takes_arr
        .iter()
        .filter(|t| t["kind"].as_str() == Some("title") && (is_by_hand(t) || is_clean_facts(&t["facts"])))
        .map(|t| (t["rank"].as_u64().unwrap_or(u64::MAX), t))
        .collect();
    title_items.sort_by_key(|(rank, _)| *rank);

    let mut title_id = title_items.iter().find_map(|(_, t)| t["take"].as_str().filter(|s| !s.is_empty()).map(String::from));

    let mut snap_items: Vec<(u64, &Value)> = takes_arr
        .iter()
        .filter(|t| t["kind"].as_str() == Some("snap") && (is_by_hand(t) || is_clean_facts(&t["facts"])))
        .filter(|t| !computer_text(t))
        .map(|t| (t["rank"].as_u64().unwrap_or(u64::MAX), t))
        .collect();
    snap_items.sort_by_key(|(rank, _)| *rank);

    if title_id.is_none() && substitute {
        let mut dup_cands: Vec<(f64, f64, u64, String)> = Vec::new();
        for r in rejects_arr {
            if r["kind"].as_str() != Some("snap") {
                continue;
            }
            let Some(id) = r["take"].as_str().filter(|s| !s.is_empty()) else { continue };
            if sorted_reasons(r).as_slice() != ["duplicate"] {
                continue;
            }
            let facts = &r["facts"];
            if !is_clean_facts(facts) {
                continue;
            }
            let bg = metric(facts, "bg", 1.0);
            let detail = metric(facts, "detail", 0.0);
            let colours = metric(facts, "colours", 0.0);
            if bg < 0.90 && detail >= 0.025 && colours >= 2.0 {
                let score = r["score"].as_f64().unwrap_or(0.0);
                let frame = r["frame"].as_u64().unwrap_or(u64::MAX);
                dup_cands.push((detail, score, frame, id.to_string()));
            }
        }
        dup_cands.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
        title_id = dup_cands
            .into_iter()
            .next()
            .map(|(_, _, _, id)| id)
            .or_else(|| snap_items.get(want).and_then(|(_, t)| t["take"].as_str().filter(|s| !s.is_empty()).map(String::from)))
            .or_else(|| snap_items.first().and_then(|(_, t)| t["take"].as_str().filter(|s| !s.is_empty()).map(String::from)));
    }

    let mut out = Vec::new();
    let mut used: BTreeSet<String> = BTreeSet::new();
    match &title_id {
        Some(id) => {
            used.insert(id.clone());
            out.push(verdict(system, sha1, "title", id, "best", "", day));
        }
        None => {
            out.push(verdict(system, sha1, "title", "*", "none", "", day));
        }
    }

    let mut snaps: Vec<String> = Vec::new();
    for (_, t) in snap_items {
        if snaps.len() >= want {
            break;
        }
        if let Some(id) = t["take"].as_str().filter(|s| !s.is_empty()) {
            if used.insert(id.to_string()) {
                snaps.push(id.to_string());
            }
        }
    }

    if substitute && snaps.len() < want {
        let zero_snaps = snaps.is_empty();
        let basic_ok = |facts: &Value, min_detail: f64, min_colours: f64, max_bg: f64| {
            if !is_clean_facts(facts) {
                return false;
            }
            let bg = metric(facts, "bg", 1.0);
            let detail = metric(facts, "detail", 0.0);
            let colours = metric(facts, "colours", 0.0);
            let eff_bg = if zero_snaps { max_bg.min(0.85) } else { max_bg };
            let eff_det = if zero_snaps { min_detail.max(0.05) } else { min_detail };
            bg < eff_bg && detail >= eff_det && colours >= min_colours
        };

        let mut cands: Vec<(u8, f64, f64, u64, String)> = Vec::new();
        for r in rejects_arr {
            if r["kind"].as_str() != Some("snap") {
                continue;
            }
            let Some(id) = r["take"].as_str().filter(|s| !s.is_empty()) else { continue };
            if used.contains(id) || computer_text(r) {
                continue;
            }
            let reasons = sorted_reasons(r);
            if reasons.iter().any(|x| BLOCKED_REASONS.contains(x)) {
                continue;
            }
            let facts = &r["facts"];
            let prio = match reasons.as_slice() {
                ["title"] if basic_ok(facts, 0.025, 2.0, 0.90) => Some(0),
                ["story"] if basic_ok(facts, 0.025, 2.0, 0.90) => Some(2),
                ["still", "story"] if basic_ok(facts, 0.025, 2.0, 0.90) => Some(3),
                ["story", "text"] if basic_ok(facts, 0.025, 2.0, 0.85) => Some(4),
                ["still", "title"] if basic_ok(facts, 0.025, 2.0, 0.85) => Some(5),
                _ => None,
            };
            if let Some(p) = prio {
                let detail = metric(facts, "detail", 0.0);
                let score = r["score"].as_f64().unwrap_or(0.0);
                let frame = r["frame"].as_u64().unwrap_or(u64::MAX);
                cands.push((p, detail, score, frame, id.to_string()));
            }
        }

        for (_, t) in &title_items {
            let Some(id) = t["take"].as_str().filter(|s| !s.is_empty()) else { continue };
            if used.contains(id) || computer_text(t) {
                continue;
            }
            let facts = &t["facts"];
            if !basic_ok(facts, 0.035, 3.0, 0.90) {
                continue;
            }
            let filled = metric(facts, "filled", 0.0);
            let glyphs = metric(facts, "glyphs", 0.0);
            if t["how"].as_str() == Some("first screen left") && filled > 0.0 && glyphs * 10.0 >= filled * 8.0 {
                continue;
            }
            let detail = metric(facts, "detail", 0.0);
            let score = t["score"].as_f64().unwrap_or(0.0);
            let frame = t["frame"].as_u64().unwrap_or(u64::MAX);
            cands.push((1, detail, score, frame, id.to_string()));
        }

        cands.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then(b.2.total_cmp(&a.2)).then(a.3.cmp(&b.3)).then(a.4.cmp(&b.4)));

        for (_, _, _, _, id) in cands {
            if snaps.len() >= want {
                break;
            }
            if used.insert(id.clone()) {
                snaps.push(id);
            }
        }
    }

    if snaps.is_empty() {
        out.push(verdict(system, sha1, "snap", "*", "none", "", day));
    } else {
        for (i, id) in snaps.into_iter().enumerate() {
            if i == 0 {
                out.push(verdict(system, sha1, "snap", &id, "best", "", day));
            } else {
                let place = format!("@{}", i + 1);
                out.push(verdict(system, sha1, "snap", &id, "ok", &place, day));
            }
        }
    }
    out
}

/// Take out the takes and rejects that show a known bad screen, so none is picked or substituted.
fn drop_known_screens(report: &mut Value, screens: &[(String, String)]) {
    for key in ["takes", "rejects"] {
        if let Some(items) = report[key].as_array_mut() {
            items.retain(|t| takes::known_screen(&t["facts"], screens).is_none());
        }
    }
}

/// Parse a `--list` file containing plain SHA-1 lines or `<system>\t<sha1>` review list lines.
pub fn parse_list(text: &str, system: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        match cols.as_slice() {
            [sha1] => {
                out.insert((*sha1).to_string());
            }
            [sys, sha1, ..] if *sys == system => {
                out.insert((*sha1).to_string());
            }
            _ => {}
        }
    }
    out
}

fn report_paths_for(work: &Path, system: &str, only: &BTreeSet<String>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in std::fs::read_dir(work.join("takes").join(system)).into_iter().flatten().flatten() {
        for entry in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "json")
                && (only.is_empty() || p.file_stem().is_some_and(|s| only.contains(&*s.to_string_lossy())))
            {
                out.push(p);
            }
        }
    }
    out.sort();
    if only.is_empty() {
        let later = crate::games::later_reports(work, system);
        out.retain(|p| !p.file_stem().is_some_and(|s| later.contains(&*s.to_string_lossy())));
    }
    out
}

/// Generate `suggestions.tsv` for all matching reports of `opts.system`.
pub fn suggest(opts: &Options, out: &mut dyn Write) -> i32 {
    let reports = report_paths_for(&opts.work, &opts.system, &opts.only);
    if reports.is_empty() {
        eprintln!("dev suggest: no reports found under {}", opts.work.join("takes").join(&opts.system).display());
        return 2;
    }

    let mut generated = Vec::new();
    let mut dumps: BTreeSet<(String, String)> = BTreeSet::new();
    let (mut processed, mut full_count, mut none_count, mut substituted_total) = (0usize, 0usize, 0usize, 0usize);

    let screens = verdicts::screens(&opts.work, &opts.system);
    for path in &reports {
        let sha1 = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("dev suggest: {}: {e}", path.display());
                return 2;
            }
        };
        let mut report: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("dev suggest: {}: {e}", path.display());
                return 2;
            }
        };
        if report["ok"] != true {
            continue;
        }
        let kept_snaps = report["takes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["kind"].as_str() == Some("snap") && is_clean_facts(&t["facts"]))
            .filter_map(|t| t["take"].as_str())
            .count()
            .min(opts.want);
        mark_computer(&mut report, &opts.system, &sha1);
        drop_known_screens(&mut report, &screens);
        let lines = suggest_report(&report, &opts.system, &sha1, opts.want, !opts.raw, &opts.day);
        let snap_lines: Vec<&Verdict> = lines.iter().filter(|v| v.kind == "snap").collect();
        let picked_snaps = snap_lines.iter().filter(|v| v.verdict != "none").count();
        if picked_snaps == 0 {
            none_count += 1;
        } else if picked_snaps >= opts.want {
            full_count += 1;
        }
        substituted_total += picked_snaps.saturating_sub(kept_snaps);
        dumps.insert((opts.system.clone(), sha1));
        generated.extend(lines);
        processed += 1;
    }

    let final_lines = if opts.merge && opts.out.is_file() {
        let existing = match verdicts::read(&opts.out) {
            Ok(vs) => vs,
            Err(e) => {
                eprintln!("dev suggest: {e}");
                return 2;
            }
        };
        verdicts::merge(&existing, &generated, &dumps)
    } else {
        generated
    };

    let issues = verdicts::check(&final_lines, None);
    if !issues.is_empty() {
        for i in &issues {
            eprintln!("dev suggest: check: {i}");
        }
        return 2;
    }

    if let Err(e) = verdicts::write(&opts.out, &final_lines) {
        eprintln!("dev suggest: {}: {e}", opts.out.display());
        return 2;
    }

    let _ = writeln!(
        out,
        "suggest ({}): {processed} dumps, {full_count} with {want} snaps, {none_count} with none, {substituted_total} substituted",
        opts.system,
        want = opts.want
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SHA1: &str = "0123456789abcdef0123456789abcdef01234567";
    const OTHER_SHA1: &str = "fedcba9876543210fedcba9876543210fedcba98";
    const DAY: &str = "2026-12-21";

    #[allow(clippy::too_many_arguments)]
    fn item(kind: &str, take: &str, rank: u64, frame: u64, reasons: &[&str], bg: f64, detail: f64, colours: u64) -> Value {
        json!({
            "kind": kind,
            "take": take,
            "rank": rank,
            "frame": frame,
            "score": 0.5,
            "reasons": reasons,
            "facts": {
                "bg": bg,
                "detail": detail,
                "colours": colours,
                "glyphs": 10,
                "filled": 100
            }
        })
    }

    fn snap_picks(lines: &[Verdict]) -> Vec<(&str, &str, &str)> {
        lines.iter().filter(|v| v.kind == "snap").map(|v| (v.take.as_str(), v.verdict.as_str(), v.r#ref.as_str())).collect()
    }

    #[test]
    fn full_four_snap_report_is_untouched() {
        let report = json!({
            "ok": true,
            "takes": [
                item("title", "t1", 1, 100, &[], 0.5, 0.2, 8),
                item("title", "t2", 2, 150, &[], 0.4, 0.3, 8),
                item("snap", "s1", 1, 200, &[], 0.5, 0.2, 8),
                item("snap", "s2", 2, 250, &[], 0.5, 0.2, 8),
                item("snap", "s3", 3, 300, &[], 0.5, 0.2, 8),
                item("snap", "s4", 4, 350, &[], 0.5, 0.2, 8),
            ],
            "rejects": [
                item("snap", "r_title", 0, 120, &["title"], 0.4, 0.3, 8),
            ]
        });
        let lines = suggest_report(&report, "c64", SHA1, 4, true, DAY);
        assert_eq!(snap_picks(&lines), [("s1", "best", ""), ("s2", "ok", "@2"), ("s3", "ok", "@3"), ("s4", "ok", "@4")]);
        assert!(verdicts::check(&lines, Some("c64")).is_empty());
    }

    #[test]
    fn short_report_substitutes_in_priority_and_detail_order() {
        let mut first_text = item("title", "t_text", 2, 110, &[], 0.6, 0.4, 4);
        first_text["how"] = json!("first screen left");
        first_text["facts"]["glyphs"] = json!(85);
        first_text["facts"]["filled"] = json!(100);

        let report = json!({
            "ok": true,
            "takes": [
                item("title", "t1", 1, 100, &[], 0.5, 0.2, 8),
                first_text,
                item("title", "t_sparse", 3, 120, &[], 0.8, 0.04, 4),
                item("title", "t_rich", 4, 130, &[], 0.4, 0.25, 8),
                item("snap", "s1", 1, 200, &[], 0.5, 0.2, 8),
            ],
            "rejects": [
                item("snap", "r_title_still", 0, 140, &["title", "still"], 0.7, 0.1, 4),
                item("snap", "r_story_text", 0, 150, &["story", "text"], 0.7, 0.1, 4),
                item("snap", "r_story_still", 0, 160, &["story", "still"], 0.7, 0.1, 4),
                item("snap", "r_story", 0, 170, &["story"], 0.7, 0.1, 4),
                item("snap", "r_title", 0, 180, &["title"], 0.7, 0.1, 4),
            ]
        });

        let lines = suggest_report(&report, "zx", SHA1, 6, true, DAY);
        assert_eq!(
            snap_picks(&lines),
            [
                ("s1", "best", ""),
                ("r_title", "ok", "@2"),
                ("t_rich", "ok", "@3"),
                ("t_sparse", "ok", "@4"),
                ("r_story", "ok", "@5"),
                ("r_story_still", "ok", "@6"),
            ]
        );
        let lines7 = suggest_report(&report, "zx", SHA1, 8, true, DAY);
        assert_eq!(snap_picks(&lines7)[6], ("r_story_text", "ok", "@7"));
        assert_eq!(snap_picks(&lines7)[7], ("r_title_still", "ok", "@8"));
        assert!(verdicts::check(&lines7, Some("zx")).is_empty());
    }

    #[test]
    fn skips_title_duplicate_dirty_facts_and_blocked_reasons() {
        let mut dirty_util = item("snap", "r_util", 0, 100, &["title"], 0.5, 0.2, 4);
        dirty_util["facts"]["utility"] = json!(true);
        let mut dirty_prompt = item("snap", "r_prompt", 0, 110, &["title"], 0.5, 0.2, 4);
        dirty_prompt["facts"]["title_prompt"] = json!(true);
        let mut dirty_noise = item("snap", "r_noise", 0, 120, &["title"], 0.5, 0.2, 4);
        dirty_noise["facts"]["noise"] = json!(true);
        let mut dirty_mach = item("snap", "r_mach", 0, 130, &["title"], 0.5, 0.2, 4);
        dirty_mach["facts"]["machine"] = json!(true);
        let mut dirty_part = item("snap", "r_part", 0, 140, &["title"], 0.5, 0.2, 4);
        dirty_part["facts"]["partial"] = json!(true);

        let report = json!({
            "ok": true,
            "takes": [
                item("title", "same_id", 1, 50, &[], 0.5, 0.2, 8),
                item("snap", "same_id", 1, 50, &[], 0.5, 0.2, 8),
                item("snap", "s_ok", 2, 200, &[], 0.5, 0.2, 8),
            ],
            "rejects": [
                item("snap", "same_id", 0, 50, &["title"], 0.5, 0.2, 8),
                dirty_util,
                dirty_prompt,
                dirty_noise,
                dirty_mach,
                dirty_part,
                item("snap", "r_boot", 0, 150, &["title", "boot"], 0.5, 0.2, 8),
                item("snap", "r_wrong", 0, 160, &["title", "wrong"], 0.5, 0.2, 8),
                item("snap", "r_blank", 0, 170, &["title", "blank"], 0.5, 0.2, 8),
                item("snap", "r_unst", 0, 180, &["title", "unstable"], 0.5, 0.2, 8),
                item("snap", "r_fade", 0, 190, &["title", "fade"], 0.5, 0.2, 8),
            ]
        });

        let lines = suggest_report(&report, "c64", SHA1, 4, true, DAY);
        assert_eq!(snap_picks(&lines), [("s_ok", "best", "")]);
    }

    #[test]
    fn zero_snap_requires_rich_substitute() {
        let rich = json!({
            "ok": true,
            "takes": [item("title", "t1", 1, 50, &[], 0.5, 0.2, 8)],
            "rejects": [item("snap", "r_rich", 0, 100, &["title"], 0.60, 0.10, 4)]
        });
        assert_eq!(snap_picks(&suggest_report(&rich, "c64", SHA1, 4, true, DAY)), [("r_rich", "best", "")]);

        let sparse = json!({
            "ok": true,
            "takes": [item("title", "t1", 1, 50, &[], 0.5, 0.2, 8)],
            "rejects": [item("snap", "r_sparse", 0, 100, &["title"], 0.88, 0.03, 4)]
        });
        assert_eq!(snap_picks(&suggest_report(&sparse, "c64", SHA1, 4, true, DAY)), [("*", "none", "")]);
    }

    #[test]
    fn raw_mode_disables_substitution() {
        let report = json!({
            "ok": true,
            "takes": [
                item("title", "t1", 1, 50, &[], 0.5, 0.2, 8),
                item("title", "t2", 2, 80, &[], 0.4, 0.25, 8),
                item("snap", "s1", 1, 200, &[], 0.5, 0.2, 8),
            ],
            "rejects": [item("snap", "r_title", 0, 100, &["title"], 0.5, 0.2, 8)]
        });
        assert_eq!(snap_picks(&suggest_report(&report, "c64", SHA1, 4, false, DAY)), [("s1", "best", "")]);
    }

    #[test]
    fn suggest_merge_preserves_other_systems_and_dumps() {
        let dir = crate::run::temp_dir("pd-suggest-test-").expect("temp dir");
        let rep_dir = dir.join("takes").join("c64").join(&SHA1[..2]);
        std::fs::create_dir_all(&rep_dir).expect("mkdir");
        let report = json!({
            "ok": true,
            "takes": [
                item("title", "t1", 1, 50, &[], 0.5, 0.2, 8),
                item("snap", "s1", 1, 200, &[], 0.5, 0.2, 8),
            ],
            "rejects": [item("snap", "r_story", 0, 120, &["story"], 0.6, 0.1, 4)]
        });
        std::fs::write(rep_dir.join(format!("{SHA1}.json")), report.to_string()).expect("write report");

        let out_path = dir.join("suggestions.tsv");
        let existing = vec![
            verdict("zx", OTHER_SHA1, "title", "zt1", "best", "", DAY),
            verdict("c64", OTHER_SHA1, "snap", "cs1", "best", "", DAY),
            verdict("c64", SHA1, "snap", "old_take", "best", "", DAY),
        ];
        verdicts::write(&out_path, &existing).expect("write existing");

        let opts = Options {
            work: dir.clone(),
            system: "c64".into(),
            only: BTreeSet::new(),
            out: out_path.clone(),
            merge: true,
            want: 4,
            raw: false,
            day: DAY.into(),
        };
        let mut buf = Vec::new();
        assert_eq!(suggest(&opts, &mut buf), 0);
        let merged = verdicts::read(&out_path).expect("read merged");
        assert!(verdicts::check(&merged, None).is_empty());
        assert!(merged.iter().any(|v| v.system == "zx" && v.sha1 == OTHER_SHA1 && v.take == "zt1"));
        assert!(merged.iter().any(|v| v.system == "c64" && v.sha1 == OTHER_SHA1 && v.take == "cs1"));
        assert!(!merged.iter().any(|v| v.sha1 == SHA1 && v.take == "old_take"));
        assert!(merged.iter().any(|v| v.sha1 == SHA1 && v.take == "s1" && v.verdict == "best"));
        assert!(merged.iter().any(|v| v.sha1 == SHA1 && v.take == "r_story" && v.r#ref == "@2"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_list_accepts_plain_and_system_tab_sha1_lines() {
        let text = concat!(
            "# comment\n",
            "\n",
            "0123456789abcdef0123456789abcdef01234567\n",
            "c64\tfedcba9876543210fedcba9876543210fedcba98\n",
            "zx\taaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        );
        let got = parse_list(text, "c64");
        assert_eq!(got, BTreeSet::from([SHA1.to_string(), OTHER_SHA1.to_string()]));
    }

    #[test]
    fn no_title_falls_back_to_duplicate_or_gameplay_snap() {
        let with_dup = json!({
            "ok": true,
            "takes": [
                item("snap", "s1", 1, 200, &[], 0.5, 0.2, 8),
                item("snap", "s2", 2, 250, &[], 0.5, 0.2, 8),
                item("snap", "s3", 3, 300, &[], 0.5, 0.2, 8),
                item("snap", "s4", 4, 350, &[], 0.5, 0.2, 8),
            ],
            "rejects": [
                item("snap", "d_low", 0, 120, &["duplicate"], 0.6, 0.08, 4),
                item("snap", "d_hi", 0, 150, &["duplicate"], 0.5, 0.25, 8),
            ]
        });
        let lines_dup = suggest_report(&with_dup, "zx", SHA1, 4, true, DAY);
        let t_dup: Vec<&str> = lines_dup.iter().filter(|v| v.kind == "title").map(|v| v.take.as_str()).collect();
        assert_eq!(t_dup, ["d_hi"]);
        assert_eq!(snap_picks(&lines_dup), [("s1", "best", ""), ("s2", "ok", "@2"), ("s3", "ok", "@3"), ("s4", "ok", "@4")]);
        assert!(verdicts::check(&lines_dup, Some("zx")).is_empty());

        let no_dup = json!({
            "ok": true,
            "takes": [
                item("snap", "s1", 1, 200, &[], 0.5, 0.2, 8),
                item("snap", "s2", 2, 250, &[], 0.5, 0.2, 8),
                item("snap", "s3", 3, 300, &[], 0.5, 0.2, 8),
                item("snap", "s4", 4, 350, &[], 0.5, 0.2, 8),
            ],
            "rejects": []
        });
        let lines_nodup = suggest_report(&no_dup, "c64", SHA1, 4, true, DAY);
        let t_nodup: Vec<&str> = lines_nodup.iter().filter(|v| v.kind == "title").map(|v| v.take.as_str()).collect();
        assert_eq!(t_nodup, ["s1"]);
        assert_eq!(snap_picks(&lines_nodup), [("s2", "best", ""), ("s3", "ok", "@2"), ("s4", "ok", "@3")]);
        assert!(verdicts::check(&lines_nodup, Some("c64")).is_empty());

        let lines_raw = suggest_report(&with_dup, "zx", SHA1, 4, false, DAY);
        let t_raw: Vec<(&str, &str)> =
            lines_raw.iter().filter(|v| v.kind == "title").map(|v| (v.take.as_str(), v.verdict.as_str())).collect();
        assert_eq!(t_raw, [("*", "none")]);
        assert_eq!(snap_picks(&lines_raw), [("s1", "best", ""), ("s2", "ok", "@2"), ("s3", "ok", "@3"), ("s4", "ok", "@4")]);
    }

    #[test]
    fn keeps_by_hand_takes_despite_noise_flag() {
        let mut hand_title = item("title", "ht", 1, 100, &[], 0.5, 0.28, 12);
        hand_title["how"] = json!("by hand");
        hand_title["facts"]["noise"] = json!(true);
        let mut hand_snap = item("snap", "hs4", 4, 400, &[], 0.5, 0.2, 10);
        hand_snap["source"] = json!("by hand");
        hand_snap["facts"]["noise"] = json!(true);
        let rep = json!({
            "ok": true,
            "takes": [
                hand_title,
                item("snap", "s1", 1, 200, &[], 0.5, 0.2, 8),
                item("snap", "s2", 2, 250, &[], 0.5, 0.2, 8),
                item("snap", "s3", 3, 300, &[], 0.5, 0.2, 8),
                hand_snap,
            ],
            "rejects": []
        });
        let lines = suggest_report(&rep, "c64", SHA1, 4, true, DAY);
        let titles: Vec<&str> = lines.iter().filter(|v| v.kind == "title").map(|v| v.take.as_str()).collect();
        assert_eq!(titles, ["ht"]);
        assert_eq!(snap_picks(&lines), [("s1", "best", ""), ("s2", "ok", "@2"), ("s3", "ok", "@3"), ("hs4", "ok", "@4")]);
        assert!(verdicts::check(&lines, Some("c64")).is_empty());
    }
}
