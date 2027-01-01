//! The parent's side of a capture: start the child, watch it, read its report, and run a walk
//! or script again from power-on to check its takes.

use super::*;

/// A child's memory cap for `seconds` of a machine's time, a search's included: `base` for up to
/// two minutes, and half a MB for each second more, as the picker keeps a signature every sample
/// and a grid every state (some 300 KB a second on the C64). A hand script of 1,137 s ran out
/// under 768 MB.
fn memory(base: u64, seconds: f64) -> u64 {
    base + ((seconds - CPU_SECONDS as f64).max(0.0) / 2.0).ceil() as u64
}

/// How a child ended by a signal is reported.
fn fatal(signal: i32) -> &'static str {
    match signal {
        libc_signals::SIGSEGV | libc_signals::SIGBUS | libc_signals::SIGILL | libc_signals::SIGFPE | libc_signals::SIGABRT => "crashed",
        libc_signals::SIGXCPU => "cpu limit",
        _ => "killed",
    }
}

mod libc_signals {
    pub const SIGILL: i32 = 4;
    pub const SIGABRT: i32 = 6;
    pub const SIGBUS: i32 = 7;
    pub const SIGFPE: i32 = 8;
    pub const SIGKILL: i32 = 9;
    pub const SIGSEGV: i32 = 11;
    pub const SIGXCPU: i32 = 24;
}

fn signal_name(s: i32) -> String {
    let names = [
        (1, "SIGHUP"),
        (2, "SIGINT"),
        (3, "SIGQUIT"),
        (4, "SIGILL"),
        (5, "SIGTRAP"),
        (6, "SIGABRT"),
        (7, "SIGBUS"),
        (8, "SIGFPE"),
        (9, "SIGKILL"),
        (10, "SIGUSR1"),
        (11, "SIGSEGV"),
        (12, "SIGUSR2"),
        (13, "SIGPIPE"),
        (14, "SIGALRM"),
        (15, "SIGTERM"),
        (24, "SIGXCPU"),
        (25, "SIGXFSZ"),
        (31, "SIGSYS"),
    ];
    names.iter().find(|(n, _)| *n == s).map_or(s.to_string(), |(_, name)| name.to_string())
}

fn failed(error: &str, detail: String, stderr: &[u8], start: Instant) -> Value {
    let text = String::from_utf8_lossy(stderr);
    let chars: Vec<char> = text.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(2000)..].iter().collect();
    json!({"ok": false, "error": error, "detail": detail, "stderr": tail, "wall": float(round(start.elapsed().as_secs_f64(), 3))})
}

pub(crate) fn temp_dir(prefix: &str) -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir();
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    for i in 0..100u128 {
        let p = base.join(format!("{prefix}{}-{:x}", std::process::id(), (seed + i * 7919) & 0xFFFF_FFFF));
        match std::fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no temporary folder"))
}

static CHILD: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Start children from this build of `picture-disc` and not from the running program: the
/// tests supervise a child from a program of their own.
pub fn children_run(binary: &Path) {
    let _ = CHILD.set(binary.to_path_buf());
}

/// CPU seconds a child must have used since its last wall deadline to be given another one.
const WORKING_CPU: f64 = 1.0;
/// The most wall limits a child that is still working may take.
const WALL_STRETCH: f64 = 12.0;

/// The CPU seconds a process and its threads have used, from `/proc/<pid>/stat`.
fn cpu_used(pid: i32) -> f64 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    // Fields 14 and 15, in Linux's USER_HZ of 100; the name before them may hold spaces.
    let after = stat.rsplit_once(')').map_or("", |(_, a)| a);
    after.split_whitespace().skip(11).take(2).filter_map(|t| t.parse::<u64>().ok()).sum::<u64>() as f64 / 100.0
}

/// Run a child in a fresh temporary folder, kill it at `wall_seconds` unless it is still
/// working, and turn however
/// it ended into a report. A child runs at idle priority, so on a busy machine it may get a
/// small part of a core: one that used `WORKING_CPU` since its last deadline gets
/// `wall_seconds` more, up to `WALL_STRETCH` times in all (its CPU limit still holds).
/// The folder is removed whatever happens. With `started`, the
/// child gets a session of its own, so a Ctrl-C at the terminal reaches only the caller (a
/// batch kills its children itself), and `started(pid)` is called once it runs. The child
/// dies with the thread that started it (PR_SET_PDEATHSIG), which waits for it here.
pub fn supervise(job: &Job, wall_seconds: f64, started: Started) -> Value {
    let start = Instant::now();
    let tmp = match temp_dir("picture-disc-") {
        Ok(t) => t,
        Err(e) => return failed("core", format!("no temporary folder: {e}"), b"", start),
    };
    let report = (|| {
        // This very binary, though a build may have replaced its file since it started.
        let exe = CHILD.get().map_or(Path::new("/proc/self/exe"), PathBuf::as_path);
        let mut cmd = Command::new(exe);
        cmd.arg0("picture-disc").arg("child").current_dir(&tmp).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if started.is_some() {
            retro::sys::own_session(&mut cmd);
        }
        let mut child = cmd.spawn().map_err(|e| failed("core", format!("can't start the child: {e}"), b"", start))?;
        let pid = child.id() as i32;
        if let Some(f) = started {
            f(pid);
        }
        let job_text = serde_json::to_string(job).expect("a job is JSON");
        let mut stdin = child.stdin.take().expect("piped");
        let mut stdout = child.stdout.take().expect("piped");
        let mut stderr = child.stderr.take().expect("piped");
        let feeder = std::thread::spawn(move || {
            let _ = stdin.write_all(job_text.as_bytes());
        });
        let out_reader = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = stdout.read_to_end(&mut b);
            b
        });
        let err_reader = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = stderr.read_to_end(&mut b);
            b
        });
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(child.wait());
        });
        let mut used = 0.0;
        let mut waited = 0.0;
        let status = loop {
            if let Ok(s) = rx.recv_timeout(Duration::from_secs_f64(wall_seconds)) {
                break s;
            }
            waited += wall_seconds;
            let now = cpu_used(pid);
            if now - used >= WORKING_CPU && waited < wall_seconds * WALL_STRETCH {
                used = now;
                continue;
            }
            retro::sys::kill(pid, libc_signals::SIGKILL);
            let _ = rx.recv();
            let err = err_reader.join().unwrap_or_default();
            return Err(failed("timed out", format!("no report after {} s", py_g(waited)), &err, start));
        };
        let _ = feeder.join();
        let out = out_reader.join().unwrap_or_default();
        let err = err_reader.join().unwrap_or_default();
        let status = status.map_err(|e| failed("core", e.to_string(), &err, start))?;
        if let Some(sig) = std::os::unix::process::ExitStatusExt::signal(&status) {
            return Err(failed(fatal(sig), format!("child ended by {}", signal_name(sig)), &err, start));
        }
        let code = status.code().unwrap_or(0);
        let report: Value =
            serde_json::from_slice(&out).map_err(|_| failed("bad report", format!("exit {code}, no JSON on stdout"), &err, start))?;
        if !report.as_object().is_some_and(|o| o.contains_key("ok")) {
            return Err(failed("bad report", "the report has no ok".into(), &err, start));
        }
        Ok(report)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    match report {
        Ok(mut r) => {
            r["wall"] = float(round(start.elapsed().as_secs_f64(), 3));
            r
        }
        Err(r) => r,
    }
}

/// Python's `{x:g}`.
pub(crate) fn py_g(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e16 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

/// Handed a child's pid once it runs (supervise).
pub type Started<'a> = Option<&'a (dyn Fn(i32) + Sync)>;

/// Run one dump in a child process and return its report. `started`, when
/// given, is handed the child's pid (supervise). A walk or a script picking takes on a
/// system whose states don't hold what a run from power-on does (System.twice: the C64)
/// is run again from power-on in a fresh process (`again`).
#[allow(clippy::too_many_arguments)]
pub fn capture(
    core: &Path,
    rom: &Path,
    out: &Path,
    system: Option<&str>,
    seconds: f64,
    at: &[i64],
    script: Option<&Script>,
    walk: bool,
    programs: Option<&Path>,
    screens: Option<&Path>,
    started: Started,
) -> Value {
    let abs = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()));
    let searched = system.and_then(crate::systems::get).filter(|s| s.search || s.explore);
    let beside = script.filter(|s| s.beside).and(system.and_then(crate::systems::get)).map_or(0.0, |s| s.seconds);
    let mut search_seconds = searched.map_or(0.0, |s| s.search_seconds);
    if searched.is_some() && matches!(core.file_stem().and_then(|s| s.to_str()), Some("mgba_libretro" | "sameboy_libretro")) {
        search_seconds = search_seconds.max(360.0);
    }
    let long = seconds + beside + search_seconds;
    let (cpu_seconds, wall) = limits(long);
    let job = Job {
        core: abs(core),
        rom: abs(rom),
        out: std::path::absolute(out).unwrap_or_else(|_| out.to_path_buf()),
        system: system.map(String::from),
        seconds,
        at: at.to_vec(),
        script: script.cloned(),
        memory_mb: memory(system.and_then(crate::systems::get).map_or(MEMORY_MB, |s| s.memory_mb), long),
        cpu_seconds,
        programs: programs.map(abs),
        parent: Some(retro::sys::pid()),
        timeline: None,
        screens: screens.map(abs),
        walk,
        purity: None,
        title: None,
        play: None,
        more: None,
        advance: None,
    };
    let report = supervise(&job, wall, started);
    twice(report, &job, started)
}

/// A capture's report, its walk or script run again from power-on when its system wants
/// that (System.twice), the job picked takes and the core's states aren't whole
/// (cores::whole_states) (`again`).
pub fn twice(report: Value, job: &Job, started: Started) -> Value {
    let (core, rom, system, programs) = (&job.core, &job.rom, job.system.as_deref(), job.programs.as_deref());
    let of = report["system"].as_str().and_then(crate::systems::get);
    let twice = of.is_some_and(|s| s.twice) && !crate::cores::whole_states(&crate::cores::pins(), &report["recipe"]["core_patches"]);
    let replayed = of.filter(|s| s.replayed);
    // A run without save states is checked by running it again, as a walk on such a core is.
    let checked = (twice && (job.walk || job.script.is_some())) || of.is_some_and(|s| s.stateless && job.script.is_some());
    if !job.at.is_empty() || report["ok"] != true || !(checked || replayed.is_some()) {
        return report;
    }
    // `keep` gets the run's pictures.
    let run = |script: &Script, seconds: f64, frames: &[i64], keep: Option<&Path>| {
        let tmp = match temp_dir("picture-disc-again-") {
            Ok(t) => t,
            Err(e) => return json!({"ok": false, "error": "core", "detail": format!("no temporary folder: {e}")}),
        };
        let mut r = capture(core, rom, &tmp.join("frames"), system, seconds, frames, Some(script), false, programs, None, started);
        if let Some(out) = keep {
            for png in std::fs::read_dir(tmp.join("frames")).into_iter().flatten().flatten() {
                if let Err(e) = std::fs::copy(png.path(), out.join(png.file_name())) {
                    r = json!({"ok": false, "error": "core", "detail": format!("picture not kept: {e}")});
                    break;
                }
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
        r
    };
    match replayed {
        Some(s) => {
            let report = crate::formula::rebase(s, report, &|script, seconds, frames| run(script, seconds, frames, Some(&job.out)));
            if s.straight {
                prune(&report, &job.out);
            }
            report
        }
        None => again(report, &|script, seconds, frames| run(script, seconds, frames, None)),
    }
}

/// The CPU spent in the core: `inside`, this thread's inside its calls, and all of every
/// other thread's, which are the core's own (DOSBox Pure runs DOS on one).
pub(super) fn emulation(inside: f64) -> f64 {
    inside + (retro::sys::process_cpu() - retro::sys::thread_cpu()).max(0.0)
}

/// Drop the pictures no row names: the restored renders replaced, and the frames around a take
/// that weren't needed.
fn prune(report: &Value, out: &Path) {
    let named: BTreeSet<&str> = report["frames"].as_array().into_iter().flatten().filter_map(|f| f["file"].as_str()).collect();
    for png in std::fs::read_dir(out).into_iter().flatten().flatten() {
        let name = png.file_name().to_string_lossy().into_owned();
        if name.ends_with(".png") && !named.contains(name.as_str()) {
            let _ = std::fs::remove_file(png.path());
        }
    }
}

/// A capture's walk or script run again from power-on in a fresh process, to see that its
/// recipe gives its takes (System.twice: VICE's states don't hold the random
/// numbers it times keys by). `replay(script, seconds, frames)` runs the recipe's options and
/// inputs as a script with the frames named. A kept take the second run gives otherwise
/// stays, its facts marked `drifts`, and its recipe `may_drift`. `again` in the report says
/// how many agreed; the second run's CPU and wall time are added to the capture's.
pub fn again(mut first: Value, replay: &dyn Fn(&Script, f64, &[i64]) -> Value) -> Value {
    let kept: Vec<Value> = first["takes"].as_array().cloned().unwrap_or_default();
    if first["ok"] != true || kept.is_empty() {
        return first;
    }
    let recipe = first["recipe"].clone();
    let frames: Vec<i64> = kept.iter().filter_map(|t| t["frame"].as_i64()).collect::<BTreeSet<_>>().into_iter().collect();
    let text = json!({"options": recipe["options"], "inputs": recipe.get("inputs").cloned().unwrap_or(json!([])), "note": "the recipe again, to check its takes"});
    let fps = first["av"]["fps"].as_f64().unwrap_or(1.0);
    let second = match read_script(&text) {
        Ok(script) => replay(&script, *frames.last().expect("a take") as f64 / fps + 1.0, &frames),
        Err(e) => json!({"ok": false, "error": "core", "detail": format!("ValueError: {e}")}),
    };
    let total = first["cpu"]["total"].as_f64().unwrap_or(0.0) + second["cpu"]["total"].as_f64().unwrap_or(0.0);
    first["cpu"]["total"] = float(round(total, 3));
    if let (Some(a), Some(b)) = (first["cpu"]["emulation"].as_f64(), second["cpu"]["emulation"].as_f64()) {
        first["cpu"]["emulation"] = float(round(a + b, 3));
    }
    if let (Some(f), true) = (first["cpu"]["frames"].as_object_mut(), second["ok"] == true) {
        f.insert("again".into(), second["recipe"]["frames"].as_u64().map_or(Value::Null, |n| (n + super::STATE_CHECK).into()));
    }
    let wall = first["wall"].as_f64().unwrap_or(0.0) + second["wall"].as_f64().unwrap_or(0.0);
    first["wall"] = float(round(wall, 3));
    if second["ok"] != true {
        first["again"] = json!({"ok": false, "error": second.get("error").cloned().unwrap_or(Value::Null), "detail": second.get("detail").cloned().unwrap_or(Value::Null)});
        return first;
    }
    let got: BTreeMap<i64, Value> = second["frames"]
        .as_array()
        .map_or(BTreeMap::new(), |a| a.iter().filter_map(|f| Some((f["frame"].as_i64()?, f["take"].clone()))).collect());
    let drifted: BTreeSet<String> = kept
        .iter()
        .filter(|t| got.get(&t["frame"].as_i64().unwrap_or(-1)) != Some(&t["take"]))
        .filter_map(|t| t["take"].as_str().map(String::from))
        .collect();
    let drifts = |t: &Value| t["take"].as_str().is_some_and(|id| drifted.contains(id));
    if let Some(takes) = first["takes"].as_array_mut() {
        for t in takes.iter_mut() {
            if drifts(t) {
                t["facts"]["drifts"] = true.into();
            }
        }
    }
    if let Some(rows) = first["frames"].as_array_mut() {
        for f in rows.iter_mut() {
            if f.get("rank").is_some() && drifts(f) {
                f["drifts"] = true.into();
            }
        }
    }
    let agree = kept.iter().filter(|t| !drifts(t)).count();
    first["again"] = json!({"ok": true, "frames": frames.len(), "agree": agree, "takes": kept.len()});
    if !drifted.is_empty() {
        first["recipe"]["may_drift"] = true.into();
        if let Ok(id) = recipe_id(&first["recipe"]) {
            first["recipe_id"] = id.into();
        }
    }
    first
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_hand_script_gets_more_memory() {
        assert_eq!(super::memory(768, 120.0), 768);
        // Carmen Sandiego in Europe's 1,137 s script ran out under 768 MB.
        assert!(super::memory(768, 1137.0) >= 1200);
    }
}
