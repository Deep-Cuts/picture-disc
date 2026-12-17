//! The runner on the homebrew test ROMs in tests/roms, through real cores (test_capture.py).
//!
//! Skipped when the cores aren't there: name a folder of <core>_libretro.so files with
//! PICTURE_DISC_CORES, or keep them in <work folder>/cores.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn roms() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/roms")
}

fn cores() -> PathBuf {
    disc::cli::cores_folder(None, &disc::cli::work_folder(None))
}

struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Capture a test ROM with the binary into a fresh work folder; None when its core isn't there.
fn capture(rom: &str, core: &str, args: &[&str]) -> Option<(Work, Value)> {
    let cores = cores();
    if !cores.join(format!("{core}_libretro.so")).is_file() {
        eprintln!("skipped: no {core}_libretro.so in {}", cores.display());
        return None;
    }
    let stem = Path::new(rom).file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let work = Work(std::env::temp_dir().join(format!("pd-capture-test-{}-{core}-{stem}", std::process::id())));
    let out = Command::new(env!("CARGO_BIN_EXE_picture-disc-rs"))
        .arg("capture")
        .arg("--work")
        .arg(&work.0)
        .arg("--cores")
        .arg(&cores)
        .args(args)
        .arg(roms().join(rom))
        .output()
        .expect("the binary runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let takes = work.0.join("takes");
    let report = walk(&takes).into_iter().find(|p| p.extension().is_some_and(|e| e == "json")).expect("a report");
    let r: Value = serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap();
    Some((work, r))
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[test]
fn ucity_frames_are_pythons() {
    // `capture --at 600 --at 1200` of µCity under the Python runner (and the spike, 2026-12-17).
    let Some((work, r)) = capture("ucity/ucity.gbc", "gambatte", &["--at", "600", "--at", "1200", "--seconds", "25"]) else { return };
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["system"], "gbc");
    let takes: Vec<&str> = r["frames"].as_array().unwrap().iter().map(|f| f["take"].as_str().unwrap()).collect();
    assert_eq!(takes, ["ad74be654350d971", "60bfd5334c0a47ce"]);
    assert_eq!(r["state"]["repeats"], true);
    assert_eq!(r["recipe"]["policy"], "boot");
    assert!(r["host"].as_str().unwrap().starts_with("rust "));
    let png = std::fs::read(work.0.join("frames/gbc").join(r["sha1"].as_str().unwrap()).join("ad74be654350d971.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let credit = disc::pixels::credit("gbc", r["sha1"].as_str().unwrap());
    assert!(png.windows(credit.len()).any(|w| w == credit.as_bytes()));
}

#[test]
fn a_script_presses_and_pins() {
    let script = std::env::temp_dir().join(format!("pd-script-test-{}.json", std::process::id()));
    std::fs::write(&script, r#"{"note": "Start at 2 s", "inputs": [[120, "start", 5]], "options": {"fceumm_palette": "default"}}"#)
        .unwrap();
    let got = capture("thwaite/thwaite.nes", "fceumm", &["--at", "300", "--seconds", "10", "--script", script.to_str().unwrap()]);
    let _ = std::fs::remove_file(&script);
    let Some((_work, r)) = got else { return };
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["recipe"]["policy"], "script");
    assert_eq!(r["recipe"]["inputs"], serde_json::json!([[120, "start", 5]]));
    assert_eq!(r["state"]["repeats"], true);
    assert!(r["core"]["pins_missed"].as_array().unwrap().is_empty());
}

#[test]
fn libbet_picks_its_fixtures_takes() {
    // Picked by rule as scripts/record-fixtures runs it (40 s): tests/fixtures/libbet.json.
    let Some((work, r)) = capture("libbet/libbet.gb", "gambatte", &["--seconds", "40"]) else { return };
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["recipe"]["policy"], "play");
    let kept: Vec<(&str, u64, &str)> = r["takes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["kind"].as_str().unwrap(), t["frame"].as_u64().unwrap(), t["take"].as_str().unwrap()))
        .collect();
    assert_eq!(kept, [("title", 408, "fa741a1d6fa17351"), ("snap", 588, "d1137061b7b6a731")]);
    assert_eq!(r["picks"]["found"], serde_json::json!({"line": "boot", "frame": 408, "how": "probe"}));
    assert_eq!(r["rejects"][0]["reasons"], serde_json::json!(["fade", "still"]));
    assert_eq!(r["state"]["repeats"], true);
    let frames = work.0.join("frames/gb").join(r["sha1"].as_str().unwrap());
    for take in ["fa741a1d6fa17351", "d1137061b7b6a731", "854c7a29ac763bad"] {
        assert!(frames.join(format!("{take}.png")).is_file(), "{take}");
    }
}

mod c64prog;

/// The made-up C64 game written to a fresh folder, and that folder.
fn made_up(name: &str, title: bool) -> (Work, PathBuf) {
    let work = Work(std::env::temp_dir().join(format!("pd-c64prog-{}-{name}", std::process::id())));
    std::fs::create_dir_all(&work.0).unwrap();
    let game = work.0.join("hop.prg");
    std::fs::write(&game, c64prog::prg(title)).unwrap();
    (work, game)
}

/// A pinned core in the cores folder, built at its pin; None (the test skipped) otherwise.
fn pinned(core: &str) -> Option<PathBuf> {
    let so = cores().join(format!("{core}_libretro.so"));
    let digest = disc::cores::sha256(&so).ok();
    let built = digest.and_then(|d| disc::cores::commit(&so, &d));
    if built.as_deref() != disc::cores::pins().get(core).map(|p| p.commit.as_str()) {
        eprintln!("skipped: no {core}_libretro.so built at its pin in {}", cores().display());
        return None;
    }
    Some(so)
}

/// (kind, rank, line, frame, take) of each take, as a fixture keeps them.
fn takes_of(r: &Value) -> Vec<Value> {
    r["takes"].as_array().unwrap().iter().map(|t| serde_json::json!([t["kind"], t["rank"], t["line"], t["frame"], t["take"]])).collect()
}

fn first(r: &Value, kind: &str) -> Option<(u64, String)> {
    r["takes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["kind"] == kind)
        .map(|t| (t["frame"].as_u64().unwrap(), t["take"].as_str().unwrap().to_string()))
}

#[test]
fn the_made_up_c64_game_is_pythons() {
    // tests/c64prog.py's bytes, the files tests/fixtures/c64-hop*.json were recorded on
    use sha1::{Digest, Sha1};
    let sha = |b: &[u8]| Sha1::digest(b).iter().map(|x| format!("{x:02x}")).collect::<String>();
    assert_eq!(sha(&c64prog::prg(true)), "0cf5e27c8fa723cb9dbb3cc6343998d6f47267dc");
    assert_eq!(sha(&c64prog::prg(false)), "2c9943b660112cd8a735995c69b438646f5c3ea4");
}

#[test]
fn pinned_cores_walk_the_made_up_c64_game() {
    // test_cores.py's test of the same name: the walk reaches the fixture's takes, and run
    // again from power-on in another process the recipe gives every one.
    if pinned("vice_x64sc").is_none() {
        return;
    }
    type Take<'a> = (u64, &'a str); // frame, take id
    let made: [(&str, Option<Take>, Take); 2] =
        [("c64-hop", Some((576, "0da839f3eb2d2dd0")), (888, "0101ba9e0e698fd8")), ("c64-hopcut", None, (726, "0101ba9e0e698fd8"))];
    for (name, title, snap) in made {
        let (_dir, game) = made_up(name, name == "c64-hop");
        let Some((_work, r)) = capture(game.to_str().unwrap(), "vice_x64sc", &["--walk", "--seconds", "120"]) else { return };
        assert_eq!(r["ok"], true, "{name}: {r}");
        let fixture: Value = serde_json::from_slice(
            &std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/fixtures/{name}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(Value::from(takes_of(&r)), fixture["takes"]["takes"], "{name}: the takes the fixture was recorded with");
        assert_eq!(first(&r, "title"), title.map(|(f, t)| (f, t.to_string())), "{name}");
        assert_eq!(first(&r, "snap"), Some((snap.0, snap.1.to_string())), "{name}");
        assert_eq!(r["again"]["agree"], r["takes"].as_array().unwrap().len(), "{name}: {}", r["again"]);
        assert!(r["recipe"].get("may_drift").is_none(), "{name}");
        assert_eq!(r["walk"]["stuck"], false, "{name}");
    }
}

#[test]
fn the_fast_c64_walks_the_made_up_game_and_repeats() {
    // vice_x64, the C64's alternate: its walk reaches the title and play, and run again from
    // power-on in another process it gives every take (test_cores.py).
    if pinned("vice_x64").is_none() {
        return;
    }
    let (_dir, game) = made_up("c64-hop-x64", true);
    let Some((_work, r)) = capture(game.to_str().unwrap(), "vice_x64", &["--walk", "--seconds", "120", "--core", "vice_x64"]) else {
        return;
    };
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["recipe"]["core"], "vice_x64");
    assert_eq!(r["core"]["pixel_format"], "XRGB8888");
    let kinds: std::collections::BTreeSet<&str> = r["takes"].as_array().unwrap().iter().map(|t| t["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["snap", "title"].into());
    assert_eq!(r["again"]["agree"], r["takes"].as_array().unwrap().len(), "{}", r["again"]);
}

#[test]
fn pinned_fuse_walks_and_scripts_the_spectrum_games() {
    // test_cores.py's test_pinned_cores_walk_to_the_pinned_takes on the Spectrum: the fixtures'
    // takes, the first title and gameplay take of each. Snake's tape runs by its script.
    if pinned("fuse").is_none() {
        return;
    }
    type Take<'a> = (u64, &'a str); // frame, take id
    let games: [(&str, Take, Take); 4] = [
        ("snake/snake-1.01.tzx", (282, "1e09e34fcb3d8612"), (2874, "3beca70e070c03a3")),
        ("snakez80/snake-1.01.z80", (546, "1e09e34fcb3d8612"), (654, "5bb8537e8c625a24")),
        ("oneway/Wow.tap", (1224, "2470d2b0a35e60c7"), (1422, "a1af39f4ba23d0ea")),
        ("666/sixsixsixsix.tap", (5, "40673260a28dd8c8"), (2940, "b699581544dd3db7")),
    ];
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let script = tests.join("scripts/zx/b2adff6f744df9d472f3c5903628ebe4d9c5133f.json");
    for (rom, title, snap) in games {
        let how = if rom.starts_with("snake/") { ["--script", script.to_str().unwrap()].to_vec() } else { vec!["--walk"] };
        let Some((_work, r)) = capture(rom, "fuse", &[&how[..], &["--seconds", "120"]].concat()) else { return };
        assert_eq!(r["ok"], true, "{rom}: {r}");
        let name = rom.split('/').next().unwrap();
        let fixture: Value = serde_json::from_slice(&std::fs::read(tests.join(format!("fixtures/{name}.json"))).unwrap()).unwrap();
        assert_eq!(Value::from(takes_of(&r)), fixture["takes"]["takes"], "{name}: the takes the fixture was recorded with");
        assert_eq!(first(&r, "title"), Some((title.0, title.1.to_string())), "{name}");
        assert_eq!(first(&r, "snap"), Some((snap.0, snap.1.to_string())), "{name}");
        assert_eq!(r["state"]["repeats"], true, "{name}: rendered again, the same frame");
        let loading = if name == "666" { serde_json::json!({"screens": 1, "frame": 5}) } else { Value::Null };
        assert_eq!(r["picks"]["loading"], loading, "{name}");
    }
}

/// RTC.COM: reads the CMOS's year, month, day, hours, minutes and seconds and prints them as
/// YY-MM-DD HH:MM:SS over and over, until a key is down (test_cores.py has it by instruction).
#[rustfmt::skip]
const RTC: [u8; 98] = [
    0xb0, 0x09, 0xe8, 0x42, 0x00, 0xb2, 0x2d, 0xe8, 0x51, 0x00, 0xb0, 0x08, 0xe8, 0x38, 0x00, 0xb2,
    0x2d, 0xe8, 0x47, 0x00, 0xb0, 0x07, 0xe8, 0x2e, 0x00, 0xb2, 0x20, 0xe8, 0x3d, 0x00, 0xb0, 0x04,
    0xe8, 0x24, 0x00, 0xb2, 0x3a, 0xe8, 0x33, 0x00, 0xb0, 0x02, 0xe8, 0x1a, 0x00, 0xb2, 0x3a, 0xe8,
    0x29, 0x00, 0xb0, 0x00, 0xe8, 0x10, 0x00, 0xb2, 0x0d, 0xe8, 0x1f, 0x00, 0xb4, 0x01, 0xcd, 0x16,
    0x74, 0xbe, 0xb8, 0x00, 0x4c, 0xcd, 0x21, 0xe6, 0x70, 0xe4, 0x71, 0x88, 0xc4, 0xc0, 0xe8, 0x04,
    0xe8, 0x04, 0x00, 0x88, 0xe0, 0x24, 0x0f, 0x04, 0x30, 0x88, 0xc2, 0x50, 0xb4, 0x02, 0xcd, 0x21,
    0x58, 0xc3,
];

mod diskimages;

/// RTC.COM or what starts it, in a folder of these files, run for 36 s: its report, and the
/// frame at 2400 as its height and text.
fn run_dos(name: &str, files: &[(&str, &[u8])]) -> Option<(Value, usize, String)> {
    let dir = Work(std::env::temp_dir().join(format!("pd-dos-live-{}-{name}", std::process::id())));
    let game = dir.0.join(name);
    for (path, data) in files {
        let p = game.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }
    shown_at_2400(&game)
}

fn shown_at_2400(game: &Path) -> Option<(Value, usize, String)> {
    pinned("dosbox_pure")?;
    let (work, r) = capture(game.to_str().unwrap(), "dosbox_pure", &["--system", "dos", "--seconds", "36", "--at", "2400"])?;
    assert_eq!(r["ok"], true, "{r}");
    let take = r["frames"][0]["take"].as_str().unwrap();
    let png = work.0.join("frames/dos").join(r["sha1"].as_str().unwrap()).join(format!("{take}.png"));
    let (w, h, px) = disc::dev::read_png(&std::fs::read(png).unwrap()).unwrap();
    Some((r, h, disc::dos::text(&px, w, h)))
}

#[test]
fn the_dos_clock_is_pinned() {
    // A program reading the CMOS clock (ports 70h and 71h) reads 1990-01-01 at midnight and
    // on by the frames run, not the host's time (test_cores.py).
    let Some(so) = pinned("dosbox_pure") else { return };
    let slots = retro::got_slots(&so, &["time", "localtime"]);
    assert_eq!(slots.keys().collect::<Vec<_>>(), ["localtime", "time"]);
    let Some((r, _, text)) = run_dos("rtc", &[("RTC.COM", &RTC)]) else { return };
    assert_eq!(r["recipe"]["clock"], "1990-01-01");
    assert!(text.contains("90-01-01 00:00:34"), "{text}");
    assert_eq!(r["frames"][0]["take"], "a5265ed7db47d154");
}

/// RTC.COM started each way a disk image or a dosbox.conf starts it; `start` is what the
/// recipe must say of it.
fn rtc_from(name: &str, files: &[(&str, &[u8])], start: Value) {
    let Some((r, height, text)) = run_dos(name, files) else { return };
    for (k, v) in start.as_object().unwrap() {
        assert_eq!(&r["recipe"]["start"][k], v, "{name}: {}", r["recipe"]["start"]);
    }
    if name == "boot" {
        assert!(text.ends_with("BOOTED"), "{name}: {text}");
    } else {
        assert!(text.contains("90-01-01 00:00:3"), "{name}: {text}");
    }
    assert_eq!(height, if name == "settings" { 350 } else { 400 }, "{name}");
}

#[test]
fn dos_runs_from_cd_images() {
    let cd = diskimages::iso(&[("RTC.COM", &RTC)]);
    rtc_from("iso", &[("GAME.ISO", &cd)], serde_json::json!({"how": "program", "drive": "D", "mounts": [["D", "GAME.ISO", "iso"]]}));
    let cue = b"FILE \"GAME.BIN\" BINARY\r\n  TRACK 01 MODE1/2352\r\n    INDEX 01 00:00:00\r\n";
    rtc_from(
        "cue",
        &[("GAME.CUE", cue), ("GAME.BIN", &diskimages::raw_track(&cd))],
        serde_json::json!({"drive": "D", "mounts": [["D", "GAME.CUE", "iso"]]}),
    );
}

#[test]
fn dos_runs_from_floppies() {
    let disk = diskimages::floppy(&[("RTC.COM", &RTC)], b"");
    rtc_from("floppy", &[("DISK1.IMG", &disk)], serde_json::json!({"drive": "A"}));
    let boot = diskimages::floppy(&[], diskimages::BOOTED);
    rtc_from("boot", &[("BOOT.IMG", &boot)], serde_json::json!({"how": "boot"}));
}

#[test]
fn dos_runs_by_a_games_conf() {
    let conf = b"[autoexec]\r\nmount c .\r\nc:\r\ncd BIN\r\nRTC.COM\r\n";
    rtc_from("conf", &[("DOSBOX.CONF", conf), ("BIN/RTC.COM", &RTC)], serde_json::json!({"how": "conf"}));
    // one that only sets the machine up (EGA: 350 lines)
    let ega = b"[dosbox]\r\nmachine=ega\r\n";
    rtc_from("settings", &[("DOSBOX.CONF", ega), ("RTC.COM", &RTC)], serde_json::json!({"how": "program", "path": "RTC.COM"}));
}

#[test]
fn a_dos_cd_over_the_memory_cap() {
    // RTC.COM from a CD image of 800 MB, over the child's 768 MB memory cap as well as
    // dos::UNPACKED: read where it lies and copied into the core's zip a piece at a time.
    // The image is RTC.COM's CD with nothing after it, a sparse file.
    const SIZE: u64 = 800 * 1024 * 1024;
    let dir = Work(std::env::temp_dir().join(format!("pd-dos-live-{}-big", std::process::id())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let iso = dir.0.join("Big.iso");
    std::fs::write(&iso, diskimages::iso(&[("RTC.COM", &RTC)])).unwrap();
    std::fs::OpenOptions::new().write(true).open(&iso).unwrap().set_len(SIZE).unwrap();
    let Some((r, _, text)) = shown_at_2400(&iso) else { return };
    assert_eq!((&r["recipe"]["start"]["drive"], &r["recipe"]["start"]["path"]), (&"D".into(), &"RTC.COM".into()));
    assert!(r["bytes"].as_u64().unwrap() > SIZE);
    assert!(text.contains("90-01-01 00:00:3"), "{text}");
}

/// A DOS test game walked as scripts/record-fixtures walks it gives its fixture's takes, and
/// each kept one again when rendered again.
fn walks_to_its_fixture(name: &str) {
    if pinned("dosbox_pure").is_none() {
        return;
    }
    let zip = if name == "zzt" { "RecOfZZT" } else { name };
    let Some((_work, r)) = capture(&format!("{name}/{zip}.zip"), "dosbox_pure", &["--walk", "--seconds", "90"]) else { return };
    assert_eq!(r["ok"], true, "{name}: {r}");
    let fixture = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/fixtures/{name}.json"))).unwrap();
    let fixture: Value = serde_json::from_slice(&fixture).unwrap();
    assert_eq!(Value::from(takes_of(&r)), fixture["takes"]["takes"], "{name}");
    for f in r["frames"].as_array().unwrap().iter().filter(|f| f.get("rank").is_some()) {
        assert_eq!(f["repeats"], true, "{name}: {f}");
    }
}

#[test]
fn says_who_walks_to_its_fixture() {
    walks_to_its_fixture("sayswho");
}

#[test]
fn block_drop_walks_to_its_fixture() {
    walks_to_its_fixture("blkdrop");
}

#[test]
fn senet_walks_to_its_fixture() {
    walks_to_its_fixture("senet");
}

#[test]
fn zzt_walks_to_its_fixture() {
    walks_to_its_fixture("zzt");
}

#[test]
fn smiley_walks_to_its_fixture() {
    walks_to_its_fixture("smiley");
}

#[test]
fn mistral_walks_to_its_fixture() {
    walks_to_its_fixture("mistral");
}
