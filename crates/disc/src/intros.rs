//! `picture-disc dev intros`: which C64 dumps captured already kept a title the rules of today
//! turn down, so which need capturing again (crack.rs). A report doesn't hold what was in the
//! machine's memory, so `verdicts replay` can't ask the new rules; here each walk's recorded
//! presses run again from power-on up to its kept title, which takes a fifth of a capture, and
//! the title is judged as a capture would.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::pick::{Error, Line, Machine, Session};
use crate::purity::{self, Ask};
use crate::run::{self, Job, Script, SAMPLE};
use crate::takes;

/// The child's part: run the presses to `frame` and judge it as the only title.
pub fn child<M: Machine>(
    session: &mut Session<M>,
    pressed: BTreeMap<u64, BTreeSet<String>>,
    frame: u64,
    screens: &[(String, String)],
) -> Result<Value, Error> {
    let mut line = Line::with_pressed("walk", pressed);
    session.extend(&mut line, frame.next_multiple_of(SAMPLE) + crate::crack::SOON, None, None)?;
    let mut facts = session.look(&line, frame)?;
    if let Some(&i) = line.index.get(&frame) {
        let s = &line.samples[i];
        facts.insert("bg".into(), crate::json::float(s.bg));
        facts.insert("colours".into(), s.colours.into());
    }
    facts.insert("alone".into(), true.into());
    let reasons = takes::judge(&facts, "title", screens);
    let emptied = line.index.get(&frame).and_then(|&i| session.emptied(&line, i));
    facts.insert("emptied".into(), emptied.map(|e| format!("{e:?}").to_lowercase()).into());
    Ok(json!({"ok": true, "facts": facts, "reasons": reasons}))
}

/// One report's title judged again: (frame, take id then, the child's report). None for a report
/// with no title.
fn again(core: &Path, rom: &Path, screens: Option<PathBuf>, report: &Value) -> Result<Option<(u64, String, Value)>, String> {
    let Some(title) = report["takes"].as_array().into_iter().flatten().find(|t| t["kind"] == "title") else { return Ok(None) };
    let (frame, take) = (title["frame"].as_u64().ok_or("a title with no frame")?, title["take"].as_str().unwrap_or("").to_string());
    let recipe = &report["recipe"];
    let options: serde_json::Map<String, Value> =
        recipe["options"].as_object().into_iter().flatten().filter(|(_, v)| v.is_string()).map(|(k, v)| (k.clone(), v.clone())).collect();
    let script: Script = run::read_script(&json!({"inputs": recipe["inputs"], "options": options}))?;
    let tmp = run::temp_dir("picture-disc-intros-").map_err(|e| e.to_string())?;
    let ask = Ask { frames: 0, out: PathBuf::new(), every: 0, after: 0, profile: false };
    let job =
        Job { title: Some(frame), at: Vec::new(), purity: None, screens, ..purity::job(core, rom, Some("c64"), Some(&script), &tmp, ask) };
    let r = run::supervise(&job, run::WALL_SECONDS, None);
    let _ = std::fs::remove_dir_all(&tmp);
    if r["ok"] != true {
        return Err(format!("{} ({})", r["error"].as_str().unwrap_or("?"), r["detail"].as_str().unwrap_or("")));
    }
    Ok(Some((frame, take, r)))
}

/// The file a dump was captured from: its path from the work folder's hashes, `under` (FROM=TO)
/// moved to where the library is here; a set of disks' playlist, copied with its paths moved.
fn file_of(work: &Path, sha1: &str, paths: &BTreeMap<String, String>, under: Option<(&str, &str)>, tmp: &Path) -> Result<PathBuf, String> {
    let moved = |p: &str| match under {
        Some((from, to)) if p.starts_with(from) => format!("{to}{}", &p[from.len()..]),
        _ => p.to_string(),
    };
    let set = work.join("sets/c64").join(format!("{sha1}.m3u"));
    if let Ok(list) = std::fs::read_to_string(&set) {
        let here = tmp.join(format!("{sha1}.m3u"));
        let list: Vec<String> = list.lines().map(moved).collect();
        std::fs::write(&here, list.join("\n")).map_err(|e| e.to_string())?;
        return Ok(here);
    }
    paths.get(sha1).map(|p| PathBuf::from(moved(p))).ok_or_else(|| "its file isn't in hashes.jsonl".into())
}

/// The kept titles of a work folder's C64 reports, judged again, `jobs` at once: a line each on
/// `out`, sha1, name, frame, the picture's id, the reasons now ("-" when it still passes,
/// "emptied" when it gives way to another title, "apart" when the run gave another picture) and the facts read. 1 when any couldn't run.
pub fn intros(
    work: &Path,
    core: &Path,
    only: &BTreeSet<String>,
    under: Option<(&str, &str)>,
    jobs: usize,
    out: &mut (dyn Write + Send),
) -> i32 {
    let mut paths = BTreeMap::new();
    for l in std::fs::read_to_string(work.join("hashes.jsonl")).unwrap_or_default().lines() {
        let Ok(h) = serde_json::from_str::<Value>(l) else { continue };
        if let (Some(s), Some(p)) = (h["sha1"].as_str(), h["path"].as_str()) {
            paths.entry(s.to_string()).or_insert_with(|| p.to_string());
        }
    }
    let mut reports: Vec<PathBuf> = Vec::new();
    for dir in std::fs::read_dir(work.join("takes/c64")).into_iter().flatten().flatten() {
        reports.extend(std::fs::read_dir(dir.path()).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| {
            p.extension().is_some_and(|e| e == "json")
                && (only.is_empty() || p.file_stem().is_some_and(|s| only.contains(&*s.to_string_lossy())))
        }));
    }
    reports.sort();
    let screens = Some(work.join("screens/c64.tsv")).filter(|p| p.is_file());
    let Ok(tmp) = run::temp_dir("picture-disc-intros-") else { return 2 };
    let next = AtomicUsize::new(0);
    let done = Mutex::new((0usize, 0usize, 0usize, out));
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| {
                while let Some(path) = reports.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let sha1 = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    let read = std::fs::read_to_string(path).map_err(|e| e.to_string());
                    let got = read.and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())).and_then(|report| {
                        let rom = file_of(work, &sha1, &paths, under, &tmp)?;
                        Ok(again(core, &rom, screens.clone(), &report)?.map(|r| (report["name"].as_str().unwrap_or("").to_string(), r)))
                    });
                    let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                    match got {
                        Ok(None) => {}
                        Err(e) => {
                            d.2 += 1;
                            eprintln!("{sha1}: {e}");
                        }
                        Ok(Some((name, (frame, take, r)))) => {
                            let mut reasons: Vec<&str> = r["reasons"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                            // Unpacked over: passed over when the walk shows another title.
                            if reasons.is_empty() && !r["facts"]["emptied"].is_null() {
                                reasons.push("emptied");
                            }
                            d.0 += 1;
                            d.1 += usize::from(!reasons.is_empty());
                            if r["facts"]["take"] != take.as_str() {
                                reasons.push("apart");
                            }
                            let say = if reasons.is_empty() { "-".into() } else { reasons.join("+") };
                            let _ = writeln!(d.3, "{sha1}\t{name}\t{frame}\t{take}\t{say}\t{}", r["facts"]);
                        }
                    }
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&tmp);
    let (titles, bad, failed, _) = done.into_inner().unwrap_or_else(|e| e.into_inner());
    eprintln!("intros: {bad} of {titles} kept titles turned down now, {failed} couldn't run");
    i32::from(failed > 0)
}
