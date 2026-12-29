//! Supervised background job runner (`picture-disc` subprocesses with SSE streaming),
//! plus scanner, cost telemetry, cores/BIOS status, and dump-list inspection.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};

use crate::batch;
use crate::cores;
use crate::exclude;
use crate::library;
use crate::lists;
use crate::systems;

const MAX_LOG_LINES: usize = 400;
const MAX_JOBS_HISTORY: usize = 30;
const SIGSTOP: i32 = 19;
const SIGCONT: i32 = 18;
const SIGTERM: i32 = 15;
const SIGKILL: i32 = 9;

#[derive(Clone, Debug, Serialize)]
pub struct JobSnapshot {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub state: String, // "running", "paused", "done", "failed", "cancelled"
    pub started_at: u64,
    pub finished_at: Option<u64>,
    pub exit_code: Option<i32>,
    pub done: u64,
    pub total: u64,
    pub current: String,
    pub logs: Vec<String>,
    pub error: Option<String>,
}

struct JobEntry {
    snap: JobSnapshot,
    pid: Option<i32>,
    cancel_requested: Arc<AtomicBool>,
    exited: Arc<(Mutex<bool>, Condvar)>,
    temp_cleanup: Vec<PathBuf>,
}

#[derive(Default)]
struct Inner {
    order: VecDeque<String>,
    jobs: HashMap<String, JobEntry>,
    subs: Vec<Sender<String>>,
}

pub struct JobManager {
    inner: Mutex<Inner>,
    seq: AtomicU64,
}

impl Default for JobManager {
    fn default() -> Self {
        JobManager { inner: Mutex::new(Inner::default()), seq: AtomicU64::new(1) }
    }
}

fn unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn sse_frame(event: &str, data: &Value) -> String {
    format!("event: {event}\ndata: {}\n\n", data)
}

fn parse_progress(line: &str, snap: &mut JobSnapshot) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
    // Match patterns like "12/42 ..." or "[12/42] ..."
    for token in trimmed.split_whitespace() {
        let clean = token.trim_matches(|c| matches!(c, '[' | ']' | '(' | ')' | ',' | ':'));
        if let Some((a, b)) = clean.split_once('/') {
            if let (Ok(d), Ok(t)) = (a.parse::<u64>(), b.parse::<u64>()) {
                if t > 0 && d <= t {
                    snap.done = d;
                    snap.total = t;
                    break;
                }
            }
        }
    }
    if trimmed.len() <= 140 {
        snap.current = trimmed.to_string();
    } else {
        snap.current = trimmed.chars().take(140).collect();
    }
}

impl JobManager {
    pub fn list(&self) -> Vec<JobSnapshot> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.order.iter().rev().filter_map(|id| g.jobs.get(id).map(|j| j.snap.clone())).collect()
    }

    pub fn subscribe(&self) -> (Receiver<String>, Vec<String>) {
        let (tx, rx) = mpsc::channel();
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let snaps: Vec<JobSnapshot> = g.order.iter().rev().filter_map(|id| g.jobs.get(id).map(|j| j.snap.clone())).collect();
        g.subs.push(tx);
        let initial = vec![sse_frame("jobs", &json!({ "jobs": snaps }))];
        (rx, initial)
    }

    fn broadcast(&self, event: &str, data: &Value) {
        let msg = sse_frame(event, data);
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.subs.retain(|tx| tx.send(msg.clone()).is_ok());
    }

    /// Spawn `picture-disc <args...>` in its own session and stream output to SSE subscribers.
    pub fn spawn(self: &Arc<Self>, kind: &str, label: &str, args: Vec<String>, temp_cleanup: Vec<PathBuf>) -> Result<JobSnapshot, String> {
        let exe = std::env::current_exe().map_err(|e| format!("cannot locate binary: {e}"))?;
        let mut cmd = Command::new(exe);
        cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        retro::sys::own_session(&mut cmd);
        let mut child: Child = cmd.spawn().map_err(|e| format!("failed to spawn {kind}: {e}"))?;
        let pid = child.id() as i32;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let id = format!("j-{}-{}", unix_secs(), self.seq.fetch_add(1, Ordering::Relaxed));
        let cancel_requested = Arc::new(AtomicBool::new(false));
        let exited = Arc::new((Mutex::new(false), Condvar::new()));
        let snap = JobSnapshot {
            id: id.clone(),
            kind: kind.to_string(),
            label: label.to_string(),
            state: "running".to_string(),
            started_at: unix_secs(),
            finished_at: None,
            exit_code: None,
            done: 0,
            total: 0,
            current: "starting...".to_string(),
            logs: Vec::new(),
            error: None,
        };
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.order.push_back(id.clone());
            g.jobs.insert(
                id.clone(),
                JobEntry {
                    snap: snap.clone(),
                    pid: Some(pid),
                    cancel_requested: Arc::clone(&cancel_requested),
                    exited: Arc::clone(&exited),
                    temp_cleanup,
                },
            );
            while g.order.len() > MAX_JOBS_HISTORY {
                if let Some(old_id) = g.order.front().cloned() {
                    let finished = g.jobs.get(&old_id).is_some_and(|e| e.pid.is_none());
                    if finished {
                        g.order.pop_front();
                        g.jobs.remove(&old_id);
                    } else {
                        break;
                    }
                }
            }
        }
        self.broadcast("job_update", &json!(snap));

        // Reader threads stream stdout/stderr without holding mutex during I/O.
        fn spawn_reader<R: std::io::Read + Send + 'static>(
            mgr: Arc<JobManager>,
            jid: String,
            stream: R,
            prefix: &'static str,
        ) -> std::thread::JoinHandle<()> {
            std::thread::spawn(move || {
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(Result::ok) {
                    let text = if prefix.is_empty() { line } else { format!("{prefix}{line}") };
                    let updated = {
                        let mut g = mgr.inner.lock().unwrap_or_else(|e| e.into_inner());
                        let Some(entry) = g.jobs.get_mut(&jid) else { break };
                        parse_progress(&text, &mut entry.snap);
                        entry.snap.logs.push(text.clone());
                        if entry.snap.logs.len() > MAX_LOG_LINES {
                            let drop_n = entry.snap.logs.len() - MAX_LOG_LINES;
                            entry.snap.logs.drain(0..drop_n);
                        }
                        entry.snap.clone()
                    };
                    mgr.broadcast(
                        "job_log",
                        &json!({ "id": jid, "line": text, "done": updated.done, "total": updated.total, "current": updated.current }),
                    );
                }
            })
        }
        let rt_out = stdout.map(|s| spawn_reader(Arc::clone(self), id.clone(), s, ""));
        let rt_err = stderr.map(|s| spawn_reader(Arc::clone(self), id.clone(), s, ""));

        let mgr = Arc::clone(self);
        let jid = id.clone();
        std::thread::spawn(move || {
            let status = child.wait();
            {
                let (lock, cv) = &*exited;
                let mut done = lock.lock().unwrap_or_else(|e| e.into_inner());
                *done = true;
                cv.notify_all();
            }
            if let Some(h) = rt_out {
                let _ = h.join();
            }
            if let Some(h) = rt_err {
                let _ = h.join();
            }
            let (final_snap, cleanup) = {
                let mut g = mgr.inner.lock().unwrap_or_else(|e| e.into_inner());
                let Some(entry) = g.jobs.get_mut(&jid) else { return };
                entry.pid = None;
                entry.snap.finished_at = Some(unix_secs());
                let cancelled = entry.cancel_requested.load(Ordering::SeqCst);
                match status {
                    Ok(st) => {
                        entry.snap.exit_code = st.code();
                        if cancelled {
                            entry.snap.state = "cancelled".into();
                        } else if st.success() {
                            entry.snap.state = "done".into();
                            if entry.snap.total > 0 {
                                entry.snap.done = entry.snap.total;
                            }
                        } else {
                            entry.snap.state = "failed".into();
                            entry.snap.error = Some(format!("exited with code {}", st.code().unwrap_or(-1)));
                        }
                    }
                    Err(e) => {
                        entry.snap.state = if cancelled { "cancelled" } else { "failed" }.into();
                        entry.snap.error = Some(e.to_string());
                    }
                }
                let cleanup = std::mem::take(&mut entry.temp_cleanup);
                (entry.snap.clone(), cleanup)
            };
            for p in cleanup {
                let _ = std::fs::remove_file(&p);
            }
            mgr.broadcast("job_update", &json!(final_snap));
        });

        Ok(snap)
    }

    pub fn pause(&self, id: &str) -> Result<JobSnapshot, (u16, String)> {
        let (pid, snap) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let entry = g.jobs.get_mut(id).ok_or_else(|| (404, "No such job.".to_string()))?;
            let pid = entry.pid.ok_or_else(|| (409, "Job is not running.".to_string()))?;
            if entry.snap.state != "running" {
                return Err((409, "Job is not running.".into()));
            }
            entry.snap.state = "paused".into();
            (pid, entry.snap.clone())
        };
        retro::sys::kill(-pid, SIGSTOP);
        self.broadcast("job_update", &json!(snap));
        Ok(snap)
    }

    pub fn resume(&self, id: &str) -> Result<JobSnapshot, (u16, String)> {
        let (pid, snap) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let entry = g.jobs.get_mut(id).ok_or_else(|| (404, "No such job.".to_string()))?;
            let pid = entry.pid.ok_or_else(|| (409, "Job is not running.".to_string()))?;
            if entry.snap.state != "paused" {
                return Err((409, "Job is not paused.".into()));
            }
            entry.snap.state = "running".into();
            (pid, entry.snap.clone())
        };
        retro::sys::kill(-pid, SIGCONT);
        self.broadcast("job_update", &json!(snap));
        Ok(snap)
    }

    pub fn cancel(&self, id: &str) -> Result<JobSnapshot, (u16, String)> {
        let (pid, was_paused, exited, snap) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let entry = g.jobs.get_mut(id).ok_or_else(|| (404, "No such job.".to_string()))?;
            let pid = entry.pid.ok_or_else(|| (409, "Job already finished.".to_string()))?;
            entry.cancel_requested.store(true, Ordering::SeqCst);
            let was_paused = entry.snap.state == "paused";
            entry.snap.state = "cancelled".into();
            (pid, was_paused, Arc::clone(&entry.exited), entry.snap.clone())
        };
        if was_paused {
            retro::sys::kill(-pid, SIGCONT);
        }
        retro::sys::kill(-pid, SIGTERM);
        std::thread::spawn(move || {
            let (lock, cv) = &*exited;
            let done = lock.lock().unwrap_or_else(|e| e.into_inner());
            let (done, _) = cv.wait_timeout_while(done, Duration::from_secs(2), |d| !*d).unwrap_or_else(|e| e.into_inner());
            if !*done {
                retro::sys::kill(-pid, SIGKILL);
            }
        });
        self.broadcast("job_update", &json!(snap));
        Ok(snap)
    }

    pub fn shutdown(&self) {
        let pids: Vec<i32> = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mut out = Vec::new();
            for entry in g.jobs.values_mut() {
                if let Some(pid) = entry.pid {
                    entry.cancel_requested.store(true, Ordering::SeqCst);
                    out.push(pid);
                }
            }
            out
        };
        for pid in pids {
            retro::sys::kill(-pid, SIGCONT);
            retro::sys::kill(-pid, SIGKILL);
        }
    }
}

impl Drop for JobManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Ensure `target` resolves inside `base` (canonicalized; blocks `..` and symlink escapes).
pub fn contained_in(base: &Path, target: &Path) -> Result<PathBuf, String> {
    let base_c = base.canonicalize().map_err(|e| format!("base dir {}: {e}", base.display()))?;
    let tgt_c = target.canonicalize().map_err(|e| format!("path {}: {e}", target.display()))?;
    if !tgt_c.starts_with(&base_c) {
        return Err("Path escapes allowed folder.".into());
    }
    Ok(tgt_c)
}

/// Fast in-process scan view from `<work>/hashes.jsonl`, lists, reports, and `excluded.tsv`.
pub fn scan_view(work: &Path, params: &HashMap<String, String>) -> Value {
    let sys_filter = params.get("system").map(String::as_str).filter(|s| !s.is_empty());
    let state_filter = params.get("state").map(String::as_str).filter(|s| !s.is_empty() && *s != "all");
    let q = params.get("q").map(|s| s.trim().to_ascii_lowercase()).unwrap_or_default();
    let limit = params.get("limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(200).clamp(1, 2000);
    let offset = params.get("offset").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);

    let excluded = exclude::set(work);
    let mut kept_lists = lists::Lists::new(work);
    let now = batch::now();
    let hashes = library::Hashes::new(work);
    let mut seen: BTreeMap<(String, String), Value> = BTreeMap::new();
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();

    for e in hashes.files() {
        let Some(sha1) = e.sha1.as_deref().filter(|s| s.len() == 40) else { continue };
        let Some(sys) = e.system.as_deref().filter(|s| !s.is_empty()) else { continue };
        if sys_filter.is_some_and(|f| f != sys) {
            continue;
        }
        let key = (sys.to_string(), sha1.to_ascii_lowercase());
        if seen.contains_key(&key) {
            continue;
        }
        let (st_raw, tries, _) = batch::state(work, sys, &key.1, now);
        let st = if excluded.contains(&key.1) { "excluded" } else { st_raw };
        let progs = e.programs.as_deref().unwrap_or(&[]);
        let list_name = kept_lists.lookup(sys, &key.1, e.headerless.as_deref(), progs).unwrap_or("unidentified");
        *counts.entry(st.to_string()).or_insert(0) += 1;
        *counts.entry("all".to_string()).or_insert(0) += 1;

        let path = e.path.as_str();
        let file_name = Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        if state_filter.is_some_and(|f| f != st) {
            continue;
        }
        if !q.is_empty() && !file_name.to_ascii_lowercase().contains(&q) && !key.1.contains(&q) {
            continue;
        }
        seen.insert(
            key.clone(),
            json!({
                "system": sys,
                "sha1": key.1,
                "name": file_name,
                "path": path,
                "list": list_name,
                "state": st,
                "tries": tries,
            }),
        );
    }
    let total = seen.len();
    let rows: Vec<Value> = seen.into_values().skip(offset).take(limit).collect();
    json!({
        "counts": counts,
        "total": total,
        "offset": offset,
        "limit": limit,
        "rows": rows,
    })
}

/// Structured cost telemetry aggregated from `<work>/runs.tsv`.
pub fn cost_json(work: &Path, system_filter: Option<&str>) -> Value {
    let rows = batch::read_runs(work);
    let mut by_sys: BTreeMap<String, (u64, u64, u64, f64, f64, f64)> = BTreeMap::new();
    let mut errors: BTreeMap<String, u64> = BTreeMap::new();
    let (mut total_runs, mut total_ok, mut total_fail, mut total_cpu, mut total_wall, mut max_peak) =
        (0u64, 0u64, 0u64, 0.0f64, 0.0f64, 0.0f64);

    fn cell<'a>(r: &'a [(&'static str, String)], k: &str) -> &'a str {
        r.iter().find(|(n, _)| *n == k).map_or("", |(_, v)| v.as_str())
    }
    for r in &rows {
        let sys = cell(r, "system");
        if system_filter.is_some_and(|f| f != sys) {
            continue;
        }
        let res = cell(r, "result");
        let ok = res == "ok";
        let cpu = cell(r, "cpu").parse::<f64>().unwrap_or(0.0);
        let wall = cell(r, "wall").parse::<f64>().unwrap_or(0.0);
        let peak = cell(r, "peak_mb").parse::<f64>().unwrap_or(0.0);
        total_runs += 1;
        if ok {
            total_ok += 1;
        } else {
            total_fail += 1;
            if !res.is_empty() {
                *errors.entry(res.to_string()).or_insert(0) += 1;
            }
        }
        total_cpu += cpu;
        total_wall += wall;
        if peak > max_peak {
            max_peak = peak;
        }
        let e = by_sys.entry(sys.to_string()).or_insert((0, 0, 0, 0.0, 0.0, 0.0));
        e.0 += 1;
        if ok {
            e.1 += 1;
        } else {
            e.2 += 1;
        }
        e.3 += cpu;
        e.4 += wall;
        if peak > e.5 {
            e.5 = peak;
        }
    }
    let sys_out: Vec<Value> = by_sys
        .into_iter()
        .map(|(sys, (runs, ok, fail, cpu, wall, peak))| {
            let avg_cpu = if runs > 0 { cpu / runs as f64 } else { 0.0 };
            json!({ "system": sys, "runs": runs, "ok": ok, "failed": fail, "cpu_s": cpu, "wall_s": wall, "avg_cpu_s": avg_cpu, "peak_mb": peak })
        })
        .collect();
    let success_rate = if total_runs > 0 { (total_ok as f64 / total_runs as f64) * 100.0 } else { 0.0 };
    let avg_cpu = if total_runs > 0 { total_cpu / total_runs as f64 } else { 0.0 };
    json!({
        "total_runs": total_runs,
        "ok": total_ok,
        "failed": total_fail,
        "success_rate": success_rate,
        "cpu_seconds": total_cpu,
        "wall_seconds": total_wall,
        "avg_cpu_seconds": avg_cpu,
        "peak_mb": max_peak,
        "systems": sys_out,
        "errors": errors,
    })
}

const BIOS_REQUIREMENTS: [(&str, &[&str]); 15] = [
    ("pcsx_rearmed", &["scph1001.bin", "scph5501.bin"]),
    ("gearcoleco", &["colecovision.rom", "coleco.rom"]),
    ("puae", &["kick34005.A500", "kick40068.A1200"]),
    ("jgenesis", &["bios_CD_U.bin"]),
    ("mednafen_saturn", &["sega_101.bin", "mpr-17933.bin"]),
    ("mednafen_pcfx", &["pcfx.rom"]),
    ("flycast", &["dc_boot.bin", "dc_flash.bin"]),
    ("pcsx2", &["pcsx2/bios"]),
    ("o2em", &["o2rom.bin"]),
    ("freeintv", &["exec.bin", "grom.bin"]),
    ("neocd", &["neocd.bin"]),
    ("geolith", &["aes.zip"]),
    ("bluemsx", &["Machines"]),
    ("dolphin", &["dolphin-emu/Sys"]),
    ("ppsspp", &["PPSSPP"]),
];

fn bios_check(core: &str, bios_dir: Option<&Path>) -> Vec<Value> {
    let Some((_, files)) = BIOS_REQUIREMENTS.iter().find(|(c, _)| *c == core) else { return Vec::new() };
    files
        .iter()
        .map(|f| {
            let present = bios_dir.is_some_and(|d| d.join(f).exists());
            json!({ "name": f, "present": present })
        })
        .collect()
}

/// Status of every pinned core in `cores.toml` against `cores_dir` and `bios_dir`.
pub fn cores_json(cores_dir: &Path, bios_dir: Option<&Path>, allow_noncommercial: bool) -> Value {
    let mut out = Vec::new();
    for (name, pin) in cores::pin_order() {
        let so = cores_dir.join(format!("{name}_libretro.so"));
        let exists = so.is_file();
        let (built_at_pin, tuned, sha256) = if exists {
            let digest = cores::sha256(&so).unwrap_or_default();
            let rec = cores::record(&so, &digest);
            let at_pin = rec.as_ref().is_some_and(|r| pin.built(r));
            let is_tuned = rec.as_ref().is_some_and(|r| pin.tuned(r));
            (at_pin, is_tuned, digest.chars().take(12).collect::<String>())
        } else {
            (false, false, String::new())
        };
        let licence = pin.table.get("licence").and_then(toml::Value::as_str).unwrap_or("unknown");
        let noncommercial = licence.contains("noncommercial");
        let systems_list: Vec<&str> =
            pin.table.get("systems").and_then(toml::Value::as_array).into_iter().flatten().filter_map(toml::Value::as_str).collect();
        let note = pin.table.get("note").and_then(toml::Value::as_str).unwrap_or("");
        let bios = bios_check(&name, bios_dir);
        out.push(json!({
            "name": name,
            "systems": systems_list,
            "commit": pin.commit.chars().take(7).collect::<String>(),
            "commit_full": pin.commit,
            "licence": licence,
            "noncommercial": noncommercial,
            "patches": pin.patches.len(),
            "installed": exists,
            "at_pin": built_at_pin,
            "tuned": tuned,
            "sha256": sha256,
            "bios": bios,
            "note": note,
        }));
    }
    json!({
        "cores_dir": cores_dir.display().to_string(),
        "bios_dir": bios_dir.map(|p| p.display().to_string()),
        "allow_noncommercial": allow_noncommercial,
        "cores": out,
        "systems_count": systems::systems().len(),
    })
}

/// Summary of dump lists in `<work>/lists/`.
pub fn lists_json(work: &Path) -> Value {
    let dir = lists::folder(work);
    let mut libretro_count = 0u64;
    let mut tosec_count = 0u64;
    let mut items = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name == "tosec-pack" && p.is_dir() {
                if let Ok(trd) = std::fs::read_dir(&p) {
                    tosec_count = trd.flatten().filter(|x| x.path().is_file()).count() as u64;
                }
            } else if p.is_dir() {
                let files = std::fs::read_dir(&p).into_iter().flatten().flatten().filter(|x| x.path().is_file()).count() as u64;
                libretro_count += files;
                items.push(json!({ "source": name, "files": files }));
            }
        }
    }
    let arcade_list = work.join("lists/arcade.xml").is_file() || work.join("arcade").is_dir();
    json!({
        "lists_dir": dir.display().to_string(),
        "libretro_files": libretro_count,
        "tosec_files": tosec_count,
        "arcade_present": arcade_list,
        "sources": items,
    })
}
