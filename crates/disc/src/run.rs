//! One dump, one core, one child process.
//!
//! The caller never loads a core itself: `capture` starts `picture-disc child` for each dump,
//! hands it its job as JSON on stdin and reads the JSON report it prints. The child drops to
//! idle priority, caps its own memory and CPU, runs the game headless in a fresh temporary
//! folder, writes the frames it was asked for as PNGs and prints the report. A core that
//! crashes, hangs or runs out of memory costs that one dump: the parent records why and goes on.
//!
//! With no frames named (`--at`), the child picks up to two titles and four gameplay takes by
//! rule (pick.rs: the Start probe, 45 seconds of the pad policy, candidates that must answer the
//! pad, the variety rule, the rule rejects) and writes them, and the best of the takes the rules
//! turned down, each with its reason; with frames named, it runs to them and writes them as they
//! are. A script (`--script`) is the hand-written policy for a game the rules can't yet play:
//! core options to pin, and which buttons to hold from which frame. It goes into the recipe
//! whole, so the same frames can be made again. A walk (`--walk`, walk.rs) presses keys by what
//! the screen does instead, and its recipe records the presses it made as a script's inputs.
//!
//! On a system whose states don't hold everything (System.twice: the C64, on a core built
//! without the patch that makes them whole, cores::whole_states), a walk or a script is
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
use crate::systems::{self, System};
use crate::takes;
use crate::walk;
use crate::zx;
use retro::{Core, CoreError, Setup};

mod bios;
mod cart;
mod parent;
mod sam;
mod script;
mod town;
use bios::bios_value;
pub use bios::{bios_dirs, copy_bios, resolve_bios};
use cart::{cart_of, missing_path, read_cart, CART_AND_DISK};
pub use parent::{again, capture, children_run, supervise, twice, Started};
pub(crate) use parent::{py_g, temp_dir};
pub use script::{read_script, read_script_file, Cd, Script};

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

/// The CPU and wall seconds a child may take to run `seconds` of a machine's time: the limits
/// above for up to two minutes, and as many more as it is longer. With 120 for every length half
/// the C64 library's second walks on a true 1541 (240 s) died on the server, most likely of it.
pub fn limits(seconds: f64) -> (u64, f64) {
    let more = (seconds - CPU_SECONDS as f64).max(0.0).ceil();
    (CPU_SECONDS + more as u64, WALL_SECONDS + more)
}
/// Seconds more of the machine's time a search for play may run (System.search): 150,000 frames at
/// the 0.5 ms the slowest Game Boy Color games take, with room for a busy machine.
pub const SEARCH_SECONDS: f64 = 165.0;
/// ... and on DOS, whose frames cost 4 ms and up to 10: with 165 five games of 192 ran out of time
/// and lost the title their walk had found (2026-12-20).
pub const DOS_SEARCH_SECONDS: f64 = 330.0;
/// Frames run twice from one state to check restores repeat.
pub const STATE_CHECK: u64 = 60;
/// What a report's `host` says.
pub const HOST: &str = concat!("rust ", env!("CARGO_PKG_VERSION"));

/// The key an MSX disk's name says to hold while it boots (TOSEC's "Hold Control During
/// Boot": with the second drive off, the game has the memory it needs).
fn boot_hold(system: &System, name: &str) -> Option<&'static str> {
    if !system.id.starts_with("msx") {
        return None;
    }
    let name = name.to_ascii_lowercase();
    [("hold control during boot", "k:ctrl"), ("hold left shift during boot", "k:shift")]
        .into_iter()
        .find(|(said, _)| name.contains(said))
        .map(|(_, key)| key)
}

fn only_holds_boot(s: &Script) -> bool {
    s.options.contains_key(retro::BOOT_HOLD) && s.inputs.is_empty() && s.title.is_none() && s.snaps.is_none() && !s.beside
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

/// The recipe that makes a take: run from power-on with its presses, the
/// take is its frame `frame`. A take whose line pressed what the capture's main line did up
/// to its frame gets the capture's recipe; any other the same recipe with its own line's
/// presses (`lines` in the report). None when its line's presses aren't known: a report from
/// before `lines` was kept, for a take on the line Start led to.
pub fn take_recipe(report: &Value, take: &Value) -> Option<Value> {
    // A take made by another run than the report's (a formula, a search, a hand script merged in)
    // carries the recipe of that run itself.
    if let Some(own) = take.get("recipe").filter(|r| r.as_object().is_some_and(|o| !o.is_empty())) {
        return Some(own.clone());
    }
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

/// What a recipe says beyond the core's options about how the game was run, for the systems that
/// need it: the ports the pad answers on, the keys held with its buttons, the name the core saw,
/// what a DOS game started, the day its clock was pinned to (`clock`, when the core took the
/// pin), the joystick or other controller `plugged` into port 1 and the sha1s of a game's disks, when it has several
/// (library::read_disks). Nothing for the others, so their recipes keep their ids.
pub fn wiring(
    system: &System,
    name: &str,
    start: Option<&Value>,
    clock: bool,
    plugged: Option<u32>,
    disks: Option<&[Dump]>,
    controls: Option<&str>,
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
    if let Some(device) = plugged {
        match system.plugs.iter().find(|p| p.1 == device) {
            Some((name, _)) => out.push(("plug".into(), (*name).into())),
            None => out.push(("joystick".into(), true.into())),
        }
    }
    if system.pads != [0] {
        out.push(("pads".into(), system.pads.iter().map(|&p| Value::from(p)).collect()));
    }
    let scheme = controls.and_then(|c| systems::controls(system.id, c));
    if let Some(s) = scheme {
        out.push(("controls".into(), s.name.into()));
    }
    let held_keys = scheme.map(|s| s.wiring).filter(|w| !w.is_empty()).unwrap_or(system.wiring);
    if !held_keys.is_empty() {
        let mut w: Vec<_> = held_keys.to_vec();
        w.sort();
        out.push(("wiring".into(), object(w.into_iter().map(|(b, keys)| (b, keys.iter().map(|&k| Value::from(k)).collect())))));
    }
    if system.plain_name {
        out.push(("content_name".into(), content_name(system, name).into()));
    }
    out
}

/// Write a game's disks into the temporary folder, each under the name the core is told it has
/// (content_name; a second disk of the same name gets its place in front), and an .m3u naming
/// them in order, the first disk's name with .m3u: the core loads them all from it and swaps
/// between them (the core's disk control). CoreError for a core that takes its games from
/// memory, which can't be handed several.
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
    /// Where to write what the pickers read and were told (a test fixture, pick.rs).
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
    /// Run the script's presses to this frame and say what the rules read of it as a title,
    /// nothing else (intros.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<u64>,
    /// Load it and play it by commands at this folder's socket, nothing else (dev/play.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play: Option<PathBuf>,
    /// Play further from a known gameplay frame to gather more takes (more.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<crate::more::Ask>,
    /// Press through from power-on by this way, then play on where the screen answers
    /// (pick/advance.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advance: Option<String>,
}

/// Why a child's capture failed, as `_classify` sorts it.
#[derive(Debug)]
pub enum Failure {
    Core(CoreError),
    Unreadable(String),
    Launch(String, Vec<String>),
    /// A system without a state from power-on (System.boot_state) whose game never got far
    /// enough for one: what it says, and what the screen said.
    NeverRan(String, String),
    /// Anything else: "core", with the type's name in front.
    Other(String),
}

impl Failure {
    pub(crate) fn io(e: std::io::Error) -> Failure {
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

/// A system without a state from power-on (System.boot_state) whose game never got far enough
/// for one: DOS Box Pure saves states only while a program runs, so a game that stops at once
/// (no DPMI host, the wrong machine) leaves nothing to pick from. What the screen said is kept,
/// when the system reads its own font.
fn never_ran(text: String) -> Failure {
    static PROMPT: std::sync::LazyLock<fancy_regex::Regex> =
        std::sync::LazyLock::new(|| fancy_regex::Regex::new(r"[A-Z]:\\[^>]*>\S*$").expect("the prompt's pattern"));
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

/// `picture-disc child`: read the job, cap this process, run it, print the report.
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
    let profile = job.as_ref().is_ok_and(|j| j.purity.as_ref().is_some_and(|a| a.profile));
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
    // Only once the core has shut down (Core::close): DOSBox Pure's destructors wait for ever
    // on a thread still in a game.
    if profile && code == 0 {
        retro::sys::exit_written(code)
    }
    retro::sys::exit_now(code)
}

fn read_keys(path: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(path)
        .map(|t| t.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect())
        .unwrap_or_default()
}

/// Run a job with frames named: run to each and write it as it is.
pub fn boot(job: &Job) -> Result<Value, Failure> {
    let cpu0 = retro::sys::process_cpu();
    let mut dump = library::read(&job.rom, job.system.as_deref()).map_err(|e| Failure::Unreadable(e.detail))?;
    let Some(system) = dump.system else { return Err(Failure::Unreadable("no system for this file; name one".into())) };
    let mut hashes = std::iter::once(&dump.sha1).chain(dump.disks.iter().flatten().map(|d| &d.sha1));
    if hashes.any(|h| crate::exclude::built_in(h)) {
        return Err(Failure::Other("excluded: this dump is on Picture Disc's excluded list".into()));
    }
    // Tapes have no drive to swap them in: they're played one after another, as one.
    let joined = match &dump.disks {
        Some(d) if system.tapes => Some(library::joined_tape(d).map_err(Failure::Unreadable)?),
        _ => None,
    };
    if let Some(data) = joined {
        dump.data = data;
    }
    let script = job.script.clone();
    let scheme = match script.as_ref().and_then(|s| s.controls.as_deref()) {
        None => None,
        Some(name) => match systems::controls(system.id, name) {
            Some(s) => Some(s),
            None => return Err(Failure::Other(format!("ValueError: no {name} controls on {}", system.name))),
        },
    };
    let mut pressed = held(script.as_ref().map_or(&[][..], |s| &s.inputs));
    let mut launched = BTreeMap::new();
    let mut start: Option<Value> = None;
    let mut why = String::new();
    let mut zipped = None;
    if let Some(files) = &dump.files {
        let named = job.programs.as_deref().map(read_keys).unwrap_or_default();
        let dpmi = dos::dpmi_host(job.core.parent().unwrap_or(Path::new(".")));
        let told = script.clone().unwrap_or_default();
        let (z, s) = dos::launch(files, &dump.name, &told, dpmi.as_deref(), &named).map_err(|e| match e {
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
    let mut again = false;
    if job.walk {
        let has_inputs = script.as_ref().is_some_and(|s| !s.inputs.is_empty());
        let Some(r) = walk::walk_of(system.id).filter(|_| !has_inputs) else {
            return Err(Failure::Other("ValueError: a walk is for a system with moves, and its script only pins options".into()));
        };
        // Whether the script is a walk's retry (walk_again).
        let pinned = |p: &(String, String)| script.as_ref().is_some_and(|s| s.options.iter().any(|(k, v)| (k, v) == (&p.0, &p.1)));
        again = !r.retry.is_empty() && r.retry.iter().all(pinned);
        if let Some((pins, inputs)) = r.boot.and_then(|b| b(&dump.name, &dump.data, again)) {
            boot_pins = pins;
            started = inputs;
        }
        pressed = held(&started.iter().map(|p| (p.frame, p.buttons.clone(), p.hold)).collect::<Vec<_>>());
        rules = Some(r);
        if let (Some(s), Some(rules)) = (scheme, rules.as_mut()) {
            rules.prefer = s.menu;
        }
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
    for (k, v) in scheme.iter().flat_map(|s| s.options.iter()) {
        pin(&k.to_string(), &v.to_string());
    }
    for (k, v) in &boot_pins {
        pin(k, v);
    }
    if let Some(key) = boot_hold(system, &dump.name) {
        pin(&retro::BOOT_HOLD.to_string(), &key.to_string());
    }
    if let Some(s) = &script {
        for (k, v) in &s.options {
            pin(k, v);
        }
    }
    for (k, v) in boot_pins.iter().filter(|_| again) {
        pin(k, v);
    }
    let here = std::env::current_dir().map_err(Failure::io)?;
    let moment = if system.clock.is_empty() { None } else { timegm(system.clock) };
    if script.as_ref().is_some_and(|s| s.beside) && walk::walk_of(system.id).is_some() {
        return Err(Failure::Other(format!("ValueError: a script beside the rules is for a pad game, not {}", system.name)));
    }
    let joystick = script.as_ref().is_some_and(|s| s.joystick);
    if joystick && system.joystick == 0 {
        return Err(Failure::Other(format!("ValueError: a script's joystick is for DOS, not {}", system.name)));
    }
    let mut devices: BTreeMap<u32, u32> = if joystick { [(1, system.joystick)].into() } else { BTreeMap::new() };
    if let Some(plug) = script.as_ref().and_then(|s| s.plug.as_deref()) {
        let Some((_, device)) = system.plugs.iter().find(|p| p.0 == plug) else {
            return Err(Failure::Other(format!("ValueError: no {plug} to plug into {}", system.name)));
        };
        devices.insert(1, *device);
    }
    for (name, text) in system.files {
        std::fs::write(here.join(name), text).map_err(Failure::io)?;
    }
    let mut bios_hashes = resolve_bios(system, &here, &bios_dirs(&[]))?;
    cart::boot_rom(system, &dump.sha1, &here, &mut bios_hashes)?;
    town::base_cartridge(system, &options, &here, &mut bios_hashes)?;
    let setup = Setup {
        directory: here.clone(),
        options: options.iter().cloned().collect(),
        pads: system.pads.to_vec(),
        wiring: match scheme.filter(|s| !s.wiring.is_empty()) {
            Some(s) => s.wiring.iter().map(|(b, keys)| (b.to_string(), keys.iter().map(|k| k.to_string()).collect())).collect(),
            None => system.wiring_map(),
        },
        clock: moment,
        devices,
        hardware: system.hardware,
    };
    let mut core = Core::new(&job.core, setup)?;
    if system.memory_maps {
        core.keep_maps();
    }
    let mut name = content_name(system, &dump.name);
    let mut fullpath: Option<PathBuf> = None;
    if system.id == "samcoupe" {
        dump.data = sam::disk(&dump.data, &job.rom).ok_or_else(|| Failure::Other("ValueError: not a SAM disk image".into()))?;
        let added = !sam::has_dos(&dump.data);
        if added {
            bios_hashes.insert("samdos2.sbt".into(), copy_bios("samdos2.sbt", &["samdos2.sbt"], &here, &bios_dirs(&[]))?);
            let dos = std::fs::read(here.join("samdos2.sbt")).map_err(Failure::io)?;
            dump.data = sam::add_dos(&dump.data, &dos).ok_or_else(|| Failure::Other("ValueError: no room on the disk for a DOS".into()))?;
        }
        if let Some(with_auto) = sam::add_auto(&dump.data, added) {
            dump.data = with_auto;
        }
        name = Path::new(&name).with_extension("mgt").to_string_lossy().into_owned();
    }
    // In a folder below the core's own: VICE takes a path beginning with its save folder's
    // TEMP for a file of its own there, in either case, so Temple.d64 beside it crashed.
    let there = here.join("content");
    let as_file = core.need_fullpath || system.fullpath;
    if as_file && !system.disc && !system.folders {
        std::fs::create_dir_all(&there).map_err(Failure::io)?;
    }
    if system.folders {
        // The core finds the game by a file of its folder, and looks no deeper than it: one in a
        // folder below opens ScummVM's launcher.
        let mut files = crate::library::folder_files(&job.rom).map_err(Failure::io)?;
        files.sort_by_key(|f| f.parent() != Some(job.rom.as_path()));
        let first = files.into_iter().next();
        let file = first.ok_or_else(|| Failure::Other("ValueError: an empty game folder".into()))?;
        name = file.to_string_lossy().into_owned();
        fullpath = Some(file);
    } else if system.disc {
        name = job.rom.to_string_lossy().into_owned();
        fullpath = Some(job.rom.clone());
    } else if let Some(disks) = dump.disks.as_ref().filter(|_| !system.tapes) {
        let m3u = playlist(&there, system, disks, as_file)?;
        name = m3u.to_string_lossy().into_owned();
        fullpath = Some(m3u);
    } else if as_file {
        let p = there.join(&name);
        if let Some(z) = &zipped {
            let mut f = std::fs::File::create(&p).map_err(Failure::io)?;
            dos::write_dosz(z, &mut f).map_err(Failure::io)?;
        } else {
            std::fs::write(&p, &dump.data).map_err(Failure::io)?;
        }
        // An arcade set's disk images lie in a folder of its name beside it (arcade.rs), which
        // MAME looks for beside the set it loads.
        let disks = job.rom.with_extension("");
        if system.whole_zip && disks.is_dir() {
            let link = p.with_extension("");
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(std::fs::canonicalize(&disks).map_err(Failure::io)?, link).map_err(Failure::io)?;
        }
        fullpath = Some(p);
    } else if let Some(z) = &zipped {
        dump.data = dos::dosz(z).map_err(Failure::io)?;
    }
    let data_len = dump.data.len();
    if let (false, Some(disk)) = (system.command.is_empty(), &fullpath) {
        let cmd = there.join("start.cmd");
        let line = system.command.replace("{disk}", &disk.to_string_lossy());
        std::fs::write(&cmd, line).map_err(Failure::io)?;
        name = cmd.to_string_lossy().into_owned();
        fullpath = Some(cmd);
    }
    // A tape's loading screens, looked for as it loads when picking takes.
    let tape = if system.tapes && job.at.is_empty() { zx::loading_screens(&dump.name, &dump.data) } else { Vec::new() };
    match cart_of(system, &dump.sha1) {
        Some(cart) => {
            let rom = read_cart(&job.rom, cart)?;
            let (beside, disk) = (there.join("cart.z64"), fullpath.clone().ok_or_else(|| missing_path(system))?);
            std::fs::write(&beside, &rom).map_err(Failure::io)?;
            let data = std::mem::take(&mut dump.data);
            core.load_special(CART_AND_DISK, vec![(rom, &beside), (data, &disk)])?;
        }
        None => core.load(std::mem::take(&mut dump.data), &name, fullpath.as_deref())?,
    }
    let size = match (&fullpath, &zipped) {
        (Some(p), Some(_)) => std::fs::metadata(p).map_err(Failure::io)?.len() as usize,
        _ => data_len,
    };
    let av = core.av_info();
    core.revive = (system.revive * av.fps).round_ties_even() as u32;
    core.reload = system.reload;
    core.whole = system.twice && {
        let digest = crate::cores::sha256(&job.core).map_err(Failure::io)?;
        crate::cores::recipe_patches(&job.core, &digest).is_some_and(|p| crate::cores::whole_states(&crate::cores::pins(), &p))
    };
    core.clock_rate = av.fps;
    if let Some(ask) = &job.purity {
        return crate::purity::child(&mut core, &pressed, ask);
    }
    let mut walker = rules.map(|r| {
        let r = if joystick { r.plugged() } else { r };
        let sides = dump.disks.as_deref().filter(|_| !system.tapes).map_or(Vec::new(), walk::disk_sides);
        let mut w = walk::Walker::new(&r, av.fps, true, &started, &sides);
        w.slow = !r.retry.is_empty() && r.retry.iter().all(|(k, v)| options.iter().any(|(o, x)| o == k && x == v));
        w
    });
    let reader = walker.as_ref().and_then(|_| walk::walk_of(system.id)).and_then(|w| w.text);
    // A script's frames were counted at the rate of the game's own screen, which can be more than
    // the one it starts at (a CGA page's 60 a second, then a VGA's 70). Frames named with `at`
    // are run to as well: a formula's replay guesses its seconds, and a board can draw 40 a second.
    let asked = job.at.iter().copied().max().map_or(0, |f| f.max(0) as u64);
    let named = script.as_ref().and_then(Script::last).unwrap_or(0).max(asked);
    let total = (((job.seconds * av.fps).round_ties_even() as i64).max(1) as u64).max(named);
    // A system without save states runs straight to the frames its script names.
    let named_pictures = system.stateless && job.at.is_empty();
    if job.at.is_empty() && !system.stateless {
        let ran = Ran {
            system,
            sha1: &dump.sha1,
            name: &dump.name,
            disks: dump.disks.as_deref(),
            start,
            why,
            size,
            av,
            options,
            cpu0,
            bios: &bios_hashes,
            controls: scheme.map(|s| s.name),
        };
        let watch = (!tape.is_empty()).then(|| zx::Watch::new(&tape, total));
        return picked(job, core, script.as_ref(), ran, total, walker, watch);
    }
    let mut wanted: BTreeSet<u64> = job.at.iter().filter(|&&f| f >= 1 && f as u64 <= total).map(|&f| f as u64).collect();
    if named_pictures {
        let script = script.as_ref();
        wanted = script.iter().flat_map(|s| s.title.iter().chain(&s.snaps)).flatten().copied().collect();
        if wanted.is_empty() {
            return Err(Failure::Other(format!("ValueError: a {} game needs a script that names its pictures", system.name)));
        }
    } else if wanted.is_empty() {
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
    let mut state: Option<Vec<u8>> = None;
    let mut state_frame: Option<String> = None;
    let mut emu = 0.0;
    for f in 1..=total {
        let sample = f % SAMPLE == 0;
        let want = wanted.contains(&f);
        let check = f == check_at + STATE_CHECK;
        let read = sample || want || check;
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
        // the state check or a walker looking at the border reads it.
        let got = core.with_frame(|fr| -> Result<_, String> {
            let view = pixels::View::of(fr.width, fr.height, system.halve, system.inner);
            if sample {
                sampler.read(fr, view)?;
            }
            let px = if !(want || check || (wants_whole && !view.is_whole(fr.width, fr.height))) {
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
            Ok((fr.width, fr.height, fr.aspect, px, whole))
        });
        let Some(got) = got else { continue };
        let (w, h, aspect, px, whole) = got.map_err(|e| Failure::Other(format!("ValueError: {e}")))?;
        if sample {
            let m = sampler.measure(previous.as_ref(), system.cells, &mut spare);
            match &mut previous {
                Some(p) => std::mem::swap(p, &mut spare),
                None => previous = Some(std::mem::take(&mut spare)),
            }
            samples.push(json!([f, float(m.bg), float(m.detail), m.colours, float(m.diff)]));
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
        if want {
            let mut px = px.expect("whole");
            if system.greys {
                px = pixels::snap_greys(px, 8);
            }
            let (w, h, px) = if system.aspect { pixels::scale_aspect(w, h, px, aspect) } else { (w, h, px) };
            let take = pixels::take_id(w, h, &px);
            let data = pixels::png(w, h, &px, Some(&credit)).map_err(|e| Failure::Other(format!("ValueError: {e}")))?;
            std::fs::write(job.out.join(format!("{take}.png")), &data).map_err(Failure::io)?;
            let colours = sampler.colours(&px);
            written.push(json!({"frame": f, "take": take, "width": w, "height": h, "colours": colours, "bytes": data.len(), "file": format!("{take}.png")}));
        }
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
        ("bios".into(), bios_value(&bios_hashes)),
    ];
    recipe.extend(crate::cores::recipe_patches(&job.core, &core_sha256).map(|p| ("core_patches".into(), p)));
    recipe.extend(wiring(
        system,
        &dump.name,
        start.as_ref(),
        core.clock().is_some(),
        core.plugged(1),
        dump.disks.as_deref(),
        scheme.map(|s| s.name),
    ));
    recipe.extend(cart_of(system, &dump.sha1).map(|c| ("cart".to_string(), Value::from(c.1))));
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
    let mut report = Value::Object(report);
    if let Some(s) = script.as_ref().filter(|_| named_pictures) {
        straight_takes(&mut report, s);
    }
    Ok(report)
}

/// The takes of a straight run, from the frames a script names, in the shape a picking run's
/// report has them (title first, best first; a picture named twice is kept once).
fn straight_takes(report: &mut Value, script: &Script) {
    let rows = report["frames"].as_array().cloned().unwrap_or_default();
    let samples = report["timeline"]["samples"].as_array().cloned().unwrap_or_default();
    let (mut takes, mut frames, mut seen) = (Vec::new(), Vec::new(), BTreeSet::new());
    for (kind, named) in [("title", &script.title), ("snap", &script.snaps)] {
        let mut rank = 0;
        for &frame in named.iter().flatten() {
            let Some(row) = rows.iter().find(|r| r["frame"].as_u64() == Some(frame)) else { continue };
            let Some(take) = row["take"].as_str() else { continue };
            if !seen.insert(take.to_string()) {
                continue;
            }
            rank += 1;
            let facts = samples
                .iter()
                .find(|s| s[0].as_u64() == Some(frame))
                .map_or(json!({}), |s| json!({"bg": s[1], "detail": s[2], "colours": s[3], "diff": s[4]}));
            takes.push(json!({"kind": kind, "frame": frame, "line": "script", "take": take, "rank": rank, "how": pick::hand::BY_HAND, "facts": facts}));
            let mut row = row.clone();
            row["kind"] = kind.into();
            row["line"] = "script".into();
            row["rank"] = rank.into();
            frames.push(row);
        }
    }
    let best = |kind: &str| takes.iter().find(|t| t["kind"] == kind).cloned().unwrap_or(Value::Null);
    report["picks"] = json!({"title": best("title"), "snap": best("snap")});
    report["takes"] = takes.into();
    report["rejects"] = json!([]);
    report["lines"] = json!({});
    report["frames"] = frames.into();
}

/// What a child loaded and how, for a picking run's report.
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
    pub bios: &'a BTreeMap<String, String>,
    /// The named control scheme it was played with (systems::CONTROLS).
    pub controls: Option<&'static str>,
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

    fn take_revived(&mut self) -> u64 {
        self.core.take_revived()
    }

    fn with_frame<R>(&self, f: impl FnOnce(&retro::Frame) -> R) -> Option<R> {
        self.core.with_frame(f)
    }

    fn ram(&self) -> Option<&[u8]> {
        self.core.ram()
    }

    fn aux(&self) -> Option<&[u8]> {
        self.core.aux_ram()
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
        ("bios".into(), bios_value(ran.bios)),
    ];
    recipe.extend(crate::cores::recipe_patches(&job.core, &core_sha256).map(|p| ("core_patches".into(), p)));
    recipe.extend(wiring(ran.system, ran.name, ran.start.as_ref(), core.clock().is_some(), core.plugged(1), ran.disks, ran.controls));
    recipe.extend(cart_of(ran.system, ran.sha1).map(|c| ("cart".to_string(), Value::from(c.1))));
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
///.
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
    let pairs = pick::pokes(system, core.plugged(1) == Some(system.joystick));
    let mut screens = match &job.screens {
        Some(p) => crate::verdicts::read_screens(p).map_err(Failure::io)?,
        None => Vec::new(),
    };
    screens.extend(crate::verdicts::builtin_screens(system.id));
    let here = std::env::current_dir().map_err(Failure::io)?;
    let mut session = pick::Session::new(Timed { core, emu: 0.0 }, ran.av.fps, system, Some(pairs), retro::Spill::new(here));
    session.parser = crate::takes::parser_game(ran.sha1);
    if let Some(frame) = job.title {
        let pressed = held(script.map_or(&[][..], |s| &s.inputs));
        return Ok(crate::intros::child(&mut session, pressed, frame, &screens)?);
    }
    if let Some(dir) = &job.play {
        return crate::dev::play::serve(session, script, dir).map(|()| Value::Null).map_err(Failure::Other);
    }
    if let Some(ask) = &job.more {
        let pressed = held(script.map_or(&[][..], |s| &s.inputs));
        return crate::more::child(&mut session, job, &ran, pressed, ask, &screens);
    }
    // A script that only holds a key through boot (a search's "ctrl-boot") has the rules play.
    let script = script.filter(|s| !only_holds_boot(s));
    // A computer's dump may open on a crack intro (probe.rs).
    let first = !["c64", "dos"].contains(&system.id);
    let (result, lines, width, policy, inputs) = match (walker.as_mut(), script) {
        (Some(w), _) => {
            // What it started with (Walk.boot), then what it presses as it goes.
            let line =
                pick::Line::with_pressed("walk", held(&w.inputs.iter().map(|p| (p.frame, p.buttons.clone(), p.hold)).collect::<Vec<_>>()));
            let (result, lines, width) = pick::walked(&mut session, line, total, Some(&mut *w), &[], first, &screens, watch.as_mut())?;
            let inputs = w.inputs.clone();
            (result, lines, width, "walk", inputs)
        }
        (None, Some(s)) if s.beside => {
            let boot = ((system.seconds * ran.av.fps).round_ties_even() as u64).max(1);
            let (mut result, mut lines) = pick::pad(&mut session, boot, &screens)?;
            let inputs = lines.iter().find(|l| l.name == "played").map_or(Vec::new(), pick::Line::inputs);
            session.power_on(lines.iter().find(|l| l.name == "boot"))?;
            let mut line = pick::Line::with_pressed("script", held(&s.inputs));
            session.extend(&mut line, total, None, None)?;
            for (kind, frames) in [("title", &s.title), ("snap", &s.snaps)] {
                pick::hand::choose(&mut session, &line, &mut result, kind, frames.as_deref().unwrap_or(&[]), true)?;
            }
            lines.push(line);
            (result, lines, None, "play", inputs)
        }
        (None, Some(s)) => {
            let presses: Vec<pick::Press> = s.inputs.iter().map(|(f, b, h)| pick::Press::new(*f, b, *h)).collect();
            let mut line = pick::Line::with_pressed("script", held(&s.inputs));
            let (mut result, lines, width) = if s.title.is_some() && s.snaps.is_some() {
                session.extend(&mut line, total, None, None)?;
                (pick::Picked::default(), vec![line], None)
            } else {
                pick::walked(&mut session, line, total, None, &presses, first, &screens, watch.as_mut())?
            };
            for (kind, frames) in [("title", &s.title), ("snap", &s.snaps)] {
                if let Some(f) = frames {
                    pick::hand::choose(&mut session, &lines[0], &mut result, kind, f, false)?;
                }
            }
            (result, lines, width, "script", presses)
        }
        (None, None) if job.advance.is_some() => {
            let name = job.advance.as_deref().unwrap_or_default();
            let way = pick::way(name).ok_or_else(|| Failure::Other(format!("ValueError: no {name} way of pressing through")))?;
            let (result, lines) = pick::advance(&mut session, way, total, &screens)?;
            let inputs = lines.first().map_or(Vec::new(), pick::Line::inputs);
            (result, lines, None, "advance", inputs)
        }
        (None, None) => {
            let (mut result, mut lines) = pick::pad(&mut session, total, &screens)?;
            if let Some(mash) = system.mash {
                session.power_on(lines.iter().find(|l| l.name == "boot"))?;
                let (inputs, upto) = mash.presses(ran.av.fps);
                let mut line = pick::Line::with_pressed("mashed", held(&inputs));
                session.extend(&mut line, upto, None, None)?;
                let frames = |seconds: f64| (seconds * ran.av.fps).round_ties_even() as u64;
                pick::hand::offer(&mut session, &line, &mut result, frames(mash.from), frames(mash.shot))?;
                // Where the presses led to play, play on from it: a crack intro, a trainer's
                // menu or a disk prompt they got past is what the rules before didn't.
                let (on, mut on_lines) = pick::played_on(&mut session, line, upto, frames(mash.from), &screens)?;
                result.put_first(on);
                lines.append(&mut on_lines);
            }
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
    } else if script.is_some_and(|s| !s.beside) {
        "script"
    } else if job.advance.is_some() {
        "advance"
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
        let fixture = pick::fixture(&mut session, &lines, &result, policy, &inputs, first, width);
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
    report.insert(
        "cpu".into(),
        json!({"total": float(round(retro::sys::process_cpu() - ran.cpu0, 3)), "emulation": float(round(emu, 3)), "frames": session.spent}),
    );
    report.insert("peak_mb".into(), float(round(retro::sys::peak_kb() as f64 / 1024.0, 1)));
    Ok(Value::Object(report))
}

/// Restore the state saved after frame `check_at` and run STATE_CHECK frames on, holding what
/// the run held on each of them (a script's buttons, the walker's presses): the take id of the
/// frame it reaches, which must be the run's own at check_at + STATE_CHECK. Run with nothing
/// held, a press inside the window made the two differ though the restore was fine (Thwaite and
/// Nova with Start at frame 800, 2026-12-15).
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

#[cfg(test)]
mod tests {
    #[test]
    fn an_msx_name_says_which_key_boots_it() {
        let hold = |id, name| super::boot_hold(crate::systems::get(id).expect("system"), name);
        assert_eq!(hold("msx", "Enemy (EU - Hold Control During Boot).dsk"), Some("k:ctrl"));
        assert_eq!(hold("msx2", "Game (NL - Hold Left Shift During Boot).rom"), Some("k:shift"));
        assert_eq!(hold("msx", "Enemy (EU).dsk"), None);
        assert_eq!(hold("zx", "Enemy (Hold Control During Boot).dsk"), None);
    }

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
        // Keys, pad 2, a disk swap, and the joystick a DOS game may ask for.
        let s = read_script(&json!({"joystick": true, "inputs": [[10, "m:x4+m:click", 6], [20, "2:b+k:return", 6], [5000, "d:2", 25]]}));
        assert_eq!(s.as_ref().map(|s| (s.joystick, s.inputs[2].clone())), Ok((true, (5000, "d:2".to_string(), 25))));
        assert!(read_script(&json!({"joystick": "yes"})).is_err());
        assert!(read_script(&json!({"inputs": [[10, "k:nope", 6]]})).is_err());
    }

    #[test]
    fn recipe_ids() {
        // recipe_id of {"runner": 1, "core": "gambatte", "inputs": [[1, "a", 2]], "options": {"z": "é"}}
        let r = json!({"runner": 1, "core": "gambatte", "inputs": [[1, "a", 2]], "options": {"z": "é"}});
        assert_eq!(recipe_id(&r).unwrap(), {
            let canon = "{\"core\":\"gambatte\",\"inputs\":[[1,\"a\",2]],\"options\":{\"z\":\"é\"},\"runner\":1}";
            hex(&Sha256::digest(canon.as_bytes()))[..12].to_string()
        });
    }

    #[test]
    fn a_game_that_never_ran() {
        // What the screen said last, DOS's prompt aside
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
        let w = object(wiring(zx, "a.tap", None, false, None, None, None));
        assert_eq!(w["pads"], json!([1]));
        assert_eq!(w["wiring"]["down"], json!(["k:a", "k:s"]));
        assert_eq!(w["content_name"], json!("game.tap"));
    }
}
