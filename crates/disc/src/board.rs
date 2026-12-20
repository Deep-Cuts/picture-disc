//! The front page of `picture-disc review`: which systems are ready to look at, which are being
//! worked on, and which haven't been started (docs/review.md, "The front page").
//!
//! A system's stage and the words beside it come from a file kept by hand, board.toml. How far the
//! review is comes from the work folder each time the page loads, by the review page's own rule for
//! a game that is done (sheet.html, `reviewed`), so a game that gets new pictures counts as left again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::verdicts::{self, Verdict};
use crate::{games, sheet};

const TEMPLATE: &str = include_str!("board.html");
const KINDS: [&str; 2] = ["title", "snap"];

/// Where a system is: its games can be reviewed, are being captured or worked on, or wait their turn.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Ready,
    Working,
    Next,
    Later,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    #[serde(default)]
    pub system: Vec<Entry>,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub stage: Stage,
    /// Its id here: with it the page links to its games and counts them in the work folder.
    pub id: Option<String>,
    #[serde(default)]
    pub note: String,
    /// For one captured in another work folder: its games, and those with a title and gameplay.
    pub games: Option<u64>,
    pub both: Option<u64>,
    /// For one not started: about how many files the library has.
    pub files: Option<u64>,
    /// Optional named subset under `<work>/review/<set>.txt` to show only those games.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
}

/// How far the review of a system is, a game each.
#[derive(Debug, Default, PartialEq, serde::Serialize)]
pub struct Count {
    pub games: u64,
    /// Marked, with nothing new since.
    pub reviewed: u64,
    /// Still to look at, and how many of those were marked before they got new pictures.
    pub left: u64,
    pub again: u64,
    /// Reviewed, but still without a real title or gameplay.
    pub title: u64,
    pub gameplay: u64,
    pub unfinished: u64,
}

/// Count the games of `reports` (sheet::reports) by the marks on them.
pub fn count(reports: &[Value], marks: &[Verdict]) -> Count {
    let mut on: BTreeMap<(&str, &str), Vec<&Verdict>> = BTreeMap::new();
    for v in marks {
        on.entry((&v.system, &v.sha1)).or_default().push(v);
    }
    let mut c = Count { games: reports.len() as u64, ..Count::default() };
    for r in reports {
        let of = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("");
        let marks = on.get(&(of("system"), of("sha1"))).map_or(&[][..], Vec::as_slice);
        let kept: BTreeSet<(&str, &str, bool)> = ["takes", "contributed"]
            .iter()
            .filter_map(|k| r.get(*k)?.as_array())
            .flatten()
            .filter_map(|t| Some((t.get("kind")?.as_str()?, t.get("take")?.as_str()?, t.get("how").is_some_and(|h| h == "by hand"))))
            .collect();
        // None fit doesn't cover a picture found by hand afterwards (sheet.html, `byHand`).
        let marked =
            |kind: &str, take: &str, hand: bool| marks.iter().any(|v| v.kind == kind && (v.take == take || (v.take == "*" && !hand)));
        if !kept.iter().all(|&(kind, take, hand)| marked(kind, take, hand)) {
            c.left += 1;
            c.again += u64::from(!marks.is_empty());
        } else if !marks.is_empty() {
            c.reviewed += 1;
            let [title, gameplay] = KINDS.map(|k| marks.iter().any(|v| v.kind == k && (v.verdict == "none" || v.more())));
            c.title += u64::from(title);
            c.gameplay += u64::from(gameplay);
            c.unfinished += u64::from(title || gameplay);
        }
    }
    c
}

/// The front page, from the board file and the work folder.
pub fn page(file: &Path, work: &Path, by_game: bool, marks: &[Verdict]) -> Result<String, String> {
    let said = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
    let board: Board = toml::from_str(&std::fs::read_to_string(file).map_err(|e| said(&e))?).map_err(|e| said(&e))?;
    let changed = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let counted = |e: &Entry| -> Result<Option<Count>, String> {
        let Some(id) = e.id.as_deref().filter(|id| work.join("takes").join(id).is_dir()) else { return Ok(None) };
        let mut reports = sheet::reports(work, Some(id));
        if by_game {
            reports = games::one_a_game(reports, work)?;
        }
        if let Some(set_name) = e.set.as_deref() {
            let want = crate::review::read_set(work, id, set_name)?.unwrap_or_default();
            reports = crate::review::filter_reports(reports, &want);
        }
        Ok(Some(count(&reports, marks)))
    };
    // A system each, at once: a page of them all reads thousands of reports.
    let counts: Vec<Result<Option<Count>, String>> = std::thread::scope(|s| {
        let all: Vec<_> = board.system.iter().map(|e| s.spawn(|| counted(e))).collect();
        all.into_iter().map(|t| t.join().unwrap_or_else(|_| Err("counting stopped".into()))).collect()
    });
    let mut systems = Vec::new();
    for (e, c) in board.system.iter().zip(counts) {
        let mut v = serde_json::to_value(e).map_err(|e| e.to_string())?;
        v["count"] = serde_json::to_value(c?).map_err(|e| e.to_string())?;
        systems.push(v);
    }
    let data = json!({"systems": systems, "changed": changed.map(|t| t.as_secs())});
    Ok(TEMPLATE.replace("__DATA__", &data.to_string().replace("</", "<\\/")))
}

/// The marks so far in a work folder.
pub fn marks(work: &Path) -> Result<Vec<Verdict>, String> {
    let path: PathBuf = work.join("verdicts.tsv");
    if path.is_file() {
        verdicts::read(&path)
    } else {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_counts_as_the_review_page_counts_it() {
        let game = |sha1: &str, takes: &[(&str, &str)]| {
            let takes: Vec<Value> = takes.iter().map(|(k, t)| json!({"kind": k, "take": t, "rank": 1})).collect();
            json!({"system": "gb", "sha1": sha1, "takes": takes, "rejects": [{"kind": "snap", "take": "r"}]})
        };
        let both = [("title", "t"), ("snap", "s")];
        let mut found = game("found", &both);
        found["takes"][0]["how"] = "by hand".into();
        let mut refused = found.clone();
        refused["sha1"] = "refused".into();
        let reports = [
            game("new", &both),
            game("done", &both),
            game("more", &both),
            game("none", &both),
            game("again", &both),
            game("bare", &[]),
            found,
            refused,
        ];
        let mark = |sha1: &str, kind: &str, take: &str, verdict: &str, r: &str| Verdict {
            system: "gb".into(),
            sha1: sha1.into(),
            kind: kind.into(),
            take: take.into(),
            verdict: verdict.into(),
            reason: String::new(),
            r#ref: r.into(),
            day: "2026-12-19".into(),
        };
        let marks = [
            mark("done", "title", "t", "best", ""),
            mark("done", "snap", "s", "bad", ""),
            mark("done", "snap", "r", "best", ""),
            mark("more", "title", "t", "best", ""),
            mark("more", "snap", "s", "best", "more"),
            mark("none", "title", "*", "none", ""),
            mark("none", "snap", "s", "best", ""),
            mark("found", "title", "*", "none", ""),
            mark("found", "snap", "s", "best", ""),
            mark("refused", "title", "*", "none", ""),
            mark("refused", "title", "t", "bad", ""),
            mark("refused", "snap", "s", "best", ""),
            mark("again", "title", "t", "best", ""),
            mark("again", "snap", "old", "best", ""),
        ];
        let want = Count { games: 8, reviewed: 4, left: 3, again: 2, title: 2, gameplay: 1, unfinished: 3 };
        assert_eq!(count(&reports, &marks), want);
    }
}
