//! Capture a library folder by dump hash: what's missing, a few at a time, paced, resumable.
//!
//! `picture-disc batch DIR` scans the folder (library::scan, which hashes a file only once),
//! keys each dump by its sha1, and captures every dump the work folder has no report for, in
//! order: listed dumps first, then the rest, each by its path. The whole library is captured,
//! listed or not (design, Left open: the owner's order of 2026-12-15); the report says which
//! list names the dump, and publishing decides what may go out.
//!
//! - **What a dump is captured with.** A script at `<work>/scripts/<system>/<sha1>.json` when
//!   there is one (run::read_script); else the system's walk (the C64's) when it has one; else
//!   the pad policy. A script that makes no presses (options, or a DOS game's start) is walked
//!   with. A script newer than the dump's report captures it again.
//! - **Workers.** `--jobs` threads, each running one child at a time (run::capture: idle
//!   priority, capped memory and CPU, killed at its wall limit).
//! - **Paced by its own CPU time.** After a capture that took `c` seconds of CPU (its wall time
//!   when the child left no report), the worker waits `c * pace` before its next, so four
//!   workers at pace 1 keep about two cores busy (design section 12).
//! - **Failures wait.** A dump whose capture failed (crashed, timed out, the core refused it) is
//!   tried again a week after its first failure and a month after each one since; its report
//!   counts the tries.
//! - **Resumable.** The work folder is the state: a dump with a report is done, and a report is
//!   written whole or not at all. A stop (Ctrl-C, SIGTERM) kills the running children and throws
//!   away what they were doing, so they are captured from the start next time. A capture under
//!   an older runner (run::RUNNER) counts as missing.
//! - **runs.tsv** gets a line for every attempt, and `cost` sums it up: dumps, CPU a dump,
//!   megabytes read and written, failures by reason.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::json::dumps;
use crate::library::{self, File};
use crate::lists::{self, Lists};
use crate::{exclude, formula, run, systems, walk};

const DAY: f64 = 86400.0;
/// After the first failure, then after each one since.
pub const WAITS: [f64; 2] = [7.0 * DAY, 30.0 * DAY];
/// A capture that failed for these is tried at once.
pub const NOT_THE_DUMP: [&str; 3] = ["no core", "walk", "script"];

pub fn report_path(work: &Path, system: &str, sha1: &str) -> PathBuf {
    work.join("takes").join(system).join(&sha1[..2.min(sha1.len())]).join(format!("{sha1}.json"))
}

/// Write a dump's report into the work folder whole or not at all, so a kill can't leave
/// half a report that reads as a capture.
pub fn save_report(work: &Path, report: &Value) -> std::io::Result<PathBuf> {
    let system = report["system"].as_str().unwrap_or("?");
    let sha1 = report["sha1"].as_str().unwrap_or("?");
    let dest = report_path(work, system, sha1);
    std::fs::create_dir_all(dest.parent().expect("a folder"))?;
    let tmp = dest.with_extension("tmp");
    std::fs::write(&tmp, dumps(report, Some(1)) + "\n")?;
    std::fs::rename(&tmp, &dest)?;
    Ok(dest)
}

/// A hand-written script a batch captures that dump with.
pub fn script_path(work: &Path, system: &str, sha1: &str) -> PathBuf {
    work.join("scripts").join(system).join(format!("{sha1}.json"))
}

/// A dump's report in the work folder, when it is there and reads.
pub fn read_report(work: &Path, system: &str, sha1: &str) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(report_path(work, system, sha1)).ok()?).ok()
}

// -- runs.tsv -----------------------------------------------------------------------------

pub const RUNS: &str = "runs.tsv";
pub const RUNS_HEADER: &str =
    "# Picture Disc runs, format 1: at, system, sha1, result, tries, cpu, wall, peak_mb, read, wrote, takes, rejects, recipe\n";

/// runs.tsv's columns, from its header.
pub fn fields() -> Vec<&'static str> {
    RUNS_HEADER.split_once(": ").expect("a header").1.trim().split(", ").collect()
}

/// A value as Python's str() gives it.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Number(n) if n.is_f64() => crate::json::float_repr(n.as_f64().unwrap_or(f64::NAN)),
        Value::Number(n) => n.to_string(),
        other => crate::json::dumps(other, None),
    }
}

/// A runs.tsv row for an attempt: its cells in the header's order. `at`
/// is the time it is written, as `%Y-%m-%dT%H:%M:%S` in UTC.
pub fn runs_row(report: &Value, tries: u64, dump_bytes: u64, wrote: u64, at: &str) -> Vec<(&'static str, String)> {
    let ok = report.get("ok").is_some_and(|v| v.as_bool().unwrap_or(false));
    let get = |k: &str| report.get(k).map_or(String::new(), py_str);
    let count = |k: &str| if ok { report.get(k).and_then(Value::as_array).map_or(0, Vec::len).to_string() } else { String::new() };
    vec![
        ("at", at.to_string()),
        ("system", get("system")),
        ("sha1", get("sha1")),
        ("result", if ok { "ok".into() } else { report.get("error").map_or("failed".into(), py_str) }),
        ("tries", tries.to_string()),
        ("cpu", report.get("cpu").and_then(|c| c.get("total")).map_or(String::new(), py_str)),
        ("wall", get("wall")),
        ("peak_mb", get("peak_mb")),
        ("read", dump_bytes.to_string()),
        ("wrote", wrote.to_string()),
        ("takes", count("takes")),
        ("rejects", count("rejects")),
        ("recipe", get("recipe_id")),
    ]
}

/// Append a row to runs.tsv, writing its header first when the file is new.
pub fn append_run(work: &Path, row: &[(&str, String)]) -> std::io::Result<()> {
    use std::io::Write;
    let path = work.join(RUNS);
    let new = !path.exists();
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    let mut text = if new { RUNS_HEADER.to_string() } else { String::new() };
    let fields = fields();
    let cells: Vec<String> =
        fields.iter().map(|k| row.iter().find(|(n, _)| n == k).map_or(String::new(), |(_, v)| v.replace('\t', " "))).collect();
    text.push_str(&cells.join("\t"));
    text.push('\n');
    f.write_all(text.as_bytes())
}

/// runs.tsv's rows, each its column names to their cells; a line of another width is left out.
pub fn read_runs(work: &Path) -> Vec<Vec<(&'static str, String)>> {
    let Ok(text) = std::fs::read_to_string(work.join(RUNS)) else { return Vec::new() };
    let fields = fields();
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|parts| parts.len() == fields.len())
        .map(|parts| fields.iter().copied().zip(parts.into_iter().map(String::from)).collect())
        .collect()
}

// -- the plan ------------------------------------------------------------------------------

/// One dump to capture: a sha1 of one system, at the first library file with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Dump {
    pub sha1: String,
    pub system: String,
    /// The first library file with this dump (or the .m3u of a game's sides).
    pub path: String,
    pub bytes: u64,
    /// The list that names it, None: unlisted.
    pub list: Option<&'static str>,
    /// captured, missing, retry (failed, due), waiting (failed, not due), side (library::sets)
    pub state: &'static str,
    /// Failed attempts so far.
    pub tries: u64,
    /// When a failed dump may be tried again.
    pub due: f64,
}

fn mtime(p: &Path) -> Option<f64> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(p).ok()?;
    Some(m.mtime() as f64 + m.mtime_nsec() as f64 / 1e9)
}

/// Seconds since 1970, now.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// (state, tries, due) of one dump from its report in the work folder.
pub fn state(work: &Path, system: &str, sha1: &str, now: f64) -> (&'static str, u64, f64) {
    let path = report_path(work, system, sha1);
    let Some(at) = mtime(&path) else { return ("missing", 0, 0.0) };
    let Some(report) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
        return ("missing", 0, 0.0);
    };
    let script = script_path(work, system, sha1);
    if script.is_file() && mtime(&script).is_some_and(|m| m > at) {
        return ("missing", 0, 0.0);
    }
    let formula = formula::path(work, system, sha1);
    if formula.is_file() && mtime(&formula).is_some_and(|m| m > at) {
        return ("missing", 0, 0.0);
    }
    if crate::takes::truthy(report.get("ok")) {
        let runner = report.get("recipe").filter(|r| crate::takes::truthy(Some(r))).and_then(|r| r.get("runner")).and_then(Value::as_f64);
        if runner.is_some_and(|r| r < run::RUNNER as f64) {
            return ("missing", 0, 0.0);
        }
        return ("captured", 0, 0.0);
    }
    if report.get("error").and_then(Value::as_str).is_some_and(|e| NOT_THE_DUMP.contains(&e)) {
        return ("missing", 0, 0.0);
    }
    let tries = report.get("tries").and_then(Value::as_f64).filter(|t| *t != 0.0).map_or(1, |t| t as i64).max(1) as u64;
    let due = at + WAITS[(tries as usize).min(WAITS.len()) - 1];
    (if now >= due { "retry" } else { "waiting" }, tries, due)
}

/// One Dump per sha1 of each system among the files a scan found, with its list and
/// state. A dump at two paths is one dump, at the first path. A C64 game on several disks is
/// captured as its first side's dump, from an .m3u of its sides written under
/// <work>/sets/<system>/<sha1>.m3u; its other sides are kept out ("side").
pub fn plan(found: &[File], work: &Path, kept: &mut Lists, now: f64) -> std::io::Result<Vec<Dump>> {
    let mut out: Vec<Dump> = Vec::new();
    let mut index: HashMap<(String, String), usize> = HashMap::new();
    let mut by_path: Vec<&File> = Vec::new();
    let mut path_index: HashMap<&str, usize> = HashMap::new();
    for f in found {
        let (Some(sha1), Some(system)) = (f.sha1.as_deref().filter(|s| !s.is_empty()), f.system.as_deref().filter(|s| !s.is_empty()))
        else {
            continue;
        };
        if f.error.as_deref().is_some_and(|e| !e.is_empty()) {
            continue;
        }
        match path_index.get(f.path.as_str()) {
            Some(&i) => by_path[i] = f,
            None => {
                path_index.insert(&f.path, by_path.len());
                by_path.push(f);
            }
        }
        let key = (system.to_string(), sha1.to_string());
        if index.contains_key(&key) {
            continue;
        }
        let list = kept.lookup(system, sha1, f.headerless.as_deref(), f.programs.as_deref().unwrap_or(&[]));
        let (state, tries, due) = state(work, system, sha1, now);
        index.insert(key, out.len());
        out.push(Dump {
            sha1: sha1.into(),
            system: system.into(),
            path: f.path.clone(),
            bytes: f.bytes.max(0) as u64,
            list,
            state,
            tries,
            due,
        });
    }
    let excluded = exclude::set(work);
    for d in out.iter_mut().filter(|d| excluded.contains(&d.sha1)) {
        d.state = "excluded";
    }
    let paths: Vec<String> = by_path.iter().map(|f| f.path.clone()).collect();
    for disks in library::sets(&paths) {
        let files: Vec<&File> = disks.iter().map(|p| by_path[path_index[p.to_string_lossy().as_ref()]]).collect();
        let key = |f: &File| (f.system.clone().unwrap_or_default(), f.sha1.clone().unwrap_or_default());
        let first = index[&key(files[0])];
        let (fs, fh) = (out[first].system.clone(), out[first].sha1.clone());
        if !systems::get(&fs).is_some_and(|s| s.sides) {
            continue;
        }
        if files[1..].iter().any(|f| f.system.as_deref() != Some(fs.as_str()) || f.sha1.as_deref() == Some(fh.as_str()))
            || out[first].path != files[0].path
        {
            continue;
        }
        let m3u = work.join("sets").join(&fs).join(format!("{fh}.m3u"));
        std::fs::create_dir_all(m3u.parent().expect("a folder"))?;
        library::playlist(&disks, &m3u)?;
        out[first].path = m3u.to_string_lossy().into_owned();
        for f in &files[1..] {
            out[index[&key(f)]].state = "side";
        }
    }
    // An Eamon adventure disk starts only from the master disk (docs/apple2.md): it is captured
    // with the master beside it, by one script for them all.
    for d in out.iter_mut().filter(|d| d.system == "apple2" && d.state != "excluded") {
        let Some(master) = eamon_master(Path::new(&d.path)) else { continue };
        let m3u = work.join("sets").join(&d.system).join(format!("{}.m3u", d.sha1));
        std::fs::create_dir_all(m3u.parent().expect("a folder"))?;
        library::playlist(&[PathBuf::from(&d.path), master], &m3u)?;
        d.path = m3u.to_string_lossy().into_owned();
        let script = script_path(work, &d.system, &d.sha1);
        if !script.is_file() {
            std::fs::create_dir_all(script.parent().expect("a folder"))?;
            std::fs::write(script, EAMON)?;
        }
    }
    // A disc game is its first disc: the later ones are sides too, wherever they lie.
    let discs = by_path.iter().filter_map(|f| {
        let system = f.system.as_deref().filter(|s| crate::games::on_discs(s))?;
        let at = *index.get(&(system.to_string(), f.sha1.clone()?))?;
        let name = f.path.rsplit('/').next().unwrap_or(&f.path);
        Some((at, crate::games::disc_folder(&f.path), name))
    });
    for i in crate::games::later_discs(discs) {
        out[i].state = "side";
    }
    Ok(out)
}

/// The Eamon path: the master's Main Hall registers a character, goes on the adventure, swaps
/// the adventure's disk into drive 1 and tries the moving and looking commands.
const EAMON: &str = include_str!("eamon.json");

/// The Eamon master disk beside this file, when the file is one of its adventures.
fn eamon_master(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    if !name.starts_with("Eamon ") || name.contains("(master disk)") {
        return None;
    }
    let there = std::fs::read_dir(path.parent()?).ok()?;
    there.flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains("(master disk)"))
}

/// The dumps to capture now, listed ones first, then by path.
pub fn todo(dumps: &[Dump]) -> Vec<Dump> {
    let mut out: Vec<Dump> = dumps.iter().filter(|d| d.state == "missing" || d.state == "retry").cloned().collect();
    out.sort_by(|a, b| (a.list.is_none(), &a.path).cmp(&(b.list.is_none(), &b.path)));
    out
}

/// `{n:,} word(s)`.
fn n(count: usize, word: &str, plural: Option<&str>) -> String {
    let w = if count == 1 { word.to_string() } else { plural.map_or(format!("{word}s"), String::from) };
    format!("{} {w}", crate::cli::commas(count as u64))
}

/// Counter(...).most_common(): by count, most first, ties in the order first met.
fn most_common<'a>(items: impl Iterator<Item = &'a str>) -> Vec<(&'a str, usize)> {
    let mut out: Vec<(&str, usize)> = Vec::new();
    for i in items {
        match out.iter_mut().find(|(k, _)| *k == i) {
            Some(e) => e.1 += 1,
            None => out.push((i, 1)),
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.1));
    out
}

fn c(count: usize) -> String {
    crate::cli::commas(count as u64)
}

/// A few lines a system: files, dumps, listed by which list, captured, to capture, waiting.
pub fn summary(found: &[File], dumps: &[Dump], kept: &mut Lists) -> Vec<String> {
    let mut lines = Vec::new();
    let mut sids: Vec<&str> = dumps.iter().map(|d| d.system.as_str()).chain(found.iter().filter_map(|f| f.system.as_deref())).collect();
    sids.retain(|s| !s.is_empty());
    sids.sort();
    sids.dedup();
    let truthy = |e: &Option<String>| e.as_deref().is_some_and(|e| !e.is_empty());
    for sid in sids {
        let files = found.iter().filter(|f| f.system.as_deref() == Some(sid) && !truthy(&f.error)).count();
        let mine: Vec<&Dump> = dumps.iter().filter(|d| d.system == sid).collect();
        let by_list = most_common(mine.iter().filter_map(|d| d.list));
        let count = |s: &str| mine.iter().filter(|d| d.state == s).count();
        let listed: usize = by_list.iter().map(|(_, k)| k).sum();
        let copies = files as i64 - mine.len() as i64;
        let mut head = format!("{sid}: {}, {}", n(files, "file", None), n(mine.len(), "dump", None));
        if copies != 0 {
            head += &format!(" ({} {})", crate::cli::commas(copies.max(0) as u64), if copies == 1 { "is a copy" } else { "are copies" });
        }
        lines.push(head);
        if !kept.read(sid) {
            lines.push(format!("  no lists read for {sid} yet: picture-disc lists update"));
        } else if listed > 0 {
            let parts: Vec<String> = by_list.iter().map(|(l, k)| format!("{l} {}", c(*k))).collect();
            lines.push(format!("  listed {} ({}), unlisted {}", c(listed), parts.join(", "), c(mine.len() - listed)));
        } else {
            lines.push(format!("  listed none, unlisted {}", c(mine.len())));
        }
        let (retry, waiting, side) = (count("retry"), count("waiting"), count("side"));
        let mut line = format!("  captured {}, to capture {}", c(count("captured")), c(count("missing") + retry));
        if retry > 0 {
            line += &format!(" ({} again after a failure)", c(retry));
        }
        if waiting > 0 {
            line += &format!(", waiting after a failure {}", c(waiting));
        }
        if side > 0 {
            line += &format!(", other sides of a game captured with its first {}", c(side));
        }
        lines.push(line);
    }
    let bad: Vec<&str> = found.iter().filter_map(|f| f.error.as_deref()).filter(|e| !e.is_empty()).collect();
    if !bad.is_empty() {
        let why = most_common(bad.iter().copied());
        let parts: Vec<String> = why.iter().take(4).map(|(e, k)| format!("{e} ({})", c(*k))).collect();
        lines.push(format!("unreadable {}: {}", c(bad.len()), parts.join(", ")));
    }
    lines
}

/// A line a dump for `scan --each`: state, system, sha1, list, path; then the unreadable files.
pub fn each(found: &[File], dumps: &[Dump]) -> Vec<String> {
    let mut sorted: Vec<&Dump> = dumps.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out: Vec<String> =
        sorted.iter().map(|d| [d.state, &d.system, &d.sha1, d.list.unwrap_or("unlisted"), &d.path].join("\t")).collect();
    for f in found {
        if let Some(e) = f.error.as_deref().filter(|e| !e.is_empty()) {
            out.push([f.system.as_deref().unwrap_or(""), "", e, &f.path].iter().fold("unreadable".to_string(), |a, b| a + "\t" + b));
        }
    }
    out
}

// -- the cost report ----------------------------------------------------------------------

type Row = Vec<(&'static str, String)>;

fn cell<'a>(row: &'a Row, key: &str) -> &'a str {
    row.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v.as_str())
}

/// Python's float() on a cell, or None.
fn num(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok()
}

/// statistics.median.
fn median(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

/// The median CPU seconds of the system's captures that worked, or None.
pub fn cpu_a_dump(rows: &[Row], system: &str) -> Option<f64> {
    let mut cpus: Vec<f64> =
        rows.iter().filter(|r| cell(r, "system") == system && cell(r, "result") == "ok").filter_map(|r| num(cell(r, "cpu"))).collect();
    cpus.sort_by(f64::total_cmp);
    (!cpus.is_empty()).then(|| median(&cpus))
}

/// `{x:,.Nf}`: fixed places, thousands with commas.
pub fn commas_f(x: f64, places: usize) -> String {
    let text = format!("{:.*}", places, x.abs());
    let (whole, frac) = text.split_once('.').map_or((text.as_str(), ""), |(w, f)| (w, f));
    let mut out = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    let sign = if x.is_sign_negative() && text.chars().any(|c| c.is_ascii_digit() && c != '0') { "-" } else { "" };
    if frac.is_empty() {
        format!("{sign}{out}")
    } else {
        format!("{sign}{out}.{frac}")
    }
}

fn time(seconds: f64) -> String {
    if seconds < 120.0 {
        format!("{seconds:.1} s")
    } else if seconds < 7200.0 {
        format!("{:.1} min", seconds / 60.0)
    } else {
        format!("{:.1} h", seconds / 3600.0)
    }
}

/// What the runs cost, a few lines a system.
pub fn cost(rows: &[Row]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut sids: Vec<&str> = rows.iter().map(|r| cell(r, "system")).collect();
    sids.sort();
    sids.dedup();
    for sid in sids {
        let rs: Vec<&Row> = rows.iter().filter(|r| cell(r, "system") == sid).collect();
        let ok: Vec<&Row> = rs.iter().copied().filter(|r| cell(r, "result") == "ok").collect();
        let mut cpus: Vec<f64> = ok.iter().filter_map(|r| num(cell(r, "cpu"))).collect();
        cpus.sort_by(f64::total_cmp);
        let or0 = |v: Option<f64>| v.filter(|x| *x != 0.0 && !x.is_nan());
        let cpu_all: f64 = rs.iter().map(|r| or0(num(cell(r, "cpu"))).or(or0(num(cell(r, "wall")))).unwrap_or(0.0)).sum();
        let wall: f64 = rs.iter().map(|r| or0(num(cell(r, "wall"))).unwrap_or(0.0)).sum();
        let read: f64 = rs.iter().map(|r| or0(num(cell(r, "read"))).unwrap_or(0.0)).sum::<f64>() / 1e6;
        let wrote: f64 = rs.iter().map(|r| or0(num(cell(r, "wrote"))).unwrap_or(0.0)).sum::<f64>() / 1e6;
        let peak = rs.iter().map(|r| or0(num(cell(r, "peak_mb"))).unwrap_or(0.0)).fold(0.0, f64::max);
        let mut dumps: Vec<&str> = ok.iter().map(|r| cell(r, "sha1")).collect();
        dumps.sort();
        dumps.dedup();
        lines.push(format!(
            "{sid}: {}, {} captured, {} failed",
            n(rs.len(), "attempt", None),
            n(dumps.len(), "dump", None),
            c(rs.len() - ok.len())
        ));
        if !cpus.is_empty() {
            let p90 = cpus[(cpus.len() - 1).min((cpus.len() as f64 * 0.9) as usize)];
            lines.push(format!(
                "  CPU a dump: median {:.1} s, 90th percentile {p90:.1} s, most {:.1} s",
                median(&cpus),
                cpus[cpus.len() - 1]
            ));
        }
        lines.push(format!(
            "  in all {} of CPU over {} of captures; read {} MB, wrote {} MB; peak memory {peak:.0} MB",
            time(cpu_all),
            time(wall),
            commas_f(read, 1),
            commas_f(wrote, 1)
        ));
        let takes: Vec<i64> = ok.iter().filter_map(|r| num(cell(r, "takes"))).map(|t| t as i64).collect();
        if !takes.is_empty() {
            let mean = takes.iter().sum::<i64>() as f64 / takes.len() as f64;
            lines.push(format!("  takes a dump: {mean:.1}, none kept on {}", c(takes.iter().filter(|t| **t == 0).count())));
        }
        let why = most_common(rs.iter().map(|r| cell(r, "result")).filter(|r| *r != "ok"));
        if !why.is_empty() {
            lines.push(format!("  failures: {}", why.iter().map(|(e, k)| format!("{} {e}", c(*k))).collect::<Vec<_>>().join(", ")));
        }
    }
    lines
}

/// Now in UTC as `%Y-%m-%dT%H:%M:%S`.
pub fn utc_now() -> String {
    let secs = now() as i64;
    let (y, m, d) = crate::verify::civil(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

// -- the batch ------------------------------------------------------------------------------

/// Whether a dump is walked: its system has a walk and its script, if any, makes no presses
/// and doesn't name the pictures.
pub fn walked(script: Option<&Path>, system: &str) -> bool {
    if walk::walk_of(system).is_none() {
        return false;
    }
    let Some(script) = script else { return true };
    match std::fs::read(script).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        // One that names its pictures needs no walk to find them.
        Some(Value::Object(o)) => !crate::takes::truthy(o.get("inputs")) && !(o.contains_key("title") && o.contains_key("snaps")),
        _ => false,
    }
}

/// What captures a dump: run::capture, or a made-up one in the tests.
pub type Capture<'a> = &'a (dyn Fn(&Path, &Path, &Path, Option<&str>, f64, &[i64], Option<&run::Script>, bool, Option<&Path>, Option<&Path>, run::Started) -> Value
         + Sync);

/// Capture dumps into a work folder with `jobs` workers, paced by CPU time.
pub struct Batch<'a> {
    pub work: PathBuf,
    pub cores: PathBuf,
    pub jobs: usize,
    pub pace: f64,
    pub seconds: Option<f64>,
    /// A core the systems that run it as an alternate run instead of their own.
    pub alternate: Option<String>,
    pub log: &'a (dyn Fn(String) + Sync),
    pub capture: Capture<'a>,
    /// Each dump's own file by sha1, for a formula's other disks or tape sides.
    pub files: HashMap<String, PathBuf>,
    stop: Mutex<bool>,
    woken: Condvar,
    running: Mutex<HashMap<std::thread::ThreadId, i32>>,
    done: Mutex<(usize, Vec<Row>)>,
    pub stopped: std::sync::atomic::AtomicBool,
    total: std::sync::atomic::AtomicUsize,
}

impl<'a> Batch<'a> {
    pub fn new(
        work: &Path,
        cores: &Path,
        jobs: usize,
        pace: f64,
        seconds: Option<f64>,
        alternate: Option<String>,
        log: &'a (dyn Fn(String) + Sync),
    ) -> Self {
        Batch {
            work: work.to_path_buf(),
            cores: cores.to_path_buf(),
            jobs: jobs.max(1),
            pace,
            seconds,
            alternate,
            log,
            capture: &run::capture,
            files: HashMap::new(),
            stop: Mutex::new(false),
            woken: Condvar::new(),
            running: Mutex::new(HashMap::new()),
            done: Mutex::new((0, Vec::new())),
            stopped: false.into(),
            total: 0.into(),
        }
    }

    pub fn core(&self, system: &str) -> PathBuf {
        let s = systems::get(system).expect("a known system");
        crate::cli::core_path(&self.cores, s, self.alternate.as_deref())
    }

    fn stopping(&self) -> bool {
        *self.stop.lock().expect("the stop flag")
    }

    /// Capture these dumps; returns a runs.tsv row for each attempt that finished. On
    /// Ctrl-C or SIGTERM, kills the children, keeps what finished and returns.
    pub fn run(&self, dumps: Vec<Dump>) -> Vec<Row> {
        self.total.fetch_add(dumps.len(), std::sync::atomic::Ordering::SeqCst);
        let workers = self.jobs.min(dumps.len());
        let queue = Mutex::new(VecDeque::from(dumps));
        retro::sys::catch_stops();
        std::thread::scope(|scope| {
            let (tx, rx) = std::sync::mpsc::channel::<()>();
            for _ in 0..workers {
                let tx = tx.clone();
                let queue = &queue;
                scope.spawn(move || {
                    self.work_on(queue);
                    let _ = tx.send(());
                });
            }
            drop(tx);
            let mut left = workers;
            while left > 0 {
                match rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(()) => left -= 1,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if retro::sys::stopped() != 0 && !self.stopped.load(std::sync::atomic::Ordering::SeqCst) {
                            self.halt();
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        std::mem::take(&mut self.done.lock().expect("the rows").1)
    }

    /// Stop: no new captures, and the running children killed with their groups.
    pub fn halt(&self) {
        self.stopped.store(true, std::sync::atomic::Ordering::SeqCst);
        *self.stop.lock().expect("the stop flag") = true;
        self.woken.notify_all();
        for pid in self.running.lock().expect("the children").values() {
            retro::sys::kill(-pid, 9);
        }
    }

    fn started(&self, pid: i32) {
        let mut running = self.running.lock().expect("the children");
        running.insert(std::thread::current().id(), pid);
        if self.stopping() {
            retro::sys::kill(-pid, 9);
        }
    }

    fn work_on(&self, queue: &Mutex<VecDeque<Dump>>) {
        while !self.stopping() {
            let Some(d) = queue.lock().expect("the queue").pop_front() else { return };
            let took = self.one(&d);
            if let (Some(took), true) = (took, self.pace > 0.0) {
                let wait = Duration::from_secs_f64((took * self.pace).max(0.0));
                let guard = self.stop.lock().expect("the stop flag");
                let _ = self.woken.wait_timeout_while(guard, wait, |stop| !*stop);
            }
        }
    }

    /// A dump captured by its formula (formula.rs).
    fn formula(&self, d: &Dump, path: &Path, out: &Path, started: &(dyn Fn(i32) + Sync), screens: Option<&Path>) -> Value {
        let f = match formula::read(path) {
            Ok(f) => f,
            Err(e) => return json!({"ok": false, "error": "core", "detail": format!("formula: {e}")}),
        };
        let file = |sha1: &str| self.files.get(sha1).cloned().or_else(|| (sha1 == d.sha1).then(|| PathBuf::from(&d.path)));
        let tmp = match run::temp_dir("picture-disc-formula-") {
            Ok(t) => t,
            Err(e) => return json!({"ok": false, "error": "core", "detail": format!("no temporary folder: {e}")}),
        };
        let replay =
            formula::Replay { core: self.core(&d.system), file: &file, screens: screens.map(Path::to_path_buf), started: Some(started) };
        let report = replay.capture(&f, out, &tmp);
        let _ = std::fs::remove_dir_all(&tmp);
        report
    }

    /// Capture one dump. Returns its CPU seconds (wall when unknown), None when stopped.
    pub fn one(&self, d: &Dump) -> Option<f64> {
        let system = systems::get(&d.system).expect("a known system");
        let script = Some(script_path(&self.work, &d.system, &d.sha1)).filter(|p| p.is_file());
        let out = self.work.join("frames").join(&d.system).join(&d.sha1);
        for left in [out.clone(), out.with_file_name(format!("{}.again", d.sha1))] {
            let _ = std::fs::remove_dir_all(left);
        }
        let screens = Some(self.work.join("screens").join(format!("{}.tsv", d.system))).filter(|p| p.is_file());
        let named = lists::program_list(&self.work, &d.system);
        let seconds = self.seconds.unwrap_or(system.seconds);
        let started = |pid: i32| self.started(pid);
        let script_read = script.as_deref().map(|p| {
            std::fs::read(p)
                .map_err(|e| e.to_string())
                .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()))
                .and_then(|v| run::read_script(&v))
        });
        // A formula is the capture: its runs from power-on, and nothing walked beside them.
        let formula_file = Some(formula::path(&self.work, &d.system, &d.sha1)).filter(|p| p.is_file());
        let mut report = if let Some(p) = formula_file {
            self.formula(d, &p, &out, &started, screens.as_deref())
        } else {
            match script_read {
                Some(Err(e)) => json!({"ok": false, "error": "core", "detail": format!("ValueError: {e}")}),
                pinned => {
                    let pinned = pinned.map(|p| p.expect("read"));
                    let seconds = pinned.as_ref().and_then(|s| s.seconds).unwrap_or(seconds);
                    let core = match pinned.as_ref().and_then(|p| p.core.as_deref()) {
                        Some(named) => crate::cli::core_path(&self.cores, system, Some(named)),
                        None => self.core(&d.system),
                    };
                    let path = Path::new(&d.path);
                    let walk = walked(script.as_deref(), &d.system);
                    let mut report = (self.capture)(
                        &core,
                        path,
                        &out,
                        Some(&d.system),
                        seconds,
                        &[],
                        pinned.as_ref(),
                        walk,
                        named.as_deref(),
                        screens.as_deref(),
                        Some(&started),
                    );
                    if let Some(other) = crate::cli::fallback_path(&self.cores, system, self.alternate.as_deref(), &report) {
                        report = (self.capture)(
                            &other,
                            path,
                            &out,
                            Some(&d.system),
                            seconds,
                            &[],
                            pinned.as_ref(),
                            walk,
                            named.as_deref(),
                            screens.as_deref(),
                            Some(&started),
                        );
                    }
                    // A walk that never got going is walked again (a true 1541 for the C64), and a
                    // game that asked for a joystick walked again with one.
                    let again = |where_: &Path, longer: f64, pin: &Path| match run::read_script_file(pin) {
                        Ok(p) => (self.capture)(
                            &core,
                            path,
                            where_,
                            Some(&d.system),
                            longer,
                            &[],
                            Some(&p),
                            true,
                            named.as_deref(),
                            screens.as_deref(),
                            Some(&started),
                        ),
                        Err(e) => json!({"ok": false, "error": "core", "detail": format!("ValueError: {e}")}),
                    };
                    if walk && script.is_none() && !self.stopping() {
                        report = walk::walk_again(&self.work, report, path, &out, seconds, &again);
                    }
                    if walk && script.is_none() && !self.stopping() {
                        if let Some(o) = report.as_object_mut() {
                            o.entry("system").or_insert(d.system.clone().into());
                        }
                        report = walk::joystick_again(&self.work, report, &out, seconds, &again);
                    }
                    report
                }
            }
        };
        self.running.lock().expect("the children").remove(&std::thread::current().id());
        if self.stopping() {
            let _ = std::fs::remove_dir_all(&out);
            return None;
        }
        if report["ok"] == true && report.get("sha1").and_then(Value::as_str) != Some(d.sha1.as_str()) {
            let _ = std::fs::remove_dir_all(&out);
            report = json!({"ok": false, "error": "changed", "detail": "the file changed since it was hashed", "wall": report.get("wall").cloned().unwrap_or(Value::Null)});
        }
        let ok = crate::takes::truthy(report.get("ok"));
        report["system"] = d.system.clone().into();
        report["sha1"] = d.sha1.clone().into();
        report["list"] = d.list.map_or(Value::Null, Value::from);
        let tries = d.tries + u64::from(!ok);
        if !ok {
            report["tries"] = tries.into();
        }
        let dest = match save_report(&self.work, &report) {
            Ok(p) => p,
            Err(e) => {
                (self.log)(format!("batch: can't save the report of {} {}: {e}", d.system, d.sha1));
                return Some(0.0);
            }
        };
        let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
        let mut wrote = size(&dest);
        if out.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&out) {
                wrote +=
                    rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png")).map(|p| size(&p)).sum::<u64>();
            }
        }
        let row = runs_row(&report, tries, d.bytes, wrote, &utc_now());
        {
            let mut done = self.done.lock().expect("the rows");
            if let Err(e) = append_run(&self.work, &row) {
                (self.log)(format!("batch: can't write {RUNS}: {e}"));
            }
            done.1.push(row);
            done.0 += 1;
            let name = Path::new(&d.path).file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            (self.log)(format!(
                "[{}/{}] {} {} {name}: {}",
                done.0,
                self.total.load(std::sync::atomic::Ordering::SeqCst),
                d.system,
                &d.sha1[..12.min(d.sha1.len())],
                crate::cli::said(&report)
            ));
        }
        let positive = |v: Option<f64>| v.filter(|x| *x != 0.0);
        Some(positive(report["cpu"]["total"].as_f64()).or(positive(report["wall"].as_f64())).unwrap_or(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn runs_rows() {
        let dir = std::env::temp_dir().join(format!("pd-runs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = json!({"ok": true, "system": "nes", "sha1": "ab", "cpu": {"total": 1.5}, "wall": 2.25, "peak_mb": 80,
                        "takes": [1, 2], "rejects": [], "recipe_id": "abc"});
        let bad = json!({"ok": false, "system": "nes", "sha1": "cd", "error": "cpu\tlimit", "wall": 3.0});
        append_run(&dir, &runs_row(&ok, 1, 100, 200, "2026-12-17T00:00:00")).unwrap();
        append_run(&dir, &runs_row(&bad, 2, 100, 0, "2026-12-17T00:00:01")).unwrap();
        let text = std::fs::read_to_string(dir.join(RUNS)).unwrap();
        assert_eq!(
            text,
            format!(
                "{RUNS_HEADER}2026-12-17T00:00:00\tnes\tab\tok\t1\t1.5\t2.25\t80\t100\t200\t2\t0\tabc\n\
                 2026-12-17T00:00:01\tnes\tcd\tcpu limit\t2\t\t3.0\t\t100\t0\t\t\t\n"
            )
        );
        let rows = read_runs(&dir);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][3], ("result", "cpu limit".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
