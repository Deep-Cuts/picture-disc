//! The child process and its limits, a capture up to the point a core would load, scripts,
//! the save-state check and a recipe run again. The only
//! core loaded is the made-up one of fakecore/core.c.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use disc::pick::Machine;
use disc::run::{self, Job, Script};

mod fakecore;
mod fakegame;
mod support;

use fakegame::{Game, Scene};
use support::{deflated, exe, Tmp};

// -- supervise ------------------------------------------------------------------------------

/// A child that loads the made-up core with a game of this one word.
struct Child {
    _dir: Tmp,
    job: Job,
}

fn child(word: &str) -> Child {
    run::children_run(Path::new(env!("CARGO_BIN_EXE_picture-disc")));
    let dir = Tmp::new(&format!("child-{word}"));
    let job = Job {
        core: fakecore::build(&dir.0, "gambatte"),
        rom: dir.put("game.gb", format!("{word}\0").as_bytes()),
        out: dir.0.join("out"),
        system: Some("gb".into()),
        seconds: 3.0,
        at: vec![60],
        script: None,
        memory_mb: 256,
        cpu_seconds: 2,
        programs: None,
        parent: Some(std::process::id() as i32),
        timeline: None,
        screens: None,
        walk: false,
        purity: None,
        title: None,
        play: None,
        more: None,
        advance: None,
    };
    Child { _dir: dir, job }
}

fn ended(r: &Value) -> (bool, &str) {
    (r["ok"].as_bool().expect("ok"), r["error"].as_str().unwrap_or(""))
}

#[test]
fn test_limits_take_in_the_child() {
    let c = child("limits");
    let r = run::supervise(&c.job, 30.0, None);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["limits"], json!({"sched": "idle", "nice": 19, "memory_mb": 256, "cpu_seconds": 2}));
    // What the core itself reads of the process it runs in.
    let version = r["core"]["version"].as_str().unwrap();
    let says: Vec<&str> = version.split('|').collect();
    let memory = 256u64 << 20;
    assert_eq!(says[1..], ["19", "1", &format!("{memory},{memory}"), "2,7", "0,0"]);
    // It ran in a fresh temporary folder, which is gone now.
    assert!(says[0].contains("picture-disc-"), "{version}");
    assert!(!Path::new(says[0]).exists());
}

#[test]
fn test_a_crash_costs_one_dump() {
    let r = run::supervise(&child("crash").job, 30.0, None);
    assert_eq!(ended(&r), (false, "crashed"), "{r}");
    assert!(r["detail"].as_str().unwrap().contains("SIGSEGV"), "{r}");
}

#[test]
fn test_cpu_limit() {
    let r = run::supervise(&child("spin").job, 30.0, None);
    assert_eq!(ended(&r), (false, "cpu limit"), "{r}");
}

#[test]
fn test_memory_limit() {
    // The core asks for 512 MB and aborts when refused: refused under 256 MB, not under 1 GB.
    let mut c = child("eat");
    let r = run::supervise(&c.job, 30.0, None);
    assert_eq!(ended(&r), (false, "crashed"), "{r}");
    assert!(r["detail"].as_str().unwrap().contains("SIGABRT"), "{r}");
    c.job.memory_mb = 1024;
    let r = run::supervise(&c.job, 30.0, None);
    assert_eq!(r["ok"], true, "{r}");
}

#[test]
fn test_states_past_the_memory_limit() {
    // Liquid War's walk kept 675 MB of states under the 768 MB cap (2026-12-16): states of a
    // megabyte or more go to a temporary file, so a state of 16 MB every second of a 30 s run,
    // 480 MB of them, fits under 256 MB, and the pickers go back to them.
    let mut c = child("big");
    c.job.at = Vec::new();
    c.job.seconds = 30.0;
    c.job.cpu_seconds = 60;
    let r = run::supervise(&c.job, 60.0, None);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["recipe"]["policy"], "play");
    assert!(r["recipe"]["frames"].as_u64().unwrap() >= 1800, "{}", r["recipe"]);
    assert_eq!(r["state"]["bytes"], 16 << 20);
}

#[test]
fn test_timeout() {
    let r = run::supervise(&child("sleep").job, 0.5, None);
    assert_eq!(ended(&r), (false, "timed out"), "{r}");
    assert!(r["wall"].as_f64().unwrap() < 10.0);
}

#[test]
fn test_no_report() {
    let r = run::supervise(&child("quit").job, 30.0, None);
    assert_eq!(ended(&r), (false, "bad report"), "{r}");
}

#[test]
fn test_core_output_stays_off_the_report() {
    // What a core prints to stdout goes to stderr, not into the JSON.
    let r = run::supervise(&child("chatter").job, 30.0, None);
    assert_eq!(r["ok"], true, "{r}");
}

// -- the real child, up to the point a core would load ------------------------------------------

/// A capture with a core that isn't one.
fn capture(dir: &Tmp, rom: &Path, system: Option<&str>, programs: Option<&Path>) -> Value {
    run::children_run(Path::new(env!("CARGO_BIN_EXE_picture-disc")));
    let core = dir.put("fake_libretro.so", b"not a library");
    run::capture(&core, rom, &dir.0.join("out"), system, 1.0, &[], None, false, programs, None, None)
}

#[test]
fn test_not_a_core() {
    let dir = Tmp::new("not-a-core");
    let rom = dir.put("game.nes", &[b"NES\x1a", &[0u8; 60][..]].concat());
    let r = capture(&dir, &rom, None, None);
    assert_eq!(ended(&r), (false, "no core"), "{r}");
}

#[test]
fn test_dos_dat_list_reaches_the_child() {
    // With the kept DOS.dat list the child starts the program it names, where it gave the
    // launch error; it gets as far as loading the core.
    use disc::{dos, lists};
    let dir = Tmp::new("dos-dat");
    let (main, map) = ([exe(), b"main".to_vec()].concat(), [exe(), b"map".to_vec()].concat());
    let rom = dir.put("lw.zip", &deflated(&[("LW/LWDOS.EXE", &main), ("LW/LWDOSMAP.EXE", &map)]));
    let r = capture(&dir, &rom, Some("dos"), None);
    assert_eq!(ended(&r), (false, "launch"), "{r}");
    let named = dir.0.join("DOS.tsv");
    let key = dos::key(&dos::Data::Bytes(main)).unwrap();
    lists::write(&named, "DOS.dat", "0", std::slice::from_ref(&key), lists::PROGRAM_HEADER).unwrap();
    assert_eq!(lists::read_keys(&named).unwrap(), [key].into());
    let r = capture(&dir, &rom, Some("dos"), Some(&named));
    assert_eq!(ended(&r), (false, "no core"), "{r}");
}

#[test]
fn test_unreadable_dump() {
    let dir = Tmp::new("unreadable");
    let rom = dir.put("notes.txt", b"hello");
    let r = capture(&dir, &rom, None, None);
    assert_eq!(ended(&r), (false, "unreadable"), "{r}");
}

// -- recipes and a recipe run again ----------------------------------------------------------------

#[test]
fn test_id_is_canonical() {
    let a: Value = serde_json::from_str(r#"{"runner": 1, "core": "fceumm", "options": {"b": "1", "a": "0"}}"#).unwrap();
    let b: Value = serde_json::from_str(r#"{"options": {"a": "0", "b": "1"}, "core": "fceumm", "runner": 1}"#).unwrap();
    let id = run::recipe_id(&a).unwrap();
    assert_eq!(id, run::recipe_id(&b).unwrap());
    assert!(id.len() == 12 && id.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)), "{id}");
    let mut c = a.clone();
    c["runner"] = 2.into();
    assert_ne!(id, run::recipe_id(&c).unwrap());
}

fn id(c: &str) -> String {
    c.repeat(16)
}

/// A walk's report: a title and a gameplay take kept, a duplicate turned down.
fn walked() -> Value {
    let recipe = json!({"runner": 1, "core": "vice_x64sc", "options": {"vice_autostart": "enabled"},
                        "policy": "walk", "inputs": [[463, "k:space", 6]]});
    json!({"ok": true, "system": "c64", "recipe_id": run::recipe_id(&recipe).unwrap(), "recipe": recipe,
           "av": {"fps": 50.0}, "cpu": {"total": 18.0}, "wall": 20.0,
           "takes": [{"kind": "title", "frame": 576, "take": id("a"), "facts": {}},
                     {"kind": "snap", "frame": 894, "take": id("b"), "facts": {}}],
           "frames": [{"frame": 576, "take": id("a"), "rank": 1}, {"frame": 894, "take": id("b"), "rank": 1},
                      {"frame": 2490, "take": id("c"), "reason": "duplicate"}]})
}

type Asked = std::cell::RefCell<Vec<(Script, f64, Vec<i64>)>>;

/// Run it again with a second run that gives these takes (None: one that fails).
fn again(first: Value, asked: &Asked, takes: Option<[(i64, &str); 2]>) -> Value {
    run::again(first, &|script, seconds, frames| {
        asked.borrow_mut().push((script.clone(), seconds, frames.to_vec()));
        let Some(takes) = takes else { return json!({"ok": false, "error": "timed out", "detail": "no report", "wall": 180.0}) };
        let rows: Vec<Value> = takes.iter().map(|(f, t)| json!({"frame": f, "take": id(t)})).collect();
        json!({"ok": true, "frames": rows, "cpu": {"total": 2.0}, "wall": 2.5})
    })
}

#[test]
fn test_takes_that_agree() {
    let (first, asked) = (walked(), Asked::default());
    let r = again(first.clone(), &asked, Some([(576, "a"), (894, "b")]));
    let asked = asked.into_inner();
    let (script, seconds, frames) = &asked[0];
    assert_eq!(script.options, [("vice_autostart".to_string(), "enabled".to_string())].into());
    assert_eq!(script.inputs, [(463, "k:space".to_string(), 6)]);
    assert_eq!(frames, &[576, 894]);
    assert!(seconds * 50.0 >= 894.0);
    assert_eq!(r["again"], json!({"ok": true, "frames": 2, "agree": 2, "takes": 2}));
    assert!(r["recipe"].get("may_drift").is_none());
    assert_eq!(r["recipe_id"], first["recipe_id"]);
    assert_eq!((&r["cpu"]["total"], &r["wall"]), (&json!(20.0), &json!(22.5)));
}

#[test]
fn test_a_take_that_drifts_is_kept_and_marked() {
    let r = again(walked(), &Asked::default(), Some([(576, "a"), (894, "d")]));
    assert_eq!(r["again"]["agree"], 1);
    let drifts = |rows: &Value, at: &str| rows.as_array().unwrap().iter().map(|t| t.pointer(at).cloned()).collect::<Vec<_>>();
    assert_eq!(drifts(&r["takes"], "/facts/drifts"), [None, Some(json!(true))]);
    assert_eq!(drifts(&r["frames"], "/drifts"), [None, Some(json!(true)), None]);
    assert_eq!(r["recipe"]["may_drift"], true);
    assert_eq!(r["recipe_id"], run::recipe_id(&r["recipe"]).unwrap());
}

#[test]
fn test_a_second_run_that_fails_says_so() {
    let r = again(walked(), &Asked::default(), None);
    assert_eq!((&r["again"]["ok"], &r["again"]["error"]), (&json!(false), &json!("timed out")));
    assert!(r["recipe"].get("may_drift").is_none());
}

#[test]
fn test_nothing_kept_nothing_to_check() {
    let (mut first, asked) = (walked(), Asked::default());
    first["takes"] = json!([]);
    assert_eq!(again(first.clone(), &asked, None), first);
    assert!(asked.borrow().is_empty());
}

// -- scripts ----------------------------------------------------------------------

fn script_file(dir: &Tmp, data: &Value) -> PathBuf {
    dir.put("script.json", data.to_string().as_bytes())
}

#[test]
fn test_reads_options_and_inputs() {
    let dir = Tmp::new("script");
    let s = run::read_script_file(&script_file(
        &dir,
        &json!({"options": {"vice_mapper_start": "RETROK_F7"}, "inputs": [[1300, "start", 6], [1500, "right+b", 2]],
                "note": "F7 starts the game"}),
    ))
    .unwrap();
    assert_eq!(s.options, [("vice_mapper_start".to_string(), "RETROK_F7".to_string())].into());
    assert_eq!(s.inputs, [(1300, "start".to_string(), 6), (1500, "right+b".to_string(), 2)]);
    assert_eq!(s.note, "F7 starts the game");
}

#[test]
fn test_no_script() {
    assert!(run::read_script_file(Path::new("/nonexistent/script.json")).is_err());
    assert!(run::held(&[]).is_empty());
    assert!(run::held(&run::read_script(&json!({})).unwrap().inputs).is_empty());
}

#[test]
fn test_held_frames() {
    let pressed = run::held(&[(10, "x".into(), 3), (11, "b".into(), 1)]);
    assert_eq!(pressed.keys().copied().collect::<Vec<_>>(), [10, 11, 12]);
    assert_eq!(pressed[&11], ["x".to_string(), "b".to_string()].into());
}

#[test]
fn test_bad_scripts_fail() {
    let dir = Tmp::new("bad-scripts");
    for bad in [
        json!({"inputs": [[0, "x", 1]]}),
        json!({"inputs": [[5, "x", 0]]}),
        json!({"inputs": [[5, "fire", 1]]}),
        json!({"inputs": [["5", "x", 1]]}),
        json!({"inputs": [[5, "x"]]}),
        json!({"options": {"k": 1}}),
        json!({"press": []}),
        json!([]),
    ] {
        assert!(run::read_script_file(&script_file(&dir, &bad)).is_err(), "{bad}");
    }
}

#[test]
fn test_every_pad_button_has_a_name() {
    let mut ids: Vec<u32> = retro::BUTTONS.iter().map(|(_, id)| *id).collect();
    ids.sort();
    assert_eq!(ids, (0..16).collect::<Vec<_>>());
}

#[test]
fn test_a_press_inside_the_window_is_held_again() {
    // The save-state check replays what the run held after the state was saved. Space leaves
    // the made-up game's intro, inside check_at + 1 .. check_at + 60.
    let check_at = 100;
    let pressed = run::held(&[(check_at + 20, "x".into(), 6)]);
    let mut game = Game::new(true, true);
    let none = Default::default();
    let to = |game: &mut Game, first: u64, last: u64| {
        for f in first..=last {
            game.run(1, pressed.get(&f).unwrap_or(&none)).unwrap();
        }
    };
    to(&mut game, 1, check_at);
    let state = game.save().unwrap();
    to(&mut game, check_at + 1, check_at + run::STATE_CHECK);
    assert_eq!(game.scene, Scene::Title);
    let real = game.with_frame(|f| disc::pixels::take_id(f.width, f.height, &disc::pixels::to_rgb(f, 1).unwrap())).unwrap();
    assert_eq!(run::state_repeats(&mut game, &state, &pressed, check_at).unwrap(), real);
    // With nothing held the replay stays on the intro: the false "doesn't repeat".
    assert_ne!(run::state_repeats(&mut game, &state, &BTreeMap::new(), check_at).unwrap(), real);
}
