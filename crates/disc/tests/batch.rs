//! Scanning a library folder and capturing it in batches, with made-up dumps and a fake
//! capture. The one test on a real core captures a homebrew test ROM and is
//! skipped when the cores aren't there.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use disc::batch::{self, Batch, Dump};
use disc::games::{self, Games};
use disc::library::{self, File};
use disc::lists::{self, Lists};
use disc::{run, systems};

mod fakecore;
mod support;

use support::{deflated, exe, sha, Tmp};

const DAY: f64 = 86400.0;

struct Set {
    tmp: Tmp,
    lib: PathBuf,
    work: PathBuf,
}

impl Set {
    fn new(name: &str) -> Set {
        let tmp = Tmp::new(&format!("batch-{name}"));
        let (lib, work) = (tmp.0.join("library"), tmp.0.join("work"));
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        Set { tmp, lib, work }
    }

    fn put(&self, name: &str, data: &[u8]) -> PathBuf {
        self.tmp.put(&format!("library/{name}"), data)
    }

    fn listed(&self, system: &str, list: &str, hashes: &[String]) {
        let path = lists::kept(&self.work, list, systems::get(system).unwrap().lists[0]);
        lists::write(&path, "test", &"0".repeat(40), hashes, lists::HEADER).unwrap();
    }

    fn scan(&self, system: Option<&str>) -> Vec<File> {
        library::scan(&self.lib, &self.work, system, |_| {}).unwrap()
    }

    fn plan_at(&self, now: f64) -> Vec<Dump> {
        batch::plan(&self.scan(None), &self.work, &mut Lists::new(&self.work), now).unwrap()
    }

    fn plan(&self) -> Vec<Dump> {
        self.plan_at(batch::now())
    }

    fn todo(&self) -> Vec<Dump> {
        batch::todo(&self.plan())
    }

    fn report(&self, sha1: &str) -> Value {
        batch::read_report(&self.work, "gb", sha1).unwrap()
    }

    fn states(&self) -> Vec<&'static str> {
        let mut s: Vec<_> = self.plan().iter().map(|d| d.state).collect();
        s.sort();
        s
    }
}

fn name(path: &str) -> String {
    path.rsplit('/').next().unwrap().to_string()
}

/// A file's bytes written over, its size the same; its time too, unless `later`.
fn rewrite(p: &Path, data: &[u8], later: bool) {
    let was = std::fs::metadata(p).unwrap();
    assert_eq!(was.len(), data.len() as u64);
    std::fs::write(p, data).unwrap();
    let at = was.modified().unwrap() + Duration::from_secs(later.into());
    std::fs::OpenOptions::new().write(true).open(p).unwrap().set_modified(at).unwrap();
}

// -- scan ------------------------------------------------------------------------------------

#[test]
fn test_hashes_each_file_once() {
    let s = Set::new("once");
    let a = s.put("a.gb", b"game a");
    let nes = [b"NES\x1a", &[0u8; 12][..], b"game b"].concat();
    s.put("sub/b.nes", &nes);
    s.put(".hidden/c.gb", b"game c");
    s.put("notes.txt", b"not a game");
    let found = s.scan(None);
    let got: Vec<_> = found.iter().map(|f| (f.system.as_deref().unwrap(), f.sha1.clone().unwrap())).collect();
    assert_eq!(got, [("gb", sha(b"game a")), ("nes", sha(&nes))]);
    assert_eq!(found[1].headerless, Some(sha(b"game b")));
    assert_eq!(found[0].headerless, None);
    // A file not changed is not read again (it says what it said, its bytes another game's); one
    // whose time changed is.
    rewrite(&a, b"game z", false);
    assert_eq!(s.scan(None)[0].sha1, Some(sha(b"game a")));
    rewrite(&a, b"game z", true);
    assert_eq!(s.scan(None)[0].sha1, Some(sha(b"game z")));
    let lines = std::fs::read_to_string(s.work.join("hashes.jsonl")).unwrap();
    assert_eq!(lines.lines().count(), 2, "one line a file once a scan is done");
    let at = std::fs::canonicalize(&a).unwrap().to_string_lossy().into_owned();
    assert_eq!(library::Hashes::new(&s.work).sha1(&sha(b"game z")), [at]);
}

#[test]
fn test_a_line_cut_short_is_read_again() {
    let s = Set::new("cut");
    s.put("a.gb", b"game a");
    s.scan(None);
    let h = s.work.join("hashes.jsonl");
    let text = std::fs::read_to_string(&h).unwrap();
    std::fs::write(&h, &text[..text.len() - 20]).unwrap();
    assert!(library::Hashes::new(&s.work).files().is_empty());
    assert_eq!(s.scan(None)[0].sha1, Some(sha(b"game a")));
    assert_eq!(std::fs::read_to_string(&h).unwrap(), text);
}

#[test]
fn test_zips_and_systems() {
    let s = Set::new("zips");
    let one = s.put("one.zip", &deflated(&[("readme.txt", b"hi"), ("Game.gb", b"zipped game")]));
    s.put("nes.zip", &deflated(&[("Game.nes", b"a nes game")]));
    s.put("two.zip", &deflated(&[("a.gb", b"a"), ("b.gb", b"b")]));
    s.scan(Some("gb"));
    s.tmp.sparse("library/big.gb", b"x", library::READ_LIMIT + 1);
    let size = std::fs::metadata(&one).unwrap().len() as usize;
    rewrite(&one, &vec![0; size], false); // read before: not again
    let found = s.scan(Some("gb"));
    let names: Vec<String> = found.iter().map(|f| name(&f.path)).collect();
    assert_eq!(names, ["big.gb", "one.zip", "two.zip"], "a zip with no gb game is left out");
    assert_eq!((found[1].sha1.clone(), found[1].bytes), (Some(sha(b"zipped game")), 11));
    assert!(found[2].error.as_deref().unwrap().contains("not one"));
    assert!(found[0].error.as_deref().unwrap().contains("MB"));
    // any system: the NES zip too
    assert!(s.scan(None).iter().any(|f| f.system.as_deref() == Some("nes")));
}

// -- a fake capture ----------------------------------------------------------------------------

fn report(sha1: &str, system: &str, cpu: f64) -> Value {
    json!({"ok": true, "system": system, "sha1": sha1, "recipe": {"runner": run::RUNNER}, "recipe_id": "0".repeat(12),
           "picks": {}, "takes": [{"kind": "title", "frame": 60, "take": "a".repeat(16)}], "rejects": [],
           "cpu": {"total": cpu}, "wall": cpu, "peak_mb": 50.0})
}

fn crashed(sha1: &str, cpu: f64) -> Value {
    json!({"ok": false, "system": "gb", "sha1": sha1, "error": "crashed", "detail": "child ended by SIGSEGV", "wall": cpu})
}

#[derive(Clone, Debug, PartialEq)]
struct Call {
    rom: String,
    system: String,
    seconds: f64,
    script: Option<run::Script>,
    walk: bool,
    core: String,
    programs: Option<PathBuf>,
}

/// A line of runs.tsv, by column.
type Row = Vec<(&'static str, String)>;

/// Run these dumps with a capture that writes a PNG-named file and reports what `make` says
/// of the file's name and sha1 (or a capture that worked), and what it was asked.
fn run_with(
    s: &Set,
    dumps: Vec<Dump>,
    set: impl FnOnce(&mut Batch),
    make: &(dyn Fn(&str, &str) -> Option<Value> + Sync),
    halts: Option<&str>,
) -> (Vec<Call>, Vec<Row>, bool) {
    let calls = Mutex::new(Vec::new());
    let halt: Mutex<Option<std::sync::mpsc::Sender<()>>> = Mutex::new(None);
    let quiet = |_: String| {};
    let capture = |core: &Path,
                   rom: &Path,
                   out: &Path,
                   system: Option<&str>,
                   seconds: f64,
                   _at: &[i64],
                   script: Option<&run::Script>,
                   walk: bool,
                   programs: Option<&Path>,
                   _screens: Option<&Path>,
                   started: run::Started| {
        let file = name(&rom.to_string_lossy());
        calls.lock().unwrap().push(Call {
            rom: file.clone(),
            system: system.unwrap().into(),
            seconds,
            script: script.cloned(),
            walk,
            core: name(&core.to_string_lossy()),
            programs: programs.map(Path::to_path_buf),
        });
        std::fs::create_dir_all(out).unwrap();
        std::fs::write(out.join(format!("{}.png", "a".repeat(16))), b"png").unwrap();
        if halts == Some(file.as_str()) {
            // A Ctrl-C while this dump's child runs: the child, a process of its own session, dies.
            let mut c = Command::new("sleep");
            c.arg("60");
            retro::sys::own_session(&mut c);
            let mut child = c.spawn().unwrap();
            started.unwrap()(child.id() as i32);
            halt.lock().unwrap().take().unwrap().send(()).unwrap();
            let ended = child.wait().unwrap();
            assert_eq!(std::os::unix::process::ExitStatusExt::signal(&ended), Some(9), "the running child is killed");
        }
        let sha1 = library::read(rom, system).unwrap().sha1;
        make(&file, &sha1).unwrap_or_else(|| report(&sha1, system.unwrap(), 0.01))
    };
    let cores = s.work.join("cores");
    let mut b = Batch::new(&s.work, &cores, 1, 0.0, None, None, &quiet);
    b.capture = &capture;
    set(&mut b);
    let (tx, rx) = std::sync::mpsc::channel();
    *halt.lock().unwrap() = Some(tx);
    let rows = std::thread::scope(|scope| {
        if halts.is_some() {
            let b = &b;
            scope.spawn(move || rx.recv().map(|()| b.halt()));
        }
        b.run(dumps)
    });
    let stopped = b.stopped.load(std::sync::atomic::Ordering::SeqCst);
    (calls.into_inner().unwrap(), rows, stopped)
}

fn captured(s: &Set, dumps: Vec<Dump>) -> (Vec<Call>, Vec<Row>) {
    let (calls, rows, _) = run_with(s, dumps, |_| {}, &|_, _| None, None);
    (calls, rows)
}

fn cells(rows: &[Row], key: &str) -> Vec<String> {
    rows.iter().map(|r| r.iter().find(|(k, _)| *k == key).unwrap().1.clone()).collect()
}

// -- batch --------------------------------------------------------------------------------------

#[test]
fn test_captures_whats_missing_listed_first() {
    let s = Set::new("missing");
    s.put("b.gb", b"game b");
    s.put("a.gb", b"game a");
    s.put("copy/a.gb", b"game a");
    s.listed("gb", "no-intro", &[sha(b"game b")]);
    assert_eq!(s.plan().len(), 2, "a copy is one dump");
    let todo = s.todo();
    let got: Vec<_> = todo.iter().map(|d| (name(&d.path), d.list)).collect();
    assert_eq!(got, [("b.gb".to_string(), Some("no-intro")), ("a.gb".to_string(), None)]);
    let (calls, rows) = captured(&s, todo);
    assert_eq!(cells(&rows, "result"), ["ok", "ok"]);
    assert_eq!((calls[0].seconds, calls[0].core.as_str()), (75.0, "gambatte_libretro.so"));
    assert_eq!(s.report(&sha(b"game b"))["list"], "no-intro");
    assert_eq!(s.states(), ["captured", "captured"]);
    let runs = batch::read_runs(&s.work);
    assert_eq!(cells(&runs, "sha1"), [sha(b"game b"), sha(b"game a")]);
    assert!(cells(&runs, "wrote").iter().all(|w| w.parse::<u64>().unwrap() > 0));
    assert!(s.todo().is_empty(), "a second batch has nothing to do");
}

#[test]
fn test_a_dos_capture_gets_the_dos_dat_list() {
    // A DOS capture is handed the kept DOS.dat list, to choose among several programs
    // (dos::choose); a capture of another system isn't, nor one with no list kept.
    let s = Set::new("dos-dat");
    s.put("game.zip", &deflated(&[("GAME.EXE", &exe())]));
    s.put("a.gb", b"game a");
    let (calls, _) = captured(&s, s.todo());
    assert_eq!(calls.iter().map(|c| c.programs.clone()).collect::<Vec<_>>(), [None, None]);
    let kept = lists::kept(&s.work, lists::PROGRAMS, "DOS");
    lists::write(&kept, "DOS.dat", &"0".repeat(40), &["00000000:1".into()], lists::PROGRAM_HEADER).unwrap();
    std::fs::remove_dir_all(s.work.join("takes")).unwrap();
    let (calls, _) = captured(&s, s.todo());
    let mut got: Vec<_> = calls.into_iter().map(|c| (c.system, c.programs)).collect();
    got.sort();
    assert_eq!(got, [("dos".to_string(), Some(kept)), ("gb".to_string(), None)]);
}

#[test]
fn test_a_games_sides_are_captured_as_one() {
    let s = Set::new("sides");
    s.put("Viz/Viz (Side 1).d64", b"side one");
    s.put("Viz/Viz (Side 2).d64", b"side two");
    s.put("Other (Side 2).d64", b"alone");
    let dumps = s.plan();
    let of = |n: &str| dumps.iter().find(|d| name(&d.path) == n).unwrap();
    let first = of(&format!("{}.m3u", sha(b"side one")));
    assert_eq!((first.sha1.clone(), first.state), (sha(b"side one"), "missing"));
    assert_eq!(Path::new(&first.path).parent().unwrap(), s.work.join("sets/c64"));
    let disks = library::read(Path::new(&first.path), None).unwrap().disks.unwrap();
    assert_eq!(disks.iter().map(|d| d.data.clone()).collect::<Vec<_>>(), [b"side one", b"side two"]);
    assert_eq!(of("Viz (Side 2).d64").state, "side");
    assert_eq!(of("Other (Side 2).d64").state, "missing"); // no side 1: captured alone
    let todo: Vec<String> = batch::todo(&dumps).iter().map(|d| d.path.rsplit('.').next().unwrap().to_string()).collect();
    assert_eq!(todo, ["d64", "m3u"]);
}

#[test]
fn a_tapes_sides_are_captured_alone() {
    // Fuse loads one file: 623 of the library's games on two sides failed as playlists.
    let s = Set::new("tape-sides");
    s.put("Rex/Rex (Side 1).tzx", b"ZXTape!\x1a\x01\x14one");
    s.put("Rex/Rex (Side 2).tzx", b"ZXTape!\x1a\x01\x14two");
    let dumps = s.plan();
    let got: Vec<_> = dumps.iter().map(|d| (d.system.as_str(), name(&d.path), d.state)).collect();
    assert_eq!(got, [("zx", "Rex (Side 1).tzx".into(), "missing"), ("zx", "Rex (Side 2).tzx".into(), "missing")]);
}

#[test]
fn test_a_failure_waits_a_week_then_a_month() {
    let s = Set::new("waits");
    s.put("a.gb", b"game a");
    let fails = |d: Vec<Dump>| run_with(&s, d, |_| {}, &|_, sha1| Some(crashed(sha1, 0.01)), None);
    fails(s.todo());
    let d = &s.plan()[0];
    assert_eq!((d.state, d.tries), ("waiting", 1));
    let now = batch::now();
    assert!((d.due - (now + 7.0 * DAY)).abs() < 60.0);
    let again = s.plan_at(now + 8.0 * DAY);
    assert_eq!(again[0].state, "retry");
    fails(again);
    let d = &s.plan_at(now + 8.0 * DAY)[0];
    assert_eq!((d.state, d.tries), ("waiting", 2));
    assert_eq!(s.plan_at(now + 29.0 * DAY)[0].state, "waiting");
    assert_eq!(s.plan_at(now + 31.0 * DAY)[0].state, "retry");
    assert_eq!(cells(&batch::read_runs(&s.work), "tries"), ["1", "2"]);
}

#[test]
fn test_what_counts_as_captured() {
    let s = Set::new("counts");
    s.put("a.gb", b"game a");
    let sha1 = sha(b"game a");
    let path = batch::report_path(&s.work, "gb", &sha1);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let state = |text: &str| {
        std::fs::write(&path, text).unwrap();
        s.plan()[0].state
    };
    assert_eq!(state(&report(&sha1, "gb", 0.01).to_string()), "captured");
    let mut old = report(&sha1, "gb", 0.01);
    old["recipe"]["runner"] = (run::RUNNER - 1).into();
    assert_eq!(state(&old.to_string()), "missing", "captured by an older runner");
    assert_eq!(state(r#"{"ok": false, "error": "no core"}"#), "missing", "not the dump's fault");
    assert_eq!(state("{half a rep"), "missing");
    state(&report(&sha1, "gb", 0.01).to_string());
    let script = batch::script_path(&s.work, "gb", &sha1);
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, r#"{"inputs": [[100, "start", 6]]}"#).unwrap();
    let before = SystemTime::now() - Duration::from_secs(60);
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(before).unwrap();
    let dumps = s.plan();
    assert_eq!(dumps[0].state, "missing", "a script newer than the capture");
    let (calls, _) = captured(&s, dumps);
    assert_eq!(calls[0].script.as_ref().unwrap().inputs, [(100, "start".to_string(), 6)]);
    assert!(!calls[0].walk);
    assert_eq!(s.plan()[0].state, "captured");
}

#[test]
fn test_computers_walk_for_their_length() {
    let s = Set::new("walks");
    s.put("game.prg", b"\x01\x08 a c64 game");
    let (calls, _) = captured(&s, s.todo());
    assert_eq!((calls[0].walk, calls[0].seconds), (true, 120.0));
    let (calls, _, _) = run_with(&s, s.plan(), |b| b.seconds = Some(30.0), &|_, _| None, None);
    assert_eq!(calls[0].seconds, 30.0);
}

// -- by game -----------------------------------------------------------------------------------

/// A report of these kinds of take, as a capture gives it.
fn takes(sha1: &str, system: &str, kinds: &[&str]) -> Value {
    let mut r = report(sha1, system, 0.01);
    r["takes"] = kinds.iter().map(|k| json!({"kind": k, "take": if *k == "title" { "a" } else { "b" }.repeat(16), "frame": 1})).collect();
    r
}

/// Play the set by game, `make` the report of each file by its name: the files of each round.
fn rounds(s: &Set, dumps: &mut [Dump], make: &(dyn Fn(&str, &str) -> Value + Sync)) -> Result<Vec<Vec<String>>, String> {
    let mut g = Games::new(&s.scan(None), dumps, &s.lib, &s.work, batch::now())?;
    let mut out = Vec::new();
    loop {
        let next = g.next(dumps);
        if next.is_empty() {
            return Ok(out);
        }
        let (calls, _, _) = run_with(s, next.clone(), |_| {}, &|file, sha1| Some(make(file, sha1)), None);
        assert_eq!(calls.len(), next.len());
        out.push(next.iter().map(|d| name(&d.path)).collect());
        g.captured(&next, dumps, &s.work, batch::now());
    }
}

fn list(s: &Set, system: &str, rows: &[(&str, &str, &[&[u8]])]) {
    let path = games::list_path(&s.work, system);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let line = |(kind, game, files): &(&str, &str, &[&[u8]])| {
        let sha1s: Vec<String> = files.iter().map(|f| sha(f)).collect();
        format!("{kind}\t{game}\t{}\ta name\n", sha1s.join(","))
    };
    std::fs::write(path, "# a header\n".to_string() + &rows.iter().map(line).collect::<String>()).unwrap();
}

#[test]
fn a_games_next_copy_is_played_only_while_a_picture_is_missing() {
    let s = Set::new("by-game");
    for f in ["hop", "hop-2", "hop-3", "moth", "moth-2", "wasp", "wasp-2", "tool", "unknown"] {
        s.put(&format!("{f}.prg"), f.as_bytes());
    }
    list(
        &s,
        "c64",
        &[
            ("game", "hop", &[b"hop-2"]),
            ("game", "hop", &[b"hop"]),
            ("game", "hop", &[b"hop-3"]),
            ("game", "moth", &[b"moth"]),
            ("game", "moth", &[b"moth-2"]),
            ("game", "wasp", &[b"not in the library"]),
            ("game", "wasp", &[b"wasp"]),
            ("game", "wasp", &[b"wasp-2"]),
            ("other", "hop", &[b"unknown"]),
        ],
    );
    let make = |file: &str, sha1: &str| match file {
        "hop-2.prg" | "wasp-2.prg" => takes(sha1, "c64", &["title"]),
        "wasp.prg" => crashed(sha1, 0.01),
        _ => takes(sha1, "c64", &["title", "snap"]),
    };
    let mut dumps = s.plan();
    let played = rounds(&s, &mut dumps, &make).unwrap();
    // The first copies, then the next of the games left short, then the files nothing names.
    assert_eq!(played, [vec!["hop-2.prg", "moth.prg", "wasp.prg"], vec!["hop.prg", "wasp-2.prg"], vec!["unknown.prg"]]);
    // A title marked bad is no title: the next batch plays that game's next copy, and only that.
    let mark = format!("{}\nc64\t{}\ttitle\t{}\tbad\twrong\t\t2026-12-18\n", disc::verdicts::HEADER, sha(b"moth"), "a".repeat(16));
    // Unless a person made another of its pictures the title.
    let moved = format!("{mark}c64\t{}\ttitle\t{}\tbest\t\t\t2026-12-18\n", sha(b"moth"), "b".repeat(16));
    std::fs::write(s.work.join("verdicts.tsv"), moved).unwrap();
    assert_eq!(rounds(&s, &mut s.plan(), &make).unwrap(), Vec::<Vec<&str>>::new());
    // Or said the picture kept as gameplay only stands in for it.
    let more = format!("{}\nc64\t{}\tsnap\t{}\tbest\t\tmore\t2026-12-18\n", disc::verdicts::HEADER, sha(b"moth"), "b".repeat(16));
    std::fs::write(s.work.join("verdicts.tsv"), more).unwrap();
    let mut dumps = s.plan();
    let next = Games::new(&s.scan(None), &mut dumps, &s.lib, &s.work, batch::now()).unwrap().next(&dumps);
    assert_eq!(next.iter().map(|d| Path::new(&d.path).file_name().unwrap()).collect::<Vec<_>>(), ["moth-2.prg"]);
    std::fs::write(s.work.join("verdicts.tsv"), mark).unwrap();
    assert_eq!(rounds(&s, &mut s.plan(), &make).unwrap(), [vec!["moth-2.prg"]]);
    std::fs::remove_file(s.work.join("verdicts.tsv")).unwrap();
    // A later batch plays nothing again: not a second copy of a whole game, nor the tool.
    let mut dumps = s.plan();
    let mut g = Games::new(&s.scan(None), &mut dumps, &s.lib, &s.work, batch::now()).unwrap();
    assert_eq!(g.next(&dumps), []);
    assert_eq!(
        g.summary(&dumps),
        ["c64 by game: 3 games, 2 with a title and gameplay, 0 with a copy left to play; 1 other files, 0 left to play"]
    );
    g.captured(&[], &mut dumps, &s.work, batch::now());
}

#[test]
fn a_sheet_by_game_shows_a_games_best_copy() {
    let s = Set::new("sheet-by-game");
    list(
        &s,
        "c64",
        &[
            ("game", "b", &[b"b title"]),
            ("game", "b", &[b"b whole"]),
            ("game", "a", &[b"a play"]),
            ("game", "a", &[b"a title"]),
            ("game", "a", &[b"a title too"]),
            ("other", "z", &[b"z"]),
            ("other", "z", &[b"z 2"]),
        ],
    );
    let of = |f: &str, kinds: &[&str]| takes(&sha(f.as_bytes()), "c64", kinds);
    let mut reports = vec![
        of("a title", &["title"]),
        of("a title too", &["title"]),
        of("a play", &["snap"]),
        of("b title", &["title"]),
        of("b whole", &["title", "snap"]),
        of("z", &[]),
        of("z 2", &[]),
        of("a tool", &["title"]),
    ];
    reports.push(takes(&sha(b"pad"), "gb", &["title"]));
    let shown = games::one_a_game(reports, &s.work).unwrap();
    let got: Vec<&str> = shown.iter().map(|r| r["sha1"].as_str().unwrap()).collect();
    let want = ["b whole", "a play", "a title", "z", "z 2", "pad"].map(|f| sha(f.as_bytes()));
    assert_eq!(got, want);
    assert_eq!(shown[0]["name"], "a name");
}

#[test]
fn a_listed_games_later_disks_go_in_its_playlist() {
    let s = Set::new("by-game-disks");
    s.put("a.d64", b"one");
    s.put("b.d64", b"two");
    s.put("c.prg", b"three");
    // Named as two sides of one game, which the list says they aren't.
    s.put("Viz (Side 1).d64", b"viz");
    s.put("Viz (Side 2).d64", b"other viz");
    list(&s, "c64", &[("game", "x", &[b"one", b"two", b"three"]), ("game", "viz", &[b"viz"]), ("game", "viz 2", &[b"other viz"])]);
    let mut dumps = s.plan();
    let g = Games::new(&s.scan(None), &mut dumps, &s.lib, &s.work, batch::now()).unwrap();
    let next = g.next(&dumps);
    assert_eq!(
        next.iter().map(|d| name(&d.path)).collect::<Vec<_>>(),
        [format!("{}.m3u", sha(b"one")), "Viz (Side 1).d64".into(), "Viz (Side 2).d64".into()]
    );
    let disks = library::read(Path::new(&next[0].path), None).unwrap().disks.unwrap();
    assert_eq!(disks.iter().map(|d| d.data.clone()).collect::<Vec<_>>(), [b"one", b"two"], "a program isn't a disk");
}

#[test]
fn without_a_list_a_folder_is_a_game() {
    let s = Set::new("by-folder");
    s.put("Rex/Rex (Side 2).tzx", b"ZXTape!\x1a\x01\x14two");
    s.put("Rex/Rex (Side A).tzx", b"ZXTape!\x1a\x01\x14one");
    s.put("Rex/more/Rex copy.tzx", b"ZXTape!\x1a\x01\x14copy");
    s.put("Alone.tzx", b"ZXTape!\x1a\x01\x14alone");
    let mut dumps = s.plan();
    let played = rounds(&s, &mut dumps, &|_, sha1| takes(sha1, "zx", &["title"])).unwrap();
    assert_eq!(played, [vec!["Alone.tzx", "Rex (Side A).tzx"], vec!["Rex copy.tzx"], vec!["Rex (Side 2).tzx"]]);
}

#[test]
fn a_games_list_that_doesnt_read_says_where() {
    let sha1 = "0".repeat(40);
    for (text, why) in [
        ("game\tx\tab\tname", "line 1: not a sha1".to_string()),
        (&format!("# h\ntool\tx\t{sha1}\tname"), "line 2: the kind is neither game nor other".into()),
        (&format!("game\tx\t{sha1}"), "line 1: not kind, game, sha1s, name".into()),
    ] {
        assert_eq!(games::read(text), Err(why));
    }
}

#[test]
fn test_a_file_changed_under_it() {
    let s = Set::new("changed");
    s.put("a.gb", b"game a");
    run_with(&s, s.plan(), |_| {}, &|_, _| Some(report(&sha(b"something else"), "gb", 0.01)), None);
    let sha1 = sha(b"game a");
    assert_eq!(s.report(&sha1)["error"], "changed");
    assert!(!s.work.join("frames/gb").join(&sha1).exists());
}

#[test]
fn test_a_stop_throws_away_what_was_running() {
    let s = Set::new("stop");
    for n in 0..4 {
        s.put(&format!("{n}.gb"), format!("game {n}").as_bytes());
    }
    let (calls, rows, stopped) = run_with(&s, s.todo(), |_| {}, &|_, _| None, Some("1.gb"));
    assert!(stopped);
    assert_eq!(rows.len(), 1);
    assert_eq!(calls.iter().map(|c| c.rom.as_str()).collect::<Vec<_>>(), ["0.gb", "1.gb"], "nothing starts after a stop");
    assert_eq!(s.states(), ["captured", "missing", "missing", "missing"]);
    assert!(!s.work.join("frames/gb").join(sha(b"game 1")).exists());
    assert_eq!(batch::read_runs(&s.work).len(), 1);
}

/// `picture-disc` with these arguments and this work folder.
fn command(s: &Set, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_picture-disc"));
    c.args(args).arg("--work").arg(&s.work).env_remove("PICTURE_DISC_CORES");
    c
}

#[test]
fn test_sigterm_stops_it() {
    // The real command, its dumps 0.3 s each to load (fakecore/core.c): SIGTERM while one
    // runs ends it with nothing half done.
    let s = Set::new("sigterm");
    for n in 0..30 {
        s.put(&format!("{n:02}.gb"), format!("slow {n}").as_bytes());
    }
    let cores = s.tmp.0.join("cores");
    fakecore::build(&cores, "gambatte");
    let lib = s.lib.to_string_lossy().into_owned();
    let args = ["batch", &lib, "--cores", cores.to_str().unwrap(), "--jobs", "1", "--pace", "0", "--seconds", "1"];
    let mut child = command(&s, &args).stderr(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn().unwrap();
    let begun = Instant::now();
    while !s.work.join("frames/gb").exists() && batch::read_runs(&s.work).is_empty() {
        assert!(begun.elapsed() < Duration::from_secs(60), "no capture began");
        std::thread::sleep(Duration::from_millis(5));
    }
    retro::sys::kill(child.id() as i32, 15);
    let ended = child.wait().unwrap();
    assert_eq!(ended.code(), Some(130), "{ended}");
    let runs = batch::read_runs(&s.work).len();
    assert!(runs < 30, "{runs} captured after a stop");
    let reports = s.states().iter().filter(|x| **x != "missing").count();
    assert_eq!(reports, runs, "a report for each run that finished and no other");
    let left = std::fs::read_dir(s.work.join("frames/gb")).map_or(0, |d| d.count());
    assert!(left <= runs, "frames of a capture that was stopped");
}

#[test]
fn test_paced_by_cpu() {
    let s = Set::new("pace");
    s.put("0.gb", b"game 0");
    s.put("1.gb", b"game 1");
    let cpu = |file: &str, sha1: &str| Some(report(sha1, "gb", if file == "0.gb" { 0.8 } else { 1.2 }));
    let begun = Instant::now();
    run_with(&s, s.todo(), |b| b.pace = 0.5, &cpu, None);
    let took = begun.elapsed().as_secs_f64();
    assert!((1.0..3.0).contains(&took), "waited {took:.2} s after captures of 0.8 and 1.2 s at half pace");
}

#[test]
fn test_cost() {
    let at = "2026-12-17T00:00:00";
    let mut rows: Vec<_> = [1.0, 2.0, 3.0].iter().map(|c| batch::runs_row(&report(&"a".repeat(40), "gb", *c), 0, 1000, 2000, at)).collect();
    rows.push(batch::runs_row(&crashed(&"b".repeat(40), 4.0), 1, 1000, 500, at));
    let text = batch::cost(&rows).join("\n");
    for want in ["gb: 4 attempts, 1 dump captured, 1 failed", "median 2.0 s", "in all 10.0 s of CPU", "failures: 1 crashed"] {
        assert!(text.contains(want), "{want}: {text}");
    }
}

// -- the commands -----------------------------------------------------------------------------------

#[test]
fn test_scan_and_batch_say_what_they_do() {
    let s = Set::new("commands");
    s.put("a.gb", b"game a");
    s.put("a copy.gb", b"game a");
    let lib = s.lib.to_string_lossy().into_owned();
    let say = |args: &[&str]| {
        let o = command(&s, args).output().unwrap();
        (o.status.code().unwrap(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
    };
    let (code, out, _) = say(&["scan", &lib]);
    assert_eq!(code, 0);
    assert!(out.contains("gb: 2 files, 1 dump (1 is a copy)"), "{out}");
    assert!(out.contains("no lists read for gb yet"), "{out}");
    s.listed("gb", "tosec", &[sha(b"game a")]);
    let (_, out, _) = say(&["scan", &lib, "--each"]);
    assert_eq!(out.split('\t').take(4).collect::<Vec<_>>(), ["missing", "gb", &sha(b"game a"), "tosec"]);
    let none = s.work.join("none");
    let (code, out, err) = say(&["batch", &lib, "--cores", none.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(err.contains("no gambatte_libretro.so"), "{err}");
    assert!(out.contains("listed 1 (tosec 1), unlisted 0"), "{out}");
}

#[test]
fn test_the_test_roms() {
    // Libbet through a batch, with the real core: the same takes as a capture of it alone.
    let cores = disc::cli::cores_folder(None, &disc::cli::work_folder(None));
    if !cores.join("gambatte_libretro.so").is_file() {
        return eprintln!("skipped: no gambatte_libretro.so in {}", cores.display());
    }
    run::children_run(Path::new(env!("CARGO_BIN_EXE_picture-disc")));
    let s = Set::new("libbet");
    let rom = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/roms/libbet/libbet.gb")).unwrap();
    s.put("libbet.gb", &rom);
    s.put("libbet again.gb", &rom);
    let quiet = |_: String| {};
    let rows = Batch::new(&s.work, &cores, 2, 0.0, None, None, &quiet).run(s.todo());
    assert_eq!(cells(&rows, "result"), ["ok"]);
    let saved = s.report(&sha(&rom));
    let takes: Vec<&str> = saved["takes"].as_array().unwrap().iter().map(|t| t["take"].as_str().unwrap()).collect();
    assert_eq!(takes[0], "fa741a1d6fa17351");
    assert!(takes.contains(&"d1137061b7b6a731"));
    for t in takes {
        assert!(s.work.join("frames/gb").join(sha(&rom)).join(format!("{t}.png")).is_file());
    }
}

#[test]
fn test_the_systems_that_offer_it_run_it() {
    // --core names a core a system runs as an alternate: the C64's fast vice_x64. Other
    // systems keep their own.
    let quiet = |_: String| {};
    let of = |core: Option<&str>, system| {
        Batch::new(Path::new("/w"), Path::new("/cores"), 1, 1.0, None, core.map(String::from), &quiet).core(system)
    };
    assert_eq!(of(Some("vice_x64"), "c64"), Path::new("/cores/vice_x64_libretro.so"));
    assert_eq!(of(Some("vice_x64"), "nes"), Path::new("/cores/fceumm_libretro.so"));
    assert_eq!(of(None, "c64"), Path::new("/cores/vice_x64sc_libretro.so"));
}

#[test]
fn test_a_core_no_system_offers_is_refused() {
    use disc::cli::alternate;
    assert_eq!(alternate(Some("vice_x64"), Some("c64")), Ok(Some("vice_x64".into())));
    assert_eq!(alternate(Some("vice_x64"), None), Ok(Some("vice_x64".into())));
    assert_eq!(alternate(None, Some("nes")), Ok(None));
    assert!(alternate(Some("vice_x64"), Some("nes")).is_err());
    assert!(alternate(Some("vice_x128"), None).is_err());
}
