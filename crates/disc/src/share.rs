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

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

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

/// Merge the work folder `from` into `into` (above).
pub fn merge(from: &Path, into: &Path) -> std::io::Result<Merged> {
    let mut all = Vec::new();
    files(from, Path::new(""), &mut all)?;
    all.sort();
    let mut done = Merged::default();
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
        put(&a, "verdicts.tsv", "mine\n");
        put(&a, "runs.tsv", "# head\n2026-12-02\tgb\taa1\n");
        put(&b, "takes/gb/bb/bb1.json", "b's");
        put(&b, "frames/gb/bb1/t.png", "png");
        put(&b, "takes/gb/aa/aa1.json", "a's");
        put(&b, "takes/gb/cc/cc1.json", "new");
        put(&b, "verdicts.tsv", "theirs\n");
        put(&b, "runs.tsv", "# head\n2026-12-01\tgb\tbb1\n2026-12-02\tgb\taa1\n");
        put(&b, "hashes.jsonl", "{\"x\": 1}\n");
        let m = merge(&b, &a).unwrap();
        assert_eq!((m.copied, m.same, m.newer, m.older), (2, 1, 1, 0));
        assert_eq!(m.marks_kept, vec!["verdicts.tsv"]);
        assert_eq!(m.lines, 2);
        let read = |rel: &str| std::fs::read_to_string(a.join(rel)).unwrap();
        assert_eq!(read("takes/gb/cc/cc1.json"), "new");
        assert_eq!(read("frames/gb/bb1/t.png"), "png");
        assert_eq!(read("verdicts.tsv"), "mine\n");
        assert_eq!(read("runs.tsv"), "# head\n2026-12-01\tgb\tbb1\n2026-12-02\tgb\taa1\n");
        assert_eq!(read("hashes.jsonl"), "{\"x\": 1}\n");
        // again: nothing new
        let m = merge(&b, &a).unwrap();
        assert_eq!((m.copied, m.newer, m.lines), (0, 0, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
