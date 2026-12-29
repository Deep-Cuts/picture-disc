//! Contributed takes: a submission, and checking one by making its takes again (design section
//! 13).
//!
//! A contributor runs `picture-disc capture --share` on their own copy of a dump. `share` turns
//! the capture's report into a submission: the system, the dump's sha1, and for each kept take
//! its kind, frame, take id and score and the recipe that makes it (run::take_recipe), with
//! those recipes. No picture, no file name, no path. They paste it into the
//! `frames-for-a-dump.yml` issue form on Deep-Cuts/pressings.
//!
//! `verify` checks one on the owner's machine, never anywhere else: the dump is listed, the
//! owner has a copy of it (the scan's `hashes.jsonl`, the file read again to check its sha1),
//! every recipe was made by this runner on a core built at its pin, and running the owner's copy
//! with each recipe's options and presses from power-on gives every take's id at its frame. When
//! all of that holds, the takes go into `<work>/contributed/<system>/<sha1>.json` with the
//! contributor's GitHub login as `by`, their frames (rendered here, from the owner's copy)
//! beside the owner's in `frames/`. Otherwise it says what differed. It reads no issue and
//! writes to none: the owner hands it the submission and the login, and answers the issue
//! himself.
//!
//! A contributed take is reviewed like any other: the contact sheet shows it apart, and it goes
//! into a release only when marked ok or best. A submission that names a better frame for a dump
//! already captured is the same check; the owner marks the take best on the sheet.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::batch::py_str;
use crate::cores::{self, Pin};
use crate::json::{dumps_with, py_repr, py_repr_value, Dumps};
use crate::library::{self, Hashes};
use crate::lists::Lists;
use crate::run::{self, recipe_id, RUNNER};
use crate::systems;

pub const FORMAT: &str = "picture-disc submission 1";
pub const KINDS: [&str; 2] = ["title", "snap"];
/// A submission's takes at most: a capture keeps six.
pub const MOST_TAKES: usize = 12;
/// What a recipe says about how the game ran beyond its options and presses; the run here
/// must say the same.
pub const RAN: [&str; 11] =
    ["runner", "core", "core_commit", "content_name", "pads", "wiring", "clock", "disks", "joystick", "plug", "controls"];

/// `n` lower-case hex digits.
pub fn is_hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A GitHub login: letters, digits and single hyphens between them, 1 to 39 long.
pub fn is_login(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 39
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .enumerate()
            .all(|(i, c)| c.is_ascii_alphanumeric() || (*c == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_alphanumeric)))
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        Some(_) => true,
    }
}

fn get_str<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

// -- a submission ---------------------------------------------------------------------

/// A capture's kept takes as a submission. Err for a report with none.
pub fn share(report: &Value) -> Result<Value, String> {
    let takes_in = report.get("takes").and_then(Value::as_array).filter(|t| !t.is_empty());
    let (true, Some(takes_in)) = (truthy(report.get("ok")), takes_in) else {
        return Err("the capture kept no takes to share".into());
    };
    let mut recipes: BTreeMap<String, Value> = BTreeMap::new();
    let mut takes = Vec::new();
    for t in takes_in {
        let Some(recipe) = run::take_recipe(report, t) else { continue };
        let rid = recipe_id(&recipe)?;
        recipes.insert(rid.clone(), recipe);
        let mut take = Map::new();
        for k in ["kind", "frame", "take"] {
            take.insert(k.into(), t.get(k).cloned().unwrap_or(Value::Null));
        }
        take.insert("recipe".into(), rid.into());
        if let Some(score) = t.get("score").filter(|s| !s.is_null()) {
            take.insert("score".into(), score.clone());
        }
        takes.push(Value::Object(take));
    }
    if takes.is_empty() {
        return Err("no take of the capture can be made again from its recipe".into());
    }
    Ok(json!({"format": FORMAT, "system": report["system"], "sha1": report["sha1"], "takes": takes,
              "recipes": Value::Object(recipes.into_iter().collect())}))
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".into())
}

/// What in a submission would tell where the contributor keeps the dump: its file's name or
/// its folder. Empty when nothing does.
pub fn private(sub: &Value, path: &Path) -> Vec<String> {
    let text = dumps_with(sub, Dumps { ascii: false, ..Dumps::default() });
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let parent = path.parent().map_or(String::new(), |p| p.to_string_lossy().into_owned());
    let mut out = Vec::new();
    if text.contains(&name) {
        out.push(format!("the file's name {}", py_repr(&name)));
    }
    if text.contains(&parent) {
        out.push(format!("its folder {}", py_repr(&parent)));
    }
    if text.contains(&home()) {
        out.push("your home folder".into());
    }
    out
}

/// Where `capture --share` writes a submission: <work>/submissions/<system>-<sha1>.json.
pub fn submission_path(work: &Path, system: &str, sha1: &str) -> PathBuf {
    work.join("submissions").join(format!("{system}-{sha1}.json"))
}

/// A submission's text: indented by one, keys sorted, non-ASCII as it is.
pub fn submission_text(sub: &Value) -> String {
    dumps_with(sub, Dumps { indent: Some(1), sort_keys: true, ascii: false, compact: false }) + "\n"
}

/// Write a capture's submission to <work>/submissions/<system>-<sha1>.json. Err when there
/// is nothing to share, or the file's name or folder is in it.
pub fn write_share(work: &Path, report: &Value, path: &Path) -> Result<PathBuf, String> {
    let sub = share(report)?;
    let leaks = private(&sub, path);
    if !leaks.is_empty() {
        return Err(format!("the submission would carry {}; nothing written", leaks.join(", ")));
    }
    let out = submission_path(work, &py_str(&sub["system"]), &py_str(&sub["sha1"]));
    std::fs::create_dir_all(out.parent().expect("a folder")).map_err(|e| e.to_string())?;
    std::fs::write(&out, submission_text(&sub)).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The JSON of a ```json block: the first fence followed by `json`, space and `{`, up to the
/// last `}` that space and a fence follow.
fn fenced(text: &str) -> Option<&str> {
    let mut from = 0;
    while let Some(at) = text[from..].find("```") {
        let i = from + at;
        let mut j = i + 3;
        if text[j..].starts_with("json") {
            j += 4;
        }
        let k = j + text[j..].len() - text[j..].trim_start().len();
        if text[k..].starts_with('{') {
            let ends = text[k..].match_indices('}').map(|(q, _)| k + q).collect::<Vec<_>>();
            for q in ends.into_iter().rev() {
                if text[q + 1..].trim_start().starts_with("```") {
                    return Some(&text[k..=q]);
                }
            }
        }
        from = i + 1;
    }
    None
}

/// A submission from what was pasted: the JSON on its own, or an issue's body holding it
/// (the form's ```json block, or the first { to the last }).
pub fn parse(text: &str) -> Result<Value, String> {
    let blob = match fenced(text) {
        Some(b) => b,
        None => match (text.find('{'), text.rfind('}')) {
            (Some(a), Some(b)) if a <= b => &text[a..=b],
            _ => "",
        },
    };
    let sub: Value = serde_json::from_str(blob).map_err(|e| format!("no submission's JSON in it: {e}"))?;
    if !sub.is_object() {
        return Err("a submission is a JSON object".into());
    }
    Ok(sub)
}

/// What keeps a submission from being checked at all: its shape, a take with no recipe, a
/// recipe that isn't its id's, made by another runner, by another system's core or by a core
/// not built at its pin.
pub fn problems(sub: &Value, pins: &BTreeMap<String, Pin>) -> Vec<String> {
    if get_str(sub, "format") != Some(FORMAT) {
        return vec![format!("not a submission of format {}", py_repr(FORMAT))];
    }
    let Some(system) = get_str(sub, "system").and_then(systems::get) else {
        return vec![format!("no such system {}", py_repr_value(sub.get("system").unwrap_or(&Value::Null)))];
    };
    let mut out = Vec::new();
    if !get_str(sub, "sha1").is_some_and(|s| is_hex(s, 40)) {
        out.push("the sha1 isn't 40 lower-case hex digits".into());
    }
    let (Some(takes), Some(recipes)) = (sub.get("takes").and_then(Value::as_array), sub.get("recipes").and_then(Value::as_object)) else {
        out.push(format!("a submission has 1 to {MOST_TAKES} takes and their recipes"));
        return out;
    };
    if takes.is_empty() || takes.len() > MOST_TAKES {
        out.push(format!("a submission has 1 to {MOST_TAKES} takes and their recipes"));
        return out;
    }
    let mut seen = BTreeSet::new();
    for (n, t) in takes.iter().enumerate() {
        let n = n + 1;
        let shaped = t.is_object()
            && get_str(t, "kind").is_some_and(|k| KINDS.contains(&k))
            && t.get("frame").and_then(Value::as_i64).is_some_and(|f| f >= 1)
            && get_str(t, "take").is_some_and(|s| is_hex(s, 16))
            && t.get("recipe").is_some_and(Value::is_string);
        if !shaped {
            out.push(format!("take {n}: a take is its kind (title or snap), frame, take id and recipe"));
            continue;
        }
        let take = get_str(t, "take").expect("checked");
        if !seen.insert(take) {
            out.push(format!("take {n}: {take} twice"));
        }
        let rid = get_str(t, "recipe").expect("checked");
        if !recipes.contains_key(rid) {
            out.push(format!("take {n}: its recipe {rid} isn't in the submission"));
        }
    }
    for (rid, recipe) in recipes {
        if !recipe.is_object() || !is_hex(rid, 12) || recipe_id(recipe).ok().as_deref() != Some(rid.as_str()) {
            out.push(format!("recipe {rid}: isn't the recipe its id names"));
            continue;
        }
        if recipe.get("runner") != Some(&json!(RUNNER)) {
            out.push(format!(
                "recipe {rid}: made by runner {}, this is runner {RUNNER}",
                recipe.get("runner").map_or("None".into(), py_str)
            ));
        }
        if get_str(recipe, "core") != Some(system.core) {
            out.push(format!(
                "recipe {rid}: core {}, {} runs {}",
                py_repr_value(recipe.get("core").unwrap_or(&Value::Null)),
                system.name,
                system.core
            ));
            continue;
        }
        let pin = pins.get(system.core);
        if !pin.is_some_and(|p| p.made_for(recipe, system.id)) {
            let short: String = pin.map_or("none", |p| p.commit.as_str()).chars().take(12).collect();
            out.push(format!("recipe {rid}: its core wasn't built at the pin ({short}); picture-disc cores build builds it there"));
        }
        if let Err(e) = script(recipe) {
            out.push(format!("recipe {rid}: {e}"));
        }
    }
    out
}

/// A recipe as the script that runs it again (run::read_script's shape): its options, its
/// presses, and for a DOS game the program it started, when a program or a script started it (a
/// game's own dosbox.conf, DOSBOX.BAT or a floppy booted are chosen again by the same rules from
/// the same files), and its joystick or what else was plugged in. An error on one that can't be.
pub fn script(recipe: &Value) -> Result<Value, String> {
    let options = recipe.get("options");
    let options_ok = options.and_then(Value::as_object).is_some_and(|o| o.values().all(Value::is_string));
    if !options_ok {
        return Err("its options map names to values, both strings".into());
    }
    let inputs = if truthy(recipe.get("inputs")) { recipe["inputs"].clone() } else { json!([]) };
    let step_ok = |i: &Value| {
        i.as_array().is_some_and(|s| {
            s.len() == 3 && s[0].as_i64().is_some_and(|f| f >= 1) && s[1].is_string() && s[2].as_i64().is_some_and(|h| h >= 1)
        })
    };
    if !inputs.as_array().is_some_and(|a| a.iter().all(step_ok)) {
        return Err("its inputs are [frame, buttons, hold], frame and hold 1 or more".into());
    }
    let mut out = json!({"options": options.expect("checked"), "inputs": inputs, "note": "a contributed recipe, made again"});
    if let Some(start) = recipe.get("start").filter(|s| s.is_object()) {
        if matches!(get_str(start, "how"), Some("program" | "script")) {
            let drive = start.get("drive").map_or("C".to_string(), py_str);
            let mut s = if drive != "C" { format!("{drive}:\\") } else { String::new() };
            s += &start.get("path").map_or(String::new(), py_str);
            if truthy(start.get("args")) {
                s += &format!(" {}", py_str(&start["args"]));
            }
            out["start"] = s.into();
        }
    }
    for k in ["first", "cd"] {
        if let Some(v) = recipe.get("start").and_then(|s| s.get(k)) {
            out[k] = v.clone();
        }
    }
    if truthy(recipe.get("joystick")) {
        out["joystick"] = true.into();
    }
    if let Some(plug) = recipe.get("plug") {
        out["plug"] = plug.clone();
    }
    if let Some(controls) = recipe.get("controls") {
        out["controls"] = controls.clone();
    }
    Ok(out)
}

/// Where the run here went otherwise than the contributor's recipe says theirs did, apart
/// from the presses: an option the core took otherwise, the wiring, the clock, the disks,
/// what a DOS game started.
pub fn ran_otherwise(theirs: &Value, ours: &Value) -> Vec<String> {
    let empty = Map::new();
    let opts = |r: &Value| r.get("options").and_then(Value::as_object).filter(|o| !o.is_empty()).cloned().unwrap_or_else(|| empty.clone());
    let (a, b) = (opts(theirs), opts(ours));
    let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    let none = Value::Null;
    let mut out = Vec::new();
    for k in keys {
        let (x, y) = (a.get(k).unwrap_or(&none), b.get(k).unwrap_or(&none));
        if x != y {
            out.push(format!("option {k}: {} there, {} here", py_repr_value(x), py_repr_value(y)));
        }
    }
    for k in RAN {
        let (x, y) = (theirs.get(k).unwrap_or(&none), ours.get(k).unwrap_or(&none));
        if x != y {
            out.push(format!("{k}: {} there, {} here", py_repr_value(x), py_repr_value(y)));
        }
    }
    let started = |r: &Value| -> Value {
        let s = r.get("start").and_then(Value::as_object).cloned().unwrap_or_default();
        Value::Object(s.into_iter().filter(|(k, _)| k != "how" && k != "why").collect())
    };
    let (x, y) = (started(theirs), started(ours));
    if x != y {
        out.push(format!("start: {} there, {} here", py_repr_value(&x), py_repr_value(&y)));
    }
    out
}

// -- contributed takes in the work folder -------------------------------------------------

pub fn contributed_path(work: &Path, system: &str, sha1: &str) -> PathBuf {
    work.join("contributed").join(system).join(format!("{sha1}.json"))
}

/// A dump's contributed takes and their recipes, empty when none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contributed {
    pub takes: Vec<Value>,
    pub recipes: Map<String, Value>,
}

impl Contributed {
    pub fn to_value(&self) -> Value {
        json!({"takes": self.takes, "recipes": self.recipes})
    }
}

pub fn contributed(work: &Path, system: &str, sha1: &str) -> Contributed {
    let Some(data) = std::fs::read(contributed_path(work, system, sha1)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
        return Contributed::default();
    };
    Contributed {
        takes: data.get("takes").and_then(Value::as_array).cloned().unwrap_or_default(),
        recipes: data.get("recipes").and_then(Value::as_object).cloned().unwrap_or_default(),
    }
}

/// (system, sha1) of every dump with contributed takes, in path order.
pub fn every_contributed(work: &Path, system: Option<&str>) -> Vec<(String, String)> {
    let root = work.join("contributed");
    let mut paths = Vec::new();
    let folders: Vec<PathBuf> = match system {
        Some(s) => vec![root.join(s)],
        None => std::fs::read_dir(&root).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default(),
    };
    for dir in folders {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json") {
                paths.push(p);
            }
        }
    }
    paths.sort();
    paths
        .into_iter()
        .filter_map(|p| {
            let stem = p.file_stem()?.to_str()?.to_string();
            let sys = p.parent()?.file_name()?.to_str()?.to_string();
            (is_hex(&stem, 40) && systems::get(&sys).is_some()).then_some((sys, stem))
        })
        .collect()
}

/// A dump's report with its contributed takes in `contributed`, each carrying its own
/// recipe; a report of only those for a dump the owner hasn't captured. None for neither.
pub fn merged(work: &Path, report: Option<&Value>, system: &str, sha1: &str) -> Option<Value> {
    let extra = contributed(work, system, sha1);
    if extra.takes.is_empty() {
        return report.cloned();
    }
    let mut out = match report.filter(|r| truthy(r.get("ok"))) {
        Some(r) => r.clone(),
        None => json!({"ok": true, "system": system, "sha1": sha1, "name": "", "takes": [], "rejects": []}),
    };
    let with: Vec<Value> = extra
        .takes
        .iter()
        .map(|t| {
            let mut t = t.clone();
            let rid = get_str(&t, "recipe_id").unwrap_or("").to_string();
            let recipe = extra.recipes.get(&rid).filter(|r| truthy(Some(r))).cloned().unwrap_or(json!({}));
            if let Some(o) = t.as_object_mut() {
                o.insert("recipe".into(), recipe);
            }
            t
        })
        .collect();
    out["contributed"] = with.into();
    Some(out)
}

fn add(work: &Path, sub: &Value, fresh: &[&Value], by: &str, r#ref: &str, day: &str) -> std::io::Result<()> {
    let (system, sha1) = (py_str(&sub["system"]), py_str(&sub["sha1"]));
    let path = contributed_path(work, &system, &sha1);
    let mut data = contributed(work, &system, &sha1);
    let have: BTreeSet<String> = data.takes.iter().filter_map(|t| get_str(t, "take").map(String::from)).collect();
    for t in fresh {
        let take = get_str(t, "take").unwrap_or("");
        if have.contains(take) {
            continue;
        }
        let rid = get_str(t, "recipe").unwrap_or("").to_string();
        let mut entry = json!({"kind": t["kind"], "frame": t["frame"], "take": take, "line": "contributed", "recipe_id": rid,
                               "by": by, "ref": r#ref, "day": day});
        if let Some(score) = t.get("score").filter(|s| s.is_number()) {
            entry["score"] = score.clone();
        }
        data.takes.push(entry);
        data.recipes.insert(rid.clone(), sub["recipes"][&rid].clone());
    }
    let sorted: BTreeMap<String, Value> = std::mem::take(&mut data.recipes).into_iter().collect();
    data.recipes = sorted.into_iter().collect();
    std::fs::create_dir_all(path.parent().expect("a folder"))?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, dumps_with(&data.to_value(), Dumps { indent: Some(1), sort_keys: true, ascii: true, compact: false }) + "\n")?;
    std::fs::rename(&tmp, &path)
}

// -- verifying ----------------------------------------------------------------------------

/// What a check came to. `state` is `in` (the takes went in), `differs` (a take or the run
/// differed), `refused` (the submission can't be checked: its shape, its runner or core, an
/// unlisted dump), `waits` (no copy of the dump here) or `error` (no core here, a run that
/// failed).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub state: &'static str,
    /// What to tell the contributor, a line each.
    pub lines: Vec<String>,
    /// The take ids that went in.
    pub added: Vec<String>,
    /// Takes already here: the owner's capture's, or sent before.
    pub known: Vec<String>,
}

impl Outcome {
    fn said(state: &'static str, lines: Vec<String>) -> Outcome {
        Outcome { state, lines, ..Outcome::default() }
    }

    /// The command's exit code: 0 in, 1 differs, 2 refused, 3 waits, 4 error.
    pub fn code(&self) -> i32 {
        match self.state {
            "in" => 0,
            "differs" => 1,
            "refused" => 2,
            "waits" => 3,
            _ => 4,
        }
    }
}

/// The owner's files of this dump that still read as it (the scan's hashes, read again).
pub fn copies(work: &Path, system: &str, sha1: &str) -> Vec<PathBuf> {
    Hashes::new(work)
        .sha1(sha1)
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| library::read(p, Some(system)).is_ok_and(|d| d.sha1 == sha1 && d.system.is_some_and(|s| s.id == system)))
        .collect()
}

/// run::capture as verify calls it: the core, the dump, the folder for its frames, the
/// system, seconds, the frames to keep and the script (as JSON).
pub type Capture<'a> = dyn Fn(&Path, &Path, &Path, &str, f64, &[i64], &Value) -> Value + 'a;

/// run::capture with a script as JSON: a script it can't read fails as the child's would.
pub fn run_capture(core: &Path, rom: &Path, out: &Path, system: &str, seconds: f64, at: &[i64], script: &Value) -> Value {
    match run::read_script(script) {
        Ok(s) => run::capture(core, rom, out, Some(system), seconds, at, Some(&s), false, None, None, None),
        Err(e) => json!({"ok": false, "error": "core", "detail": format!("ValueError: {e}")}),
    }
}

/// Today in UTC, as YYYY-MM-DD.
pub fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (y, m, d) = civil(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
pub(crate) fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn temp_dir() -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir();
    for n in 0..1000u32 {
        let p = base.join(format!("picture-disc-verify-{}-{n}", std::process::id()));
        match std::fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no temporary folder"))
}

struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Check a submission by making its takes again from the owner's own copy (module doc).
#[allow(clippy::too_many_arguments)]
pub fn verify(
    work: &Path,
    cores_dir: &Path,
    sub: &Value,
    by: &str,
    r#ref: &str,
    day: Option<&str>,
    capture: Option<&Capture>,
    pins: Option<&BTreeMap<String, Pin>>,
) -> Outcome {
    let day = day.map_or_else(today, String::from);
    if !is_login(by) {
        return Outcome::said("refused", vec![format!("{} isn't a GitHub login", py_repr(by))]);
    }
    let owned;
    let pins = match pins {
        Some(p) => p,
        None => {
            owned = cores::pins();
            &owned
        }
    };
    let bad = problems(sub, pins);
    if !bad.is_empty() {
        return Outcome::said("refused", bad);
    }
    let system = systems::get(get_str(sub, "system").expect("checked")).expect("checked");
    let (sid, sha1) = (system.id, get_str(sub, "sha1").expect("checked"));
    let hashes = Hashes::new(work);
    let entry = hashes.files().iter().find(|e| e.sha1.as_deref() == Some(sha1) && e.system.as_deref() == Some(sid));
    let headerless = entry.and_then(|e| e.headerless.as_deref());
    let programs = entry.and_then(|e| e.programs.clone()).unwrap_or_default();
    if Lists::new(work).lookup(sid, sha1, headerless, &programs).is_none() {
        return Outcome::said(
            "refused",
            vec![format!(
                "no public dump list names {sid} {sha1} (or no copy of it was scanned here to say which programs start it): only listed dumps are published"
            )],
        );
    }
    let found = copies(work, sid, sha1);
    let Some(rom) = found.first() else {
        return Outcome::said("waits", vec![format!("there's no copy of {sid} {sha1} here yet: the submission waits until there is")]);
    };
    let core = cores_dir.join(format!("{}_libretro.so", system.core));
    let pin = &pins[system.core];
    let built = core.is_file() && cores::sha256(&core).ok().and_then(|d| cores::record(&core, &d)).is_some_and(|r| pin.built(&r));
    if !built {
        return Outcome::said(
            "error",
            vec![format!(
                "{} isn't {} built at its pin {}: picture-disc cores build builds it",
                core.display(),
                system.core,
                &pin.commit[..12]
            )],
        );
    }
    let capture: &Capture = capture.unwrap_or(&run_capture);
    let takes = sub["takes"].as_array().expect("checked");
    let recipes = sub["recipes"].as_object().expect("checked");
    let mut lines = Vec::new();
    let mut ran: BTreeMap<String, PathBuf> = BTreeMap::new();
    let tmp = match temp_dir() {
        Ok(t) => Gone(t),
        Err(e) => return Outcome::said("error", vec![format!("no temporary folder: {e}")]),
    };
    for (rid, recipe) in recipes {
        let these: Vec<&Value> = takes.iter().filter(|t| get_str(t, "recipe") == Some(rid)).collect();
        if these.is_empty() {
            continue;
        }
        let frames: Vec<i64> = these.iter().filter_map(|t| t["frame"].as_i64()).collect::<BTreeSet<_>>().into_iter().collect();
        let out = tmp.0.join(rid);
        // Seconds enough for the last frame at the slowest rate a core runs (50 a second).
        let seconds = *frames.last().expect("a take") as f64 / 50.0 + 1.0;
        let report = capture(&core, rom, &out, sid, seconds, &frames, &script(recipe).expect("checked"));
        if !truthy(report.get("ok")) {
            return Outcome::said(
                "error",
                vec![format!(
                    "recipe {rid} didn't run here: {} ({})",
                    report.get("error").map_or("None".into(), py_str),
                    report.get("detail").map_or(String::new(), py_str)
                )],
            );
        }
        for d in ran_otherwise(recipe, report.get("recipe").unwrap_or(&json!({}))) {
            lines.push(format!("recipe {rid}: {d}"));
        }
        let got: BTreeMap<i64, &Value> = report
            .get("frames")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|f| Some((f.get("frame")?.as_i64()?, f)))
            .collect();
        for t in these {
            let (kind, take, frame) =
                (get_str(t, "kind").unwrap_or(""), get_str(t, "take").unwrap_or(""), t["frame"].as_i64().unwrap_or(0));
            match got.get(&frame) {
                None => lines.push(format!("{kind} {take} at frame {frame}: no frame there here")),
                Some(f) if get_str(f, "take") != Some(take) => lines.push(format!(
                    "{kind} {take} at frame {frame}: made {} here{}",
                    f.get("take").map_or("None".into(), py_str),
                    if truthy(recipe.get("may_drift")) {
                        " (its recipe may drift: a run from power-on can give a near neighbour)"
                    } else {
                        ""
                    }
                )),
                Some(f) => {
                    ran.insert(take.to_string(), out.join(f.get("file").map_or(String::new(), py_str)));
                }
            }
        }
    }
    if !lines.is_empty() {
        return Outcome::said("differs", lines);
    }
    let own = library_report(work, sid, sha1);
    let mut known: BTreeSet<String> = BTreeSet::new();
    if let Some(own) = &own {
        for k in ["takes", "rejects"] {
            known.extend(own.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(|t| get_str(t, "take").map(String::from)));
        }
    }
    known.extend(contributed(work, sid, sha1).takes.iter().filter_map(|t| get_str(t, "take").map(String::from)));
    let dest = work.join("frames").join(sid).join(sha1);
    let fresh: Vec<&Value> = takes.iter().filter(|t| !known.contains(get_str(t, "take").unwrap_or(""))).collect();
    let wrote = std::fs::create_dir_all(&dest).and_then(|()| {
        for t in &fresh {
            let take = get_str(t, "take").unwrap_or("");
            std::fs::copy(&ran[take], dest.join(format!("{take}.png")))?;
        }
        if !fresh.is_empty() {
            add(work, sub, &fresh, by, r#ref, &day)?;
        }
        Ok(())
    });
    if let Err(e) = wrote {
        return Outcome::said("error", vec![format!("can't write the takes into {}: {e}", work.display())]);
    }
    drop(tmp);
    let ids: BTreeSet<&str> = takes.iter().filter_map(|t| get_str(t, "take")).collect();
    let mut result = Outcome {
        state: "in",
        lines: Vec::new(),
        added: fresh.iter().filter_map(|t| get_str(t, "take").map(String::from)).collect(),
        known: known.iter().filter(|k| ids.contains(k.as_str())).cloned().collect(),
    };
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    result.lines.push(format!(
        "Made {} take{} of {sid} {sha1} again from a copy here, frame for frame, with {} recipe{}: every take id matched.",
        takes.len(),
        plural(takes.len()),
        recipes.len(),
        plural(recipes.len())
    ));
    if !result.added.is_empty() {
        result.lines.push(format!("{} went in, credited to {by}; each is looked at before a release.", result.added.len()));
    }
    if !result.known.is_empty() {
        result.lines.push(format!(
            "{} were here already, from a capture here or sent before: {}.",
            result.known.len(),
            result.known.join(", ")
        ));
    }
    result
}

/// The owner's own report of a dump, when it captured.
pub fn library_report(work: &Path, system: &str, sha1: &str) -> Option<Value> {
    crate::batch::read_report(work, system, sha1).filter(|r| truthy(r.get("ok")))
}
