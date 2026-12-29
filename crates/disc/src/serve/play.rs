//! Browser Hand-Play Studio (`picture-disc dev play` session manager) plus
//! Formulas browsing and zero-image `--share` submission export.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::batch;
use crate::exclude;
use crate::formula;
use crate::library;
use crate::pixels;
use crate::systems;
use crate::verify;

const MAX_SESSIONS: usize = 4;
const SESSION_IDLE: Duration = Duration::from_secs(15 * 60);
const START_TIMEOUT: Duration = Duration::from_secs(15);
const CMD_TIMEOUT: Duration = Duration::from_secs(30);
const SIGKILL: i32 = 9;

struct PlaySession {
    id: String,
    system: String,
    sha1: String,
    rom: PathBuf,
    dir: PathBuf,
    child: Child,
    pid: i32,
    last_active: Instant,
}

#[derive(Default)]
pub struct PlayManager {
    sessions: Mutex<HashMap<String, PlaySession>>,
    seq: AtomicU64,
}

fn is_valid_session_id(s: &str) -> bool {
    verify::is_hex(s, 32)
}

fn is_valid_shot_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".png") else { return false };
    stem.len() == 6 && stem.bytes().all(|b| b.is_ascii_digit())
}

fn make_session_id(seq: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let mut h = Sha256::new();
    h.update(now.to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.update(seq.to_le_bytes());
    pixels::hex(&h.finalize())[..32].to_string()
}

fn send_sock(sock: &Path, line: &str) -> Result<Value, String> {
    let mut stream = UnixStream::connect(sock).map_err(|e| format!("play socket unavailable: {e}"))?;
    let _ = stream.set_read_timeout(Some(CMD_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CMD_TIMEOUT));
    stream.write_all(format!("{line}\n").as_bytes()).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    reader.read_line(&mut resp).map_err(|e| format!("play read failed: {e}"))?;
    if resp.trim().is_empty() {
        return Err("play session closed unexpectedly.".into());
    }
    serde_json::from_str(&resp).map_err(|e| format!("invalid play reply: {e}"))
}

fn rewrite_shots(session_id: &str, mut reply: Value) -> Value {
    if let Some(arr) = reply.get_mut("shots").and_then(Value::as_array_mut) {
        for item in arr.iter_mut() {
            let file_opt =
                item.get("file").and_then(Value::as_str).or_else(|| item.as_array().and_then(|a| a.get(1)).and_then(Value::as_str));
            if let Some(raw_path) = file_opt {
                let base = Path::new(raw_path).file_name().unwrap_or_default().to_string_lossy().into_owned();
                if is_valid_shot_name(&base) {
                    let url = format!("/api/play/{session_id}/shot/{base}");
                    if item.is_object() {
                        item["url"] = json!(url);
                        item["file"] = json!(base);
                    } else if let Some(a) = item.as_array_mut() {
                        if a.len() >= 2 {
                            a[1] = json!(url);
                        }
                    }
                }
            }
        }
    }
    if let Some(obj) = reply.get_mut("pictures").and_then(Value::as_object_mut) {
        for val in obj.values_mut() {
            if let Some(raw_path) = val.as_str() {
                let base = Path::new(raw_path).file_name().unwrap_or_default().to_string_lossy().into_owned();
                if is_valid_shot_name(&base) {
                    *val = json!(format!("/api/play/{session_id}/shot/{base}"));
                }
            }
        }
    }
    reply
}

impl PlayManager {
    pub fn list(&self) -> Vec<Value> {
        let g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        g.values().map(|s| json!({ "id": s.id, "system": s.system, "sha1": s.sha1, "idle_s": s.last_active.elapsed().as_secs() })).collect()
    }

    pub fn reap_idle(&self) {
        let dead: Vec<PlaySession> = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let ids: Vec<String> = g.iter().filter(|(_, s)| s.last_active.elapsed() > SESSION_IDLE).map(|(k, _)| k.clone()).collect();
            ids.into_iter().filter_map(|id| g.remove(&id)).collect()
        };
        for s in dead {
            terminate(s);
        }
    }

    pub fn start(&self, work: &Path, cores_dir: &Path, system: &str, sha1: &str) -> Result<Value, (u16, String)> {
        self.reap_idle();
        if systems::get(system).is_none() || !verify::is_hex(sha1, 40) {
            return Err((400, "Invalid system or sha1.".into()));
        }
        let sha1 = sha1.to_ascii_lowercase();
        if exclude::set(work).contains(&sha1) {
            return Err((403, "That dump is excluded and cannot be booted.".into()));
        }
        {
            let g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if g.len() >= MAX_SESSIONS {
                return Err((429, format!("Maximum {MAX_SESSIONS} concurrent Hand-Play sessions active.")));
            }
        }
        let hashes = library::Hashes::new(work);
        let rom_str = hashes
            .sha1(&sha1)
            .into_iter()
            .find(|p| Path::new(p).is_file())
            .ok_or_else(|| (404, "No local ROM path found for that SHA-1 in hashes.jsonl. Run Scan first.".to_string()))?;
        let rom = PathBuf::from(rom_str);
        let id = make_session_id(self.seq.fetch_add(1, Ordering::Relaxed));
        let dir = work.join("play-sessions").join(&id);
        std::fs::create_dir_all(&dir).map_err(|e| (500, e.to_string()))?;

        let exe = std::env::current_exe().map_err(|e| (500, e.to_string()))?;
        let mut cmd = Command::new(exe);
        cmd.args(["dev", "play"]).arg(&dir).arg(&rom).args(["--system", system]).arg("--cores").arg(cores_dir).arg("--work").arg(work);
        let existing_script = batch::script_path(work, system, &sha1);
        if existing_script.is_file() {
            cmd.arg("--script").arg(&existing_script);
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        retro::sys::own_session(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| {
            let _ = std::fs::remove_dir_all(&dir);
            (500, format!("failed to launch dev play: {e}"))
        })?;
        let pid = child.id() as i32;

        // Wait until start or failed marker appears.
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if dir.join("start").is_file() {
                break;
            }
            if dir.join("failed").is_file() {
                let why = std::fs::read_to_string(dir.join("failed")).unwrap_or_else(|_| "failed to start".into());
                retro::sys::kill(-pid, SIGKILL);
                let _ = child.wait();
                let _ = std::fs::remove_dir_all(&dir);
                return Err((500, why.trim().to_string()));
            }
            if let Ok(Some(st)) = child.try_wait() {
                let _ = std::fs::remove_dir_all(&dir);
                return Err((500, format!("dev play exited early ({st})")));
            }
            if Instant::now() >= deadline {
                retro::sys::kill(-pid, SIGKILL);
                let _ = child.wait();
                let _ = std::fs::remove_dir_all(&dir);
                return Err((500, "Timed out waiting for core to boot.".into()));
            }
            std::thread::sleep(Duration::from_millis(80));
        }

        let initial = send_sock(&dir.join("sock"), "shot").map(|r| rewrite_shots(&id, r)).unwrap_or_else(|_| json!({}));
        let script = std::fs::read(&existing_script).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            g.insert(
                id.clone(),
                PlaySession {
                    id: id.clone(),
                    system: system.to_string(),
                    sha1: sha1.clone(),
                    rom,
                    dir,
                    child,
                    pid,
                    last_active: Instant::now(),
                },
            );
        }
        Ok(json!({ "id": id, "system": system, "sha1": sha1, "state": initial, "script": script }))
    }

    pub fn command(&self, id: &str, cmd_str: &str) -> Result<Value, (u16, String)> {
        if !is_valid_session_id(id) {
            return Err((400, "Invalid session id.".into()));
        }
        let cleaned = cmd_str.trim();
        if cleaned.is_empty() || cleaned.len() > 512 || cleaned.contains(['\n', '\r', '\0']) {
            return Err((400, "Invalid command string.".into()));
        }
        if cleaned.split(';').any(|part| part.trim().eq_ignore_ascii_case("quit")) {
            return Err((400, "Use /close to stop the session.".into()));
        }
        let sock = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = g.get_mut(id).ok_or_else(|| (404, "Session not found.".to_string()))?;
            s.last_active = Instant::now();
            s.dir.join("sock")
        };
        let reply = send_sock(&sock, cleaned).map_err(|e| (500, e))?;
        Ok(rewrite_shots(id, reply))
    }

    pub fn shot_bytes(&self, id: &str, name: &str) -> Result<Vec<u8>, (u16, String)> {
        if !is_valid_session_id(id) || !is_valid_shot_name(name) {
            return Err((404, "No such shot.".into()));
        }
        let dir = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = g.get_mut(id).ok_or_else(|| (404, "Session not found.".to_string()))?;
            s.last_active = Instant::now();
            s.dir.clone()
        };
        let p = dir.join("shots").join(name);
        if p.is_file() {
            return std::fs::read(&p).map_err(|_| (404, "No such shot.".into()));
        }
        std::fs::read(dir.join(name)).map_err(|_| (404, "No such shot.".into()))
    }

    pub fn verify_script(&self, work: &Path, cores_dir: &Path, id: &str, script: &Value) -> Result<Value, (u16, String)> {
        let (system, sha1, rom, dir) = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = g.get_mut(id).ok_or_else(|| (404, "Session not found.".to_string()))?;
            s.last_active = Instant::now();
            (s.system.clone(), s.sha1.clone(), s.rom.clone(), s.dir.clone())
        };
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let tmp_work = dir.join(format!("verify-{stamp}"));
        let tmp_script = dir.join(format!("verify-{stamp}.json"));
        std::fs::create_dir_all(&tmp_work).map_err(|e| (500, e.to_string()))?;
        std::fs::write(&tmp_script, serde_json::to_vec_pretty(script).map_err(|e| (400, e.to_string()))?)
            .map_err(|e| (500, e.to_string()))?;
        let exe = std::env::current_exe().map_err(|e| (500, e.to_string()))?;
        let out = Command::new(exe)
            .args(["capture"])
            .arg(&rom)
            .args(["--system", &system])
            .arg("--cores")
            .arg(cores_dir)
            .arg("--work")
            .arg(&tmp_work)
            .arg("--script")
            .arg(&tmp_script)
            .output()
            .map_err(|e| {
                let _ = std::fs::remove_dir_all(&tmp_work);
                let _ = std::fs::remove_file(&tmp_script);
                (500, e.to_string())
            })?;
        let report = batch::read_report(&tmp_work, &system, &sha1);
        let _ = std::fs::remove_dir_all(&tmp_work);
        let _ = std::fs::remove_file(&tmp_script);
        let _ = work;
        let Some(r) = report else {
            return Err((500, String::from_utf8_lossy(&out.stderr).trim().to_string()));
        };
        let kept = r.get("takes").and_then(Value::as_array).map_or(0, Vec::len);
        let unstable = r
            .get("rejects")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|t| t.get("reason").and_then(Value::as_str) == Some("unstable"))
            .count();
        Ok(json!({ "ok": r.get("ok") == Some(&Value::Bool(true)), "kept": kept, "unstable": unstable, "report": r }))
    }

    pub fn close(&self, id: &str) -> Result<Value, (u16, String)> {
        let s = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            g.remove(id).ok_or_else(|| (404, "Session not found.".to_string()))?
        };
        terminate(s);
        Ok(json!({ "ok": true }))
    }

    pub fn shutdown(&self) {
        let all: Vec<PlaySession> = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            g.drain().map(|(_, s)| s).collect()
        };
        for s in all {
            terminate(s);
        }
    }
}

impl Drop for PlayManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn terminate(mut s: PlaySession) {
    let _ = send_sock(&s.dir.join("sock"), "quit");
    std::thread::sleep(Duration::from_millis(120));
    retro::sys::kill(-s.pid, SIGKILL);
    let _ = s.child.wait();
    let _ = std::fs::remove_dir_all(&s.dir);
}

/// Atomically save a hand-play script JSON into `<work>/scripts/<system>/<sha1>.json`.
pub fn save_script(work: &Path, system: &str, sha1: &str, script: &Value) -> Result<PathBuf, (u16, String)> {
    if systems::get(system).is_none() || !verify::is_hex(sha1, 40) {
        return Err((400, "Invalid system or sha1.".into()));
    }
    if !script.is_object() {
        return Err((400, "Script must be a JSON object.".into()));
    }
    let sha1 = sha1.to_ascii_lowercase();
    let dest = batch::script_path(work, system, &sha1);
    std::fs::create_dir_all(dest.parent().expect("script dir")).map_err(|e| (500, e.to_string()))?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let tmp = dest.with_file_name(format!("{sha1}.{}.{stamp}.tmp", std::process::id()));
    let bytes = serde_json::to_vec_pretty(script).map_err(|e| (400, e.to_string()))?;
    std::fs::write(&tmp, bytes).map_err(|e| (500, e.to_string()))?;
    if let Err(e) = crate::run::read_script_file(&tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err((400, format!("Invalid script: {e}")));
    }
    std::fs::rename(&tmp, &dest).map_err(|e| (500, e.to_string()))?;
    Ok(dest)
}

/// List available formulas by system (and optional sha1s for one system).
pub fn formulas_list(work: &Path, system_filter: Option<&str>) -> Value {
    let root = work.join("formulas");
    let mut by_sys: Vec<Value> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut total = 0u64;
    if let Ok(rd) = std::fs::read_dir(&root) {
        let mut syss: Vec<String> = rd
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().to_str().map(String::from))
            .filter(|s| systems::get(s).is_some())
            .collect();
        syss.sort();
        for sys in syss {
            let mut shas: Vec<String> = std::fs::read_dir(root.join(&sys))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().is_some_and(|x| x == "json")).then(|| p.file_stem()?.to_str().map(String::from)).flatten()
                })
                .filter(|h| verify::is_hex(h, 40))
                .collect();
            shas.sort();
            total += shas.len() as u64;
            by_sys.push(json!({ "system": sys, "count": shas.len() }));
            if system_filter == Some(sys.as_str()) {
                items = shas.into_iter().take(500).collect();
            }
        }
    }
    json!({ "total": total, "systems": by_sys, "selected": system_filter, "sha1s": items })
}

pub fn formula_detail(work: &Path, system: &str, sha1: &str) -> Result<Value, (u16, String)> {
    if systems::get(system).is_none() || !verify::is_hex(sha1, 40) {
        return Err((400, "Invalid system or sha1.".into()));
    }
    let f = formula::read(&formula::path(work, system, &sha1.to_ascii_lowercase())).map_err(|e| (404, e))?;
    serde_json::to_value(f).map_err(|e| (500, e.to_string()))
}

/// Build a zero-image submission JSON from a dump's report for Deep-Cuts/pressings.
pub fn share_export(work: &Path, system: &str, sha1: &str) -> Result<Value, (u16, String)> {
    if systems::get(system).is_none() || !verify::is_hex(sha1, 40) {
        return Err((400, "Invalid system or sha1.".into()));
    }
    let sha1 = sha1.to_ascii_lowercase();
    let report = batch::read_report(work, system, &sha1).ok_or_else(|| (404, "No report for that dump.".to_string()))?;
    let sub = verify::share(&report).map_err(|e| (400, e))?;
    let text = verify::submission_text(&sub);
    Ok(json!({ "ok": true, "submission": sub, "text": text }))
}
