//! The pinned cores (cores/cores.toml), what a built core says about itself, and building them
//! at their pins (`cores build`, `cores check`).
//!
//! Each core is fetched at its commit alone (no history), patched with the patches cores.toml
//! lists for it, in that order (`git apply`, each file's sha256 checked), built with the repo's
//! own makefile, and left in the cores folder as `<core>_libretro.so` with its licence
//! (`.LICENSE`) and its build record (`.json`: repo, commit, licence, the .so's sha256,
//! compiler, and each patch's name and sha256, its flags and training when it has any). With
//! dosbox_pure it also fetches CWSDPMI, checked against its pinned hashes, with its terms
//! (`CWSDPMI.DOC`).
//!
//! cores.toml's `flags` are added to the makefile's own, and a core with games to `train` on is
//! built twice, the second time by what ran in the first (docs/core-flags.md). Both change how
//! fast a core is and never a frame, which each such build checks before it is kept.
//!
//! A core from anywhere else (a RetroArch install, the buildbot) has no record, so its commit is
//! unknown and the recipe says so; the .so's sha256 is in the recipe either way.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::pixels::hex;
use crate::train::Game;

pub fn sha256(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

/// `<core>_libretro.so` -> `<core>_libretro.json`.
pub fn record_path(so: &Path) -> PathBuf {
    let name = so.file_name().unwrap_or_default().to_string_lossy();
    so.with_file_name(format!("{}.json", name.strip_suffix(".so").unwrap_or(&name)))
}

/// The build record beside a core, when there is one and it is this very file.
pub fn record(so: &Path, digest: &str) -> Option<Value> {
    let rec: Value = serde_json::from_slice(&std::fs::read(record_path(so)).ok()?).ok()?;
    (rec.get("sha256")?.as_str()? == digest).then_some(rec)
}

/// The commit this core was built from, when its build record says so.
pub fn commit(so: &Path, digest: &str) -> Option<String> {
    record(so, digest)?.get("commit")?.as_str().map(String::from)
}

/// cores/cores.toml, as this binary was built with it.
pub const PINS: &str = include_str!("../../../cores/cores.toml");
const FIELDS: [&str; 13] = [
    "systems",
    "repo",
    "commit",
    "committed",
    "licence",
    "licence_file",
    "configure",
    "make",
    "output",
    "note",
    "patches",
    "flags",
    "train",
];
const OPTIONAL: [&str; 5] = ["configure", "note", "patches", "flags", "train"];

/// What GCC is given to count what runs, and to build by the counts (docs/core-flags.md).
/// Code the training never reached keeps the optimisation it would have had, not size's.
const COUNT: [&str; 2] = ["-fprofile-generate", "-fprofile-update=single"];
const BY_COUNTS: [&str; 4] = ["-fprofile-use", "-fprofile-correction", "-fprofile-partial-training", "-Wno-missing-profile"];

/// A patch a core is built with, as cores.toml lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// Its path under cores/patches/: the source's folder and the file.
    pub file: String,
    pub sha256: String,
    /// Whether a recipe can give other frames with it. Such a patch makes another pin.
    pub changes_frames: bool,
    /// Whether the core's states hold everything with it, so that each repeats the run it was
    /// saved in (`dev repeats`) and a capture needs no second run (System::twice).
    pub whole_states: bool,
    /// Prior sha256 hashes accepted for historical recipes when `changes_frames` is false.
    pub also_sha256: Vec<String>,
    /// Systems that require this patch when `changes_frames` is true; empty means every system on the core.
    pub systems: Vec<String>,
}

impl Patch {
    /// The file's own name, as a build record and a recipe give it.
    pub fn name(&self) -> &str {
        self.file.rsplit('/').next().unwrap_or(&self.file)
    }
}

/// A core's pin: what cores.toml says of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub commit: String,
    pub patches: Vec<Patch>,
    /// Compiler flags added after the makefile's own.
    pub flags: Vec<String>,
    /// The games it is trained on, for a profile guided build; none for a plain one.
    pub train: Vec<Game>,
    pub table: toml::Table,
}

impl Pin {
    /// Whether a core built from `commit` with `patches` (a build record's, or a recipe's
    /// `core_patches`) gives the pin's frames: the pinned commit, every patch one the pin
    /// lists, and none missing that changes frames (for `system`, when scoped). A patch that
    /// keeps frames may be there or not, so takes made before it stay publishable and verifiable,
    /// and the reverse. `accept_also` lets historical recipes match `also_sha256` on pure patches.
    pub fn at_for(&self, commit: Option<&str>, patches: Option<&Value>, system: Option<&str>, accept_also: bool) -> bool {
        if commit != Some(&self.commit) {
            return false;
        }
        let Some(built) = applied(patches) else { return false };
        let mut found = vec![false; self.patches.len()];
        for (name, sha) in built {
            let matches_patch = |p: &Patch| {
                p.name() == name
                    && sha.len() >= SHORT
                    && (p.sha256.starts_with(sha) || (accept_also && p.also_sha256.iter().any(|s| s.starts_with(sha))))
            };
            match self.patches.iter().position(matches_patch) {
                Some(k) => found[k] = true,
                None => return false,
            }
        }
        self.patches
            .iter()
            .zip(found)
            .all(|(p, f)| f || !p.changes_frames || (!p.systems.is_empty() && system.is_some_and(|s| !p.systems.iter().any(|x| x == s))))
    }

    /// `at_for` strictly against the pin's current patch hashes across all systems on the core.
    pub fn at(&self, commit: Option<&str>, patches: Option<&Value>) -> bool {
        self.at_for(commit, patches, None, false)
    }

    /// `at_for` for a recipe's core_commit and core_patches across all systems on the core.
    pub fn made(&self, recipe: &Value) -> bool {
        self.at_for(recipe.get("core_commit").and_then(Value::as_str), recipe.get("core_patches"), None, true)
    }

    /// `at_for` for a recipe's core_commit and core_patches on `system`.
    pub fn made_for(&self, recipe: &Value, system: &str) -> bool {
        self.at_for(recipe.get("core_commit").and_then(Value::as_str), recipe.get("core_patches"), Some(system), true)
    }

    /// Leave the compiler to the makefile's own flags (`cores build --untuned`).
    pub fn untune(&mut self) {
        self.flags.clear();
        self.train.clear();
    }

    /// Whether a build record's flags and training are the pin's. They change the speed and
    /// the .so's sha256, never the frames, so a core built otherwise is still at the pin.
    pub fn tuned(&self, record: &Value) -> bool {
        let flags: Value = self.flags.iter().map(String::as_str).collect();
        let none = serde_json::json!([]);
        record.get("flags").unwrap_or(&none) == &flags && record.get("train").unwrap_or(&none) == &trained(&self.train)
    }

    /// `at` for a build record.
    pub fn built(&self, record: &Value) -> bool {
        self.at_for(record.get("commit").and_then(Value::as_str), record.get("patches"), None, false)
    }
}

/// How many hex digits of a patch's sha256 a recipe gives.
const SHORT: usize = 12;

/// The (name, sha256) of each patch a record or recipe lists, none when it lists none;
/// None when what it lists isn't patches.
fn applied(patches: Option<&Value>) -> Option<Vec<(&str, &str)>> {
    match patches {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(Value::Array(a)) => a.iter().map(|p| Some((p.get("name")?.as_str()?, p.get("sha256")?.as_str()?))).collect(),
        Some(_) => None,
    }
}

/// What a recipe says of the patches in a core: `core_patches`, each one's name and the first
/// 12 hex digits of its sha256, from its build record. None for a core built without any, so
/// such a recipe is what it always was.
pub fn recipe_patches(so: &Path, digest: &str) -> Option<Value> {
    let rec = record(so, digest)?;
    let built = applied(rec.get("patches")).filter(|p| !p.is_empty())?;
    Some(built.into_iter().map(|(name, sha)| serde_json::json!({"name": name, "sha256": sha.get(..SHORT).unwrap_or(sha)})).collect())
}

/// Whether a core with these patches (a recipe's `core_patches`) saves whole states: one of
/// them is one cores.toml says does that.
pub fn whole_states(pins: &std::collections::BTreeMap<String, Pin>, core_patches: &Value) -> bool {
    let built = applied(Some(core_patches)).unwrap_or_default();
    let whole =
        |p: &Patch| p.whole_states && built.iter().any(|(name, sha)| *name == p.name() && sha.len() >= SHORT && p.sha256.starts_with(sha));
    pins.values().flat_map(|pin| &pin.patches).any(whole)
}

/// cores.toml's `patches`: None when they aren't well formed, each under a name of its own.
fn patches_of(pin: &toml::Table) -> Option<Vec<Patch>> {
    const ALLOWED: [&str; 6] = ["file", "sha256", "changes_frames", "whole_states", "also_sha256", "systems"];
    let Some(list) = pin.get("patches") else { return Some(Vec::new()) };
    let core_systems: Vec<&str> = pin.get("systems")?.as_array()?.iter().map(|v| v.as_str()).collect::<Option<_>>()?;
    let mut out: Vec<Patch> = Vec::new();
    for p in list.as_array()? {
        let p = p.as_table().filter(|t| t.keys().all(|k| ALLOWED.contains(&k.as_str())))?;
        let changes_frames = p.get("changes_frames")?.as_bool()?;
        let also_sha256: Vec<String> = match p.get("also_sha256") {
            None => Vec::new(),
            Some(_) if changes_frames => return None,
            Some(v) => v
                .as_array()?
                .iter()
                .map(|s| s.as_str().filter(|h| crate::verify::is_hex(h, 64)).map(String::from))
                .collect::<Option<_>>()?,
        };
        let systems: Vec<String> = match p.get("systems") {
            None => Vec::new(),
            Some(_) if !changes_frames => return None,
            Some(v) => {
                let items: Vec<String> = v
                    .as_array()?
                    .iter()
                    .map(|s| s.as_str().filter(|id| core_systems.contains(id)).map(String::from))
                    .collect::<Option<_>>()?;
                if items.is_empty() {
                    return None;
                }
                items
            }
        };
        let patch = Patch {
            file: p.get("file")?.as_str().filter(|f| f.ends_with(".patch"))?.to_string(),
            sha256: p.get("sha256")?.as_str().filter(|s| crate::verify::is_hex(s, 64))?.to_string(),
            changes_frames,
            whole_states: p.get("whole_states").map_or(Some(false), toml::Value::as_bool)?,
            also_sha256,
            systems,
        };
        if out.iter().any(|q| q.name() == patch.name()) {
            return None;
        }
        out.push(patch);
    }
    Some(out)
}

/// cores.toml's `flags`: None unless strings a shell reads as they stand.
fn flags_of(pin: &toml::Table) -> Option<Vec<String>> {
    let Some(list) = pin.get("flags") else { return Some(Vec::new()) };
    let plain = |f: &&str| f.starts_with('-') && f.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=,.".contains(&b));
    list.as_array()?.iter().map(|f| f.as_str().filter(plain).map(String::from)).collect()
}

/// cores.toml's `train`: None when a game isn't one of dev::FIXTURES, or is given no frames.
fn train_of(pin: &toml::Table) -> Option<Vec<Game>> {
    let Some(list) = pin.get("train") else { return Some(Vec::new()) };
    let game = |g: &toml::Value| {
        let g = g.as_table().filter(|t| t.len() == 2)?;
        let name = g.get("game")?.as_str().filter(|n| crate::dev::FIXTURES.iter().any(|f| f.0 == *n))?;
        let frames = u64::try_from(g.get("frames")?.as_integer()?).ok().filter(|&f| f > 0)?;
        Some(Game { name: name.into(), frames })
    };
    list.as_array()?.iter().map(game).collect()
}

/// The games trained on, as a build record lists them.
fn trained(games: &[Game]) -> Value {
    games.iter().map(|g| serde_json::json!({"game": g.name, "frames": g.frames})).collect()
}

/// Core name -> its pin, from cores.toml's text. Err on a malformed table, so a typo can't
/// quietly build or record the wrong thing.
pub fn pins_from(text: &str) -> Result<std::collections::BTreeMap<String, Pin>, String> {
    let data: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let mut out = std::collections::BTreeMap::new();
    for (name, pin) in data {
        let toml::Value::Table(pin) = pin else { return Err(format!("{name}: not a table")) };
        let mut unknown: Vec<&str> = pin.keys().map(String::as_str).filter(|k| !FIELDS.contains(k)).collect();
        let mut missing: Vec<&str> = FIELDS.iter().copied().filter(|k| !OPTIONAL.contains(k) && !pin.contains_key(*k)).collect();
        if !unknown.is_empty() || !missing.is_empty() {
            unknown.sort();
            missing.sort();
            let list = |v: &[&str]| format!("[{}]", v.iter().map(|s| format!("'{s}'")).collect::<Vec<_>>().join(", "));
            return Err(format!("{name}: unknown {}, missing {}", list(&unknown), list(&missing)));
        }
        let commit = pin["commit"].as_str().unwrap_or("");
        if commit.len() != 40 || !commit.chars().all(|c| "0123456789abcdef".contains(c)) {
            return Err(format!("{name}: commit is 40 lower-case hex digits"));
        }
        let want = format!("{name}_libretro.so");
        let output_ok = pin["output"].as_str().is_some_and(|o| {
            let p = Path::new(o);
            !p.is_absolute()
                && p.components().all(|c| matches!(c, std::path::Component::Normal(_)))
                && p.file_name().is_some_and(|f| f == want.as_str())
        });
        if !output_ok {
            return Err(format!("{name}: output is {want}"));
        }
        if let Some(cfg) = pin.get("configure") {
            let cfg_ok = cfg.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(toml::Value::is_str));
            if !cfg_ok {
                return Err(format!("{name}: configure is a list of strings"));
            }
        }
        let make_ok = pin["make"].as_array().is_some_and(|a| !a.is_empty() && a.iter().all(toml::Value::is_str));
        if !make_ok {
            return Err(format!("{name}: make is a list of strings"));
        }
        let Some(patches) = patches_of(&pin) else {
            return Err(format!(
                "{name}: a patch is its file (<folder>/<name>.patch), sha256 and changes_frames, and whole_states if it makes them"
            ));
        };
        let Some(flags) = flags_of(&pin) else {
            return Err(format!("{name}: flags is a list of compiler flags"));
        };
        let Some(train) = train_of(&pin) else {
            return Err(format!("{name}: train is a list of a test game's name and frames"));
        };
        out.insert(name, Pin { commit: commit.to_string(), patches, flags, train, table: pin });
    }
    Ok(out)
}

/// The pinned cores: core name -> its pin.
pub fn pins() -> std::collections::BTreeMap<String, Pin> {
    pins_from(PINS).expect("cores.toml reads")
}

/// The pinned cores in cores.toml's order.
pub fn pin_order() -> Vec<(String, Pin)> {
    let order: toml::Table = PINS.parse().expect("cores.toml reads");
    let mut pins = pins();
    order.keys().filter_map(|k| pins.remove(k).map(|p| (k.clone(), p))).collect()
}

/// The cores a system runs today, in the pins file's order.
pub fn used() -> Vec<String> {
    let wanted: std::collections::BTreeSet<&str> = crate::systems::systems().iter().map(|s| s.core).collect();
    pin_order().into_iter().map(|(n, _)| n).filter(|n| wanted.contains(n.as_str())).collect()
}

/// Where the patches are: `cores/patches/` of the repository this binary was built from.
pub const PATCHES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cores/patches");

/// Where the games a core is trained on are: `tests/` of the same repository.
pub const TESTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests");

/// Why a build stopped, said as `error: ...`.
pub type Failed = String;

fn git(args: &[&str], cwd: &Path) -> Result<String, Failed> {
    let out = std::process::Command::new("git").args(args).current_dir(cwd).output().map_err(|e| format!("error: git: {e}"))?;
    if !out.status.success() {
        return Err(format!("error: git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Whether a failed fetch says the remote hasn't the commit, rather than that it couldn't be reached.
fn no_such_commit(err: &str) -> bool {
    ["not our ref", "couldn't find remote ref", "no such remote ref"].iter().any(|s| err.contains(s))
}

/// The first line `<name> --version` prints, None when it can't run or says nothing.
fn compiler(name: &str) -> Option<String> {
    let out = std::process::Command::new(name).arg("--version").output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().next().map(String::from)
}

/// platform.libc_ver() joined: "glibc 2.44".
fn libc_version() -> Option<String> {
    let out = std::process::Command::new("getconf").arg("GNU_LIBC_VERSION").output().ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!v.is_empty()).then_some(v)
}

/// Where a build finds what it needs, and how wide it runs.
#[derive(Clone, Debug)]
pub struct Paths {
    /// Sources are fetched and built in `root/<core>`.
    pub root: PathBuf,
    /// The cores folder.
    pub out: PathBuf,
    /// cores.toml's patches (PATCHES).
    pub patches: PathBuf,
    /// The training games (TESTS).
    pub tests: PathBuf,
    /// make -j.
    pub jobs: usize,
}

/// Stand-ins for the C and C++ compilers in `dir`: the real ones (CC, CXX), with `flags`
/// after whatever the makefile gives, so they win over its own and reach every call, the
/// link's too, whatever variables the makefile reads. The make arguments that name them.
fn compilers(dir: &Path, flags: &[&str]) -> std::io::Result<Vec<String>> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir)?;
    let mut out = Vec::new();
    for (var, real) in [("CC", "cc"), ("CXX", "c++")] {
        let path = std::path::absolute(dir.join(real))?;
        let real = std::env::var(var).unwrap_or_else(|_| real.into());
        std::fs::write(&path, format!("#!/bin/sh\nexec {real} \"$@\" {}\n", flags.join(" ")))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        out.push(format!("{var}={}", path.display()));
    }
    Ok(out)
}

/// Run a core's make in its source tree; the end of what it said when it fails.
fn run_make(name: &str, make: &[String], src: &Path, jobs: usize, epoch: &str) -> Result<(), Failed> {
    let made = std::process::Command::new(&make[0])
        .args(&make[1..])
        .arg(format!("-j{jobs}"))
        .current_dir(src)
        .env("SOURCE_DATE_EPOCH", epoch)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("error: {name}: the build failed ({e})"))?;
    if !made.status.success() {
        let err = String::from_utf8_lossy(&made.stderr);
        let tail: String = err.chars().rev().take(4000).collect::<Vec<_>>().into_iter().rev().collect();
        eprint!("{tail}");
        return Err(format!("error: {name}: the build failed (exit {})", made.status.code().unwrap_or(-1)));
    }
    Ok(())
}

/// make with the pin's flags. With games to train on, twice: a build that counts what runs,
/// the games on it, then the build arranged by the counts, which must leave what the first
/// did on every frame (train.rs).
fn tuned_make(name: &str, pin: &Pin, make: &[String], src: &Path, paths: &Paths, epoch: &str) -> Result<(), Failed> {
    if pin.flags.is_empty() && pin.train.is_empty() {
        return run_make(name, make, src, paths.jobs, epoch);
    }
    let wrap = paths.root.join(format!("{name}-cc"));
    let flags: Vec<&str> = pin.flags.iter().map(String::as_str).collect();
    let pass = |more: &[&str]| {
        let cc = compilers(&wrap, &[&flags, more].concat()).map_err(|e| format!("error: {name}: {e}"))?;
        run_make(name, &[make, &cc].concat(), src, paths.jobs, epoch)
    };
    if pin.train.is_empty() {
        return pass(&[]);
    }
    pass(&COUNT)?;
    let games: Vec<String> = pin.train.iter().map(|g| g.name.clone()).collect();
    println!("{name}: training on {}", games.join(", "));
    let so = src.join(format!("{name}_libretro.so"));
    let play =
        |profile: bool| crate::train::run(&so, &pin.train, &paths.tests, profile).map_err(|e| format!("error: {name}: training: {e}"));
    let first = play(true)?;
    // Everything built goes but the counts, which GCC looks for beside each object.
    git(&["clean", "-fdxq", "-e", "*.gcda"], src)?;
    if !holds(src, "gcda") {
        return Err(format!(
            "error: {name}: the training left no counts (is {} GCC? cores build --untuned needs none)",
            compiler("cc").unwrap_or("cc".into())
        ));
    }
    println!("{name}: building by what ran");
    pass(&BY_COUNTS)?;
    for ((game, a), b) in games.iter().zip(&first).zip(&play(false)?) {
        let differs = crate::purity::apart(a, b);
        if !differs.is_empty() {
            return Err(format!(
                "error: {name}: the tuned core isn't the same machine on {game}: {}; cores build --untuned leaves the compiler flags out",
                differs.join(", ")
            ));
        }
    }
    Ok(())
}

/// Whether a file of this extension is anywhere under `dir`.
fn holds(dir: &Path, extension: &str) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let is = |f: fn(&std::fs::FileType) -> bool| e.file_type().is_ok_and(|t| f(&t));
        let p = e.path();
        (is(std::fs::FileType::is_file) && p.extension().is_some_and(|x| x == extension))
            || (is(std::fs::FileType::is_dir) && holds(&p, extension))
    })
}

/// Build one core at its pin into the cores folder, with the pin's patches, flags and
/// training; returns its build record.
pub fn build(name: &str, pin: &Pin, paths: &Paths) -> Result<Value, Failed> {
    let Paths { root, patches: patch_root, jobs, .. } = paths;
    let t = &pin.table;
    let text = |k: &str| t.get(k).and_then(toml::Value::as_str).unwrap_or("").to_string();
    let make: Vec<String> = t["make"].as_array().expect("checked").iter().filter_map(|a| a.as_str().map(String::from)).collect();
    let src = root.join(name);
    let _ = std::fs::remove_dir_all(&src);
    std::fs::create_dir_all(&src).map_err(|e| format!("error: {name}: {e}"))?;
    git(&["init", "-q"], &src)?;
    println!("{name}: fetching {} from {}", &pin.commit[..12], text("repo"));
    // Forges drop fetches now and then (codeberg answered 504 for hours on 2026-12-30), and one
    // dropped fetch fails a whole image build on a place: try again with growing waits. A forge
    // that answers it hasn't the commit won't have it a minute later, so that stops at once.
    let mut wait = 15;
    while let Err(e) = git(&["fetch", "-q", "--depth", "1", &text("repo"), &pin.commit], &src) {
        if wait > 240 || no_such_commit(&e) {
            return Err(e);
        }
        eprintln!("{name}: fetch failed, again in {wait} s: {e}");
        std::thread::sleep(std::time::Duration::from_secs(wait));
        wait *= 2;
    }
    git(&["checkout", "-q", "--detach", "FETCH_HEAD"], &src)?;
    let head = git(&["rev-parse", "HEAD"], &src)?;
    if head != pin.commit {
        return Err(format!("error: {name}: fetched {head}, not the pinned {}", pin.commit));
    }
    let mut applied = Vec::new();
    for p in &pin.patches {
        let path = patch_root.join(&p.file);
        let abs = std::path::absolute(&path).unwrap_or(path);
        let digest = sha256(&abs).map_err(|e| format!("error: {name}: {}: {e}", abs.display()))?;
        if digest != p.sha256 {
            return Err(format!("error: {name}: {} isn't the patch cores.toml pins (sha256 {})", abs.display(), &digest[..16]));
        }
        println!("{name}: applying {}", p.file);
        git(&["apply", &abs.to_string_lossy()], &src).map_err(|e| format!("{e} (patch {})", p.file))?;
        applied.push(serde_json::json!({"name": p.name(), "sha256": digest}));
    }
    // A file a patch adds is the source's too, when tuned_make clears a build out.
    git(&["add", "-A"], &src)?;
    // The commit's own time stands in for "now" wherever a build stamps one.
    let epoch = git(&["log", "-1", "--format=%ct"], &src)?;
    if let Some(cfg) = t.get("configure").and_then(toml::Value::as_array) {
        let args: Vec<String> = cfg.iter().filter_map(|a| a.as_str().map(String::from)).collect();
        println!("{name}: {}", args.join(" "));
        let out = std::process::Command::new(&args[0])
            .args(&args[1..])
            .current_dir(&src)
            .env("SOURCE_DATE_EPOCH", &epoch)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .output()
            .map_err(|e| format!("error: {name}: configure failed ({e})"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let tail: String = err.chars().rev().take(4000).collect::<Vec<_>>().into_iter().rev().collect();
            eprint!("{tail}");
            return Err(format!("error: {name}: configure failed (exit {})", out.status.code().unwrap_or(-1)));
        }
    }
    println!("{name}: {} -j{jobs}", make.join(" "));
    tuned_make(name, pin, &make, &src, paths, &epoch)?;
    let output = text("output");
    let built = src.join(&output);
    if !built.is_file() {
        return Err(format!("error: {name}: the build left no {output}"));
    }
    keep(name, pin, &built, &src.join(text("licence_file")), paths, &head, applied)
}

/// Put a built core and its licence into the cores folder and write its build record.
fn keep(name: &str, pin: &Pin, built: &Path, licence_file: &Path, paths: &Paths, head: &str, applied: Vec<Value>) -> Result<Value, Failed> {
    let Paths { out, .. } = paths;
    let t = &pin.table;
    let text = |k: &str| t.get(k).and_then(toml::Value::as_str).unwrap_or("").to_string();
    let make: Vec<String> = t["make"].as_array().expect("checked").iter().filter_map(|a| a.as_str().map(String::from)).collect();
    let output = text("output");
    let io = |e: std::io::Error| format!("error: {name}: {e}");
    let out_name = Path::new(&output).file_name().ok_or_else(|| format!("error: {name}: bad output path {output}"))?.to_string_lossy();
    std::fs::create_dir_all(out).map_err(io)?;
    let so = out.join(out_name.as_ref());
    let part = so.with_file_name(format!("{out_name}.part"));
    std::fs::copy(built, &part).map_err(io)?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).map_err(io)?;
    }
    std::fs::rename(&part, &so).map_err(io)?; // a capture running now keeps the file it opened
    let licence = so.with_file_name(format!("{}.LICENSE", out_name.strip_suffix(".so").unwrap_or(&out_name)));
    std::fs::copy(licence_file, licence).map_err(io)?;
    let digest = sha256(&so).map_err(io)?;
    let bytes = std::fs::metadata(&so).map_err(io)?.len();
    let mut rec = serde_json::json!({
        "core": name, "repo": text("repo"), "commit": head, "committed": text("committed"), "licence": text("licence"),
        "sha256": digest, "bytes": bytes, "built": crate::publish::today(), "make": make,
        "cc": compiler(&std::env::var("CC").unwrap_or_else(|_| "cc".into())),
        "cxx": compiler(&std::env::var("CXX").unwrap_or_else(|_| "c++".into())),
        "machine": std::env::consts::ARCH, "libc": libc_version(),
    });
    if !applied.is_empty() {
        rec["patches"] = applied.into();
    }
    if !pin.flags.is_empty() {
        rec["flags"] = pin.flags.clone().into();
    }
    if !pin.train.is_empty() {
        rec["train"] = trained(&pin.train);
    }
    std::fs::write(record_path(&so), crate::json::dumps(&rec, Some(1)) + "\n").map_err(io)?;
    println!("{name}: {} sha256 {}, {} bytes", so.display(), &digest[..16], crate::cli::commas(bytes));
    Ok(rec)
}
/// Take a core built at its pin outside `cores build` (the place image builds MAME in a stage
/// of its own, docker/yard.Dockerfile): the pin's patches are read to say what it was built with.
pub fn adopt(name: &str, pin: &Pin, built: &Path, licence_file: &Path, paths: &Paths) -> Result<Value, Failed> {
    let mut applied = Vec::new();
    for p in &pin.patches {
        let path = paths.patches.join(&p.file);
        let digest = sha256(&path).map_err(|e| format!("error: {name}: {}: {e}", path.display()))?;
        if digest != p.sha256 {
            return Err(format!("error: {name}: {} isn't the patch cores.toml pins (sha256 {})", path.display(), &digest[..16]));
        }
        applied.push(serde_json::json!({"name": p.name(), "sha256": digest}));
    }
    keep(name, pin, built, licence_file, paths, &pin.commit, applied)
}

/// CWSDPMI, the DPMI host DJGPP games need (dos::CWSDPMI): release 7's zip, its hashes.
pub const CWSDPMI_URL: &str = "https://www.delorie.com/pub/djgpp/current/v2misc/csdpmi7b.zip";
/// Where else the same zip is served; delorie.com's DNS was gone for hours on 2026-12-24 and failed
/// every place's image build. The pinned hash is what makes a mirror safe.
pub const CWSDPMI_MIRRORS: [&str; 2] = [
    "https://ftp.fu-berlin.de/pc/languages/djgpp/current/v2misc/csdpmi7b.zip",
    "https://www.mirrorservice.org/sites/ftp.delorie.com/pub/djgpp/current/v2misc/csdpmi7b.zip",
];
pub const CWSDPMI_ZIP_SHA256: &str = "deacda0488e1cdd7c4a9f32fab45662b34c0ed6b2d7d4d13bc07041b62004a8c";
pub const CWSDPMI_EXE: &str = "bin/CWSDPMI.EXE";
pub const CWSDPMI_DOC: &str = "bin/cwsdpmi.doc";
pub const CWSDPMI_SOURCE: &str = "https://www.delorie.com/pub/djgpp/current/v2misc/csdpmi7s.zip";
/// Not a core: the name that fetches CWSDPMI alone.
pub const CWSDPMI: &str = "cwsdpmi";

/// The pinned zip, from the first place that serves it.
fn fetch_pinned() -> Result<Vec<u8>, Failed> {
    let mut failed = Vec::new();
    for url in std::iter::once(CWSDPMI_URL).chain(CWSDPMI_MIRRORS) {
        println!("cwsdpmi: fetching {url}");
        match crate::lists::fetch(url) {
            Ok(data) if hex(&Sha256::digest(&data)) == CWSDPMI_ZIP_SHA256 => return Ok(data),
            Ok(_) => failed.push(format!("{url} isn't the pinned zip (sha256 differs)")),
            Err(e) => failed.push(format!("{url}: {e}")),
        }
    }
    Err(format!("error: cwsdpmi: {}", failed.join("; ")))
}

/// CWSDPMI.EXE and its terms into the cores folder, from the pinned zip.
pub fn fetch_cwsdpmi(out: &Path) -> Result<(), Failed> {
    use crate::dos::{dpmi_host, DPMI_NAME};
    if dpmi_host(out).is_some() {
        println!("cwsdpmi: {} already there", out.join(DPMI_NAME).display());
        return Ok(());
    }
    let data = fetch_pinned()?;
    let io = |e: std::io::Error| format!("error: cwsdpmi: {e}");
    std::fs::create_dir_all(out).map_err(io)?;
    let zip_path = out.join("csdpmi7b.zip.part");
    std::fs::write(&zip_path, &data).map_err(io)?;
    let read = (|| -> std::io::Result<(Vec<u8>, Vec<u8>)> {
        let mut z = crate::zip::Zip::open(&zip_path)?;
        let member = |z: &crate::zip::Zip, name: &str| {
            z.members.iter().find(|m| m.name == name).cloned().ok_or_else(|| std::io::Error::other(format!("no {name} in the zip")))
        };
        let (exe, doc) = (member(&z, CWSDPMI_EXE)?, member(&z, CWSDPMI_DOC)?);
        Ok((z.read(&exe)?, z.read(&doc)?))
    })();
    let _ = std::fs::remove_file(&zip_path);
    let (exe, doc) = read.map_err(io)?;
    if hex(&sha1::Sha1::digest(&exe)) != crate::dos::DPMI_SHA1 {
        return Err("error: cwsdpmi: the zip's CWSDPMI.EXE isn't the pinned one".into());
    }
    std::fs::write(out.join("CWSDPMI.DOC"), doc).map_err(io)?;
    let part = out.join(format!("{DPMI_NAME}.part"));
    std::fs::write(&part, &exe).map_err(io)?;
    std::fs::rename(&part, out.join(DPMI_NAME)).map_err(io)?;
    println!("cwsdpmi: {} ({} bytes); its source: {CWSDPMI_SOURCE}", out.join(DPMI_NAME).display(), crate::cli::commas(exe.len() as u64));
    Ok(())
}

/// How a core built from its pinned commit is patched, against its pin's patches.
fn patched(pin: &Pin, rec: &Value, good: bool) -> String {
    let built: Vec<&str> = applied(rec.get("patches")).unwrap_or_default().into_iter().map(|(n, _)| n).collect();
    let with = if built.is_empty() { String::new() } else { format!(", with {}", built.join(", ")) };
    if !good {
        return format!("from its pinned commit{with}, but not with the patches cores.toml pins, so other frames");
    }
    let without: Vec<&str> = pin.patches.iter().map(Patch::name).filter(|n| !built.contains(n)).collect();
    let without = if without.is_empty() { String::new() } else { format!(", without {} (the same frames, slower)", without.join(", ")) };
    format!("at its pin{with}{without}")
}

/// Say which cores in `out` are built at their pins; 1 when one a system runs isn't.
pub fn check(out: &Path) -> i32 {
    let needed = used();
    let mut bad = 0;
    for (name, pin) in pin_order() {
        let output = pin.table["output"].as_str().unwrap_or("");
        let out_name = Path::new(output).file_name().unwrap_or_default();
        let so = out.join(out_name);
        let mut good = false;
        let state = if !so.is_file() {
            "missing".to_string()
        } else {
            let digest = sha256(&so).unwrap_or_default();
            let rec = record(&so, &digest).unwrap_or_default();
            match rec.get("commit").and_then(Value::as_str) {
                Some(c) if c == pin.commit => {
                    good = pin.built(&rec);
                    let slow = if good && !pin.tuned(&rec) { ", not with its compiler flags (the same frames, slower)" } else { "" };
                    patched(&pin, &rec, good) + slow
                }
                Some(c) => format!("built from {}, not the pinned {}", c.get(..12).unwrap_or(c), &pin.commit[..12]),
                None => format!("no build record (sha256 {}): commit unknown", digest.get(..16).unwrap_or(&digest)),
            }
        };
        let need = needed.contains(&name);
        bad += i32::from(need && !good);
        println!("{name:12} {state}{}", if need { "" } else { " (no system runs it yet)" });
    }
    let dpmi = crate::dos::dpmi_host(out).is_some();
    bad += i32::from(needed.iter().any(|n| n == "dosbox_pure") && !dpmi);
    println!("{:12} {} (for DJGPP games without it)", "cwsdpmi", if dpmi { "the pinned one" } else { "missing" });
    i32::from(bad > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned() {
        let p = pins();
        assert_eq!(p["gambatte"].commit.len(), 40);
        assert!(p.contains_key("fceumm"));
        assert_eq!(
            pins_from("[x]\nsystems = []\n").unwrap_err(),
            "x: unknown [], missing ['commit', 'committed', 'licence', 'licence_file', 'make', 'output', 'repo']"
        );
    }
}
