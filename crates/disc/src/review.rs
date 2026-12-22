//! The review page over your own network (`picture-disc review`), so a phone can open it.
//!
//! It is the contact sheet (sheet.rs) written fresh on every load, with marks that come back by
//! themselves: the page sends a game's marks as they are made, in the file Save would have written,
//! and they join the work folder's verdicts.tsv as `verdicts import` joins them.
//!
//! - `/<system>` is a system's page, `/` the front page (board.rs), or without a board file the system
//!   named at the start.
//! - `/frames/<system>/<sha1>/<take>.png` is a frame. Nothing else in the work folder is served.
//! - `GET /<system>/marks` is the marks so far, for a page that was left open; `POST /marks` adds to them.
//! - `GET /<system>/adult` is the adult-flagged dumps for a system; `POST /adult` toggles one.
//! - `GET /<system>/rotate` is the rotated dumps for a system; `POST /rotate` sets or clears one.
//!
//! There is no login: whoever is on the network can see the page and mark. Pages of other sites can't,
//! even in a browser here: a request must name this server as its host, and a post must carry a header
//! that a browser won't send to another site unasked.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use sha2::{Digest, Sha256};

use crate::{board, cache, pixels, publish, sheet, systems, verdicts};

/// The header a post must carry.
const ASKED: &str = "x-picture-disc";
const HEAD: u64 = 32 << 10; // bytes in a request's headers
const MOST: usize = 8 << 20; // bytes in a post
const IDLE: Duration = Duration::from_secs(60);
const CONNECTIONS: usize = 128; // a browser opens six

pub struct Site {
    work: PathBuf,
    first: String,
    hosts: Vec<String>, // the names this page answers to
    by_game: bool,
    board: Option<PathBuf>,
    counts: board::Counts,          // the front page's, from earlier loads
    cache: Arc<cache::ReviewCache>, // shared reports, verdicts, suggestions, and gzip page cache
}

/// What was asked, apart from the connection it came on.
pub struct Ask<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub host: &'a str,
    pub asked: bool,
    pub body: &'a str,
}

#[derive(Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    /// its content type, or for a 302 where to go
    pub what: String,
    pub body: Vec<u8>,
}

fn reply(status: u16, what: &str, body: impl Into<Vec<u8>>) -> Reply {
    Reply { status, what: what.into(), body: body.into() }
}

fn plain(status: u16, body: &str) -> Reply {
    reply(status, "text/plain; charset=utf-8", format!("{body}\n"))
}

fn is_sha1(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn known(system: &str) -> bool {
    systems::systems().iter().any(|s| s.id == system)
}

fn valid_set_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Read an ordered list of SHA1s for `system` from `<work>/review/<name>.txt`.
/// Lines are blank, `#` comments, `<sha1>`, or `<system>\t<sha1>`.
pub fn read_set(work: &Path, system: &str, name: &str) -> Result<Option<Vec<String>>, String> {
    if !valid_set_name(name) {
        return Ok(None);
    }
    let path = work.join("review").join(format!("{name}.txt"));
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let sha1 = match trimmed.split_once('\t') {
            Some((sys, sha)) if sys == system => sha.trim(),
            Some(_) => continue,
            None => trimmed,
        };
        if is_sha1(sha1) {
            let lower = sha1.to_ascii_lowercase();
            if seen.insert(lower.clone()) {
                out.push(lower);
            }
        }
    }
    Ok(Some(out))
}

/// Read an ordered list of `(system, sha1)` pairs from `<work>/review/<name>.txt`.
/// Lines are blank, `#` comments, or `<system>\t<sha1>`.
pub fn read_set_all(work: &Path, name: &str) -> Result<Option<Vec<(String, String)>>, String> {
    if !valid_set_name(name) {
        return Ok(None);
    }
    let path = work.join("review").join(format!("{name}.txt"));
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((sys, sha)) = trimmed.split_once('\t') else { continue };
        let (sys, sha1) = (sys.trim(), sha.trim());
        if known(sys) && is_sha1(sha1) {
            let key = (sys.to_string(), sha1.to_ascii_lowercase());
            if seen.insert(key.clone()) {
                out.push(key);
            }
        }
    }
    Ok(Some(out))
}

/// Keep only the reports whose `(system, sha1)` is in `want`, in `want`'s order.
pub fn filter_reports_all(picked: Vec<Value>, want: &[(String, String)]) -> Vec<Value> {
    let mut by_key: HashMap<(String, String), Value> = picked
        .into_iter()
        .filter_map(|r| {
            let sys = r.get("system")?.as_str()?.to_string();
            let sha = r.get("sha1")?.as_str()?.to_ascii_lowercase();
            Some(((sys, sha), r))
        })
        .collect();
    want.iter().filter_map(|k| by_key.remove(k)).collect()
}

/// Keep only the reports whose `sha1` is in `want`, in `want`'s order.
pub fn filter_reports(picked: Vec<Value>, want: &[String]) -> Vec<Value> {
    let mut by_sha: HashMap<String, Value> =
        picked.into_iter().filter_map(|r| Some((r.get("sha1")?.as_str()?.to_ascii_lowercase(), r))).collect();
    want.iter().filter_map(|s| by_sha.remove(s)).collect()
}

fn parse_query(query: &str) -> HashMap<&str, &str> {
    query.split('&').filter(|p| !p.is_empty()).filter_map(|p| p.split_once('=')).collect()
}

enum ReplyBody {
    Owned(Vec<u8>),
    Shared(Arc<Vec<u8>>),
}

impl ReplyBody {
    fn as_slice(&self) -> &[u8] {
        match self {
            ReplyBody::Owned(v) => v.as_slice(),
            ReplyBody::Shared(v) => v.as_slice(),
        }
    }

    fn into_vec(self) -> Vec<u8> {
        match self {
            ReplyBody::Owned(v) => v,
            ReplyBody::Shared(v) => (*v).clone(),
        }
    }
}

struct HttpReply {
    status: u16,
    what: String,
    body: ReplyBody,
    gzipped: bool,
}

impl From<Reply> for HttpReply {
    fn from(r: Reply) -> Self {
        HttpReply { status: r.status, what: r.what, body: ReplyBody::Owned(r.body), gzipped: false }
    }
}

#[derive(Serialize)]
struct MarkOut<'a> {
    verdict: &'a str,
    reason: &'a str,
    #[serde(rename = "ref")]
    r#ref: &'a str,
    day: &'a str,
}

fn parse_only(csv: &str) -> Vec<String> {
    let mut want = Vec::new();
    let mut seen = HashSet::new();
    for item in csv.split(',') {
        let s = item.trim();
        if is_sha1(s) {
            let lower = s.to_ascii_lowercase();
            if seen.insert(lower.clone()) {
                want.push(lower);
            }
        }
    }
    want
}

enum SysFilter {
    All,
    Set(String, Vec<String>),
    Only(String, Vec<String>),
}

enum AllFilter {
    All,
    Set(Vec<(String, String)>),
}

fn sys_filter(work: &Path, system: &str, query: &str) -> Result<SysFilter, Reply> {
    let params = parse_query(query);
    if let Some(&name) = params.get("set") {
        let want = read_set(work, system, name).map_err(|e| plain(500, &e))?;
        let Some(want) = want else { return Err(plain(404, "No such review set.")) };
        Ok(SysFilter::Set(name.to_string(), want))
    } else if let Some(&csv) = params.get("only") {
        let want = parse_only(csv);
        if want.is_empty() {
            return Err(plain(400, "No valid sha1s in only."));
        }
        let short = pixels::hex(&Sha256::digest(want.join(",").as_bytes()))[..12].to_string();
        Ok(SysFilter::Only(short, want))
    } else {
        Ok(SysFilter::All)
    }
}

fn all_filter(work: &Path, query: &str) -> Result<AllFilter, Reply> {
    let params = parse_query(query);
    if let Some(&name) = params.get("set") {
        let want = read_set_all(work, name).map_err(|e| plain(500, &e))?;
        let Some(want) = want else { return Err(plain(404, "No such review set.")) };
        Ok(AllFilter::Set(want))
    } else {
        Ok(AllFilter::All)
    }
}

fn filter_slim<'a>(
    picked: Vec<(&'a sheet::SlimReport, Option<&'a str>)>,
    want: &[String],
) -> Vec<(&'a sheet::SlimReport, Option<&'a str>)> {
    let mut by_sha: HashMap<&str, (&sheet::SlimReport, Option<&str>)> =
        picked.into_iter().map(|entry| (entry.0.sha1.as_str(), entry)).collect();
    want.iter().filter_map(|s| by_sha.remove(s.as_str())).collect()
}

fn filter_slim_all<'a>(
    picked: Vec<(&'a sheet::SlimReport, Option<&'a str>)>,
    want: &[(String, String)],
) -> Vec<(&'a sheet::SlimReport, Option<&'a str>)> {
    let mut by_key: HashMap<(&str, &str), (&sheet::SlimReport, Option<&str>)> =
        picked.into_iter().map(|entry| ((entry.0.system.as_str(), entry.0.sha1.as_str()), entry)).collect();
    want.iter().filter_map(|(s, h)| by_key.remove(&(s.as_str(), h.as_str()))).collect()
}

fn gzip_bytes(raw: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(raw)?;
    z.finish()
}

impl Site {
    pub fn new(work: &Path, first: &str, hosts: &[String], by_game: bool) -> Site {
        Site {
            work: work.into(),
            first: first.into(),
            hosts: hosts.to_vec(),
            by_game,
            board: None,
            counts: board::Counts::default(),
            cache: Arc::new(cache::ReviewCache::default()),
        }
    }

    /// With a front page, from this board file.
    pub fn with_board(self, file: Option<PathBuf>) -> Site {
        Site { board: file, ..self }
    }

    pub fn answer(&self, ask: &Ask) -> Reply {
        let r = self.answer_http(ask, false);
        Reply { status: r.status, what: r.what, body: r.body.into_vec() }
    }

    fn answer_http(&self, ask: &Ask, accept_gzip: bool) -> HttpReply {
        if !self.hosts.iter().any(|h| h == ask.host) {
            return plain(403, "This page is served under another address.").into();
        }
        let (path, query) = ask.url.split_once('?').unwrap_or((ask.url, ""));
        let parts: Vec<&str> = path.split('/').skip(1).collect();
        let done: Result<HttpReply, String> = match (ask.method, parts.as_slice()) {
            ("GET", [""]) if self.board.is_some() => self.front().map(HttpReply::from),
            ("GET", [""]) => Ok(reply(302, &format!("/{}", self.first), "").into()),
            ("GET", ["frames", system, sha1, name]) => Ok(self.frame(system, sha1, name).into()),
            ("GET", ["all"]) => self.page_all(query, accept_gzip),
            ("GET", ["all", "marks"]) => self.so_far_all(query).map(HttpReply::from),
            ("GET", ["all", "adult"]) => self.adult_so_far_all(query).map(HttpReply::from),
            ("GET", ["all", "rotate"]) => self.rotate_so_far_all(query).map(HttpReply::from),
            ("GET", [system]) if known(system) => self.page(system, query, accept_gzip),
            ("GET", [system, "marks"]) if known(system) => self.so_far(system, query).map(HttpReply::from),
            ("GET", [system, "adult"]) if known(system) => self.adult_so_far(system, query).map(HttpReply::from),
            ("GET", [system, "rotate"]) if known(system) => self.rotate_so_far(system, query).map(HttpReply::from),
            ("POST", ["marks"]) if ask.asked => {
                return self.mark(ask.body).map_or_else(|e| plain(400, &e), |()| plain(200, "saved")).into()
            }
            ("POST", ["marks"]) => Ok(plain(403, "Not from this page.").into()),
            ("POST", ["adult"]) if ask.asked => {
                return self.set_adult(ask.body).map_or_else(|e| plain(400, &e), |()| plain(200, "saved")).into()
            }
            ("POST", ["adult"]) => Ok(plain(403, "Not from this page.").into()),
            ("POST", ["rotate"]) if ask.asked => {
                return self.set_rotate(ask.body).map_or_else(|e| plain(400, &e), |()| plain(200, "saved")).into()
            }
            ("POST", ["rotate"]) => Ok(plain(403, "Not from this page.").into()),
            _ => Ok(plain(404, "Nothing here.").into()),
        };
        done.unwrap_or_else(|e| plain(500, &e).into())
    }

    fn frame(&self, system: &str, sha1: &str, name: &str) -> Reply {
        let take = name.strip_suffix(".png").unwrap_or("");
        if !known(system) || !is_sha1(sha1) || take.is_empty() || !take.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return plain(404, "No such frame.");
        }
        match std::fs::read(self.work.join("frames").join(system).join(sha1).join(name)) {
            Ok(png) => reply(200, "image/png", png),
            Err(_) => plain(404, "No such frame."),
        }
    }

    fn page(&self, system: &str, query: &str, accept_gzip: bool) -> Result<HttpReply, String> {
        let filter = match sys_filter(&self.work, system, query) {
            Ok(f) => f,
            Err(r) => return Ok(r.into()),
        };
        let (sample, id_suffix, url_key, set_stamp) = match &filter {
            SysFilter::Set(name, _) => (
                true,
                Some(format!("set-{name}")),
                format!("/{system}?set={name}"),
                cache::FileStamp::of(&self.work.join("review").join(format!("{name}.txt"))),
            ),
            SysFilter::Only(short, _) => {
                (true, Some(format!("only-{short}")), format!("/{system}?only={short}"), cache::FileStamp::default())
            }
            SysFilter::All => (false, None, format!("/{system}"), cache::FileStamp::default()),
        };

        let (reps, gen) = self.cache.reports(&self.work, system);
        let (gstamp, plays) = if self.by_game { self.cache.games(&self.work, system)? } else { (cache::FileStamp::default(), None) };
        let v = self.cache.verdicts(&self.work)?;
        let s = self.cache.suggestions(&self.work)?;
        let (astamp, adult_entries) = self.cache.adult(&self.work)?;
        let (rstamp, rotate_entries) = self.cache.rotate(&self.work)?;
        let vhash = v.sys_hash.get(system).copied().unwrap_or([0u8; 32]);

        let sig: [u8; 32] = {
            let mut h = Sha256::new();
            h.update(url_key.as_bytes());
            h.update([u8::from(self.by_game), u8::from(sample)]);
            h.update(gen.to_le_bytes());
            gstamp.update_hash(&mut h);
            set_stamp.update_hash(&mut h);
            h.update(vhash);
            s.stamp.update_hash(&mut h);
            astamp.update_hash(&mut h);
            rstamp.update_hash(&mut h);
            h.finalize().into()
        };
        if accept_gzip {
            if let Some(gz) = self.cache.get_page(&url_key, sig) {
                return Ok(HttpReply { status: 200, what: "text/html; charset=utf-8".into(), body: ReplyBody::Shared(gz), gzipped: true });
            }
        }

        let idx_opt = if self.by_game {
            let marks = v.by_sys.get(system).map(Arc::as_ref);
            Some(self.cache.by_game_indices(system, &reps, gen, gstamp, plays.as_deref().map(Vec::as_slice), vhash, marks))
        } else {
            None
        };
        let mut picked: Vec<(&sheet::SlimReport, Option<&str>)> = match &idx_opt {
            Some(idx) => idx.iter().map(|(i, name)| (&reps[*i], name.as_deref())).collect(),
            None => reps.iter().map(|r| (r, None)).collect(),
        };
        match &filter {
            SysFilter::Set(_, want) | SysFilter::Only(_, want) => {
                picked = filter_slim(picked, want);
            }
            SysFilter::All => {}
        }

        let out = sheet::resolve(&self.work).join(system);
        let html = sheet::html_slim(
            &self.work,
            &out,
            Some(system),
            &picked,
            &v.by_sys,
            &s.by_sys,
            &adult_entries,
            &rotate_entries,
            sample,
            true,
            id_suffix.as_deref(),
        )?;
        if accept_gzip && html.len() > 1000 {
            let gz = Arc::new(gzip_bytes(html.as_bytes()).map_err(|e| e.to_string())?);
            self.cache.put_page(url_key, sig, Arc::clone(&gz));
            return Ok(HttpReply { status: 200, what: "text/html; charset=utf-8".into(), body: ReplyBody::Shared(gz), gzipped: true });
        }
        Ok(reply(200, "text/html; charset=utf-8", html).into())
    }

    fn front(&self) -> Result<Reply, String> {
        let file = self.board.as_deref().unwrap_or(Path::new(""));
        Ok(reply(200, "text/html; charset=utf-8", board::page_cached(file, &self.work, self.by_game, &self.cache, &self.counts)?))
    }

    fn page_all(&self, query: &str, accept_gzip: bool) -> Result<HttpReply, String> {
        let params = parse_query(query);
        let Some(&name) = params.get("set") else {
            return Ok(plain(400, "Missing set parameter.").into());
        };
        let Some(want) = read_set_all(&self.work, name)? else {
            return Ok(plain(404, "No such review set.").into());
        };
        let set_stamp = cache::FileStamp::of(&self.work.join("review").join(format!("{name}.txt")));
        let url_key = format!("/all?set={name}");
        let mut sys_set: BTreeSet<String> = BTreeSet::new();
        for (sys, _) in &want {
            sys_set.insert(sys.clone());
        }
        let sys_list: Vec<String> = sys_set.into_iter().collect();

        let v = self.cache.verdicts(&self.work)?;
        let s = self.cache.suggestions(&self.work)?;
        let (astamp, adult_entries) = self.cache.adult(&self.work)?;
        let (rstamp, rotate_entries) = self.cache.rotate(&self.work)?;

        type LoadedSys = (String, Arc<Vec<sheet::SlimReport>>, u64, cache::FileStamp, Option<cache::Plays>);
        let mut loaded: Vec<LoadedSys> = Vec::with_capacity(sys_list.len());
        let mut h = Sha256::new();
        h.update(url_key.as_bytes());
        h.update([u8::from(self.by_game)]);
        set_stamp.update_hash(&mut h);
        for sys in &sys_list {
            let (reps, gen) = self.cache.reports(&self.work, sys);
            let (gstamp, plays) = if self.by_game { self.cache.games(&self.work, sys)? } else { (cache::FileStamp::default(), None) };
            h.update(sys.as_bytes());
            h.update([0]);
            h.update(gen.to_le_bytes());
            gstamp.update_hash(&mut h);
            h.update(v.sys_hash.get(sys).copied().unwrap_or([0u8; 32]));
            loaded.push((sys.clone(), reps, gen, gstamp, plays));
        }
        s.stamp.update_hash(&mut h);
        astamp.update_hash(&mut h);
        rstamp.update_hash(&mut h);
        let sig: [u8; 32] = h.finalize().into();

        if accept_gzip {
            if let Some(gz) = self.cache.get_page(&url_key, sig) {
                return Ok(HttpReply { status: 200, what: "text/html; charset=utf-8".into(), body: ReplyBody::Shared(gz), gzipped: true });
            }
        }

        let mut indices: Vec<Option<cache::GameIndices>> = Vec::with_capacity(loaded.len());
        for (sys, reps, gen, gstamp, plays) in &loaded {
            if self.by_game {
                let vhash = v.sys_hash.get(sys).copied().unwrap_or([0u8; 32]);
                let marks = v.by_sys.get(sys).map(Arc::as_ref);
                indices.push(Some(self.cache.by_game_indices(sys, reps, *gen, *gstamp, plays.as_deref().map(Vec::as_slice), vhash, marks)));
            } else {
                indices.push(None);
            }
        }
        let mut pool: Vec<(&sheet::SlimReport, Option<&str>)> = Vec::new();
        for ((_, reps, _, _, _), idx_opt) in loaded.iter().zip(&indices) {
            match idx_opt {
                Some(idx) => pool.extend(idx.iter().map(|(i, name)| (&reps[*i], name.as_deref()))),
                None => pool.extend(reps.iter().map(|r| (r, None))),
            }
        }
        let picked = filter_slim_all(pool, &want);
        let out = sheet::resolve(&self.work).join("all");
        let id_suffix = format!("set-{name}");
        let html = sheet::html_slim(
            &self.work,
            &out,
            None,
            &picked,
            &v.by_sys,
            &s.by_sys,
            &adult_entries,
            &rotate_entries,
            true,
            true,
            Some(&id_suffix),
        )?;
        if accept_gzip && html.len() > 1000 {
            let gz = Arc::new(gzip_bytes(html.as_bytes()).map_err(|e| e.to_string())?);
            self.cache.put_page(url_key, sig, Arc::clone(&gz));
            return Ok(HttpReply { status: 200, what: "text/html; charset=utf-8".into(), body: ReplyBody::Shared(gz), gzipped: true });
        }
        Ok(reply(200, "text/html; charset=utf-8", html).into())
    }

    fn so_far_all(&self, query: &str) -> Result<Reply, String> {
        let filter = match all_filter(&self.work, query) {
            Ok(f) => f,
            Err(r) => return Ok(r),
        };
        let v = self.cache.verdicts(&self.work)?;
        let mut out: BTreeMap<String, MarkOut<'_>> = BTreeMap::new();
        match &filter {
            AllFilter::All => {
                for line in v.lines.iter() {
                    let key = format!("{}:{}:{}:{}", line.system, line.sha1, line.kind, line.take);
                    out.insert(key, MarkOut { verdict: &line.verdict, reason: &line.reason, r#ref: &line.r#ref, day: &line.day });
                }
            }
            AllFilter::Set(want) => {
                for (sys, sha) in want {
                    let Some(mine) = v.by_sys.get(sys).and_then(|m| m.get(sha)) else { continue };
                    for line in mine {
                        let key = format!("{}:{}:{}:{}", line.system, line.sha1, line.kind, line.take);
                        out.insert(key, MarkOut { verdict: &line.verdict, reason: &line.reason, r#ref: &line.r#ref, day: &line.day });
                    }
                }
            }
        }
        let body = serde_json::to_string(&out).map_err(|e| e.to_string())?;
        Ok(reply(200, "application/json", body))
    }

    fn adult_so_far_all(&self, query: &str) -> Result<Reply, String> {
        let filter = match all_filter(&self.work, query) {
            Ok(f) => f,
            Err(r) => return Ok(r),
        };
        let (_, entries) = self.cache.adult(&self.work)?;
        let want_set: Option<HashSet<(&str, &str)>> = match &filter {
            AllFilter::All => None,
            AllFilter::Set(want) => Some(want.iter().map(|(s, h)| (s.as_str(), h.as_str())).collect()),
        };
        let mut list: Vec<String> = entries
            .iter()
            .filter(|a| want_set.as_ref().is_none_or(|ws| ws.contains(&(a.system.as_str(), a.sha1.as_str()))))
            .map(|a| format!("{}:{}", a.system, a.sha1))
            .collect();
        list.sort();
        list.dedup();
        Ok(reply(200, "application/json", serde_json::to_string(&list).map_err(|e| e.to_string())?))
    }

    fn rotate_so_far_all(&self, query: &str) -> Result<Reply, String> {
        let filter = match all_filter(&self.work, query) {
            Ok(f) => f,
            Err(r) => return Ok(r),
        };
        let (_, entries) = self.cache.rotate(&self.work)?;
        let want_set: Option<HashSet<(&str, &str)>> = match &filter {
            AllFilter::All => None,
            AllFilter::Set(want) => Some(want.iter().map(|(s, h)| (s.as_str(), h.as_str())).collect()),
        };
        let map: BTreeMap<String, u16> = entries
            .iter()
            .filter(|r| want_set.as_ref().is_none_or(|ws| ws.contains(&(r.system.as_str(), r.sha1.as_str()))))
            .map(|r| (format!("{}:{}", r.system, r.sha1), r.degrees))
            .collect();
        Ok(reply(200, "application/json", serde_json::to_string(&map).map_err(|e| e.to_string())?))
    }

    fn so_far(&self, system: &str, query: &str) -> Result<Reply, String> {
        let filter = match sys_filter(&self.work, system, query) {
            Ok(f) => f,
            Err(r) => return Ok(r),
        };
        let v = self.cache.verdicts(&self.work)?;
        let mut out: BTreeMap<String, MarkOut<'_>> = BTreeMap::new();
        if let Some(sys_map) = v.by_sys.get(system) {
            match &filter {
                SysFilter::All => {
                    for mine in sys_map.values() {
                        for line in mine {
                            let key = format!("{}:{}:{}:{}", line.system, line.sha1, line.kind, line.take);
                            out.insert(key, MarkOut { verdict: &line.verdict, reason: &line.reason, r#ref: &line.r#ref, day: &line.day });
                        }
                    }
                }
                SysFilter::Set(_, want) | SysFilter::Only(_, want) => {
                    for sha in want {
                        let Some(mine) = sys_map.get(sha) else { continue };
                        for line in mine {
                            let key = format!("{}:{}:{}:{}", line.system, line.sha1, line.kind, line.take);
                            out.insert(key, MarkOut { verdict: &line.verdict, reason: &line.reason, r#ref: &line.r#ref, day: &line.day });
                        }
                    }
                }
            }
        }
        let body = serde_json::to_string(&out).map_err(|e| e.to_string())?;
        Ok(reply(200, "application/json", body))
    }

    fn adult_so_far(&self, system: &str, query: &str) -> Result<Reply, String> {
        let filter = match sys_filter(&self.work, system, query) {
            Ok(f) => f,
            Err(r) => return Ok(r),
        };
        let (_, entries) = self.cache.adult(&self.work)?;
        let want_set: Option<HashSet<&str>> = match &filter {
            SysFilter::All => None,
            SysFilter::Set(_, want) | SysFilter::Only(_, want) => Some(want.iter().map(String::as_str).collect()),
        };
        let mut list: Vec<String> = entries
            .iter()
            .filter(|a| a.system == system && want_set.as_ref().is_none_or(|ws| ws.contains(a.sha1.as_str())))
            .map(|a| format!("{}:{}", a.system, a.sha1))
            .collect();
        list.sort();
        list.dedup();
        Ok(reply(200, "application/json", serde_json::to_string(&list).map_err(|e| e.to_string())?))
    }

    fn set_adult(&self, body: &str) -> Result<(), String> {
        let v: Value = serde_json::from_str(body).map_err(|e| format!("invalid json: {e}"))?;
        let system = v.get("system").and_then(Value::as_str).ok_or("missing system")?;
        let sha1_raw = v.get("sha1").and_then(Value::as_str).ok_or("missing sha1")?;
        let is_adult = v.get("adult").and_then(Value::as_bool).ok_or("missing adult flag")?;
        if !known(system) || !is_sha1(sha1_raw) {
            return Err(format!("no captures of {system} {sha1_raw} here"));
        }
        let sha1 = sha1_raw.to_ascii_lowercase();
        if !self.work.join("takes").join(system).join(&sha1[..2]).join(format!("{sha1}.json")).is_file() {
            return Err(format!("no captures of {system} {sha1} here"));
        }
        self.cache.toggle_adult(&self.work, system, &sha1, is_adult, &publish::today())
    }

    fn rotate_so_far(&self, system: &str, query: &str) -> Result<Reply, String> {
        let filter = match sys_filter(&self.work, system, query) {
            Ok(f) => f,
            Err(r) => return Ok(r),
        };
        let (_, entries) = self.cache.rotate(&self.work)?;
        let want_set: Option<HashSet<&str>> = match &filter {
            SysFilter::All => None,
            SysFilter::Set(_, want) | SysFilter::Only(_, want) => Some(want.iter().map(String::as_str).collect()),
        };
        let map: BTreeMap<String, u16> = entries
            .iter()
            .filter(|r| r.system == system && want_set.as_ref().is_none_or(|ws| ws.contains(r.sha1.as_str())))
            .map(|r| (format!("{}:{}", r.system, r.sha1), r.degrees))
            .collect();
        Ok(reply(200, "application/json", serde_json::to_string(&map).map_err(|e| e.to_string())?))
    }

    fn set_rotate(&self, body: &str) -> Result<(), String> {
        let v: Value = serde_json::from_str(body).map_err(|e| format!("invalid json: {e}"))?;
        let system = v.get("system").and_then(Value::as_str).ok_or("missing system")?;
        let sha1_raw = v.get("sha1").and_then(Value::as_str).ok_or("missing sha1")?;
        let deg_raw = v.get("degrees").and_then(Value::as_u64).ok_or("missing degrees")?;
        let degrees = u16::try_from(deg_raw).map_err(|_| format!("invalid degrees: {deg_raw}"))?;
        if !matches!(degrees, 0 | 90 | 180 | 270) {
            return Err(format!("degrees must be 0, 90, 180 or 270, not {degrees}"));
        }
        if !known(system) || !is_sha1(sha1_raw) {
            return Err(format!("no captures of {system} {sha1_raw} here"));
        }
        let sha1 = sha1_raw.to_ascii_lowercase();
        if !self.work.join("takes").join(system).join(&sha1[..2]).join(format!("{sha1}.json")).is_file() {
            return Err(format!("no captures of {system} {sha1} here"));
        }
        self.cache.set_rotate(&self.work, system, &sha1, degrees, &publish::today())
    }

    /// Join what the page sent to verdicts.tsv: the file Save writes, naming only the games it is about.
    fn mark(&self, body: &str) -> Result<(), String> {
        let new = verdicts::parse(body, "marks")?;
        let shown = verdicts::sheet_dumps(body);
        if shown.is_empty() || new.iter().any(|v| !shown.contains(&(v.system.clone(), v.sha1.clone()))) {
            return Err("marks on a game the sheet line doesn't name".into());
        }
        if let Some((system, sha1)) = shown.iter().find(|(system, sha1)| {
            !known(system)
                || !is_sha1(sha1)
                || !self.work.join("takes").join(system).join(&sha1[..2]).join(format!("{sha1}.json")).is_file()
        }) {
            return Err(format!("no captures of {system} {sha1} here"));
        }
        let problems = verdicts::check(&new, None);
        if !problems.is_empty() {
            return Err(problems.join("\n"));
        }
        self.cache.update_verdicts(&self.work, &new, &shown)
    }
}

/// One request off a connection: None when it closed, or sent what isn't a request.
struct Request {
    method: String,
    url: String,
    heads: HashMap<String, String>, // names in lower case
    body: String,
    last: bool, // the connection closes after it
}

fn request(from: &mut impl BufRead) -> Option<Request> {
    let mut head = from.by_ref().take(HEAD);
    let mut line = || {
        let mut l = String::new();
        head.read_line(&mut l).ok()?;
        l.ends_with('\n').then(|| l.trim_end().to_string())
    };
    let first = line()?;
    let mut words = first.split(' ');
    let (method, url) = (words.next()?.to_string(), words.next()?.to_string());
    let old = match words.next()? {
        "HTTP/1.1" => false,
        "HTTP/1.0" => true, // a proxy's default
        _ => return None,
    };
    let mut heads = HashMap::new();
    loop {
        let l = line()?;
        if l.is_empty() {
            break;
        }
        let (name, value) = l.split_once(':')?;
        heads.insert(name.to_ascii_lowercase(), value.trim().to_string());
    }
    if heads.contains_key("transfer-encoding") {
        return None; // a browser sends a text whole, with its length
    }
    let n: usize = heads.get("content-length").map_or(Some(0), |n| n.parse().ok()).filter(|n| *n <= MOST)?;
    let mut body = vec![0; n];
    from.read_exact(&mut body).ok()?;
    let last = old || heads.get("connection").is_some_and(|c| c.eq_ignore_ascii_case("close"));
    Some(Request { method, url, heads, body: String::from_utf8(body).ok()?, last })
}

fn respond(to: &mut impl Write, r: HttpReply, gzip: bool, last: bool) -> std::io::Result<()> {
    let mut heads = format!("HTTP/1.1 {}\r\nX-Content-Type-Options: nosniff\r\n", r.status);
    heads += &format!("{}: {}\r\n", if r.status == 302 { "Location" } else { "Content-Type" }, r.what);
    // A take's id is its picture's own, so a frame never changes.
    let png = r.what == "image/png";
    heads += if png { "Cache-Control: private, max-age=31536000, immutable\r\n" } else { "Cache-Control: no-store\r\n" };
    let owned_gz: Option<Vec<u8>>;
    let out_body: &[u8] = if r.gzipped {
        heads += "Content-Encoding: gzip\r\n";
        r.body.as_slice()
    } else if gzip && !png && r.body.as_slice().len() > 1000 {
        let gz = gzip_bytes(r.body.as_slice())?;
        heads += "Content-Encoding: gzip\r\n";
        owned_gz = Some(gz);
        owned_gz.as_deref().expect("just set")
    } else {
        r.body.as_slice()
    };
    if last {
        heads += "Connection: close\r\n";
    }
    heads += &format!("Content-Length: {}\r\n\r\n", out_body.len());
    to.write_all(heads.as_bytes())?;
    to.write_all(out_body)?;
    to.flush()
}

/// Answer what comes on one connection until it closes or is quiet for IDLE.
fn talk(site: &Site, stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(IDLE))?;
    stream.set_write_timeout(Some(IDLE))?;
    stream.set_nodelay(true)?;
    let mut to = BufWriter::with_capacity(64 * 1024, stream.try_clone()?);
    let mut from = BufReader::new(stream);
    while let Some(r) = request(&mut from) {
        let head = |name: &str| r.heads.get(name).map_or("", String::as_str);
        let ask = Ask { method: &r.method, url: &r.url, host: head("host"), asked: r.heads.contains_key(ASKED), body: &r.body };
        let accept_gzip = head("accept-encoding").contains("gzip");
        respond(&mut to, site.answer_http(&ask, accept_gzip), accept_gzip, r.last)?;
        if r.last {
            break;
        }
    }
    Ok(())
}

/// Serve until stopped, each connection on a thread of its own.
pub fn serve(site: Site, listener: &TcpListener) {
    let site = Arc::new(site);
    if site.board.is_some() {
        let site = site.clone();
        std::thread::spawn(move || {
            let _ = site.front(); // counted now, so the first visit doesn't wait
            let _ = site.cache.suggestions(&site.work);
        });
    }
    let open = Arc::new(());
    for stream in listener.incoming().flatten() {
        if Arc::strong_count(&open) > CONNECTIONS {
            continue; // dropped, so closed
        }
        let (site, open) = (site.clone(), open.clone());
        std::thread::spawn(move || {
            let _open = open;
            let _ = talk(&site, stream); // the phone went away
        });
    }
}
