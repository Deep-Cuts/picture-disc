//! The contact sheet: a static HTML page of takes to review, and its verdicts (design section
//! 8). The page is sheet.html, built into the binary; this writes the data it shows.
//!
//! `build` writes one HTML file into the work folder: for each dump, its kept takes in rank
//! order and the takes the rules turned down (dimmed, with their reasons), each kind apart. The
//! owner marks a take good, picks the one to keep, or marks it bad with a reason, by key or by
//! click; the page keeps the marks in the browser's storage until **Save verdicts** downloads
//! them as a verdict list (verdicts.rs's format, with a `# sheet:` line naming the dumps shown).
//! No server: `picture-disc verdicts import` reads the download into the work folder's
//! verdicts.tsv, where `make check` and publishing read them.
//!
//! The page opens in a quick view, one game at a time (G marks its kept takes good, B bad, and
//! it moves on), and draws the whole sheet only as it scrolls, so a whole system's sheet opens
//! at once (docs/review.md).
//!
//! The frames stay where capture wrote them; the page names them by relative path, so it opens
//! from the work folder and stays small for a whole library. The verdicts already in
//! verdicts.tsv are written into the page, so a sheet opens with what was marked before. So are those
//! in suggestions.tsv (the same lines, an agent's picks: docs/suggestions.md): the quick view puts a game
//! nobody has marked in the buckets they say, and only Done makes them marks.
//!
//! `--sample` draws dumps by a seed with the binary's own generator. The sheet's `# sheet:` line
//! lists the dumps shown, so nothing depends on drawing the same ones again.

use std::collections::{BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::adult::{self, Adult};
use crate::json::{dumps_with, Dumps};
use crate::library::Hashes;
use crate::rotate::{self, Rotate};
use crate::takes::truthy;
use crate::verdicts::{self, Verdict};
use crate::verify;

/// The page, with `__STYLE__`, `__TITLE__`, and `__DATA__` to fill.
pub const TEMPLATE: &str = include_str!("sheet.html");
pub const STYLE: &str = include_str!("sheet.css");

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// Every captured dump's report with takes (or rejects) in the work folder, with the takes
/// contributors sent for it (verify::merged), and a dump with only those, by name.
pub fn reports(work: &Path, system: Option<&str>) -> Vec<Value> {
    let mut out: Vec<((String, String), Value)> = Vec::new();
    let mut at: HashMap<(String, String), usize> = HashMap::new();
    let mut put = |out: &mut Vec<((String, String), Value)>, key: (String, String), r: Value| match at.get(&key) {
        Some(&i) => out[i].1 = r,
        None => {
            at.insert(key.clone(), out.len());
            out.push((key, r));
        }
    };
    for r in read_all(&report_paths(work, system)) {
        if truthy(r.get("ok")) && (truthy(r.get("takes")) || truthy(r.get("rejects"))) {
            let (Some(s), Some(h)) = (r.get("system").and_then(Value::as_str), r.get("sha1").and_then(Value::as_str)) else { continue };
            put(&mut out, (s.to_string(), h.to_string()), r);
        }
    }
    let mut hashes: Option<Hashes> = None;
    for key in verify::every_contributed(work, system) {
        let have = out.iter().find(|(k, _)| *k == key).map(|(_, r)| r.clone());
        if have.is_none() && hashes.is_none() {
            hashes = Some(Hashes::new(work));
        }
        let Some(mut r) = verify::merged(work, have.as_ref(), &key.0, &key.1) else { continue };
        if !truthy(r.get("name")) {
            if let Some(h) = &hashes {
                let name = h.sha1(&key.1).first().map(|p| Path::new(p).file_name().unwrap_or_default().to_string_lossy().into_owned());
                r["name"] = name.unwrap_or_default().into();
            }
        }
        put(&mut out, key, r);
    }
    let mut rs: Vec<Value> = out.into_iter().map(|(_, r)| r).collect();
    rs.sort_by_key(|r| (text(r, "name").to_lowercase(), text(r, "system").to_string(), text(r, "sha1").to_string()));
    rs
}

/// The reports at these paths that read, in their order, without the timeline: no page shows it,
/// and it is two thirds of a file. Read at once, as a page of 4,000 games is 360 MB of them.
fn read_all(paths: &[PathBuf]) -> Vec<Value> {
    let read = |p: &PathBuf| Some(serde_json::from_slice::<Shown>(&std::fs::read(p).ok()?).ok()?.0);
    let hands = std::thread::available_parallelism().map_or(1, usize::from).min(8);
    let share = paths.len().div_ceil(hands).max(1);
    std::thread::scope(|s| {
        let all: Vec<_> = paths.chunks(share).map(|c| s.spawn(move || c.iter().filter_map(read).collect::<Vec<_>>())).collect();
        all.into_iter().flat_map(|t| t.join().expect("a report is read or left out")).collect()
    })
}

/// A report as a page needs it: every field but the timeline, which is passed over unread.
struct Shown(Value);

impl<'de> serde::Deserialize<'de> for Shown {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Shown, D::Error> {
        struct Fields;
        impl<'de> serde::de::Visitor<'de> for Fields {
            type Value = Shown;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a report")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Shown, A::Error> {
                let mut out = Map::new();
                while let Some(k) = map.next_key::<String>()? {
                    if k == "timeline" {
                        map.next_value::<serde::de::IgnoredAny>()?;
                    } else {
                        out.insert(k, map.next_value()?);
                    }
                }
                Ok(Shown(Value::Object(out)))
            }
        }
        from.deserialize_map(Fields)
    }
}

/// takes/<system or every system>/*/*.json, sorted as Python sorts paths.
pub fn report_paths(work: &Path, system: Option<&str>) -> Vec<PathBuf> {
    let root = work.join("takes");
    let systems: Vec<PathBuf> = match system {
        Some(s) => vec![root.join(s)],
        None => dirs(&root),
    };
    let mut out = Vec::new();
    for s in systems {
        for d in dirs(&s) {
            let Ok(entries) = std::fs::read_dir(&d) else { continue };
            out.extend(entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")));
        }
    }
    out.sort();
    out
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(p).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

fn take(t: &Value, src: String, size: Option<(u64, u64)>, base: (u64, u64)) -> Value {
    let mut out = Map::new();
    for k in ["kind", "take", "frame", "line"] {
        out.insert(k.into(), t.get(k).cloned().unwrap_or(Value::Null));
    }
    out.insert("src".into(), src.into());
    if let Some((w, h)) = size.filter(|&sz| sz != base) {
        out.insert("w".into(), w.into());
        out.insert("h".into(), h.into());
    }
    if let Some(rank) = t.get("rank") {
        out.insert("rank".into(), rank.clone());
    } else if truthy(t.get("by")) {
        out.insert("by".into(), t["by"].clone());
    } else {
        let reasons = t
            .get("reasons")
            .filter(|r| truthy(Some(r)))
            .cloned()
            .unwrap_or_else(|| json!([t.get("reason").cloned().unwrap_or(Value::Null)]));
        out.insert("reasons".into(), reasons);
    }
    for k in ["how", "source", "score"] {
        if let Some(v) = t.get(k).filter(|v| !v.is_null()) {
            out.insert(k.into(), v.clone());
        }
    }
    Value::Object(out)
}

/// A path made absolute with its symlinks resolved as far as it exists (Path.resolve()).
pub fn resolve(p: &Path) -> PathBuf {
    if let Ok(c) = p.canonicalize() {
        return c;
    }
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => {
                out.push(c);
                if let Ok(real) = out.canonicalize() {
                    out = real;
                }
            }
        }
    }
    out
}

/// os.path.relpath(path, start) for two absolute paths, with / between parts.
pub fn relpath(path: &Path, start: &Path) -> String {
    let a: Vec<Component> = path.components().collect();
    let b: Vec<Component> = start.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = vec!["..".to_string(); b.len() - common];
    parts.extend(a[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

/// A page's id: the time and eight random hex digits.
fn page_id() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let mut bytes = [0u8; 4];
    let random = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes));
    if random.is_err() {
        bytes = Rng::new(None).draw().to_le_bytes()[..4].try_into().expect("four bytes");
    }
    format!("{}-{}", now.as_secs(), crate::pixels::hex(&bytes))
}

/// Verdicts on the dumps shown, by "system:sha1:kind:take", as the page holds its marks.
pub fn keyed(lines: &[Verdict], shown: &BTreeSet<(&str, &str)>) -> Map<String, Value> {
    let mut out = Map::new();
    for v in lines.iter().filter(|v| shown.contains(&(v.system.as_str(), v.sha1.as_str()))) {
        let key = [&v.system, &v.sha1, &v.kind, &v.take].map(String::as_str).join(":");
        out.insert(key, json!({"verdict": v.verdict, "reason": v.reason, "ref": v.r#ref, "day": v.day}));
    }
    out
}

/// Adult flags on the dumps shown, sorted as "system:sha1".
fn keyed_adult(entries: &[Adult], shown: &BTreeSet<(&str, &str)>) -> Vec<String> {
    entries
        .iter()
        .filter(|a| shown.contains(&(a.system.as_str(), a.sha1.as_str())))
        .map(|a| format!("{}:{}", a.system, a.sha1))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Display rotations on the dumps shown, by "system:sha1" -> degrees.
fn keyed_rotate(entries: &[Rotate], shown: &BTreeSet<(&str, &str)>) -> Map<String, Value> {
    let mut out = Map::new();
    for r in entries.iter().filter(|r| shown.contains(&(r.system.as_str(), r.sha1.as_str()))) {
        out.insert(format!("{}:{}", r.system, r.sha1), json!(r.degrees));
    }
    out
}

fn data_with(
    work: &Path,
    out: &Path,
    picked: &[Value],
    marks: &[Verdict],
    adult_entries: &[Adult],
    rotate_entries: &[Rotate],
    sample: bool,
) -> Value {
    let shown: BTreeSet<(&str, &str)> = picked.iter().map(|r| (text(r, "system"), text(r, "sha1"))).collect();
    let root = resolve(work);
    let from = out.parent().unwrap_or(Path::new("/"));
    let mut dumps = Vec::new();
    for r in picked {
        let frames = root.join("frames").join(text(r, "system")).join(text(r, "sha1"));
        let rel = relpath(&frames, from);
        let list = |k: &str| r.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
        let kept = list("takes");
        let mut rejects = list("rejects");
        let score = |t: &Value| t.get("score").filter(|s| truthy(Some(s))).and_then(Value::as_f64).unwrap_or(0.0);
        rejects.sort_by(|a, b| (text(a, "kind") != "title").cmp(&(text(b, "kind") != "title")).then((-score(a)).total_cmp(&-score(b))));
        let sent = list("contributed");
        let frame_sizes: HashMap<&str, (u64, u64)> = r
            .get("frames")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|f| Some((f.get("take")?.as_str()?, (f.get("width")?.as_u64()?, f.get("height")?.as_u64()?))))
            .collect();
        let av = r.get("av").filter(|a| truthy(Some(a))).cloned().unwrap_or(json!({}));
        let or = |k: &str, d: Value| av.get(k).cloned().unwrap_or(d);
        let fallback = (or("width", 256.into()).as_u64().unwrap_or(256), or("height", 240.into()).as_u64().unwrap_or(240));
        let base = kept.iter().chain(&rejects).chain(&sent).find_map(|t| frame_sizes.get(text(t, "take")).copied()).unwrap_or(fallback);
        let takes: Vec<Value> = kept
            .iter()
            .chain(&rejects)
            .chain(&sent)
            .map(|t| take(t, format!("{rel}/{}.png", text(t, "take")), frame_sizes.get(text(t, "take")).copied(), base))
            .collect();
        dumps.push(json!({"system": r["system"], "sha1": r["sha1"], "name": r.get("name").filter(|n| truthy(Some(n))).cloned().unwrap_or("".into()),
                          "w": base.0, "h": base.1, "fps": or("fps", 60.into()), "takes": takes}));
    }
    let systems: BTreeSet<&str> = dumps.iter().map(|d| d["system"].as_str().unwrap_or("")).collect();
    let marked = keyed(marks, &shown);
    let adult = keyed_adult(adult_entries, &shown);
    let rotate = keyed_rotate(rotate_entries, &shown);
    json!({"id": page_id(), "header": verdicts::HEADER, "sample": sample, "systems": systems, "dumps": dumps, "marks": marked, "adult": adult, "rotate": rotate})
}

/// What the page shows: the dumps, their takes with each frame's path from the page, and the
/// marks, adult flags, and rotations so far on them. `out` is the page's resolved path.
pub fn data(work: &Path, out: &Path, picked: &[Value], marks: &[Verdict], sample: bool) -> Value {
    let adult_entries = adult::read(&work.join("adult.tsv")).unwrap_or_default();
    let rotate_entries = rotate::read(&work.join("rotate.tsv")).unwrap_or_default();
    data_with(work, out, picked, marks, &adult_entries, &rotate_entries, sample)
}

/// A small generator for `--sample` (splitmix64): the same seed, the same sample.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: Option<i64>) -> Rng {
        Rng(match seed {
            Some(s) => s as u64,
            None => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                now.as_nanos() as u64 ^ (u64::from(std::process::id()) << 32)
            }
        })
    }

    pub fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// `k` of the indices 0..n, drawn without repeats.
    pub fn sample(&mut self, n: usize, k: usize) -> BTreeSet<usize> {
        let mut pool: Vec<usize> = (0..n).collect();
        for i in 0..k.min(n) {
            let j = i + (self.draw() % (n - i) as u64) as usize;
            pool.swap(i, j);
        }
        pool.truncate(k.min(n));
        pool.into_iter().collect()
    }
}

/// The page itself. `live` is one picture-disc review serves: it sends each game's marks back as they
/// are made, so its id is its system's and stays the same each time it is loaded.
pub fn html(
    work: &Path,
    out: &Path,
    system: Option<&str>,
    picked: &[Value],
    sample: bool,
    live: bool,
    id_suffix: Option<&str>,
) -> Result<String, String> {
    let lines = |name: &str| {
        let path = work.join(name);
        if path.is_file() {
            verdicts::read(&path)
        } else {
            Ok(Vec::new())
        }
    };
    let adult_entries = adult::read(&work.join("adult.tsv"))?;
    let rotate_entries = rotate::read(&work.join("rotate.tsv"))?;
    let mut page = data_with(work, out, picked, &lines("verdicts.tsv")?, &adult_entries, &rotate_entries, sample);
    let shown: BTreeSet<(&str, &str)> = picked.iter().map(|r| (text(r, "system"), text(r, "sha1"))).collect();
    page["suggest"] = keyed(&lines("suggestions.tsv")?, &shown).into();
    if live {
        let base = format!("live-{}", system.unwrap_or("all"));
        page["id"] = match id_suffix {
            Some(s) => format!("{base}-{s}"),
            None => base,
        }
        .into();
        page["live"] = true.into();
    }
    let blob = dumps_with(&page, Dumps { compact: true, ..Dumps::default() }).replace("</", "<\\/");
    let title = format!("Picture Disc contact sheet: {}", system.unwrap_or("every system"));
    Ok(TEMPLATE.replace("__STYLE__", STYLE).replace("__TITLE__", &title).replace("__DATA__", &blob))
}

/// Write the contact sheet; returns its path and how many dumps it shows. `sample` picks
/// that many dumps at random (the 200-take check before a first release); `by_game` shows a game's
/// best copy, not every file (games::one_a_game). Err for a verdicts.tsv or games list it can't read.
pub fn build(
    work: &Path,
    system: Option<&str>,
    sample: Option<usize>,
    out: Option<&Path>,
    seed: Option<i64>,
    by_game: bool,
) -> Result<(PathBuf, usize), String> {
    let mut picked = reports(work, system);
    if by_game {
        picked = crate::games::one_a_game(picked, work)?;
    }
    if let Some(k) = sample.filter(|k| *k < picked.len()) {
        let keep = Rng::new(seed).sample(picked.len(), k);
        picked = picked.into_iter().enumerate().filter(|(i, _)| keep.contains(i)).map(|(_, r)| r).collect();
    }
    let out = match out {
        Some(o) => o.to_path_buf(),
        None => work.join(format!("sheet-{}{}.html", system.unwrap_or("all"), if sample.is_some_and(|k| k > 0) { "-sample" } else { "" })),
    };
    let html = html(work, &resolve(&out), system, &picked, sample.is_some(), false, None)?;
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, html).map_err(|e| e.to_string())?;
    Ok((out, picked.len()))
}

/// The data a written sheet holds, for comparing two sheets (parity) and for tests.
pub fn page_data(html: &str) -> Option<Value> {
    let start = html.find("<script id=\"data\" type=\"application/json\">")? + "<script id=\"data\" type=\"application/json\">".len();
    let end = start + html[start..].find("</script>")?;
    serde_json::from_str(&html[start..end]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(relpath(Path::new("/w/frames/nes/a"), Path::new("/w")), "frames/nes/a");
        assert_eq!(relpath(Path::new("/w/frames/gb/a"), Path::new("/w/elsewhere")), "../frames/gb/a");
        assert_eq!(relpath(Path::new("/w"), Path::new("/w")), ".");
        let mut r = Rng::new(Some(3));
        let a = r.sample(10, 4);
        assert_eq!((a.len(), a, Rng::new(Some(3)).sample(10, 4).len()), (4, Rng::new(Some(3)).sample(10, 4), 4));
        assert_eq!(Rng::new(Some(1)).sample(3, 5).len(), 3);
    }

    #[test]
    fn reports_come_in_order_and_without_the_timeline() {
        let work = std::env::temp_dir().join(format!("pd-sheet-reports-{}", std::process::id()));
        for n in 0..40 {
            let sha1 = format!("{n:040x}");
            let dir = work.join("takes/gb").join(&sha1[..2]);
            std::fs::create_dir_all(&dir).unwrap();
            let body = match n {
                7 => "{\"ok\": true, \"takes\": [".to_string(), // cut short
                8 => "[1, 2]".to_string(),
                _ => json!({"ok": n != 9, "system": "gb", "sha1": sha1, "name": format!("Game {:02}", 39 - n), "timeline": [[1, 2]], "takes": [{"take": "a"}]})
                    .to_string(),
            };
            std::fs::write(dir.join(format!("{sha1}.json")), body).unwrap();
        }
        let got = reports(&work, Some("gb"));
        std::fs::remove_dir_all(&work).unwrap();
        let names: Vec<&str> = got.iter().map(|r| text(r, "name")).collect();
        let want: Vec<String> = (0..40).filter(|n| ![30, 31, 32].contains(n)).map(|n| format!("Game {n:02}")).collect();
        assert_eq!(names, want);
        assert!(got.iter().all(|r| r.get("timeline").is_none() && r["takes"][0]["take"] == "a"));
    }
}
