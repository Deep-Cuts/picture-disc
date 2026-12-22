//! Adult-content flags on dumps, held in `<work>/adult.tsv` and published to masters.
//!
//! A line is tab-separated: `system`, `sha1`, `day` (`# ` lines are comments). The work folder
//! keeps Picture Disc's system ids (`zx`); `publish` maps them to Liner Notes' ids
//! (`zxspectrum`) when writing `masters/adult/<system>.tsv` and `--own`'s `adult.tsv`.

use std::collections::BTreeSet;
use std::path::Path;

use crate::json::py_repr;
use crate::systems;
use crate::verdicts::py_lines;

pub const HEADER: &str = "# Picture Disc adult, format 1: system, sha1, day";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Adult {
    pub system: String,
    pub sha1: String,
    pub day: String,
}

impl Adult {
    /// What one line is about: a dump.
    pub fn key(&self) -> (String, String) {
        (self.system.clone(), self.sha1.clone())
    }

    pub fn line(&self) -> String {
        [&self.system, &self.sha1, &self.day].map(String::as_str).join("\t")
    }
}

fn is_sha1_lower(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn day_ok(day: &str) -> bool {
    let b = day.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if ![0, 1, 2, 3, 5, 6, 8, 9].iter().all(|&i| b[i].is_ascii_digit()) {
        return false;
    }
    let month = (b[5] - b'0') * 10 + (b[6] - b'0');
    let dom = (b[8] - b'0') * 10 + (b[9] - b'0');
    (1..=12).contains(&month) && (1..=31).contains(&dom)
}

/// The adult lines of a text, `path` naming it in an error. Err names the first bad line.
pub fn parse(text: &str, path: &str) -> Result<Vec<Adult>, String> {
    let mut out = Vec::new();
    for (n, line) in py_lines(text).into_iter().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        if cells.len() != 3 {
            return Err(format!("{path}:{}: not an adult line: {}", n + 1, py_repr(line)));
        }
        let a = Adult { system: cells[0].to_string(), sha1: cells[1].to_string(), day: cells[2].to_string() };
        if a.system.is_empty() || !is_sha1_lower(&a.sha1) || !day_ok(&a.day) {
            return Err(format!("{path}:{}: not an adult line: {}", n + 1, py_repr(line)));
        }
        out.push(a);
    }
    Ok(out)
}

/// The adult lines of a file; a missing file gives an empty list. Err names the first bad line.
pub fn read(path: &Path) -> Result<Vec<Adult>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    parse(&text, &path.display().to_string())
}

/// Write an adult list, sorted by system and sha1, whole or not at all.
pub fn write(path: &Path, lines: &[Adult]) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut sorted: Vec<&Adult> = lines.iter().collect();
    sorted.sort_by(|a, b| (&a.system, &a.sha1).cmp(&(&b.system, &b.sha1)));
    let text: Vec<String> = std::iter::once(HEADER.to_string()).chain(sorted.iter().map(|a| a.line())).collect();
    let tmp = path.with_file_name(format!("{}.tmp", path.file_name().unwrap_or_default().to_string_lossy()));
    std::fs::write(&tmp, text.join("\n") + "\n")?;
    std::fs::rename(&tmp, path)
}

/// What is wrong with an adult list: an unknown system, a line of another system in a file named
/// for one, a bad sha1 or day, or two lines on one dump.
pub fn check(lines: &[Adult], system: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    for a in lines {
        if systems::get(&a.system).is_none() {
            out.push(format!("unknown system: {} {}", a.system, a.sha1));
        } else if let Some(s) = system.filter(|s| *s != a.system) {
            out.push(format!("a {} line in the {s} list: {}", a.system, a.sha1));
        }
        if !is_sha1_lower(&a.sha1) {
            out.push(format!("not a lowercase sha1: {} {}", a.system, a.sha1));
        }
        if !day_ok(&a.day) {
            out.push(format!("not a YYYY-MM-DD day: {} {} {}", a.system, a.sha1, a.day));
        }
        if !seen.insert(a.key()) {
            out.push(format!("two lines on one dump: {} {}", a.system, a.sha1));
        }
    }
    out
}

/// Add, update, or remove `(system, sha1)` in `<work>/adult.tsv`, written atomically.
pub fn toggle(work: &Path, system: &str, sha1: &str, is_adult: bool, day: &str) -> Result<(), String> {
    if systems::get(system).is_none() {
        return Err(format!("unknown system: {system}"));
    }
    let sha1 = sha1.to_ascii_lowercase();
    if !is_sha1_lower(&sha1) {
        return Err(format!("not a sha1: {sha1}"));
    }
    if !day_ok(day) {
        return Err(format!("not a day: {day}"));
    }
    let path = work.join("adult.tsv");
    let mut lines = read(&path)?;
    lines.retain(|a| !(a.system == system && a.sha1 == sha1));
    if is_adult {
        lines.push(Adult { system: system.to_string(), sha1, day: day.to_string() });
    }
    write(&path, &lines).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(system: &str, ch: &str, day: &str) -> Adult {
        Adult { system: system.into(), sha1: ch.repeat(40), day: day.into() }
    }

    #[test]
    fn parse_and_errors() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let text = format!("{HEADER}\n# note\n\nnes\t{a}\t2026-12-20\ngb\t{b}\t2026-01-05\n");
        let got = parse(&text, "adult.tsv").unwrap();
        assert_eq!(got, vec![row("nes", "a", "2026-12-20"), row("gb", "b", "2026-01-05")]);
        assert_eq!(got[0].line(), format!("nes\t{a}\t2026-12-20"));
        assert_eq!(got[0].key(), ("nes".to_string(), a.clone()));

        for bad in [
            format!("nes\t{a}"),
            format!("nes\t{a}\t2026-12-20\textra"),
            format!("\t{a}\t2026-12-20"),
            format!("nes\t{}\t2026-12-20", a.to_uppercase()),
            format!("nes\t{}\t2026-12-20", "a".repeat(39)),
            format!("nes\t{a}\t2026-13-01"),
            format!("nes\t{a}\t2026-00-10"),
            format!("nes\t{a}\t2026-12-32"),
            format!("nes\t{a}\tsoon"),
        ] {
            assert!(parse(&bad, "f").is_err(), "{bad}");
        }
        assert_eq!(parse(&format!("nes\t{a}"), "f").unwrap_err(), format!("f:1: not an adult line: 'nes\\t{a}'"));
    }

    #[test]
    fn check_validates_fields_and_duplicates() {
        let a = "a".repeat(40);
        let bad = [
            row("snes", "a", "2026-12-20"),
            row("nes", "b", "2026-12-20"),
            Adult { system: "gb".into(), sha1: a.to_uppercase(), day: "2026-99-01".into() },
            row("nes", "b", "2026-12-21"),
        ];
        let problems = check(&bad, Some("gb"));
        assert_eq!(
            problems,
            vec![
                format!("unknown system: snes {a}"),
                format!("a nes line in the gb list: {}", "b".repeat(40)),
                format!("not a lowercase sha1: gb {}", a.to_uppercase()),
                format!("not a YYYY-MM-DD day: gb {} 2026-99-01", a.to_uppercase()),
                format!("a nes line in the gb list: {}", "b".repeat(40)),
                format!("two lines on one dump: nes {}", "b".repeat(40)),
            ]
        );
        assert!(check(&[row("gb", "a", "2026-12-20")], Some("gb")).is_empty());
        assert!(check(&[row("gb", "a", "2026-12-20"), row("nes", "a", "2026-12-20")], None).is_empty());
    }

    #[test]
    fn read_write_and_toggle() {
        let dir = std::env::temp_dir().join(format!("pd-adult-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("adult.tsv");
        assert_eq!(read(&path).unwrap(), Vec::new());

        let (a, b) = (row("nes", "b", "2026-12-19"), row("gb", "a", "2026-12-20"));
        write(&path, &[a.clone(), row("nes", "a", "2026-12-18"), b.clone()]).unwrap();
        assert!(!path.with_file_name("adult.tsv.tmp").exists());
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            format!(
                "{HEADER}\ngb\t{}\t2026-12-20\nnes\t{}\t2026-12-18\nnes\t{}\t2026-12-19\n",
                "a".repeat(40),
                "a".repeat(40),
                "b".repeat(40)
            )
        );

        let work = dir.join("work");
        let sha_c = "c".repeat(40);
        toggle(&work, "nes", &sha_c.to_uppercase(), true, "2026-12-20").unwrap();
        assert_eq!(read(&work.join("adult.tsv")).unwrap(), vec![row("nes", "c", "2026-12-20")]);
        toggle(&work, "nes", &sha_c, true, "2026-12-21").unwrap();
        assert_eq!(read(&work.join("adult.tsv")).unwrap(), vec![row("nes", "c", "2026-12-21")]);
        toggle(&work, "gb", &"d".repeat(40), true, "2026-12-21").unwrap();
        assert_eq!(read(&work.join("adult.tsv")).unwrap().len(), 2);
        toggle(&work, "nes", &sha_c, false, "2026-12-21").unwrap();
        assert_eq!(read(&work.join("adult.tsv")).unwrap(), vec![row("gb", "d", "2026-12-21")]);
        assert!(toggle(&work, "snes", &sha_c, true, "2026-12-21").is_err());
        assert!(toggle(&work, "nes", "short", true, "2026-12-21").is_err());
        assert!(toggle(&work, "nes", &sha_c, true, "nope").is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
