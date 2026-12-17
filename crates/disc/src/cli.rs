//! `picture-disc-rs <command>`: the commands ported so far, with the Python version's
//! names, flags and exit codes (cli.py).

use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use serde_json::{json, Value};

use crate::{batch, dev, library, roundtrip, run, systems, verify};

#[derive(Parser)]
#[command(name = "picture-disc-rs", about = "Picture Disc: the suite's command line (Rust)")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// capture one or more files into the work folder
    Capture(CaptureArgs),
    /// make a contributed submission's takes again from your own copy
    Verify(VerifyArgs),
    /// run one capture as a child process (a job as JSON on stdin, the report on stdout)
    #[command(hide = true)]
    Child,
    /// checks for the port: formats round-tripped, submissions made from reports, pixel traces and benches
    #[command(hide = true, subcommand)]
    Dev(Dev),
}

#[derive(clap::Args)]
struct VerifyArgs {
    /// the submission's JSON, or the issue's text holding it
    #[arg(value_name = "FILE")]
    submission: PathBuf,
    /// the contributor's GitHub login, their credit
    #[arg(long, required = true, value_name = "LOGIN")]
    by: String,
    /// the issue it came by (#12), kept with the takes
    #[arg(long)]
    r#ref: Option<String>,
    /// folder of <core>_libretro.so files (or PICTURE_DISC_CORES)
    #[arg(long)]
    cores: Option<PathBuf>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    work: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Dev {
    /// read every work folder file and write it back into OUT, saying what came out otherwise
    Formats {
        #[arg(value_name = "WORK")]
        work: PathBuf,
        #[arg(long, value_name = "DIR")]
        out: PathBuf,
    },
    /// write the submission a capture's report makes, as `capture --share` would
    Share {
        #[arg(value_name = "REPORT")]
        report: PathBuf,
        /// the dump's file, which the submission must not name
        #[arg(value_name = "FILE")]
        file: PathBuf,
        #[arg(long)]
        work: Option<PathBuf>,
    },
    /// capture frames named and write what the pixel measures and rules made of the run
    Timeline {
        #[arg(long)]
        core: PathBuf,
        #[arg(long)]
        rom: PathBuf,
        /// folder for the PNGs
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        system: Option<String>,
        #[arg(long)]
        seconds: f64,
        #[arg(long, value_name = "FRAME", required = true)]
        at: Vec<i64>,
        #[arg(long, value_name = "FILE")]
        script: Option<PathBuf>,
        /// where the trace goes
        #[arg(long, value_name = "FILE")]
        timeline: PathBuf,
    },
    /// time the pixel pass on Picture Disc's own PNGs, as frames of a system
    Bench {
        #[arg(required = true, value_name = "PNG")]
        files: Vec<PathBuf>,
        #[arg(long, default_value = "c64")]
        system: String,
        /// the core's pixel format: xrgb8888, rgb565 or 0rgb1555
        #[arg(long, default_value = "xrgb8888")]
        format: String,
        /// seconds to time each call for
        #[arg(long, default_value_t = 0.3)]
        seconds: f64,
    },
}

#[derive(clap::Args)]
struct CaptureArgs {
    #[arg(required = true, value_name = "FILE")]
    files: Vec<PathBuf>,
    /// when the extension doesn't say
    #[arg(long, value_parser = system_names())]
    system: Option<String>,
    /// folder of <core>_libretro.so files (or PICTURE_DISC_CORES)
    #[arg(long)]
    cores: Option<PathBuf>,
    /// run a system's alternate core instead of its own (vice_x64 for the C64)
    #[arg(long, value_name = "CORE")]
    core: Option<String>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    work: Option<PathBuf>,
    /// how long to run (default: the system's)
    #[arg(long)]
    seconds: Option<f64>,
    /// frame to keep (repeatable); the Rust host needs at least one until picking is ported
    #[arg(long, value_name = "FRAME")]
    at: Vec<i64>,
    /// hand-written policy: core options to pin and buttons to hold (JSON)
    #[arg(long, value_name = "FILE")]
    script: Option<PathBuf>,
    /// press through intros and menus (not in the Rust host yet)
    #[arg(long)]
    walk: bool,
    /// write a submission of the kept takes to <work>/submissions/ for the form on Deep-Cuts/pressings
    #[arg(long)]
    share: bool,
}

fn system_names() -> clap::builder::PossibleValuesParser {
    let mut ids: Vec<&str> = systems::systems().iter().map(|s| s.id).collect();
    ids.sort();
    clap::builder::PossibleValuesParser::new(ids)
}

/// --work, else PICTURE_DISC_WORK, else ~/.local/share/picture-disc.
pub fn work_folder(arg: Option<&Path>) -> PathBuf {
    if let Some(a) = arg {
        return expand(a);
    }
    match std::env::var_os("PICTURE_DISC_WORK").filter(|v| !v.is_empty()) {
        Some(v) => expand(Path::new(&v)),
        None => home().join(".local/share/picture-disc"),
    }
}

/// --cores, else PICTURE_DISC_CORES, else <work>/cores.
pub fn cores_folder(arg: Option<&Path>, work: &Path) -> PathBuf {
    if let Some(a) = arg {
        return expand(a);
    }
    match std::env::var_os("PICTURE_DISC_CORES").filter(|v| !v.is_empty()) {
        Some(v) => expand(Path::new(&v)),
        None => work.join("cores"),
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

fn expand(p: &Path) -> PathBuf {
    match p.strip_prefix("~") {
        Ok(rest) => home().join(rest),
        Err(_) => p.to_path_buf(),
    }
}

/// The system's core in the cores folder, or `core` when the system runs it as an alternate.
pub fn core_path(cores: &Path, system: &systems::System, core: Option<&str>) -> PathBuf {
    cores.join(format!("{}_libretro.so", systems::core_for(system, core)))
}

/// --core checked: a core some system (the one named, when one is) runs as an alternate.
fn alternate(name: Option<&str>, system: Option<&str>) -> Result<Option<String>, String> {
    let Some(name) = name else { return Ok(None) };
    let among: Vec<&systems::System> = systems::systems().iter().filter(|s| system.is_none_or(|id| s.id == id)).collect();
    if among.iter().any(|s| s.core == name || s.alternates.contains(&name)) {
        return Ok(Some(name.to_string()));
    }
    let mut offered: Vec<&str> = among.iter().flat_map(|s| s.alternates.iter().copied()).collect();
    offered.sort();
    offered.dedup();
    let what = system.and_then(systems::get).map_or("system", |s| s.name);
    Err(format!(
        "no {what} runs {name}{}",
        if offered.is_empty() { String::new() } else { format!("; alternates: {}", offered.join(", ")) }
    ))
}

/// Capture one file into the work folder: its frames under frames/<system>/<sha1>/, its
/// report under takes/<system>/<sha1[:2]>/<sha1>.json. Returns the report.
#[allow(clippy::too_many_arguments)]
pub fn capture_one(
    path: &Path,
    work: &Path,
    cores: &Path,
    system: Option<&str>,
    seconds: Option<f64>,
    at: &[i64],
    script: Option<&Path>,
    core: Option<&str>,
) -> Value {
    let dump = match library::read(path, system) {
        Ok(d) => d,
        Err(e) => return json!({"ok": false, "error": "unreadable", "detail": e.detail}),
    };
    let Some(sys) = dump.system else {
        return json!({"ok": false, "error": "unreadable", "detail": "no system for this file; use --system"});
    };
    let (sid, sha1) = (sys.id, dump.sha1.clone());
    drop(dump);
    let core = core_path(cores, sys, core);
    let pinned = script.map(run::read_script_file).transpose();
    let mut report = match pinned {
        Err(e) => json!({"ok": false, "error": "script", "detail": e}),
        Ok(_) if !core.is_file() => json!({"ok": false, "error": "no core", "detail": format!("{} isn't there", core.display())}),
        Ok(pinned) => {
            let named = (!sys.programs_dat.is_empty())
                .then(|| work.join("lists").join("libretro-dos").join(format!("{}.tsv", sys.programs_dat)))
                .filter(|p| p.is_file());
            let out = work.join("frames").join(sid).join(&sha1);
            run::capture(&core, path, &out, Some(sid), seconds.unwrap_or(sys.seconds), at, pinned.as_ref(), named.as_deref())
        }
    };
    let o = report.as_object_mut().expect("a report is an object");
    o.entry("system").or_insert(sid.into());
    o.entry("sha1").or_insert(sha1.into());
    if let Err(e) = batch::save_report(work, &report) {
        eprintln!("capture: can't save the report: {e}");
    }
    report
}

/// What a capture's report comes to, in a line.
pub fn said(r: &Value) -> String {
    if r["ok"] == true {
        let n = r["frames"].as_array().map_or(0, Vec::len);
        return format!(
            "{n} frame{}, {:.2} s CPU, recipe {}",
            if n == 1 { "" } else { "s" },
            r["cpu"]["total"].as_f64().unwrap_or(0.0),
            r["recipe_id"].as_str().unwrap_or("")
        );
    }
    format!("{} ({})", r["error"].as_str().unwrap_or("?"), r["detail"].as_str().unwrap_or(""))
}

fn cmd_capture(a: CaptureArgs) -> i32 {
    let work = work_folder(a.work.as_deref());
    let cores = cores_folder(a.cores.as_deref(), &work);
    let core = match alternate(a.core.as_deref(), a.system.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("capture: {e}");
            return 1;
        }
    };
    let missing = if a.walk {
        Some("--walk (task 044515d6)")
    } else if a.at.is_empty() {
        Some("picking takes by rule; name frames with --at (task 84cf0d80)")
    } else {
        None
    };
    if let Some(m) = missing {
        eprintln!("capture: the Rust host has no {m} yet; run ./picture-disc for it");
        return 2;
    }
    let mut failed = 0;
    for name in &a.files {
        let r = capture_one(name, &work, &cores, a.system.as_deref(), a.seconds, &a.at, a.script.as_deref(), core.as_deref());
        let sha1 = r["sha1"].as_str().map_or("?".repeat(12), |s| s[..12.min(s.len())].to_string());
        let head = format!("{} {} {}", r["system"].as_str().unwrap_or("?"), sha1, name.file_name().unwrap_or_default().to_string_lossy());
        if r["ok"] == true {
            println!("{head}: {}", said(&r));
        } else {
            failed += 1;
            eprintln!("{head}: {}", said(&r));
        }
        if a.share && r["ok"] == true {
            match verify::write_share(&work, &r, name) {
                Ok(out) => println!(
                    "{head}: shared in {}; paste it into the \"Frames for a dump\" form on Deep-Cuts/pressings (no picture, file name or path is in it)",
                    out.display()
                ),
                Err(e) => {
                    failed += 1;
                    eprintln!("{head}: nothing to share: {e}");
                }
            }
        }
    }
    i32::from(failed > 0)
}

fn cmd_verify(a: VerifyArgs) -> i32 {
    let work = work_folder(a.work.as_deref());
    let read = std::fs::read(&a.submission)
        .map_err(|e| {
            format!(
                "[Errno {}] {}: {}",
                e.raw_os_error().unwrap_or(0),
                library::strerror(&e),
                crate::json::py_repr(&a.submission.to_string_lossy())
            )
        })
        .and_then(|b| {
            String::from_utf8(b)
                .map_err(|e| format!("'utf-8' codec can't decode byte at {}: invalid start byte", e.utf8_error().valid_up_to()))
        });
    let sub = match read.and_then(|t| verify::parse(&t)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("verify: {}: {e}", a.submission.display());
            return 2;
        }
    };
    let result =
        verify::verify(&work, &cores_folder(a.cores.as_deref(), &work), &sub, &a.by, a.r#ref.as_deref().unwrap_or(""), None, None, None);
    println!("verify: {}", result.state);
    for line in &result.lines {
        println!("- {line}");
    }
    result.code()
}

fn cmd_dev(d: Dev) -> i32 {
    match d {
        Dev::Formats { work, out } => {
            if std::path::absolute(&out).ok() == std::path::absolute(&work).ok() || out.starts_with(&work) {
                eprintln!("dev formats: --out must be outside the work folder");
                return 2;
            }
            let (lines, all) = roundtrip::formats(&work, &out);
            for l in lines {
                println!("{l}");
            }
            i32::from(!all)
        }
        Dev::Share { report, file, work } => {
            let work = work_folder(work.as_deref());
            let r: serde_json::Value = match std::fs::read(&report).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
                Some(r) => r,
                None => {
                    eprintln!("dev share: {} isn't a report", report.display());
                    return 2;
                }
            };
            match verify::write_share(&work, &r, &file) {
                Ok(out) => {
                    println!("{}", out.display());
                    0
                }
                Err(e) => {
                    eprintln!("dev share: nothing to share: {e}");
                    1
                }
            }
        }
        Dev::Timeline { core, rom, out, system, seconds, at, script, timeline } => {
            let r = dev::timeline(&core, &rom, &out, system.as_deref(), seconds, &at, script.as_deref(), &timeline);
            println!("{}", crate::json::dumps(&r, None));
            i32::from(r["ok"] != true)
        }
        Dev::Bench { files, system, format, seconds } => {
            let Some(fmt) = dev::format_named(&format) else {
                eprintln!("dev bench: no pixel format {format}");
                return 2;
            };
            match dev::system(&system).and_then(|s| dev::bench(&files, s, fmt, seconds)) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("dev bench: {e}");
                    1
                }
            }
        }
    }
}

pub fn main() -> i32 {
    let cli = Cli::parse();
    match cli.command {
        Cmd::Capture(a) => cmd_capture(a),
        Cmd::Verify(a) => cmd_verify(a),
        Cmd::Child => run::child_main(),
        Cmd::Dev(d) => cmd_dev(d),
    }
}
