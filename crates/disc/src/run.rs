//! One dump, one core, one child process (picturedisc/run.py).
//!
//! The caller never loads a core itself: `capture` starts `picture-disc-rs child` for
//! each dump, hands it its job as JSON on stdin and reads the JSON report it prints. The
//! child drops to idle priority, caps its own memory and CPU, runs the game headless in a
//! fresh temporary folder, writes the frames it was asked for as PNGs and prints the
//! report. A core that crashes, hangs or runs out of memory costs that one dump.
//!
//! With frames named (`--at`) it runs to them and writes them as they are, with a script's
//! options and presses or the boot's own. With none it picks up to two titles and four
//! gameplay takes by rule (pick.rs) on the pad systems (GB, GBC, NES), by the pad flow or
//! a script's presses, or on the C64 by a walk (walk.rs) through its intros and menus,
//! run again from power-on in a fresh process to check its takes (`again`).

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::dos;
use crate::json::{canonical, dumps, float, object, round};
use crate::library::{self, Dump};
use crate::pick;
use crate::pixels::{self, hex};
use crate::systems::System;
use crate::takes;
use crate::trace::Trace;
use crate::walk;
use crate::zx;
use retro::{Core, CoreError, Setup};

/// Raise when a change can give other frames for the same recipe.
pub const RUNNER: i64 = 1;
/// Measure every 6th frame: ten samples a second.
pub const SAMPLE: u64 = 6;
pub const BOOT_SECONDS: f64 = 40.0;
/// RLIMIT_AS of the child.
pub const MEMORY_MB: u64 = 768;
/// RLIMIT_CPU of the child; SIGXCPU past it.
pub const CPU_SECONDS: u64 = 120;
/// The parent's timeout, then SIGKILL.
pub const WALL_SECONDS: f64 = 180.0;
/// Frames run twice from one state to check restores repeat.
pub const STATE_CHECK: u64 = 60;
/// What a report's `host` says.
pub const HOST: &str = concat!("rust ", env!("CARGO_PKG_VERSION"));

/// A script: core options to pin, buttons to hold from which frame, and for a DOS game
/// what to start and whether to plug in a joystick (run.read_script).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Script {
    pub options: BTreeMap<String, String>,
    pub inputs: Vec<(u64, String, u64)>,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joystick: bool,
}

fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        other => other.to_string(),
    }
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

/// A script from its JSON, checked as run.read_script checks it: Err says what's wrong,
/// so a typo fails the capture instead of quietly pressing nothing.
pub fn read_script(data: &Value) -> Result<Script, String> {
    let Value::Object(m) = data else { return Err("a script has only options, inputs, a start, a joystick and a note".into()) };
    if m.keys().any(|k| !["options", "inputs", "note", "start", "joystick"].contains(&k.as_str())) {
        return Err("a script has only options, inputs, a start, a joystick and a note".into());
    }
    if m.get("start").is_some_and(|s| !s.is_string()) {
        return Err("a script's start is a program's path, as a string".into());
    }
    if m.get("joystick").is_some_and(|j| !j.is_boolean()) {
        return Err("a script's joystick is true or false".into());
    }
    let mut options = BTreeMap::new();
    match m.get("options") {
        None => {}
        Some(Value::Object(o)) => {
            for (k, v) in o {
                let Value::String(v) = v else { return Err("script options map names to values, both strings".into()) };
                options.insert(k.clone(), v.clone());
            }
        }
        Some(_) => return Err("script options map names to values, both strings".into()),
    }
    let mut inputs = Vec::new();
    let steps = match m.get("inputs") {
        None => Vec::new(),
        Some(Value::Array(a)) => a.clone(),
        Some(other) => return Err(format!("an input is [frame, buttons, hold], frame and hold 1 or more: {other}")),
    };
    for step in steps {
        let bad = || format!("an input is [frame, buttons, hold], frame and hold 1 or more: {step}");
        let Value::Array(s) = &step else { return Err(bad()) };
        if s.len() != 3 {
            return Err(bad());
        }
        let (Some(frame), Some(buttons), Some(hold)) = (s[0].as_i64(), s[1].as_str(), s[2].as_i64()) else { return Err(bad()) };
        if frame < 1 || hold < 1 {
            return Err(bad());
        }
        for b in buttons.split('+') {
            if retro::control(b).is_none() {
                return Err(format!(
                    "no such button '{b}': a RetroPad button (b, start, ...), 2: and one for the second pad, or k: and a key (k:s, k:return)"
                ));
            }
        }
        inputs.push((frame as u64, buttons.to_string(), hold as u64));
    }
    let start = truthy(m.get("start")).then(|| m["start"].as_str().unwrap_or("").to_string());
    Ok(Script { options, inputs, note: m.get("note").map_or(String::new(), py_str), start, joystick: truthy(m.get("joystick")) })
}

/// A script file, read and checked.
pub fn read_script_file(path: &Path) -> Result<Script, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("[Errno {}] {}: '{}'", e.raw_os_error().unwrap_or(0), library::strerror(&e), path.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    read_script(&v)
}

impl Script {
    /// The script as the recipe and a report hold it: options, inputs, note, then start
    /// and joystick when it has them.
    pub fn to_value(&self) -> Value {
        let mut v = json!({"options": self.options, "inputs": self.inputs_value(), "note": self.note});
        if let Some(s) = &self.start {
            v["start"] = s.clone().into();
        }
        if self.joystick {
            v["joystick"] = true.into();
        }
        v
    }

    pub fn inputs_value(&self) -> Value {
        Value::Array(self.inputs.iter().map(|(f, b, h)| json!([f, b, h])).collect())
    }
}

/// Frame number -> the buttons held on it.
pub fn held(inputs: &[(u64, String, u64)]) -> BTreeMap<u64, BTreeSet<String>> {
    let mut down: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();
    for (frame, buttons, hold) in inputs {
        for f in *frame..frame + hold {
            down.entry(f).or_default().extend(buttons.split('+').map(String::from));
        }
    }
    down
}

/// The first 12 hex digits of the sha256 of the recipe's canonical JSON.
pub fn recipe_id(recipe: &Value) -> Result<String, String> {
    Ok(hex(&Sha256::digest(canonical(recipe)?.as_bytes()))[..12].to_string())
}

/// Frame number -> the buttons held on it, for inputs as JSON ([frame, buttons, hold] each).
/// A step that isn't one is left out.
pub fn held_value(inputs: &Value) -> BTreeMap<u64, BTreeSet<String>> {
    let steps: Vec<(u64, String, u64)> = inputs
        .as_array()
        .map(|a| a.iter().filter_map(|s| Some((s.get(0)?.as_u64()?, s.get(1)?.as_str()?.to_string(), s.get(2)?.as_u64()?))).collect())
        .unwrap_or_default();
    held(&steps)
}

/// The recipe that makes a take (run.take_recipe): run from power-on with its presses, the
/// take is its frame `frame`. A take whose line pressed what the capture's main line did up
/// to its frame gets the capture's recipe; any other the same recipe with its own line's
/// presses (`lines` in the report). None when its line's presses aren't known: a report from
/// before `lines` was kept, for a take on the line Start led to.
pub fn take_recipe(report: &Value, take: &Value) -> Option<Value> {
    let recipe = report.get("recipe").filter(|r| r.as_object().is_some_and(|o| !o.is_empty())).cloned().unwrap_or(json!({}));
    let empty = json!([]);
    let main = recipe.get("inputs").filter(|i| !i.is_null() && *i != &json!([])).unwrap_or(&empty).clone();
    let known = report.get("lines").and_then(Value::as_object);
    let line = take.get("line").and_then(Value::as_str);
    let inputs = match (line, known) {
        (Some(l), Some(k)) if k.contains_key(l) => k[l].clone(),
        (Some("boot"), _) => json!([]),
        (Some("landing"), _) => return None,
        _ => main.clone(), // the main line, or a tape's loading screen caught on it
    };
    let frame = take.get("frame").and_then(Value::as_u64).unwrap_or(0);
    let upto = |ins: &Value| held_value(ins).into_iter().filter(|(f, _)| *f <= frame).collect::<BTreeMap<_, _>>();
    if upto(&inputs) == upto(&main) {
        return Some(recipe);
    }
    let mut out = recipe;
    out.as_object_mut().expect("a recipe is an object").insert("inputs".into(), inputs);
    Some(out)
}

/// The name the core is told the dump has: its own, or for a system with `plain_name`
/// game.<its extension> (or its `content`), so a file renamed in a library gives the
/// same frames.
pub fn content_name(system: &System, name: &str) -> String {
    if !system.plain_name {
        return name.to_string();
    }
    if let Some(c) = system.content {
        return c.to_string();
    }
    let base = Path::new(name).file_name().map_or(String::new(), |b| b.to_string_lossy().into_owned());
    let ext = match base.rfind('.') {
        Some(at) if at > 0 && at + 1 < base.len() => base[at..].to_lowercase(),
        _ => String::new(),
    };
    format!("game{ext}")
}

/// What a recipe says beyond the core's options about how the game was run (run.wiring).
pub fn wiring(
    system: &System,
    name: &str,
    start: Option<&Value>,
    clock: bool,
    joystick: bool,
    disks: Option<&[Dump]>,
) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = Vec::new();
    if let Some(d) = disks.filter(|d| !d.is_empty()) {
        out.push(("disks".into(), d.iter().map(|d| Value::from(d.sha1.clone())).collect()));
    }
    if let Some(s) = start {
        out.push(("start".into(), s.clone()));
    }
    if clock && !system.clock.is_empty() {
        out.push(("clock".into(), system.clock.into()));
    }
    if joystick {
        out.push(("joystick".into(), true.into()));
    }
    if system.pads != [0] {
        out.push(("pads".into(), system.pads.iter().map(|&p| Value::from(p)).collect()));
    }
    if !system.wiring.is_empty() {
        let mut w: Vec<_> = system.wiring.to_vec();
        w.sort();
        out.push(("wiring".into(), object(w.into_iter().map(|(b, keys)| (b, keys.iter().map(|&k| Value::from(k)).collect())))));
    }
    if system.plain_name {
        out.push(("content_name".into(), content_name(system, name).into()));
    }
    out
}

/// Write a game's disks into the run's folder, each under the name the core is told it
/// has, and an .m3u naming them in order (run.playlist).
pub fn playlist(here: &Path, system: &System, disks: &[Dump], fullpath: bool) -> Result<PathBuf, Failure> {
    if !fullpath {
        return Err(Failure::Core(CoreError("core takes one game from memory, not several disks".into())));
    }
    let mut names: Vec<String> = Vec::new();
    for (i, d) in disks.iter().enumerate() {
        let mut n = content_name(system, &d.name);
        if names.contains(&n) || n.to_lowercase().ends_with(".m3u") {
            n = format!("{}-{n}", i + 1);
        }
        std::fs::write(here.join(&n), &d.data).map_err(Failure::io)?;
        names.push(n);
    }
    let first = Path::new(&names[0]);
    let stem = first.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let m3u = here.join(format!("{stem}.m3u"));
    std::fs::write(&m3u, names.iter().map(|n| format!("{n}\n")).collect::<String>()).map_err(Failure::io)?;
    Ok(m3u)
}

/// Seconds since 1970 of midnight UTC on a YYYY-MM-DD day.
pub fn timegm(day: &str) -> Option<i64> {
    let mut it = day.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * 86_400)
}

// -- the child --------------------------------------------------------------------------

/// What a child is asked to do, on its stdin.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub core: PathBuf,
    pub rom: PathBuf,
    pub out: PathBuf,
    pub system: Option<String>,
    pub seconds: f64,
    pub at: Vec<i64>,
    pub script: Option<Script>,
    pub memory_mb: u64,
    pub cpu_seconds: u64,
    pub programs: Option<PathBuf>,
    /// The parent's pid: the child dies with it.
    pub parent: Option<i32>,
    /// With `at`, where to write what the pixel measures and rules made of the run
    /// (trace.rs); without, what the pickers read and were told (a test fixture, pick.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<PathBuf>,
    /// Known bad screens of this system (screens/<system>.tsv).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screens: Option<PathBuf>,
    /// Press through intros and menus (walk.rs).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub walk: bool,
    /// Run these frames and hash what they leave, nothing else (purity.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purity: Option<crate::purity::Ask>,
}

/// Why a child's capture failed, as `_classify` sorts it.
#[derive(Debug)]
pub enum Failure {
    Core(CoreError),
    Unreadable(String),
    Launch(String, Vec<String>),
    /// A system without a state from power-on (System.boot_state) whose game never got far
    /// enough for one: what it says, and what the screen said (run.NeverRan).
    NeverRan(String, String),
    /// Python's ValueError and anything else: "core", with the type's name in front.
    Other(String),
}

impl Failure {
    fn io(e: std::io::Error) -> Failure {
        Failure::Other(format!("{}: {}", py_io_name(&e), e))
    }

    pub fn report(&self) -> Value {
        match self {
            Failure::Core(e) => {
                let s = &e.0;
                let kind = if s.starts_with("can't load core") {
                    "no core"
                } else if s.contains("refused the game") {
                    "load"
                } else {
                    "core"
                };
                json!({"ok": false, "error": kind, "detail": s})
            }
            Failure::Unreadable(d) => json!({"ok": false, "error": "unreadable", "detail": d}),
            Failure::Launch(d, p) => json!({"ok": false, "error": "launch", "detail": d, "programs": p}),
            Failure::NeverRan(d, text) if text.is_empty() => json!({"ok": false, "error": "never ran", "detail": d}),
            Failure::NeverRan(d, text) => json!({"ok": false, "error": "never ran", "detail": d, "text": text}),
            Failure::Other(d) => json!({"ok": false, "error": "core", "detail": d}),
        }
    }
}

/// The failure of a game that never ran long enough to save a state, by the screen's text
/// ("" when the system reads none): DOSBox Pure saves states only while a program runs, so
/// a game that stops at once (no DPMI host, the wrong machine) leaves nothing to pick from.
fn never_ran(text: String) -> Failure {
    static PROMPT: std::sync::LazyLock<fancy_regex::Regex> =
        std::sync::LazyLock::new(|| fancy_regex::Regex::new(r"[A-Z]:\\[^>]*>\S*$").expect("a pattern of run.py's"));
    let said = crate::images::py_lines(&text)
        .iter()
        .rev()
        .map(|l| PROMPT.replace_all(l, "").trim().to_string())
        .find(|l| !l.is_empty())
        .map_or(String::new(), |l| format!("; the screen said: {l}"));
    Failure::NeverRan(format!("the game never ran long enough to save a state{said}"), text)
}

fn py_io_name(e: &std::io::Error) -> &'static str {
    match e.kind() {
        std::io::ErrorKind::NotFound => "FileNotFoundError",
        std::io::ErrorKind::PermissionDenied => "PermissionError",
        _ => "OSError",
    }
}

impl From<CoreError> for Failure {
    fn from(e: CoreError) -> Self {
        Failure::Core(e)
    }
}

fn dos_failure(e: dos::Error) -> Failure {
    match e {
        dos::Error::Io(e) => Failure::io(e),
        dos::Error::Value(v) => Failure::Other(format!("ValueError: {v}")),
    }
}

/// `picture-disc-rs child`: read the job, cap this process, run it, print the report.
pub fn child_main() -> ! {
    let mut input = String::new();
    let job: Result<Job, String> = std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| e.to_string())
        .and_then(|_| serde_json::from_str(&input).map_err(|e| e.to_string()));
    let mut out = match retro::sys::stdout_to_stderr() {
        Ok(f) => f,
        Err(_) => retro::sys::exit_now(3),
    };
    let (report, code) = match job {
        Err(e) => (json!({"ok": false, "error": "core", "detail": format!("bad job: {e}")}), 2),
        Ok(job) => {
            if let Some(parent) = job.parent {
                retro::sys::die_with_parent(parent);
            }
            match retro::sys::limit(job.memory_mb, job.cpu_seconds) {
                Err(e) => (json!({"ok": false, "error": "core", "detail": format!("limits: {e}")}), 2),
                Ok(limits) => match std::panic::catch_unwind(|| boot(&job)) {
                    Ok(Ok(mut report)) => {
                        report["limits"] = json!({"sched": limits.sched, "nice": limits.nice, "memory_mb": limits.memory_mb, "cpu_seconds": limits.cpu_seconds});
                        (report, 0)
                    }
                    Ok(Err(f)) => (f.report(), 2),
                    Err(p) => {
                        let why = p
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                            .unwrap_or_default();
                        (json!({"ok": false, "error": "core", "detail": format!("panic: {why}")}), 2)
                    }
                },
            }
        }
    };
    let mut report = report;
    report["host"] = HOST.into();
    let _ = out.write_all(dumps(&report, None).as_bytes());
    let _ = out.flush();
    retro::sys::exit_now(code)
}

fn read_keys(path: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(path)
        .map(|t| t.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect())
        .unwrap_or_default()
}

/// Run a job with frames named: run to each and write it as it is (run.boot).
pub fn boot(job: &Job) -> Result<Value, Failure> {
    let cpu0 = retro::sys::process_cpu();
    let mut dump = library::read(&job.rom, job.system.as_deref()).map_err(|e| Failure::Unreadable(e.detail))?;
    let Some(system) = dump.system else { return Err(Failure::Unreadable("no system for this file; name one".into())) };
    let script = job.script.clone();
    let mut pressed = held(script.as_ref().map_or(&[][..], |s| &s.inputs));
    let mut launched = BTreeMap::new();
    let mut start: Option<Value> = None;
    let mut why = String::new();
    let mut zipped = None;
    if let Some(files) = &dump.files {
        let named = job.programs.as_deref().map(read_keys).unwrap_or_default();
        let dpmi = dos::dpmi_host(job.core.parent().unwrap_or(Path::new(".")));
        let wanted = script.as_ref().and_then(|s| s.start.as_deref());
        let (z, s) = dos::launch_files(files, &dump.name, wanted, dpmi.as_deref(), &named).map_err(|e| match e {
            dos::StartError::NoStart(n) => Failure::Launch(n.message, n.programs),
            dos::StartError::Error(e) => dos_failure(e),
        })?;
        zipped = Some(z);
        dump.data = Vec::new();
        start = Some(s.recipe());
        launched = s.options.clone();
        why = s.why.clone();
    }
    // A walk: its system's rules, and how a dump its core would start wrong is started
    // (Walk.boot: the options to pin and the inputs it starts with).
    let mut rules = None;
    let mut started: Vec<pick::Press> = Vec::new();
    let mut boot_pins: Vec<(String, String)> = Vec::new();
    if job.walk {
        let has_inputs = script.as_ref().is_some_and(|s| !s.inputs.is_empty());
        let Some(r) = walk::walk_of(system.id).filter(|_| !has_inputs) else {
            return Err(Failure::Other("ValueError: a walk is for a system with moves, and its script only pins options".into()));
        };
        if let Some((pins, inputs)) = r.boot.and_then(|b| b(&dump.name, &dump.data)) {
            boot_pins = pins;
            started = inputs;
        }
        pressed = held(&started.iter().map(|p| (p.frame, p.buttons.clone(), p.hold)).collect::<Vec<_>>());
        rules = Some(r);
    }
    // The pins in the order Python's dicts give them: the system's, the walk's, the
    // start's, the walk's boot's, the script's.
    let mut options: Vec<(String, String)> = system.options.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut pin = |k: &String, v: &String| match options.iter_mut().find(|(o, _)| o == k) {
        Some(e) => e.1 = v.clone(),
        None => options.push((k.clone(), v.clone())),
    };
    for (k, v) in rules.iter().flat_map(|r| r.options.iter()) {
        pin(k, v);
    }
    for (k, v) in &launched {
        pin(k, v);
    }
    for (k, v) in &boot_pins {
        pin(k, v);
    }
    if let Some(s) = &script {
        for (k, v) in &s.options {
            pin(k, v);
        }
    }
    let here = std::env::current_dir().map_err(Failure::io)?;
    let moment = if system.clock.is_empty() { None } else { timegm(system.clock) };
    let joystick = script.as_ref().is_some_and(|s| s.joystick);
    if joystick && system.joystick == 0 {
        return Err(Failure::Other(format!("ValueError: a script's joystick is for DOS, not {}", system.name)));
    }
    let devices: BTreeMap<u32, u32> = if joystick { [(1, system.joystick)].into() } else { BTreeMap::new() };
    for (name, text) in system.files {
        std::fs::write(here.join(name), text).map_err(Failure::io)?;
    }
    let setup = Setup {
        directory: here.clone(),
        options: options.iter().cloned().collect(),
        pads: system.pads.to_vec(),
        wiring: system.wiring_map(),
        clock: moment,
        devices,
    };
    let mut core = Core::new(&job.core, setup)?;
    let mut name = content_name(system, &dump.name);
    let mut fullpath: Option<PathBuf> = None;
    if let Some(disks) = &dump.disks {
        let m3u = playlist(&here, system, disks, core.need_fullpath)?;
        name = m3u.to_string_lossy().into_owned();
        fullpath = Some(m3u);
    } else if core.need_fullpath {
        let p = here.join(&name);
        if let Some(z) = &zipped {
            let mut f = std::fs::File::create(&p).map_err(Failure::io)?;
            dos::write_dosz(z, &mut f).map_err(Failure::io)?;
        } else {
            std::fs::write(&p, &dump.data).map_err(Failure::io)?;
        }
        fullpath = Some(p);
    } else if let Some(z) = &zipped {
        dump.data = dos::dosz(z).map_err(Failure::io)?;
    }
    let data_len = dump.data.len();
    // A tape's loading screens, looked for as it loads when picking takes.
    let tape = if system.tapes && job.at.is_empty() { zx::loading_screens(&dump.name, &dump.data) } else { Vec::new() };
    core.load(std::mem::take(&mut dump.data), &name, fullpath.as_deref())?;
    let size = match (&fullpath, &zipped) {
        (Some(p), Some(_)) => std::fs::metadata(p).map_err(Failure::io)?.len() as usize,
        _ => data_len,
    };
    let av = core.av_info();
    core.revive = (system.revive * av.fps).round_ties_even() as u32;
    core.reload = system.reload;
    core.clock_rate = av.fps;
    if let Some(ask) = &job.purity {
        return crate::purity::child(&mut core, &pressed, ask);
    }
    let mut walker = rules.map(|r| {
        let r = if core.has_devices() { r.plugged() } else { r };
        let sides = dump.disks.as_deref().map_or(Vec::new(), walk::disk_sides);
        walk::Walker::new(&r, av.fps, true, &started, &sides)
    });
    let reader = walker.as_ref().and_then(|_| walk::walk_of(system.id)).and_then(|w| w.text);
    let total = ((job.seconds * av.fps).round_ties_even() as i64).max(1) as u64;
    if job.at.is_empty() {
        let ran = Ran { system, sha1: &dump.sha1, name: &dump.name, disks: dump.disks.as_deref(), start, why, size, av, options, cpu0 };
        let watch = (!tape.is_empty()).then(|| zx::Watch::new(&tape, total));
        return picked(job, core, script.as_ref(), ran, total, walker, watch);
    }
    let mut wanted: BTreeSet<u64> = job.at.iter().filter(|&&f| f >= 1 && f as u64 <= total).map(|&f| f as u64).collect();
    if wanted.is_empty() {
        wanted.insert(total);
    }
    let check_at = (total / 2).max(1);
    std::fs::create_dir_all(&job.out).map_err(Failure::io)?;
    let credit = pixels::credit(system.id, &dump.sha1);
    let none = BTreeSet::new();

    let mut samples: Vec<Value> = Vec::new();
    let mut written: Vec<Value> = Vec::new();
    let mut sampler = pixels::Sampler::default();
    let (mut previous, mut spare): (Option<pixels::Grid>, pixels::Grid) = (None, pixels::Grid::default());
    let mut trace = job.timeline.as_ref().map(|_| Trace::new(system, SAMPLE, av.fps));
    let mut state: Option<Vec<u8>> = None;
    let mut state_frame: Option<String> = None;
    let mut emu = 0.0;
    for f in 1..=total {
        let sample = f % SAMPLE == 0;
        let want = wanted.contains(&f);
        let check = f == check_at + STATE_CHECK;
        let look = trace.as_ref().is_some_and(|t| want || t.looks_at(f));
        let read = sample || want || check || look;
        let t = retro::sys::thread_cpu();
        let keys = pressed.get(&f).unwrap_or(&none);
        let ran = if read { core.run(1, keys) } else { core.pass(1, keys) };
        ran?;
        emu += retro::sys::thread_cpu() - t;
        if f == check_at {
            state = core.save().ok();
        }
        if !read {
            continue;
        }
        let wants_whole = sample && walker.as_ref().is_some_and(pick::Observer::wants_whole);
        // A sample converts what the measures read, once; the whole frame only when a take,
        // the state check, the trace or a walker looking at the border reads it.
        let got = core.with_frame(|fr| -> Result<_, String> {
            let view = pixels::View::of(fr.width, fr.height, system.halve, system.inner);
            if sample {
                sampler.read(fr, view)?;
            }
            let px = if !(want || check || look || (wants_whole && !view.is_whole(fr.width, fr.height))) {
                None
            } else if sample && view.is_whole(fr.width, fr.height) {
                Some(sampler.px.clone())
            } else {
                Some(pixels::to_rgb(fr, 1)?)
            };
            let whole = match (&px, view.is_whole(fr.width, fr.height)) {
                (Some(px), false) if wants_whole => Some(pixels::grid(px, fr.width as usize, fr.height as usize, pixels::GRID)),
                _ => None,
            };
            Ok((fr.width, fr.height, px, whole))
        });
        let Some(got) = got else { continue };
        let (w, h, px, whole) = got.map_err(|e| Failure::Other(format!("ValueError: {e}")))?;
        if sample {
            let m = sampler.measure(previous.as_ref(), system.cells, &mut spare);
            match &mut previous {
                Some(p) => std::mem::swap(p, &mut spare),
                None => previous = Some(std::mem::take(&mut spare)),
            }
            samples.push(json!([f, float(m.bg), float(m.detail), m.colours, float(m.diff)]));
            if let (Some(t), Some(g)) = (trace.as_mut(), previous.as_ref()) {
                t.sample(f, &m, g, sampler.width);
            }
            if let (Some(wk), Some(g)) = (walker.as_mut(), previous.as_ref()) {
                let grid = std::rc::Rc::new(g.clone());
                let mut text = || pick::screen_text(&core, reader);
                for p in wk.step(f, &grid, whole.as_ref(), &mut text) {
                    for g in p.frame..p.frame + p.hold {
                        pressed.entry(g).or_default().extend(p.buttons.split('+').map(String::from));
                    }
                }
            }
        }
        if check {
            state_frame = Some(pixels::take_id(w, h, px.as_deref().expect("whole")));
        }
        if let (true, Some(t), Some(px)) = (look, trace.as_mut(), px.as_ref()) {
            t.look(f, px.clone(), w as usize, h as usize);
        }
        if want {
            let mut px = px.expect("whole");
            if system.greys {
                px = pixels::snap_greys(px, 8);
            }
            let take = pixels::take_id(w, h, &px);
            let data = pixels::png(w, h, &px, Some(&credit)).map_err(|e| Failure::Other(format!("ValueError: {e}")))?;
            std::fs::write(job.out.join(format!("{take}.png")), &data).map_err(Failure::io)?;
            let colours = sampler.colours(&px);
            written.push(json!({"frame": f, "take": take, "width": w, "height": h, "colours": colours, "bytes": data.len(), "file": format!("{take}.png")}));
        }
    }
    if let (Some(t), Some(path)) = (trace.as_ref(), job.timeline.as_ref()) {
        t.write(path).map_err(Failure::io)?;
    }

    // A restored state must run to the same frame, or nothing found later can be made again.
    let mut states = json!({"bytes": state.as_ref().map_or(0, Vec::len), "repeats": null});
    if let (Some(s), Some(sf)) = (state.as_ref().filter(|s| !s.is_empty()), state_frame.as_ref().filter(|s| !s.is_empty())) {
        states["repeats"] = (state_repeats(&mut core, s, &pressed, check_at)? == *sf).into();
    }

    let core_sha256 = crate::cores::sha256(&job.core).map_err(Failure::io)?;
    let core_name = job.core.file_name().unwrap_or_default().to_string_lossy();
    let core_name = core_name.strip_suffix("_libretro.so").unwrap_or(&core_name).to_string();
    let mut recipe = vec![
        ("runner".to_string(), Value::from(RUNNER)),
        ("core".into(), core_name.into()),
        ("core_version".into(), core.version.clone().into()),
        ("core_sha256".into(), core_sha256.clone().into()),
        ("core_commit".into(), crate::cores::commit(&job.core, &core_sha256).map_or(Value::Null, Value::from)),
        ("options".into(), object(core.options().into_iter().map(|(k, v)| (k, v.map_or(Value::Null, Value::from))))),
        (
            "policy".into(),
            if walker.is_some() {
                "walk"
            } else if script.is_some() {
                "script"
            } else {
                "boot"
            }
            .into(),
        ),
        ("policy_version".into(), 1.into()),
        ("frames".into(), total.into()),
        ("bios".into(), Value::Null),
    ];
    recipe.extend(crate::cores::recipe_patches(&job.core, &core_sha256).map(|p| ("core_patches".into(), p)));
    recipe.extend(wiring(system, &dump.name, start.as_ref(), core.clock().is_some(), core.has_devices(), dump.disks.as_deref()));
    if let Some(w) = &walker {
        recipe.push(("inputs".into(), inputs_value(&w.inputs)));
    } else if let Some(s) = &script {
        recipe.push(("inputs".into(), s.inputs_value()));
    }
    let recipe = object(recipe);
    let id = recipe_id(&recipe).map_err(Failure::Other)?;
    let fmt = retro::pixel_format_name(core.format());
    let mut missed: Vec<String> = options.iter().filter(|(k, v)| core.option(k).as_ref() != Some(v)).map(|(k, _)| k.clone()).collect();
    missed.sort();
    let refused = core.refused();
    let emu = emulation(emu);
    core.close();
    let mut report = Map::new();
    report.insert("ok".into(), true.into());
    report.insert("system".into(), system.id.into());
    report.insert("sha1".into(), dump.sha1.clone().into());
    report.insert("name".into(), dump.name.clone().into());
    report.insert("bytes".into(), size.into());
    if let Some(Value::Object(s)) = &start {
        let mut s = s.clone();
        s.insert("why".into(), why.into());
        report.insert("start".into(), Value::Object(s));
    }
    report.insert(
        "core".into(),
        json!({"name": core.name, "version": core.version, "pixel_format": fmt, "refused": refused, "pins_missed": missed}),
    );
    report.insert(
        "av".into(),
        json!({"width": av.width, "height": av.height, "max_width": av.max_width, "max_height": av.max_height, "aspect": float(av.aspect), "fps": float(av.fps)}),
    );
    report.insert("recipe".into(), recipe);
    report.insert("recipe_id".into(), id.into());
    report.insert("timeline".into(), json!({"every": SAMPLE, "fields": ["frame", "bg", "detail", "colours", "diff"], "samples": samples}));
    report.insert("frames".into(), Value::Array(written));
    report.insert("state".into(), states);
    if let Some(w) = &walker {
        report.insert("walk".into(), w.report());
    }
    report.insert("cpu".into(), json!({"total": float(round(retro::sys::process_cpu() - cpu0, 3)), "emulation": float(round(emu, 3))}));
    report.insert("peak_mb".into(), float(round(retro::sys::peak_kb() as f64 / 1024.0, 1)));
    Ok(Value::Object(report))
}

/// What a child loaded and how, for a picking run's report (run.picked).
pub struct Ran<'a> {
    pub system: &'static System,
    pub sha1: &'a str,
    pub name: &'a str,
    pub disks: Option<&'a [Dump]>,
    pub start: Option<Value>,
    pub why: String,
    pub size: usize,
    pub av: retro::AvInfo,
    pub options: Vec<(String, String)>,
    pub cpu0: f64,
}

/// The CPU spent in the core: `inside`, this thread's inside its calls, and all of every
/// other thread's, which are the core's own (DOSBox Pure runs DOS on one).
fn emulation(inside: f64) -> f64 {
    inside + (retro::sys::process_cpu() - retro::sys::thread_cpu()).max(0.0)
}

/// The core with this thread's CPU spent inside it counted (emulation).
pub struct Timed {
    pub core: Core,
    pub emu: f64,
}

impl pick::Machine for Timed {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        let t = retro::sys::thread_cpu();
        let r = self.core.run(frames, pressed);
        self.emu += retro::sys::thread_cpu() - t;
        r
    }

    fn pass(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        let t = retro::sys::thread_cpu();
        let r = self.core.pass(frames, pressed);
        self.emu += retro::sys::thread_cpu() - t;
        r
    }

    fn save(&mut self) -> Result<Vec<u8>, CoreError> {
        self.core.save()
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
        let t = retro::sys::thread_cpu();
        let r = self.core.restore(state);
        self.emu += retro::sys::thread_cpu() - t;
        r
    }

    fn with_frame<R>(&self, f: impl FnOnce(&retro::Frame) -> R) -> Option<R> {
        self.core.with_frame(f)
    }

    fn ram(&self) -> Option<&[u8]> {
        self.core.ram()
    }
}

impl From<pick::Error> for Failure {
    fn from(e: pick::Error) -> Self {
        match e {
            pick::Error::Core(e) => Failure::Core(e),
            pick::Error::Missing(s) => Failure::Other(format!("KeyError: {s}")),
            pick::Error::Other(s) => Failure::Other(s),
        }
    }
}

/// A recipe: the runner, the core and its options, the policy, the frames run, how the
/// game was wired, and the presses when there are any.
fn recipe_of(job: &Job, core: &Core, ran: &Ran, policy: &str, frames: u64, inputs: Option<Value>) -> Result<Value, Failure> {
    let core_sha256 = crate::cores::sha256(&job.core).map_err(Failure::io)?;
    let core_name = job.core.file_name().unwrap_or_default().to_string_lossy();
    let core_name = core_name.strip_suffix("_libretro.so").unwrap_or(&core_name).to_string();
    let mut recipe = vec![
        ("runner".to_string(), Value::from(RUNNER)),
        ("core".into(), core_name.into()),
        ("core_version".into(), core.version.clone().into()),
        ("core_sha256".into(), core_sha256.clone().into()),
        ("core_commit".into(), crate::cores::commit(&job.core, &core_sha256).map_or(Value::Null, Value::from)),
        ("options".into(), object(core.options().into_iter().map(|(k, v)| (k, v.map_or(Value::Null, Value::from))))),
        ("policy".into(), policy.into()),
        ("policy_version".into(), 1.into()),
        ("frames".into(), frames.into()),
        ("bios".into(), Value::Null),
    ];
    recipe.extend(crate::cores::recipe_patches(&job.core, &core_sha256).map(|p| ("core_patches".into(), p)));
    recipe.extend(wiring(ran.system, ran.name, ran.start.as_ref(), core.clock().is_some(), core.has_devices(), ran.disks));
    if let Some(i) = inputs {
        recipe.push(("inputs".into(), i));
    }
    Ok(object(recipe))
}

/// The report's head: the dump, the core, its geometry, the recipe and its id.
fn report_head(core: &Core, ran: &Ran, recipe: Value) -> Result<Map<String, Value>, Failure> {
    let id = recipe_id(&recipe).map_err(Failure::Other)?;
    let fmt = retro::pixel_format_name(core.format());
    let mut missed: Vec<String> = ran.options.iter().filter(|(k, v)| core.option(k).as_ref() != Some(v)).map(|(k, _)| k.clone()).collect();
    missed.sort();
    let mut report = Map::new();
    report.insert("ok".into(), true.into());
    report.insert("system".into(), ran.system.id.into());
    report.insert("sha1".into(), ran.sha1.into());
    report.insert("name".into(), ran.name.into());
    report.insert("bytes".into(), ran.size.into());
    if let Some(Value::Object(s)) = &ran.start {
        let mut s = s.clone();
        s.insert("why".into(), ran.why.clone().into());
        report.insert("start".into(), Value::Object(s));
    }
    report.insert(
        "core".into(),
        json!({"name": core.name, "version": core.version, "pixel_format": fmt, "refused": core.refused(), "pins_missed": missed}),
    );
    let av = &ran.av;
    report.insert(
        "av".into(),
        json!({"width": av.width, "height": av.height, "max_width": av.max_width, "max_height": av.max_height, "aspect": float(av.aspect), "fps": float(av.fps)}),
    );
    report.insert("recipe".into(), recipe);
    report.insert("recipe_id".into(), id.into());
    Ok(report)
}

fn timeline_rows(samples: &[takes::Sample]) -> Value {
    samples.iter().map(|s| json!([s.frame, float(s.bg), float(s.detail), s.colours, float(s.diff)])).collect()
}

fn inputs_value(presses: &[pick::Press]) -> Value {
    presses.iter().map(pick::Press::to_value).collect()
}

/// Pick the takes by rule (pick.rs) and write them, and the rejects reported, as PNGs
/// (run.picked).
pub fn picked(
    job: &Job,
    core: Core,
    script: Option<&Script>,
    ran: Ran,
    total: u64,
    mut walker: Option<walk::Walker>,
    mut watch: Option<zx::Watch>,
) -> Result<Value, Failure> {
    let system = ran.system;
    let pairs = pick::pokes(system, core.has_devices());
    let screens = match &job.screens {
        Some(p) => crate::verdicts::read_screens(p).map_err(Failure::io)?,
        None => Vec::new(),
    };
    let here = std::env::current_dir().map_err(Failure::io)?;
    let mut session = pick::Session::new(Timed { core, emu: 0.0 }, ran.av.fps, system, Some(pairs), retro::Spill::new(here));
    // A computer's dump may open on a crack intro (probe.rs).
    let first = !["c64", "zx", "dos"].contains(&system.id);
    let (result, lines, width, policy, inputs) = match (walker.as_mut(), script) {
        (Some(w), _) => {
            // What it started with (Walk.boot), then what it presses as it goes.
            let line =
                pick::Line::with_pressed("walk", held(&w.inputs.iter().map(|p| (p.frame, p.buttons.clone(), p.hold)).collect::<Vec<_>>()));
            let (result, lines, width) = pick::walked(&mut session, line, total, Some(&mut *w), &[], first, &screens, watch.as_mut())?;
            let inputs = w.inputs.clone();
            (result, lines, width, "walk", inputs)
        }
        (None, Some(s)) => {
            let presses: Vec<pick::Press> = s.inputs.iter().map(|(f, b, h)| pick::Press::new(*f, b, *h)).collect();
            let line = pick::Line::with_pressed("script", held(&s.inputs));
            let (result, lines, width) = pick::walked(&mut session, line, total, None, &presses, first, &screens, watch.as_mut())?;
            (result, lines, width, "script", presses)
        }
        (None, None) => {
            let (result, lines) = pick::pad(&mut session, total, &screens)?;
            let inputs = lines.iter().find(|l| l.name == "played").map_or(Vec::new(), pick::Line::inputs);
            (result, lines, None, "play", inputs)
        }
    };
    if !system.boot_state && lines.iter().all(|l| l.samples.is_empty()) {
        let reader = (system.font == "dos").then_some(walk::Reader::Dos);
        let text = pick::screen_text(&session.core.core, reader);
        session.core.core.close();
        return Err(never_ran(text));
    }
    std::fs::create_dir_all(&job.out).map_err(Failure::io)?;
    let credit = pixels::credit(system.id, ran.sha1);
    let mut colours = pixels::ColourSet::default();
    let (mut written, mut report_takes, mut report_rejects) = (Vec::new(), Vec::new(), Vec::new());
    for (kept, t) in result.takes.iter().map(|t| (true, t)).chain(result.rejects.iter().map(|t| (false, t))) {
        let r = &session.pixels[&(t.line.clone(), t.frame)];
        let take = t.id().to_string();
        let data = pixels::png(r.width, r.height, &r.pixels, Some(&credit)).map_err(|e| Failure::Other(format!("ValueError: {e}")))?;
        std::fs::write(job.out.join(format!("{take}.png")), &data).map_err(Failure::io)?;
        let mut row = Map::new();
        row.insert("kind".into(), t.kind.into());
        row.insert("frame".into(), t.frame.into());
        row.insert("line".into(), t.line.clone().into());
        row.insert("take".into(), take.clone().into());
        let mut w = row.clone();
        if kept {
            row.insert("rank".into(), t.rank.into());
        } else {
            row.insert("reason".into(), t.reason().into());
            row.insert("reasons".into(), t.reasons.clone().into());
        }
        if let Some(h) = &t.how {
            row.insert("how".into(), h.clone().into());
        }
        if let Some(s) = t.source {
            row.insert("source".into(), s.into());
        }
        if let Some(s) = t.score {
            row.insert("score".into(), float(s));
        }
        if let Some(m) = t.moving {
            row.insert("moving".into(), m.into());
        }
        if let Some(p) = &t.parts {
            row.insert("parts".into(), Value::Object(p.clone()));
        }
        let facts: Map<String, Value> = t
            .facts
            .iter()
            .filter(|(k, _)| !["take", "width", "height"].contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        row.insert("facts".into(), Value::Object(facts));
        w.insert("width".into(), r.width.into());
        w.insert("height".into(), r.height.into());
        w.insert("colours".into(), colours.count(&r.pixels).into());
        w.insert("bytes".into(), data.len().into());
        w.insert("file".into(), format!("{take}.png").into());
        w.insert("repeats".into(), r.repeats.into());
        if kept {
            w.insert("rank".into(), t.rank.into());
        } else {
            w.insert("reason".into(), t.reason().into());
        }
        written.push(Value::Object(w));
        if kept { &mut report_takes } else { &mut report_rejects }.push(Value::Object(row));
    }
    let mut picks = Map::new();
    for kind in ["title", "snap"] {
        let best = report_takes.iter().find(|t| t["kind"] == kind).map_or(Value::Null, |b| {
            Value::Object(
                b.as_object()
                    .expect("a row")
                    .iter()
                    .filter(|(k, _)| !["kind", "facts", "rank"].contains(&k.as_str()))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            )
        });
        picks.insert(kind.into(), best);
    }
    let found = result.title.as_ref().map_or(Value::Null, |t| json!({"line": result.title_line, "frame": t.frame, "how": t.how}));
    picks.insert("found".into(), found);
    picks.insert("candidates".into(), result.candidates.into());
    picks.insert("ranked".into(), result.ranked.clone().into());
    picks.insert("poked".into(), result.poked.clone().into());
    picks.insert("logo_cells".into(), result.logo_cells.into());
    if let Some((frame, answers)) = result.landing {
        picks.insert("landing".into(), json!({"frame": frame, "answers": answers}));
    }

    if let Some(w) = &watch {
        // the tape's loading screens, and the frame that showed one
        picks.insert("loading".into(), json!({"screens": w.count(), "frame": w.found}));
    }

    let last = lines.iter().map(|l| l.at).max().unwrap_or(0);
    let recipe = recipe_of(job, &session.core.core, &ran, policy, last, Some(inputs_value(&inputs)))?;
    // Every other line's presses from power-on, so a take on it can be made again (take_recipe).
    let own = if walker.is_some() {
        "walk"
    } else if script.is_some() {
        "script"
    } else {
        "played"
    };
    let others = object(lines.iter().filter(|l| l.name != own).map(|l| (l.name.clone(), inputs_value(&l.inputs()))));
    let main = lines.iter().find(|l| !pick::TITLE_LINES.contains(&l.name.as_str())).expect("a main line");
    let mut timeline =
        json!({"every": SAMPLE, "fields": ["frame", "bg", "detail", "colours", "diff"], "samples": timeline_rows(&main.samples)});
    if let Some(p) = lines.iter().find(|l| l.name == "played") {
        timeline["played"] = json!({"from": p.start, "samples": timeline_rows(&p.samples)});
    }
    if let Some(path) = &job.timeline {
        let fixture = pick::fixture(&session, &lines, &result, policy, &inputs, first, width);
        std::fs::write(path, dumps(&fixture, None) + "\n").map_err(Failure::io)?;
    }
    let repeats = if written.is_empty() {
        Value::Null
    } else {
        written.iter().filter(|w| w.get("rank").is_some()).all(|w| w["repeats"] == true).into()
    };
    let states = json!({"bytes": main.states.values().next().map_or(0, retro::State::len), "repeats": repeats});
    let mut report = report_head(&session.core.core, &ran, recipe)?;
    let emu = emulation(session.core.emu);
    session.core.core.close();
    report.insert("lines".into(), others);
    report.insert("timeline".into(), timeline);
    report.insert("picks".into(), Value::Object(picks));
    report.insert("takes".into(), report_takes.into());
    report.insert("rejects".into(), report_rejects.into());
    report.insert("frames".into(), written.into());
    report.insert("state".into(), states);
    if let Some(w) = &walker {
        report.insert("walk".into(), w.report());
    }
    report.insert("cpu".into(), json!({"total": float(round(retro::sys::process_cpu() - ran.cpu0, 3)), "emulation": float(round(emu, 3))}));
    report.insert("peak_mb".into(), float(round(retro::sys::peak_kb() as f64 / 1024.0, 1)));
    Ok(Value::Object(report))
}

/// Restore the state saved after frame `check_at` and run STATE_CHECK frames on, holding
/// what the run held on each of them: the take id of the frame it reaches, which must be
/// the run's own at check_at + STATE_CHECK.
pub fn state_repeats<M: pick::Machine>(
    core: &mut M,
    state: &[u8],
    pressed: &BTreeMap<u64, BTreeSet<String>>,
    check_at: u64,
) -> Result<String, Failure> {
    core.restore(state)?;
    let none = BTreeSet::new();
    for f in check_at + 1..=check_at + STATE_CHECK {
        let keys = pressed.get(&f).unwrap_or(&none);
        let ran = if f == check_at + STATE_CHECK { core.run(1, keys) } else { core.pass(1, keys) };
        ran?;
    }
    let got = core.with_frame(|fr| pixels::to_rgb(fr, 1).map(|px| pixels::take_id(fr.width, fr.height, &px)));
    match got {
        Some(Ok(id)) => Ok(id),
        Some(Err(e)) => Err(Failure::Other(format!("ValueError: {e}"))),
        None => Err(Failure::Other("AttributeError: 'NoneType' object has no attribute 'width'".into())),
    }
}

// -- the parent -------------------------------------------------------------------------

/// How a child ended by a signal is reported.
fn fatal(signal: i32) -> &'static str {
    match signal {
        libc_signals::SIGSEGV | libc_signals::SIGBUS | libc_signals::SIGILL | libc_signals::SIGFPE | libc_signals::SIGABRT => "crashed",
        libc_signals::SIGXCPU => "cpu limit",
        _ => "killed",
    }
}

mod libc_signals {
    pub const SIGILL: i32 = 4;
    pub const SIGABRT: i32 = 6;
    pub const SIGBUS: i32 = 7;
    pub const SIGFPE: i32 = 8;
    pub const SIGKILL: i32 = 9;
    pub const SIGSEGV: i32 = 11;
    pub const SIGXCPU: i32 = 24;
}

fn signal_name(s: i32) -> String {
    let names = [
        (1, "SIGHUP"),
        (2, "SIGINT"),
        (3, "SIGQUIT"),
        (4, "SIGILL"),
        (5, "SIGTRAP"),
        (6, "SIGABRT"),
        (7, "SIGBUS"),
        (8, "SIGFPE"),
        (9, "SIGKILL"),
        (10, "SIGUSR1"),
        (11, "SIGSEGV"),
        (12, "SIGUSR2"),
        (13, "SIGPIPE"),
        (14, "SIGALRM"),
        (15, "SIGTERM"),
        (24, "SIGXCPU"),
        (25, "SIGXFSZ"),
        (31, "SIGSYS"),
    ];
    names.iter().find(|(n, _)| *n == s).map_or(s.to_string(), |(_, name)| name.to_string())
}

fn failed(error: &str, detail: String, stderr: &[u8], start: Instant) -> Value {
    let text = String::from_utf8_lossy(stderr);
    let chars: Vec<char> = text.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(2000)..].iter().collect();
    json!({"ok": false, "error": error, "detail": detail, "stderr": tail, "wall": float(round(start.elapsed().as_secs_f64(), 3))})
}

pub(crate) fn temp_dir(prefix: &str) -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir();
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    for i in 0..100u128 {
        let p = base.join(format!("{prefix}{}-{:x}", std::process::id(), (seed + i * 7919) & 0xFFFF_FFFF));
        match std::fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no temporary folder"))
}

static CHILD: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Start children from this build of `picture-disc` and not from the running program: the
/// tests supervise a child from a program of their own.
pub fn children_run(binary: &Path) {
    let _ = CHILD.set(binary.to_path_buf());
}

/// Run a child in a fresh temporary folder, kill it at `wall_seconds`, and turn however
/// it ended into a report. The folder is removed whatever happens. With `started`, the
/// child gets a session of its own, so a Ctrl-C at the terminal reaches only the caller (a
/// batch kills its children itself), and `started(pid)` is called once it runs. The child
/// dies with the thread that started it (PR_SET_PDEATHSIG), which waits for it here.
pub fn supervise(job: &Job, wall_seconds: f64, started: Started) -> Value {
    let start = Instant::now();
    let tmp = match temp_dir("picture-disc-") {
        Ok(t) => t,
        Err(e) => return failed("core", format!("no temporary folder: {e}"), b"", start),
    };
    let report = (|| {
        // This very binary, though a build may have replaced its file since it started.
        let exe = CHILD.get().map_or(Path::new("/proc/self/exe"), PathBuf::as_path);
        let mut cmd = Command::new(exe);
        cmd.arg0("picture-disc").arg("child").current_dir(&tmp).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if started.is_some() {
            retro::sys::own_session(&mut cmd);
        }
        let mut child = cmd.spawn().map_err(|e| failed("core", format!("can't start the child: {e}"), b"", start))?;
        let pid = child.id() as i32;
        if let Some(f) = started {
            f(pid);
        }
        let job_text = serde_json::to_string(job).expect("a job is JSON");
        let mut stdin = child.stdin.take().expect("piped");
        let mut stdout = child.stdout.take().expect("piped");
        let mut stderr = child.stderr.take().expect("piped");
        let feeder = std::thread::spawn(move || {
            let _ = stdin.write_all(job_text.as_bytes());
        });
        let out_reader = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = stdout.read_to_end(&mut b);
            b
        });
        let err_reader = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = stderr.read_to_end(&mut b);
            b
        });
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(child.wait());
        });
        let status = match rx.recv_timeout(Duration::from_secs_f64(wall_seconds)) {
            Ok(s) => s,
            Err(_) => {
                retro::sys::kill(pid, libc_signals::SIGKILL);
                let _ = rx.recv();
                let err = err_reader.join().unwrap_or_default();
                return Err(failed("timed out", format!("no report after {} s", py_g(wall_seconds)), &err, start));
            }
        };
        let _ = feeder.join();
        let out = out_reader.join().unwrap_or_default();
        let err = err_reader.join().unwrap_or_default();
        let status = status.map_err(|e| failed("core", e.to_string(), &err, start))?;
        if let Some(sig) = std::os::unix::process::ExitStatusExt::signal(&status) {
            return Err(failed(fatal(sig), format!("child ended by {}", signal_name(sig)), &err, start));
        }
        let code = status.code().unwrap_or(0);
        let report: Value =
            serde_json::from_slice(&out).map_err(|_| failed("bad report", format!("exit {code}, no JSON on stdout"), &err, start))?;
        if !report.as_object().is_some_and(|o| o.contains_key("ok")) {
            return Err(failed("bad report", "the report has no ok".into(), &err, start));
        }
        Ok(report)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    match report {
        Ok(mut r) => {
            r["wall"] = float(round(start.elapsed().as_secs_f64(), 3));
            r
        }
        Err(r) => r,
    }
}

/// Python's `{x:g}`.
pub(crate) fn py_g(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e16 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

/// Handed a child's pid once it runs (supervise).
pub type Started<'a> = Option<&'a (dyn Fn(i32) + Sync)>;

/// Run one dump in a child process and return its report (run.capture). `started`, when
/// given, is handed the child's pid (supervise). A walk or a script picking takes on a
/// system whose states don't hold what a run from power-on does (System.twice: the C64)
/// is run again from power-on in a fresh process (`again`).
#[allow(clippy::too_many_arguments)]
pub fn capture(
    core: &Path,
    rom: &Path,
    out: &Path,
    system: Option<&str>,
    seconds: f64,
    at: &[i64],
    script: Option<&Script>,
    walk: bool,
    programs: Option<&Path>,
    screens: Option<&Path>,
    started: Started,
) -> Value {
    let abs = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()));
    let job = Job {
        core: abs(core),
        rom: abs(rom),
        out: std::path::absolute(out).unwrap_or_else(|_| out.to_path_buf()),
        system: system.map(String::from),
        seconds,
        at: at.to_vec(),
        script: script.cloned(),
        memory_mb: MEMORY_MB,
        cpu_seconds: CPU_SECONDS,
        programs: programs.map(abs),
        parent: Some(retro::sys::pid()),
        timeline: None,
        screens: screens.map(abs),
        walk,
        purity: None,
    };
    let report = supervise(&job, WALL_SECONDS, started);
    twice(report, &job, started)
}

/// A capture's report, its walk or script run again from power-on when its system wants
/// that (System.twice) and the job picked takes (`again`).
pub fn twice(report: Value, job: &Job, started: Started) -> Value {
    let (core, rom, system, programs) = (&job.core, &job.rom, job.system.as_deref(), job.programs.as_deref());
    let twice = report["system"].as_str().and_then(crate::systems::get).is_some_and(|s| s.twice);
    if !job.at.is_empty() || !(job.walk || job.script.is_some()) || report["ok"] != true || !twice {
        return report;
    }
    again(report, &|script: &Script, seconds: f64, frames: &[i64]| {
        let tmp = match temp_dir("picture-disc-again-") {
            Ok(t) => t,
            Err(e) => return json!({"ok": false, "error": "core", "detail": format!("no temporary folder: {e}")}),
        };
        let r = capture(core, rom, &tmp.join("frames"), system, seconds, frames, Some(script), false, programs, None, started);
        let _ = std::fs::remove_dir_all(&tmp);
        r
    })
}

/// A capture's walk or script run again from power-on in a fresh process, to see that its
/// recipe gives its takes (run.again; System.twice: VICE's states don't hold the random
/// numbers it times keys by). `replay(script, seconds, frames)` runs the recipe's options and
/// inputs as a script with the frames named. A kept take the second run gives otherwise
/// stays, its facts marked `drifts`, and its recipe `may_drift`. `again` in the report says
/// how many agreed; the second run's CPU and wall time are added to the capture's.
pub fn again(mut first: Value, replay: &dyn Fn(&Script, f64, &[i64]) -> Value) -> Value {
    let kept: Vec<Value> = first["takes"].as_array().cloned().unwrap_or_default();
    if first["ok"] != true || kept.is_empty() {
        return first;
    }
    let recipe = first["recipe"].clone();
    let frames: Vec<i64> = kept.iter().filter_map(|t| t["frame"].as_i64()).collect::<BTreeSet<_>>().into_iter().collect();
    let text = json!({"options": recipe["options"], "inputs": recipe.get("inputs").cloned().unwrap_or(json!([])), "note": "the recipe again, to check its takes"});
    let fps = first["av"]["fps"].as_f64().unwrap_or(1.0);
    let second = match read_script(&text) {
        Ok(script) => replay(&script, *frames.last().expect("a take") as f64 / fps + 1.0, &frames),
        Err(e) => json!({"ok": false, "error": "core", "detail": format!("ValueError: {e}")}),
    };
    let total = first["cpu"]["total"].as_f64().unwrap_or(0.0) + second["cpu"]["total"].as_f64().unwrap_or(0.0);
    first["cpu"]["total"] = float(round(total, 3));
    if let (Some(a), Some(b)) = (first["cpu"]["emulation"].as_f64(), second["cpu"]["emulation"].as_f64()) {
        first["cpu"]["emulation"] = float(round(a + b, 3));
    }
    let wall = first["wall"].as_f64().unwrap_or(0.0) + second["wall"].as_f64().unwrap_or(0.0);
    first["wall"] = float(round(wall, 3));
    if second["ok"] != true {
        first["again"] = json!({"ok": false, "error": second.get("error").cloned().unwrap_or(Value::Null), "detail": second.get("detail").cloned().unwrap_or(Value::Null)});
        return first;
    }
    let got: BTreeMap<i64, Value> = second["frames"]
        .as_array()
        .map_or(BTreeMap::new(), |a| a.iter().filter_map(|f| Some((f["frame"].as_i64()?, f["take"].clone()))).collect());
    let drifted: BTreeSet<String> = kept
        .iter()
        .filter(|t| got.get(&t["frame"].as_i64().unwrap_or(-1)) != Some(&t["take"]))
        .filter_map(|t| t["take"].as_str().map(String::from))
        .collect();
    let drifts = |t: &Value| t["take"].as_str().is_some_and(|id| drifted.contains(id));
    if let Some(takes) = first["takes"].as_array_mut() {
        for t in takes.iter_mut() {
            if drifts(t) {
                t["facts"]["drifts"] = true.into();
            }
        }
    }
    if let Some(rows) = first["frames"].as_array_mut() {
        for f in rows.iter_mut() {
            if f.get("rank").is_some() && drifts(f) {
                f["drifts"] = true.into();
            }
        }
    }
    let agree = kept.iter().filter(|t| !drifts(t)).count();
    first["again"] = json!({"ok": true, "frames": frames.len(), "agree": agree, "takes": kept.len()});
    if !drifted.is_empty() {
        first["recipe"]["may_drift"] = true.into();
        if let Ok(id) = recipe_id(&first["recipe"]) {
            first["recipe_id"] = id.into();
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems;

    #[test]
    fn scripts() {
        let s =
            read_script(&json!({"options": {"b": "2", "a": "1"}, "inputs": [[10, "start", 5], [20, "k:s+2:b", 1]], "note": "hi"})).unwrap();
        assert_eq!(s.inputs.len(), 2);
        assert_eq!(s.to_value(), json!({"options": {"a": "1", "b": "2"}, "inputs": [[10, "start", 5], [20, "k:s+2:b", 1]], "note": "hi"}));
        assert!(read_script(&json!({"inputs": [[0, "a", 1]]})).is_err());
        assert!(read_script(&json!({"inputs": [[1, "q", 1]]})).unwrap_err().starts_with("no such button 'q'"));
        assert!(read_script(&json!({"extra": 1})).is_err());
        let h = held(&s.inputs);
        assert_eq!(h[&10], BTreeSet::from(["start".to_string()]));
        assert_eq!(h[&20].len(), 2);
        assert!(!h.contains_key(&15));
        // Keys, pad 2, a disk swap, and the joystick a DOS game may ask for (test_walk.py).
        let s = read_script(&json!({"joystick": true, "inputs": [[10, "m:x4+m:click", 6], [20, "2:b+k:return", 6], [5000, "d:2", 25]]}));
        assert_eq!(s.as_ref().map(|s| (s.joystick, s.inputs[2].clone())), Ok((true, (5000, "d:2".to_string(), 25))));
        assert!(read_script(&json!({"joystick": "yes"})).is_err());
        assert!(read_script(&json!({"inputs": [[10, "k:nope", 6]]})).is_err());
    }

    #[test]
    fn recipe_ids() {
        // run.recipe_id({"runner": 1, "core": "gambatte", "inputs": [[1, "a", 2]], "options": {"z": "é"}})
        let r = json!({"runner": 1, "core": "gambatte", "inputs": [[1, "a", 2]], "options": {"z": "é"}});
        assert_eq!(recipe_id(&r).unwrap(), {
            let canon = "{\"core\":\"gambatte\",\"inputs\":[[1,\"a\",2]],\"options\":{\"z\":\"é\"},\"runner\":1}";
            hex(&Sha256::digest(canon.as_bytes()))[..12].to_string()
        });
    }

    #[test]
    fn a_game_that_never_ran() {
        // test_dos.py's test_errors: what the screen said last, DOS's prompt aside
        let png = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/dos-prompt.png");
        let (w, h, px) = crate::dev::read_png(&std::fs::read(png).unwrap()).unwrap();
        let r = never_ran(crate::dos::text(&px, w, h)).report();
        assert_eq!(r["error"], "never ran");
        assert!(r["detail"].as_str().unwrap().contains("the screen said: Load error: no DPMI"), "{r}");
        assert_eq!(
            never_ran(String::new()).report(),
            json!({"ok": false, "error": "never ran", "detail": "the game never ran long enough to save a state"})
        );
        let r = Failure::Launch("2 programs".into(), vec!["A.EXE".into(), "B.EXE".into()]).report();
        assert_eq!((&r["error"], &r["programs"]), (&json!("launch"), &json!(["A.EXE", "B.EXE"])));
    }

    #[test]
    fn days() {
        assert_eq!(timegm("1990-01-01"), Some(631_152_000));
        assert_eq!(timegm("1970-01-01"), Some(0));
        assert_eq!(timegm("2000-03-01"), Some(951_868_800));
    }

    #[test]
    fn names_the_core_sees() {
        let zx = systems::get("zx").unwrap();
        assert_eq!(content_name(zx, "Snake (128K).TZX"), "game.tzx");
        assert_eq!(content_name(systems::get("dos").unwrap(), "x.zip"), "game.dosz");
        assert_eq!(content_name(systems::get("nes").unwrap(), "x.nes"), "x.nes");
        let w = object(wiring(zx, "a.tap", None, false, false, None));
        assert_eq!(w["pads"], json!([1]));
        assert_eq!(w["wiring"]["down"], json!(["k:a", "k:s"]));
        assert_eq!(w["content_name"], json!("game.tap"));
    }
}
