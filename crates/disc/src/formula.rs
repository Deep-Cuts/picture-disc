//! A capture formula: how one dump's pictures are made again from power-on, as plain data.
//!
//! `<work>/formulas/<system>/<sha1>.json` (and masters' `formulas/`, written by `publish`)
//! holds one dump's formula: a list of runs, each a core, the script that drives it (core
//! options: machine model, drive and tape loading; a control scheme; the presses from power-on)
//! and the takes it gives, by frame. With the dump, a formula and the public tools, anyone gets
//! the same frames. `batch` captures a dump by its formula when it has one (docs/formulas.md);
//! a run with no takes is an instruction to walk the dump that way, which is what a `search`
//! writes before it knows the frames.
//!
//! `formulas export` makes them from a work folder's reports and verdicts, and `formulas replay`
//! runs them again and compares the take ids, so a formula that stops matching is found.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::batch;
use crate::json::{canonical, dumps, float, round};
use crate::run::{self, SAMPLE};
use crate::systems::{self, System};
use crate::verdicts::{self, Verdict};
use crate::verify;

pub const FORMAT: u32 = 1;
/// Core options a formula keeps besides the system's own: the ones a walk's boot, a retry, a
/// control scheme or a search pins.
const PINNED: [&str; 29] = [
    "vice_autostart",
    "vice_c64_model",
    "vice_drive_true_emulation",
    "vice_joyport",
    // The light gun the Amstrad core plugs in (GX4000 Skeet Shoot).
    "cap32_lightgun_input",
    // What a hand player sets to get an Amiga game started: the mouse in the joystick port, the
    // key that puts a blank save disk in, and a slower, exact CPU.
    "puae_joyport",
    "puae_mapper_save_disk_toggle",
    "puae_cpu_compatibility",
    // More chip RAM for an Amiga game that asks for it, and the N64 processor and graphics chip
    // an emulation that fails on the defaults is run with.
    "puae_chipmem_size",
    "puae_fastmem_size",
    "parallel-n64-cpucore",
    "parallel-n64-rspplugin",
    // An Apple II game that saves a character or a disk before it plays.
    "applewin_floppy_write_protect",
    // The console or region a Sega game has to be told it is for, to start.
    "gearsystem_system",
    "gearsystem_region",
    "genesis_plus_gx_region_detect",
    "fuse_machine",
    "fuse_auto_machine",
    "fuse_fast_load",
    "fuse_auto_load",
    // What scripts set before a recipe listed its script's options (`script_options`).
    "vice_drive_sound_emulation",
    "vice_virtual_device_traps",
    "vice_autoloadwarp",
    "vice_warp_boost",
    "fceumm_show_crosshair",
    "fuse_issue2",
    "stella2014_paddle_digital_sensitivity",
    "stella2014_mix_frames",
    "dosbox_pure_sblaster_conf",
];

/// A take a run gives: its kind and id, and the frame from power-on it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    pub kind: String,
    pub take: String,
    pub frame: u64,
}

/// One run from power-on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// How this run was found: "walk", "script", "boot", "search:<variant>".
    pub found: String,
    pub core: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_commit: Option<String>,
    /// A script (run::read_script) without title and snaps: the options, inputs, controls and
    /// whatever a DOS game starts.
    pub script: Value,
    /// The sha1s of the other disks or tape sides in the drive with the dump, the dump's first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disks: Vec<String>,
    /// The BIOS files the run was made with, each one's sha256 (`lacking`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bios: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes: Vec<Pick>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Formula {
    pub formula: u32,
    pub system: String,
    pub sha1: String,
    pub day: String,
    pub runs: Vec<Run>,
}

pub fn path(work: &Path, system: &str, sha1: &str) -> PathBuf {
    work.join("formulas").join(system).join(format!("{sha1}.json"))
}

/// A formula file, read and checked: its format, and each run's script.
pub fn parse(text: &str) -> Result<Formula, String> {
    let f: Formula = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if f.formula != FORMAT {
        return Err(format!("formula format {} (this reads {FORMAT})", f.formula));
    }
    if f.runs.is_empty() {
        return Err("a formula with no runs".into());
    }
    for r in &f.runs {
        run::read_script(&r.script)?;
    }
    Ok(f)
}

pub fn read(path: &Path) -> Result<Formula, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn write(work: &Path, f: &Formula) -> std::io::Result<PathBuf> {
    let dest = path(work, &f.system, &f.sha1);
    std::fs::create_dir_all(dest.parent().expect("a folder"))?;
    let tmp = dest.with_extension("tmp");
    let value = serde_json::to_value(f).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, dumps(&value, Some(1)) + "\n")?;
    std::fs::rename(&tmp, &dest)?;
    Ok(dest)
}

/// A recipe's options down to the ones a formula keeps: the system's, PINNED, and those
/// its script set (`set`).
fn pins(system: &System, options: &Map<String, Value>, set: &[Value]) -> Map<String, Value> {
    options
        .iter()
        .filter(|(k, v)| {
            v.is_string()
                && (PINNED.contains(&k.as_str())
                    || system.options.iter().any(|(o, _)| o == k)
                    || set.iter().any(|s| s.as_str() == Some(k.as_str())))
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// A recipe as a run's script: what verify makes of it, its options cut to the pins.
pub fn script_of(system: &System, recipe: &Value) -> Result<Value, String> {
    let mut script = verify::script(recipe)?;
    let o = script.as_object_mut().expect("a script is an object");
    o.remove("note");
    let set = recipe.get("script_options").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let mut kept = o.get("options").and_then(Value::as_object).map(|m| pins(system, m, set)).unwrap_or_default();
    // Not a core option, so a recipe only shows it in the base cartridge it recorded.
    if system.id == "bsx" && recipe.get("bios").and_then(|b| b.get("BS-X.bin")).is_some() {
        kept.insert("bsx_town".into(), "on".into());
    }
    o.insert("options".into(), Value::Object(kept));
    Ok(script)
}

fn disks_of(recipe: &Value) -> Vec<String> {
    recipe.get("disks").and_then(Value::as_array).into_iter().flatten().filter_map(|d| d.as_str().map(String::from)).collect()
}

fn bios_of(recipe: &Value) -> BTreeMap<String, String> {
    recipe
        .get("bios")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
        .collect()
}

/// The BIOS files a run was made with that a replay's recipe lacks, or has different. A core
/// that needs one runs on without it: Fuse without the Pentagon's ROMs leaves a Pentagon
/// snapshot at BASIC, and the take only looks drifted.
fn lacking<'a>(run: &'a Run, recipe: &Value) -> impl Iterator<Item = &'a String> {
    let has = bios_of(recipe);
    run.bios.iter().filter(move |(name, sha256)| has.get(*name) != Some(*sha256)).map(|(name, _)| name)
}

/// The take's row anywhere in a report: kept, rejected or contributed.
fn row_of<'a>(report: &'a Value, take: &str) -> Option<&'a Value> {
    ["takes", "rejects", "contributed"]
        .iter()
        .flat_map(|k| report.get(k).and_then(Value::as_array).into_iter().flatten())
        .find(|t| t.get("take").and_then(Value::as_str) == Some(take))
}

/// The dump's picks as they are published: the takes a verdict marks ok or best, ranked.
pub fn picked(report: &Value, marks: &[Verdict]) -> Vec<(String, String)> {
    let good: BTreeSet<&str> = marks.iter().filter(|v| matches!(v.verdict.as_str(), "ok" | "best")).map(|v| v.take.as_str()).collect();
    verdicts::ranked(report, marks)
        .iter()
        .filter_map(|t| Some((t.get("kind")?.as_str()?.to_string(), t.get("take")?.as_str()?.to_string())))
        .filter(|(_, take)| good.contains(take.as_str()))
        .collect()
}

/// A formula for these picks (kind, take id). `sources` are the reports that may know how a take
/// was made, the best first: a take is read from the first that has it with a recipe. Returns
/// the formula, when any take could be, and how many takes couldn't.
pub fn export(system: &System, sha1: &str, sources: &[Value], picks: &[(String, String)], day: &str) -> (Option<Formula>, usize) {
    let mut runs: Vec<(String, Run)> = Vec::new();
    let mut lost = 0;
    for (kind, take) in picks {
        let made = sources.iter().find_map(|r| {
            let row = row_of(r, take)?;
            let recipe = run::take_recipe(r, row)?;
            let frame = row.get("frame").and_then(Value::as_u64)?;
            let script = script_of(system, &recipe).ok()?;
            let found = row.get("line").and_then(Value::as_str).and_then(|l| l.strip_prefix("search-"));
            Some((found.map(|v| format!("search:{v}")), recipe, script, frame))
        });
        let Some((found, recipe, script, frame)) = made else {
            lost += 1;
            continue;
        };
        let word = |k: &str| recipe.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let disks = disks_of(&recipe);
        let key = canonical(&json!([word("core"), script, disks])).unwrap_or_default();
        let pick = Pick { kind: kind.clone(), take: take.clone(), frame };
        match runs.iter_mut().find(|(k, _)| *k == key) {
            Some((_, r)) => r.takes.push(pick),
            None => runs.push((
                key,
                Run {
                    found: found.unwrap_or_else(|| word("policy")),
                    core: word("core"),
                    core_commit: recipe.get("core_commit").and_then(Value::as_str).map(String::from),
                    script,
                    disks,
                    bios: bios_of(&recipe),
                    takes: vec![pick],
                },
            )),
        }
    }
    let formula = (!runs.is_empty()).then(|| Formula {
        formula: FORMAT,
        system: system.id.into(),
        sha1: sha1.into(),
        day: day.into(),
        runs: runs.into_iter().map(|(_, r)| r).collect(),
    });
    (formula, lost)
}

/// A capture's takes made again from power-on, as their formulas run them, and those pictures
/// kept (System.replayed). MAME's states don't come back as they were, so a take the search
/// reached through them shows a little otherwise than a run straight from power-on does, and a
/// formula is such a run. `replay(script, seconds, frames)` runs one, leaving its PNGs beside
/// the capture's.
pub fn rebase(system: &System, mut report: Value, replay: &dyn Fn(&run::Script, f64, &[i64]) -> Value) -> Value {
    let mut runs: BTreeMap<String, (Value, BTreeSet<i64>)> = BTreeMap::new();
    let mut of: BTreeMap<(String, i64), (String, String)> = BTreeMap::new();
    for t in ["takes", "rejects"].iter().flat_map(|k| report[k].as_array().into_iter().flatten()) {
        let (Some(take), Some(frame)) = (t["take"].as_str(), t["frame"].as_i64()) else { continue };
        let Some(script) = run::take_recipe(&report, t).and_then(|r| script_of(system, &r).ok()) else { continue };
        let key = canonical(&script).unwrap_or_default();
        runs.entry(key.clone()).or_insert((script, BTreeSet::new())).1.insert(frame);
        let line = t["line"].as_str().unwrap_or("").to_string();
        of.insert((line, frame), (key, take.to_string()));
    }
    // Kept takes get frames around them too, for one the straight run doesn't pass.
    if system.straight {
        for t in report["takes"].as_array().into_iter().flatten() {
            let (Some(line), Some(frame)) = (t["line"].as_str(), t["frame"].as_i64()) else { continue };
            let Some((key, _)) = of.get(&(line.to_string(), frame)) else { continue };
            if let Some((_, frames)) = runs.get_mut(key) {
                frames.extend(straight::around(frame));
            }
        }
    }
    let fps = report["av"]["fps"].as_f64().filter(|f| *f > 0.0).unwrap_or(60.0);
    let mut now: BTreeMap<(&str, i64), String> = BTreeMap::new();
    let mut cpu = report["cpu"]["total"].as_f64().unwrap_or(0.0);
    let mut made: BTreeMap<String, Value> = BTreeMap::new();
    for (key, (script, frames)) in &runs {
        let Ok(script) = run::read_script(script) else { continue };
        let frames: Vec<i64> = frames.iter().copied().collect();
        let got = replay(&script, *frames.last().expect("a take") as f64 / fps + 1.0, &frames);
        cpu += got["cpu"]["total"].as_f64().unwrap_or(0.0);
        for f in got["frames"].as_array().into_iter().flatten() {
            if let (Some(frame), Some(take)) = (f["frame"].as_i64(), f["take"].as_str()) {
                now.insert((key, frame), take.to_string());
            }
        }
        if system.straight {
            made.insert(key.clone(), got);
        }
    }
    if system.straight {
        report["cpu"]["total"] = float(round(cpu, 3));
        return straight::settle(system, report, &of, &made);
    }
    let swap_by_frame: BTreeMap<(String, i64), String> = of
        .iter()
        .filter_map(|((line, frame), (key, take))| {
            now.get(&(key.as_str(), *frame)).filter(|n| *n != take).map(|n| ((line.clone(), *frame), n.clone()))
        })
        .collect();
    let swap_by_take: BTreeMap<String, String> = of
        .iter()
        .filter_map(|((_, frame), (key, take))| now.get(&(key.as_str(), *frame)).filter(|n| *n != take).map(|n| (take.clone(), n.clone())))
        .collect();
    for k in ["takes", "rejects", "frames"] {
        let Some(rows) = report[k].as_array_mut() else { continue };
        for row in rows.iter_mut() {
            let swapped = row["line"]
                .as_str()
                .zip(row["frame"].as_i64())
                .and_then(|(line, f)| swap_by_frame.get(&(line.to_string(), f)))
                .or_else(|| row["take"].as_str().and_then(|t| swap_by_take.get(t)));
            if let Some(n) = swapped {
                if row.get("file").is_some() {
                    row["file"] = format!("{n}.png").into();
                }
                row["take"] = n.clone().into();
            }
        }
        // Two takes that drew apart may now be one picture.
        let mut seen = BTreeSet::new();
        rows.retain(|r| seen.insert((r["kind"].to_string(), r["take"].to_string(), r["frame"].to_string())));
    }
    report["cpu"]["total"] = float(round(cpu, 3));
    report["again"] = json!({"ok": now.len() >= runs.len(), "takes": of.len(), "redrawn": swap_by_frame.len()});
    report
}

/// What runs a formula: each run with the core it names, from the folder `core` is in, and the
/// file for each dump it names.
pub struct Replay<'a> {
    pub core: PathBuf,
    /// The file of a sha1: the dump's own, or another disk or tape side.
    pub file: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub screens: Option<PathBuf>,
    pub started: run::Started<'a>,
}

/// The dump with its other disks or tape sides: an .m3u in `tmp` when the run has several,
/// else the dump's own file.
pub fn rom_for(f: &Formula, run: &Run, file: &dyn Fn(&str) -> Option<PathBuf>, tmp: &Path) -> Result<PathBuf, String> {
    let first = file(&f.sha1).ok_or_else(|| format!("no file for {}", f.sha1))?;
    if run.disks.len() < 2 {
        return Ok(first);
    }
    let mut lines = Vec::new();
    for sha1 in &run.disks {
        let p = file(sha1).ok_or_else(|| format!("no file for disk {sha1}"))?;
        lines.push(std::fs::canonicalize(&p).unwrap_or(p).display().to_string());
    }
    let m3u = tmp.join(format!("{}.m3u", f.sha1));
    std::fs::write(&m3u, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    Ok(m3u)
}

impl Replay<'_> {
    /// One run of a formula: its takes made at their frames (a run with none is walked), with
    /// the report of the child that ran it. `out` gets the frames' PNGs.
    pub fn run(&self, f: &Formula, r: &Run, out: &Path, tmp: &Path) -> Result<Value, String> {
        let system = systems::get(&f.system).ok_or_else(|| format!("unknown system {}", f.system))?;
        let mut script = run::read_script(&r.script)?;
        let rom = rom_for(f, r, self.file, tmp)?;
        let walk = r.takes.is_empty() && script.inputs.is_empty() && crate::walk::walk_of(system.id).is_some();
        // DOSBox Pure runs on from a saved state differently than it would have without saving
        // (Core::save), so a straight run drifts in the later frames (14 of 35 takes matched,
        // 2026-12-29): a DOS take is made the way it was captured. An Amiga take is made
        // straight in the capture too (System.straight).
        let picked = system.reload && !r.takes.is_empty();
        if picked {
            let frames = |kind: &str| r.takes.iter().filter(|t| t.kind == kind).map(|t| t.frame).collect();
            (script.title, script.snaps) = (Some(frames("title")), Some(frames("snap")));
        }
        let at: Vec<i64> = if picked { Vec::new() } else { r.takes.iter().map(|t| t.frame as i64).collect() };
        let last = r.takes.iter().map(|t| t.frame).max().unwrap_or(0);
        let seconds = script.seconds.unwrap_or(if walk { system.seconds } else { (last + SAMPLE) as f64 / 49.0 + 1.0 });
        // The core the run was made with, whatever this batch was told to use.
        let core = self.core.with_file_name(format!("{}_libretro.so", systems::core_for(system, Some(&r.core))));
        Ok(run::capture(&core, &rom, out, Some(system.id), seconds, &at, Some(&script), walk, None, self.screens.as_deref(), self.started))
    }

    /// Every run of a formula made into one dump's report, as `batch` saves it. A take whose id
    /// differs is left out and named in `drifted`; `redone` says what each gives now.
    pub fn capture(&self, f: &Formula, out: &Path, tmp: &Path) -> Value {
        let mut report: Option<Value> = None;
        let mut takes = Vec::new();
        let mut frames = Vec::new();
        let mut drifted = Vec::new();
        let mut redone = Vec::new();
        let mut missing: BTreeSet<&String> = BTreeSet::new();
        for r in &f.runs {
            let got = match self.run(f, r, out, tmp) {
                Ok(v) => v,
                Err(e) => return json!({"ok": false, "error": "core", "detail": format!("formula: {e}")}),
            };
            if got["ok"] != true {
                return got;
            }
            if r.takes.is_empty() {
                return got;
            }
            let recipe = got["recipe"].clone();
            let rows = got["frames"].as_array().cloned().unwrap_or_default();
            let before = drifted.len();
            for t in &r.takes {
                let Some(row) = rows.iter().find(|x| x["frame"].as_u64() == Some(t.frame)) else {
                    drifted.push(t.take.clone());
                    continue;
                };
                if row["take"].as_str() != Some(t.take.as_str()) {
                    redone.push(json!({"take": t.take, "now": row["take"], "frame": t.frame, "kind": t.kind}));
                    drifted.push(t.take.clone());
                    continue;
                }
                let rank = takes.iter().filter(|x: &&Value| x["kind"] == t.kind.as_str()).count() + 1;
                takes.push(json!({"kind": t.kind, "frame": t.frame, "line": "formula", "take": t.take, "rank": rank,
                                  "how": "formula", "recipe": recipe}));
                let mut row = row.clone();
                row["kind"] = t.kind.clone().into();
                row["rank"] = rank.into();
                frames.push(row);
            }
            if drifted.len() > before {
                missing.extend(lacking(r, &recipe));
            }
            report.get_or_insert(got);
        }
        let Some(mut report) = report else { return json!({"ok": false, "error": "core", "detail": "formula: no runs"}) };
        report["takes"] = takes.into();
        report["rejects"] = json!([]);
        report["frames"] = frames.into();
        report["lines"] = json!({});
        if !drifted.is_empty() {
            report["drifted"] = drifted.into();
            report["redone"] = redone.into();
        }
        if !missing.is_empty() {
            report["missing_bios"] = json!(missing);
        }
        report
    }
}

/// The system, sha1 and picks of every dump with a mark in the work folder's verdicts.
pub fn marked(work: &Path, only: Option<&str>) -> Result<BTreeMap<(String, String), Vec<Verdict>>, String> {
    let mut out: BTreeMap<(String, String), Vec<Verdict>> = BTreeMap::new();
    let path = work.join("verdicts.tsv");
    if path.is_file() {
        for v in verdicts::read(&path)? {
            if only.is_none_or(|s| s == v.system) {
                out.entry((v.system.clone(), v.sha1.clone())).or_default().push(v);
            }
        }
    }
    Ok(out)
}

/// The reports that may know a dump's takes: what the work folder's own holds a recipe for take
/// by take, then the other work folders (hand play, a tape retitle, a search), then the own whole.
pub fn sources(work: &Path, also: &[PathBuf], system: &str, sha1: &str) -> Vec<Value> {
    let own = batch::read_report(work, system, sha1);
    let others = also.iter().filter_map(|w| batch::read_report(w, system, sha1));
    own.as_ref().map(published).into_iter().chain(others).chain(own.clone()).collect()
}

/// A report cut to the takes it holds their own recipe for: each was published with it, so it is
/// newer than what another folder says made the same picture.
fn published(report: &Value) -> Value {
    let mut out = report.clone();
    for k in ["takes", "rejects"] {
        if let Some(rows) = out.get_mut(k).and_then(Value::as_array_mut) {
            rows.retain(|t| t.get("recipe").is_some());
        }
    }
    out
}

pub(crate) mod straight;
pub mod straighten;

#[cfg(test)]
mod tests {
    use super::*;

    fn report(recipe: Value) -> Value {
        json!({"ok": true, "system": "zx", "sha1": "a".repeat(40), "recipe": recipe, "lines": {"walk": [[60, "k:space", 6]]},
               "takes": [{"kind": "title", "take": "t1", "frame": 60, "line": "walk", "rank": 1},
                          {"kind": "snap", "take": "s1", "frame": 120, "line": "walk", "rank": 1}],
               "rejects": [{"kind": "snap", "take": "r1", "frame": 180, "line": "boot"}]})
    }

    #[test]
    fn a_replayed_system_keeps_the_pictures_a_run_from_power_on_makes() {
        let arcade = systems::get("arcade").unwrap();
        let report = json!({"av": {"fps": 60.0}, "cpu": {"total": 1.0},
            "recipe": {"core": "mame", "policy": "walk", "options": {}, "inputs": [[60, "start", 6]]},
            "lines": {"searched": [[90, "b", 6]]},
            "takes": [{"kind": "title", "line": "boot", "frame": 120, "take": "same"},
                      {"kind": "snap", "line": "searched", "frame": 600, "take": "restored"}],
            "frames": [{"frame": 600, "take": "restored", "file": "restored.png"}]});
        let got = rebase(arcade, report, &|_, _, frames| {
            let take = if frames == [120] { "same" } else { "straight" };
            json!({"cpu": {"total": 2.0}, "frames": [{"frame": frames[0], "take": take}]})
        });
        assert_eq!([&got["takes"][0]["take"], &got["takes"][1]["take"]], ["same", "straight"]);
        assert_eq!(got["frames"][0]["file"], "straight.png");
    }

    #[test]
    fn exports_one_run_a_recipe() {
        let zx = systems::get("zx").unwrap();
        let recipe = json!({"core": "fuse", "core_commit": "abc", "policy": "walk",
                            "options": {"fuse_machine": "Spectrum 128K", "fuse_ay_stereo_separation": "none"},
                            "inputs": [[60, "k:space", 6]]});
        let picks =
            [("title".into(), "t1".into()), ("snap".into(), "s1".into()), ("snap".into(), "r1".into()), ("snap".into(), "gone".into())];
        let (f, lost) = export(zx, &"a".repeat(40), &[report(recipe)], &picks, "2026-12-24");
        let f = f.unwrap();
        assert_eq!(lost, 1);
        // The walk's takes share a run; the boot line's has no presses, so another.
        assert_eq!(f.runs.len(), 2);
        assert_eq!(f.runs[0].takes.iter().map(|t| t.take.as_str()).collect::<Vec<_>>(), ["t1", "s1"]);
        assert_eq!(f.runs[0].script["options"], json!({"fuse_machine": "Spectrum 128K"}));
        assert_eq!(f.runs[1].script["inputs"], json!([]));
        let text = serde_json::to_string(&f).unwrap();
        assert_eq!(parse(&text).unwrap(), f);
        assert!(parse(&text.replace("\"formula\":1", "\"formula\":2")).is_err());
    }

    // Where's Woody, a Pentagon snapshot, replayed at BASIC where the Pentagon's ROMs were
    // missing and read as drift (2027-01-01).
    #[test]
    fn a_formula_names_the_bios_a_replay_lacks() {
        let zx = systems::get("zx").unwrap();
        let bios = json!({"fuse/128p-0.rom": "aa", "fuse/trdos.rom": "bb"});
        let recipe = json!({"core": "fuse", "policy": "script", "options": {}, "inputs": [], "bios": bios});
        let (f, _) = export(zx, &"a".repeat(40), &[report(recipe)], &[("snap".into(), "s1".into())], "2027-01-01");
        let run = &f.unwrap().runs[0];
        assert_eq!(lacking(run, &json!({"bios": {"fuse/128p-0.rom": "aa"}})).collect::<Vec<_>>(), ["fuse/trdos.rom"]);
        assert_eq!(lacking(run, &json!({"bios": {"fuse/128p-0.rom": "aa", "fuse/trdos.rom": "bb"}})).count(), 0);
    }

    // Night Driver was captured with stella2014_mix_frames and its formula dropped it, so
    // it replayed as other pictures (2026-12-29).
    #[test]
    fn a_formula_keeps_the_options_a_script_set() {
        let a2600 = systems::get("a2600").unwrap();
        let recipe = json!({"core": "stella2014", "inputs": [], "script_options": ["stella2014_palette"],
                            "options": {"stella2014_mix_frames": "mix", "stella2014_palette": "z26",
                                        "stella2014_color_depth": "16bit"}});
        let script = script_of(a2600, &recipe).unwrap();
        assert_eq!(script["options"], json!({"stella2014_mix_frames": "mix", "stella2014_palette": "z26"}));
    }

    #[test]
    fn a_published_takes_own_recipe_beats_another_folders() {
        let zx = systems::get("zx").unwrap();
        let stale = report(json!({"core": "fuse", "policy": "walk", "options": {}, "inputs": []}));
        let mut own = stale.clone();
        own["takes"][1]["recipe"] = json!({"core": "fuse", "policy": "script", "options": {}, "inputs": [[6, "k:1", 6]]});
        let sources = [published(&own), stale, own];
        let (f, lost) = export(zx, &"a".repeat(40), &sources, &[("snap".into(), "s1".into()), ("title".into(), "t1".into())], "2026-12-27");
        let runs = f.unwrap().runs;
        assert_eq!((lost, runs.len()), (0, 2));
        assert_eq!(runs[0].script["inputs"], json!([[6, "k:1", 6]]));
    }

    #[test]
    fn other_sources_come_first() {
        let zx = systems::get("zx").unwrap();
        let own = report(json!({"core": "fuse", "policy": "walk", "options": {}, "inputs": []}));
        let mut hand = own.clone();
        hand["takes"][1]["recipe"] = json!({"core": "fuse", "policy": "script", "options": {}, "inputs": [[6, "k:1", 6]],
                                           "controls": "cursor"});
        let (f, _) = export(zx, &"a".repeat(40), &[hand, own], &[("snap".into(), "s1".into())], "2026-12-24");
        let run = &f.unwrap().runs[0];
        assert_eq!(run.found, "script");
        assert_eq!(run.script["controls"], "cursor");
        assert_eq!(run.script["inputs"], json!([[6, "k:1", 6]]));
    }
}
