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

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use sha2::{Digest, Sha256};

use crate::{adult, board, games, pixels, publish, rotate, sheet, systems, verdicts};

/// The header a post must carry.
const ASKED: &str = "x-picture-disc";
const HEAD: u64 = 32 << 10; // bytes in a request's headers
const MOST: usize = 8 << 20; // bytes in a post
const IDLE: Duration = Duration::from_secs(60);
const CONNECTIONS: usize = 64; // a browser opens six

pub struct Site {
    work: PathBuf,
    first: String,
    hosts: Vec<String>, // the names this page answers to
    by_game: bool,
    board: Option<PathBuf>,
    counts: board::Counts, // the front page's, from earlier loads
    marks: Mutex<()>,      // held while verdicts.tsv is read and written back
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

impl Site {
    pub fn new(work: &Path, first: &str, hosts: &[String], by_game: bool) -> Site {
        Site {
            work: work.into(),
            first: first.into(),
            hosts: hosts.to_vec(),
            by_game,
            board: None,
            counts: board::Counts::default(),
            marks: Mutex::new(()),
        }
    }

    /// With a front page, from this board file.
    pub fn with_board(self, file: Option<PathBuf>) -> Site {
        Site { board: file, ..self }
    }

    pub fn answer(&self, ask: &Ask) -> Reply {
        if !self.hosts.iter().any(|h| h == ask.host) {
            return plain(403, "This page is served under another address.");
        }
        let (path, query) = ask.url.split_once('?').unwrap_or((ask.url, ""));
        let parts: Vec<&str> = path.split('/').skip(1).collect();
        let done = match (ask.method, parts.as_slice()) {
            ("GET", [""]) if self.board.is_some() => self.front(),
            ("GET", [""]) => Ok(reply(302, &format!("/{}", self.first), "")),
            ("GET", ["frames", system, sha1, name]) => Ok(self.frame(system, sha1, name)),
            ("GET", ["all"]) => self.page_all(query),
            ("GET", ["all", "marks"]) => self.so_far_all(),
            ("GET", ["all", "adult"]) => self.adult_so_far_all(),
            ("GET", ["all", "rotate"]) => self.rotate_so_far_all(),
            ("GET", [system]) if known(system) => self.page(system, query),
            ("GET", [system, "marks"]) if known(system) => self.so_far(system),
            ("GET", [system, "adult"]) if known(system) => self.adult_so_far(system),
            ("GET", [system, "rotate"]) if known(system) => self.rotate_so_far(system),
            ("POST", ["marks"]) if ask.asked => return self.mark(ask.body).map_or_else(|e| plain(400, &e), |()| plain(200, "saved")),
            ("POST", ["marks"]) => Ok(plain(403, "Not from this page.")),
            ("POST", ["adult"]) if ask.asked => return self.set_adult(ask.body).map_or_else(|e| plain(400, &e), |()| plain(200, "saved")),
            ("POST", ["adult"]) => Ok(plain(403, "Not from this page.")),
            ("POST", ["rotate"]) if ask.asked => {
                return self.set_rotate(ask.body).map_or_else(|e| plain(400, &e), |()| plain(200, "saved"))
            }
            ("POST", ["rotate"]) => Ok(plain(403, "Not from this page.")),
            _ => Ok(plain(404, "Nothing here.")),
        };
        done.unwrap_or_else(|e| plain(500, &e))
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

    fn page(&self, system: &str, query: &str) -> Result<Reply, String> {
        let mut picked = sheet::reports(&self.work, Some(system));
        if self.by_game {
            picked = games::one_a_game(picked, &self.work)?;
        }
        let params = parse_query(query);
        let (sample, id_suffix) = if let Some(&name) = params.get("set") {
            let Some(want) = read_set(&self.work, system, name)? else {
                return Ok(plain(404, "No such review set."));
            };
            picked = filter_reports(picked, &want);
            (true, Some(format!("set-{name}")))
        } else if let Some(&csv) = params.get("only") {
            let mut want = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for item in csv.split(',') {
                let s = item.trim();
                if is_sha1(s) {
                    let lower = s.to_ascii_lowercase();
                    if seen.insert(lower.clone()) {
                        want.push(lower);
                    }
                }
            }
            if want.is_empty() {
                return Ok(plain(400, "No valid sha1s in only."));
            }
            picked = filter_reports(picked, &want);
            let short = pixels::hex(&Sha256::digest(want.join(",").as_bytes()))[..12].to_string();
            (true, Some(format!("only-{short}")))
        } else {
            (false, None)
        };
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        let out = sheet::resolve(&self.work).join(system);
        Ok(reply(
            200,
            "text/html; charset=utf-8",
            sheet::html(&self.work, &out, Some(system), &picked, sample, true, id_suffix.as_deref())?,
        ))
    }

    fn front(&self) -> Result<Reply, String> {
        let marks = {
            let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
            board::marks(&self.work)?
        };
        let file = self.board.as_deref().unwrap_or(Path::new(""));
        Ok(reply(200, "text/html; charset=utf-8", board::page(file, &self.work, self.by_game, &marks, &self.counts)?))
    }

    fn page_all(&self, query: &str) -> Result<Reply, String> {
        let params = parse_query(query);
        let Some(&name) = params.get("set") else {
            return Ok(plain(400, "Missing set parameter."));
        };
        let Some(want) = read_set_all(&self.work, name)? else {
            return Ok(plain(404, "No such review set."));
        };
        let mut systems: Vec<String> = Vec::new();
        for (sys, _) in &want {
            if !systems.contains(sys) {
                systems.push(sys.clone());
            }
        }
        let mut pool = Vec::new();
        for sys in &systems {
            let mut reps = sheet::reports(&self.work, Some(sys));
            if self.by_game {
                reps = games::one_a_game(reps, &self.work)?;
            }
            pool.extend(reps);
        }
        let picked = filter_reports_all(pool, &want);
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        let out = sheet::resolve(&self.work).join("all");
        let id_suffix = format!("set-{name}");
        Ok(reply(200, "text/html; charset=utf-8", sheet::html(&self.work, &out, None, &picked, true, true, Some(&id_suffix))?))
    }

    fn so_far_all(&self) -> Result<Reply, String> {
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        let lines = board::marks(&self.work)?;
        let of = lines.iter().map(|v| (v.system.as_str(), v.sha1.as_str())).collect();
        Ok(reply(200, "application/json", Value::from(sheet::keyed(&lines, &of)).to_string()))
    }

    fn adult_so_far_all(&self) -> Result<Reply, String> {
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        let mut list: Vec<String> =
            adult::read(&self.work.join("adult.tsv"))?.into_iter().map(|a| format!("{}:{}", a.system, a.sha1)).collect();
        list.sort();
        list.dedup();
        Ok(reply(200, "application/json", Value::from(list).to_string()))
    }

    fn rotate_so_far_all(&self) -> Result<Reply, String> {
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        let mut map = serde_json::Map::new();
        for r in rotate::read(&self.work.join("rotate.tsv"))? {
            map.insert(format!("{}:{}", r.system, r.sha1), Value::from(r.degrees));
        }
        Ok(reply(200, "application/json", Value::Object(map).to_string()))
    }

    fn so_far(&self, system: &str) -> Result<Reply, String> {
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        let lines = board::marks(&self.work)?;
        let of = lines.iter().filter(|v| v.system == system).map(|v| (v.system.as_str(), v.sha1.as_str())).collect();
        Ok(reply(200, "application/json", Value::from(sheet::keyed(&lines, &of)).to_string()))
    }

    fn adult_so_far(&self, system: &str) -> Result<Reply, String> {
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        let mut list: Vec<String> = adult::read(&self.work.join("adult.tsv"))?
            .into_iter()
            .filter(|a| a.system == system)
            .map(|a| format!("{}:{}", a.system, a.sha1))
            .collect();
        list.sort();
        list.dedup();
        Ok(reply(200, "application/json", Value::from(list).to_string()))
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
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        adult::toggle(&self.work, system, &sha1, is_adult, &publish::today())
    }

    fn rotate_so_far(&self, system: &str) -> Result<Reply, String> {
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        let mut map = serde_json::Map::new();
        for r in rotate::read(&self.work.join("rotate.tsv"))?.into_iter().filter(|r| r.system == system) {
            map.insert(format!("{}:{}", r.system, r.sha1), Value::from(r.degrees));
        }
        Ok(reply(200, "application/json", Value::Object(map).to_string()))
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
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        rotate::set(&self.work, system, &sha1, degrees, &publish::today())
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
        let _held = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        verdicts::write(&self.work.join("verdicts.tsv"), &verdicts::merge(&board::marks(&self.work)?, &new, &shown))
            .map_err(|e| e.to_string())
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

fn respond(to: &mut impl Write, mut r: Reply, gzip: bool, last: bool) -> std::io::Result<()> {
    let mut heads = format!("HTTP/1.1 {}\r\nX-Content-Type-Options: nosniff\r\n", r.status);
    heads += &format!("{}: {}\r\n", if r.status == 302 { "Location" } else { "Content-Type" }, r.what);
    // A take's id is its picture's own, so a frame never changes.
    let png = r.what == "image/png";
    heads += if png { "Cache-Control: private, max-age=31536000, immutable\r\n" } else { "Cache-Control: no-store\r\n" };
    if gzip && !png && r.body.len() > 1000 {
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&r.body)?;
        r.body = z.finish()?;
        heads += "Content-Encoding: gzip\r\n";
    }
    if last {
        heads += "Connection: close\r\n";
    }
    heads += &format!("Content-Length: {}\r\n\r\n", r.body.len());
    to.write_all(&[heads.as_bytes(), &r.body].concat())
}

/// Answer what comes on one connection until it closes or is quiet for IDLE.
fn talk(site: &Site, stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(IDLE))?;
    stream.set_write_timeout(Some(IDLE))?;
    stream.set_nodelay(true)?;
    let mut to = stream.try_clone()?;
    let mut from = BufReader::new(stream);
    while let Some(r) = request(&mut from) {
        let head = |name: &str| r.heads.get(name).map_or("", String::as_str);
        let ask = Ask { method: &r.method, url: &r.url, host: head("host"), asked: r.heads.contains_key(ASKED), body: &r.body };
        respond(&mut to, site.answer(&ask), head("accept-encoding").contains("gzip"), r.last)?;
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
        std::thread::spawn(move || site.front()); // counted now, so the first visit doesn't wait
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
