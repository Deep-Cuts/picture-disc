//! Browser Hand-Play Studio (`picture-disc dev play` session manager) plus
//! Formulas browsing and zero-image `--share` submission export.
//!
//! Each `dev play` child is spawned from a dedicated supervisor thread so `PR_SET_PDEATHSIG`
//! never kills the session when the HTTP connection thread closes.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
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
const VERIFY_TIMEOUT: Duration = Duration::from_secs(120);
const SIGKILL: i32 = 9;

struct PlaySession {
    id: String,
    system: String,
    sha1: String,
    rom: PathBuf,
    dir: PathBuf,
    pid: Option<i32>,
    ready: bool,
    cancel: Arc<AtomicBool>,
    cmd_lock: Arc<Mutex<()>>,
    last_active: Instant,
}

#[derive(Default)]
pub struct PlayManager {
    sessions: Mutex<HashMap<String, PlaySession>>,
    seq: AtomicU64,
}

struct CleanupDir(PathBuf);

impl Drop for CleanupDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        if let Some(parent) = dir.parent() {
            let mut b = std::fs::DirBuilder::new();
            b.recursive(true).mode(0o700);
            b.create(parent)?;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true).mode(0o700);
        b.create(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

fn play_sessions_root(work: &Path) -> PathBuf {
    let key = work.canonicalize().unwrap_or_else(|_| work.to_path_buf());
    let mut h = Sha256::new();
    h.update(key.to_string_lossy().as_bytes());
    let tag = &pixels::hex(&h.finalize())[..8];
    let candidate = std::env::temp_dir().join(format!("pd-play-{tag}"));
    // Unix domain socket sun_path limit is ~108 bytes; leave room for "/<32-hex>/sock\0".
    if candidate.as_os_str().len() + 39 >= 104 {
        PathBuf::from("/tmp").join(format!("pd-play-{tag}"))
    } else {
        candidate
    }
}

fn format_failed_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if let Some(err) = v.get("error").and_then(Value::as_str) {
            let detail = v.get("detail").and_then(Value::as_str).unwrap_or("").trim();
            return if detail.is_empty() { err.to_string() } else { format!("{err}: {detail}") };
        }
    }
    if trimmed.chars().count() <= 500 {
        trimmed.to_string()
    } else {
        trimmed.chars().take(500).collect()
    }
}

/// Remove orphaned session and verify temp folders left behind by an unclean exit.
pub fn sweep_stale_dirs(work: &Path) {
    let targets = [work.join("play-sessions"), work.join("play-verify"), play_sessions_root(work)];
    for dir in targets {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    let _ = std::fs::remove_dir_all(&p);
                } else {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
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

fn send_sock_timeout(sock: &Path, line: &str, timeout: Duration) -> Result<Value, String> {
    let mut stream = UnixStream::connect(sock).map_err(|e| format!("play socket unavailable: {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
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

fn send_sock(sock: &Path, line: &str) -> Result<Value, String> {
    send_sock_timeout(sock, line, CMD_TIMEOUT)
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
        g.values()
            .filter(|s| s.ready)
            .map(|s| json!({ "id": s.id, "system": s.system, "sha1": s.sha1, "idle_s": s.last_active.elapsed().as_secs() }))
            .collect()
    }

    pub fn reap_idle(&self) {
        let dead: Vec<(PathBuf, Option<i32>, Arc<AtomicBool>)> = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let ids: Vec<String> =
                g.iter().filter(|(_, s)| s.ready && s.last_active.elapsed() > SESSION_IDLE).map(|(k, _)| k.clone()).collect();
            ids.into_iter().filter_map(|id| g.remove(&id).map(|s| (s.dir, s.pid, s.cancel))).collect()
        };
        for (dir, pid, cancel) in dead {
            terminate_session(dir, pid, cancel);
        }
    }

    pub fn validate_session(&self, id: &str, system: &str, sha1: &str) -> Result<(), (u16, String)> {
        if !is_valid_session_id(id) {
            return Err((400, "Invalid session id.".into()));
        }
        let g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let s = g.get(id).ok_or_else(|| (404, "Session not found.".to_string()))?;
        if !s.ready {
            return Err((409, "Session is still starting.".into()));
        }
        if s.system != system || s.sha1 != sha1.to_ascii_lowercase() {
            return Err((400, "Session does not match system/sha1.".into()));
        }
        Ok(())
    }

    pub fn start(
        self: &Arc<Self>,
        work: &Path,
        cores_dir: &Path,
        env_vars: &[(String, String)],
        system: &str,
        sha1: &str,
    ) -> Result<Value, (u16, String)> {
        self.reap_idle();
        if systems::get(system).is_none() || !verify::is_hex(sha1, 40) {
            return Err((400, "Invalid system or sha1.".into()));
        }
        let sha1 = sha1.to_ascii_lowercase();
        if exclude::set(work).contains(&sha1) {
            return Err((403, "That dump is excluded and cannot be booted.".into()));
        }
        let hashes = library::Hashes::new(work);
        let rom_str = hashes
            .sha1(&sha1)
            .into_iter()
            .find(|p| Path::new(p).is_file())
            .ok_or_else(|| (404, "No local ROM path found for that SHA-1 in hashes.jsonl. Run Scan first.".to_string()))?;
        let rom = PathBuf::from(rom_str);
        let id = make_session_id(self.seq.fetch_add(1, Ordering::Relaxed));
        let dir = play_sessions_root(work).join(&id);
        let cancel = Arc::new(AtomicBool::new(false));
        let boot_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        // Reserve slot under the lock BEFORE spawning so concurrent starts cannot exceed MAX_SESSIONS
        // and shutdown() sees booting sessions.
        {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if g.len() >= MAX_SESSIONS {
                return Err((429, format!("Maximum {MAX_SESSIONS} concurrent Hand-Play sessions active.")));
            }
            g.insert(
                id.clone(),
                PlaySession {
                    id: id.clone(),
                    system: system.to_string(),
                    sha1: sha1.clone(),
                    rom: rom.clone(),
                    dir: dir.clone(),
                    pid: None,
                    ready: false,
                    cancel: Arc::clone(&cancel),
                    cmd_lock: Arc::new(Mutex::new(())),
                    last_active: Instant::now(),
                },
            );
        }

        if let Err(e) = create_private_dir(&dir) {
            self.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            return Err((500, e.to_string()));
        }

        let existing_script = batch::script_path(work, system, &sha1);
        let (tx, rx) = mpsc::sync_channel::<Result<i32, String>>(1);
        let mgr = Arc::clone(self);
        let sup_id = id.clone();
        let sup_dir = dir.clone();
        let sup_rom = rom.clone();
        let sup_cores = cores_dir.to_path_buf();
        let sup_work = work.to_path_buf();
        let sup_sys = system.to_string();
        let sup_script = existing_script.clone();
        let sup_env = env_vars.to_vec();
        let sup_cancel = Arc::clone(&cancel);
        let sup_err = Arc::clone(&boot_error);

        // Dedicated supervisor thread spawns and waits for `dev play` so PR_SET_PDEATHSIG
        // stays tied to a thread that outlives the HTTP request.
        std::thread::spawn(move || {
            let exe = match std::env::current_exe() {
                Ok(p) => p,
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    let _ = std::fs::remove_dir_all(&sup_dir);
                    if let Some(p) = sup_dir.parent() {
                        let _ = std::fs::remove_dir(p);
                    }
                    return;
                }
            };
            let mut cmd = Command::new(exe);
            cmd.args(["dev", "play"])
                .arg(&sup_dir)
                .arg(&sup_rom)
                .args(["--system", &sup_sys])
                .arg("--cores")
                .arg(&sup_cores)
                .arg("--work")
                .arg(&sup_work);
            if sup_script.is_file() {
                cmd.arg("--script").arg(&sup_script);
            }
            for (k, v) in &sup_env {
                cmd.env(k, v);
            }
            let stderr_cfg = std::fs::File::create(sup_dir.join("stderr.log")).map(Stdio::from).unwrap_or_else(|_| Stdio::null());
            cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(stderr_cfg);
            retro::sys::own_session(&mut cmd);
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(Err(format!("failed to launch dev play: {e}")));
                    let _ = std::fs::remove_dir_all(&sup_dir);
                    if let Some(p) = sup_dir.parent() {
                        let _ = std::fs::remove_dir(p);
                    }
                    return;
                }
            };
            let pid = child.id() as i32;
            {
                let mut g = mgr.sessions.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(s) = g.get_mut(&sup_id) {
                    s.pid = Some(pid);
                }
            }
            if sup_cancel.load(Ordering::SeqCst) {
                retro::sys::kill(-pid, SIGKILL);
            }
            let _ = tx.send(Ok(pid));
            let _ = child.wait();
            // Capture failure text before deleting sup_dir and before removing sup_id from sessions.
            let raw_err = std::fs::read_to_string(sup_dir.join("failed"))
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| std::fs::read_to_string(sup_dir.join("stderr.log")).ok().filter(|s| !s.trim().is_empty()));
            if let Some(msg) = raw_err {
                *sup_err.lock().unwrap_or_else(|e| e.into_inner()) = Some(format_failed_text(&msg));
            }
            let _ = std::fs::remove_dir_all(&sup_dir);
            if let Some(p) = sup_dir.parent() {
                let _ = std::fs::remove_dir(p);
            }
            mgr.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&sup_id);
        });

        let pid = match rx.recv_timeout(START_TIMEOUT) {
            Ok(Ok(p)) => p,
            Ok(Err(e)) => {
                self.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                return Err((500, e));
            }
            Err(_) => {
                cancel.store(true, Ordering::SeqCst);
                self.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                return Err((500, "Timed out launching dev play.".into()));
            }
        };

        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if cancel.load(Ordering::SeqCst) {
                self.remove_and_kill(&id);
                return Err((409, "Session cancelled while starting.".into()));
            }
            if dir.join("start").is_file() {
                break;
            }
            if dir.join("failed").is_file() {
                let msg = std::fs::read_to_string(dir.join("failed"))
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| format_failed_text(&s))
                    .or_else(|| boot_error.lock().unwrap_or_else(|e| e.into_inner()).clone())
                    .unwrap_or_else(|| "failed to start".into());
                self.remove_and_kill(&id);
                return Err((500, msg));
            }
            if !self.sessions.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&id) {
                let msg = boot_error.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| "dev play exited early.".into());
                return Err((500, msg));
            }
            if Instant::now() >= deadline {
                self.remove_and_kill(&id);
                return Err((500, "Timed out waiting for core to boot.".into()));
            }
            std::thread::sleep(Duration::from_millis(80));
        }

        let cmd_lock = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let Some(s) = g.get_mut(&id) else {
                retro::sys::kill(-pid, SIGKILL);
                return Err((500, "Session exited during startup.".into()));
            };
            s.ready = true;
            s.last_active = Instant::now();
            Arc::clone(&s.cmd_lock)
        };
        let initial = {
            let _cg = cmd_lock.lock().unwrap_or_else(|e| e.into_inner());
            send_sock(&dir.join("sock"), "shot").map(|r| rewrite_shots(&id, r)).unwrap_or_else(|_| json!({}))
        };
        let script = std::fs::read(&existing_script).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        Ok(json!({ "id": id, "system": system, "sha1": sha1, "state": initial, "script": script }))
    }

    fn remove_and_kill(&self, id: &str) {
        let removed = self.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(id).map(|s| (s.dir, s.pid, s.cancel));
        if let Some((dir, pid, cancel)) = removed {
            terminate_session(dir, pid, cancel);
        }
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
        let (sock, cmd_lock) = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = g.get_mut(id).ok_or_else(|| (404, "Session not found.".to_string()))?;
            if !s.ready {
                return Err((409, "Session is still starting.".into()));
            }
            s.last_active = Instant::now();
            (s.dir.join("sock"), Arc::clone(&s.cmd_lock))
        };
        let _cg = cmd_lock.lock().unwrap_or_else(|e| e.into_inner());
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

    pub fn verify_script(
        &self,
        work: &Path,
        cores_dir: &Path,
        env_vars: &[(String, String)],
        id: &str,
        script: &Value,
    ) -> Result<Value, (u16, String)> {
        if !is_valid_session_id(id) {
            return Err((400, "Invalid session id.".into()));
        }
        let (system, sha1, rom) = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = g.get_mut(id).ok_or_else(|| (404, "Session not found.".to_string()))?;
            if !s.ready {
                return Err((409, "Session is still starting.".into()));
            }
            s.last_active = Instant::now();
            (s.system.clone(), s.sha1.clone(), s.rom.clone())
        };
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let verify_root = work.join("play-verify").join(format!("verify-{id}-{stamp}"));
        let tmp_work = verify_root.join("work");
        let tmp_script = verify_root.join("script.json");
        std::fs::create_dir_all(&tmp_work).map_err(|e| (500, e.to_string()))?;
        let _guard = CleanupDir(verify_root);
        std::fs::write(&tmp_script, serde_json::to_vec_pretty(script).map_err(|e| (400, e.to_string()))?)
            .map_err(|e| (500, e.to_string()))?;

        let exe = std::env::current_exe().map_err(|e| (500, e.to_string()))?;
        let mut cmd = Command::new(exe);
        cmd.args(["capture"])
            .arg(&rom)
            .args(["--system", &system])
            .arg("--cores")
            .arg(cores_dir)
            .arg("--work")
            .arg(&tmp_work)
            .arg("--script")
            .arg(&tmp_script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        for (k, v) in env_vars {
            cmd.env(k, v);
        }
        retro::sys::own_session(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| (500, e.to_string()))?;
        let pid = child.id() as i32;
        let deadline = Instant::now() + VERIFY_TIMEOUT;
        let timed_out = loop {
            match child.try_wait() {
                Ok(Some(_)) => break false,
                Ok(None) if Instant::now() >= deadline => {
                    retro::sys::kill(-pid, SIGKILL);
                    let _ = child.wait();
                    break true;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => {
                    retro::sys::kill(-pid, SIGKILL);
                    let _ = child.wait();
                    return Err((500, e.to_string()));
                }
            }
        };
        if timed_out {
            return Err((504, "Power-on verify timed out after 120s.".into()));
        }
        let report = batch::read_report(&tmp_work, &system, &sha1);
        let Some(r) = report else {
            let mut stderr = String::new();
            if let Some(mut e) = child.stderr.take() {
                let _ = std::io::Read::read_to_string(&mut e, &mut stderr);
            }
            return Err((500, stderr.trim().to_string()));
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
        if !is_valid_session_id(id) {
            return Err((400, "Invalid session id.".into()));
        }
        let (dir, pid, cancel) = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = g.remove(id).ok_or_else(|| (404, "Session not found.".to_string()))?;
            (s.dir, s.pid, s.cancel)
        };
        terminate_session(dir, pid, cancel);
        Ok(json!({ "ok": true }))
    }

    pub fn shutdown(&self) {
        let all: Vec<(PathBuf, Option<i32>, Arc<AtomicBool>)> = {
            let mut g = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            g.drain().map(|(_, s)| (s.dir, s.pid, s.cancel)).collect()
        };
        for (dir, pid, cancel) in all {
            terminate_session(dir, pid, cancel);
        }
    }
}

impl Drop for PlayManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn terminate_session(dir: PathBuf, pid_opt: Option<i32>, cancel: Arc<AtomicBool>) {
    cancel.store(true, Ordering::SeqCst);
    let quit_ok = send_sock_timeout(&dir.join("sock"), "quit", Duration::from_millis(200)).is_ok();
    if let Some(pid) = pid_opt {
        if quit_ok {
            std::thread::sleep(Duration::from_millis(50));
        }
        retro::sys::kill(-pid, SIGKILL);
    }
    let _ = std::fs::remove_dir_all(&dir);
    if let Some(p) = dir.parent() {
        let _ = std::fs::remove_dir(p);
    }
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
