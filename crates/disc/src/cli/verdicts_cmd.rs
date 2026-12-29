//! `picture-disc verdicts`: import, check, replay, and promote verdict lists.

use std::path::{Path, PathBuf};

use clap::Subcommand;

use super::{commas, plural, system_names, work_folder};
use crate::{systems, verdicts};

#[derive(Subcommand)]
pub(super) enum VerdictsCmd {
    /// read the verdicts a contact sheet saved into the work folder
    Import {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// add the screens of takes marked boot to screens/<system>.tsv, or don't (default: ask)
        #[arg(long, value_parser = ["add", "skip"])]
        screens: Option<String>,
        /// work folder (or PICTURE_DISC_WORK)
        #[arg(long)]
        work: Option<PathBuf>,
    },
    /// check verdict lists: they parse, one line a take, a file's own system
    Check {
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
        /// also that every take named is in its dump's report, in the folder each list is in
        #[arg(long)]
        takes: bool,
    },
    /// run the rules again over every take with a verdict
    Replay {
        /// work folder (or PICTURE_DISC_WORK)
        #[arg(long)]
        work: Option<PathBuf>,
    },
    /// promote ready and reasoned picks from suggestions.tsv into verdicts.tsv
    Promote {
        /// only these systems (repeatable)
        #[arg(long, value_parser = system_names())]
        system: Vec<String>,
        /// also promote short suggestions that lack a block reason
        #[arg(long)]
        include_short: bool,
        /// show counts without modifying verdicts.tsv
        #[arg(long)]
        dry_run: bool,
        /// fallback day YYYY-MM-DD when a suggestion has none (default today, UTC)
        #[arg(long)]
        day: Option<String>,
        /// work folder (or PICTURE_DISC_WORK)
        #[arg(long)]
        work: Option<PathBuf>,
    },
}

pub(super) fn run(cmd: VerdictsCmd) -> i32 {
    match cmd {
        VerdictsCmd::Import { file, screens, work } => cmd_verdicts_import(&file, screens.as_deref(), work.as_deref()),
        VerdictsCmd::Check { files, takes } => cmd_verdicts_check(&files, takes),
        VerdictsCmd::Replay { work } => cmd_verdicts_replay(work.as_deref()),
        VerdictsCmd::Promote { system, include_short, dry_run, day, work } => {
            cmd_verdicts_promote(&system, include_short, dry_run, day.as_deref(), work.as_deref())
        }
    }
}

fn ask(question: &str) -> bool {
    use std::io::Write;
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => false,
        Ok(_) => matches!(line.trim().to_lowercase().as_str(), "y" | "yes"),
    }
}

fn cmd_verdicts_import(file: &Path, screens: Option<&str>, work: Option<&Path>) -> i32 {
    use std::io::IsTerminal;
    let work = work_folder(work);
    let new = match verdicts::read(file) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("verdicts: {e}");
            return 1;
        }
    };
    let problems = verdicts::check(&new, None);
    if !problems.is_empty() {
        let mut lines = vec![format!("{} has lines that don't go together:", file.display())];
        lines.extend(problems);
        eprintln!("verdicts: {}", lines.join("\n  "));
        return 1;
    }
    let path = work.join("verdicts.tsv");
    let old = if path.is_file() {
        match verdicts::read(&path) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("verdicts: {e}");
                return 1;
            }
        }
    } else {
        Vec::new()
    };
    let shown = verdicts::sheet_dumps(&std::fs::read_to_string(file).unwrap_or_default());
    let merged = verdicts::merge(&old, &new, &shown);
    let before: std::collections::HashMap<_, _> = old.iter().map(|v| (v.key(), v)).collect();
    let changed = new.iter().filter(|v| before.get(&v.key()) != Some(v)).count();
    let new_keys: std::collections::HashSet<_> = new.iter().map(|v| v.key()).collect();
    let cleared = old.iter().filter(|v| shown.contains(&(v.system.clone(), v.sha1.clone())) && !new_keys.contains(&v.key())).count();
    if let Err(e) = verdicts::write(&path, &merged) {
        eprintln!("verdicts: {e}");
        return 1;
    }
    let dumps = new.iter().map(|v| (&v.system, &v.sha1)).collect::<std::collections::HashSet<_>>().len();
    let words = [("ok", "good"), ("best", "to keep"), ("bad", "bad"), ("none", "none fit")];
    let counts: Vec<String> = words
        .iter()
        .filter_map(|(k, w)| {
            let n = new.iter().filter(|v| v.verdict == *k).count();
            (n > 0).then(|| format!("{n} {w}"))
        })
        .collect();
    println!(
        "verdicts: {} read for {} dump{} ({}); {} new or changed{}; {} has {}",
        commas(new.len() as u64),
        commas(dumps as u64),
        plural(dumps),
        counts.join(", "),
        commas(changed as u64),
        if cleared > 0 { format!(", {} cleared", commas(cleared as u64)) } else { String::new() },
        path.display(),
        commas(merged.len() as u64)
    );
    let (title, snap) = (verdicts::needing(&merged, "title").len(), verdicts::needing(&merged, "snap").len());
    if title + snap > 0 {
        println!("verdicts: still needed in all: gameplay for {}, a title for {}", commas(snap as u64), commas(title as u64));
    }
    let boots = verdicts::boot_screens(&work, &merged);
    if !boots.is_empty() {
        let names: std::collections::BTreeSet<&str> = boots.iter().map(|(v, _)| v.system.as_str()).collect();
        let n = boots.len();
        let found = format!(
            "{n} take{} marked boot show {} screens/{}.tsv doesn't know",
            plural(n),
            if n == 1 { "a screen" } else { "screens" },
            names.into_iter().collect::<Vec<_>>().join(".tsv, screens/")
        );
        let question = format!("{found}. Add {}, so captures turn it down from now on?", if n > 1 { "them" } else { "it" });
        if screens == Some("add") || (screens.is_none() && std::io::stdin().is_terminal() && ask(&question)) {
            match verdicts::add_screens(&work, &boots) {
                Ok(files) => {
                    for f in files {
                        println!("verdicts: added to {}", f.display());
                    }
                }
                Err(e) => {
                    eprintln!("verdicts: {e}");
                    return 1;
                }
            }
        } else if screens.is_none() {
            println!("verdicts: {found}; run again with --screens add to add them");
        }
    }
    let r = verdicts::replay(&work, &merged);
    println!(
        "verdicts: the rules catch {} of {} bad takes and turn down {} of {} good ones",
        r.caught.len(),
        r.caught.len() + r.missed.len(),
        r.wrong.len(),
        r.wrong.len() + r.passed.len()
    );
    0
}

fn cmd_verdicts_check(files: &[PathBuf], takes: bool) -> i32 {
    let mut failed = false;
    for name in files {
        let stem = name.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let problems = match verdicts::read(name) {
            Ok(lines) => {
                let mut problems = verdicts::check(&lines, systems::get(&stem).map(|s| s.id));
                if takes {
                    let work = name.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
                    problems.extend(verdicts::missing_takes(work, &lines));
                }
                problems
            }
            Err(e) => vec![e],
        };
        for p in &problems {
            eprintln!("{}: {p}", name.display());
        }
        failed |= !problems.is_empty();
    }
    i32::from(failed)
}

/// `verdicts replay`: the rules run again over the work folder's verdicts. Fails only
/// on a list it can't read or whose lines don't go together.
fn cmd_verdicts_replay(work: Option<&Path>) -> i32 {
    let work = work_folder(work);
    let path = work.join("verdicts.tsv");
    if !path.is_file() {
        println!("verdicts: none in {}, nothing to replay", work.display());
        return 0;
    }
    let lines = match verdicts::read(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("verdicts: {e}");
            return 1;
        }
    };
    let problems = verdicts::check(&lines, None);
    if !problems.is_empty() {
        for p in problems {
            eprintln!("verdicts: {}: {p}", path.display());
        }
        return 1;
    }
    let r = verdicts::replay(&work, &lines);
    let gone = if r.gone.is_empty() { String::new() } else { format!("; {} takes have no report", r.gone.len()) };
    println!(
        "verdicts: the rules catch {} of {} bad takes and turn down {} of {} good ones{gone}",
        r.caught.len(),
        r.caught.len() + r.missed.len(),
        r.wrong.len(),
        r.wrong.len() + r.passed.len()
    );
    for (v, reasons) in &r.wrong {
        println!("  good, turned down ({}): {} {} {} {}", reasons.join("+"), v.system, v.sha1, v.kind, v.take);
    }
    for (v, _) in &r.missed {
        let reason = if v.reason.is_empty() { "no reason" } else { &v.reason };
        println!("  bad ({reason}), not caught: {} {} {} {}", v.system, v.sha1, v.kind, v.take);
    }
    0
}

fn cmd_verdicts_promote(system: &[String], include_short: bool, dry_run: bool, day: Option<&str>, work: Option<&Path>) -> i32 {
    let work = work_folder(work);
    let opts = verdicts::PromoteOpts { systems: system.to_vec(), include_short, dry_run, day: day.unwrap_or("").to_string() };
    match verdicts::promote(&work, &opts) {
        Ok(r) => {
            let mode = if dry_run { "dry-run" } else { "wrote verdicts.tsv" };
            println!(
                "promoted: {} ready, {} newer, {} closed, {} blocked, {} short, {} skipped short ({} settled); {} dumps changed ({} total rows); {mode}",
                r.promoted_ready,
                r.promoted_newer,
                r.closed_unmarked,
                r.promoted_blocked,
                r.promoted_short,
                r.skipped_short,
                r.skipped_settled,
                r.changed_dumps,
                r.total_verdicts
            );
            0
        }
        Err(e) => {
            eprintln!("verdicts promote: {e}");
            1
        }
    }
}
