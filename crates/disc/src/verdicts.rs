//! People's verdicts on takes, and the rules run again over them (design sections 7 and 8).
//!
//! A verdict line is tab-separated: system, sha1, kind, take, verdict, reason, ref, day (`# `
//! lines are comments). `verdict` is ok, best, bad or none; `reason` is from takes::REASONS. The
//! owner's own verdicts wait in the work folder's verdicts.tsv until `picture-disc publish`
//! writes them into masters' verdicts/<system>.tsv (there under Liner Notes' system ids,
//! publish.rs).
//!
//! `check` is the list's own check (`verdicts check`, and masters' check reads the same): every
//! line parses, a file named for a system holds only that system, one line per take, no `best`
//! and `bad` on one take. A take may be marked under the other kind than the rules gave it: a
//! title screen kept as gameplay, moved to the title. Where a person put the kept takes in order,
//! `best` is the first and `@2`, `@3` in an `ok` line's ref say the places after it. `more` in a
//! ref says the takes of that kind are worth showing but the game still needs a real one (a menu
//! kept as gameplay), so a batch by game plays its next copy. `merge` is `picture-disc verdicts import`: a contact sheet's file
//! joins the work folder's list, a take's new line replacing its old one. `ranked` applies
//! verdicts to a dump's takes for publishing.
//!
//! `replay` judges every take with an ok, best or bad verdict again from the facts its dump's
//! report saved (takes::judge, with the work folder's known screens), so a rule change is
//! measured on real takes: how many bad takes the rules catch, and how many good ones they turn
//! down. A take marked bad with no reason was only left out, and one marked under the other kind
//! was moved: neither says the rules were wrong about it, so neither is judged. `duplicate` depends on the takes around it and isn't replayed; a take judged only a
//! duplicate counts as passing.
//!
//! Takes marked `boot` add their screens to the known bad ones (screens/<system>.tsv).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::json::py_repr;
use crate::{batch, complete, exclude, gallery, publish, reasons, sheet, systems, takes};

pub const KINDS: [&str; 2] = ["title", "snap"];
pub const VERDICTS: [&str; 4] = ["ok", "best", "bad", "none"];
pub const HEADER: &str = "# Picture Disc verdicts, format 1: system, sha1, kind, take, verdict, reason, ref, day";
/// A contact sheet's file names the dumps it showed: system:sha1, space-separated.
pub const SHEET: &str = "# sheet: ";
pub const SCREENS_HEADER: &str = "# Known bad screens: coarse signature, name (design section 7)\n";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Verdict {
    pub system: String,
    pub sha1: String,
    pub kind: String,
    pub take: String,
    pub verdict: String,
    pub reason: String,
    pub r#ref: String,
    pub day: String,
}

impl Verdict {
    /// What one line is about: a take, or every take of a kind (`none`, take `*`).
    pub fn key(&self) -> (String, String, String, String) {
        (self.system.clone(), self.sha1.clone(), self.kind.clone(), self.take.clone())
    }

    /// The place a person gave a take among its kind's: 1 for `best`, n for `@n` in the ref.
    pub fn place(&self) -> Option<usize> {
        if self.verdict == "best" {
            return Some(1);
        }
        self.r#ref.split_whitespace().find_map(|w| w.strip_prefix('@')?.parse().ok())
    }

    /// Whether a good take's kind still needs a real one (`more` in the ref).
    pub fn more(&self) -> bool {
        matches!(self.verdict.as_str(), "ok" | "best") && self.r#ref.split_whitespace().any(|w| w == "more")
    }

    pub fn line(&self) -> String {
        [&self.system, &self.sha1, &self.kind, &self.take, &self.verdict, &self.reason, &self.r#ref, &self.day]
            .map(String::as_str)
            .join("\t")
    }
}

/// The verdict lines of a text, `path` naming it in an error. Err names the first bad line.
pub fn parse(text: &str, path: &str) -> Result<Vec<Verdict>, String> {
    let mut out = Vec::with_capacity(text.len() / 80);
    for (n, line) in py_lines(text).into_iter().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.split('\t');
        let c0 = it.next().unwrap_or("");
        let c1 = it.next().unwrap_or("");
        let c2 = it.next().unwrap_or("");
        let c3 = it.next().unwrap_or("");
        let c4 = it.next().unwrap_or("");
        let c5 = it.next().unwrap_or("");
        let c6 = it.next().unwrap_or("");
        let c7 = it.next().unwrap_or("");
        let wide = it.next().is_some();
        let sha_ok = (c1.is_ascii() && c1.len() == 40) || c1.chars().count() == 40;
        if wide
            || !sha_ok
            || !KINDS.contains(&c2)
            || !VERDICTS.contains(&c4)
            || (!c5.is_empty() && !takes::REASONS.contains(&c5))
            || c3.is_empty()
            || (c3 == "*") != (c4 == "none")
        {
            return Err(format!("{path}:{}: not a verdict line: {}", n + 1, py_repr(line)));
        }
        out.push(Verdict {
            system: c0.to_string(),
            sha1: c1.to_string(),
            kind: c2.to_string(),
            take: c3.to_string(),
            verdict: c4.to_string(),
            reason: c5.to_string(),
            r#ref: c6.to_string(),
            day: c7.to_string(),
        });
    }
    Ok(out)
}

/// str.splitlines(): lines split at \n, \r\n, \r and the other breaks Python counts.
pub fn py_lines(text: &str) -> Vec<&str> {
    let mut out = Vec::with_capacity(text.len() / 64 + 1);
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut start = 0;
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if b < 0x80 {
            if matches!(b, b'\n' | b'\r' | 0x0b | 0x0c | 0x1c | 0x1d | 0x1e) {
                out.push(&text[start..i]);
                i += 1;
                if b == b'\r' && i < len && bytes[i] == b'\n' {
                    i += 1;
                }
                start = i;
            } else {
                i += 1;
            }
        } else {
            let c = text[i..].chars().next().expect("valid utf-8 boundary");
            let w = c.len_utf8();
            if matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}') {
                out.push(&text[start..i]);
                i += w;
                start = i;
            } else {
                i += w;
            }
        }
    }
    if start < len {
        out.push(&text[start..]);
    }
    out
}

/// The verdict lines of a file. Err names the first bad line.
pub fn read(path: &Path) -> Result<Vec<Verdict>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text, &path.display().to_string())
}

/// The (system, sha1) of every dump a contact sheet's file says it showed.
pub fn sheet_dumps(text: &str) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for line in py_lines(text) {
        if let Some(rest) = line.strip_prefix(SHEET) {
            for word in rest.split_whitespace() {
                let (system, sha1) = word.split_once(':').unwrap_or((word, ""));
                if !system.is_empty() && sha1.chars().count() == 40 {
                    out.insert((system.to_string(), sha1.to_string()));
                }
            }
        }
    }
    out
}

/// What is wrong with a verdict list beyond its lines' own shape: a line of another system
/// in a file named for one, two lines on one take, `best` and `bad` on one take.
pub fn check(lines: &[Verdict], system: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen: HashMap<(String, String, String, String), &str> = HashMap::new();
    for v in lines {
        if let Some(s) = system.filter(|s| *s != v.system) {
            out.push(format!("a {} line in the {s} list: {} {} {}", v.system, v.sha1, v.kind, v.take));
        }
        if let Some(before) = seen.get(&v.key()) {
            let both: BTreeSet<&str> = [*before, v.verdict.as_str()].into();
            let what = if both == BTreeSet::from(["best", "bad"]) { "best and bad" } else { "two lines" };
            out.push(format!("{what} on one take: {} {} {} {}", v.system, v.sha1, v.kind, v.take));
        }
        seen.insert(v.key(), &v.verdict);
    }
    out
}

/// The lines whose take is in neither its dump's report (takes and rejects) nor what was
/// contributed for it: the review pages can't show those.
pub fn missing_takes(work: &Path, lines: &[Verdict]) -> Vec<String> {
    let mut reports: HashMap<(&str, &str), BTreeSet<String>> = HashMap::new();
    let mut out = Vec::new();
    for v in lines.iter().filter(|v| v.take != "*") {
        let have = reports.entry((v.system.as_str(), v.sha1.as_str())).or_insert_with(|| {
            let report = (v.sha1.len() >= 2).then(|| crate::batch::read_report(work, &v.system, &v.sha1)).flatten();
            let merged = crate::verify::merged(work, report.as_ref(), &v.system, &v.sha1);
            let merged = merged.unwrap_or_default();
            ["takes", "rejects", "contributed"]
                .iter()
                .flat_map(|k| merged[*k].as_array().into_iter().flatten())
                .filter_map(|t| t["take"].as_str().map(String::from))
                .collect()
        });
        if !have.contains(&v.take) {
            out.push(format!("a take not in its report: {} {} {} {}", v.system, v.sha1, v.kind, v.take));
        }
    }
    out
}

/// Write a verdict list, sorted by system, dump, kind and take, whole or not at all.
pub fn write(path: &Path, lines: &[Verdict]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut sorted: Vec<&Verdict> = lines.iter().collect();
    sorted.sort_by(|a, b| (&a.system, &a.sha1, &a.kind, &a.take).cmp(&(&b.system, &b.sha1, &b.kind, &b.take))); // stable, zero-alloc
    let mut buf = String::with_capacity(HEADER.len() + 1 + sorted.len() * 96);
    buf.push_str(HEADER);
    buf.push('\n');
    for v in sorted {
        buf.push_str(&v.system);
        buf.push('\t');
        buf.push_str(&v.sha1);
        buf.push('\t');
        buf.push_str(&v.kind);
        buf.push('\t');
        buf.push_str(&v.take);
        buf.push('\t');
        buf.push_str(&v.verdict);
        buf.push('\t');
        buf.push_str(&v.reason);
        buf.push('\t');
        buf.push_str(&v.r#ref);
        buf.push('\t');
        buf.push_str(&v.day);
        buf.push('\n');
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, buf)?;
    std::fs::rename(&tmp, path)
}

/// The work folder's list after importing `new`: the old lines on `dumps` (the dumps a
/// contact sheet showed) go, and a new line replaces an old one on the same take.
pub fn merge(old: &[Verdict], new: &[Verdict], dumps: &BTreeSet<(String, String)>) -> Vec<Verdict> {
    use std::collections::HashSet;
    let dropped: HashSet<(&str, &str)> = dumps.iter().map(|(s, h)| (s.as_str(), h.as_str())).collect();
    let mut out: Vec<Verdict> = Vec::with_capacity(old.len() + new.len());
    let mut at: HashMap<(&str, &str, &str, &str), usize> = HashMap::with_capacity(old.len() + new.len());
    for v in old.iter().filter(|v| !dropped.contains(&(v.system.as_str(), v.sha1.as_str()))).chain(new) {
        let key = (v.system.as_str(), v.sha1.as_str(), v.kind.as_str(), v.take.as_str());
        if let Some(&idx) = at.get(&key) {
            out[idx] = v.clone();
        } else {
            at.insert(key, out.len());
            out.push(v.clone());
        }
    }
    out
}

/// The dumps the marks say still need a take of this kind: none of theirs fits, or the ones kept
/// only stand in for it (`more`).
pub fn needing<'a>(lines: &'a [Verdict], kind: &str) -> BTreeSet<(&'a str, &'a str)> {
    lines.iter().filter(|v| v.kind == kind && (v.verdict == "none" || v.more())).map(|v| (v.system.as_str(), v.sha1.as_str())).collect()
}

// -- screens/<system>.tsv -----------------------------------------------------------------

pub fn screens_path(work: &Path, system: &str) -> PathBuf {
    work.join("screens").join(format!("{system}.tsv"))
}

/// Known bad screens (run::read_screens): one per line, its coarse signature and a name,
/// tab-separated; # starts a comment.
pub fn read_screens(path: &Path) -> std::io::Result<Vec<(String, String)>> {
    let text = std::fs::read_to_string(path)?;
    Ok(parse_screens(&text))
}

/// The screens of a machine itself, in the binary so that every work folder and place has them.
pub fn builtin_screens(system: &str) -> Vec<(String, String)> {
    match system {
        "amiga" => parse_screens(include_str!("screens/amiga.tsv")),
        "cdtv" => parse_screens(include_str!("screens/cdtv.tsv")),
        "neogeocd" => parse_screens(include_str!("screens/neogeocd.tsv")),
        "msx" | "msx2" | "msx2p" | "msxtr" => parse_screens(include_str!("screens/msx.tsv")),
        _ => Vec::new(),
    }
}

fn parse_screens(text: &str) -> Vec<(String, String)> {
    py_lines(text)
        .into_iter()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (sig, name) = l.split_once('\t').unwrap_or((l, ""));
            let name = name.trim();
            (sig.trim().to_string(), if name.is_empty() { "known screen".to_string() } else { name.to_string() })
        })
        .collect()
}

/// A system's known bad screens: the work folder's and the binary's.
pub fn screens(work: &Path, system: &str) -> Vec<(String, String)> {
    let path = screens_path(work, system);
    let mut out = if path.is_file() { read_screens(&path).unwrap_or_default() } else { Vec::new() };
    out.extend(builtin_screens(system));
    out
}

/// Add a screen a take marked bad as `boot` showed to its system's screens/<system>.tsv,
/// named for the take. Returns the file.
pub fn add_screen(work: &Path, v: &Verdict, sig: &str) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let path = screens_path(work, &v.system);
    std::fs::create_dir_all(path.parent().expect("a folder"))?;
    let head = if path.is_file() { "" } else { SCREENS_HEADER };
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    writeln!(f, "{head}{sig}\tmarked boot on {} take {}, {}", &v.sha1[..12.min(v.sha1.len())], v.take, v.day)?;
    Ok(path)
}

// -- ranking and replaying ----------------------------------------------------------------

fn takes_of<'a>(report: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    report.get(field).and_then(Value::as_array).into_iter().flatten()
}

fn field<'a>(t: &'a Value, k: &str) -> &'a str {
    t.get(k).and_then(Value::as_str).unwrap_or("")
}

/// A dump's takes after the verdicts on them (design section 7, How they are ranked):
/// `none` drops every take of its kind, `bad` drops a take, `ok` or `best` brings back a
/// take the rules turned down (after the kept ones) or one of the other kind (after those, as
/// this kind), and `best` goes first, then the takes given a place (`@2`), in order. Each take
/// comes back with its new rank, 1 first in each kind. A contributed take comes back as a
/// turned-down one does, after them.
pub fn ranked(report: &Value, lines: &[Verdict]) -> Vec<Value> {
    let (system, sha1) = (report.get("system").and_then(Value::as_str), report.get("sha1").and_then(Value::as_str));
    let mut mine: HashMap<(&str, &str), &Verdict> = HashMap::new();
    for v in lines.iter().filter(|v| Some(v.system.as_str()) == system && Some(v.sha1.as_str()) == sha1) {
        mine.insert((&v.kind, &v.take), v);
    }
    let said = |kind: &str, take: &str| mine.get(&(kind, take)).map(|v| v.verdict.as_str());
    let good = |kind: &str, t: &Value| matches!(said(kind, field(t, "take")), Some("ok" | "best"));
    let mut out = Vec::new();
    for kind in KINDS {
        if said(kind, "*") == Some("none") {
            continue;
        }
        let mut kept: Vec<&Value> = takes_of(report, "takes").filter(|t| field(t, "kind") == kind).collect();
        kept.sort_by(|a, b| a["rank"].as_f64().unwrap_or(0.0).total_cmp(&b["rank"].as_f64().unwrap_or(0.0)));
        let back = takes_of(report, "rejects").chain(takes_of(report, "contributed")).filter(|t| field(t, "kind") == kind && good(kind, t));
        let mut these: Vec<&Value> = kept.into_iter().chain(back).filter(|t| said(kind, field(t, "take")) != Some("bad")).collect();
        for t in takes_of(report, "takes").chain(takes_of(report, "rejects")).chain(takes_of(report, "contributed")) {
            if field(t, "kind") != kind && good(kind, t) && !these.iter().any(|o| field(o, "take") == field(t, "take")) {
                these.push(t);
            }
        }
        these.sort_by_key(|t| mine.get(&(kind, field(t, "take"))).and_then(|v| v.place()).unwrap_or(usize::MAX));
        for (n, t) in these.into_iter().enumerate() {
            let mut t = t.clone();
            if let Some(o) = t.as_object_mut() {
                o.insert("rank".into(), (n + 1).into());
                o.insert("kind".into(), kind.into());
            }
            out.push(t);
        }
    }
    out
}

/// A dump's report in the work folder, None when it has none that reads.
pub fn report(work: &Path, system: &str, sha1: &str) -> Option<Value> {
    let path = work.join("takes").join(system).join(sha1.get(..2).unwrap_or(sha1)).join(format!("{sha1}.json"));
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// What `replay` found: `caught` and `missed` (bad takes the rules do and don't turn down),
/// `wrong` and `passed` (good takes they do and don't), `gone` (no report or no such take
/// in it), each take with the reasons the rules gave it.
#[derive(Debug, Default)]
pub struct Replay {
    pub caught: Vec<(Verdict, Vec<&'static str>)>,
    pub missed: Vec<(Verdict, Vec<&'static str>)>,
    pub wrong: Vec<(Verdict, Vec<&'static str>)>,
    pub passed: Vec<(Verdict, Vec<&'static str>)>,
    pub gone: Vec<(Verdict, Vec<&'static str>)>,
}

/// Judge each take with an ok, best or bad verdict again from the facts its dump's report
/// saved, with the work folder's known screens.
pub fn replay(work: &Path, lines: &[Verdict]) -> Replay {
    let mut out = Replay::default();
    let mut known: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for v in lines {
        if v.verdict == "none" || (v.verdict == "bad" && v.reason.is_empty()) {
            continue;
        }
        let r = report(work, &v.system, &v.sha1);
        let entry = r.as_ref().and_then(|r| {
            takes_of(r, "takes").chain(takes_of(r, "rejects")).find(|t| field(t, "take") == v.take && field(t, "kind") == v.kind).cloned()
        });
        let Some(entry) = entry else {
            let moved = r.as_ref().is_some_and(|r| takes_of(r, "takes").chain(takes_of(r, "rejects")).any(|t| field(t, "take") == v.take));
            if moved {
                continue;
            }
            let sent = crate::verify::contributed(work, &v.system, &v.sha1);
            if !sent.takes.iter().any(|t| field(t, "take") == v.take) {
                out.gone.push((v.clone(), Vec::new())); // a contributed take has no facts to judge: left out
            }
            continue;
        };
        let screens = known.entry(v.system.clone()).or_insert_with(|| screens(work, &v.system));
        let facts = entry.get("facts").cloned().unwrap_or(Value::Object(Default::default()));
        let reasons = takes::judge(&facts, &v.kind, screens);
        let good = v.verdict == "ok" || v.verdict == "best";
        let into = match (good, reasons.is_empty()) {
            (true, false) => &mut out.wrong,
            (true, true) => &mut out.passed,
            (false, false) => &mut out.caught,
            (false, true) => &mut out.missed,
        };
        into.push((v.clone(), reasons));
    }
    out
}

/// The takes marked bad as `boot` whose screen screens/<system>.tsv doesn't know yet, each
/// with its coarse signature (one per screen).
pub fn boot_screens(work: &Path, lines: &[Verdict]) -> Vec<(Verdict, String)> {
    let mut out = Vec::new();
    let mut known: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for v in lines {
        if v.verdict != "bad" || v.reason != "boot" {
            continue;
        }
        let Some(r) = report(work, &v.system, &v.sha1).filter(|r| takes::truthy(Some(r))) else { continue };
        let Some(entry) = takes_of(&r, "takes").chain(takes_of(&r, "rejects")).find(|t| field(t, "take") == v.take) else { continue };
        let sig = entry.get("facts").and_then(|f| f.get("screen")).filter(|s| takes::truthy(Some(s)));
        let Some(sig) = sig.and_then(Value::as_str) else { continue };
        let screens = known.entry(v.system.clone()).or_insert_with(|| screens(work, &v.system));
        if takes::known_screen(&serde_json::json!({"screen": sig}), screens).is_some() {
            continue;
        }
        screens.push((sig.to_string(), v.take.clone()));
        out.push((v.clone(), sig.to_string()));
    }
    out
}

/// Add each screen to its system's screens/<system>.tsv, named for the take it came from,
/// so capture turns it down as `boot` from then on. Returns the files written.
pub fn add_screens(work: &Path, found: &[(Verdict, String)]) -> std::io::Result<Vec<PathBuf>> {
    let mut wrote: Vec<PathBuf> = Vec::new();
    for (v, sig) in found {
        let path = add_screen(work, v, sig)?;
        if !wrote.contains(&path) {
            wrote.push(path);
        }
    }
    Ok(wrote)
}

/// Blend newer suggestion picks onto existing marks (shared by Studio review and `verdicts promote`).
/// For each kind where `suggested` has an `ok`/`best` row newer than the latest `mine` day for a
/// take not already in `mine`, replace `mine`'s non-`bad` rows for that kind with the suggested
/// ones (keeping any `bad` rows from `mine`). Returns `None` when nothing is newer.
pub fn blend_new_picks(mine: &[Verdict], suggested: &[Verdict]) -> Option<Vec<Verdict>> {
    let newest = mine.iter().map(|v| v.day.as_str()).max()?;
    let kinds: BTreeSet<&str> = suggested
        .iter()
        .filter(|s| matches!(s.verdict.as_str(), "ok" | "best") && s.day.as_str() > newest && !mine.iter().any(|v| v.take == s.take))
        .map(|s| s.kind.as_str())
        .collect();
    if kinds.is_empty() {
        return None;
    }
    let bad = |s: &Verdict| mine.iter().any(|v| v.kind == s.kind && v.take == s.take && v.verdict == "bad");
    let mut out: Vec<Verdict> = mine.iter().filter(|v| v.verdict == "bad" || !kinds.contains(v.kind.as_str())).cloned().collect();
    out.extend(suggested.iter().filter(|s| kinds.contains(s.kind.as_str()) && !bad(s)).cloned());
    Some(out)
}

#[derive(Clone, Debug, Default)]
pub struct PromoteOpts {
    pub systems: Vec<String>,
    pub include_short: bool,
    pub dry_run: bool,
    pub day: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromoteReport {
    pub promoted_ready: usize,
    pub promoted_newer: usize,
    pub closed_unmarked: usize,
    pub promoted_blocked: usize,
    pub promoted_short: usize,
    pub skipped_short: usize,
    pub skipped_settled: usize,
    pub changed_dumps: usize,
    pub total_verdicts: usize,
}

fn dedup_and_filter(lines: &[Verdict], valid_takes: &HashSet<&str>) -> Vec<Verdict> {
    let mut out: Vec<Verdict> = Vec::with_capacity(lines.len());
    let mut at: HashMap<(String, String, String, String), usize> = HashMap::with_capacity(lines.len());
    for v in lines {
        if v.take != "*" && !valid_takes.contains(v.take.as_str()) {
            continue;
        }
        let key = v.key();
        if let Some(&idx) = at.get(&key) {
            let mut next = v.clone();
            if out[idx].verdict == "bad" && next.verdict == "bad" {
                if next.reason.is_empty() && !out[idx].reason.is_empty() {
                    next.reason = out[idx].reason.clone();
                }
                if next.r#ref.is_empty() && !out[idx].r#ref.is_empty() {
                    next.r#ref = out[idx].r#ref.clone();
                }
            }
            out[idx] = next;
        } else {
            at.insert(key, out.len());
            out.push(v.clone());
        }
    }
    out
}

fn fill_unmarked_kept(r: &sheet::SlimReport, lines: &mut Vec<Verdict>, day: &str) {
    let mut covered: HashSet<(String, String)> = lines.iter().map(|v| (v.kind.clone(), v.take.clone())).collect();
    let none_kinds: HashSet<String> = lines.iter().filter(|v| v.take == "*" && v.verdict == "none").map(|v| v.kind.clone()).collect();
    for t in r.takes.iter().chain(&r.contributed) {
        let (Some(kind), Some(take)) = (t.kind.as_deref(), t.take.as_deref()) else { continue };
        let hand = matches!(t.how.as_deref(), Some("by hand" | "search"));
        if !hand && none_kinds.contains(kind) {
            continue;
        }
        if covered.insert((kind.to_string(), take.to_string())) {
            lines.push(Verdict {
                system: r.system.clone(),
                sha1: r.sha1.clone(),
                kind: kind.to_string(),
                take: take.to_string(),
                verdict: "bad".to_string(),
                reason: String::new(),
                r#ref: String::new(),
                day: day.to_string(),
            });
        }
    }
}

fn max_day(lines: &[Verdict], fallback: &str) -> String {
    lines.iter().map(|v| v.day.as_str()).filter(|d| !d.is_empty()).max().unwrap_or(fallback).to_string()
}

/// Promote ready, newer, closed, and reasoned suggestion picks into `<work>/verdicts.tsv`.
pub fn promote(work: &Path, opts: &PromoteOpts) -> Result<PromoteReport, String> {
    let fallback_day = if opts.day.is_empty() { publish::today() } else { opts.day.clone() };
    let vpath = work.join("verdicts.tsv");
    let spath = work.join("suggestions.tsv");
    let old = if vpath.is_file() { read(&vpath)? } else { Vec::new() };
    let sugg_all = if spath.is_file() { read(&spath)? } else { Vec::new() };
    let complete_set = complete::set(work);
    let reasons_map = reasons::by_game(work);
    let excluded = exclude::set(work);

    let mut mine_by: HashMap<(String, String), Vec<Verdict>> = HashMap::new();
    for v in &old {
        mine_by.entry((v.system.clone(), v.sha1.clone())).or_default().push(v.clone());
    }
    let mut sugg_by: HashMap<(String, String), Vec<Verdict>> = HashMap::new();
    for v in sugg_all {
        sugg_by.entry((v.system.clone(), v.sha1.clone())).or_default().push(v);
    }

    let filter: BTreeSet<&str> = opts.systems.iter().map(String::as_str).collect();
    let mut sys_ids: Vec<String> = std::fs::read_dir(work.join("takes"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|id| systems::get(id).is_some() && (filter.is_empty() || filter.contains(id.as_str())))
        .collect();
    sys_ids.sort();

    let mut rep = PromoteReport { total_verdicts: old.len(), ..PromoteReport::default() };
    let mut new_lines: Vec<Verdict> = Vec::new();
    let mut changed_dumps: BTreeSet<(String, String)> = BTreeSet::new();

    for sys in sys_ids {
        let mut report_paths: Vec<(String, PathBuf)> = Vec::new();
        if let Ok(shards) = std::fs::read_dir(work.join("takes").join(&sys)) {
            for shard in shards.flatten() {
                if !shard.path().is_dir() {
                    continue;
                }
                if let Ok(files) = std::fs::read_dir(shard.path()) {
                    for f in files.flatten() {
                        let name = f.file_name();
                        if let Some(stem) = name.to_str().and_then(|s| s.strip_suffix(".json")) {
                            if crate::verify::is_hex(stem, 40) {
                                report_paths.push((stem.to_ascii_lowercase(), f.path()));
                            }
                        }
                    }
                }
            }
        }
        report_paths.sort_by(|a, b| a.0.cmp(&b.0));

        for (sha1, _) in report_paths {
            if excluded.contains(&sha1) {
                continue;
            }
            let Some(merged_val) = crate::verify::merged(work, batch::read_report(work, &sys, &sha1).as_ref(), &sys, &sha1) else {
                continue;
            };
            let Ok(r) = serde_json::from_value::<sheet::SlimReport>(merged_val) else { continue };
            if !r.ok {
                continue;
            }
            let key = (sys.clone(), sha1.clone());
            let mine = mine_by.get(&key).map_or(&[][..], Vec::as_slice);
            if !mine.is_empty() && gallery::all_marked(&r, mine) {
                rep.skipped_settled += 1;
                continue;
            }
            let valid_takes: HashSet<&str> =
                r.takes.iter().chain(&r.rejects).chain(&r.contributed).filter_map(|t| t.take.as_deref()).collect();
            let sg_raw = sugg_by.get(&key).map_or(&[][..], Vec::as_slice);
            let sg = dedup_and_filter(sg_raw, &valid_takes);
            let is_complete = complete_set.contains(&key);
            let has_reason = reasons_map.contains_key(&key);

            let is_ready =
                |p: &gallery::Picks| (!p.need_title && !p.need_play) || (is_complete && !p.title.is_empty() && !p.play.is_empty());

            if mine.is_empty() {
                if sg.is_empty() {
                    continue;
                }
                let mut cand = sg;
                let p = gallery::picks(&r, &cand);
                let ready = is_ready(&p);
                if ready {
                    let day = max_day(&cand, &fallback_day);
                    fill_unmarked_kept(&r, &mut cand, &day);
                    rep.promoted_ready += 1;
                    changed_dumps.insert(key);
                    new_lines.extend(cand);
                } else if has_reason {
                    let day = max_day(&cand, &fallback_day);
                    fill_unmarked_kept(&r, &mut cand, &day);
                    rep.promoted_blocked += 1;
                    changed_dumps.insert(key);
                    new_lines.extend(cand);
                } else if opts.include_short {
                    let day = max_day(&cand, &fallback_day);
                    fill_unmarked_kept(&r, &mut cand, &day);
                    rep.promoted_short += 1;
                    changed_dumps.insert(key);
                    new_lines.extend(cand);
                } else {
                    rep.skipped_short += 1;
                }
            } else if let Some(blended) = blend_new_picks(mine, &sg) {
                let mut cand = dedup_and_filter(&blended, &valid_takes);
                let p = gallery::picks(&r, &cand);
                if is_ready(&p) || has_reason || opts.include_short {
                    let day = max_day(&cand, &fallback_day);
                    fill_unmarked_kept(&r, &mut cand, &day);
                    rep.promoted_newer += 1;
                    changed_dumps.insert(key);
                    new_lines.extend(cand);
                } else {
                    rep.skipped_short += 1;
                }
            } else {
                let has_title = mine.iter().any(|v| v.kind == "title" && matches!(v.verdict.as_str(), "ok" | "best"));
                let has_snap = mine.iter().any(|v| v.kind == "snap" && matches!(v.verdict.as_str(), "ok" | "best"));
                let has_none_or_more = mine.iter().any(|v| v.verdict == "none" || v.more());
                let explicit_ready = has_title && has_snap && !has_none_or_more;
                if explicit_ready || has_reason {
                    let mut cand = mine.to_vec();
                    let day = max_day(&cand, &fallback_day);
                    fill_unmarked_kept(&r, &mut cand, &day);
                    rep.closed_unmarked += 1;
                    changed_dumps.insert(key);
                    new_lines.extend(cand);
                } else {
                    rep.skipped_short += 1;
                }
            }
        }
    }

    let problems = check(&new_lines, None);
    if !problems.is_empty() {
        return Err(format!("promote produced invalid verdicts: {}", problems.iter().take(10).cloned().collect::<Vec<_>>().join("; ")));
    }
    rep.changed_dumps = changed_dumps.len();
    if !changed_dumps.is_empty() {
        let merged = merge(&old, &new_lines, &changed_dumps);
        rep.total_verdicts = merged.len();
        if !opts.dry_run {
            write(&vpath, &merged).map_err(|e| format!("{}: {e}", vpath.display()))?;
        }
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(take: &str, verdict: &str) -> Verdict {
        Verdict {
            system: "nes".into(),
            sha1: "a".repeat(40),
            kind: "title".into(),
            take: take.into(),
            verdict: verdict.into(),
            reason: String::new(),
            r#ref: String::new(),
            day: "2026-12-17".into(),
        }
    }

    #[test]
    fn lines() {
        let a = "a".repeat(40);
        let text = format!("{HEADER}\nnes\t{a}\ttitle\t{}\tbest\t\t#7\t2026-12-17\n\nnes\t{a}\tsnap\t*\tnone\n", "1".repeat(16));
        let got = parse(&text, "x").unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].day, "");
        assert_eq!(
            parse(&format!("nes\t{a}\ttitle\tx\tmeh"), "f").unwrap_err(),
            format!("f:1: not a verdict line: 'nes\\t{a}\\ttitle\\tx\\tmeh'")
        );
        assert!(parse(&format!("nes\t{a}\ttitle\t*\tok"), "f").is_err());
        assert!(parse(&format!("nes\t{a}\ttitle\tx\tbad\tnope"), "f").is_err());
        assert!(parse(&format!("nes\t{a}\ttitle\tx\tbad\tboot\t\t\textra"), "f").is_err());
    }

    #[test]
    fn checks_and_merges() {
        let lines = [v("1", "best"), v("1", "bad"), v("2", "ok")];
        assert_eq!(
            check(&lines, Some("gb")),
            vec![
                format!("a nes line in the gb list: {} title 1", "a".repeat(40)),
                format!("a nes line in the gb list: {} title 1", "a".repeat(40)),
                format!("best and bad on one take: nes {} title 1", "a".repeat(40)),
                format!("a nes line in the gb list: {} title 2", "a".repeat(40)),
            ]
        );
        let merged = merge(&[v("1", "ok"), v("2", "ok")], &[v("2", "bad"), v("3", "ok")], &BTreeSet::new());
        assert_eq!(
            merged.iter().map(|m| (m.take.as_str(), m.verdict.as_str())).collect::<Vec<_>>(),
            [("1", "ok"), ("2", "bad"), ("3", "ok")]
        );
        let shown = sheet_dumps(&format!("{SHEET}nes:{} gb:short\n", "a".repeat(40)));
        assert_eq!(merge(&[v("1", "ok")], &[], &shown), []);
    }

    #[test]
    fn test_reads_signatures_and_names() {
        let path = std::env::temp_dir().join(format!("pd-screens-{}.tsv", std::process::id()));
        let (a, b) = ("1".repeat(576), "2".repeat(576));
        std::fs::write(&path, format!("# known bad screens\n{a}\tREADY prompt\n\n{b}\n")).unwrap();
        assert_eq!(read_screens(&path).unwrap(), [(a, "READY prompt".to_string()), (b, "known screen".to_string())]);
        let _ = std::fs::remove_file(&path);
        assert!(screens(Path::new("/nonexistent"), "nes").is_empty());
    }

    #[test]
    fn files() {
        let dir = std::env::temp_dir().join(format!("pd-verdicts-{}", std::process::id()));
        write(&dir.join("verdicts.tsv"), &[v("2", "ok"), v("1", "bad")]).unwrap();
        let text = std::fs::read_to_string(dir.join("verdicts.tsv")).unwrap();
        assert!(text.starts_with(&format!("{HEADER}\nnes\t{}\ttitle\t1\tbad", "a".repeat(40))));
        assert_eq!(read(&dir.join("verdicts.tsv")).unwrap().len(), 2);
        let mut boot = v("1", "bad");
        boot.reason = "boot".into();
        add_screen(&dir, &boot, "0123").unwrap();
        add_screen(&dir, &boot, "4567").unwrap();
        let text = std::fs::read_to_string(screens_path(&dir, "nes")).unwrap();
        assert_eq!(text, format!("{SCREENS_HEADER}0123\tmarked boot on aaaaaaaaaaaa take 1, 2026-12-17\n4567\tmarked boot on aaaaaaaaaaaa take 1, 2026-12-17\n"));
        assert_eq!(screens(&dir, "nes")[1], ("4567".to_string(), "marked boot on aaaaaaaaaaaa take 1, 2026-12-17".to_string()));
        assert!(read_screens(Path::new("/nonexistent")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn promote_handles_ready_newer_closed_blocked_short_and_orphans() {
        let dir = std::env::temp_dir().join(format!("pd-promote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write_rep = |sha: &str, takes: Vec<serde_json::Value>, rejects: Vec<serde_json::Value>| {
            let p = dir.join("takes/nes").join(&sha[..2]);
            std::fs::create_dir_all(&p).unwrap();
            let rep = serde_json::json!({
                "ok": true,
                "system": "nes",
                "sha1": sha,
                "name": format!("{sha}.nes"),
                "takes": takes,
                "rejects": rejects,
            });
            std::fs::write(p.join(format!("{sha}.json")), rep.to_string()).unwrap();
        };
        let tk = |kind: &str, take: &str, rank: i64| serde_json::json!({ "kind": kind, "take": take, "rank": rank, "frame": rank * 10 });
        let s_a = "1".repeat(40); // Case A: ready suggestions + unpicked kept + orphan
        let s_b = "2".repeat(40); // Case B: newer suggestion blended onto older verdict preserving bad reason/ref
        let s_c = "3".repeat(40); // Case C: already picked, one stray unmarked kept take
        let s_d = "4".repeat(40); // Short with block reason -> blocked
        let s_e = "5".repeat(40); // Short without block reason -> skipped unless include_short
        write_rep(&s_a, vec![tk("title", "t1", 1), tk("snap", "p1", 1), tk("snap", "p2", 2)], vec![]);
        write_rep(&s_b, vec![tk("title", "t1", 1), tk("snap", "old1", 1), tk("snap", "new1", 2), tk("snap", "bad1", 3)], vec![]);
        write_rep(&s_c, vec![tk("title", "t1", 1), tk("snap", "p1", 1), tk("snap", "stray", 2)], vec![]);
        write_rep(&s_d, vec![tk("title", "t1", 1)], vec![]);
        write_rep(&s_e, vec![tk("title", "t1", 1)], vec![]);

        let mk = |sha: &str, kind: &str, take: &str, verdict: &str, reason: &str, rf: &str, day: &str| Verdict {
            system: "nes".into(),
            sha1: sha.into(),
            kind: kind.into(),
            take: take.into(),
            verdict: verdict.into(),
            reason: reason.into(),
            r#ref: rf.into(),
            day: day.into(),
        };
        write(
            &dir.join("verdicts.tsv"),
            &[
                mk(&s_b, "title", "t1", "best", "", "", "2026-12-20"),
                mk(&s_b, "snap", "old1", "best", "", "custom", "2026-12-20"),
                mk(&s_b, "snap", "bad1", "bad", "boot", "keepref", "2026-12-20"),
                mk(&s_c, "title", "t1", "best", "", "", "2026-12-20"),
                mk(&s_c, "snap", "p1", "best", "", "", "2026-12-20"),
            ],
        )
        .unwrap();
        write(
            &dir.join("suggestions.tsv"),
            &[
                mk(&s_a, "title", "t1", "best", "", "", "2026-12-25"),
                mk(&s_a, "snap", "p1", "best", "", "", "2026-12-25"),
                mk(&s_a, "snap", "orphan", "ok", "", "@2", "2026-12-25"),
                mk(&s_b, "snap", "new1", "best", "", "", "2026-12-28"),
                mk(&s_b, "snap", "bad1", "ok", "", "@2", "2026-12-28"),
                mk(&s_d, "title", "t1", "best", "", "", "2026-12-25"),
                mk(&s_d, "snap", "*", "none", "", "", "2026-12-25"),
                mk(&s_e, "title", "t1", "best", "", "", "2026-12-25"),
                mk(&s_e, "snap", "*", "none", "", "", "2026-12-25"),
            ],
        )
        .unwrap();
        std::fs::write(dir.join("reasons.tsv"), format!("{}\nnes\t{s_d}\tbroken\tno play\t2026-12-25\n", reasons::HEADER)).unwrap();

        let opts = PromoteOpts { day: "2026-12-29".into(), dry_run: true, ..PromoteOpts::default() };
        let dry = promote(&dir, &opts).unwrap();
        assert_eq!((dry.promoted_ready, dry.promoted_newer, dry.closed_unmarked, dry.promoted_blocked, dry.skipped_short), (1, 1, 1, 1, 1));
        assert_eq!(read(&dir.join("verdicts.tsv")).unwrap().len(), 5, "dry-run must not write");

        let live = promote(&dir, &PromoteOpts { day: "2026-12-29".into(), ..PromoteOpts::default() }).unwrap();
        assert_eq!(live, dry);
        let got = read(&dir.join("verdicts.tsv")).unwrap();
        assert!(check(&got, None).is_empty());
        assert!(missing_takes(&dir, &got).is_empty());
        let find = |sha: &str, kind: &str, take: &str| got.iter().find(|v| v.sha1 == sha && v.kind == kind && v.take == take);
        assert_eq!(find(&s_a, "snap", "p2").map(|v| v.verdict.as_str()), Some("bad"));
        assert!(find(&s_a, "snap", "orphan").is_none());
        assert_eq!(find(&s_b, "snap", "new1").map(|v| v.verdict.as_str()), Some("best"));
        assert_eq!(
            find(&s_b, "snap", "bad1").map(|v| (v.verdict.as_str(), v.reason.as_str(), v.r#ref.as_str())),
            Some(("bad", "boot", "keepref"))
        );
        assert_eq!(find(&s_c, "snap", "stray").map(|v| v.verdict.as_str()), Some("bad"));
        assert!(got.iter().all(|v| v.sha1 != s_e));

        // Second run with include_short picks up only s_e.
        let second = promote(&dir, &PromoteOpts { include_short: true, day: "2026-12-29".into(), ..PromoteOpts::default() }).unwrap();
        assert_eq!((second.skipped_settled, second.promoted_short), (4, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
