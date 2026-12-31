//! A straight system's takes (System.straight) made again by runs from power-on, judged again
//! on what those runs drew: the capture picked them from restored states, which can show the
//! game otherwise than any run without them does (docs/amiga.md).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::json::{float, round};
use crate::pixels;
use crate::systems::System;
use crate::takes::{self, BLANK_SNAP, MOVE_HIGH, MOVE_LOW, SPARSE};

/// The frames tried for a take whose own doesn't pass, nearest first.
const AROUND: [i64; 12] = [30, -30, 90, -90, 210, -210, 420, -420, 900, -900, 1800, -1800];

/// What the pixel rules read of a frame a run drew, for judging it again.
pub(crate) fn read(px: &[u32], width: u32, height: u32, sampler: &mut pixels::Sampler) -> Value {
    let (w, h) = (width as usize, height as usize);
    let page = pixels::page(px, w, h, sampler.tally());
    json!({"glyphs": page.glyphs, "filled": page.filled, "letters": page.letters, "lines": page.lines,
           "screen": pixels::screen(px, w, h)})
}

/// The frames a run is asked for beside a take's own.
pub fn around(frame: i64) -> impl Iterator<Item = i64> {
    AROUND.iter().map(move |d| frame + d).filter(|&f| f > 0)
}

/// A sample of a run's timeline: frame, background share, detail, colours, difference.
struct Sample(i64, f64, f64, u64, f64);

fn samples(run: &Value) -> Vec<Sample> {
    let rows = run["timeline"]["samples"].as_array().into_iter().flatten();
    rows.filter_map(|s| Some(Sample(s[0].as_i64()?, s[1].as_f64()?, s[2].as_f64()?, s[3].as_u64()?, s[4].as_f64()?))).collect()
}

/// A take's facts with what the straight run showed at `frame` in place of the capture's.
fn facts(old: &Value, run: &Value, row: &Value, frame: i64, fps: i64) -> Map<String, Value> {
    let mut out = old.as_object().cloned().unwrap_or_default();
    let all = samples(run);
    if let Some(i) = (0..all.len()).min_by_key(|&i| (all[i].0 - frame).abs()) {
        let s = &all[i];
        let near: Vec<&Sample> = all.iter().filter(|n| (n.0 - s.0).abs() <= fps).collect();
        let later: Vec<&&Sample> = near.iter().filter(|n| n.0 > s.0).collect();
        let moving = |n: &Sample| (MOVE_LOW..=MOVE_HIGH).contains(&n.4);
        let share = |of: usize, all: usize| float(round(of as f64 / all.max(1) as f64, 4));
        for (k, v) in [("bg", s.1), ("detail", s.2), ("diff", s.4)] {
            out.insert(k.into(), float(v));
        }
        out.insert("colours".into(), s.3.into());
        let blank = near.iter().any(|n| n.1 >= BLANK_SNAP && (n.3 as usize) < SPARSE);
        let cut = s.4 > MOVE_HIGH || all.get(i + 1).is_some_and(|n| n.4 > MOVE_HIGH);
        out.insert("fade".into(), (blank || cut).into());
        out.insert("moves".into(), share(near.iter().filter(|n| moving(n)).count(), near.len()));
        if !later.is_empty() {
            out.insert("goes_on".into(), share(later.iter().filter(|n| moving(n)).count(), later.len()));
        }
    }
    out.extend(row["read"].as_object().cloned().unwrap_or_default());
    out.insert("repeats".into(), true.into());
    out
}

/// Why a straight frame won't do for this take. A frame a player chose need only show something.
fn reasons(take: &Value, facts: &Map<String, Value>, screens: &[(String, String)]) -> Vec<&'static str> {
    let kind = take["kind"].as_str().unwrap_or("snap");
    let mut out = takes::judge(facts, kind, screens);
    // A take the rules had turned down and a mark chose anyway: not again for the same.
    let allowed = take["reasons"].as_array();
    out.retain(|r| *r == "blank" || !allowed.is_some_and(|a| a.iter().any(|x| x == r)));
    if take["how"] == crate::pick::hand::BY_HAND {
        out.retain(|r| *r == "blank");
    }
    out
}

/// The report with its takes and rejects as the straight runs drew them. `of` names each row's
/// run and the capture's picture by line and frame, `runs` what each run gave. A take whose
/// frame doesn't pass moves to the nearest that does, or else is a reject.
pub fn settle(system: &System, mut report: Value, of: &BTreeMap<(String, i64), (String, String)>, runs: &BTreeMap<String, Value>) -> Value {
    let screens = crate::verdicts::builtin_screens(system.id);
    let fps = report["av"]["fps"].as_f64().filter(|f| *f > 0.0).unwrap_or(50.0).round() as i64;
    let frame_of = |key: &str, frame: i64| -> Option<&Value> {
        runs.get(key)?["frames"].as_array()?.iter().find(|f| f["frame"].as_i64() == Some(frame))
    };
    let place = |t: &Value| Some((t["line"].as_str()?.to_string(), t["frame"].as_i64()?));
    let takes = report["takes"].as_array().cloned().unwrap_or_default();
    let rejects = report["rejects"].as_array().cloned().unwrap_or_default();
    let (mut kept, mut out): (Vec<Value>, Vec<Value>) = Default::default();
    // Where each row's picture went, by line and frame.
    let mut moved: BTreeMap<(String, i64), (i64, Value)> = BTreeMap::new();
    let mut used: BTreeSet<String> = BTreeSet::new();
    let (mut redrawn, mut lost) = (0, 0);
    for mut t in takes {
        let Some(at) = place(&t) else { continue };
        let Some((key, old)) = of.get(&at) else { continue };
        let Some(run) = runs.get(key) else { continue };
        let mut turned_down = None;
        // Pictures looked at and turned down (`formulas straighten --avoid`).
        let avoid = t["avoid"].as_array().cloned().unwrap_or_default();
        let found = std::iter::once(at.1).chain(around(at.1)).find_map(|frame| {
            let row = frame_of(key, frame)?;
            let take = row["take"].as_str()?;
            if used.contains(take) || avoid.iter().any(|a| a == take) {
                return None;
            }
            // The very picture the capture judged.
            if frame == at.1 && take == old {
                return Some((frame, row, t["facts"].clone()));
            }
            let facts = facts(&t["facts"], run, row, frame, fps);
            let why = reasons(&t, &facts, &screens);
            if why.is_empty() {
                return Some((frame, row, Value::Object(facts)));
            }
            turned_down.get_or_insert((frame, row, facts, why));
            None
        });
        match found {
            Some((frame, row, facts)) => {
                redrawn += usize::from(row["take"] != old.as_str());
                used.insert(row["take"].as_str().unwrap_or("").to_string());
                (t["take"], t["frame"], t["facts"]) = (row["take"].clone(), frame.into(), facts);
                moved.insert(at, (frame, row.clone()));
                kept.push(t);
            }
            None => {
                lost += 1;
                let Some((frame, row, facts, why)) = turned_down else { continue };
                (t["take"], t["frame"], t["facts"]) = (row["take"].clone(), frame.into(), Value::Object(facts));
                (t["reason"], t["reasons"]) = (why[0].into(), json!(why));
                t.as_object_mut().expect("a take").remove("rank");
                moved.insert(at, (frame, row.clone()));
                out.push(t);
            }
        }
    }
    for mut t in rejects {
        let Some(at) = place(&t) else { continue };
        let Some((key, old)) = of.get(&at) else { continue };
        let (Some(run), Some(row)) = (runs.get(key), frame_of(key, at.1)) else { continue };
        if row["take"].as_str() != Some(old) {
            let facts = facts(&t["facts"], run, row, at.1, fps);
            let why = reasons(&t, &facts, &screens);
            if !why.is_empty() {
                (t["reason"], t["reasons"]) = (why[0].into(), json!(why));
            } else if t["reason"] == "unstable" {
                (t["reason"], t["reasons"]) = ("other".into(), json!(["other"]));
            }
            (t["take"], t["facts"]) = (row["take"].clone(), Value::Object(facts));
        }
        moved.entry(at).or_insert((t["frame"].as_i64().unwrap_or(0), row.clone()));
        out.push(t);
    }
    out.retain(|t| t["take"].as_str().is_some_and(|id| !used.contains(id)));
    for kind in ["title", "snap"] {
        for (i, t) in kept.iter_mut().filter(|t| t["kind"] == kind).enumerate() {
            t["rank"] = (i + 1).into();
        }
    }
    let mut frames = Vec::new();
    for mut f in report["frames"].as_array().cloned().unwrap_or_default() {
        let Some((frame, row)) = place(&f).and_then(|at| moved.get(&at)) else { continue };
        for k in ["take", "width", "height", "colours", "bytes", "file"] {
            f[k] = row[k].clone();
        }
        f["frame"] = (*frame).into();
        let take = f["take"].as_str().unwrap_or("");
        let named = |rows: &[Value]| rows.iter().find(|t| t["take"] == take && t["kind"] == f["kind"]).cloned();
        match (named(&kept), named(&out)) {
            (Some(t), _) => {
                f["rank"] = t["rank"].clone();
                f.as_object_mut().expect("a frame").remove("reason");
            }
            (None, Some(t)) => {
                f["reason"] = t["reason"].clone();
                f.as_object_mut().expect("a frame").remove("rank");
            }
            (None, None) => continue,
        }
        frames.push(f);
    }
    for kind in ["title", "snap"] {
        let best = kept.iter().find(|t| t["kind"] == kind).map_or(Value::Null, |b| {
            let mut b = b.as_object().cloned().unwrap_or_default();
            for k in ["kind", "facts", "rank"] {
                b.remove(k);
            }
            Value::Object(b)
        });
        if report["picks"].is_object() {
            report["picks"][kind] = best;
        }
    }
    report["again"] = json!({"ok": true, "takes": of.len(), "redrawn": redrawn, "lost": lost});
    report["takes"] = kept.into();
    report["rejects"] = out.into();
    report["frames"] = frames.into();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems;

    // Amiga takes picked from restored states showed another game than a run from power-on
    // does (413 of 789 replayed, 2026-12-30), and the straight frame may be a blank one.
    #[test]
    fn a_take_the_straight_run_drew_blank_moves_to_a_frame_that_plays() {
        let amiga = systems::get("amiga").unwrap();
        assert!(amiga.straight && amiga.replayed);
        // A replayed system on the wall clock draws a game that reads the time differently each run.
        assert!(!amiga.clock.is_empty());
        let sample = |f: i64, bg: f64, colours: u64| json!([f, bg, 0.5, colours, 0.1]);
        let row = |f: i64, take: &str| json!({"frame": f, "take": take, "file": format!("{take}.png")});
        let report = json!({"av": {"fps": 50.0}, "cpu": {"total": 0.0},
            "takes": [{"kind": "snap", "line": "played", "frame": 600, "take": "restored", "rank": 1, "facts": {}}],
            "rejects": [], "frames": [{"kind": "snap", "line": "played", "frame": 600, "take": "restored"}]});
        let of = [(("played".to_string(), 600), ("k".to_string(), "restored".to_string()))].into();
        let run = json!({"timeline": {"samples": [sample(510, 0.2, 20), sample(600, 1.0, 1)]},
                         "frames": [row(600, "black"), row(510, "playing")]});
        let got = settle(amiga, report, &of, &[("k".to_string(), run)].into());
        assert_eq!((&got["takes"][0]["take"], &got["takes"][0]["frame"]), (&json!("playing"), &json!(510)));
        assert_eq!(got["frames"][0]["file"], "playing.png");
    }
}
