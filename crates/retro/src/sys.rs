//! The system calls a child and its parent need: limits, clocks, signals, descriptors.

use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::os::unix::process::CommandExt;
use std::process::Command;

/// What `limit` took, as a report's `limits` says.
#[derive(Clone, Debug)]
pub struct Limits {
    pub sched: &'static str,
    pub nice: i32,
    pub memory_mb: u64,
    pub cpu_seconds: u64,
}

/// Drop this process to idle priority and cap it: RLIMIT_AS, RLIMIT_CPU (SIGXCPU past it,
/// SIGKILL five seconds on) and no core dumps.
pub fn limit(memory_mb: u64, cpu_seconds: u64) -> io::Result<Limits> {
    // SAFETY: plain system calls on this process with valid arguments.
    unsafe {
        let param = libc::sched_param { sched_priority: 0 };
        let sched = if libc::sched_setscheduler(0, libc::SCHED_IDLE, &param) == 0 { "idle" } else { "normal" };
        *libc::__errno_location() = 0;
        let now = libc::nice(0);
        let nice = libc::nice(19 - now);
        let set = |what, soft: u64, hard: u64| -> io::Result<()> {
            let r = libc::rlimit { rlim_cur: soft, rlim_max: hard };
            if libc::setrlimit(what, &r) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        };
        let mem = memory_mb * 1024 * 1024;
        set(libc::RLIMIT_AS, mem, mem)?;
        set(libc::RLIMIT_CPU, cpu_seconds, cpu_seconds + 5)?;
        set(libc::RLIMIT_CORE, 0, 0)?;
        Ok(Limits { sched, nice, memory_mb, cpu_seconds })
    }
}

/// Die with the parent: PR_SET_PDEATHSIG, and SIGKILL now if the parent is already gone.
pub fn die_with_parent(parent: libc::pid_t) {
    // SAFETY: prctl and getppid on this process.
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as libc::c_ulong);
        if libc::getppid() != parent {
            libc::_exit(137);
        }
    }
}

/// This process's id.
pub fn pid() -> libc::pid_t {
    std::process::id() as libc::pid_t
}

/// Start the command in a session of its own (setsid), so a Ctrl-C at the terminal
/// reaches only the caller, and have it die with the caller (PR_SET_PDEATHSIG).
pub fn own_session(cmd: &mut Command) {
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as libc::c_ulong);
            Ok(())
        });
    }
}

/// Send a signal to a process, or to its whole group with a negative id.
pub fn kill(pid: libc::pid_t, signal: i32) {
    // SAFETY: kill(2) with any id is safe; a wrong one fails with ESRCH.
    unsafe {
        libc::kill(pid, signal);
    }
}

/// CPU seconds this process has spent, every thread (Python's time.process_time).
pub fn process_cpu() -> f64 {
    clock(libc::CLOCK_PROCESS_CPUTIME_ID)
}

/// CPU seconds this thread has spent.
pub fn thread_cpu() -> f64 {
    clock(libc::CLOCK_THREAD_CPUTIME_ID)
}

fn clock(id: libc::clockid_t) -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: writes one timespec.
    unsafe { libc::clock_gettime(id, &mut t) };
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}

/// The largest resident set this process has had, in KB (ru_maxrss).
pub fn peak_kb() -> i64 {
    // SAFETY: writes one rusage.
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    u.ru_maxrss
}

/// Keep stdout for the report and send everything else written to it (cores print
/// there) to stderr: returns the report's file.
pub fn stdout_to_stderr() -> io::Result<File> {
    // SAFETY: dup and dup2 on the standard descriptors; the new descriptor is ours alone.
    unsafe {
        let kept = libc::dup(1);
        if kept < 0 || libc::dup2(2, 1) < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(kept))
    }
}

/// Leave at once, with no exit handlers: a core's own thread still running (DOSBox
/// Pure's) or its static destructors must not keep the child from ending.
pub fn exit_now(code: i32) -> ! {
    // SAFETY: _exit never returns.
    unsafe { libc::_exit(code) }
}

/// Leave through the exit handlers, for a core built to count what runs (GCC's
/// -fprofile-generate): its destructor writes the counts. Call Core::close first.
pub fn exit_written(code: i32) -> ! {
    // SAFETY: called once, from the main thread, after the core's deinit ended its own thread.
    unsafe { libc::exit(code) }
}

/// An unnamed file in this folder (O_TMPFILE): gone with the process.
pub fn unnamed_file(folder: &std::path::Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_TMPFILE).open(folder)
}

/// The ids of this process's threads other than the calling one.
pub fn other_threads() -> Vec<u32> {
    // SAFETY: gettid has no preconditions.
    let me = unsafe { libc::gettid() } as u32;
    let Ok(dir) = std::fs::read_dir("/proc/self/task") else { return Vec::new() };
    dir.filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok()).filter(|&t| t != me).collect()
}

/// Whether a thread of this process is running or waiting to run (/proc's R).
pub fn runnable(thread: u32) -> bool {
    let Ok(s) = std::fs::read_to_string(format!("/proc/self/task/{thread}/stat")) else { return false };
    s.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().next()) == Some("R")
}

static STOP: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

extern "C" fn on_stop(signal: libc::c_int) {
    STOP.store(signal, std::sync::atomic::Ordering::SeqCst);
}

/// Catch SIGINT and SIGTERM from now on: `stopped()` then says which came, and nothing
/// else happens, so a batch can kill its children and keep what finished.
pub fn catch_stops() {
    // SAFETY: the handler only stores to an atomic, which is async-signal-safe.
    unsafe {
        let mut act: libc::sigaction = std::mem::zeroed();
        act.sa_sigaction = on_stop as *const () as libc::sighandler_t;
        libc::sigemptyset(&mut act.sa_mask);
        act.sa_flags = libc::SA_RESTART;
        libc::sigaction(libc::SIGINT, &act, std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM, &act, std::ptr::null_mut());
    }
}

/// The signal that asked to stop since catch_stops, or 0.
pub fn stopped() -> i32 {
    STOP.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks() {
        let a = process_cpu();
        let mut x = 0u64;
        for i in 0..2_000_000u64 {
            x = x.wrapping_mul(31).wrapping_add(i);
        }
        std::hint::black_box(x);
        assert!(process_cpu() > a);
        assert!(thread_cpu() > 0.0);
        assert!(peak_kb() > 0);
    }

    #[test]
    fn spill_file() {
        let f = unnamed_file(&std::env::temp_dir());
        assert!(f.is_ok(), "{f:?}");
    }
}
