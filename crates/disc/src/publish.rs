//! Publish reviewed frames into masters (design section 10; Liner Notes' docs/design/masters.md
//! section 6).
//!
//! Masters is the private Deep-Cuts/masters, everything a Liner Notes pressing is made from.
//! `picture-disc publish --repo ~/Sites/masters` reads
//!
//! - the reports and PNGs a capture left (`takes/`, `frames/`),
//! - the verdicts: masters' `verdicts/<system>.tsv`, with the work folder's own `verdicts.tsv`
//!   over them (`verdicts::ranked` applies them),
//! - the takedown log: masters' `withdrawn.tsv`, its `frame` lines (takedowns.rs),
//! - the dump lists (`lists/`, and `hashes.jsonl` for a NES dump's headerless sha1 and a DOS
//!   game's programs),
//! - the pinned cores (`cores/cores.toml`), to hold every take to a core built at its pin,
//!
//! and writes into masters, for each system it publishes:
//!
//! ```text
//! frames/<system>/<sha1>/<take>.png  each take that passes, its PNG as capture wrote it
//! frames/<system>.tsv                the manifest: index format 1 with the PNG's sha256 added,
//!                                    sorted by sha1, kind (title first), rank and take
//! verdicts/<system>.tsv              the verdicts, masters' and the work folder's together
//! adult/<system>.tsv                 adult-flagged dumps from the work folder's adult.tsv
//! formulas/<system>/<sha1>.json      how each published or adult-withheld take was made again (formula.rs)
//! complete/<system>.tsv              dumps whose every screen is captured (complete.rs)
//! ```
//!
//! Nothing of an excluded dump (exclude.rs) goes in.
//!
//! and removes the PNGs of takes that no longer pass. The system ids there are Liner Notes'
//! (systems::liner_notes_id: `zxspectrum`, not `zx`), as masters' check (Liner Notes' `press
//! check-masters`) reads them; each PNG's credit line keeps Picture Disc's. The owner commits
//! and pushes; nothing here runs git.
//!
//! A take goes in only when every rule lets it, and each one it doesn't is written to
//! `<work>/refused.tsv` (never into masters) with why:
//!
//! ```text
//! unidentified no dump list (No-Intro, Redump, TOSEC, homebrew, libretro-dos) or
//!              title-match in games/<system>.tsv names its dump (design section 9)
//! withdrawn    masters' takedown log covers its dump or the take (section 11)
//! verdict      marked bad, or its kind marked none (section 8)
//! unreviewed   nobody marked it ok or best: every take is looked at first
//!              (Settled after the C64 proof of concept)
//! unpinned     its core wasn't built at the pin (docs/setup.md)
//! no line      its recipe can't say how to reach it: a take on the screen Start led to,
//!              captured before reports kept each line's presses (run::take_recipe)
//! no frame     its PNG isn't in the work folder
//! credit       its PNG doesn't carry the credit line for its dump
//! adult        adult-flagged dump (adult.tsv): PNGs stay local and out of masters;
//!              its formula and adult flag still publish
//! ```
//!
//! Pictures reach the public only as fair use (the owner's ruling, Waybill f75caa64; masters.md
//! section 8), so before it writes anything `framing` checks that masters says so: its README
//! has a "Fair use" section naming the purposes, that no rights are claimed, that the pictures
//! are not for commercial use and how one is taken down. Publish refuses a masters without it.
//!
//! `--own --out DIR` writes a folder for your own Liner Notes instead (`index.tsv` and
//! `<system>/<sha1>/<take>.png`, as Liner Notes' pixels.rs reads it): unlisted dumps and
//! unreviewed takes go in (list `unlisted`), the other rules hold, it writes nothing into
//! masters, and a NOT-FOR-UPLOAD file marks it so a pressing build refuses it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::adult::{self, Adult};
use crate::batch::py_str;
use crate::complete::{self, Complete};
use crate::exclude;
use crate::formula;
use crate::library::Hashes;
use crate::lists::Lists;
use crate::pixels::{self, credit, hex};
use crate::rotate::{self, Rotate};
use crate::takedowns::{self, Gone, Takedown};
use crate::takes::truthy;
use crate::verdicts::{self, Verdict};
use crate::{cores, run, systems, verify};

pub const INDEX: [&str; 13] =
    ["system", "sha1", "list", "kind", "rank", "take", "width", "height", "bytes", "frame", "recipe", "by", "day"];
pub const MANIFEST: [&str; 14] =
    ["system", "sha1", "list", "kind", "rank", "take", "width", "height", "bytes", "frame", "recipe", "by", "day", "sha256"];
pub const REFUSED_HEADER: &str = "# Picture Disc refused, format 1: system, sha1, kind, take, why (local, never published)";
pub const OWN: &str = "NOT-FOR-UPLOAD";
pub const WITHDRAWN: &str = "withdrawn.tsv";
/// What masters' README must say under its "Fair use" heading before a frame is copied in
/// (masters.md section 8), each as words found in it, case and line breaks aside.
pub const FAIR_USE: [(&str, &[&str]); 4] = [
    ("the purposes", &["criticism", "review", "news reporting", "teaching"]),
    ("that no rights are claimed", &["no rights"]),
    ("that they are not for commercial use", &["commercial use"]),
    ("how one is taken down", &["takedown"]),
];

pub fn index_header() -> String {
    format!("# Picture Disc index, format 1: {}", INDEX.join(", "))
}

pub fn manifest_header() -> String {
    format!("# Picture Disc index, format 1: {}", MANIFEST.join(", "))
}

/// A refused take: system, sha1, kind, take, why.
pub type Refusal = [String; 5];

/// Write refused.tsv: its header, then a line a take, sorted.
pub fn write_refused(work: &Path, refused: &[Refusal]) -> std::io::Result<()> {
    let mut rows: Vec<&Refusal> = refused.iter().collect();
    rows.sort();
    let lines: Vec<String> = std::iter::once(REFUSED_HEADER.to_string()).chain(rows.iter().map(|r| r.join("\t"))).collect();
    std::fs::create_dir_all(work)?;
    std::fs::write(work.join("refused.tsv"), lines.join("\n") + "\n")
}

/// refused.tsv's lines, comments left out; a line of another width is left out.
pub fn read_refused(work: &Path) -> std::io::Result<Vec<Refusal>> {
    let text = std::fs::read_to_string(work.join("refused.tsv"))?;
    Ok(text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| <[&str; 5]>::try_from(l.split('\t').collect::<Vec<_>>()).ok())
        .map(|cells| cells.map(String::from))
        .collect())
}

/// Why a publish didn't happen: a list that doesn't read (`Value`), or masters lacking the
/// fair-use framing (`Refused`). Both end the command with exit 1.
#[derive(Debug, PartialEq)]
pub enum Error {
    Value(String),
    Refused(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Value(e) | Error::Refused(e) => write!(f, "{e}"),
        }
    }
}

/// A manifest line.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub system: String,
    pub sha1: String,
    pub list: String,
    pub kind: String,
    pub rank: usize,
    pub take: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    pub frame: String,
    pub recipe: String,
    pub by: String,
    pub day: String,
    pub sha256: String,
}

impl Row {
    fn cells(&self, columns: &[&str]) -> String {
        columns
            .iter()
            .map(|c| match *c {
                "system" => self.system.clone(),
                "sha1" => self.sha1.clone(),
                "list" => self.list.clone(),
                "kind" => self.kind.clone(),
                "rank" => self.rank.to_string(),
                "take" => self.take.clone(),
                "width" => self.width.to_string(),
                "height" => self.height.to_string(),
                "bytes" => self.bytes.to_string(),
                "frame" => self.frame.clone(),
                "recipe" => self.recipe.clone(),
                "by" => self.by.clone(),
                "day" => self.day.clone(),
                _ => self.sha256.clone(),
            })
            .collect::<Vec<_>>()
            .join("\t")
    }
}

/// What a publish did.
#[derive(Debug, Default)]
pub struct Published {
    /// masters, or the --own folder.
    pub root: PathBuf,
    pub own: bool,
    pub rows: Vec<Row>,
    pub refused: Vec<Refusal>,
    pub recipes: BTreeMap<String, Value>,
    /// PNGs written, relative to root.
    pub added: Vec<String>,
    /// PNGs taken out, relative to root.
    pub removed: Vec<String>,
    /// Verdict lines written.
    pub verdicts: usize,
    pub read_withdrawn: bool,
    /// The formula of each dump with a published or adult-withheld reviewed take (formula.rs), by its path under the root.
    pub formulas: BTreeMap<String, Vec<u8>>,
    /// The complete games (complete.rs), under Liner Notes' system ids.
    pub complete: Vec<Complete>,
}

// -- reading the inputs -------------------------------------------------------------------

/// The body of a README's "## Fair use" section, if it has one.
fn fair_use_section(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let at = lines.iter().position(|l| l.strip_prefix("## Fair use").is_some_and(|rest| rest.trim().is_empty()))?;
    let body: String = lines[at + 1..].iter().take_while(|l| !l.starts_with("## ")).copied().collect();
    Some(body)
}

/// What masters' README doesn't yet say of the fair-use framing (masters.md section 8):
/// nothing when it is in place.
pub fn framing(repo: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(repo.join("README.md")) else { return vec!["masters has no README.md".into()] };
    let Some(body) = fair_use_section(&text) else { return vec!["its README has no \"## Fair use\" section".into()] };
    let said = body.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    FAIR_USE
        .iter()
        .filter(|(_, words)| !words.iter().all(|w| said.contains(w)))
        .map(|(what, _)| format!("its Fair use section doesn't say {what}"))
        .collect()
}

/// Masters' verdicts, by Picture Disc's ids, with the work folder's over them. Err on a list
/// that doesn't parse or doesn't hold together.
pub fn verdict_lines(work: &Path, repo: Option<&Path>) -> Result<Vec<Verdict>, String> {
    let mut base = Vec::new();
    if let Some(repo) = repo {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(repo.join("verdicts"))
            .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "tsv")).collect())
            .unwrap_or_default();
        paths.sort();
        for p in paths {
            let mut lines = verdicts::read(&p)?;
            for v in &mut lines {
                if let Some(ours) = systems::from_liner_notes(&v.system) {
                    v.system = ours.to_string();
                }
            }
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let problems = verdicts::check(&lines, systems::from_liner_notes(&stem));
            if let Some(first) = problems.first() {
                return Err(format!("{}: {first}", p.display()));
            }
            base.extend(lines);
        }
    }
    let mine = work.join("verdicts.tsv");
    let mine = if mine.is_file() { verdicts::read(&mine)? } else { Vec::new() };
    Ok(verdicts::merge(&base, &mine, &Default::default()))
}

/// Masters' takedown log, or None with no masters. Err on one that doesn't read.
pub fn takedown_log(repo: Option<&Path>) -> Result<Option<Vec<Takedown>>, String> {
    let Some(repo) = repo else { return Ok(None) };
    let p = repo.join(WITHDRAWN);
    let lines = takedowns::read(&p)?;
    if let Some(first) = takedowns::check(&lines).first() {
        return Err(format!("{}: {first}", p.display()));
    }
    Ok(Some(lines))
}

/// sha1 -> the sha1 without its header, for the dumps a scan read (NES).
pub fn headerless(hashes: &Hashes) -> HashMap<String, String> {
    hashes
        .files()
        .iter()
        .filter_map(|e| Some((e.sha1.clone().filter(|s| !s.is_empty())?, e.headerless.clone().filter(|s| !s.is_empty())?)))
        .collect()
}

/// A day as YYYY-MM-DD from seconds since 1970, in UTC.
pub fn utc_day(secs: i64) -> String {
    let (y, m, d) = crate::verify::civil(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Today's local date, YYYY-MM-DD.
pub fn today() -> String {
    let out = std::process::Command::new("date").arg("+%F").output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).ok().filter(|d| d.len() == 10).unwrap_or_else(|| {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        utc_day(secs)
    })
}

/// Every captured dump's report, by system and sha1, each with `_day`, the day its report
/// was written (UTC).
pub fn reports(work: &Path, only: Option<&[String]>) -> Vec<Value> {
    let mut out = Vec::new();
    for p in crate::sheet::report_paths(work, None) {
        let sys = p.parent().and_then(Path::parent).and_then(Path::file_name).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if only.is_some_and(|o| !o.is_empty() && !o.contains(&sys)) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else { continue };
        let Ok(mut r) = serde_json::from_slice::<Value>(&bytes) else { continue };
        let system_ok = r.get("system").and_then(Value::as_str).is_some_and(|s| systems::get(s).is_some());
        let sha1_ok = r.get("sha1").and_then(Value::as_str).is_some_and(|s| s.chars().count() == 40);
        if truthy(r.get("ok")) && system_ok && sha1_ok {
            let mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
            let secs = mtime.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
            if let Some(o) = r.as_object_mut() {
                o.insert("_day".into(), utc_day(secs).into());
            }
            out.push(r);
        }
    }
    out
}

/// A PNG's width, height and tEXt Comment. Err on a file that isn't one.
pub fn png_info(data: &[u8]) -> Result<(u32, u32, Option<String>), String> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("not a PNG".into());
    }
    let (mut at, mut size, mut comment) = (8usize, None, None);
    while at + 8 <= data.len() {
        let n = u32::from_be_bytes(data[at..at + 4].try_into().expect("four bytes")) as usize;
        let kind = &data[at + 4..at + 8];
        let body = data.get(at + 8..at + 8 + n).ok_or("a PNG chunk is cut short or damaged")?;
        let crc = match data.get(at + 8 + n..at + 12 + n) {
            Some(c) => u32::from_be_bytes(c.try_into().expect("four bytes")),
            None if data.len() <= at + 8 + n => 0,
            None => return Err("a PNG chunk is cut short or damaged".into()),
        };
        let mut sum = flate2::Crc::new();
        sum.update(kind);
        sum.update(body);
        if crc != sum.sum() {
            return Err("a PNG chunk is cut short or damaged".into());
        }
        match kind {
            b"IHDR" if body.len() >= 8 => {
                size = Some((
                    u32::from_be_bytes(body[..4].try_into().expect("four")),
                    u32::from_be_bytes(body[4..8].try_into().expect("four")),
                ))
            }
            b"IHDR" => return Err("a PNG with a short IHDR".into()),
            b"tEXt" if body.starts_with(b"Comment\0") => comment = Some(body[8..].iter().map(|b| char::from(*b)).collect()),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + n;
    }
    let (w, h) = size.ok_or("a PNG with no IHDR")?;
    Ok((w, h, comment))
}

// -- choosing -----------------------------------------------------------------------------

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// Publish the takes that pass into masters at `repo` or, with `own`, into the folder `out`.
/// Returns what went in and what didn't. Err when masters, a verdict list or the takedown log
/// can't be read, or masters lacks the fair-use framing.
pub fn build(work: &Path, repo: Option<&Path>, only: &[String], own: bool, out: Option<&Path>, day: &str) -> Result<Published, Error> {
    // Masters files several machines as one system, written whole: publishing one publishes all.
    let only = &family(only);
    if let Some(repo) = repo {
        if !repo.join(WITHDRAWN).is_file() {
            return Err(Error::Value(format!("{} isn't a masters checkout: it has no {WITHDRAWN}", repo.display())));
        }
    }
    if own {
        if out.is_none() {
            return Err(Error::Value("--own writes a folder of its own: name it with --out".into()));
        }
    } else if let Some(repo) = repo {
        let missing = framing(repo);
        if !missing.is_empty() {
            return Err(Error::Refused(format!(
                "masters doesn't say what the pictures are for yet ({}): its README's Fair use section (Liner Notes' docs/design/masters.md section 8) comes before any frame goes in",
                missing.join("; ")
            )));
        }
    } else {
        return Err(Error::Value("publish writes into masters: name a checkout with --repo".into()));
    }
    let root = if own { out.expect("checked").to_path_buf() } else { repo.expect("checked").to_path_buf() };
    let mut pub_ = Published { root, own, ..Published::default() };
    let excluded = exclude::set(work);
    let mut lines = verdict_lines(work, repo).map_err(Error::Value)?;
    lines.retain(|v| !excluded.contains(&v.sha1));
    let log = takedown_log(repo).map_err(Error::Value)?;
    pub_.read_withdrawn = log.is_some();
    let gone = Gone::new(log.as_deref().unwrap_or(&[]));
    let mut kept = Lists::new(work);
    let mut known_by_sys: HashMap<String, HashMap<String, String>> = HashMap::new();
    let hashes = Hashes::new(work);
    let bare = headerless(&hashes);
    let progs = hashes.programs();
    let pins = cores::pins();
    let mut adult_lines = adult::read(&work.join("adult.tsv")).map_err(Error::Value)?;
    adult_lines.retain(|a| !excluded.contains(&a.sha1));
    if let Some(first) = adult::check(&adult_lines, None).first() {
        return Err(Error::Value(format!("{}: {first}", work.join("adult.tsv").display())));
    }
    let published_adults = expand_arcade_adults(work, &adult_lines).map_err(Error::Value)?;
    // A flag on any of the machines masters files together keeps the dump's PNGs out.
    let adult_dumps: std::collections::HashSet<(String, String)> =
        published_adults.iter().map(|a| (systems::masters_id(&a.system).to_string(), a.sha1.clone())).collect();
    let rotate_lines = rotate::read(&work.join("rotate.tsv")).map_err(Error::Value)?;
    if let Some(first) = rotate::check(&rotate_lines, None).first() {
        return Err(Error::Value(format!("{}: {first}", work.join("rotate.tsv").display())));
    }
    let complete_lines = complete::read(work).map_err(Error::Value)?;
    pub_.complete = complete_lines
        .iter()
        .filter(|c| (only.is_empty() || only.contains(&c.system)) && !excluded.contains(&c.sha1))
        .map(|c| Complete { system: systems::masters_id(&c.system).to_string(), ..c.clone() })
        .collect();
    let rotate_map: HashMap<(String, String), u16> = rotate_lines.iter().map(|r| (r.key(), r.degrees)).collect();
    let mut marks: HashMap<(String, String, String, String), String> = HashMap::new();
    for v in &lines {
        marks.insert(v.key(), v.verdict.clone());
    }
    let good = |m: Option<&str>| matches!(m, Some("ok" | "best"));
    let mut pngs: BTreeMap<String, Vec<u8>> = BTreeMap::new();

    let mut owned: BTreeMap<(String, String), Option<Value>> = BTreeMap::new();
    for r in reports(work, Some(only)) {
        owned.insert((s(&r, "system").to_string(), s(&r, "sha1").to_string()), Some(r));
    }
    for key in verify::every_contributed(work, None) {
        if !owned.contains_key(&key) && (only.is_empty() || only.contains(&key.0)) {
            owned.insert(key, None);
        }
    }
    // Masters gives such a machine's verdicts back under the system it is filed under.
    for (sid, sha1) in owned.keys() {
        let lid = systems::masters_id(sid);
        if systems::FOLDED.iter().any(|(ours, _)| ours == sid) && !lines.iter().any(|v| v.system == *sid && v.sha1 == *sha1) {
            let theirs: Vec<Verdict> =
                lines.iter().filter(|v| v.system == lid && v.sha1 == *sha1).map(|v| Verdict { system: sid.clone(), ..v.clone() }).collect();
            for v in &theirs {
                marks.insert(v.key(), v.verdict.clone());
            }
            lines.extend(theirs);
        }
    }
    let mark =
        |sid: &str, sha1: &str, kind: &str, take: &str| marks.get(&(sid.into(), sha1.into(), kind.into(), take.into())).map(String::as_str);
    let mut filed: std::collections::HashSet<(String, String)> = Default::default();
    for ((sid, sha1), r) in owned {
        if systems::UNPRESSED.contains(&sid.as_str()) && !own {
            continue;
        }
        let Some(mut r) = verify::merged(work, r.as_ref(), &sid, &sha1) else { continue };
        if let Some(o) = r.as_object_mut() {
            o.entry("_day").or_insert(day.into());
        }
        let lid = if own { systems::liner_notes_id(&sid) } else { systems::masters_id(&sid) }.to_string();
        // One dump in two of the machines masters files together goes in once.
        if filed.contains(&(lid.clone(), sha1.clone())) {
            continue;
        }
        let list = |k: &str| r.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        let mut every: Vec<(String, String)> = list("takes").iter().map(|t| (s(t, "kind").to_string(), s(t, "take").to_string())).collect();
        every.extend(
            list("rejects")
                .iter()
                .chain(&list("contributed"))
                .filter(|t| good(mark(&sid, &sha1, s(t, "kind"), s(t, "take"))))
                .map(|t| (s(t, "kind").to_string(), s(t, "take").to_string())),
        );
        let refuse = |refused: &mut Vec<Refusal>, kind: &str, take: &str, why: &str| {
            refused.push([sid.clone(), sha1.clone(), kind.to_string(), take.to_string(), why.to_string()]);
        };
        let no_progs = Vec::new();
        let programs = progs.get(&sha1).unwrap_or(&no_progs);
        let bare_sha1 = bare.get(&sha1).map(String::as_str);
        if !known_by_sys.contains_key(&sid) {
            known_by_sys.insert(sid.clone(), crate::games::known_names(work, &sid).map_err(Error::Value)?);
        }
        let lst = kept.lookup(&sid, &sha1, bare_sha1, programs).or_else(|| known_by_sys[&sid].contains_key(&sha1).then_some("title-match"));
        if excluded.contains(&sha1) {
            refuse(&mut pub_.refused, "*", "*", "excluded");
            continue;
        }
        if lst.is_none() && !own {
            refuse(&mut pub_.refused, "*", "*", "unidentified");
            continue;
        }
        if gone.dump(&sid, &[Some(&sha1), bare_sha1], programs) {
            refuse(&mut pub_.refused, "*", "*", "withdrawn");
            continue;
        }
        if let Some(recipe) = r.get("recipe").filter(|v| !v.is_null()) {
            let id_ok = r.get("recipe_id").and_then(Value::as_str).is_some_and(|id| run::recipe_id(recipe).is_ok_and(|mine| mine == id));
            let pinned = pins.get(s(recipe, "core")).is_some_and(|p| p.made_for(recipe, &sid));
            if !id_ok || (!own && !pinned) {
                refuse(&mut pub_.refused, "*", "*", "unpinned");
                continue;
            }
        }
        let ranked = verdicts::ranked(&r, &lines);
        let left: std::collections::HashSet<(String, String)> =
            ranked.iter().map(|t| (s(t, "kind").to_string(), s(t, "take").to_string())).collect();
        for (kind, take) in &every {
            if !left.contains(&(kind.clone(), take.clone())) {
                refuse(&mut pub_.refused, kind, take, "verdict");
            }
        }
        let is_adult = !own && adult_dumps.contains(&(lid.clone(), sha1.clone()));
        let mut ranks: HashMap<String, usize> = HashMap::new();
        let mut formula_takes: Vec<(String, String)> = Vec::new();
        for t in &ranked {
            let (kind, take) = (s(t, "kind"), s(t, "take"));
            if !own && !good(mark(&sid, &sha1, kind, take)) {
                refuse(&mut pub_.refused, kind, take, "unreviewed");
                continue;
            }
            if gone.take(&sid, &sha1, take) {
                refuse(&mut pub_.refused, kind, take, "withdrawn");
                continue;
            }
            // The recipe that makes this take from power-on: a contributed take's own, else
            // the capture's with the presses of the line the take is on (run::take_recipe).
            let made = if truthy(t.get("by")) { t.get("recipe").cloned() } else { run::take_recipe(&r, t) };
            let Some(made) = made.filter(|m| truthy(Some(m))) else {
                refuse(&mut pub_.refused, kind, take, "no line");
                continue;
            };
            if !own && !pins.get(s(&made, "core")).is_some_and(|p| p.made_for(&made, &sid)) {
                refuse(&mut pub_.refused, kind, take, "unpinned");
                continue;
            }
            if is_adult {
                if run::recipe_id(&made).is_err() {
                    refuse(&mut pub_.refused, kind, take, "no line");
                    continue;
                }
                refuse(&mut pub_.refused, kind, take, "adult");
                formula_takes.push((kind.to_string(), take.to_string()));
                continue;
            }
            let read = std::fs::read(work.join("frames").join(&sid).join(&sha1).join(format!("{take}.png"))).map_err(|e| e.to_string());
            let Ok((data, (w, h, comment))) = read.and_then(|d| png_info(&d).map(|i| (d, i))) else {
                refuse(&mut pub_.refused, kind, take, "no frame");
                continue;
            };
            if comment.as_deref() != Some(credit(&sid, &sha1).as_str()) {
                refuse(&mut pub_.refused, kind, take, "credit");
                continue;
            }
            let (data, w, h) = match rotate_map.get(&(sid.clone(), sha1.clone())) {
                Some(&deg) => pixels::rotate_png(&data, deg).map_err(|e| Error::Value(format!("{sid}/{sha1}/{take}.png: {e}")))?,
                None => (data, w, h),
            };
            let Ok(rid) = run::recipe_id(&made) else {
                refuse(&mut pub_.refused, kind, take, "no line");
                continue;
            };
            let rank = ranks.entry(kind.to_string()).or_insert(0);
            *rank += 1;
            let sha256 = hex(&Sha256::digest(&data));
            let day_of = t.get("day").filter(|d| truthy(Some(d))).map_or_else(|| py_str(&r["_day"]), py_str);
            let by = t.get("by").filter(|b| truthy(Some(b))).map_or_else(|| "owner".to_string(), py_str);
            pub_.rows.push(Row {
                system: lid.clone(),
                sha1: sha1.clone(),
                list: lst.unwrap_or("unlisted").to_string(),
                kind: kind.to_string(),
                rank: *rank,
                take: take.to_string(),
                width: w,
                height: h,
                bytes: data.len(),
                frame: py_str(&t["frame"]),
                recipe: rid.clone(),
                by,
                day: day_of,
                sha256,
            });
            pngs.insert(format!("{lid}/{sha1}/{take}.png"), data);
            pub_.recipes.insert(rid, made);
            formula_takes.push((kind.to_string(), take.to_string()));
        }
        if !formula_takes.is_empty() {
            filed.insert((lid.clone(), sha1.clone()));
        }
        if let Some(sys) = systems::get(&sid).filter(|_| !own && !formula_takes.is_empty()) {
            if let (Some(f), _) = formula::export(sys, &sha1, std::slice::from_ref(&r), &formula_takes, day) {
                let value = serde_json::to_value(&f).map_err(|e| Error::Value(e.to_string()))?;
                pub_.formulas.insert(format!("formulas/{lid}/{sha1}.json"), (crate::json::dumps(&value, Some(1)) + "\n").into_bytes());
            }
        }
    }
    let kind_order = |k: &str| verdicts::KINDS.iter().position(|x| *x == k).unwrap_or(usize::MAX);
    pub_.rows.sort_by(|a, b| {
        (&a.system, &a.sha1, kind_order(&a.kind), a.rank, &a.take).cmp(&(&b.system, &b.sha1, kind_order(&b.kind), b.rank, &b.take))
    });
    write_refused(work, &pub_.refused).map_err(|e| Error::Value(e.to_string()))?;
    if own {
        write_own(&mut pub_, &pngs, &published_adults, &rotate_lines).map_err(|e| Error::Value(e.to_string()))?;
    } else {
        let systems: Vec<String> = if only.is_empty() {
            let mut all: Vec<String> = systems::systems().iter().map(|s| s.id.to_string()).collect();
            all.sort();
            all
        } else {
            only.to_vec()
        };
        write_masters(&mut pub_, &pngs, &lines, &published_adults, &rotate_lines, &systems).map_err(|e| Error::Value(e.to_string()))?;
    }
    Ok(pub_)
}

fn mame_machine_sha(name: &str) -> String {
    hex(&<sha1::Sha1 as sha1::Digest>::digest(format!("mame/{name}").as_bytes()))
}

/// Add Liner Notes' `sha1("mame/<parent>")` alongside each adult arcade dump's zip sha1 so
/// outward pressings can strip adult arcade metadata and flag local zips by machine name.
fn expand_arcade_adults(work: &Path, adult_lines: &[Adult]) -> Result<Vec<Adult>, String> {
    let mut unique: BTreeMap<(String, String), String> = BTreeMap::new();
    for a in adult_lines {
        unique
            .entry(a.key())
            .and_modify(|d| {
                if a.day < *d {
                    *d = a.day.clone();
                }
            })
            .or_insert_with(|| a.day.clone());
    }
    let games_path = crate::games::list_path(work, "arcade");
    if games_path.is_file() {
        let text = std::fs::read_to_string(&games_path).map_err(|e| format!("{}: {e}", games_path.display()))?;
        let mut parents: HashMap<String, String> = HashMap::new();
        for play in crate::games::read(&text).map_err(|e| format!("{}: {e}", games_path.display()))? {
            if play.known {
                for sha1 in play.sha1s {
                    parents.insert(sha1, play.game.clone());
                }
            }
        }
        for a in adult_lines.iter().filter(|a| a.system == "arcade") {
            if let Some(parent) = parents.get(&a.sha1) {
                let key = ("arcade".to_string(), mame_machine_sha(parent));
                unique
                    .entry(key)
                    .and_modify(|d| {
                        if a.day < *d {
                            *d = a.day.clone();
                        }
                    })
                    .or_insert_with(|| a.day.clone());
            }
        }
    }
    Ok(unique.into_iter().map(|((system, sha1), day)| Adult { system, sha1, day }).collect())
}

/// The systems named, with every other that masters files with one of them. None names all.
fn family(only: &[String]) -> Vec<String> {
    let named: std::collections::HashSet<&str> = only.iter().map(|s| systems::masters_id(s)).collect();
    let mut out: Vec<String> = only.to_vec();
    out.extend(
        systems::systems()
            .iter()
            .filter(|s| named.contains(systems::masters_id(s.id)) && !only.iter().any(|o| o == s.id))
            .map(|s| s.id.to_string()),
    );
    out
}

// -- writing ------------------------------------------------------------------------------

/// Write a file whole or not at all.
fn write_whole(path: &Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().expect("a folder"))?;
    let tmp = path.with_file_name(format!("{}.tmp", path.file_name().unwrap_or_default().to_string_lossy()));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

fn table(header: &str, columns: &[&str], rows: &[&Row]) -> String {
    let lines: Vec<String> = std::iter::once(header.to_string()).chain(rows.iter().map(|r| r.cells(columns))).collect();
    lines.join("\n") + "\n"
}

/// Every path under a folder, sorted as Python sorts paths.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                todo.push(p.clone());
            }
            out.push(p);
        }
    }
    out.sort();
    out
}

/// Bring masters' frames, verdicts, adult flags, and rotations of each system in `only` to what
/// was chosen: PNGs copied in (only those that differ), the ones no take names removed, the
/// manifest, verdict list, adult list, and rotate list written whole. A system with no take loses
/// its manifest and folder; a system with no adult flags or rotations loses those lists.
pub fn write_masters(
    pub_: &mut Published,
    pngs: &BTreeMap<String, Vec<u8>>,
    lines: &[Verdict],
    adult_lines: &[Adult],
    rotate_lines: &[Rotate],
    only: &[String],
) -> std::io::Result<()> {
    let root = pub_.root.clone();
    let frames = root.join("frames");
    let formulas = std::mem::take(&mut pub_.formulas);
    let complete = std::mem::take(&mut pub_.complete);
    let order: std::collections::BTreeSet<String> =
        family(only).iter().filter(|s| !systems::UNPRESSED.contains(&s.as_str())).map(|s| systems::masters_id(s).to_string()).collect();
    for lid in order {
        let folder = frames.join(&lid);
        let rows: Vec<&Row> = pub_.rows.iter().filter(|r| r.system == lid).collect();
        let want: std::collections::BTreeSet<String> = rows.iter().map(|r| format!("{lid}/{}/{}.png", r.sha1, r.take)).collect();
        if folder.is_dir() {
            for p in walk(&folder) {
                let rel = p.strip_prefix(&frames).expect("under frames").to_string_lossy().into_owned();
                let hidden = p
                    .strip_prefix(&folder)
                    .expect("under the folder")
                    .components()
                    .any(|c| c.as_os_str().to_string_lossy().starts_with('.'));
                if p.is_file() && !want.contains(&rel) && !hidden {
                    std::fs::remove_file(&p)?;
                    pub_.removed.push(format!("frames/{rel}"));
                }
            }
            let mut dirs: Vec<PathBuf> = walk(&folder).into_iter().filter(|d| d.is_dir()).collect();
            dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
            for d in dirs {
                if std::fs::read_dir(&d).is_ok_and(|mut e| e.next().is_none()) {
                    std::fs::remove_dir(&d)?;
                }
            }
        }
        for name in &want {
            let p = frames.join(name);
            if !p.is_file() || std::fs::read(&p).ok().as_deref() != Some(&pngs[name][..]) {
                write_whole(&p, &pngs[name])?;
                pub_.added.push(format!("frames/{name}"));
            }
        }
        let manifest = frames.join(format!("{lid}.tsv"));
        if !rows.is_empty() {
            write_whole(&manifest, table(&manifest_header(), &MANIFEST, &rows).as_bytes())?;
        } else if manifest.exists() {
            std::fs::remove_file(&manifest)?;
        }
        if folder.is_dir() && std::fs::read_dir(&folder).is_ok_and(|mut e| e.next().is_none()) {
            std::fs::remove_dir(&folder)?;
        }
        // The system's own line first, so a folded machine's own wins over what masters gave back.
        let mut theirs: Vec<&Verdict> = lines.iter().filter(|v| systems::masters_id(&v.system) == lid).collect();
        theirs.sort_by_key(|v| systems::liner_notes_id(&v.system) != lid);
        let mine: BTreeMap<_, Verdict> =
            theirs.into_iter().map(|v| Verdict { system: lid.clone(), ..v.clone() }).map(|v| (v.key(), v)).collect();
        let mine: Vec<Verdict> = mine.into_values().collect();
        let path = root.join("verdicts").join(format!("{lid}.tsv"));
        if !mine.is_empty() {
            let text: Vec<String> = std::iter::once(verdicts::HEADER.to_string()).chain(mine.iter().map(Verdict::line)).collect();
            write_whole(&path, (text.join("\n") + "\n").as_bytes())?;
        } else if path.exists() {
            std::fs::remove_file(&path)?;
        }
        pub_.verdicts += mine.len();
        let mut adult_mine: Vec<Adult> = adult_lines
            .iter()
            .filter(|a| systems::masters_id(&a.system) == lid)
            .map(|a| Adult { system: lid.clone(), ..a.clone() })
            .collect();
        adult_mine.sort_by_key(|a| (a.key(), a.day.clone()));
        adult_mine.dedup_by_key(|a| a.key());
        let adult_path = root.join("adult").join(format!("{lid}.tsv"));
        if !adult_mine.is_empty() {
            let text: Vec<String> = std::iter::once(adult::HEADER.to_string()).chain(adult_mine.iter().map(Adult::line)).collect();
            write_whole(&adult_path, (text.join("\n") + "\n").as_bytes())?;
        } else if adult_path.exists() {
            std::fs::remove_file(&adult_path)?;
        }
        let mut rotate_mine: Vec<Rotate> = rotate_lines
            .iter()
            .filter(|r| systems::masters_id(&r.system) == lid)
            .map(|r| Rotate { system: lid.clone(), ..r.clone() })
            .collect();
        rotate_mine.sort_by_key(Rotate::key);
        rotate_mine.dedup_by_key(|r| r.key());
        let rotate_path = root.join("rotate").join(format!("{lid}.tsv"));
        if !rotate_mine.is_empty() {
            let text: Vec<String> = std::iter::once(rotate::HEADER.to_string()).chain(rotate_mine.iter().map(Rotate::line)).collect();
            write_whole(&rotate_path, (text.join("\n") + "\n").as_bytes())?;
        } else if rotate_path.exists() {
            std::fs::remove_file(&rotate_path)?;
        }
        let formula_folder = root.join("formulas").join(&lid);
        let prefix = format!("formulas/{lid}/");
        for p in walk(&formula_folder) {
            let name = format!("{prefix}{}", p.file_name().unwrap_or_default().to_string_lossy());
            if p.is_file() && !formulas.contains_key(&name) && !name.starts_with(&format!("{prefix}.")) {
                std::fs::remove_file(&p)?;
            }
        }
        for (name, data) in formulas.iter().filter(|(n, _)| n.starts_with(&prefix)) {
            let p = root.join(name);
            if std::fs::read(&p).ok().as_deref() != Some(&data[..]) {
                write_whole(&p, data)?;
            }
        }
        if std::fs::read_dir(&formula_folder).is_ok_and(|mut e| e.next().is_none()) {
            std::fs::remove_dir(&formula_folder)?;
        }
        let mut done: Vec<&Complete> = complete.iter().filter(|c| c.system == lid).collect();
        done.sort_by(|a, b| a.sha1.cmp(&b.sha1));
        done.dedup_by(|a, b| a.sha1 == b.sha1);
        let done_path = root.join("complete").join(format!("{lid}.tsv"));
        if !done.is_empty() {
            let text: Vec<String> = std::iter::once(complete::HEADER.to_string()).chain(done.iter().map(|c| c.line())).collect();
            write_whole(&done_path, (text.join("\n") + "\n").as_bytes())?;
        } else if done_path.exists() {
            std::fs::remove_file(&done_path)?;
        }
    }
    pub_.formulas = formulas;
    pub_.complete = complete;
    Ok(())
}

/// Write the --own folder whole: into a fresh folder beside it, then moved in place.
pub fn write_own(
    pub_: &mut Published,
    pngs: &BTreeMap<String, Vec<u8>>,
    adult_lines: &[Adult],
    rotate_lines: &[Rotate],
) -> std::io::Result<()> {
    let folder = pub_.root.clone();
    let tmp = folder.with_file_name(format!("{}.tmp", folder.file_name().unwrap_or_default().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let rows: Vec<&Row> = pub_.rows.iter().collect();
    std::fs::write(tmp.join("index.tsv"), table(&index_header(), &INDEX, &rows))?;
    let published_systems: std::collections::BTreeSet<&str> = pub_.rows.iter().map(|r| r.system.as_str()).collect();
    let mut adult_mine: Vec<Adult> = adult_lines
        .iter()
        .map(|a| Adult { system: systems::liner_notes_id(&a.system).to_string(), ..a.clone() })
        .filter(|a| published_systems.contains(a.system.as_str()))
        .collect();
    adult_mine.sort_by_key(Adult::key);
    if !adult_mine.is_empty() {
        let text: Vec<String> = std::iter::once(adult::HEADER.to_string()).chain(adult_mine.iter().map(Adult::line)).collect();
        std::fs::write(tmp.join("adult.tsv"), text.join("\n") + "\n")?;
    }
    let mut rotate_mine: Vec<Rotate> = rotate_lines
        .iter()
        .map(|r| Rotate { system: systems::liner_notes_id(&r.system).to_string(), ..r.clone() })
        .filter(|r| published_systems.contains(r.system.as_str()))
        .collect();
    rotate_mine.sort_by_key(Rotate::key);
    if !rotate_mine.is_empty() {
        let text: Vec<String> = std::iter::once(rotate::HEADER.to_string()).chain(rotate_mine.iter().map(Rotate::line)).collect();
        std::fs::write(tmp.join("rotate.tsv"), text.join("\n") + "\n")?;
    }
    for (name, data) in pngs {
        let p = tmp.join(name);
        std::fs::create_dir_all(p.parent().expect("a folder"))?;
        std::fs::write(&p, data)?;
    }
    std::fs::write(tmp.join(OWN), "Built with --own: for your own Liner Notes, never for a pressing.\n")?;
    pub_.added = pngs.keys().cloned().collect();
    if folder.exists() {
        std::fs::remove_dir_all(&folder)?;
    }
    std::fs::rename(&tmp, &folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused() {
        let dir = std::env::temp_dir().join(format!("pd-refused-{}", std::process::id()));
        let row = |s: &str, why: &str| [s, "a", "title", "1", why].map(String::from);
        write_refused(&dir, &[row("nes", "no verdict"), row("gb", "unlisted")]).unwrap();
        let text = std::fs::read_to_string(dir.join("refused.tsv")).unwrap();
        assert_eq!(text, format!("{REFUSED_HEADER}\ngb\ta\ttitle\t1\tunlisted\nnes\ta\ttitle\t1\tno verdict\n"));
        assert_eq!(read_refused(&dir).unwrap(), vec![row("gb", "unlisted"), row("nes", "no verdict")]);
        write_refused(&dir, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("refused.tsv")).unwrap(), format!("{REFUSED_HEADER}\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn days_and_fair_use() {
        assert_eq!(utc_day(0), "1970-01-01");
        assert_eq!(utc_day(1_797_465_600), "2026-12-17");
        assert_eq!(utc_day(951_782_400), "2000-02-29");
        let body = fair_use_section("# M\n\n## Fair use  \n\nFor Review.\n## Next\nno\n").unwrap();
        assert_eq!(body, "\nFor Review.\n");
        assert!(fair_use_section("## Fair use, and more\n").is_none());
    }
}
