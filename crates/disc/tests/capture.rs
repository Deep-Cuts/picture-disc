//! The runner on the homebrew test ROMs in tests/roms, through real cores.
//!
//! Skipped when the cores aren't there: name a folder of <core>_libretro.so files with
//! PICTURE_DISC_CORES, or keep them in <work folder>/cores.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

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
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let work = Work(std::env::temp_dir().join(format!("pd-capture-test-{}-{n}-{core}-{stem}", std::process::id())));
    let out = Command::new(env!("CARGO_BIN_EXE_picture-disc"))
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
    // `capture --at 600 --at 1200` of µCity under the first runner, in Python (2026-12-17).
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

/// A replay's guess at the seconds ran short on boards under 49 frames a second, and the frames
/// past it were left out without a word.
// A made-up Mega Drive ROM whose 68000 leaves the Z80 spinning at address 0. BlastEm steps the
// Z80 until its pc isn't 0 before it saves a state, which never happened (33 dumps).
#[test]
fn a_z80_parked_at_address_0_still_captures() {
    let words = |w: &[u16]| w.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
    let mut rom = vec![0u8; 0x8000];
    rom[..8].copy_from_slice(&words(&[0x00ff, 0xfe00, 0x0000, 0x0200]));
    rom[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
    let code = [
        words(&[0x33fc, 0x0100, 0x00a1, 0x1100]),         // ask for the Z80's bus
        words(&[0x33fc, 0x0100, 0x00a1, 0x1200]),         // let the Z80 out of reset
        words(&[0x0839, 0x0000, 0x00a1, 0x1100, 0x66f6]), // wait for the bus
        words(&[0x13fc, 0x0018, 0x00a0, 0x0000]),         // JR
        words(&[0x13fc, 0x00fe, 0x00a0, 0x0001]),         // -2: to itself
        words(&[0x33fc, 0x0000, 0x00a1, 0x1200]),         // reset
        words(&[0x4e71; 40]),
        words(&[0x33fc, 0x0000, 0x00a1, 0x1100]), // give the bus back
        words(&[0x33fc, 0x0100, 0x00a1, 0x1200]), // run
        words(&[0x60fe]),
    ]
    .concat();
    rom[0x200..0x200 + code.len()].copy_from_slice(&code);
    let dir = Work(std::env::temp_dir().join(format!("pd-capture-test-{}-z80park", std::process::id())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let file = dir.0.join("z80park.md");
    std::fs::write(&file, rom).unwrap();
    // An absolute path is kept as it is by the helper's join.
    let Some((_work, r)) = capture(file.to_str().unwrap(), "blastem", &["--at", "120", "--seconds", "5"]) else { return };
    assert_eq!(r["ok"], true, "{r}");
}

#[test]
fn a_frame_named_past_the_seconds_is_still_captured() {
    let Some((_work, r)) = capture("ucity/ucity.gbc", "gambatte", &["--at", "600", "--seconds", "5"]) else { return };
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["frames"][0]["frame"], 600, "{r}");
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
    // Picked by rule as `dev record-fixtures` runs it (40 s): tests/fixtures/libbet.json.
    let Some((work, r)) = capture("libbet/libbet.gb", "gambatte", &["--seconds", "40"]) else { return };
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["recipe"]["policy"], "play");
    let kept: Vec<(&str, u64, &str)> = r["takes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["kind"].as_str().unwrap(), t["frame"].as_u64().unwrap(), t["take"].as_str().unwrap()))
        .collect();
    assert_eq!(
        kept,
        [
            ("title", 414, "fa741a1d6fa17351"),
            ("title", 468, "8b7144b4a09ab259"),
            ("title", 66, "68e9f2463a453aae"),
            ("snap", 2682, "f4640f9919d0abf5"),
            ("snap", 588, "d1137061b7b6a731"),
        ]
    );
    assert_eq!(r["picks"]["found"], serde_json::json!({"line": "boot", "frame": 414, "how": "probe"}));
    assert_eq!(r["rejects"][0]["reasons"], serde_json::json!(["fade", "still"]));
    assert_eq!(r["state"]["repeats"], true);
    let frames = work.0.join("frames/gb").join(r["sha1"].as_str().unwrap());
    for take in ["fa741a1d6fa17351", "d1137061b7b6a731", "854c7a29ac763bad"] {
        assert!(frames.join(format!("{take}.png")).is_file(), "{take}");
    }
}

use disc::dev::c64prog;

mod support;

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
    // the files tests/fixtures/c64-hop*.json were recorded on
    use sha1::{Digest, Sha1};
    let sha = |b: &[u8]| Sha1::digest(b).iter().map(|x| format!("{x:02x}")).collect::<String>();
    assert_eq!(sha(&c64prog::prg(true)), "0cf5e27c8fa723cb9dbb3cc6343998d6f47267dc");
    assert_eq!(sha(&c64prog::prg(false)), "2c9943b660112cd8a735995c69b438646f5c3ea4");
}

#[test]
fn pinned_cores_walk_the_made_up_c64_game() {
    // The walk reaches the fixture's takes. Its core's states are whole, so the walk isn't run
    // again from power-on to check them (cores::whole_states).
    if pinned("vice_x64sc").is_none() {
        return;
    }
    type Take<'a> = (u64, &'a str); // frame, take id
    let made: [(&str, Option<Take>, Take); 2] = [
        ("c64-hop", Some((576, "0da839f3eb2d2dd0")), (888, "0101ba9e0e698fd8")),
        ("c64-hopcut", Some((2322, "8ab514b52ac77053")), (726, "0101ba9e0e698fd8")),
    ];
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
        assert!(r.get("again").is_none(), "{name}: {}", r["again"]);
        assert!(r["recipe"].get("may_drift").is_none(), "{name}");
        assert_eq!(r["walk"]["stuck"], false, "{name}");
    }
}

#[test]
fn a_c64_game_named_like_vices_temp_folder_loads() {
    // VICE took any dump whose name begins with "temp" for one in its TEMP folder, and crashed.
    if pinned("vice_x64sc").is_none() {
        return;
    }
    let (dir, game) = made_up("temple", true);
    let temple = dir.0.join("Temple.prg");
    std::fs::rename(game, &temple).unwrap();
    let Some((_work, r)) = capture(temple.to_str().unwrap(), "vice_x64sc", &["--walk", "--seconds", "120"]) else { return };
    assert_eq!(r["ok"], true, "{r}");
    assert!(first(&r, "title").is_some() && first(&r, "snap").is_some(), "{}", r["takes"]);
}

#[test]
fn the_fast_c64_walks_the_made_up_game_and_repeats() {
    // vice_x64, the C64's alternate: its walk reaches the title and play, and run again from
    // power-on in another process it gives every take.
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
    // The pinned takes on the Spectrum: the fixtures'
    // takes, the first title and gameplay take of each. Snake's tape runs by its script. One Way's
    // title is its contest's splash, not its menu: the first screen left is right far more often.
    if pinned("fuse").is_none() {
        return;
    }
    type Take<'a> = (u64, &'a str); // frame, take id
    let games: [(&str, Take, Take); 4] = [
        ("snake/snake-1.01.tzx", (252, "1e09e34fcb3d8612"), (2874, "3beca70e070c03a3")),
        ("snakez80/snake-1.01.z80", (546, "1e09e34fcb3d8612"), (654, "5bb8537e8c625a24")),
        ("oneway/Wow.tap", (546, "178c49c9727b8a61"), (1656, "d8f20f35c1228ba8")),
        ("666/sixsixsixsix.tap", (5, "40673260a28dd8c8"), (2556, "aba684114bf9ef5f")),
    ];
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let script = tests.join("scripts/zx/b2adff6f744df9d472f3c5903628ebe4d9c5133f.json");
    for (rom, title, snap) in games {
        let how = if rom.starts_with("snake/") { ["--script", script.to_str().unwrap()].to_vec() } else { vec!["--walk"] };
        let Some((_work, r)) = capture(rom, "fuse", &[&how[..], &["--seconds", "120"]].concat()) else { return };
        assert_eq!(r["ok"], true, "{rom}: {r}");
        let name = rom.split('/').next().unwrap();
        let fixture: Value = serde_json::from_slice(&std::fs::read(tests.join(format!("fixtures/{name}.json"))).unwrap()).unwrap();
        // 666's fixture holds a walk from before the search looked further into it, and one recorded
        // today is over the size the no-games rule allows (tests/repo.rs): its takes are here.
        let takes = if name == "666" {
            serde_json::json!([
                ["title", 1, "loading", 5, "40673260a28dd8c8"],
                ["snap", 1, "searched1", 2556, "aba684114bf9ef5f"],
                ["snap", 2, "searched2", 3288, "b4a764b6c627eea4"],
                ["snap", 3, "searched3", 4716, "3fbb5951579ea9ac"],
                ["snap", 4, "searched4", 5958, "d80bab64b3508cda"],
            ])
        } else {
            fixture["takes"]["takes"].clone()
        };
        assert_eq!(Value::from(takes_of(&r)), takes, "{name}: the takes");
        assert_eq!(first(&r, "title"), Some((title.0, title.1.to_string())), "{name}");
        assert_eq!(first(&r, "snap"), Some((snap.0, snap.1.to_string())), "{name}");
        assert_eq!(r["state"]["repeats"], true, "{name}: rendered again, the same frame");
        let loading = if name == "666" { serde_json::json!({"screens": 1, "frame": 5}) } else { Value::Null };
        assert_eq!(r["picks"]["loading"], loading, "{name}");
    }
}

/// RTC.COM: reads the CMOS's year, month, day, hours, minutes and seconds and prints them as
/// YY-MM-DD HH:MM:SS over and over, until a key is down.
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

/// Sample a vertically box-scaled monochrome DOS text frame back to `native_h` lines so
/// `disc::dos::text` can read the BIOS font at its native cell height.
fn unscale_text(px: &[u32], w: usize, h: usize, native_h: usize) -> Vec<u32> {
    if h == native_h {
        return px.to_vec();
    }
    let mut out = Vec::with_capacity(w * native_h);
    for y in 0..native_h {
        let sy = ((2 * y + 1) * h) / (2 * native_h);
        for &p in &px[sy * w..(sy + 1) * w] {
            let sum = ((p >> 16) & 0xFF) + ((p >> 8) & 0xFF) + (p & 0xFF);
            out.push(if sum >= 3 * 0x55 { 0xAAAAAA } else { 0x000000 });
        }
    }
    out
}

fn shown_at_2400(game: &Path) -> Option<(Value, usize, String)> {
    pinned("dosbox_pure")?;
    let (work, r) = capture(game.to_str().unwrap(), "dosbox_pure", &["--system", "dos", "--seconds", "36", "--at", "2400"])?;
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["recipe"]["options"]["dosbox_pure_aspect_correction"], "true");
    let take = r["frames"][0]["take"].as_str().unwrap();
    let png = work.0.join("frames/dos").join(r["sha1"].as_str().unwrap()).join(format!("{take}.png"));
    let (w, h, px) = disc::dev::read_png(&std::fs::read(png).unwrap()).unwrap();
    assert_eq!((w, h), (640, 480));
    assert_eq!((&r["frames"][0]["width"], &r["frames"][0]["height"]), (&serde_json::json!(640), &serde_json::json!(480)));
    let native_h = if game.file_name().is_some_and(|n| n == "settings") { 350 } else { 400 };
    let text_px = unscale_text(&px, w, h, native_h);
    Some((r, h, disc::dos::text(&text_px, w, native_h)))
}

#[test]
fn the_dos_clock_is_pinned() {
    // A program reading the CMOS clock (ports 70h and 71h) reads 1990-01-01 at midnight and
    // on by the frames run, not the host's time.
    let Some(so) = pinned("dosbox_pure") else { return };
    let slots = retro::got_slots(&so, &["time", "localtime"]);
    assert_eq!(slots.keys().collect::<Vec<_>>(), ["localtime", "time"]);
    let Some((r, _, text)) = run_dos("rtc", &[("RTC.COM", &RTC)]) else { return };
    assert_eq!(r["recipe"]["clock"], "1990-01-01");
    assert!(text.contains("90-01-01 00:00:34"), "{text}");
    assert_eq!(r["frames"][0]["take"], "94aa7b55b8b3e2dc");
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
        // Frame 2400 is 34 s on at VGA text's 70 a second, 40 s at EGA's 60.
        let at = if name == "settings" { "90-01-01 00:00:40" } else { "90-01-01 00:00:3" };
        assert!(text.contains(at), "{name}: {text}");
    }
    assert_eq!(height, 480, "{name}");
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

/// A DOS test game walked as `dev record-fixtures` walks it gives its fixture's takes, and
/// each kept one again when rendered again.
fn walks_to_its_fixture(name: &str) {
    if pinned("dosbox_pure").is_none() {
        return;
    }
    let zip = if name == "zzt" { "RecOfZZT" } else { name };
    let Some((work, r)) = capture(&format!("{name}/{zip}.zip"), "dosbox_pure", &["--walk", "--seconds", "90"]) else { return };
    assert_eq!(r["ok"], true, "{name}: {r}");
    let fixture = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/fixtures/{name}.json"))).unwrap();
    let fixture: Value = serde_json::from_slice(&fixture).unwrap();
    assert_eq!(Value::from(takes_of(&r)), fixture["takes"]["takes"], "{name}");
    let frames_dir = work.0.join("frames/dos").join(r["sha1"].as_str().unwrap());
    for f in r["frames"].as_array().unwrap() {
        let png = std::fs::read(frames_dir.join(f["file"].as_str().unwrap())).unwrap();
        let (w, h, px) = disc::dev::read_png(&png).unwrap();
        assert_eq!((w, h), (f["width"].as_u64().unwrap() as usize, f["height"].as_u64().unwrap() as usize), "{name}: {f}");
        assert_eq!(disc::pixels::take_id(w as u32, h as u32, &px), f["take"].as_str().unwrap(), "{name}: {f}");
        if matches!(name, "zzt" | "sayswho" | "blkdrop") {
            assert_eq!((w, h), (640, 480), "{name}: {f}");
        }
        if f.get("rank").is_some() {
            assert_eq!(f["repeats"], true, "{name}: {f}");
        }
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

#[test]
fn zmiy_walks_to_its_fixture() {
    walks_to_its_fixture("zmiy");
}

// On the four pad ROMs

/// (ROM, system, core, its native size)
type Rom = (&'static str, &'static str, &'static str, (usize, usize));
const GAMES: [Rom; 4] = [
    ("libbet/libbet.gb", "gb", "gambatte", (160, 144)),
    ("ucity/ucity.gbc", "gbc", "gambatte", (160, 144)),
    ("thwaite/thwaite.nes", "nes", "fceumm", (256, 240)),
    ("nova/nova.nes", "nes", "fceumm", (256, 240)),
];

/// A script file of these inputs, in a folder of its own.
fn script(name: &str, script: &Value) -> (Work, PathBuf) {
    let work = Work(std::env::temp_dir().join(format!("pd-script-{}-{name}", std::process::id())));
    std::fs::create_dir_all(&work.0).unwrap();
    let path = work.0.join("script.json");
    std::fs::write(&path, script.to_string()).unwrap();
    (work, path)
}

fn takes_at(r: &Value) -> Vec<(u64, &str)> {
    r["frames"].as_array().unwrap().iter().map(|f| (f["frame"].as_u64().unwrap(), f["take"].as_str().unwrap())).collect()
}

#[test]
fn test_each_rom_boots_to_native_frames() {
    for (rom, system, core, size) in GAMES {
        let Some((work, r)) = capture(rom, core, &["--seconds", "12", "--at", "300", "--at", "600"]) else { return };
        assert_eq!(r["ok"], true, "{rom}: {r}");
        let sha1 = support::sha(&std::fs::read(roms().join(rom)).unwrap());
        assert_eq!((&r["system"], &r["sha1"]), (&system.into(), &sha1.as_str().into()));
        assert_eq!(takes_at(&r).iter().map(|t| t.0).collect::<Vec<_>>(), [300, 600], "{rom}");
        let credit = disc::pixels::credit(system, &sha1);
        for f in r["frames"].as_array().unwrap() {
            let png = std::fs::read(work.0.join("frames").join(system).join(&sha1).join(f["file"].as_str().unwrap())).unwrap();
            let (w, h, px) = disc::dev::read_png(&png).unwrap();
            assert_eq!((w, h), size, "{rom}");
            assert_eq!(png[25], 3, "{rom}: a GB or NES screen is indexed");
            assert_eq!(disc::pixels::take_id(w as u32, h as u32, &px), f["take"].as_str().unwrap(), "{rom}");
            assert!(png.windows(credit.len() + 12).any(|x| x == format!("tEXtComment\0{credit}").as_bytes()), "{rom}");
            assert!(png.len() < 8000 && f["bytes"] == png.len(), "{rom}: {}", png.len());
        }
        // The samples run every 6th frame from power-on.
        let samples = r["timeline"]["samples"].as_array().unwrap();
        assert_eq!(samples[0][0], 6, "{rom}");
        assert!(samples.windows(2).all(|s| s[1][0].as_u64().unwrap() - s[0][0].as_u64().unwrap() == 6), "{rom}");
        assert_eq!(r["state"]["repeats"], true, "{rom}: a restored state must run to the same frame");
        assert_eq!(r["limits"]["sched"], "idle", "{rom}");
        let id = r["recipe_id"].as_str().unwrap();
        assert!(id.len() == 12 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)), "{id}");
        assert_eq!(r["core"]["pins_missed"], serde_json::json!([]), "{rom}");
        let pinned = disc::systems::get(system).unwrap().options;
        assert!(!pinned.is_empty());
        for (k, v) in pinned {
            assert_eq!(r["recipe"]["options"][k], *v, "{rom}: {k}");
        }
    }
}

#[test]
fn test_same_dump_same_frames() {
    let run = || capture("thwaite/thwaite.nes", "fceumm", &["--seconds", "8", "--at", "450"]);
    let Some((_a, a)) = run() else { return };
    drop(_a);
    let (_b, b) = run().unwrap();
    assert!(a["ok"] == true && b["ok"] == true);
    assert_eq!(takes_at(&a), takes_at(&b));
    assert_eq!(a["recipe_id"], b["recipe_id"]);
    assert_eq!(a["timeline"], b["timeline"]);
}

#[test]
fn test_a_press_after_the_state_still_repeats() {
    // 25 s on the NES: the state is saved at frame 751, and Start at 800 falls inside the 60
    // frames the check runs again. The check must hold it too (2026-12-15: it didn't).
    let (_dir, script) = script("start", &serde_json::json!({"inputs": [[800, "start", 6]]}));
    for rom in ["thwaite/thwaite.nes", "nova/nova.nes"] {
        let args = ["--seconds", "25", "--at", "900", "--script", script.to_str().unwrap()];
        let Some((_work, r)) = capture(rom, "fceumm", &args) else { return };
        assert_eq!(r["ok"], true, "{rom}: {r}");
        assert_eq!(r["state"]["repeats"], true, "{rom}");
    }
}

#[test]
fn test_title_screens_show() {
    // Each game is on its title well before 10 s; a title has something on it.
    for (rom, _, core, _) in GAMES {
        let Some((_work, r)) = capture(rom, core, &["--seconds", "10"]) else { return };
        let last = r["timeline"]["samples"].as_array().unwrap().last().unwrap().clone();
        let (bg, detail) = (last[1].as_f64().unwrap(), last[2].as_f64().unwrap());
        assert!(bg < disc::pixels::BLANK && detail > 0.01, "{rom}: {last}");
    }
}

// On the pinned cores

#[test]
fn test_pinned_cores_make_the_pinned_frames() {
    // Take ids under the pinned cores at these frames, pressing as the script does. The same
    // on the owner's desktop (Arch, gcc 16) and in a clean Debian container (gcc 14), though
    // the two builds' .so files differ (2026-12-15). A moved pin gives other ids only when
    // the core's emulation changed: look at the frames before updating them.
    let at = [60, 300, 900, 1200, 1400];
    let pins = [
        ["a1564160c8367d0c", "0f20213a3bc74f5e", "e5856b767de67788", "ec383f50da7476fc", "ec383f50da7476fc"],
        ["f2d186eafe5b0a40", "55ee417f39a40cba", "fce7729501bbb092", "c031e43288e4eba6", "ea4ca50e092a043c"],
        ["ee08422ed1f59892", "ee08422ed1f59892", "7b5f7d43cd73c0a3", "02cfd7fd636ec6e0", "d6ddde28bb757597"],
        ["d6ee6bf875df716c", "d6ee6bf875df716c", "10902f1e1ed9eb23", "f5a996026f1266f7", "f5a996026f1266f7"],
    ];
    let presses = serde_json::json!({"note": "Start through the title, then hold right and press A",
        "inputs": [[600, "start", 6], [800, "start", 6], [1000, "start", 6], [1100, "right", 300], [1150, "a", 6], [1300, "a", 6]]});
    let (_dir, script) = script("pinned", &presses);
    for ((rom, _, core, _), takes) in GAMES.into_iter().zip(pins) {
        if pinned(core).is_none() {
            return;
        }
        // 25 s: past frame 1400 at 59.7 frames a second
        let mut args = vec!["--seconds", "25", "--script", script.to_str().unwrap()];
        let at = at.map(|f| f.to_string());
        args.extend(at.iter().flat_map(|f| ["--at", f]));
        let Some((_work, r)) = capture(rom, core, &args) else { return };
        assert_eq!(r["ok"], true, "{rom}: {r}");
        assert_eq!(r["recipe"]["core_commit"], disc::cores::pins()[core].commit, "{rom}");
        assert_eq!(takes_at(&r), at.iter().map(|f| f.parse().unwrap()).zip(takes).collect::<Vec<_>>(), "{rom}");
    }
}

#[test]
fn test_pinned_cores_pick_the_pinned_takes() {
    // What a capture keeps with no frames named: the first title's and the first gameplay
    // take's (frame, take id), looked at by eye, 2026-12-15. tests/pick.rs decides the same
    // takes again from the fixtures with no core.
    type Pick = Option<(u64, &'static str)>;
    let picks: [(Pick, Pick); 4] = [
        (Some((414, "fa741a1d6fa17351")), Some((2682, "f4640f9919d0abf5"))),
        (Some((60, "f2d186eafe5b0a40")), Some((4812, "aa84ca3fb63c7987"))),
        (Some((210, "49db4e2819688d5d")), Some((318, "f98d3090caf063a6"))),
        (Some((24, "d6ee6bf875df716c")), Some((2364, "9caa0223fc2484a4"))),
    ];
    for ((rom, system, core, _), (title, snap)) in GAMES.into_iter().zip(picks) {
        if pinned(core).is_none() {
            return;
        }
        let Some((work, r)) = capture(rom, core, &["--seconds", "40"]) else { return };
        assert_eq!(r["ok"], true, "{rom}: {r}");
        let files = |names: Vec<String>| names.into_iter().collect::<std::collections::BTreeSet<_>>();
        let frames = r["frames"].as_array().unwrap();
        assert_eq!(
            files(
                walk(&work.0.join("frames").join(system)).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
            ),
            files(frames.iter().map(|f| f["file"].as_str().unwrap().to_string()).collect()),
            "{rom}"
        );
        let name = rom.split('/').next().unwrap();
        let fixture = std::fs::read(roms().join(format!("../fixtures/{name}.json"))).unwrap();
        let fixture: Value = serde_json::from_slice(&fixture).unwrap();
        // µCity's was recorded before its menus were pressed through and play searched for (dev::FIXTURES).
        let (now, then) = (takes_of(&r), fixture["takes"]["takes"].as_array().unwrap());
        assert!(now.len() == then.len() || name == "ucity" && now.len() > then.len(), "{rom}: {now:?}");
        assert!(then.iter().all(|t| now.contains(t)), "{rom}: the takes the fixture was recorded with: {now:?}");
        let picked = |kind: &str| r["picks"][kind].as_object().map(|p| (p["frame"].as_u64().unwrap(), p["take"].as_str().unwrap()));
        assert_eq!((picked("title"), picked("snap")), (title, snap), "{rom}");
        assert!(frames.iter().filter(|f| f.get("rank").is_some()).all(|f| f["repeats"] == true), "{rom}: rendered again, the same frame");
        assert_eq!(r["recipe"]["policy"], "play");
        let start = r["timeline"]["played"]["from"].as_u64().unwrap() + 1;
        assert_eq!(r["recipe"]["inputs"][0], serde_json::json!([start, "start", 6]), "{rom}");
        // Every kept take is its recipe's frame from power-on, a title Start led to too
        // (Thwaite's, on the landing line): the index's recipe and frame make it again.
        let mut made: std::collections::BTreeMap<String, (Value, Vec<&Value>)> = Default::default();
        for t in r["takes"].as_array().unwrap() {
            let recipe = disc::run::take_recipe(&r, t).unwrap();
            made.entry(disc::run::recipe_id(&recipe).unwrap()).or_insert((recipe, Vec::new())).1.push(t);
        }
        for (id, (recipe, takes)) in made {
            let (_dir, script) = script(&id, &serde_json::json!({"options": recipe["options"], "inputs": recipe["inputs"]}));
            let want: std::collections::BTreeMap<u64, &str> =
                takes.iter().map(|t| (t["frame"].as_u64().unwrap(), t["take"].as_str().unwrap())).collect();
            let seconds = (want.keys().max().unwrap() / 50 + 1).to_string();
            let at: Vec<String> = want.keys().map(|f| f.to_string()).collect();
            let mut args = vec!["--seconds", &seconds, "--script", script.to_str().unwrap()];
            args.extend(at.iter().flat_map(|f| ["--at", f]));
            let (_work, again) = capture(rom, core, &args).unwrap();
            assert_eq!(takes_at(&again).into_iter().collect::<std::collections::BTreeMap<_, _>>(), want, "{rom}: recipe {id}");
        }
    }
}

#[test]
fn test_c64_runs_repeat_after_a_key_press() {
    // The made-up game's intro left by Space and its title by fire, run three times in three
    // processes a second apart: the same frames after each press. Before the clock was
    // pinned, VICE's random key delays gave two outcomes, 4 runs to 2 (2026-12-16).
    if pinned("vice_x64sc").is_none() {
        return;
    }
    let (_game, game) = made_up("c64-keys", true);
    let (_dir, script) = script("c64-keys", &serde_json::json!({"inputs": [[463, "k:space", 6], [625, "b", 25]]}));
    let args = ["--seconds", "50", "--at", "700", "--at", "1200", "--at", "2400", "--script", script.to_str().unwrap()];
    let mut runs = Vec::new();
    for n in 0..3 {
        if n > 0 {
            std::thread::sleep(std::time::Duration::from_millis(1100)); // the host's clock on to another second
        }
        let Some((_work, r)) = capture(game.to_str().unwrap(), "vice_x64sc", &args) else { return };
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["recipe"]["clock"], "1990-01-01");
        runs.push(takes_at(&r).into_iter().map(|(f, t)| (f, t.to_string())).collect::<Vec<_>>());
    }
    assert_eq!(runs[0].len(), 3);
    assert!(runs[0] == runs[1] && runs[0] == runs[2], "{runs:?}");
}
