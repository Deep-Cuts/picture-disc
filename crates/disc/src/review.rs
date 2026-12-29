//! The review page over your own network (`picture-disc review`), so a phone can open it.
//!
//! It is view only: agents make the calls (verdicts.tsv, adult.tsv, rotate.tsv) and the owner looks
//! them over. Each page is the gallery (gallery.rs) written fresh from the work folder, so a mark an
//! agent writes shows on the next load. Nothing served changes the work folder: every request but a
//! GET is refused.
//!
//! - `/` is the front page (board.rs), or without a board file the system named at the start.
//! - `/<system>` is a system's games, `?set=<name>` only those in `<work>/review/<name>.txt` and
//!   `?only=<sha1>,...` only those; `/all?set=<name>` a set across systems. `&list=` picks the list
//!   it opens on (finished, pending, unchecked, new, adult or all).
//! - `/adult` is every adult-tagged game (adult.tsv), every system's.
//! - `/frames/<system>/<sha1>/<take>.png` is a frame. Nothing else in the work folder is served.
//!
//! There is no login: whoever is on the network can look. Pages of other sites can't read it, even
//! in a browser here: a request must name this server as its host.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use sha2::{Digest, Sha256};

use crate::{board, cache, complete, gallery, pixels, reasons, sheet, systems};

const HEAD: u64 = 32 << 10; // bytes in a request's headers
const MOST: usize = 8 << 20; // bytes in a request's body, read and dropped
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

fn system_name(system: &str) -> &str {
    systems::systems().iter().find(|s| s.id == system).map_or(system, |s| s.name)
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
    let mut seen = HashSet::new();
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
    let mut seen = HashSet::new();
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

/// The list a page opens on, from `?list=`.
fn list_of(query: &str) -> &str {
    match parse_query(query).get("list") {
        Some(&l) if matches!(l, "finished" | "pending" | "blocked" | "unchecked" | "new" | "adult" | "all") => l,
        _ => "all",
    }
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

/// A system's reports, loaded, with what says whether they changed.
type Loaded = (String, Arc<Vec<sheet::SlimReport>>, u64, cache::FileStamp, Option<cache::Plays>);

fn html_reply(html: String) -> HttpReply {
    reply(200, "text/html; charset=utf-8", html).into()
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
        if ask.method != "GET" {
            return plain(405, "This page is view only.").into();
        }
        let (path, query) = ask.url.split_once('?').unwrap_or((ask.url, ""));
        let parts: Vec<&str> = path.split('/').skip(1).collect();
        let done: Result<HttpReply, String> = match parts.as_slice() {
            [""] if self.board.is_some() => self.front("board").map(HttpReply::from),
            ["summary"] if self.board.is_some() => self.front("summary").map(HttpReply::from),
            [""] => Ok(reply(302, &format!("/{}", self.first), "").into()),
            ["frames", system, sha1, name] => Ok(self.frame(system, sha1, name).into()),
            ["all"] => self.page_all(query, accept_gzip),
            ["adult"] => self.page_adult(accept_gzip),
            [system] if known(system) => self.page(system, query, accept_gzip),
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

    fn load(&self, system: &str) -> Result<Loaded, String> {
        let (reps, gen) = self.cache.reports(&self.work, system);
        let (gstamp, plays) = if self.by_game { self.cache.games(&self.work, system)? } else { (cache::FileStamp::default(), None) };
        Ok((system.to_string(), reps, gen, gstamp, plays))
    }

    /// A system's games, a game each with --by-game, with the game's name from the games list.
    fn games_of<'a>(
        &self,
        l: &'a Loaded,
        v: &cache::VerdictsSnapshot,
        idx: &'a mut Option<cache::GameIndices>,
    ) -> Vec<(&'a sheet::SlimReport, Option<&'a str>)> {
        let (sys, reps, gen, gstamp, plays) = l;
        if self.by_game {
            let vhash = v.sys_hash.get(sys).copied().unwrap_or([0u8; 32]);
            let marks = v.by_sys.get(sys).map(Arc::as_ref);
            *idx = Some(self.cache.by_game_indices(sys, reps, *gen, *gstamp, plays.as_deref().map(Vec::as_slice), vhash, marks));
        }
        match idx {
            Some(idx) => idx.iter().map(|(i, name)| (&reps[*i], name.as_deref())).collect(),
            None => reps.iter().map(|r| (r, None)).collect(),
        }
    }

    /// A page from the cache when nothing it is made of changed, or made and kept.
    fn cached(
        &self,
        url_key: String,
        sig: [u8; 32],
        accept_gzip: bool,
        make: impl FnOnce() -> Result<String, String>,
    ) -> Result<HttpReply, String> {
        if accept_gzip {
            if let Some(gz) = self.cache.get_page(&url_key, sig) {
                return Ok(HttpReply { status: 200, what: "text/html; charset=utf-8".into(), body: ReplyBody::Shared(gz), gzipped: true });
            }
        }
        let html = make()?;
        if accept_gzip && html.len() > 1000 {
            let gz = Arc::new(gzip_bytes(html.as_bytes()).map_err(|e| e.to_string())?);
            self.cache.put_page(url_key, sig, Arc::clone(&gz));
            return Ok(HttpReply { status: 200, what: "text/html; charset=utf-8".into(), body: ReplyBody::Shared(gz), gzipped: true });
        }
        Ok(html_reply(html))
    }

    /// What every page also depends on: the marks, suggestions, adult tags and rotations.
    fn sig_common(&self, h: &mut Sha256, loaded: &[Loaded], v: &cache::VerdictsSnapshot) -> Result<(), String> {
        h.update([u8::from(self.by_game)]);
        for (sys, _, gen, gstamp, _) in loaded {
            h.update(sys.as_bytes());
            h.update([0]);
            h.update(gen.to_le_bytes());
            gstamp.update_hash(h);
            h.update(v.sys_hash.get(sys).copied().unwrap_or([0u8; 32]));
        }
        self.cache.suggestions(&self.work)?.stamp.update_hash(h);
        self.cache.adult(&self.work)?.0.update_hash(h);
        self.cache.rotate(&self.work)?.0.update_hash(h);
        cache::FileStamp::of(&self.work.join("complete.tsv")).update_hash(h);
        cache::FileStamp::of(&self.work.join("reasons.tsv")).update_hash(h);
        Ok(())
    }

    fn gallery(
        &self,
        title: &str,
        games: &[(&sheet::SlimReport, Option<&str>)],
        v: &cache::VerdictsSnapshot,
        list: &str,
    ) -> Result<String, String> {
        let s = self.cache.suggestions(&self.work)?;
        let (_, adult) = self.cache.adult(&self.work)?;
        let (_, rotate) = self.cache.rotate(&self.work)?;
        let complete = &complete::set(&self.work);
        let reasons = &reasons::by_game(&self.work);
        let keys: BTreeSet<(String, String)> = games.iter().map(|(r, _)| (r.system.clone(), r.sha1.clone())).collect();
        let idents = &sheet::identify_dumps(&self.work, &keys);
        let (marks, suggestions) = (&v.by_sys, &s.by_sys);
        Ok(gallery::html(&gallery::Shown {
            title,
            games,
            marks,
            suggestions,
            adult: &adult,
            rotate: &rotate,
            complete,
            reasons,
            idents,
            list,
        }))
    }

    fn page(&self, system: &str, query: &str, accept_gzip: bool) -> Result<HttpReply, String> {
        let filter = match sys_filter(&self.work, system, query) {
            Ok(f) => f,
            Err(r) => return Ok(r.into()),
        };
        let list = list_of(query);
        let (url_key, set_stamp, title) = match &filter {
            SysFilter::Set(name, _) => (
                format!("/{system}?set={name}&list={list}"),
                cache::FileStamp::of(&self.work.join("review").join(format!("{name}.txt"))),
                format!("{}: {name}", system_name(system)),
            ),
            SysFilter::Only(short, _) => {
                (format!("/{system}?only={short}&list={list}"), cache::FileStamp::default(), system_name(system).to_string())
            }
            SysFilter::All => (format!("/{system}?list={list}"), cache::FileStamp::default(), system_name(system).to_string()),
        };
        let v = self.cache.verdicts(&self.work)?;
        let loaded = [self.load(system)?];
        let mut h = Sha256::new();
        h.update(url_key.as_bytes());
        set_stamp.update_hash(&mut h);
        self.sig_common(&mut h, &loaded, &v)?;
        let sig: [u8; 32] = h.finalize().into();
        self.cached(url_key, sig, accept_gzip, || {
            let mut idx = None;
            let mut picked = self.games_of(&loaded[0], &v, &mut idx);
            if let SysFilter::Set(_, want) | SysFilter::Only(_, want) = &filter {
                picked = filter_slim(picked, want);
            }
            self.gallery(&title, &picked, &v, list)
        })
    }

    fn front(&self, tab: &str) -> Result<Reply, String> {
        let file = self.board.as_deref().unwrap_or(Path::new(""));
        Ok(reply(200, "text/html; charset=utf-8", board::page_cached_tab(file, &self.work, self.by_game, tab, &self.cache, &self.counts)?))
    }

    fn page_all(&self, query: &str, accept_gzip: bool) -> Result<HttpReply, String> {
        let params = parse_query(query);
        let Some(&name) = params.get("set") else {
            return Ok(plain(400, "Missing set parameter.").into());
        };
        let Some(want) = read_set_all(&self.work, name)? else {
            return Ok(plain(404, "No such review set.").into());
        };
        let list = list_of(query);
        let set_stamp = cache::FileStamp::of(&self.work.join("review").join(format!("{name}.txt")));
        let url_key = format!("/all?set={name}&list={list}");
        let systems: BTreeSet<&str> = want.iter().map(|(s, _)| s.as_str()).collect();
        let v = self.cache.verdicts(&self.work)?;
        let loaded = systems.into_iter().map(|s| self.load(s)).collect::<Result<Vec<_>, _>>()?;
        let mut h = Sha256::new();
        h.update(url_key.as_bytes());
        set_stamp.update_hash(&mut h);
        self.sig_common(&mut h, &loaded, &v)?;
        let sig: [u8; 32] = h.finalize().into();
        self.cached(url_key, sig, accept_gzip, || {
            let mut idx: Vec<Option<cache::GameIndices>> = vec![None; loaded.len()];
            let mut pool = Vec::new();
            for (l, i) in loaded.iter().zip(idx.iter_mut()) {
                pool.extend(self.games_of(l, &v, i));
            }
            self.gallery(name, &filter_slim_all(pool, &want), &v, list)
        })
    }

    /// Every adult-tagged dump, each system's, by name.
    fn page_adult(&self, accept_gzip: bool) -> Result<HttpReply, String> {
        let (_, adult) = self.cache.adult(&self.work)?;
        let want: HashSet<(String, String)> = adult.iter().filter(|a| known(&a.system)).map(|a| a.key()).collect();
        let systems: BTreeSet<&str> = want.iter().map(|(s, _)| s.as_str()).collect();
        let v = self.cache.verdicts(&self.work)?;
        let loaded = systems.into_iter().map(|s| self.load(s)).collect::<Result<Vec<_>, _>>()?;
        let mut h = Sha256::new();
        h.update(b"/adult");
        self.sig_common(&mut h, &loaded, &v)?;
        let sig: [u8; 32] = h.finalize().into();
        self.cached("/adult".into(), sig, accept_gzip, || {
            // A tagged dump under its game's name when it is the copy shown, by its own name when not.
            let mut idx: Vec<Option<cache::GameIndices>> = vec![None; loaded.len()];
            let mut names: HashMap<(&str, &str), Option<&str>> = HashMap::new();
            for (l, i) in loaded.iter().zip(idx.iter_mut()) {
                for (r, name) in self.games_of(l, &v, i) {
                    names.insert((r.system.as_str(), r.sha1.as_str()), name);
                }
            }
            let mut picked: Vec<(&sheet::SlimReport, Option<&str>)> = Vec::new();
            for (_, reps, ..) in &loaded {
                for r in reps.iter() {
                    if want.contains(&(r.system.clone(), r.sha1.clone())) {
                        picked.push((r, names.get(&(r.system.as_str(), r.sha1.as_str())).copied().flatten()));
                    }
                }
            }
            picked.sort_by_cached_key(|(r, name)| (name.unwrap_or(&r.name).to_lowercase(), r.system.clone()));
            self.gallery("Adult-tagged games", &picked, &v, "adult")
        })
    }
}

/// One request off a connection: None when it closed, or sent what isn't a request.
struct Request {
    method: String,
    url: String,
    heads: HashMap<String, String>, // names in lower case
    last: bool,                     // the connection closes after it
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
    std::io::copy(&mut from.by_ref().take(n as u64), &mut std::io::sink()).ok().filter(|&got| got == n as u64)?; // nothing is read from it
    let last = old || heads.get("connection").is_some_and(|c| c.eq_ignore_ascii_case("close"));
    Some(Request { method, url, heads, last })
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
        let ask = Ask { method: &r.method, url: &r.url, host: head("host") };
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
            let _ = site.front("board"); // counted now, so the first visit doesn't wait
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
