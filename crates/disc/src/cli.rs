//! `picture-disc <command>`: the suite's command line.

use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};

mod arcade;
mod formulas;
use serde_json::{json, Value};

use crate::{batch, cores, dev, games, library, lists, publish, purity, repeats, run, sheet, systems, takedowns, verdicts, verify};

#[derive(Parser)]
#[command(name = "picture-disc", about = "Picture Disc: the suite's command line")]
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
    /// the dump lists (libretro-database's DATs)
    #[command(subcommand)]
    Lists(ListsCmd),
    /// hash a library folder, match the lists, say what's missing
    Scan(ScanArgs),
    /// capture everything scan says is missing, paced, resumable
    Batch(BatchArgs),
    /// write a contact sheet of takes to review (static HTML)
    Sheet(SheetArgs),
    /// serve the view-only review gallery, so a phone on your network can look over the pictures
    Review(ReviewArgs),
    /// the verdict list: import a contact sheet's, check one, replay the rules over it
    #[command(subcommand)]
    Verdicts(VerdictsCmd),
    /// capture formulas: write them from the marks, or make their takes again
    #[command(subcommand)]
    Formulas(formulas::FormulasCmd),
    /// try games short of pictures every way there is (controls, machines, loading)
    Search(formulas::SearchArgs),
    /// copy the reviewed takes into masters, with the manifest and verdicts
    Publish(PublishArgs),
    /// withdrawn.tsv frame lines for every dump of a game; check a takedown log
    Takedown(TakedownArgs),
    /// what the batches cost so far (runs.tsv)
    Cost(CostArgs),
    /// bring work folders that captured shares of one library (batch --share) into one
    Merge(MergeArgs),
    /// arcade sets rebuilt for the pinned MAME (docs/arcade.md)
    #[command(subcommand)]
    Arcade(arcade::ArcadeCmd),
    /// build the pinned cores (cores/cores.toml), or say which are built at their pins
    #[command(subcommand)]
    Cores(CoresCmd),
    /// run one capture as a child process (a job as JSON on stdin, the report on stdout)
    #[command(hide = true)]
    Child,
    /// fixtures recorded, two builds of a core compared, the pixel pass timed
    #[command(hide = true, subcommand)]
    Dev(Dev),
}

#[derive(Subcommand)]
enum ListsCmd {
    /// fetch the DATs whose blob sha moved; keep their sha1s only
    Update {
        /// only these (repeatable)
        #[arg(long, value_parser = system_names())]
        system: Vec<String>,
        /// work folder (or PICTURE_DISC_WORK)
        #[arg(long)]
        work: Option<PathBuf>,
    },
    /// keep the sha1s of TOSEC's own DATs (tosecdev.org's pack, unzipped) for the computers
    /// libretro-database has no TOSEC list for; they count as tosec
    Tosec {
        /// folder of TOSEC .dat files, searched all the way down
        #[arg(value_name = "DIR")]
        folder: PathBuf,
        /// only these (repeatable)
        #[arg(long, value_parser = system_names())]
        system: Vec<String>,
        /// work folder (or PICTURE_DISC_WORK)
        #[arg(long)]
        work: Option<PathBuf>,
    },
}

#[derive(clap::Args)]
struct MergeArgs {
    /// the other work folders
    #[arg(value_name = "FROM", required = true)]
    from: Vec<PathBuf>,
    /// the work folder they go into (or PICTURE_DISC_WORK)
    #[arg(long)]
    into: Option<PathBuf>,
}

#[derive(clap::Args)]
struct ScanArgs {
    #[arg(value_name = "DIR")]
    folder: PathBuf,
    /// only this system's files
    #[arg(long, value_parser = system_names())]
    system: Option<String>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    work: Option<PathBuf>,
    /// a line a dump: state, system, sha1, list, path (tab-separated)
    #[arg(long)]
    each: bool,
}

#[derive(clap::Args)]
struct BatchArgs {
    #[arg(value_name = "DIR")]
    folder: PathBuf,
    /// only this system's files
    #[arg(long, value_parser = system_names())]
    system: Option<String>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    work: Option<PathBuf>,
    /// folder of <core>_libretro.so files (or PICTURE_DISC_CORES)
    #[arg(long)]
    cores: Option<PathBuf>,
    /// run a system's alternate core instead of its own (vice_x64 for the C64); use a work folder of its own, since reports are kept by dump, not by core
    #[arg(long, value_name = "CORE")]
    core: Option<String>,
    /// captures at a time (default 4)
    #[arg(long, default_value_t = 4)]
    jobs: usize,
    /// after a capture of c CPU seconds a worker waits pace * c (default 1; 0 never waits)
    #[arg(long, default_value_t = 1.0)]
    pace: f64,
    /// capture at most this many this time
    #[arg(long)]
    limit: Option<usize>,
    /// play a game's best copy, and its next only while no copy gave a title and gameplay both; games are <work>/games/<system>.tsv's, else the folder's folders
    #[arg(long)]
    by_game: bool,
    /// how long to run each (default: the system's)
    #[arg(long)]
    seconds: Option<f64>,
    /// capture only this share of the dumps, K/N or A-B/N (a game goes by its first copy), to run one library on several places; `merge` brings their work folders together
    #[arg(long, value_name = "SHARE")]
    share: Option<crate::share::Share>,
}

#[derive(clap::Args)]
struct CostArgs {
    #[arg(long, value_parser = system_names())]
    system: Option<String>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    work: Option<PathBuf>,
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

#[derive(clap::Args)]
struct SheetArgs {
    /// only this system's dumps
    #[arg(long, value_parser = system_names())]
    system: Option<String>,
    /// N dumps at random, for the check before a release
    #[arg(long, value_name = "N")]
    sample: Option<usize>,
    /// one card a game, its best copy's, by the games lists in <work>/games
    #[arg(long)]
    by_game: bool,
    /// the sample's random seed, to draw the same sample again
    #[arg(long)]
    seed: Option<i64>,
    /// where to write it (default sheet-<system>.html in the work folder)
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    work: Option<PathBuf>,
}

#[derive(clap::Args)]
struct ReviewArgs {
    /// the system / opens on without --board; the others are at /<system>
    #[arg(long, value_parser = system_names())]
    system: String,
    /// the address to serve on: this machine's own on your network, or nothing but this machine can reach it
    #[arg(long, value_name = "IP:PORT", default_value = "127.0.0.1:8450")]
    listen: std::net::SocketAddr,
    /// a name it is also opened by, such as a proxy's (repeatable)
    #[arg(long, value_name = "HOST")]
    host: Vec<String>,
    /// one card a game, its best copy's, by the games lists in <work>/games
    #[arg(long)]
    by_game: bool,
    /// the front page at /: each system's stage, from this TOML file (docs/review.md)
    #[arg(long, value_name = "FILE")]
    board: Option<PathBuf>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    work: Option<PathBuf>,
}

#[derive(Subcommand)]
enum VerdictsCmd {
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
}

#[derive(clap::Args)]
struct PublishArgs {
    /// checkout of masters (or PICTURE_DISC_MASTERS): its verdicts and takedown log are read, its frames/ and verdicts/ written
    #[arg(long, value_name = "DIR")]
    repo: Option<PathBuf>,
    /// only these (repeatable)
    #[arg(long, value_parser = system_names())]
    system: Vec<String>,
    /// the day for a take with none, YYYY-MM-DD (default today, UTC)
    #[arg(long)]
    day: Option<String>,
    /// write a folder for your own Liner Notes to --out instead: unlisted and unreviewed takes too; never for a pressing
    #[arg(long)]
    own: bool,
    /// the folder --own writes
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
    /// work folder (or PICTURE_DISC_WORK)
    #[arg(long)]
    work: Option<PathBuf>,
}

#[derive(clap::Args)]
struct TakedownArgs {
    /// the game's title as the DATs give it, before any ( or [
    #[arg(long)]
    game: Option<String>,
    #[arg(long, value_parser = system_names())]
    system: Option<String>,
    /// the issue (#12) or a word (mail) the notice came by
    #[arg(long)]
    r#ref: Option<String>,
    /// YYYY-MM-DD (default today)
    #[arg(long)]
    day: Option<String>,
    /// read these DATs instead of fetching the system's (DOS: DOS.dat)
    #[arg(long, value_name = "FILE")]
    dat: Vec<PathBuf>,
    /// who asked and why, for the line's last field (default: what it covers)
    #[arg(long)]
    why: Option<String>,
    /// check takedown logs (masters' withdrawn.tsv) instead
    #[arg(long, num_args = 1.., value_name = "FILE")]
    check: Vec<PathBuf>,
}

#[derive(Subcommand)]
enum CoresCmd {
    /// build cores at their pinned commits (default: those a system runs), with their patches
    Build {
        /// cores to build (default: those a system runs); cwsdpmi fetches CWSDPMI alone
        #[arg(value_name = "CORE")]
        names: Vec<String>,
        /// cores folder (or PICTURE_DISC_CORES, else <work folder>/cores)
        #[arg(long)]
        out: Option<PathBuf>,
        /// where to fetch and build (kept); default a temporary folder, removed
        #[arg(long)]
        build: Option<PathBuf>,
        /// make -j (default 4)
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        /// build dosbox_pure without fetching CWSDPMI
        #[arg(long)]
        no_cwsdpmi: bool,
        /// cores left out (repeatable): one built apart (cores adopt)
        #[arg(long, value_name = "CORE")]
        skip: Vec<String>,
        /// the folder cores.toml's patches are in (default: this repository's cores/patches)
        #[arg(long, value_name = "DIR")]
        patches: Option<PathBuf>,
        /// build from the pinned commits alone
        #[arg(long, conflicts_with = "patches")]
        unpatched: bool,
        /// the folder of the games cores are trained on (default: this repository's tests)
        #[arg(long, value_name = "DIR")]
        tests: Option<PathBuf>,
        /// build with the cores' own makefile flags alone: the same frames, slower
        #[arg(long, conflicts_with = "tests")]
        untuned: bool,
    },
    /// take a core built at its pin outside `cores build`, and write its record
    Adopt {
        name: String,
        /// the built <name>_libretro.so
        file: PathBuf,
        /// its licence file
        #[arg(long)]
        licence: PathBuf,
        /// cores folder (or PICTURE_DISC_CORES, else <work folder>/cores)
        #[arg(long)]
        out: Option<PathBuf>,
        /// the folder cores.toml's patches are in (default: this repository's cores/patches)
        #[arg(long, value_name = "DIR")]
        patches: Option<PathBuf>,
    },
    /// say which cores are built at their pins; fails when one a system runs isn't
    Check {
        /// cores folder (or PICTURE_DISC_CORES, else <work folder>/cores)
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum Dev {
    /// pick a dump's takes and write what the pickers read and were told (a test fixture)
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
        #[arg(long, value_name = "FILE")]
        script: Option<PathBuf>,
        /// walk it (a system with a walk), as capture --walk does
        #[arg(long)]
        walk: bool,
        /// where the fixture goes
        #[arg(long, value_name = "FILE")]
        timeline: PathBuf,
    },
    /// record the pickers' test fixtures (tests/fixtures) from the test ROMs, with the cores
    /// built at their pins; run it from the repo
    RecordFixtures {
        /// fixtures to record (all of them by default)
        #[arg(value_name = "NAME")]
        names: Vec<String>,
        #[arg(long, value_name = "DIR")]
        cores: Option<PathBuf>,
        /// where they go
        #[arg(long, value_name = "DIR", default_value = "tests/fixtures")]
        out: PathBuf,
    },
    /// run dumps on two builds of their core and compare memory and pictures (purity.rs)
    Purity {
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
        /// the cores folder to compare with (the unpatched build)
        #[arg(long, value_name = "DIR")]
        cores: PathBuf,
        /// the cores folder checked (the patched build)
        #[arg(long, value_name = "DIR")]
        with: PathBuf,
        #[arg(long, default_value = "c64", value_parser = system_names())]
        system: String,
        /// a system's alternate core instead of its own
        #[arg(long, value_name = "CORE")]
        core: Option<String>,
        #[arg(long, default_value_t = 6000)]
        frames: u64,
        /// press fire for 6 frames every 300 from frame 600
        #[arg(long, conflicts_with = "script")]
        fire: bool,
        #[arg(long, value_name = "FILE")]
        script: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        jobs: usize,
    },
    /// judge the kept C64 titles of a work folder again by today's rules, from their recorded
    /// presses: which dumps to capture again (intros.rs)
    Intros {
        /// dumps to look at (all of them by default)
        #[arg(value_name = "SHA1")]
        sha1s: Vec<String>,
        /// the dumps' sha1s, one a line
        #[arg(long, value_name = "FILE")]
        list: Option<PathBuf>,
        #[arg(long, value_name = "DIR")]
        work: Option<PathBuf>,
        #[arg(long, value_name = "DIR")]
        cores: Option<PathBuf>,
        /// where the library is here, when it was captured from another path
        #[arg(long, value_name = "FROM=TO")]
        under: Option<String>,
        #[arg(long, default_value_t = 1)]
        jobs: usize,
    },
    /// play further from a known gameplay frame to gather more takes (more.rs)
    More {
        /// dumps to look at (all short dumps by default)
        #[arg(value_name = "SHA1")]
        sha1s: Vec<String>,
        #[arg(long, value_parser = system_names())]
        system: String,
        #[arg(long, value_name = "FILE")]
        list: Option<PathBuf>,
        #[arg(long, value_name = "DIR")]
        work: Option<PathBuf>,
        /// staging directory for updated reports, frames, and suggestions.tsv
        #[arg(long, value_name = "DIR")]
        out: PathBuf,
        #[arg(long, value_name = "DIR")]
        cores: Option<PathBuf>,
        /// hashes.jsonl to read ROM paths from (default: <work>/hashes.jsonl)
        #[arg(long, value_name = "FILE")]
        hashes: Option<PathBuf>,
        /// sets/<system> directory of .m3u playlists, when separate from <work>
        #[arg(long, value_name = "DIR")]
        sets: Option<PathBuf>,
        /// where the library is here, when it was captured from another path
        #[arg(long, value_name = "FROM=TO")]
        under: Option<String>,
        #[arg(long, default_value_t = crate::more::DEFAULT_SECONDS)]
        seconds: u64,
        #[arg(long, default_value_t = crate::more::DEFAULT_WANT)]
        want: usize,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        /// top up already-reviewed games from verdicts.tsv instead of unreviewed suggestions
        #[arg(long)]
        reviewed: bool,
    },
    /// generate deterministic suggestions.tsv from capture reports, substituting title/story screens when short of gameplay (suggest.rs)
    Suggest {
        /// dumps to include (all reports for --system by default)
        #[arg(value_name = "SHA1")]
        sha1s: Vec<String>,
        #[arg(long, value_parser = system_names())]
        system: String,
        /// file of dump sha1s, one per line
        #[arg(long, value_name = "FILE")]
        list: Option<PathBuf>,
        #[arg(long, value_name = "DIR")]
        work: Option<PathBuf>,
        /// where to write suggestions.tsv (default: <work>/suggestions.tsv)
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
        /// merge into an existing --out file, replacing only processed dumps
        #[arg(long)]
        merge: bool,
        /// gameplay picks wanted per dump
        #[arg(long, default_value_t = crate::suggest::DEFAULT_WANT)]
        want: usize,
        /// keep only kept takes without title/story substitution (useful before dev more)
        #[arg(long)]
        raw: bool,
    },
    /// check that every state a core saves repeats the run it was saved in (repeats.rs)
    Repeats {
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
        #[arg(long, value_name = "DIR")]
        cores: Option<PathBuf>,
        #[arg(long, default_value = "c64", value_parser = system_names())]
        system: String,
        /// a system's alternate core instead of its own
        #[arg(long, value_name = "CORE")]
        core: Option<String>,
        #[arg(long, default_value_t = 6000)]
        frames: u64,
        /// frames between two saved states
        #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u64).range(1..))]
        every: u64,
        /// frames run from each restored state (ten times as many from one in ten)
        #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..))]
        after: u64,
        /// press fire for 6 frames every 300 from frame 600, in a dump with no script
        #[arg(long)]
        fire: bool,
        /// a folder of scripts, each <the dump's sha1>.json
        #[arg(long, value_name = "DIR")]
        scripts: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        jobs: usize,
    },
    /// play one game headless by commands on a socket, to write its script by eye (docs/hand.md)
    Play {
        /// folder for the socket, the pictures and the core's own files
        #[arg(value_name = "DIR")]
        dir: PathBuf,
        #[arg(value_name = "FILE")]
        file: PathBuf,
        #[arg(long, value_parser = system_names())]
        system: String,
        #[arg(long, value_name = "DIR")]
        cores: Option<PathBuf>,
        /// the script to start from
        #[arg(long, value_name = "FILE")]
        script: Option<PathBuf>,
        /// work folder (or PICTURE_DISC_WORK), for its list of DOS programs
        #[arg(long, value_name = "DIR")]
        work: Option<PathBuf>,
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
    /// frame to keep (repeatable; default: a title and gameplay frames picked by rule)
    #[arg(long, value_name = "FRAME")]
    at: Vec<i64>,
    /// hand-written policy: core options to pin and buttons to hold (JSON)
    #[arg(long, value_name = "FILE")]
    script: Option<PathBuf>,
    /// press through intros and menus (the C64's, Spectrum's and DOS's walks)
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
pub fn alternate(name: Option<&str>, system: Option<&str>) -> Result<Option<String>, String> {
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

/// Capture one file into the work folder: its frames under frames/<system>/<sha1>/, its report
/// under takes/<system>/<sha1[:2]>/<sha1>.json. Returns the report. With no `seconds`, the
/// system's own length (System.seconds). A walk that never got going may be walked again
/// (batch::walk_again), and a DOS game that asked for a joystick walked again with one
/// (batch::joystick_again). `core` names an alternate core (cli::alternate), run when the dump's
/// system runs it.
#[allow(clippy::too_many_arguments)]
pub fn capture_one(
    path: &Path,
    work: &Path,
    cores: &Path,
    system: Option<&str>,
    seconds: Option<f64>,
    at: &[i64],
    script: Option<&Path>,
    walk: bool,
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
    let rules = crate::walk::walk_of(sid);
    let mut report = match pinned {
        Err(e) => json!({"ok": false, "error": "script", "detail": e}),
        Ok(p) if walk && (rules.is_none() || p.as_ref().is_some_and(|p| !p.inputs.is_empty())) => {
            json!({"ok": false, "error": "walk", "detail":
            if rules.is_none() { "no walk for this system" } else { "a walk's script only pins options; the walk makes the presses" }})
        }
        Ok(_) if !core.is_file() => json!({"ok": false, "error": "no core", "detail": format!("{} isn't there", core.display())}),
        Ok(pinned) => {
            let named = (!sys.programs_dat.is_empty())
                .then(|| work.join("lists").join("libretro-dos").join(format!("{}.tsv", sys.programs_dat)))
                .filter(|p| p.is_file());
            let out = work.join("frames").join(sid).join(&sha1);
            let screens = Some(work.join("screens").join(format!("{sid}.tsv"))).filter(|p| p.is_file());
            let secs = seconds.or(pinned.as_ref().and_then(|s| s.seconds)).unwrap_or(sys.seconds);
            let mut report =
                run::capture(&core, path, &out, Some(sid), secs, at, pinned.as_ref(), walk, named.as_deref(), screens.as_deref(), None);
            if walk && script.is_none() {
                // A walk that never got going is walked again (a true 1541 for the C64), and a
                // game that asked for a joystick walked again with one.
                let again = |where_: &Path, longer: f64, pin: &Path| match run::read_script_file(pin) {
                    Ok(p) => {
                        run::capture(&core, path, where_, Some(sid), longer, at, Some(&p), true, named.as_deref(), screens.as_deref(), None)
                    }
                    Err(e) => json!({"ok": false, "error": "script", "detail": e}),
                };
                report = crate::walk::walk_again(work, report, path, &out, secs, &again);
                if let Some(o) = report.as_object_mut() {
                    o.entry("system").or_insert(sid.into());
                }
                report = crate::walk::joystick_again(work, report, &out, secs, &again);
            }
            report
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
    if r["ok"] == true && r.get("picks").is_some() {
        let none = Vec::new();
        let takes = r["takes"].as_array().unwrap_or(&none);
        let mut out = Vec::new();
        for (kind, word) in [("title", "title"), ("snap", "gameplay")] {
            let kept: Vec<String> = takes
                .iter()
                .filter(|t| t["kind"] == kind)
                .map(|t| format!("{} ({})", t["frame"], t["take"].as_str().unwrap_or("")))
                .collect();
            out.push(if kept.is_empty() { format!("no {word}") } else { format!("{word} {}", kept.join(" ")) });
        }
        let mut why: Vec<(&str, usize)> = Vec::new();
        for t in r["rejects"].as_array().unwrap_or(&none) {
            let reason = t["reason"].as_str().unwrap_or("");
            match why.iter_mut().find(|(w, _)| *w == reason) {
                Some(e) => e.1 += 1,
                None => why.push((reason, 1)),
            }
        }
        if !why.is_empty() {
            out.push(format!("turned down {}", why.iter().map(|(w, n)| format!("{n} {w}")).collect::<Vec<_>>().join(", ")));
        }
        return format!(
            "{}; {:.2} s CPU, recipe {}",
            out.join("; "),
            r["cpu"]["total"].as_f64().unwrap_or(0.0),
            r["recipe_id"].as_str().unwrap_or("")
        );
    }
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
    let mut failed = 0;
    for name in &a.files {
        let r = capture_one(name, &work, &cores, a.system.as_deref(), a.seconds, &a.at, a.script.as_deref(), a.walk, core.as_deref());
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

fn cmd_lists(system: &[String], work: Option<&Path>) -> i32 {
    let work = work_folder(work);
    match lists::update(&work, system, &|u| lists::fetch(u), &mut |l| println!("{l}")) {
        Ok(done) => {
            let gone = if done.gone.is_empty() { String::new() } else { format!(", {} gone: {}", done.gone.len(), done.gone.join(", ")) };
            println!("lists: {} fetched, {} unchanged{gone}", done.fetched.len(), done.same.len());
            0
        }
        Err(e) => {
            eprintln!("lists: can't read libretro-database: {e}");
            1
        }
    }
}

fn cmd_tosec(folder: &Path, system: &[String], work: Option<&Path>) -> i32 {
    let work = work_folder(work);
    match lists::read_pack(&work, folder, system) {
        Ok(done) if done.is_empty() => {
            eprintln!("lists tosec: no TOSEC DAT of these systems under {}", folder.display());
            1
        }
        Ok(done) => {
            for (id, dats, keys) in done {
                println!("{}/{id}: {dats} DATs, {} sha1s", lists::PACK, commas(keys as u64));
            }
            0
        }
        Err(e) => {
            eprintln!("lists tosec: {}: {}", folder.display(), crate::library::strerror(&e));
            1
        }
    }
}

/// Scan the folder and plan its dumps.
fn scan_plan(folder: &Path, system: Option<&str>, work: &Path) -> std::io::Result<(Vec<library::File>, Vec<batch::Dump>, lists::Lists)> {
    let found = library::scan(folder, work, system, |n| eprintln!("read {} files", commas(n as u64)))?;
    let mut kept = lists::Lists::new(work);
    let dumps = batch::plan(&found, work, &mut kept, batch::now())?;
    Ok((found, dumps, kept))
}

fn cmd_scan(a: ScanArgs) -> i32 {
    let work = work_folder(a.work.as_deref());
    if !a.folder.is_dir() {
        eprintln!("scan: {} isn't a folder", a.folder.display());
        return 1;
    }
    let (found, dumps, mut kept) = match scan_plan(&a.folder, a.system.as_deref(), &work) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("scan: {e}");
            return 1;
        }
    };
    if a.each {
        for l in batch::each(&found, &dumps) {
            println!("{l}");
        }
    } else {
        println!("{}", batch::summary(&found, &dumps, &mut kept).join("\n"));
    }
    0
}

fn cmd_batch(a: BatchArgs) -> i32 {
    let work = work_folder(a.work.as_deref());
    let cores = cores_folder(a.cores.as_deref(), &work);
    if !a.folder.is_dir() {
        eprintln!("batch: {} isn't a folder", a.folder.display());
        return 1;
    }
    let core = match alternate(a.core.as_deref(), a.system.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("batch: {e}");
            return 1;
        }
    };
    let (found, mut dumps, mut kept) = match scan_plan(&a.folder, a.system.as_deref(), &work) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("batch: {e}");
            return 1;
        }
    };
    println!("{}", batch::summary(&found, &dumps, &mut kept).join("\n"));
    let mut games = None;
    if a.by_game {
        match games::Games::new(&found, &mut dumps, &a.folder, &work, batch::now()) {
            Ok(g) => {
                println!("{}", g.summary(&dumps).join("\n"));
                games = Some(g);
            }
            Err(e) => {
                eprintln!("batch: {e}");
                return 1;
            }
        }
    }
    if let Some(share) = a.share {
        let before = dumps.len();
        match games.as_mut() {
            Some(g) => g.share(share, &dumps),
            None => dumps.retain(|d| share.takes(&d.sha1)),
        }
        let n = games.as_ref().map_or(dumps.len(), |g| g.shared());
        println!("share {}-{}/{}: {} of {} dumps", share.from, share.to, share.of, commas(n as u64), commas(before as u64));
    }
    let mut todo = games.as_ref().map_or_else(|| batch::todo(&dumps), |g| g.next(&dumps));
    let mut left = a.limit.unwrap_or(usize::MAX);
    todo.truncate(left);
    let mut gone: Vec<String> = todo
        .iter()
        .filter_map(|d| {
            let sys = systems::get(&d.system)?;
            (!core_path(&cores, sys, core.as_deref()).is_file()).then(|| systems::core_for(sys, core.as_deref()).to_string())
        })
        .collect();
    gone.sort();
    gone.dedup();
    if !gone.is_empty() {
        let names: Vec<String> = gone.iter().map(|c| format!("{c}_libretro.so")).collect();
        eprintln!(
            "batch: no {} in {}; build them (picture-disc cores build) or name a folder with --cores",
            names.join(", "),
            cores.display()
        );
        return 1;
    }
    if todo.is_empty() {
        println!("nothing to capture");
        return 0;
    }
    let runs = batch::read_runs(&work);
    let mut sids: Vec<&str> = todo.iter().map(|d| d.system.as_str()).collect();
    sids.sort();
    sids.dedup();
    let ahead: Vec<String> = sids
        .iter()
        .map(|sid| {
            let k = todo.iter().filter(|d| d.system == *sid).count();
            let hours = batch::cpu_a_dump(&runs, sid).filter(|e| *e != 0.0).map_or(String::new(), |each| {
                format!(", about {:.1} h at {each:.1} s CPU a dump", k as f64 * each * (1.0 + a.pace) / a.jobs as f64 / 3600.0)
            });
            format!("{} {sid}{hours}", commas(k as u64))
        })
        .collect();
    println!("capturing {}; {} at a time, pace {}", ahead.join("; "), a.jobs, run::py_g(a.pace));
    let mut total = 0;
    let log = |m: String| println!("{m}");
    let mut b = batch::Batch::new(&work, &cores, a.jobs, a.pace, a.seconds, core, &log);
    // Where each file is, for a formula's other disks and tape sides.
    b.files = found.iter().filter_map(|f| Some((f.sha1.clone()?, PathBuf::from(&f.path)))).collect();
    let mut rows = Vec::new();
    while !todo.is_empty() {
        total += todo.len();
        left -= todo.len();
        rows.extend(b.run(todo.clone()));
        let Some(g) = games.as_mut().filter(|_| !b.stopped.load(std::sync::atomic::Ordering::SeqCst)) else { break };
        g.captured(&todo, &mut dumps, &work, batch::now());
        println!("{}", g.summary(&dumps).join("\n"));
        todo = g.next(&dumps);
        todo.truncate(left);
    }
    let cost = batch::cost(&rows);
    if !cost.is_empty() {
        println!("{}", cost.join("\n"));
    } else {
        println!();
    }
    if b.stopped.load(std::sync::atomic::Ordering::SeqCst) {
        eprintln!("stopped after {} of {}; run it again to go on", commas(rows.len() as u64), commas(total as u64));
        return 130;
    }
    0
}

fn cmd_merge(a: MergeArgs) -> i32 {
    let into = work_folder(a.into.as_deref());
    let mut failed = false;
    for from in &a.from {
        if !from.is_dir() || std::fs::canonicalize(from).ok() == std::fs::canonicalize(&into).ok() {
            eprintln!("merge: {} isn't another work folder", from.display());
            failed = true;
            continue;
        }
        match crate::share::merge(from, &into) {
            Ok(m) => {
                let kept =
                    if m.marks_kept.is_empty() { String::new() } else { format!("; kept this folder's {}", m.marks_kept.join(", ")) };
                println!(
                    "merge {}: {} copied, {} the same, {} newer, {} older left, {} lines joined, {} named takes kept{kept}",
                    from.display(),
                    commas(m.copied as u64),
                    commas(m.same as u64),
                    commas(m.newer as u64),
                    commas(m.older as u64),
                    commas(m.lines as u64),
                    commas(m.takes as u64)
                );
            }
            Err(e) => {
                eprintln!("merge {}: {}", from.display(), library::strerror(&e));
                failed = true;
            }
        }
    }
    i32::from(failed)
}

fn cmd_cost(a: CostArgs) -> i32 {
    let rows: Vec<_> =
        batch::read_runs(&work_folder(a.work.as_deref())).into_iter().filter(|r| a.system.as_deref().is_none_or(|s| r[1].1 == s)).collect();
    if rows.is_empty() {
        println!("no runs yet");
    } else {
        println!("{}", batch::cost(&rows).join("\n"));
    }
    0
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

/// A count with thousands separators, as Python's `{n:,}`.
pub fn commas(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// Path.as_uri(): file:// and the path, each byte but letters, digits, `_.-~/` as %XX.
pub fn as_uri(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::from("file://");
    for b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~/".contains(b) {
            out.push(char::from(*b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn cmd_sheet(a: SheetArgs) -> i32 {
    let work = work_folder(a.work.as_deref());
    let (path, n) = match sheet::build(&work, a.system.as_deref(), a.sample, a.out.as_deref(), a.seed, a.by_game) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("sheet: {e}");
            return 1;
        }
    };
    if n == 0 {
        let of = a.system.as_deref().map_or(String::new(), |s| format!(" of {s}"));
        eprintln!("sheet: no captures{of} in {} yet; wrote an empty sheet at {}", work.display(), path.display());
        return 1;
    }
    println!("sheet: {} dump{} at {}", commas(n as u64), plural(n), as_uri(&sheet::resolve(&path)));
    0
}

fn cmd_review(a: ReviewArgs) -> i32 {
    let work = work_folder(a.work.as_deref());
    let listener = match std::net::TcpListener::bind(a.listen) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("review: {}: {e}", a.listen);
            return 1;
        }
    };
    println!("review: http://{}/ (view only, from {})", a.listen, work.display());
    let hosts = [&[a.listen.to_string()], a.host.as_slice()].concat();
    crate::review::serve(crate::review::Site::new(&work, &a.system, &hosts, a.by_game).with_board(a.board), &listener);
    1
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

/// --repo, else PICTURE_DISC_MASTERS: a checkout of masters (Deep-Cuts/masters).
fn masters_repo(arg: Option<&Path>) -> Option<PathBuf> {
    match arg {
        Some(a) => Some(expand(a)),
        None => std::env::var_os("PICTURE_DISC_MASTERS").filter(|v| !v.is_empty()).map(|v| expand(Path::new(&v))),
    }
}

fn cmd_publish(a: PublishArgs) -> i32 {
    let work = work_folder(a.work.as_deref());
    let repo = masters_repo(a.repo.as_deref());
    if let Some(r) = repo.as_ref().filter(|r| !r.is_dir()) {
        eprintln!("publish: {} isn't a folder", r.display());
        return 1;
    }
    let today = {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        publish::utc_day(secs)
    };
    let day = a.day.clone().filter(|d| !d.is_empty()).unwrap_or(today);
    let p = match publish::build(&work, repo.as_deref(), &a.system, a.own, a.out.as_deref(), &day) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("publish: {e}");
            return 1;
        }
    };
    let dumps = p.rows.iter().map(|t| (&t.system, &t.sha1)).collect::<std::collections::HashSet<_>>().len();
    let mut why: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for r in &p.refused {
        *why.entry(r[4].as_str()).or_default() += 1;
    }
    let changed = if p.own {
        format!("{} PNGs", commas(p.added.len() as u64))
    } else {
        format!("{} PNGs in, {} out, {} verdicts", commas(p.added.len() as u64), commas(p.removed.len() as u64), commas(p.verdicts as u64))
    };
    let refused = if why.is_empty() {
        String::new()
    } else {
        format!(
            "; refused {} ({})",
            why.iter().map(|(w, n)| format!("{n} {w}")).collect::<Vec<_>>().join(", "),
            work.join("refused.tsv").display()
        )
    };
    println!(
        "publish: {} takes of {} dumps in {} ({changed}){refused}",
        commas(p.rows.len() as u64),
        commas(dumps as u64),
        p.root.display()
    );
    if !p.read_withdrawn {
        eprintln!("publish: no takedown log read (name masters with --repo or PICTURE_DISC_MASTERS)");
    }
    if !p.own {
        println!("publish: look over `git -C {} status`, then commit and push masters", p.root.display());
    }
    0
}

fn cmd_takedown(a: TakedownArgs) -> i32 {
    if !a.check.is_empty() {
        let mut failed = false;
        for name in &a.check {
            let problems = match takedowns::read(name) {
                Ok(lines) => takedowns::check(&lines),
                Err(e) => vec![e],
            };
            for p in &problems {
                eprintln!("{}: {p}", name.display());
            }
            failed |= !problems.is_empty();
        }
        return i32::from(failed);
    }
    let (Some(game), Some(system), Some(r#ref)) = (a.game.as_deref(), a.system.as_deref(), a.r#ref.as_deref()) else {
        eprintln!("takedown: --game, --system and --ref go together (or --check FILE)");
        return 2;
    };
    if game.is_empty() || r#ref.is_empty() {
        eprintln!("takedown: --game, --system and --ref go together (or --check FILE)");
        return 2;
    }
    let dats = if a.dat.is_empty() {
        takedowns::fetch_dats(system, crate::lists::fetch).map_err(|e| e.to_string())
    } else {
        a.dat.iter().map(|d| std::fs::read(d).map_err(|e| format!("{}: {e}", d.display()))).collect()
    };
    let dats = match dats {
        Ok(d) => d,
        Err(e) => {
            eprintln!("takedown: can't read the DATs: {e}");
            return 1;
        }
    };
    let day = a.day.clone().filter(|d| !d.is_empty()).unwrap_or_else(publish::today);
    let (mut found, names) = takedowns::game_lines(&dats, system, game, r#ref, &day);
    if let Some(why) = a.why.as_deref().filter(|w| !w.is_empty()) {
        for t in &mut found {
            t.why = why.to_string();
        }
    }
    if found.is_empty() {
        let near = if names.is_empty() { String::new() } else { format!("; entries and titles near it: {}", names.join("; ")) };
        eprintln!("takedown: no {system} game titled {} has a dump to take down{near}", crate::json::py_repr(game));
        return 1;
    }
    let what = if systems::get(system).is_some_and(|s| !s.programs_dat.is_empty()) { "programs" } else { "sha1s" };
    eprintln!("takedown: {} {what} from {} entries: {}", found.len(), names.len(), names.join("; "));
    for t in found {
        println!("{}", t.line());
    }
    0
}

fn cmd_cores(c: CoresCmd) -> i32 {
    let folder = |out: Option<PathBuf>| out.map_or_else(|| cores_folder(None, &work_folder(None)), |o| expand(&o));
    match c {
        CoresCmd::Check { out } => cores::check(&folder(out)),
        CoresCmd::Adopt { name, file, licence, out, patches } => arcade::adopt(&name, &file, &licence, &folder(out), patches),
        CoresCmd::Build { names, out, build, jobs, no_cwsdpmi, skip, patches, unpatched, tests, untuned } => {
            let out = folder(out);
            let mut pins = cores::pins();
            if unpatched {
                pins.values_mut().for_each(|p| p.patches.clear());
            }
            if untuned {
                pins.values_mut().for_each(cores::Pin::untune);
            }
            let mut names = if names.is_empty() { cores::used() } else { names };
            names.retain(|n| !skip.contains(n));
            let unknown: Vec<&str> = names.iter().map(String::as_str).filter(|n| !pins.contains_key(*n) && *n != cores::CWSDPMI).collect();
            if !unknown.is_empty() {
                let pinned: Vec<String> = cores::pin_order().into_iter().map(|(n, _)| n).collect();
                eprintln!(
                    "picture-disc cores build: error: no pin for {}; pinned: {} (and {})",
                    unknown.join(", "),
                    pinned.join(", "),
                    cores::CWSDPMI
                );
                return 2;
            }
            let (root, temporary) = match build {
                Some(b) => (b, false),
                None => {
                    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
                    (std::env::temp_dir().join(format!("picture-disc-cores-{}-{stamp}", std::process::id())), true)
                }
            };
            let paths = cores::Paths {
                root,
                out,
                patches: patches.unwrap_or_else(|| PathBuf::from(cores::PATCHES)),
                tests: tests.unwrap_or_else(|| PathBuf::from(cores::TESTS)),
                jobs,
            };
            let mut result = Ok(());
            for name in names.iter().filter(|n| *n != cores::CWSDPMI) {
                result = cores::build(name, &pins[name], &paths).map(|_| ());
                if result.is_err() {
                    break;
                }
            }
            let wants_dpmi = names.iter().any(|n| n == cores::CWSDPMI) || (names.iter().any(|n| n == "dosbox_pure") && !no_cwsdpmi);
            if result.is_ok() && wants_dpmi {
                result = cores::fetch_cwsdpmi(&paths.out);
            }
            if temporary {
                let _ = std::fs::remove_dir_all(&paths.root);
            }
            match result {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            }
        }
    }
}

fn cmd_dev(d: Dev) -> i32 {
    match d {
        Dev::Timeline { core, rom, out, system, seconds, script, walk, timeline } => {
            let r = dev::timeline(&core, &rom, &out, system.as_deref(), seconds, script.as_deref(), walk, &timeline);
            println!("{}", crate::json::dumps(&r, None));
            i32::from(r["ok"] != true)
        }
        Dev::RecordFixtures { names, cores, out } => {
            let tests = Path::new("tests");
            if !tests.join("roms").is_dir() {
                eprintln!("dev record-fixtures: no tests/roms here; run it from the repo");
                return 2;
            }
            match dev::record_fixtures(tests, &cores_folder(cores.as_deref(), &work_folder(None)), &names, &out) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("dev record-fixtures: {e}");
                    1
                }
            }
        }
        Dev::Purity { files, cores, with, system, core, frames, fire, script, jobs } => {
            let script = match script.as_deref().map(run::read_script_file).transpose() {
                Ok(s) if fire => s.or(Some(purity::fire(frames))),
                Ok(s) => s,
                Err(e) => {
                    eprintln!("dev purity: {e}");
                    return 2;
                }
            };
            let core = match alternate(core.as_deref(), Some(&system)) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("dev purity: {e}");
                    return 2;
                }
            };
            let sys = systems::get(&system).expect("a system's name");
            let (a, b) = (core_path(&cores, sys, core.as_deref()), core_path(&with, sys, core.as_deref()));
            purity::purity([&a, &b], &files, Some(&system), frames, script.as_ref(), jobs)
        }
        Dev::Play { dir, file, system, cores, script, work } => {
            let script = match script.as_deref().map(run::read_script_file).transpose() {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("dev play: {e}");
                    return 2;
                }
            };
            let sys = systems::get(&system).expect("a system's name");
            let work = work_folder(work.as_deref());
            let core = core_path(&cores_folder(cores.as_deref(), &work), sys, None);
            dev::play_game(&dir, &file, sys, &core, script, crate::lists::program_list(&work, &system))
        }
        Dev::Intros { sha1s, list, work, cores, under, jobs } => {
            let mut only: std::collections::BTreeSet<String> = sha1s.into_iter().collect();
            match list.as_deref().map(std::fs::read_to_string).transpose() {
                Ok(t) => only.extend(t.unwrap_or_default().split_whitespace().map(String::from)),
                Err(e) => {
                    eprintln!("dev intros: {e}");
                    return 2;
                }
            }
            let work = work_folder(work.as_deref());
            let core = core_path(&cores_folder(cores.as_deref(), &work), systems::get("c64").expect("the C64"), None);
            let under = under.as_deref().and_then(|u| u.split_once('='));
            crate::intros::intros(&work, &core, &only, under, jobs, &mut std::io::stdout())
        }
        Dev::More { sha1s, system, list, work, out, cores, hashes, sets, under, seconds, want, jobs, reviewed } => {
            let mut only: std::collections::BTreeSet<String> = sha1s.into_iter().collect();
            match list.as_deref().map(std::fs::read_to_string).transpose() {
                Ok(t) => only.extend(t.unwrap_or_default().split_whitespace().map(String::from)),
                Err(e) => {
                    eprintln!("dev more: {e}");
                    return 2;
                }
            }
            let work = work_folder(work.as_deref());
            let cores = cores_folder(cores.as_deref(), &work);
            let opts = crate::more::Options {
                system,
                work,
                out: expand(&out),
                cores,
                hashes: hashes.map(|p| expand(&p)),
                sets: sets.map(|p| expand(&p)),
                under: under.as_deref().and_then(|u| u.split_once('=').map(|(a, b)| (a.to_string(), b.to_string()))),
                only,
                seconds,
                want,
                jobs,
                reviewed,
            };
            crate::more::more(&opts, &mut std::io::stdout())
        }
        Dev::Suggest { sha1s, system, list, work, out, merge, want, raw } => {
            let mut only: std::collections::BTreeSet<String> = sha1s.into_iter().collect();
            match list.as_deref().map(std::fs::read_to_string).transpose() {
                Ok(t) => only.extend(crate::suggest::parse_list(&t.unwrap_or_default(), &system)),
                Err(e) => {
                    eprintln!("dev suggest: {e}");
                    return 2;
                }
            }
            let work = work_folder(work.as_deref());
            let out = out.map(|p| expand(&p)).unwrap_or_else(|| work.join("suggestions.tsv"));
            let opts = crate::suggest::Options { work, system, only, out, merge, want, raw, day: crate::publish::today() };
            crate::suggest::suggest(&opts, &mut std::io::stdout())
        }
        Dev::Repeats { files, cores, system, core, frames, every, after, fire, scripts, jobs } => {
            let core = match alternate(core.as_deref(), Some(&system)) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("dev repeats: {e}");
                    return 2;
                }
            };
            let sys = systems::get(&system).expect("a system's name");
            let core = core_path(&cores_folder(cores.as_deref(), &work_folder(None)), sys, core.as_deref());
            let ask = purity::Ask { frames, out: PathBuf::new(), every, after, profile: false };
            let script = |rom: &Path| {
                let none = fire.then(|| purity::fire(frames));
                let Some(dir) = &scripts else { return Ok(none) };
                let sha1 = library::read(rom, Some(&system)).map_err(|e| e.detail)?.sha1;
                let file = dir.join(format!("{sha1}.json"));
                if file.is_file() {
                    run::read_script_file(&file).map(Some)
                } else {
                    Ok(none)
                }
            };
            repeats::repeats(&core, &files, Some(&system), &ask, &script, jobs)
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
        Cmd::Lists(ListsCmd::Update { system, work }) => cmd_lists(&system, work.as_deref()),
        Cmd::Lists(ListsCmd::Tosec { folder, system, work }) => cmd_tosec(&folder, &system, work.as_deref()),
        Cmd::Scan(a) => cmd_scan(a),
        Cmd::Batch(a) => cmd_batch(a),
        Cmd::Cost(a) => cmd_cost(a),
        Cmd::Merge(a) => cmd_merge(a),
        Cmd::Sheet(a) => cmd_sheet(a),
        Cmd::Review(a) => cmd_review(a),
        Cmd::Verdicts(VerdictsCmd::Import { file, screens, work }) => cmd_verdicts_import(&file, screens.as_deref(), work.as_deref()),
        Cmd::Verdicts(VerdictsCmd::Check { files, takes }) => cmd_verdicts_check(&files, takes),
        Cmd::Verdicts(VerdictsCmd::Replay { work }) => cmd_verdicts_replay(work.as_deref()),
        Cmd::Publish(a) => cmd_publish(a),
        Cmd::Takedown(a) => cmd_takedown(a),
        Cmd::Formulas(c) => formulas::formulas(c),
        Cmd::Search(a) => formulas::search_cmd(a),
        Cmd::Cores(c) => cmd_cores(c),
        Cmd::Arcade(c) => arcade::arcade(c),
        Cmd::Child => run::child_main(),
        Cmd::Dev(d) => cmd_dev(d),
    }
}
