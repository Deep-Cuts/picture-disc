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

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Map, Value};

use crate::adult::{self, Adult};
use crate::library::Hashes;
use crate::rotate::{self, Rotate};
use crate::takes::truthy;
use crate::verdicts::{self, Verdict};
use crate::verify;

/// Verdicts indexed by `system -> sha1 -> Vec<Verdict>`.
pub type MarksBySys = HashMap<String, Arc<HashMap<String, Vec<Verdict>>>>;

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

/// A report as a page needs it: only the fields a contact sheet reads; everything else
/// (timeline, walk, lines, recipe, picks, facts, parts) is passed over unread.
struct Shown(Value);

/// JSON object key that borrows from byte slices when possible and falls back to owned strings
/// for `serde_json::from_value` or escaped keys.
struct Key<'de>(Cow<'de, str>);

impl<'de> Deserialize<'de> for Key<'de> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Key<'de>, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Key<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a string key")
            }
            fn visit_borrowed_str<E: serde::de::Error>(self, v: &'de str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Borrowed(v)))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Owned(v.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Owned(v)))
            }
        }
        d.deserialize_str(V)
    }
}

fn visit_filtered_object<'de, A: serde::de::MapAccess<'de>>(mut map: A, keep: impl Fn(&str) -> bool) -> Result<Value, A::Error> {
    let mut out = Map::new();
    while let Some(k) = map.next_key::<Key<'de>>()? {
        if keep(&k.0) {
            out.insert(k.0.into_owned(), map.next_value()?);
        } else {
            map.next_value::<serde::de::IgnoredAny>()?;
        }
    }
    Ok(Value::Object(out))
}

struct FilteredObj(fn(&str) -> bool);

impl<'de> serde::de::DeserializeSeed<'de> for FilteredObj {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        struct V(fn(&str) -> bool);
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Value;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object or null")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Value, A::Error> {
                visit_filtered_object(map, self.0)
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Value, E> {
                Ok(Value::Bool(v))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Value, E> {
                Ok(v.into())
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Value, E> {
                Ok(v.into())
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Value, E> {
                Ok(serde_json::Number::from_f64(v).map_or(Value::Null, Value::Number))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Value, E> {
                Ok(Value::String(v.to_string()))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
                let mut out = Vec::new();
                while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    out.push(Value::Null);
                }
                Ok(Value::Array(out))
            }
        }
        d.deserialize_any(V(self.0))
    }
}

struct FilteredArray(fn(&str) -> bool);

impl<'de> serde::de::DeserializeSeed<'de> for FilteredArray {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        struct V(fn(&str) -> bool);
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Value;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an array or null")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element_seed(FilteredObj(self.0))? {
                    out.push(v);
                }
                Ok(Value::Array(out))
            }
        }
        d.deserialize_any(V(self.0))
    }
}

fn keep_av_field(k: &str) -> bool {
    matches!(k, "width" | "height" | "fps")
}

fn keep_frame_field(k: &str) -> bool {
    matches!(k, "take" | "width" | "height")
}

fn keep_take_field(k: &str) -> bool {
    matches!(k, "kind" | "take" | "frame" | "line" | "rank" | "by" | "reason" | "reasons" | "how" | "source" | "score")
}

impl<'de> Deserialize<'de> for Shown {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Shown, D::Error> {
        struct Fields;
        impl<'de> serde::de::Visitor<'de> for Fields {
            type Value = Shown;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a report")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Shown, A::Error> {
                let mut out = Map::new();
                while let Some(k) = map.next_key::<Key<'de>>()? {
                    match k.0.as_ref() {
                        "ok" | "system" | "sha1" | "name" => {
                            out.insert(k.0.into_owned(), map.next_value()?);
                        }
                        "av" => {
                            out.insert(k.0.into_owned(), map.next_value_seed(FilteredObj(keep_av_field))?);
                        }
                        "frames" => {
                            out.insert(k.0.into_owned(), map.next_value_seed(FilteredArray(keep_frame_field))?);
                        }
                        "takes" | "rejects" | "contributed" => {
                            out.insert(k.0.into_owned(), map.next_value_seed(FilteredArray(keep_take_field))?);
                        }
                        _ => {
                            map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(Shown(Value::Object(out)))
            }
        }
        from.deserialize_map(Fields)
    }
}

/// Compact representation of a take (kept, rejected, or contributed) for the review server cache.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlimTake {
    pub kind: Option<String>,
    pub take: Option<String>,
    pub frame: Option<i64>,
    pub line: Option<String>,
    pub rank: Option<i64>,
    pub by: Option<String>,
    pub reason: Option<String>,
    pub reasons: Vec<String>,
    pub how: Option<String>,
    pub source: Option<String>,
    pub score: Option<f64>,
}

impl SlimTake {
    pub fn from_value(v: &Value) -> SlimTake {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
        let reasons = v
            .get("reasons")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        SlimTake {
            kind: s("kind"),
            take: s("take"),
            frame: v.get("frame").and_then(Value::as_i64),
            line: s("line"),
            rank: v.get("rank").and_then(Value::as_i64),
            by: s("by"),
            reason: s("reason"),
            reasons,
            how: s("how"),
            source: s("source"),
            score: v.get("score").and_then(Value::as_f64),
        }
    }
}

impl<'de> Deserialize<'de> for SlimTake {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<SlimTake, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = SlimTake;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a take object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<SlimTake, A::Error> {
                let mut t = SlimTake::default();
                while let Some(k) = map.next_key::<Key<'de>>()? {
                    match k.0.as_ref() {
                        "kind" => t.kind = map.next_value::<Option<String>>()?,
                        "take" => t.take = map.next_value::<Option<String>>()?,
                        "frame" => t.frame = map.next_value::<Option<i64>>()?,
                        "line" => t.line = map.next_value::<Option<String>>()?,
                        "rank" => t.rank = map.next_value::<Option<i64>>()?,
                        "by" => t.by = map.next_value::<Option<String>>()?,
                        "reason" => t.reason = map.next_value::<Option<String>>()?,
                        "reasons" => t.reasons = map.next_value_seed(OptStringVec)?,
                        "how" => t.how = map.next_value::<Option<String>>()?,
                        "source" => t.source = map.next_value::<Option<String>>()?,
                        "score" => t.score = map.next_value::<Option<f64>>()?,
                        _ => {
                            map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(t)
            }
        }
        d.deserialize_map(V)
    }
}

struct OptStringVec;

impl<'de> serde::de::DeserializeSeed<'de> for OptStringVec {
    type Value = Vec<String>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Vec<String>, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Vec<String>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of strings or null")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Vec<String>, E> {
                Ok(Vec::new())
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<String>, A::Error> {
                let mut out = Vec::new();
                while let Some(item) = seq.next_element::<Option<String>>()? {
                    if let Some(s) = item {
                        out.push(s);
                    }
                }
                Ok(out)
            }
        }
        d.deserialize_any(V)
    }
}

struct OptTakeVec;

impl<'de> serde::de::DeserializeSeed<'de> for OptTakeVec {
    type Value = Vec<SlimTake>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Vec<SlimTake>, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Vec<SlimTake>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of takes or null")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Vec<SlimTake>, E> {
                Ok(Vec::new())
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<SlimTake>, A::Error> {
                let mut out = Vec::new();
                while let Some(t) = seq.next_element::<SlimTake>()? {
                    out.push(t);
                }
                Ok(out)
            }
        }
        d.deserialize_any(V)
    }
}

struct OptFrameSizes;

impl<'de> serde::de::DeserializeSeed<'de> for OptFrameSizes {
    type Value = Vec<(String, u64, u64)>;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Vec<(String, u64, u64)>, D::Error> {
        struct FrameSize(Option<(String, u64, u64)>);
        impl<'de> Deserialize<'de> for FrameSize {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<FrameSize, D::Error> {
                struct FV;
                impl<'de> serde::de::Visitor<'de> for FV {
                    type Value = FrameSize;
                    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                        f.write_str("a frame object")
                    }
                    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<FrameSize, A::Error> {
                        let mut take = None;
                        let mut width = None;
                        let mut height = None;
                        while let Some(k) = map.next_key::<Key<'de>>()? {
                            match k.0.as_ref() {
                                "take" => take = map.next_value::<Option<String>>()?,
                                "width" => width = map.next_value::<Option<u64>>()?,
                                "height" => height = map.next_value::<Option<u64>>()?,
                                _ => {
                                    map.next_value::<serde::de::IgnoredAny>()?;
                                }
                            }
                        }
                        Ok(FrameSize(match (take, width, height) {
                            (Some(t), Some(w), Some(h)) => Some((t, w, h)),
                            _ => None,
                        }))
                    }
                }
                d.deserialize_map(FV)
            }
        }
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Vec<(String, u64, u64)>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list of frames or null")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Vec<(String, u64, u64)>, E> {
                Ok(Vec::new())
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<(String, u64, u64)>, A::Error> {
                let mut out = Vec::new();
                while let Some(f) = seq.next_element::<FrameSize>()? {
                    if let Some(sz) = f.0 {
                        out.push(sz);
                    }
                }
                Ok(out)
            }
        }
        d.deserialize_any(V)
    }
}

struct OptAv;

impl<'de> serde::de::DeserializeSeed<'de> for OptAv {
    type Value = (Option<u64>, Option<u64>, Option<serde_json::Number>);
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = (Option<u64>, Option<u64>, Option<serde_json::Number>);
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an av object or null")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok((None, None, None))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let (mut w, mut h, mut fps) = (None, None, None);
                while let Some(k) = map.next_key::<Key<'de>>()? {
                    match k.0.as_ref() {
                        "width" => w = map.next_value::<Option<u64>>()?,
                        "height" => h = map.next_value::<Option<u64>>()?,
                        "fps" => fps = map.next_value::<Option<serde_json::Number>>()?,
                        _ => {
                            map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok((w, h, fps))
            }
        }
        d.deserialize_any(V)
    }
}

/// Compact representation of a capture report for the review server and board cache.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlimReport {
    pub ok: bool,
    pub error: Option<String>,
    pub system: String,
    pub sha1: String,
    pub name: String,
    pub av_width: Option<u64>,
    pub av_height: Option<u64>,
    pub av_fps: Option<serde_json::Number>,
    pub takes: Vec<SlimTake>,
    pub rejects: Vec<SlimTake>,
    pub contributed: Vec<SlimTake>,
    pub frame_sizes: Vec<(String, u64, u64)>,
}

impl SlimReport {
    pub fn frame_size(&self, take: &str) -> Option<(u64, u64)> {
        self.frame_sizes.iter().find(|(t, _, _)| t == take).map(|&(_, w, h)| (w, h))
    }
}

impl<'de> Deserialize<'de> for SlimReport {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<SlimReport, D::Error> {
        struct Fields;
        impl<'de> serde::de::Visitor<'de> for Fields {
            type Value = SlimReport;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a report")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<SlimReport, A::Error> {
                let mut r = SlimReport::default();
                while let Some(k) = map.next_key::<Key<'de>>()? {
                    match k.0.as_ref() {
                        "ok" => r.ok = map.next_value::<Option<bool>>()?.unwrap_or(false),
                        "error" => r.error = map.next_value::<Option<String>>()?,
                        "system" => r.system = map.next_value::<Option<String>>()?.unwrap_or_default(),
                        "sha1" => r.sha1 = map.next_value::<Option<String>>()?.unwrap_or_default(),
                        "name" => r.name = map.next_value::<Option<String>>()?.unwrap_or_default(),
                        "av" => {
                            let (w, h, fps) = map.next_value_seed(OptAv)?;
                            r.av_width = w;
                            r.av_height = h;
                            r.av_fps = fps;
                        }
                        "takes" => r.takes = map.next_value_seed(OptTakeVec)?,
                        "rejects" => r.rejects = map.next_value_seed(OptTakeVec)?,
                        "contributed" => r.contributed = map.next_value_seed(OptTakeVec)?,
                        "frames" => r.frame_sizes = map.next_value_seed(OptFrameSizes)?,
                        _ => {
                            map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(r)
            }
        }
        d.deserialize_map(Fields)
    }
}

/// Read a single report JSON straight into `SlimReport`, skipping unused fields.
pub fn read_slim_report(path: &Path) -> Option<SlimReport> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice::<SlimReport>(&bytes).ok()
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

/// Identification source and matched name for a dump from `lists/` and `games/<system>.tsv`.
#[derive(Clone, Debug, Default)]
pub struct Ident {
    pub list: Option<&'static str>,
    pub matched: Option<String>,
}

/// Look up identification metadata (`list` source and matched game name) for every dump in `keys`.
pub fn identify_dumps(work: &Path, keys: &BTreeSet<(String, String)>) -> HashMap<(String, String), Ident> {
    let mut kept = crate::lists::Lists::new(work);
    let hashes = Hashes::new(work);
    let bare = crate::publish::headerless(&hashes);
    let progs = hashes.programs();
    let no_progs = Vec::new();
    let mut has_lists: HashMap<String, bool> = HashMap::new();
    let mut known_by_sys: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut out = HashMap::new();
    for (sid, sha1) in keys {
        let listed = *has_lists.entry(sid.clone()).or_insert_with(|| kept.read(sid));
        if !known_by_sys.contains_key(sid) {
            known_by_sys.insert(sid.clone(), crate::games::known_names(work, sid).unwrap_or_default());
        }
        let known = &known_by_sys[sid];
        let matched = known.get(sha1).cloned();
        let programs = progs.get(sha1).unwrap_or(&no_progs);
        let bare_sha1 = bare.get(sha1).map(String::as_str);
        let src = kept.lookup(sid, sha1, bare_sha1, programs).or_else(|| matched.is_some().then_some("title-match"));
        let list = src.or_else(|| (listed || !known.is_empty()).then_some("unidentified"));
        if list.is_some() || matched.is_some() {
            out.insert((sid.clone(), sha1.clone()), Ident { list, matched });
        }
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
    let owned_keys: BTreeSet<(String, String)> = shown.iter().map(|(s, h)| ((*s).to_string(), (*h).to_string())).collect();
    let idents = identify_dumps(work, &owned_keys);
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
        let sys = text(r, "system");
        let sha = text(r, "sha1");
        let raw_name = r.get("name").filter(|n| truthy(Some(n))).and_then(Value::as_str).unwrap_or("");
        let orig_file = r.get("file").filter(|n| truthy(Some(n))).and_then(Value::as_str).unwrap_or(raw_name);
        let ident = idents.get(&(sys.to_string(), sha.to_string()));
        let matched = ident.and_then(|i| i.matched.as_deref());
        let name = if matched.is_some() && orig_file == raw_name { matched.unwrap_or(raw_name) } else { raw_name };
        let mut entry = json!({"system": r["system"], "sha1": r["sha1"], "name": name,
                               "w": base.0, "h": base.1, "fps": or("fps", 60.into()), "takes": takes});
        if let Some(list) = ident.and_then(|i| i.list) {
            entry["list"] = list.into();
        }
        if matched.is_some() && !orig_file.is_empty() && orig_file != name {
            entry["file"] = orig_file.into();
        }
        dumps.push(entry);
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
    let blob = serde_json::to_string(&page).expect("page JSON serializes").replace("</", "<\\/");
    let title = format!("Picture Disc contact sheet: {}", system.unwrap_or("every system"));
    Ok(TEMPLATE.replace("__STYLE__", STYLE).replace("__TITLE__", &title).replace("__DATA__", &blob))
}

struct SrcOut<'a> {
    rel: &'a str,
    take: &'a str,
}

impl Serialize for SrcOut<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&format_args!("{}/{}.png", self.rel, self.take))
    }
}

enum ReasonsOut<'a> {
    Many(&'a [String]),
    Single(Option<&'a str>),
}

impl Serialize for ReasonsOut<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match *self {
            ReasonsOut::Many(list) => {
                let mut seq = s.serialize_seq(Some(list.len()))?;
                for r in list {
                    seq.serialize_element(r)?;
                }
                seq.end()
            }
            ReasonsOut::Single(r) => {
                let mut seq = s.serialize_seq(Some(1))?;
                seq.serialize_element(&r)?;
                seq.end()
            }
        }
    }
}

#[derive(Serialize)]
struct TakeOut<'a> {
    kind: Option<&'a str>,
    take: Option<&'a str>,
    frame: Option<i64>,
    line: Option<&'a str>,
    src: SrcOut<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    w: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    h: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rank: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    by: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasons: Option<ReasonsOut<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    how: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    score: Option<f64>,
}

#[derive(Serialize)]
struct DumpOut<'a> {
    system: &'a str,
    sha1: &'a str,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    list: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<&'a str>,
    w: u64,
    h: u64,
    fps: FpsOut<'a>,
    takes: Vec<TakeOut<'a>>,
}

struct FpsOut<'a>(Option<&'a serde_json::Number>);

impl Serialize for FpsOut<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Some(n) => n.serialize(s),
            None => s.serialize_u64(60),
        }
    }
}

#[derive(Serialize)]
struct VerdictOut<'a> {
    verdict: &'a str,
    reason: &'a str,
    #[serde(rename = "ref")]
    r#ref: &'a str,
    day: &'a str,
}

#[derive(Serialize)]
struct PageOut<'a> {
    id: String,
    header: &'a str,
    sample: bool,
    systems: BTreeSet<&'a str>,
    dumps: Vec<DumpOut<'a>>,
    marks: BTreeMap<String, VerdictOut<'a>>,
    adult: Vec<String>,
    rotate: BTreeMap<String, u16>,
    suggest: BTreeMap<String, VerdictOut<'a>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    live: bool,
}

fn keyed_slim<'a>(picked: &'a [(&'a SlimReport, Option<&'a str>)], by_sys: &'a MarksBySys) -> BTreeMap<String, VerdictOut<'a>> {
    let mut out = BTreeMap::new();
    for (r, _) in picked {
        let Some(mine) = by_sys.get(&r.system).and_then(|m| m.get(&r.sha1)) else { continue };
        for v in mine {
            let key = format!("{}:{}:{}:{}", v.system, v.sha1, v.kind, v.take);
            out.insert(key, VerdictOut { verdict: &v.verdict, reason: &v.reason, r#ref: &v.r#ref, day: &v.day });
        }
    }
    out
}

/// Build the contact sheet HTML directly from cached `SlimReport`s and indexed maps without
/// materializing intermediate `serde_json::Value` trees.
#[allow(clippy::too_many_arguments)]
pub fn html_slim(
    work: &Path,
    out: &Path,
    system: Option<&str>,
    picked: &[(&SlimReport, Option<&str>)],
    marks: &MarksBySys,
    suggestions: &MarksBySys,
    adult_entries: &[Adult],
    rotate_entries: &[Rotate],
    sample: bool,
    live: bool,
    id_suffix: Option<&str>,
) -> Result<String, String> {
    let root = resolve(work);
    let from = out.parent().unwrap_or(Path::new("/"));
    let shown: BTreeSet<(&str, &str)> = picked.iter().map(|(r, _)| (r.system.as_str(), r.sha1.as_str())).collect();
    let owned_keys: BTreeSet<(String, String)> = shown.iter().map(|(s, h)| ((*s).to_string(), (*h).to_string())).collect();
    let idents = identify_dumps(work, &owned_keys);
    let mut rels = Vec::with_capacity(picked.len());
    let mut dumps = Vec::with_capacity(picked.len());
    let mut systems: BTreeSet<&str> = BTreeSet::new();

    for (r, _) in picked {
        let frames = root.join("frames").join(&r.system).join(&r.sha1);
        rels.push(relpath(&frames, from));
        systems.insert(&r.system);
    }

    for ((r, name_override), rel) in picked.iter().zip(&rels) {
        let mut rejects: Vec<&SlimTake> = r.rejects.iter().collect();
        rejects.sort_by(|a, b| {
            let ascore = a.score.filter(|s| *s != 0.0).unwrap_or(0.0);
            let bscore = b.score.filter(|s| *s != 0.0).unwrap_or(0.0);
            (a.kind.as_deref() != Some("title")).cmp(&(b.kind.as_deref() != Some("title"))).then((-ascore).total_cmp(&-bscore))
        });
        let fallback = (r.av_width.unwrap_or(256), r.av_height.unwrap_or(240));
        let base = r
            .takes
            .iter()
            .chain(rejects.iter().copied())
            .chain(r.contributed.iter())
            .find_map(|t| t.take.as_deref().and_then(|id| r.frame_size(id)))
            .unwrap_or(fallback);
        let mut takes = Vec::with_capacity(r.takes.len() + rejects.len() + r.contributed.len());
        for t in r.takes.iter().chain(rejects.iter().copied()).chain(r.contributed.iter()) {
            let sz = t.take.as_deref().and_then(|id| r.frame_size(id)).filter(|&s| s != base);
            let (rank, by, reasons) = if let Some(rank) = t.rank {
                (Some(rank), None, None)
            } else if let Some(by) = t.by.as_deref().filter(|s| !s.is_empty()) {
                (None, Some(by), None)
            } else if !t.reasons.is_empty() {
                (None, None, Some(ReasonsOut::Many(&t.reasons)))
            } else {
                (None, None, Some(ReasonsOut::Single(t.reason.as_deref())))
            };
            takes.push(TakeOut {
                kind: t.kind.as_deref(),
                take: t.take.as_deref(),
                frame: t.frame,
                line: t.line.as_deref(),
                src: SrcOut { rel, take: t.take.as_deref().unwrap_or("") },
                w: sz.map(|s| s.0),
                h: sz.map(|s| s.1),
                rank,
                by,
                reasons,
                how: t.how.as_deref(),
                source: t.source.as_deref(),
                score: t.score,
            });
        }
        let ident = idents.get(&(r.system.clone(), r.sha1.clone()));
        let matched = ident.and_then(|i| i.matched.as_deref());
        let name = name_override.or(matched).unwrap_or(&r.name);
        let file = matched.filter(|_| !r.name.is_empty() && r.name != name).map(|_| r.name.as_str());
        dumps.push(DumpOut {
            system: &r.system,
            sha1: &r.sha1,
            name,
            list: ident.and_then(|i| i.list),
            file,
            w: base.0,
            h: base.1,
            fps: FpsOut(r.av_fps.as_ref()),
            takes,
        });
    }

    let id = if live {
        let base = format!("live-{}", system.unwrap_or("all"));
        match id_suffix {
            Some(s) => format!("{base}-{s}"),
            None => base,
        }
    } else {
        page_id()
    };

    let page = PageOut {
        id,
        header: verdicts::HEADER,
        sample,
        systems,
        dumps,
        marks: keyed_slim(picked, marks),
        adult: keyed_adult(adult_entries, &shown),
        rotate: rotate_entries
            .iter()
            .filter(|r| shown.contains(&(r.system.as_str(), r.sha1.as_str())))
            .map(|r| (format!("{}:{}", r.system, r.sha1), r.degrees))
            .collect(),
        suggest: keyed_slim(picked, suggestions),
        live,
    };

    let blob = serde_json::to_string(&page).expect("page JSON serializes").replace("</", "<\\/");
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

    #[test]
    fn shown_strips_unused_fields_and_html_slim_matches_html() {
        let work = std::env::temp_dir().join(format!("pd-sheet-slim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        let sha_a = "a".repeat(40);
        let sha_b = "b".repeat(40);
        let dir = work.join("takes/dos").join(&sha_a[..2]);
        std::fs::create_dir_all(&dir).unwrap();
        let report_a = json!({
            "ok": true,
            "system": "dos",
            "sha1": sha_a,
            "name": "Mixed",
            "timeline": [[1, 2, 3]],
            "walk": [{"step": 1}],
            "lines": [{"line": "x"}],
            "recipe": {"inputs": []},
            "picks": {"title": "a"},
            "av": {"width": 640, "height": 400, "fps": 70.0, "aspect": 1.33},
            "frames": [
                {"take": "1111111111111111", "width": 640, "height": 480, "bytes": 999},
                {"take": "2222222222222222", "width": 320, "height": 200, "bytes": 500},
            ],
            "takes": [
                {"kind": "title", "take": "1111111111111111", "frame": 60, "line": "walk", "rank": 1, "how": "logo", "score": 0.9, "facts": {"screen": "xyz"}, "parts": {"a": 1}},
                {"kind": "snap", "take": "2222222222222222", "frame": 120, "line": "played", "rank": 1, "source": "played", "score": 0.0, "facts": {}},
            ],
            "rejects": [
                {"kind": "snap", "take": "3333333333333333", "frame": 180, "line": "played", "reasons": ["fade", "still"], "reason": "fade", "score": 0.4},
                {"kind": "title", "take": "4444444444444444", "frame": 240, "line": "walk", "reasons": [], "reason": "text", "score": 0.2},
                {"kind": "snap", "take": "5555555555555555", "frame": 300, "line": "walk"},
            ],
            "contributed": [
                {"kind": "snap", "take": "6666666666666666", "frame": 360, "line": "contributed", "by": "octo-cat", "score": 0.7},
            ],
        });
        let report_b = json!({
            "ok": true,
            "system": "dos",
            "sha1": sha_b,
            "name": null,
            "av": null,
            "takes": [{"kind": "title", "take": "7777777777777777", "frame": 10, "line": "boot", "rank": 1}],
            "rejects": [],
        });
        let pa = dir.join(format!("{sha_a}.json"));
        let dir_b = work.join("takes/dos").join(&sha_b[..2]);
        std::fs::create_dir_all(&dir_b).unwrap();
        let pb = dir_b.join(format!("{sha_b}.json"));
        std::fs::write(&pa, report_a.to_string()).unwrap();
        std::fs::write(&pb, report_b.to_string()).unwrap();

        let shown = reports(&work, Some("dos"));
        let a_shown = shown.iter().find(|r| r["sha1"] == sha_a).unwrap();
        for dropped in ["timeline", "walk", "lines", "recipe", "picks"] {
            assert!(a_shown.get(dropped).is_none(), "expected {dropped} to be skipped");
        }
        assert!(a_shown["av"].get("aspect").is_none());
        assert!(a_shown["frames"][0].get("bytes").is_none());
        assert!(a_shown["takes"][0].get("facts").is_none());
        assert!(a_shown["takes"][0].get("parts").is_none());

        let v_line = Verdict {
            system: "dos".into(),
            sha1: sha_a.clone(),
            kind: "title".into(),
            take: "1111111111111111".into(),
            verdict: "best".into(),
            reason: String::new(),
            r#ref: String::new(),
            day: "2026-12-22".into(),
        };
        let s_line = Verdict {
            system: "dos".into(),
            sha1: sha_b.clone(),
            kind: "title".into(),
            take: "7777777777777777".into(),
            verdict: "best".into(),
            reason: String::new(),
            r#ref: "more".into(),
            day: "2026-12-22".into(),
        };
        verdicts::write(&work.join("verdicts.tsv"), std::slice::from_ref(&v_line)).unwrap();
        verdicts::write(&work.join("suggestions.tsv"), std::slice::from_ref(&s_line)).unwrap();
        adult::toggle(&work, "dos", &sha_a, true, "2026-12-22").unwrap();
        rotate::set(&work, "dos", &sha_b, 90, "2026-12-22").unwrap();

        let out = resolve(&work).join("dos");
        let slim_a = read_slim_report(&pa).unwrap();
        let slim_b = read_slim_report(&pb).unwrap();
        let slim_picked = vec![(&slim_b, None), (&slim_a, Some("Renamed"))];
        let mut val_picked =
            vec![shown.iter().find(|r| r["sha1"] == sha_b).unwrap().clone(), shown.iter().find(|r| r["sha1"] == sha_a).unwrap().clone()];
        val_picked[1]["name"] = "Renamed".into();

        let mut marks_map: MarksBySys = HashMap::new();
        marks_map.insert("dos".into(), Arc::new(HashMap::from([(sha_a.clone(), vec![v_line])])));
        let mut suggest_map: MarksBySys = HashMap::new();
        suggest_map.insert("dos".into(), Arc::new(HashMap::from([(sha_b.clone(), vec![s_line])])));
        let adult_entries = adult::read(&work.join("adult.tsv")).unwrap();
        let rotate_entries = rotate::read(&work.join("rotate.tsv")).unwrap();

        for (live, suffix) in [(true, None), (true, Some("set-demo")), (false, None)] {
            let full = page_data(&html(&work, &out, Some("dos"), &val_picked, suffix.is_some(), live, suffix).unwrap()).unwrap();
            let slim = page_data(
                &html_slim(
                    &work,
                    &out,
                    Some("dos"),
                    &slim_picked,
                    &marks_map,
                    &suggest_map,
                    &adult_entries,
                    &rotate_entries,
                    suffix.is_some(),
                    live,
                    suffix,
                )
                .unwrap(),
            )
            .unwrap();
            let mut f = full;
            let mut s = slim;
            if !live {
                f["id"] = Value::Null;
                s["id"] = Value::Null;
            }
            assert_eq!(s, f, "mismatch for live={live} suffix={suffix:?}");
        }
        let _ = std::fs::remove_dir_all(&work);
    }
}
