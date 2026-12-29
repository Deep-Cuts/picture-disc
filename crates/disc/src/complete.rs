//! Games whose every distinct screen is already captured: a title (real or a gameplay frame
//! standing in for one) and at least one gameplay picture, with nothing more to find.
//!
//! `<work>/complete.tsv` holds them, a line each: `system`, `sha1`, gameplay pictures, why and
//! the day, tab separated (`# ` lines are comments). A complete game is finished with fewer
//! than four gameplay pictures: `dev more`, `batch --by-game` and `search` leave it be, the
//! review page counts it finished, and `publish` writes it to masters' `complete/<system>.tsv`
//! so a scraper knows not to look further.

use std::collections::BTreeSet;
use std::path::Path;

use crate::json::py_repr;
use crate::verdicts::py_lines;

pub const HEADER: &str = "# Every distinct screen is captured: system, sha1, gameplay pictures, why, day";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Complete {
    pub system: String,
    pub sha1: String,
    pub snaps: u32,
    pub why: String,
    pub day: String,
}

impl Complete {
    pub fn line(&self) -> String {
        [self.system.as_str(), &self.sha1, &self.snaps.to_string(), &self.why, &self.day].join("\t")
    }
}

/// The lines of a text, `path` naming it in an error.
pub fn parse(text: &str, path: &str) -> Result<Vec<Complete>, String> {
    let mut out = Vec::new();
    for (n, line) in py_lines(text).into_iter().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        let bad = || format!("{path}:{}: not a complete line: {}", n + 1, py_repr(line));
        let [system, sha1, snaps, why, day] = cells[..] else { return Err(bad()) };
        let Ok(snaps) = snaps.parse() else { return Err(bad()) };
        if system.is_empty() || sha1.len() != 40 {
            return Err(bad());
        }
        out.push(Complete { system: system.into(), sha1: sha1.into(), snaps, why: why.into(), day: day.into() });
    }
    Ok(out)
}

/// The work folder's list; none when there is no file.
pub fn read(work: &Path) -> Result<Vec<Complete>, String> {
    let path = work.join("complete.tsv");
    match std::fs::read_to_string(&path) {
        Ok(t) => parse(&t, &path.display().to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Write a complete list, sorted by system and sha1, whole or not at all.
pub fn write(path: &Path, lines: &[Complete]) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut sorted: Vec<&Complete> = lines.iter().collect();
    sorted.sort_by(|a, b| (&a.system, &a.sha1).cmp(&(&b.system, &b.sha1)));
    let text: Vec<String> = std::iter::once(HEADER.to_string()).chain(sorted.iter().map(|c| c.line())).collect();
    let tmp = path.with_file_name(format!("{}.{}.tmp", path.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    std::fs::write(&tmp, text.join("\n") + "\n")?;
    std::fs::rename(&tmp, path)
}

/// Add, update, or remove `(system, sha1)` in `<work>/complete.tsv`, written atomically.
pub fn set_entry(work: &Path, system: &str, sha1: &str, entry: Option<(u32, &str)>, day: &str) -> Result<(), String> {
    if crate::systems::get(system).is_none() {
        return Err(format!("unknown system: {system}"));
    }
    let sha1 = sha1.to_ascii_lowercase();
    if !crate::verify::is_hex(&sha1, 40) {
        return Err(format!("not a sha1: {sha1}"));
    }
    let day_ok = day.len() == 10
        && day.as_bytes()[4] == b'-'
        && day.as_bytes()[7] == b'-'
        && [0, 1, 2, 3, 5, 6, 8, 9].iter().all(|&i| day.as_bytes()[i].is_ascii_digit());
    if !day_ok {
        return Err(format!("not a day: {day}"));
    }
    let path = work.join("complete.tsv");
    let mut lines = read(work)?;
    lines.retain(|c| !(c.system == system && c.sha1 == sha1));
    if let Some((snaps, why)) = entry {
        let why = why.replace(['\t', '\n', '\r'], " ").trim().to_string();
        let why = if why.is_empty() { "complete as captured".to_string() } else { why };
        lines.push(Complete { system: system.to_string(), sha1, snaps, why, day: day.to_string() });
    }
    write(&path, &lines).map_err(|e| e.to_string())
}

/// (system, sha1) of every complete game; an unreadable list counts none.
pub fn set(work: &Path) -> BTreeSet<(String, String)> {
    match read(work) {
        Ok(v) => v.into_iter().map(|c| (c.system, c.sha1)).collect(),
        Err(e) => {
            eprintln!("{e}");
            BTreeSet::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_lines() {
        let sha = "a".repeat(40);
        let text = format!("{HEADER}\nc64\t{sha}\t2\tsingle screen\t2026-12-24\n");
        let got = parse(&text, "t").unwrap();
        assert_eq!((got[0].snaps, got[0].why.as_str()), (2, "single screen"));
        assert_eq!(got[0].line(), text.lines().nth(1).unwrap());
        assert!(parse("c64\tx\t1\ty\tz\n", "t").is_err());
    }
}
