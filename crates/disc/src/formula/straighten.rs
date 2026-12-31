//! `formulas straighten`: a straight system's published formulas made to come back from
//! power-on. Takes picked before System.straight were renders of restored states; each run is
//! made again straight and each take judged there (straight.rs), moving to a nearby frame or
//! being dropped when it doesn't pass.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{json, Value};

use super::{rebase, row_of, Formula, Pick, Replay, Run};
use crate::systems::System;

/// What became of a formula: the one that now replays (None when no take is left), and a row
/// for each take that changed: its old id (`was`), what it is now and whether it was dropped.
pub struct Straightened {
    pub formula: Option<Formula>,
    pub takes: usize,
    pub changes: Vec<Value>,
}

/// `report` is the dump's own, for what the capture knew of each take, `avoid` pictures not to
/// pick again. Pictures of the changed takes go in `out`.
pub fn straighten(
    system: &'static System,
    replay: &Replay,
    f: &Formula,
    report: Option<&Value>,
    avoid: &BTreeSet<String>,
    out: &Path,
    tmp: &Path,
) -> Result<Straightened, String> {
    let mut runs: Vec<Run> = Vec::new();
    let mut changes = Vec::new();
    let mut used: BTreeSet<(String, String)> = BTreeSet::new();
    let mut takes = 0;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    for (i, run) in f.runs.iter().enumerate() {
        takes += run.takes.len();
        let mut recipe = run.script.clone();
        recipe["core"] = run.core.clone().into();
        let rows: Vec<Value> = run
            .takes
            .iter()
            .map(|p| {
                let mut row = report.and_then(|r| row_of(r, &p.take)).cloned().unwrap_or_else(|| json!({}));
                (row["kind"], row["take"], row["frame"]) = (p.kind.clone().into(), p.take.clone().into(), p.frame.into());
                (row["line"], row["recipe"], row["was"]) = ("run".into(), recipe.clone(), p.take.clone().into());
                row["avoid"] = avoid.iter().cloned().collect();
                row
            })
            .collect();
        let frames = rows.clone();
        let synth = json!({"av": {"fps": 50.0}, "cpu": {"total": 0.0}, "takes": rows, "rejects": [], "frames": frames});
        let dir = tmp.join(format!("run{i}"));
        let failed = std::cell::RefCell::new(None);
        let got = rebase(system, synth, &|_, _, frames| {
            let mut all = run.clone();
            all.takes = frames.iter().map(|&n| Pick { kind: "snap".into(), take: String::new(), frame: n as u64 }).collect();
            let got = replay.run(f, &all, &dir, tmp).unwrap_or_else(|e| json!({"ok": false, "detail": e}));
            if got["ok"] != true {
                *failed.borrow_mut() = Some(format!("{}: {}", got["error"].as_str().unwrap_or("?"), got["detail"]));
            }
            got
        });
        if let Some(e) = failed.into_inner() {
            return Err(e);
        }
        let mut kept = Vec::new();
        for (lost, t) in
            ["takes", "rejects"].iter().enumerate().flat_map(|(n, k)| got[k].as_array().into_iter().flatten().map(move |t| (n == 1, t)))
        {
            let (Some(kind), Some(take), Some(frame), Some(was)) =
                (t["kind"].as_str(), t["take"].as_str(), t["frame"].as_u64(), t["was"].as_str())
            else {
                continue;
            };
            let lost = lost || !used.insert((kind.to_string(), take.to_string()));
            if !lost {
                kept.push(Pick { kind: kind.into(), take: take.into(), frame });
            }
            // The same picture can come back at another frame: that is a change too.
            let moved = run.takes.iter().any(|p| p.take == was && p.kind == kind && p.frame != frame);
            if lost || moved || take != was {
                let from = dir.join(format!("{take}.png"));
                std::fs::copy(&from, out.join(format!("{take}.png"))).map_err(|e| format!("{}: {e}", from.display()))?;
                changes.push(json!({"kind": kind, "was": was, "take": take, "frame": frame, "lost": lost,
                                    "facts": t["facts"], "reasons": t["reasons"], "recipe": recipe}));
            }
        }
        // A row the run couldn't give at all is dropped too.
        for p in &run.takes {
            let seen =
                ["takes", "rejects"].iter().any(|k| got[k].as_array().is_some_and(|a| a.iter().any(|t| t["was"] == p.take.as_str())));
            if !seen {
                changes.push(json!({"kind": p.kind, "was": p.take, "lost": true}));
            }
        }
        if !kept.is_empty() {
            runs.push(Run { takes: kept, ..run.clone() });
        }
    }
    let formula = (!runs.is_empty()).then(|| Formula { runs, ..f.clone() });
    Ok(Straightened { formula, takes, changes })
}
