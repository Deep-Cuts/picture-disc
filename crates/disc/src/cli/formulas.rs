//! `picture-disc formulas` (write each marked dump's capture formula, or make them again) and
//! `picture-disc search` (try games short of pictures every way there is). docs/formulas.md.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use clap::{Args, Subcommand};

use super::{cores_folder, system_names, work_folder};
use crate::{batch, exclude, formula, publish, run, search, systems};

#[derive(Subcommand)]
pub enum FormulasCmd {
    /// write <work>/formulas/<system>/<sha1>.json for every dump with a good mark
    Export {
        /// work folder (or PICTURE_DISC_WORK)
        #[arg(long)]
        work: Option<PathBuf>,
        #[arg(long, value_parser = system_names())]
        system: Option<String>,
        /// other work folders whose reports know how a take was made, read first
        #[arg(long, value_name = "DIR", num_args = 1..)]
        also: Vec<PathBuf>,
    },
    /// make formulas' takes again from power-on and say which came out the same
    Replay {
        /// work folder (or PICTURE_DISC_WORK)
        #[arg(long)]
        work: Option<PathBuf>,
        #[arg(long, value_parser = system_names())]
        system: String,
        /// where the pictures go
        #[arg(long, value_name = "DIR")]
        out: PathBuf,
        /// only these dumps
        sha1s: Vec<String>,
        /// every Nth formula only
        #[arg(long, default_value_t = 1)]
        every: usize,
        #[command(flatten)]
        files: Files,
    },
    /// make a straight system's formulas come back from power-on (docs/amiga.md)
    Straighten {
        /// work folder (or PICTURE_DISC_WORK)
        #[arg(long)]
        work: Option<PathBuf>,
        #[arg(long, value_parser = system_names())]
        system: String,
        /// where each dump's new formula, changes and pictures go
        #[arg(long, value_name = "DIR")]
        out: PathBuf,
        /// only these dumps
        sha1s: Vec<String>,
        /// take ids not to pick again, one a line
        #[arg(long, value_name = "FILE")]
        avoid: Option<PathBuf>,
        #[command(flatten)]
        files: Files,
    },
}

#[derive(Args)]
pub struct Files {
    /// folder of <core>_libretro.so files (or PICTURE_DISC_CORES)
    #[arg(long, value_name = "DIR")]
    cores: Option<PathBuf>,
    /// where the dumps are (default: <work>/hashes.jsonl)
    #[arg(long, value_name = "FILE", num_args = 1..)]
    hashes: Vec<PathBuf>,
    /// paths below FROM are below TO here
    #[arg(long, value_name = "FROM=TO")]
    under: Option<String>,
    #[arg(long, default_value_t = 4)]
    jobs: usize,
}

impl Files {
    fn under(&self) -> Option<(String, String)> {
        self.under.as_deref().and_then(|u| u.split_once('=')).map(|(a, b)| (a.to_string(), b.to_string()))
    }
}

#[derive(Args)]
pub struct SearchArgs {
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    work: Option<PathBuf>,
    #[arg(long, value_parser = system_names())]
    system: String,
    /// staging folder for what is found
    #[arg(long, value_name = "DIR")]
    out: PathBuf,
    /// add what an earlier search staged in --out to the work folder
    #[arg(long)]
    apply: bool,
    /// only the dumps this file names, a sha1 a line
    #[arg(long, value_name = "FILE")]
    only: Option<PathBuf>,
    /// not these
    #[arg(long, value_name = "SHA1")]
    skip: Vec<String>,
    /// only these ways of running a game (repeatable), as search-<system>.tsv names them:
    /// after adding one, the games tried before need no other run
    #[arg(long, value_name = "NAME")]
    variant: Vec<String>,
    #[command(flatten)]
    files: Files,
}

pub fn formulas(cmd: FormulasCmd) -> i32 {
    let done = match cmd {
        FormulasCmd::Export { work, system, also } => export(&work_folder(work.as_deref()), system.as_deref(), &also),
        FormulasCmd::Replay { work, system, out, sha1s, every, files } => {
            replay(&work_folder(work.as_deref()), &system, &out, sha1s, every, &files)
        }
        FormulasCmd::Straighten { work, system, out, sha1s, avoid, files } => {
            straighten(&work_folder(work.as_deref()), &system, &out, sha1s, avoid.as_deref(), &files)
        }
    };
    done.map_or_else(
        |e| {
            eprintln!("formulas: {e}");
            1
        },
        |()| 0,
    )
}

fn export(work: &Path, system: Option<&str>, also: &[PathBuf]) -> Result<(), String> {
    let excluded = exclude::set(work);
    let day = publish::today();
    let (mut written, mut none, mut lost) = (0, 0, 0);
    for ((sys, sha1), marks) in formula::marked(work, system)? {
        let Some(system) = systems::get(&sys).filter(|_| !excluded.contains(&sha1)) else { continue };
        let Some(report) = batch::read_report(work, &sys, &sha1) else { continue };
        let picks = formula::picked(&report, &marks);
        if picks.is_empty() {
            continue;
        }
        let (made, gone) = formula::export(system, &sha1, &formula::sources(work, also, &sys, &sha1), &picks, &day);
        lost += gone;
        match made {
            Some(f) => {
                formula::write(work, &f).map_err(|e| format!("{sha1}: {e}"))?;
                written += 1;
            }
            None => none += 1,
        }
    }
    println!("{written} formulas written; {none} dumps with no take that has a recipe; {lost} takes without one");
    Ok(())
}

fn straighten(work: &Path, system: &str, out: &Path, mut todo: Vec<String>, avoid: Option<&Path>, files: &Files) -> Result<(), String> {
    let avoid: BTreeSet<String> = match avoid {
        Some(p) => std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?.split_whitespace().map(String::from).collect(),
        None => BTreeSet::new(),
    };
    let sys = systems::get(system).filter(|s| s.straight).ok_or("not a straight system")?;
    let core = cores_folder(files.cores.as_deref(), work).join(format!("{}_libretro.so", sys.core));
    let core = std::fs::canonicalize(&core).map_err(|e| format!("{}: {e}", core.display()))?;
    let lists = if files.hashes.is_empty() { vec![work.join("hashes.jsonl")] } else { files.hashes.clone() };
    let paths = search::files(&lists, files.under().as_ref())?;
    if todo.is_empty() {
        todo = formula_names(work, system)?.into_iter().collect();
    }
    let screens = Some(work.join("screens").join(format!("{system}.tsv"))).filter(|p| p.is_file());
    let next = AtomicUsize::new(0);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    std::thread::scope(|s| {
        for _ in 0..files.jobs.max(1) {
            s.spawn(|| {
                while let Some(sha1) = todo.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let file = |s: &str| paths.get(s).map(PathBuf::from);
                    let result = formula::read(&formula::path(work, system, sha1)).and_then(|f| {
                        let tmp = run::temp_dir("picture-disc-straighten-").map_err(|e| e.to_string())?;
                        let replay = formula::Replay { core: core.clone(), file: &file, screens: screens.clone(), started: None };
                        let report = batch::read_report(work, system, sha1);
                        let pictures = out.join("frames").join(sha1);
                        let done = formula::straighten::straighten(sys, &replay, &f, report.as_ref(), &avoid, &pictures, &tmp);
                        let _ = std::fs::remove_dir_all(&tmp);
                        let done = done?;
                        let row = serde_json::json!({"sha1": sha1, "formula": done.formula, "changes": done.changes});
                        let to = out.join(format!("{sha1}.json"));
                        std::fs::write(&to, format!("{row}\n")).map_err(|e| format!("{}: {e}", to.display()))?;
                        let lost = done.changes.iter().filter(|c| c["lost"] == true).count();
                        Ok((done.takes, done.changes.len(), lost))
                    });
                    match result {
                        Ok((takes, changed, lost)) => println!("{sha1}\t{changed}/{takes} changed, {lost} lost"),
                        Err(e) => println!("{sha1}\terror: {e}"),
                    }
                }
            });
        }
    });
    println!("{} formulas straightened", todo.len());
    Ok(())
}

fn formula_names(work: &Path, system: &str) -> Result<BTreeSet<String>, String> {
    let folder = work.join("formulas").join(system);
    Ok(std::fs::read_dir(&folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .flatten()
        .filter_map(|f| f.file_name().to_str()?.strip_suffix(".json").map(String::from))
        .collect())
}

fn replay(work: &Path, system: &str, out: &Path, sha1s: Vec<String>, every: usize, files: &Files) -> Result<(), String> {
    let sys = systems::get(system).ok_or("unknown system")?;
    let core = cores_folder(files.cores.as_deref(), work).join(format!("{}_libretro.so", sys.core));
    let core = std::fs::canonicalize(&core).map_err(|e| format!("{}: {e}", core.display()))?;
    let lists = if files.hashes.is_empty() { vec![work.join("hashes.jsonl")] } else { files.hashes.clone() };
    let paths = search::files(&lists, files.under().as_ref())?;
    let mut todo: Vec<String> = sha1s;
    if todo.is_empty() {
        todo = formula_names(work, system)?.into_iter().step_by(every.max(1)).collect();
    }
    let screens = Some(work.join("screens").join(format!("{system}.tsv"))).filter(|p| p.is_file());
    let next = AtomicUsize::new(0);
    // Formulas, those that gave every take, takes made and takes named.
    let totals = Mutex::new([0usize; 4]);
    std::thread::scope(|s| {
        for _ in 0..files.jobs.max(1) {
            s.spawn(|| {
                while let Some(sha1) = todo.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let file = |s: &str| paths.get(s).map(PathBuf::from);
                    let result = formula::read(&formula::path(work, system, sha1)).and_then(|f| {
                        let tmp = run::temp_dir("picture-disc-replay-").map_err(|e| e.to_string())?;
                        let replay = formula::Replay { core: core.clone(), file: &file, screens: screens.clone(), started: None };
                        let report = replay.capture(&f, &out.join(system).join(sha1), &tmp);
                        let _ = std::fs::remove_dir_all(&tmp);
                        let named: usize = f.runs.iter().map(|r| r.takes.len()).sum();
                        if report["ok"] != true {
                            return Err(format!(
                                "{}: {}",
                                report["error"].as_str().unwrap_or("?"),
                                report["detail"].as_str().unwrap_or("")
                            ));
                        }
                        // The pictures a drifted take gives now are beside this, by frame.
                        if let Some(redone) = report.get("redone") {
                            let beside = out.join(system).join(format!("{sha1}.json"));
                            std::fs::write(&beside, format!("{redone}\n")).map_err(|e| format!("{}: {e}", beside.display()))?;
                        }
                        let lacked: Vec<&str> =
                            report["missing_bios"].as_array().into_iter().flatten().filter_map(|n| n.as_str()).collect();
                        let note = match lacked.is_empty() {
                            true => String::new(),
                            false => format!("\tcaptured with other BIOS, set PICTURE_DISC_BIOS: {}", lacked.join(", ")),
                        };
                        Ok((named, report["drifted"].as_array().map_or(0, Vec::len), note))
                    });
                    let mut t = totals.lock().unwrap_or_else(|e| e.into_inner());
                    t[0] += 1;
                    match result {
                        Ok((named, drifted, note)) => {
                            t[1] += usize::from(drifted == 0);
                            t[2] += named - drifted;
                            t[3] += named;
                            println!("{sha1}\t{}/{named}{note}", named - drifted);
                        }
                        Err(e) => println!("{sha1}\terror: {e}"),
                    }
                }
            });
        }
    });
    let [ran, whole, made, named] = totals.into_inner().unwrap_or_else(|e| e.into_inner());
    println!("{ran} formulas; {whole} gave every take; {made} of {named} takes came out the same");
    Ok(())
}

pub fn search_cmd(a: SearchArgs) -> i32 {
    let work = work_folder(a.work.as_deref());
    let done = if a.apply {
        search::apply(&a.out, &work, &a.system).map(|(dumps, takes)| println!("{takes} takes added to {dumps} dumps"))
    } else {
        find(&work, &a)
    };
    done.map_or_else(
        |e| {
            eprintln!("search: {e}");
            1
        },
        |()| 0,
    )
}

fn find(work: &Path, a: &SearchArgs) -> Result<(), String> {
    let only = match &a.only {
        Some(p) => std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?.split_whitespace().map(String::from).collect(),
        None => BTreeSet::new(),
    };
    let o = search::Options {
        work: work.to_path_buf(),
        out: a.out.clone(),
        system: a.system.clone(),
        cores: cores_folder(a.files.cores.as_deref(), work),
        only,
        skip: a.skip.iter().cloned().collect(),
        variants: a.variant.iter().cloned().collect(),
        hashes: a.files.hashes.clone(),
        under: a.files.under(),
        jobs: a.files.jobs,
        day: publish::today(),
    };
    let s = search::run(&o, &mut std::io::stdout())?;
    println!("{} tried; {} gained pictures; {} new", s.tried, s.rescued, s.added);
    Ok(())
}
