//! `picture-disc arcade`, and `cores adopt`, which the place image takes MAME in with.

use std::path::{Path, PathBuf};

use clap::Subcommand;

use super::work_folder;
use crate::cores;

#[derive(Subcommand)]
pub(super) enum ArcadeCmd {
    /// build each game's set for the pinned MAME from the ROMs of older sets, by CRC-32
    Sets {
        /// folders of sets, one a game
        #[arg(required = true, value_name = "FOLDER")]
        folders: Vec<PathBuf>,
        /// folders built after the others, which they leave byte for byte as without these
        #[arg(long, value_name = "DIR")]
        then: Vec<PathBuf>,
        /// more folders to take ROMs from: BIOS and device sets
        #[arg(long, value_name = "DIR")]
        roms: Vec<PathBuf>,
        /// where the built sets go
        #[arg(long, value_name = "DIR")]
        out: PathBuf,
        /// work folder (or PICTURE_DISC_WORK): the list, games, turns and reasons
        #[arg(long)]
        work: Option<PathBuf>,
        /// only these sets or machines
        #[arg(long, value_name = "NAME", num_args = 1..)]
        only: Vec<String>,
    },
}

pub(super) fn arcade(c: ArcadeCmd) -> i32 {
    let ArcadeCmd::Sets { folders, then, roms, out, work, only } = c;
    sets(&folders, &then, &roms, &out, work.as_deref(), &only)
}

fn sets(folders: &[PathBuf], then: &[PathBuf], roms: &[PathBuf], out: &Path, work: Option<&Path>, only: &[String]) -> i32 {
    let work = work_folder(work);
    let made = crate::arcade::list(&work).and_then(|all| {
        let plan = crate::arcade::Plan { sets: folders, then, roms, out, only, skip_neogeo: true };
        let made = crate::arcade::build(&all, &plan).map_err(|e| format!("error: {e}"))?;
        for driver in crate::arcade::unbuilt_drivers(&all, &made) {
            eprintln!("warning: the pinned core lacks src/mame/{driver}: add it to cores/patches/mame and repin");
        }
        Ok(made)
    });
    // A part of the library says nothing of the rest: its games list would drop them.
    let done = made.and_then(|m| if only.is_empty() { crate::arcade::record(&work, &m).map(|()| m) } else { Ok(m) });
    match done {
        Ok(m) => {
            let mut counts = std::collections::BTreeMap::new();
            for s in &m {
                *counts.entry(if s.sha1.is_empty() { s.code.as_str() } else { "built" }).or_insert(0) += 1;
            }
            for (what, n) in counts {
                println!("{n:>6}  {what}");
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Takes a core built outside `cores build` into the cores folder `out`.
pub(super) fn adopt(name: &str, file: &Path, licence: &Path, out: &Path, patches: Option<PathBuf>) -> i32 {
    let Some(pin) = cores::pins().remove(name) else {
        eprintln!("picture-disc cores adopt: error: no pin for {name}");
        return 2;
    };
    let paths = cores::Paths {
        root: PathBuf::new(),
        out: out.to_path_buf(),
        patches: patches.unwrap_or_else(|| PathBuf::from(cores::PATCHES)),
        tests: PathBuf::from(cores::TESTS),
        jobs: 1,
    };
    match cores::adopt(name, &pin, file, licence, &paths) {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
