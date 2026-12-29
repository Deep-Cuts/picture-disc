//! The view-only gallery `picture-disc review` serves (docs/review.md): each game's pictures as they
//! will go out, large, for the owner to look over what the agents decided. Nothing on it marks.
//!
//! A game's pictures are its title and gameplay takes after the marks in verdicts.tsv, ranked as
//! publishing ranks them (verdicts::ranked): best first, places kept, bad ones out, a `none` empties
//! its kind. A game nobody marked shows the agent's suggestions, or the rules' own picks. A marked one
//! with suggestions newer than its marks shows those, and is listed **New picks**.
//!
//! Each game is in one list: **finished** (marked, with a title and gameplay, and neither kind
//! waiting for more), **pending** (marked, but a kind is empty, `none` or still needs a better one,
//! so the next batch tries it again), **blocked** (pending, or with nothing to mark, but with a
//! written reason it has no more to give: reasons.rs) or **unchecked** (pictures nobody has marked
//! yet). Adult-tagged games (adult.tsv) are also a list of their own.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::Serialize;

use crate::adult::Adult;
use crate::exclude;
use crate::reasons::Reason;
use crate::rotate::Rotate;
use crate::sheet::{MarksBySys, SlimReport, SlimTake};
use crate::verdicts::Verdict;

/// The page, with `__TITLE__` and `__DATA__` to fill.
pub const TEMPLATE: &str = include_str!("gallery.html");
const KINDS: [&str; 2] = ["title", "snap"];
/// Gameplay places a game has (docs/review.md).
const PLACES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Finished,
    Pending,
    Blocked,
    Unchecked,
}

/// What a game shows: its title takes and gameplay takes, best first, and which kinds still need one.
#[derive(Debug, Default, PartialEq)]
pub struct Picks {
    pub title: Vec<String>,
    pub play: Vec<String>,
    pub need_title: bool,
    pub need_play: bool,
}

fn good(v: &Verdict) -> bool {
    matches!(v.verdict.as_str(), "ok" | "best")
}

/// A game's pictures after `marks` (its own lines), as verdicts::ranked orders them.
pub fn picks(r: &SlimReport, marks: &[Verdict]) -> Picks {
    let said = |kind: &str, take: &str| marks.iter().find(|v| v.kind == kind && v.take == take);
    let id = |t: &SlimTake| t.take.clone();
    let mut out = Picks::default();
    for kind in KINDS {
        let none = said(kind, "*").is_some_and(|v| v.verdict == "none");
        let more = marks.iter().any(|v| v.kind == kind && v.more());
        let mut these: Vec<String> = Vec::new();
        if !none {
            let mut kept: Vec<&SlimTake> = r.takes.iter().filter(|t| t.kind.as_deref() == Some(kind)).collect();
            kept.sort_by_key(|t| t.rank.unwrap_or(i64::MAX));
            let back = r
                .rejects
                .iter()
                .chain(&r.contributed)
                .filter(|t| t.kind.as_deref() == Some(kind) && t.take.as_deref().and_then(|x| said(kind, x)).is_some_and(good));
            for t in kept.into_iter().chain(back) {
                let Some(x) = id(t) else { continue };
                if said(kind, &x).is_some_and(|v| v.verdict == "bad") || these.contains(&x) {
                    continue;
                }
                these.push(x);
            }
            // A take moved here from the other kind.
            for t in r.takes.iter().chain(&r.rejects).chain(&r.contributed).filter(|t| t.kind.as_deref() != Some(kind)) {
                let Some(x) = id(t) else { continue };
                if said(kind, &x).is_some_and(good) && !these.contains(&x) {
                    these.push(x);
                }
            }
            these.sort_by_key(|x| said(kind, x).and_then(Verdict::place).unwrap_or(usize::MAX));
        }
        let need = none || more || these.is_empty();
        if kind == "title" {
            these.truncate(1);
            (out.title, out.need_title) = (these, need);
        } else {
            these.truncate(PLACES);
            (out.play, out.need_play) = (these, need);
        }
    }
    out
}

/// What a returned game shows when picks were suggested since: for each kind with a good take nobody
/// judged, what is suggested now (less what was turned down) in place of the marks, as the sheet's
/// quick view does. None when nothing is new.
fn with_new(mine: &[Verdict], suggested: &[Verdict]) -> Option<Vec<Verdict>> {
    let newest = mine.iter().map(|v| v.day.as_str()).max()?;
    let kinds: BTreeSet<&str> = suggested
        .iter()
        .filter(|s| good(s) && s.day.as_str() > newest && !mine.iter().any(|v| v.take == s.take))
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

/// Whether every take the game keeps has a mark (board.rs counts a game reviewed by this). None fit
/// doesn't cover a picture found afterwards, by hand or by a search.
pub fn all_marked(r: &SlimReport, marks: &[Verdict]) -> bool {
    let marked = |kind: &str, take: &str, hand: bool| marks.iter().any(|v| v.kind == kind && (v.take == take || (v.take == "*" && !hand)));
    r.takes.iter().chain(&r.contributed).all(|t| {
        let (Some(kind), Some(take)) = (t.kind.as_deref(), t.take.as_deref()) else { return true };
        marked(kind, take, matches!(t.how.as_deref(), Some("by hand" | "search")))
    })
}

/// Which list a game is in, by its own marks. A game marked complete (complete.rs: every screen it
/// has is captured) needs no more than the pictures it has, a title and gameplay at least.
pub fn status(r: &SlimReport, marks: &[Verdict], complete: bool, explained: bool) -> Status {
    match marked_status(r, marks, complete) {
        Status::Pending if explained => Status::Blocked,
        // A dump that gave no picture at all has nothing to mark: its reason is all there is.
        Status::Unchecked if explained && r.takes.is_empty() && r.contributed.is_empty() => Status::Blocked,
        s => s,
    }
}

/// The list its marks alone put a game in.
fn marked_status(r: &SlimReport, marks: &[Verdict], complete: bool) -> Status {
    if marks.is_empty() || !all_marked(r, marks) {
        return Status::Unchecked;
    }
    let p = picks(r, marks);
    if done(&p, complete) {
        return Status::Finished;
    }
    if p.need_title || p.need_play {
        Status::Pending
    } else {
        Status::Finished
    }
}

/// Whether a complete game has what there is of it.
fn done(p: &Picks, complete: bool) -> bool {
    complete && !p.title.is_empty() && !p.play.is_empty()
}

#[derive(Serialize)]
struct GameOut<'a> {
    /// marked, and shown with suggestions made since (with_new)
    nw: bool,
    /// system, sha1, name
    s: &'a str,
    h: &'a str,
    n: &'a str,
    /// title and gameplay takes
    t: Vec<String>,
    p: Vec<String>,
    st: Status,
    /// needs a title, needs gameplay
    nt: bool,
    ng: bool,
    /// complete: every screen it has is captured
    c: bool,
    /// adult-tagged, display rotation
    a: bool,
    r: u16,
    /// why a blocked game has no more to give: its code's name, then the game's own words
    #[serde(skip_serializing_if = "Option::is_none")]
    w: Option<(&'a str, &'a str)>,
    /// identification source (no-intro, tosec, title-match, unidentified) and raw filename when renamed
    #[serde(skip_serializing_if = "Option::is_none")]
    l: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    f: Option<&'a str>,
}

#[derive(Serialize)]
struct PageOut<'a> {
    title: &'a str,
    games: Vec<GameOut<'a>>,
    /// the list it opens on
    list: &'a str,
}

/// What a gallery shows, the games in the order given.
pub struct Shown<'a> {
    pub title: &'a str,
    pub games: &'a [(&'a SlimReport, Option<&'a str>)],
    pub marks: &'a MarksBySys,
    pub suggestions: &'a MarksBySys,
    pub adult: &'a [Adult],
    pub rotate: &'a [Rotate],
    /// the dumps marked complete (complete::set)
    pub complete: &'a BTreeSet<(String, String)>,
    /// why games have no more to give (reasons::by_game)
    pub reasons: &'a BTreeMap<(String, String), Reason>,
    /// identification source and matched name per dump (sheet::identify_dumps)
    pub idents: &'a HashMap<(String, String), crate::sheet::Ident>,
    /// the list it opens on: finished, pending, blocked, unchecked, adult or all
    pub list: &'a str,
}

/// The gallery page.
pub fn html(s: &Shown) -> String {
    let adult: HashSet<(&str, &str)> = s.adult.iter().map(|a| (a.system.as_str(), a.sha1.as_str())).collect();
    let of =
        |by: &MarksBySys, r: &SlimReport| -> Vec<Verdict> { by.get(&r.system).and_then(|m| m.get(&r.sha1)).cloned().unwrap_or_default() };
    let games = s
        .games
        .iter()
        .filter(|(r, _)| !exclude::built_in(&r.sha1))
        .map(|&(r, name)| {
            let mine = of(s.marks, r);
            let suggested = of(s.suggestions, r);
            // A returned game, as in the sheet's quick view: marked, with a kept take still unmarked.
            let new = with_new(&mine, &suggested).filter(|_| !all_marked(r, &mine));
            let nw = new.is_some();
            let shown = if mine.is_empty() { suggested } else { new.unwrap_or_else(|| mine.clone()) };
            let p = picks(r, &shown);
            let complete = s.complete.contains(&(r.system.clone(), r.sha1.clone()));
            let done = done(&p, complete);
            let reason = s.reasons.get(&(r.system.clone(), r.sha1.clone()));
            let ident = s.idents.get(&(r.system.clone(), r.sha1.clone()));
            let matched = ident.and_then(|i| i.matched.as_deref());
            let shown_name = name.filter(|n| !n.is_empty()).or(matched).unwrap_or(&r.name);
            let raw_file = matched.filter(|_| !r.name.is_empty() && r.name != shown_name).map(|_| r.name.as_str());
            let st = status(r, &mine, complete, reason.is_some());
            GameOut {
                nw,
                s: &r.system,
                h: &r.sha1,
                n: shown_name,
                st,
                w: reason.filter(|_| st == Status::Blocked).map(|x| (x.label(), x.why.as_str())),
                l: ident.and_then(|i| i.list),
                f: raw_file,
                nt: p.need_title && !done,
                ng: p.need_play && !done,
                c: done,
                t: p.title,
                p: p.play,
                a: adult.contains(&(r.system.as_str(), r.sha1.as_str())),
                r: s.rotate.iter().find(|x| x.system == r.system && x.sha1 == r.sha1).map_or(0, |x| x.degrees),
            }
        })
        .collect();
    let page = PageOut { title: s.title, games, list: s.list };
    let blob = serde_json::to_string(&page).expect("page JSON serializes").replace("</", "<\\/");
    let title = s.title.replace('&', "&amp;").replace('<', "&lt;");
    TEMPLATE.replace("__TITLE__", &title).replace("__DATA__", &blob)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(kind: &str, take: &str, rank: Option<i64>) -> SlimTake {
        SlimTake { kind: Some(kind.into()), take: Some(take.into()), rank, ..SlimTake::default() }
    }

    fn v(kind: &str, take: &str, verdict: &str, r: &str) -> Verdict {
        Verdict {
            system: "gb".into(),
            sha1: "a".into(),
            kind: kind.into(),
            take: take.into(),
            verdict: verdict.into(),
            reason: String::new(),
            r#ref: r.into(),
            day: "2026-12-23".into(),
        }
    }

    #[test]
    fn picks_follow_the_marks_as_publishing_ranks_them() {
        let r = SlimReport {
            system: "gb".into(),
            sha1: "a".into(),
            takes: vec![t("title", "t1", Some(1)), t("snap", "s1", Some(1)), t("snap", "s2", Some(2))],
            rejects: vec![t("snap", "r1", None), t("title", "r2", None)],
            ..SlimReport::default()
        };
        // Nobody marked it: the rules' picks, and it is unchecked.
        let p = picks(&r, &[]);
        assert_eq!(
            (p.title.clone(), p.play.clone(), p.need_title, p.need_play),
            (vec!["t1".into()], vec!["s1".into(), "s2".into()], false, false)
        );
        assert_eq!(status(&r, &[], false, false), Status::Unchecked);

        let marks = [
            v("title", "t1", "best", ""),
            v("snap", "s1", "bad", ""),
            v("snap", "s2", "ok", "@2"),
            v("snap", "r1", "best", ""),
            v("snap", "r2", "ok", "@3"),
        ];
        let p = picks(&r, &marks);
        assert_eq!(p.play, ["r1", "s2", "r2"]);
        assert_eq!(status(&r, &marks, false, false), Status::Finished);

        let more = [v("title", "t1", "best", ""), v("snap", "s1", "best", "more"), v("snap", "s2", "bad", "")];
        assert_eq!(status(&r, &more, false, false), Status::Pending);
        assert_eq!(status(&r, &more, true, false), Status::Finished);
        assert_eq!(status(&r, &more, false, true), Status::Blocked);
        assert_eq!(status(&r, &marks, false, true), Status::Finished);
        assert_eq!(status(&r, &[], true, false), Status::Unchecked);
        let none = [v("title", "*", "none", ""), v("snap", "s1", "best", ""), v("snap", "s2", "ok", "@2")];
        let p = picks(&r, &none);
        assert!(p.title.is_empty() && p.need_title && !p.need_play);
        assert_eq!(status(&r, &none, false, false), Status::Pending);
        // A kept take left without a mark leaves the game unchecked.
        assert_eq!(status(&r, &[v("title", "t1", "best", "")], false, false), Status::Unchecked);
    }

    #[test]
    fn a_marked_game_shows_the_picks_suggested_since() {
        let r = SlimReport {
            system: "gb".into(),
            sha1: "a".into(),
            takes: vec![t("title", "t1", Some(1))],
            rejects: vec![t("snap", "new", None), t("snap", "seen", None)],
            ..SlimReport::default()
        };
        let since = |day: &str, take: &str| Verdict { day: day.into(), ..v("snap", take, "best", "") };
        let marks = [v("title", "t1", "best", ""), v("snap", "*", "none", ""), v("snap", "seen", "bad", "")];
        assert_eq!(with_new(&marks, &[since("2026-12-23", "new"), since("2026-12-28", "seen")]), None);
        let shown = with_new(&marks, &[since("2026-12-28", "new")]).expect("a newer pick");
        assert_eq!(picks(&r, &shown).play, ["new"]);
    }
}
