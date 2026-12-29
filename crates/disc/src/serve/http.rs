//! Minimal stdlib HTTP/1.1 + HTTP/1.0 framing with CSRF checks and SSE streaming.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

const HEAD_LIMIT: u64 = 32 << 10;
const BODY_LIMIT: usize = 4 << 20;
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const SSE_KEEPALIVE: Duration = Duration::from_secs(15);
const CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; font-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub host: String,
    pub origin: String,
    pub sec_fetch_site: String,
    pub x_picture_disc: String,
    pub accept_gzip: bool,
    pub body: Vec<u8>,
    pub close: bool,
}

impl Request {
    pub fn get(url: &str, host: &str) -> Request {
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        Request {
            method: "GET".into(),
            path: path.into(),
            query: query.into(),
            host: host.into(),
            origin: String::new(),
            sec_fetch_site: String::new(),
            x_picture_disc: String::new(),
            accept_gzip: false,
            body: Vec::new(),
            close: true,
        }
    }

    pub fn post(url: &str, host: &str, body: Vec<u8>) -> Request {
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        Request {
            method: "POST".into(),
            path: path.into(),
            query: query.into(),
            host: host.into(),
            origin: format!("http://{host}"),
            sec_fetch_site: "same-origin".into(),
            x_picture_disc: "1".into(),
            accept_gzip: false,
            body,
            close: true,
        }
    }
}

pub enum Response {
    Bytes { status: u16, content_type: &'static str, body: Vec<u8>, cache_control: &'static str, location: Option<String> },
    Sse { rx: Receiver<String>, initial: Vec<String> },
}

impl Response {
    pub fn status(&self) -> u16 {
        match self {
            Response::Bytes { status, .. } => *status,
            Response::Sse { .. } => 200,
        }
    }

    pub fn body_bytes(&self) -> &[u8] {
        match self {
            Response::Bytes { body, .. } => body,
            Response::Sse { .. } => b"",
        }
    }

    pub fn json(status: u16, v: &serde_json::Value) -> Response {
        Response::Bytes {
            status,
            content_type: "application/json; charset=utf-8",
            body: v.to_string().into_bytes(),
            cache_control: "no-store",
            location: None,
        }
    }

    pub fn err(status: u16, msg: impl AsRef<str>) -> Response {
        Response::json(status, &serde_json::json!({ "error": msg.as_ref() }))
    }

    pub fn text(status: u16, content_type: &'static str, body: impl Into<Vec<u8>>, cache_control: &'static str) -> Response {
        Response::Bytes { status, content_type, body: body.into(), cache_control, location: None }
    }

    pub fn redirect(location: &str) -> Response {
        Response::Bytes {
            status: 302,
            content_type: "text/plain; charset=utf-8",
            body: Vec::new(),
            cache_control: "no-store",
            location: Some(location.to_string()),
        }
    }
}

/// Normalize a `Host` header value for comparison (lowercase, strip default `:80`/`:443`).
pub fn normalize_host(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if let Some(rest) = lower.strip_suffix(":80") {
        rest.to_string()
    } else if let Some(rest) = lower.strip_suffix(":443") {
        rest.to_string()
    } else {
        lower
    }
}

/// Return true if `host` matches one of the allowed host entries.
pub fn host_allowed(host: &str, allowed: &[String]) -> bool {
    if host.is_empty() {
        return false;
    }
    let norm = normalize_host(host);
    allowed.iter().any(|h| normalize_host(h) == norm)
}

/// Extract `host[:port]` from an `Origin` header (`http://host[:port]` or `https://host[:port]`).
fn origin_host(origin: &str) -> Option<&str> {
    let rest = origin.trim().strip_prefix("http://").or_else(|| origin.trim().strip_prefix("https://"))?;
    let authority = rest.split('/').next().unwrap_or(rest);
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(authority)
}

/// Enforce Host allowlist, read-only mode, and CSRF defenses before dispatching any request.
pub fn check_security(req: &Request, allowed_hosts: &[String], read_only: bool) -> Option<Response> {
    if !host_allowed(&req.host, allowed_hosts) {
        return Some(Response::err(403, "This server is served under another address."));
    }
    let is_safe = req.method == "GET" || req.method == "HEAD";
    if read_only && !is_safe {
        return Some(Response::err(405, "Server is in read-only mode."));
    }
    if !is_safe {
        if req.x_picture_disc != "1" {
            return Some(Response::err(403, "Missing X-Picture-Disc header."));
        }
        if !req.origin.is_empty() {
            match origin_host(&req.origin) {
                Some(oh) if normalize_host(oh) == normalize_host(&req.host) => {}
                _ => return Some(Response::err(403, "Cross-origin write refused.")),
            }
        }
        if !req.sec_fetch_site.is_empty()
            && !req.sec_fetch_site.eq_ignore_ascii_case("same-origin")
            && !req.sec_fetch_site.eq_ignore_ascii_case("none")
        {
            return Some(Response::err(403, "Cross-site write refused."));
        }
    }
    None
}

/// Decode URL-encoded query string pairs into a HashMap.
pub fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (url_decode(k), url_decode(v)),
            None => (url_decode(p), String::new()),
        })
        .collect()
}

pub fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_header_token(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~')
        })
}

fn read_request(from: &mut impl BufRead) -> Option<Result<Request, u16>> {
    let mut head = from.by_ref().take(HEAD_LIMIT);
    let mut line = || {
        let mut l = String::new();
        let n = head.read_line(&mut l).ok()?;
        if n == 0 {
            return None;
        }
        l.ends_with('\n').then(|| l.trim_end().to_string())
    };
    let first = line()?;
    let mut parts = first.split(' ');
    let method = parts.next()?.to_string();
    let raw_url = parts.next()?.to_string();
    let is_http10 = match parts.next()? {
        "HTTP/1.1" => false,
        "HTTP/1.0" => true,
        _ => return None,
    };
    if parts.next().is_some() {
        return Some(Err(400));
    }
    let mut heads = HashMap::new();
    loop {
        let l = line()?;
        if l.is_empty() {
            break;
        }
        let Some((name, val)) = l.split_once(':') else { return Some(Err(400)) };
        if !is_header_token(name) {
            return Some(Err(400));
        }
        let key = name.to_ascii_lowercase();
        if (key == "content-length" || key == "host") && heads.contains_key(&key) {
            return Some(Err(400));
        }
        heads.insert(key, val.trim().to_string());
    }
    if heads.contains_key("transfer-encoding") {
        return Some(Err(411));
    }
    let content_len: usize = match heads.get("content-length") {
        None => 0,
        Some(v) => {
            if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                return Some(Err(400));
            }
            match v.parse::<usize>() {
                Ok(n) if n <= BODY_LIMIT => n,
                Ok(_) => return Some(Err(413)),
                Err(_) => return Some(Err(400)),
            }
        }
    };
    let mut body = vec![0u8; content_len];
    if content_len > 0 && from.read_exact(&mut body).is_err() {
        return None;
    }
    let (path, query) = raw_url.split_once('?').unwrap_or((&raw_url, ""));
    let get = |k: &str| heads.get(k).cloned().unwrap_or_default();
    let close = is_http10 || heads.get("connection").is_some_and(|c| c.eq_ignore_ascii_case("close"));
    let decoded_path = url_decode(path);
    if decoded_path.contains('\0') {
        return Some(Err(400));
    }
    Some(Ok(Request {
        method,
        path: decoded_path,
        query: query.to_string(),
        host: get("host"),
        origin: get("origin"),
        sec_fetch_site: get("sec-fetch-site"),
        x_picture_disc: get("x-picture-disc"),
        accept_gzip: get("accept-encoding").contains("gzip"),
        body,
        close,
    }))
}

fn gzip_bytes(raw: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(raw)?;
    z.finish()
}

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        302 => "Found",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    }
}

fn write_bytes(to: &mut impl Write, resp: Response, is_head: bool, accept_gzip: bool, close: bool) -> std::io::Result<()> {
    let Response::Bytes { status, content_type, body, cache_control, location } = resp else { return Ok(()) };
    let compressible = !content_type.starts_with("image/") && !content_type.starts_with("font/") && body.len() > 1000;
    let (out_body, gz): (Vec<u8>, bool) = if accept_gzip && compressible && !is_head {
        match gzip_bytes(&body) {
            Ok(g) => (g, true),
            Err(_) => (body, false),
        }
    } else {
        (body, false)
    };
    let len = out_body.len();
    let mut h = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nCache-Control: {cache_control}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: {CSP}\r\n",
        status_reason(status)
    );
    if let Some(loc) = location {
        h.push_str(&format!("Location: {loc}\r\n"));
    }
    if gz {
        h.push_str("Content-Encoding: gzip\r\n");
    }
    if close {
        h.push_str("Connection: close\r\n");
    }
    h.push_str(&format!("Content-Length: {len}\r\n\r\n"));
    to.write_all(h.as_bytes())?;
    if !is_head && !out_body.is_empty() {
        to.write_all(&out_body)?;
    }
    to.flush()
}

fn write_sse(stream: &TcpStream, to: &mut impl Write, rx: Receiver<String>, initial: Vec<String>) -> std::io::Result<()> {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    to.write_all(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: {CSP}\r\nX-Accel-Buffering: no\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )?;
    for msg in initial {
        to.write_all(msg.as_bytes())?;
    }
    to.flush()?;
    loop {
        match rx.recv_timeout(SSE_KEEPALIVE) {
            Ok(msg) => {
                to.write_all(msg.as_bytes())?;
                to.flush()?;
            }
            Err(RecvTimeoutError::Timeout) => {
                to.write_all(b": keepalive\n\n")?;
                to.flush()?;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    Ok(())
}

pub fn serve_connection(stream: TcpStream, handler: impl Fn(&Request) -> Response) -> std::io::Result<()> {
    stream.set_read_timeout(Some(IDLE_TIMEOUT))?;
    stream.set_write_timeout(Some(IDLE_TIMEOUT))?;
    stream.set_nodelay(true)?;
    let write_stream = stream.try_clone()?;
    let mut to = BufWriter::with_capacity(64 * 1024, write_stream.try_clone()?);
    let mut from = BufReader::new(stream);
    while let Some(parsed) = read_request(&mut from) {
        let req = match parsed {
            Ok(r) => r,
            Err(code) => {
                let _ = write_bytes(&mut to, Response::err(code, status_reason(code)), false, false, true);
                break;
            }
        };
        let close = req.close;
        let is_head = req.method == "HEAD";
        let accept_gzip = req.accept_gzip;
        match handler(&req) {
            Response::Sse { rx, initial } => {
                let _ = write_sse(&write_stream, &mut to, rx, initial);
                break;
            }
            resp => {
                write_bytes(&mut to, resp, is_head, accept_gzip, close)?;
            }
        }
        if close {
            break;
        }
    }
    Ok(())
}
