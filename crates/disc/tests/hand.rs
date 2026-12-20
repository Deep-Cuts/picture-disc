//! Pictures named by eye on a pad game, and the player they are found with (`dev play`), through
//! a real core. Skipped without one, as capture.rs.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

mod support;
use support::Tmp;

const ROM: &str = "thwaite/thwaite.nes";

fn cores() -> Option<PathBuf> {
    let cores = disc::cli::cores_folder(None, &disc::cli::work_folder(None));
    let there = cores.join("fceumm_libretro.so").is_file();
    if !there {
        eprintln!("skipped: no fceumm_libretro.so in {}", cores.display());
    }
    there.then_some(cores)
}

fn rom() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/roms").join(ROM)
}

/// The report of a capture with this script, or with none.
fn captured(cores: &Path, script: Option<&Value>, args: &[&str]) -> Value {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = Tmp::new(&format!("hand-{}", N.fetch_add(1, Ordering::Relaxed)));
    let mut c = Command::new(env!("CARGO_BIN_EXE_picture-disc"));
    c.arg("capture").arg("--work").arg(dir.0.join("work")).arg("--cores").arg(cores).args(args);
    if let Some(s) = script {
        std::fs::write(dir.0.join("script.json"), s.to_string()).unwrap();
        c.arg("--script").arg(dir.0.join("script.json"));
    }
    let out = c.arg(rom()).output().expect("the binary runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let shelf = std::fs::read_dir(dir.0.join("work").join("takes/nes")).unwrap().next().unwrap().unwrap().path();
    let report = std::fs::read_dir(shelf).unwrap().next().unwrap().unwrap().path();
    serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap()
}

fn ids(r: &Value, by_hand: bool) -> Vec<String> {
    let of = |t: &&Value| (t["how"] == "by hand") == by_hand;
    r["takes"].as_array().unwrap().iter().filter(of).map(|t| t["take"].as_str().unwrap().to_string()).collect()
}

#[test]
fn pictures_named_by_eye_go_before_the_rules_own() {
    let Some(cores) = cores() else { return };
    let script = json!({"inputs": [[60, "start", 6], [180, "start", 6], [600, "a", 6]], "snaps": [1500, 900], "beside": true});
    let mut alone = script.clone();
    alone.as_object_mut().unwrap().retain(|k, _| k == "inputs");
    let (plain, both, at) = std::thread::scope(|s| {
        let plain = s.spawn(|| captured(&cores, None, &[]));
        let both = s.spawn(|| captured(&cores, Some(&script), &["--seconds", "26"]));
        let at = s.spawn(|| captured(&cores, Some(&alone), &["--seconds", "26", "--at", "900", "--at", "1500"]));
        (plain.join().unwrap(), both.join().unwrap(), at.join().unwrap())
    });
    let named = ids(&both, true);
    // The frames are those of the script's presses from power-on, whatever ran before them.
    let shown: Vec<&str> = at["frames"].as_array().unwrap().iter().map(|f| f["take"].as_str().unwrap()).collect();
    assert_eq!(named, [shown[1], shown[0]]);
    assert_eq!(ids(&both, false), ids(&plain, false), "the rules' own takes stay");
    let snaps: Vec<&Value> = both["takes"].as_array().unwrap().iter().filter(|t| t["kind"] == "snap").collect();
    assert_eq!((&snaps[0]["how"], &snaps[0]["line"]), (&json!("by hand"), &json!("script")));
    assert!(snaps.iter().enumerate().all(|(i, t)| t["rank"] == i + 1));
    assert_eq!(both["recipe"]["policy"], "play");
    let recipe = disc::run::take_recipe(&both, snaps[0]).expect("a recipe");
    assert_eq!(recipe["inputs"], script["inputs"]);
}

#[test]
fn a_picture_named_as_title_and_gameplay_stays_the_title() {
    let Some(cores) = cores() else { return };
    let script = json!({"inputs": [[60, "start", 6], [180, "start", 6], [600, "a", 6]], "title": [900], "snaps": [900, 300]});
    let r = captured(&cores, Some(&script), &["--seconds", "20"]);
    let takes: Vec<(&Value, &Value, &Value)> =
        r["takes"].as_array().unwrap().iter().map(|t| (&t["kind"], &t["frame"], &t["rank"])).collect();
    assert_eq!(takes, [(&json!("title"), &json!(900), &json!(1)), (&json!("snap"), &json!(300), &json!(1))]);
}

#[test]
fn a_script_plugs_in_a_light_gun() {
    let Some(cores) = cores() else { return };
    let script = json!({"plug": "zapper", "inputs": [[60, "g:120,80+g:fire", 6]]});
    let r = captured(&cores, Some(&script), &["--seconds", "6", "--at", "300"]);
    assert_eq!((&r["recipe"]["plug"], r["recipe"].get("joystick")), (&json!("zapper"), None));
    assert_eq!(disc::verify::script(&r["recipe"]).unwrap()["plug"], "zapper");
}

/// A player that goes with the test, however it ends.
struct Player(Child);

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_game_is_played_by_commands() {
    let Some(cores) = cores() else { return };
    let dir = Tmp::new("play");
    let play = dir.0.join("play");
    let mut child = Player(
        Command::new(env!("CARGO_BIN_EXE_picture-disc"))
            .args(["dev", "play"])
            .arg(&play)
            .arg(rom())
            .args(["--system", "nes"])
            .arg("--cores")
            .arg(&cores)
            .spawn()
            .unwrap(),
    );
    let began = Instant::now();
    while !play.join("start").is_file() {
        assert!(began.elapsed() < Duration::from_secs(60) && child.0.try_wait().unwrap().is_none(), "it never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    let ask = |command: &str| -> Value {
        let mut s = UnixStream::connect(play.join("sock")).unwrap();
        s.write_all(format!("{command}\n").as_bytes()).unwrap();
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    let one = ask("+60;start;+120/2");
    assert_eq!((&one["error"], &one["inputs"]), (&Value::Null, &json!([[61, "start", 6]])));
    let shots = one["shots"].as_array().unwrap();
    assert!(
        shots.len() == 3 && shots.iter().all(|s| s[0].as_u64().unwrap().is_multiple_of(6) && Path::new(s[1].as_str().unwrap()).is_file())
    );
    let two = ask("auto:2/1:right,left:a");
    assert_eq!(two["inputs"].as_array().unwrap().len(), 1 + 2 + 4);
    let back = ask("back:130");
    assert!(back["frame"].as_u64().unwrap() <= 130 && back["inputs"].as_array().unwrap().len() == 1);
    assert!(ask("nope")["error"].as_str().unwrap().contains("no such button"));
    ask("quit");
    assert!(child.0.wait().unwrap().success());
}
