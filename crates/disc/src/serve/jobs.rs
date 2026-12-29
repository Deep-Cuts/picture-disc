//! Supervised background job runner (`picture-disc` subprocesses with per-resource queuing,
//! non-UTF-8-safe SSE streaming, and lifecycle isolation from HTTP connection threads),
//! plus scanner, cost telemetry, cores/BIOS status, and dump-list inspection.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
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
const MAX_LINE_BYTES: usize = 4096;
const MAX_JOBS_HISTORY: usize = 40;
const SIGSTOP: i32 = 19;
const SIGCONT: i32 = 18;
const SIGTERM: i32 = 15;
const SIGKILL: i32 = 9;

#[derive(Clone, Debug, Serialize)]
pub struct JobSnapshot {
    pub id: String,
    pub queue_key: String,
    pub kind: String,
    pub label: String,
    pub state: String, // "queued", "running", "paused", "done", "failed", "cancelled"
    pub started_at: u64,
    pub finished_at: Option<u64>,
    pub exit_code: Option<i32>,
    pub done: u64,
    pub total: u64,
    pub current: String,
    pub logs: Vec<String>,
    pub error: Option<String>,
}

pub struct JobSpec {
    pub queue_key: String,
    pub kind: String,
    pub label: String,
    pub args: Vec<String>,
    pub env_vars: Vec<(String, String)>,
    pub temp_cleanup: Vec<PathBuf>,
}

struct JobEntry {
    snap: JobSnapshot,
    args: Vec<String>,
    pid: Option<i32>,
    cancel_requested: Arc<AtomicBool>,
    exited: Arc<(Mutex<bool>, Condvar)>,
    temp_cleanup: Vec<PathBuf>,
}

#[derive(Default)]
struct Inner {
    order: VecDeque<String>,
    jobs: HashMap<String, JobEntry>,
    queues: HashMap<String, VecDeque<String>>,
    subs: Vec<Sender<String>>,
}

type FinishHook = Arc<dyn Fn() + Send + Sync>;

pub struct JobManager {
    inner: Mutex<Inner>,
    queue_cv: Condvar,
    seq: AtomicU64,
    on_finish: Option<FinishHook>,
}

impl Default for JobManager {
    fn default() -> Self {
        JobManager::new(None)
    }
}

impl JobManager {
    pub fn new(on_finish: Option<FinishHook>) -> Self {
        JobManager { inner: Mutex::new(Inner::default()), queue_cv: Condvar::new(), seq: AtomicU64::new(1), on_finish }
    }
}

fn unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn sse_frame(event: &str, data: &Value) -> String {
    format!("event: {event}\ndata: {data}\n\n")
}

fn is_live_state(st: &str) -> bool {
    matches!(st, "queued" | "running" | "paused")
}

fn parse_progress(line: &str, snap: &mut JobSnapshot) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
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
    snap.current = if trimmed.len() <= 140 { trimmed.to_string() } else { trimmed.chars().take(140).collect() };
}

fn spawn_reader<R: std::io::Read + Send + 'static>(mgr: Arc<JobManager>, jid: String, stream: R) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::with_capacity(256);
        loop {
            buf.clear();
            let mut total_read = 0usize;
            let mut truncated = false;
            loop {
                match reader.fill_buf() {
                    Ok([]) => break,
                    Ok(avail) => {
                        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
                            let take = &avail[..pos];
                            if buf.len() < MAX_LINE_BYTES {
                                let room = MAX_LINE_BYTES - buf.len();
                                buf.extend_from_slice(&take[..take.len().min(room)]);
                                if take.len() > room {
                                    truncated = true;
                                }
                            } else {
                                truncated = true;
                            }
                            reader.consume(pos + 1);
                            total_read += pos + 1;
                            break;
                        }
                        let n = avail.len();
                        if buf.len() < MAX_LINE_BYTES {
                            let room = MAX_LINE_BYTES - buf.len();
                            buf.extend_from_slice(&avail[..n.min(room)]);
                            if n > room {
                                truncated = true;
                            }
                        } else {
                            truncated = true;
                        }
                        reader.consume(n);
                        total_read += n;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => return,
                }
            }
            if total_read == 0 {
                break;
            }
            while buf.last() == Some(&b'\r') {
                buf.pop();
            }
            let mut text = String::from_utf8_lossy(&buf).into_owned();
            if truncated {
                text.push_str(" ...");
            }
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

fn cleanup_files(files: Vec<PathBuf>) {
    for p in files {
        let _ = std::fs::remove_file(&p);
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

    fn remove_from_queue(g: &mut Inner, qkey: &str, jid: &str) {
        if let Some(q) = g.queues.get_mut(qkey) {
            q.retain(|x| x != jid);
            if q.is_empty() {
                g.queues.remove(qkey);
            }
        }
    }

    fn prune_history(g: &mut Inner) {
        while g.order.len() > MAX_JOBS_HISTORY {
            if let Some(old_id) = g.order.front().cloned() {
                let finished = g.jobs.get(&old_id).is_some_and(|e| !is_live_state(&e.snap.state));
                if finished {
                    g.order.pop_front();
                    g.jobs.remove(&old_id);
                } else {
                    break;
                }
            }
        }
    }

    /// Enqueue a job with exact duplicate rejection on `(kind, args)` while live.
    pub fn enqueue(self: &Arc<Self>, spec: JobSpec) -> Result<JobSnapshot, (u16, String)> {
        self.enqueue_inner(spec, false)
    }

    /// Coalesced enqueue (used for `auto_sync_own` and recapture): at most one running plus one
    /// queued job with the exact same `(queue_key, kind, args)`.
    pub fn enqueue_coalesced(self: &Arc<Self>, spec: JobSpec) -> Result<JobSnapshot, (u16, String)> {
        self.enqueue_inner(spec, true)
    }

    fn can_coalesce(entry: &JobEntry, spec: &JobSpec) -> bool {
        entry.snap.state == "queued" && entry.snap.queue_key == spec.queue_key && entry.snap.kind == spec.kind && entry.args == spec.args
    }

    fn enqueue_inner(self: &Arc<Self>, spec: JobSpec, coalesce: bool) -> Result<JobSnapshot, (u16, String)> {
        let (id, snap, cancel_requested, exited) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if coalesce {
                if let Some(existing) = g.jobs.values().find(|e| Self::can_coalesce(e, &spec)) {
                    cleanup_files(spec.temp_cleanup);
                    return Ok(existing.snap.clone());
                }
            } else if g.jobs.values().any(|e| is_live_state(&e.snap.state) && e.snap.kind == spec.kind && e.args == spec.args) {
                cleanup_files(spec.temp_cleanup);
                return Err((409, "An identical job is already queued or running.".into()));
            }
            let id = format!("j-{}-{}", unix_secs(), self.seq.fetch_add(1, Ordering::Relaxed));
            let cancel_requested = Arc::new(AtomicBool::new(false));
            let exited = Arc::new((Mutex::new(false), Condvar::new()));
            let q = g.queues.entry(spec.queue_key.clone()).or_default();
            let busy = !q.is_empty();
            q.push_back(id.clone());
            let snap = JobSnapshot {
                id: id.clone(),
                queue_key: spec.queue_key.clone(),
                kind: spec.kind.clone(),
                label: spec.label.clone(),
                state: if busy { "queued" } else { "running" }.to_string(),
                started_at: unix_secs(),
                finished_at: None,
                exit_code: None,
                done: 0,
                total: 0,
                current: if busy { "queued..." } else { "starting..." }.to_string(),
                logs: Vec::new(),
                error: None,
            };
            g.order.push_back(id.clone());
            g.jobs.insert(
                id.clone(),
                JobEntry {
                    snap: snap.clone(),
                    args: spec.args.clone(),
                    pid: None,
                    cancel_requested: Arc::clone(&cancel_requested),
                    exited: Arc::clone(&exited),
                    temp_cleanup: spec.temp_cleanup,
                },
            );
            Self::prune_history(&mut g);
            (id, snap, cancel_requested, exited)
        };
        self.broadcast("job_update", &json!(snap));

        // Spawn on a dedicated thread that lives until child.wait() finishes, so PR_SET_PDEATHSIG
        // never fires when an HTTP connection thread exits.
        let mgr = Arc::clone(self);
        let jid = id.clone();
        let qkey = spec.queue_key;
        let args = spec.args;
        let env_vars = spec.env_vars;
        let initially_queued = snap.state == "queued";
        std::thread::spawn(move || {
            if initially_queued {
                let mut g = mgr.inner.lock().unwrap_or_else(|e| e.into_inner());
                while g.queues.get(&qkey).and_then(VecDeque::front).map(String::as_str) != Some(jid.as_str())
                    && !cancel_requested.load(Ordering::SeqCst)
                {
                    g = mgr.queue_cv.wait(g).unwrap_or_else(|e| e.into_inner());
                }
                if cancel_requested.load(Ordering::SeqCst) {
                    Self::remove_from_queue(&mut g, &qkey, &jid);
                    mgr.queue_cv.notify_all();
                    let cleanup = if let Some(entry) = g.jobs.get_mut(&jid) {
                        entry.snap.state = "cancelled".into();
                        if entry.snap.finished_at.is_none() {
                            entry.snap.finished_at = Some(unix_secs());
                        }
                        entry.snap.current = "cancelled".into();
                        std::mem::take(&mut entry.temp_cleanup)
                    } else {
                        Vec::new()
                    };
                    drop(g);
                    cleanup_files(cleanup);
                    return;
                }
                let started_snap = g.jobs.get_mut(&jid).map(|entry| {
                    entry.snap.state = "running".into();
                    entry.snap.current = "starting...".into();
                    entry.snap.clone()
                });
                drop(g);
                if let Some(s) = started_snap {
                    mgr.broadcast("job_update", &json!(s));
                }
            }

            {
                let mut g = mgr.inner.lock().unwrap_or_else(|e| e.into_inner());
                if cancel_requested.load(Ordering::SeqCst) {
                    Self::remove_from_queue(&mut g, &qkey, &jid);
                    mgr.queue_cv.notify_all();
                    let cleanup = if let Some(entry) = g.jobs.get_mut(&jid) {
                        entry.snap.state = "cancelled".into();
                        if entry.snap.finished_at.is_none() {
                            entry.snap.finished_at = Some(unix_secs());
                        }
                        entry.snap.current = "cancelled".into();
                        std::mem::take(&mut entry.temp_cleanup)
                    } else {
                        Vec::new()
                    };
                    drop(g);
                    cleanup_files(cleanup);
                    return;
                }
            }

            let exe = std::env::current_exe();
            let spawn_res: Result<Child, String> = exe.map_err(|e| format!("cannot locate binary: {e}")).and_then(|bin| {
                let mut cmd = Command::new(bin);
                cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
                for (k, v) in &env_vars {
                    cmd.env(k, v);
                }
                retro::sys::own_session(&mut cmd);
                cmd.spawn().map_err(|e| format!("failed to spawn: {e}"))
            });

            let mut child = match spawn_res {
                Ok(c) => c,
                Err(err) => {
                    let (final_snap, cleanup) = {
                        let mut g = mgr.inner.lock().unwrap_or_else(|e| e.into_inner());
                        Self::remove_from_queue(&mut g, &qkey, &jid);
                        mgr.queue_cv.notify_all();
                        let Some(entry) = g.jobs.get_mut(&jid) else { return };
                        entry.snap.state = "failed".into();
                        entry.snap.error = Some(err);
                        entry.snap.finished_at = Some(unix_secs());
                        (entry.snap.clone(), std::mem::take(&mut entry.temp_cleanup))
                    };
                    cleanup_files(cleanup);
                    mgr.broadcast("job_update", &json!(final_snap));
                    if let Some(hook) = &mgr.on_finish {
                        hook();
                    }
                    return;
                }
            };

            let pid = child.id() as i32;
            let cancel_now = {
                let mut g = mgr.inner.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entry) = g.jobs.get_mut(&jid) {
                    entry.pid = Some(pid);
                }
                cancel_requested.load(Ordering::SeqCst)
            };
            if cancel_now {
                retro::sys::kill(-pid, SIGKILL);
            }
            let rt_out = child.stdout.take().map(|s| spawn_reader(Arc::clone(&mgr), jid.clone(), s));
            let rt_err = child.stderr.take().map(|s| spawn_reader(Arc::clone(&mgr), jid.clone(), s));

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
                Self::remove_from_queue(&mut g, &qkey, &jid);
                mgr.queue_cv.notify_all();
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
                (entry.snap.clone(), std::mem::take(&mut entry.temp_cleanup))
            };
            cleanup_files(cleanup);
            mgr.broadcast("job_update", &json!(final_snap));
            if let Some(hook) = &mgr.on_finish {
                hook();
            }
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
        let (pid_opt, was_paused, exited, snap, cleanup) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let entry = g.jobs.get_mut(id).ok_or_else(|| (404, "No such job.".to_string()))?;
            if !is_live_state(&entry.snap.state) {
                return Err((409, "Job already finished.".to_string()));
            }
            entry.cancel_requested.store(true, Ordering::SeqCst);
            let was_paused = entry.snap.state == "paused";
            let was_queued = entry.snap.state == "queued";
            entry.snap.state = "cancelled".into();
            entry.snap.current = "cancelled".into();
            let remove_qkey = if was_queued || entry.pid.is_none() {
                entry.snap.finished_at = Some(unix_secs());
                Some(entry.snap.queue_key.clone())
            } else {
                None
            };
            let cleanup = if remove_qkey.is_some() { std::mem::take(&mut entry.temp_cleanup) } else { Vec::new() };
            let out = (entry.pid, was_paused, Arc::clone(&entry.exited), entry.snap.clone(), cleanup);
            if let Some(qkey) = remove_qkey {
                Self::remove_from_queue(&mut g, &qkey, id);
            }
            out
        };
        self.queue_cv.notify_all();
        cleanup_files(cleanup);
        if let Some(pid) = pid_opt {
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
        }
        self.broadcast("job_update", &json!(snap));
        Ok(snap)
    }

    pub fn shutdown(&self) {
        let pids: Vec<i32> = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mut out = Vec::new();
            for entry in g.jobs.values_mut() {
                entry.cancel_requested.store(true, Ordering::SeqCst);
                if let Some(pid) = entry.pid {
                    out.push(pid);
                }
            }
            g.queues.clear();
            out
        };
        self.queue_cv.notify_all();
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

pub(crate) fn report_sha1s_on_disk(work: &Path, system: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let root = work.join("takes").join(system);
    let Ok(shards) = std::fs::read_dir(root) else { return out };
    for shard in shards.flatten() {
        let Ok(files) = std::fs::read_dir(shard.path()) else { continue };
        for f in files.flatten() {
            let name = f.file_name();
            if let Some(stem) = name.to_str().and_then(|s| s.strip_suffix(".json")) {
                if stem.len() == 40 {
                    out.insert(stem.to_ascii_lowercase());
                }
            }
        }
    }
    out
}

/// Fast in-process scan view from `<work>/hashes.jsonl`, `ReviewCache`, lists, and `excluded.tsv`.
/// Uses cached reports for state classification and resolves DAT list labels only for the returned page.
pub fn scan_view(work: &Path, cache: &crate::cache::ReviewCache, params: &HashMap<String, String>) -> Value {
    let sys_filter = params.get("system").map(String::as_str).filter(|s| !s.is_empty());
    let state_filter = params.get("state").map(String::as_str).filter(|s| !s.is_empty() && *s != "all");
    let q = params.get("q").map(|s| s.trim().to_ascii_lowercase()).unwrap_or_default();
    let limit = params.get("limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(200).clamp(1, 2000);
    let offset = params.get("offset").and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);

    let excluded = exclude::set(work);
    let now = batch::now();
    let hashes = library::Hashes::new(work);
    let mut seen_keys: HashSet<(String, String)> = HashSet::new();
    let mut sys_sets: HashMap<String, (HashSet<String>, HashSet<String>)> = HashMap::new();
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();

    struct MatchedRow<'a> {
        sys: &'a str,
        sha1: String,
        file_name: String,
        path: &'a str,
        state: &'static str,
        tries: u64,
        headerless: Option<&'a str>,
        programs: &'a [String],
    }

    let mut rows_map: BTreeMap<(String, String), MatchedRow<'_>> = BTreeMap::new();

    for e in hashes.files() {
        let Some(sha1_raw) = e.sha1.as_deref().filter(|s| s.len() == 40) else { continue };
        let Some(sys) = e.system.as_deref().filter(|s| !s.is_empty()) else { continue };
        if sys_filter.is_some_and(|f| f != sys) {
            continue;
        }
        let sha1 = sha1_raw.to_ascii_lowercase();
        let key = (sys.to_string(), sha1.clone());
        if !seen_keys.insert(key.clone()) {
            continue;
        }
        let (captured, report_files) = sys_sets.entry(sys.to_string()).or_insert_with(|| {
            let (reps, _) = cache.reports(work, sys);
            let cap: HashSet<String> = reps.iter().map(|r| r.sha1.to_ascii_lowercase()).collect();
            let files = report_sha1s_on_disk(work, sys);
            (cap, files)
        });
        let (st, tries) = if excluded.contains(&sha1) {
            ("excluded", 0)
        } else if captured.contains(&sha1) {
            ("captured", 0)
        } else if report_files.contains(&sha1) {
            let (s, t, _) = batch::state(work, sys, &sha1, now);
            (s, t)
        } else {
            ("missing", 0)
        };
        *counts.entry(st.to_string()).or_insert(0) += 1;
        *counts.entry("all".to_string()).or_insert(0) += 1;

        if state_filter.is_some_and(|f| f != st) {
            continue;
        }
        let path = e.path.as_str();
        let file_name = Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !q.is_empty() && !file_name.to_ascii_lowercase().contains(&q) && !sha1.contains(&q) {
            continue;
        }
        rows_map.insert(
            key,
            MatchedRow {
                sys,
                sha1,
                file_name,
                path,
                state: st,
                tries,
                headerless: e.headerless.as_deref(),
                programs: e.programs.as_deref().unwrap_or(&[]),
            },
        );
    }
    let total = rows_map.len();
    let mut kept_lists = lists::Lists::new(work);
    let rows: Vec<Value> = rows_map
        .into_values()
        .skip(offset)
        .take(limit)
        .map(|r| {
            let list_name = kept_lists.lookup(r.sys, &r.sha1, r.headerless, r.programs).unwrap_or("unidentified");
            json!({
                "system": r.sys,
                "sha1": r.sha1,
                "name": r.file_name,
                "path": r.path,
                "list": list_name,
                "state": r.state,
                "tries": r.tries,
            })
        })
        .collect();
    json!({
        "counts": counts,
        "total": total,
        "offset": offset,
        "limit": limit,
        "rows": rows,
    })
}

fn run_cell<'a>(r: &'a [(&'static str, String)], k: &str) -> &'a str {
    r.iter().find(|(n, _)| *n == k).map_or("", |(_, v)| v.as_str())
}

/// Structured cost telemetry aggregated from `<work>/runs.tsv`.
pub fn cost_json(work: &Path, system_filter: Option<&str>) -> Value {
    let rows = batch::read_runs(work);
    let mut by_sys: BTreeMap<String, (u64, u64, u64, f64, f64, f64)> = BTreeMap::new();
    let mut errors: BTreeMap<String, u64> = BTreeMap::new();
    let (mut total_runs, mut total_ok, mut total_fail, mut total_cpu, mut total_wall, mut max_peak) =
        (0u64, 0u64, 0u64, 0.0f64, 0.0f64, 0.0f64);

    for r in &rows {
        let sys = run_cell(r, "system");
        if system_filter.is_some_and(|f| f != sys) {
            continue;
        }
        let res = run_cell(r, "result");
        let ok = res == "ok";
        let cpu = run_cell(r, "cpu").parse::<f64>().unwrap_or(0.0);
        let wall = run_cell(r, "wall").parse::<f64>().unwrap_or(0.0);
        let peak = run_cell(r, "peak_mb").parse::<f64>().unwrap_or(0.0);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_entry(state: &str, queue_key: &str, kind: &str, args: &[&str]) -> JobEntry {
        JobEntry {
            snap: JobSnapshot {
                id: "j-1".into(),
                queue_key: queue_key.into(),
                kind: kind.into(),
                label: "t".into(),
                state: state.into(),
                started_at: 0,
                finished_at: None,
                exit_code: None,
                done: 0,
                total: 0,
                current: String::new(),
                logs: Vec::new(),
                error: None,
            },
            args: args.iter().map(|s| s.to_string()).collect(),
            pid: None,
            cancel_requested: Arc::new(AtomicBool::new(false)),
            exited: Arc::new((Mutex::new(false), Condvar::new())),
            temp_cleanup: Vec::new(),
        }
    }

    fn mk_spec(queue_key: &str, kind: &str, args: &[&str]) -> JobSpec {
        JobSpec {
            queue_key: queue_key.into(),
            kind: kind.into(),
            label: "t".into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            env_vars: Vec::new(),
            temp_cleanup: Vec::new(),
        }
    }

    #[test]
    fn coalesce_matches_exact_queue_kind_and_args() {
        let queued_c64 = mk_entry("queued", "publish_own", "publish_own", &["publish", "--own", "--system", "c64"]);
        let full_spec = mk_spec("publish_own", "publish_own", &["publish", "--own"]);
        let c64_spec = mk_spec("publish_own", "publish_own", &["publish", "--own", "--system", "c64"]);
        assert!(!JobManager::can_coalesce(&queued_c64, &full_spec));
        assert!(JobManager::can_coalesce(&queued_c64, &c64_spec));

        let running_full = mk_entry("running", "publish_own", "publish_own", &["publish", "--own"]);
        assert!(!JobManager::can_coalesce(&running_full, &full_spec));

        let queued_recap = mk_entry("queued", "work", "capture", &["capture", "rom.nes"]);
        let other_kind = mk_spec("work", "scan", &["capture", "rom.nes"]);
        let same_recap = mk_spec("work", "capture", &["capture", "rom.nes"]);
        assert!(!JobManager::can_coalesce(&queued_recap, &other_kind));
        assert!(JobManager::can_coalesce(&queued_recap, &same_recap));
    }

    #[test]
    fn remove_from_queue_preserves_fifo_order() {
        let mut inner = Inner::default();
        let q = inner.queues.entry("work".into()).or_default();
        q.extend(["j1", "j2", "j3", "j4"].into_iter().map(String::from));
        JobManager::remove_from_queue(&mut inner, "work", "j2");
        assert_eq!(inner.queues["work"].iter().map(String::as_str).collect::<Vec<_>>(), vec!["j1", "j3", "j4"]);
        JobManager::remove_from_queue(&mut inner, "work", "j1");
        assert_eq!(inner.queues["work"].front().map(String::as_str), Some("j3"));
        JobManager::remove_from_queue(&mut inner, "work", "j3");
        JobManager::remove_from_queue(&mut inner, "work", "j4");
        assert!(!inner.queues.contains_key("work"));
    }
}
