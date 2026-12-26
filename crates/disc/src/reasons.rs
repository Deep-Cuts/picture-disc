//! Why a game is not finished: a written reason a game has no more pictures to give, so it isn't
//! waiting for anything.
//!
//! `<work>/reasons.tsv` holds them, a line each: `system`, `sha1`, code, why and the day, tab
//! separated (`# ` lines are comments). The review page lists such a game apart from the pending
//! ones and says why. A finished game's line says nothing: its pictures speak.

use std::collections::BTreeMap;
use std::path::Path;

use crate::json::py_repr;
use crate::verdicts::py_lines;

pub const HEADER: &str = "# Why a game is not finished: system, sha1, code, why, day";

/// The codes a reason may carry, each with what the page calls it.
pub const CODES: [(&str, &str); 10] = [
    ("missing-roms", "ROMs missing"),
    ("not-a-game", "Not a game"),
    ("licence", "Licence blocks it"),
    ("broken", "Broken or truncated dump"),
    ("missing-media", "Missing disk or tape side"),
    ("protection", "Password or copy protection"),
    ("no-gameplay", "No gameplay to show"),
    ("core", "Core crash or CPU limit"),
    ("controls", "Never answers its controls"),
    ("unreached", "Later screens out of reach"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    pub system: String,
    pub sha1: String,
    pub code: String,
    pub why: String,
    pub day: String,
}

impl Reason {
    pub fn line(&self) -> String {
        [self.system.as_str(), &self.sha1, &self.code, &self.why, &self.day].join("\t")
    }

    /// What the page calls its code.
    pub fn label(&self) -> &'static str {
        label(&self.code).unwrap_or("Blocked")
    }
}

pub fn label(code: &str) -> Option<&'static str> {
    CODES.iter().find(|(c, _)| *c == code).map(|(_, l)| *l)
}

/// The lines of a text, `path` naming it in an error.
pub fn parse(text: &str, path: &str) -> Result<Vec<Reason>, String> {
    let mut out = Vec::new();
    for (n, line) in py_lines(text).into_iter().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        let bad = || format!("{path}:{}: not a reason line: {}", n + 1, py_repr(line));
        let [system, sha1, code, why, day] = cells[..] else { return Err(bad()) };
        if system.is_empty() || sha1.len() != 40 || label(code).is_none() || why.trim().is_empty() {
            return Err(bad());
        }
        out.push(Reason { system: system.into(), sha1: sha1.into(), code: code.into(), why: why.into(), day: day.into() });
    }
    Ok(out)
}

/// The work folder's list; none when there is no file.
pub fn read(work: &Path) -> Result<Vec<Reason>, String> {
    let path = work.join("reasons.tsv");
    match std::fs::read_to_string(&path) {
        Ok(t) => parse(&t, &path.display().to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Each explained game's reason by (system, sha1); an unreadable list explains none.
pub fn by_game(work: &Path) -> BTreeMap<(String, String), Reason> {
    match read(work) {
        Ok(v) => v.into_iter().map(|r| ((r.system.clone(), r.sha1.clone()), r)).collect(),
        Err(e) => {
            eprintln!("{e}");
            BTreeMap::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_lines_and_knows_its_codes() {
        let sha = "a".repeat(40);
        let text = format!("{HEADER}\nc64\t{sha}\tbroken\tcrashes to BASIC after the intro\t2026-12-24\n");
        let got = parse(&text, "t").unwrap();
        assert_eq!((got[0].code.as_str(), got[0].label()), ("broken", "Broken or truncated dump"));
        assert_eq!(got[0].line(), text.lines().nth(1).unwrap());
        assert!(parse(&format!("c64\t{sha}\twhatever\tx\tz\n"), "t").is_err());
        assert!(parse(&format!("c64\t{sha}\tbroken\t \tz\n"), "t").is_err());
    }
}
