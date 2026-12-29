//! One library on several places at once: each takes a share of its dumps (`batch --share`),
//! and their work folders are merged back into one (`merge`).
//!
//! A share is `K/N` or `A-B/N`: of N equal parts, the K-th (or the A-th to the B-th), counted
//! from 1. A dump falls in part `first 16 hex digits of its sha1 mod N`, plus one; under
//! `--by-game` a game falls where its first copy does, so its copies stay on one place and the
//! next copy is played only when the first left a picture missing. Every place sees the same
//! library and the same games list, so the parts never overlap, and together the shares
//! `1-7/10` and `8-10/10` cover it whole.
//!
//! `merge FROM... --into WORK` brings each work folder into one: a file the folder hasn't got
//! is copied, an identical one is left, and of two that differ the newer is kept (a report,
//! its frames, a script, a formula: each is its dump's own, so two places differ only when a
//! dump was captured again on one of them). `runs.tsv` and `hashes.jsonl` are joined line by
//! line, each line once; `runs.tsv` sorted by when it ran. The owner's and the agents' marks
//! (`MARKS`) are never replaced: batch doesn't write them.
//!
//! A report is the exception to keeping one of two whole: a take that suggestions.tsv or
//! verdicts.tsv names, and only the other report has, is carried over with its frame row and
//! recipe (`join_reports`), and a report of a failed capture never replaces a good one that
//! has such a take.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::{run, verdicts};

/// Files of a work folder that hold marks, not captures: a merge copies one only into a
/// folder that hasn't got it.
pub const MARKS: [&str; 6] = ["verdicts.tsv", "adult.tsv", "rotate.tsv", "complete.tsv", "reasons.tsv", "suggestions.tsv"];
/// Files joined line by line.
const JOINED: [&str; 2] = ["runs.tsv", "hashes.jsonl"];

/// Parts `from..=to` of `of`, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    pub from: u64,
    pub to: u64,
    pub of: u64,
}

impl std::str::FromStr for Share {
    type Err = String;

    fn from_str(s: &str) -> Result<Share, String> {
        let bad = || format!("{s:?} isn't a share: K/N or A-B/N, with 1 <= A <= B <= N");
        let (parts, of) = s.split_once('/').ok_or_else(bad)?;
        let of: u64 = of.trim().parse().map_err(|_| bad())?;
        let (from, to) = match parts.split_once('-') {
            Some((a, b)) => (a.trim().parse().map_err(|_| bad())?, b.trim().parse().map_err(|_| bad())?),
            None => {
                let k: u64 = parts.trim().parse().map_err(|_| bad())?;
                (k, k)
            }
        };
        if from < 1 || from > to || to > of {
            return Err(bad());
        }
        Ok(Share { from, to, of })
    }
}

impl Share {
    /// The part (from 1) a sha1 falls in.
    pub fn part(&self, sha1: &str) -> u64 {
        let head = sha1.get(..16).unwrap_or(sha1);
        u64::from_str_radix(head, 16).unwrap_or(0) % self.of + 1
    }

    /// Whether this share takes the dump (or game whose first copy is) `sha1`.
    pub fn takes(&self, sha1: &str) -> bool {
        (self.from..=self.to).contains(&self.part(sha1))
    }
}

/// What a merge did, in files.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Merged {
    pub copied: usize,
    pub same: usize,
    pub newer: usize,
    pub older: usize,
    /// Takes the marks name, carried from the report a merge would have dropped them with.
    pub takes: usize,
    /// Marks files both had, different: kept as they were in the folder merged into.
    pub marks_kept: Vec<String>,
    /// Lines joined into runs.tsv and hashes.jsonl.
    pub lines: usize,
}

fn files(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir.join(rel))? {
        let e = e?;
        let r = rel.join(e.file_name());
        if e.file_type()?.is_dir() {
            files(dir, &r, out)?;
        } else {
            out.push(r);
        }
    }
    Ok(())
}

fn modified(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Copy keeping the modification time, so a later merge still tells the newer.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = to.with_file_name(format!(".{}.merging", to.file_name().unwrap_or_default().to_string_lossy()));
    std::fs::copy(from, &tmp)?;
    if let Some(t) = modified(from) {
        std::fs::File::options().write(true).open(&tmp)?.set_modified(t)?;
    }
    std::fs::rename(&tmp, to)
}

/// The lines of `from` joined into `into`, each once: `into`'s first, in their order; with
/// `sorted`, the data lines (not the `#` header) sorted by their first cell, stably. Returns how
/// many lines were added.
fn join(from: &Path, into: &Path, sorted: bool) -> std::io::Result<usize> {
    let theirs = std::fs::read_to_string(from)?;
    let ours = std::fs::read_to_string(into).unwrap_or_default();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut head: Vec<&str> = Vec::new();
    let mut body: Vec<&str> = Vec::new();
    let mut added = 0;
    let had = ours.lines().count();
    for (i, line) in ours.lines().chain(theirs.lines()).enumerate() {
        if line.is_empty() || !seen.insert(line) {
            continue;
        }
        if i >= had {
            added += 1;
        }
        if line.starts_with('#') {
            if !head.contains(&line) {
                head.push(line);
            }
        } else {
            body.push(line);
        }
    }
    if added == 0 {
        return Ok(0);
    }
    if sorted {
        body.sort_by(|a, b| a.split('\t').next().cmp(&b.split('\t').next()));
    }
    let mut text = String::new();
    for l in head.iter().chain(&body) {
        text.push_str(l);
        text.push('\n');
    }
    let tmp = into.with_file_name(format!(".{}.merging", into.file_name().unwrap_or_default().to_string_lossy()));
    if let Some(dir) = into.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, into)?;
    Ok(added)
}

/// The takes suggestions.tsv and verdicts.tsv name, by (system, sha1).
pub type Named = HashMap<(String, String), BTreeSet<String>>;

/// The takes the marks of a work folder name. A list that doesn't read is an error: a merge
/// that can't tell what is named must not drop anything.
pub fn named(work: &Path, into: &mut Named) -> std::io::Result<()> {
    for name in ["suggestions.tsv", "verdicts.tsv"] {
        let path = work.join(name);
        if !path.is_file() {
            continue;
        }
        for v in verdicts::read(&path).map_err(std::io::Error::other)? {
            if v.take != "*" {
                into.entry((v.system, v.sha1)).or_default().insert(v.take);
            }
        }
    }
    Ok(())
}

/// The (system, sha1) of `takes/<system>/<aa>/<sha1>.json`.
fn report_of(rel: &Path) -> Option<(String, String)> {
    let parts: Vec<&str> = rel.iter().filter_map(|p| p.to_str()).collect();
    match parts[..] {
        ["takes", system, _, file] => Some((system.to_string(), file.strip_suffix(".json")?.to_string())),
        _ => None,
    }
}

fn rows<'a>(report: &'a Value, key: &str) -> &'a [Value] {
    report[key].as_array().map_or(&[], Vec::as_slice)
}

fn has_take(report: &Value, id: &str) -> bool {
    ["takes", "rejects"].iter().any(|k| rows(report, k).iter().any(|t| t["take"] == id))
}

/// Carry into `base` each take in `named` that only `other` has, under the same list, with
/// its frame row and the recipe that made it. Returns how many.
pub fn join_reports(base: &mut Value, other: &Value, named: &BTreeSet<String>) -> usize {
    let mut added = 0;
    for key in ["takes", "rejects"] {
        for take in rows(other, key) {
            let Some(id) = take["take"].as_str() else { continue };
            if !named.contains(id) || has_take(base, id) {
                continue;
            }
            let mut take = take.clone();
            if let Some(recipe) = run::take_recipe(other, &take) {
                if run::take_recipe(base, &take).as_ref() != Some(&recipe) {
                    take["recipe"] = recipe;
                }
            }
            if !base[key].is_array() {
                base[key] = json!([]);
            }
            base[key].as_array_mut().expect("an array").push(take);
            added += 1;
            if let Some(row) = rows(other, "frames").iter().find(|f| f["take"] == id) {
                if !rows(base, "frames").iter().any(|f| f["take"] == id) {
                    if !base["frames"].is_array() {
                        base["frames"] = json!([]);
                    }
                    base["frames"].as_array_mut().expect("an array").push(row.clone());
                }
            }
        }
    }
    added
}

/// Merge two differing reports of one dump into `dst`: the newer, or the good one of a good
/// and a failed capture, with the named takes of the other. False when either doesn't read,
/// and the caller treats them as any other file.
fn merge_reports(src: &Path, dst: &Path, named: &BTreeSet<String>, done: &mut Merged) -> std::io::Result<bool> {
    let read = |p: &Path| -> std::io::Result<Option<Value>> { Ok(serde_json::from_slice(&std::fs::read(p)?).ok()) };
    let (Some(theirs), Some(ours)) = (read(src)?, read(dst)?) else { return Ok(false) };
    let ok = |r: &Value| r["ok"] == true;
    let holds = |r: &Value| named.iter().any(|id| has_take(r, id));
    let take_theirs = if ok(&theirs) != ok(&ours) && holds(if ok(&ours) { &ours } else { &theirs }) {
        ok(&theirs)
    } else {
        modified(src) > modified(dst)
    };
    let (mut base, other) = if take_theirs { (theirs, ours) } else { (ours, theirs) };
    let added = if ok(&base) { join_reports(&mut base, &other, named) } else { 0 };
    if take_theirs {
        done.newer += 1;
    } else {
        done.older += 1;
    }
    done.takes += added;
    if added == 0 {
        if take_theirs {
            copy(src, dst)?;
        }
        return Ok(true);
    }
    // The newer time of the two, so a batch and a later merge read it as they read the newer.
    let at = modified(src).max(modified(dst));
    let tmp = dst.with_extension("merging");
    std::fs::write(&tmp, crate::json::dumps(&base, Some(1)) + "\n")?;
    if let Some(at) = at {
        std::fs::File::options().write(true).open(&tmp)?.set_modified(at)?;
    }
    std::fs::rename(&tmp, dst)?;
    Ok(true)
}

/// Merge the work folder `from` into `into` (above).
pub fn merge(from: &Path, into: &Path) -> std::io::Result<Merged> {
    let mut all = Vec::new();
    files(from, Path::new(""), &mut all)?;
    all.sort();
    let mut done = Merged::default();
    let mut marked = Named::new();
    named(into, &mut marked)?;
    named(from, &mut marked)?;
    for rel in all {
        let name = rel.to_string_lossy().into_owned();
        if name.ends_with(".merging") || name.ends_with(".tmp") {
            continue;
        }
        let (src, dst) = (from.join(&rel), into.join(&rel));
        if JOINED.contains(&name.as_str()) {
            done.lines += join(&src, &dst, name == "runs.tsv")?;
            continue;
        }
        if !dst.exists() {
            copy(&src, &dst)?;
            done.copied += 1;
            continue;
        }
        if std::fs::read(&src)? == std::fs::read(&dst)? {
            done.same += 1;
            continue;
        }
        if MARKS.contains(&name.as_str()) {
            done.marks_kept.push(name);
            continue;
        }
        if let Some(marks) = report_of(&rel).and_then(|dump| marked.get(&dump)) {
            if merge_reports(&src, &dst, marks, &mut done)? {
                continue;
            }
        }
        if modified(&src) > modified(&dst) {
            copy(&src, &dst)?;
            done.newer += 1;
        } else {
            done.older += 1;
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares() {
        let s: Share = "1-7/10".parse().unwrap();
        assert_eq!(s, Share { from: 1, to: 7, of: 10 });
        assert_eq!("2/2".parse::<Share>().unwrap(), Share { from: 2, to: 2, of: 2 });
        for bad in ["0/2", "3/2", "2-1/4", "x/2", "1", "1-/3"] {
            assert!(bad.parse::<Share>().is_err(), "{bad}");
        }
        let (a, b): (Share, Share) = ("1-7/10".parse().unwrap(), "8-10/10".parse().unwrap());
        let mut n = [0; 2];
        for i in 0..1000u32 {
            use sha1::{Digest, Sha1};
            let sha = crate::pixels::hex(&Sha1::digest(i.to_le_bytes()));
            assert!(a.takes(&sha) != b.takes(&sha), "{sha}: one share each");
            n[usize::from(b.takes(&sha))] += 1;
        }
        assert!((650..750).contains(&n[0]), "{n:?}");
        assert_eq!(Share { from: 1, to: 1, of: 1 }.part("ff"), 1);
    }

    #[test]
    fn merges() {
        let dir = std::env::temp_dir().join(format!("pd-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (a, b) = (dir.join("a"), dir.join("b"));
        let put = |w: &Path, rel: &str, text: &str| {
            let p = w.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        put(&a, "takes/gb/aa/aa1.json", "a's");
        put(&a, "takes/gb/cc/cc1.json", "old");
        std::fs::File::options().write(true).open(a.join("takes/gb/cc/cc1.json")).unwrap().set_modified(old).unwrap();
        put(&a, "verdicts.tsv", "# mine\n");
        put(&a, "runs.tsv", "# head\n2026-12-02\tgb\taa1\n");
        put(&b, "takes/gb/bb/bb1.json", "b's");
        put(&b, "frames/gb/bb1/t.png", "png");
        put(&b, "takes/gb/aa/aa1.json", "a's");
        put(&b, "takes/gb/cc/cc1.json", "new");
        put(&b, "verdicts.tsv", "# theirs\n");
        put(&b, "runs.tsv", "# head\n2026-12-01\tgb\tbb1\n2026-12-02\tgb\taa1\n");
        put(&b, "hashes.jsonl", "{\"x\": 1}\n");
        let m = merge(&b, &a).unwrap();
        assert_eq!((m.copied, m.same, m.newer, m.older), (2, 1, 1, 0));
        assert_eq!(m.marks_kept, vec!["verdicts.tsv"]);
        assert_eq!(m.lines, 2);
        let read = |rel: &str| std::fs::read_to_string(a.join(rel)).unwrap();
        assert_eq!(read("takes/gb/cc/cc1.json"), "new");
        assert_eq!(read("frames/gb/bb1/t.png"), "png");
        assert_eq!(read("verdicts.tsv"), "# mine\n");
        assert_eq!(read("runs.tsv"), "# head\n2026-12-01\tgb\tbb1\n2026-12-02\tgb\taa1\n");
        assert_eq!(read("hashes.jsonl"), "{\"x\": 1}\n");
        // again: nothing new
        let m = merge(&b, &a).unwrap();
        assert_eq!((m.copied, m.newer, m.lines), (0, 0, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A recapture merged from another place replaced a report, and the take the
    /// suggestions named was gone from the review pages.
    #[test]
    fn a_merge_keeps_the_takes_the_marks_name() {
        let dir = std::env::temp_dir().join(format!("pd-merge-takes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (live, place) = (dir.join("live"), dir.join("place"));
        let sha = "a".repeat(40);
        let rel = format!("takes/gb/aa/{sha}.json");
        let put = |w: &Path, rel: &str, text: &str, at: u64| {
            let p = w.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
            let t = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(at);
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
        };
        let report = |ids: &[&str], core: &str| {
            let takes: Vec<Value> = ids.iter().map(|id| json!({"kind": "snap", "take": id, "frame": 10, "line": "boot"})).collect();
            let frames: Vec<Value> = ids.iter().map(|id| json!({"take": id, "frame": 10})).collect();
            json!({"ok": true, "recipe": {"core": core, "inputs": []}, "takes": takes, "rejects": [], "frames": frames}).to_string()
        };
        put(&live, &rel, &report(&["named", "stale"], "old"), 100);
        put(&live, "suggestions.tsv", &format!("gb\t{sha}\tsnap\tnamed\tbest\t\t\t2026-12-01\n"), 100);
        put(&place, &rel, &report(&["fresh"], "new"), 200);
        let read = || serde_json::from_slice::<Value>(&std::fs::read(live.join(&rel)).unwrap()).unwrap();
        let ids = |r: &Value| rows(r, "takes").iter().map(|t| t["take"].as_str().unwrap().to_string()).collect::<Vec<_>>();

        let m = merge(&place, &live).unwrap();
        assert_eq!((m.newer, m.takes), (1, 1));
        let merged = read();
        assert_eq!(ids(&merged), ["fresh", "named"]);
        assert_eq!(merged["takes"][1]["recipe"]["core"], "old");
        assert_eq!(rows(&merged, "frames").len(), 2);
        // again: the same takes
        assert_eq!(merge(&place, &live).unwrap().takes, 0);
        assert_eq!(read(), merged);

        // a newer failed capture doesn't replace it
        put(&place, &rel, "{\"ok\": false, \"error\": \"timeout\"}", 300);
        assert_eq!(merge(&place, &live).unwrap().older, 1);
        assert_eq!(read(), merged);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
