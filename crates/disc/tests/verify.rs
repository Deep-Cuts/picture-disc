//! Contributed takes: sharing a capture, checking a submission by making it again, and what
//! happens to the takes after. No core runs here: a
//! made-up capture stands in for run::capture.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use sha1::{Digest, Sha1};

use disc::library::{File, Hashes};
use disc::{batch, cores, lists, pixels, run, systems, verify};

const DAY: &str = "2026-12-16";
const PLAYED: &str = r#"[[61, "start", 6], [67, "right", 200]]"#;

fn pin() -> String {
    cores::pins()["fceumm"].commit.clone()
}

fn ones(c: char) -> String {
    c.to_string().repeat(16)
}

fn picture(n: u32) -> Vec<u32> {
    (0..256 * 240u32).map(|i| (n.wrapping_mul(0x10305) + (i % 11) * 0x40) & 0xFF_FFFF).collect()
}

fn recipe(inputs: Value, commit: &str, more: Value) -> Value {
    let mut r = json!({"runner": run::RUNNER, "core": "fceumm", "core_commit": commit, "core_sha256": "0".repeat(64),
                       "options": {"fceumm_overscan_h": "0"}, "policy": "play", "inputs": inputs, "bios": null});
    for (k, v) in more.as_object().into_iter().flatten() {
        r[k] = v.clone();
    }
    r
}

fn played() -> Value {
    serde_json::from_str(PLAYED).unwrap()
}

/// A pad capture: the title Start led to (landing), one still title on the untouched boot
/// before anything was pressed, a gameplay take on the played line, and a boot frame after.
fn report(lines: bool) -> Value {
    let mut r = json!({"ok": true, "system": "nes", "sha1": "ab".repeat(20), "name": "Secret Name (USA).nes",
        "recipe": recipe(played(), &pin(), json!({})), "takes": [
            {"kind": "title", "rank": 1, "line": "landing", "frame": 210, "take": ones('1')},
            {"kind": "title", "rank": 2, "line": "boot", "frame": 48, "take": ones('2')},
            {"kind": "snap", "rank": 1, "line": "played", "frame": 318, "take": ones('3'), "score": 0.8},
            {"kind": "snap", "rank": 2, "line": "boot", "frame": 600, "take": ones('4'), "score": 0.5}],
        "rejects": []});
    r["recipe_id"] = run::recipe_id(&r["recipe"]).unwrap().into();
    if lines {
        r["lines"] = json!({"boot": [], "landing": [[61, "start", 6]]});
    }
    r
}

fn without(v: &Value, k: &str) -> Value {
    let mut v = v.clone();
    v.as_object_mut().unwrap().remove(k);
    v
}

// -- RecipeTest -----------------------------------------------------------------------

#[test]
fn test_each_take_gets_the_presses_of_its_line() {
    let r = report(true);
    let got = |i: usize| run::take_recipe(&r, &r["takes"][i]).unwrap();
    assert_eq!(got(2), r["recipe"]); // the played line's own
    assert_eq!(got(1), r["recipe"]); // boot, before anything was pressed
    assert_eq!(got(3)["inputs"], json!([])); // boot, after the played line's Start
    assert_eq!(got(0)["inputs"], json!([[61, "start", 6]]));
    assert_eq!(without(&got(0), "inputs"), without(&r["recipe"], "inputs"));
}

#[test]
fn test_a_report_from_before_lines() {
    let r = report(false);
    assert_eq!(run::take_recipe(&r, &r["takes"][0]), None); // the landing line's press isn't known
    assert_eq!(run::take_recipe(&r, &r["takes"][3]).unwrap()["inputs"], json!([])); // the untouched boot is
    assert_eq!(run::take_recipe(&r, &r["takes"][2]).unwrap(), r["recipe"]);
}

#[test]
fn test_share() {
    let sub = verify::share(&report(true)).unwrap();
    assert_eq!(sub["format"], verify::FORMAT);
    let shown: Vec<(String, i64, String)> = sub["takes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["kind"].as_str().unwrap().into(), t["frame"].as_i64().unwrap(), t["take"].as_str().unwrap().into()))
        .collect();
    assert_eq!(
        shown,
        [
            ("title".into(), 210, ones('1')),
            ("title".into(), 48, ones('2')),
            ("snap".into(), 318, ones('3')),
            ("snap".into(), 600, ones('4'))
        ]
    );
    assert_eq!(sub["recipes"].as_object().unwrap().len(), 3);
    for t in sub["takes"].as_array().unwrap() {
        let rid = t["recipe"].as_str().unwrap();
        assert_eq!(run::recipe_id(&sub["recipes"][rid]).unwrap(), rid);
    }
    let text = sub.to_string();
    assert!(!text.contains("Secret"));
    assert!(!text.contains("png"));
    assert_eq!(verify::problems(&sub, &cores::pins()), Vec::<String>::new());
    let mut none = report(true);
    none["takes"] = json!([]);
    assert!(verify::share(&none).is_err());
}

#[test]
fn test_nothing_that_says_where_the_dump_is() {
    let mut sub = verify::share(&report(true)).unwrap();
    let path = Path::new("/srv/roms/Secret Name (USA).nes");
    assert_eq!(verify::private(&sub, path), Vec::<String>::new());
    let rid = sub["takes"][0]["recipe"].as_str().unwrap().to_string();
    sub["recipes"][&rid]["content_name"] = "Secret Name (USA).nes".into();
    assert_eq!(verify::private(&sub, path), ["the file's name 'Secret Name (USA).nes'"]);
}

#[test]
fn test_parse_an_issue_body() {
    let sub = verify::share(&report(true)).unwrap();
    let body = format!(
        "### System\n\nnes\n\n### Submission\n\n```json\n{}\n```\n\n### Checks\n\n- [X] I captured it from my own copy\n",
        disc::json::dumps(&sub, Some(1))
    );
    assert_eq!(verify::parse(&body).unwrap(), sub);
    assert_eq!(verify::parse(&disc::json::dumps(&sub, None)).unwrap(), sub);
    assert!(verify::parse("no json here").is_err());
}

#[test]
fn test_problems() {
    let pins = cores::pins();
    let sub = verify::share(&report(true)).unwrap();
    let mut odd = sub.clone();
    odd["format"] = "x".into();
    assert_eq!(verify::problems(&odd, &pins), [format!("not a submission of format '{}'", verify::FORMAT)]);
    let mut bad = sub.clone();
    let rid = bad["takes"][0]["recipe"].as_str().unwrap().to_string();
    bad["recipes"][&rid]["inputs"] = json!([]); // no longer its id's recipe
    assert_eq!(verify::problems(&bad, &pins), [format!("recipe {rid}: isn't the recipe its id names")]);
    let with = |r: Value| {
        let rid = run::recipe_id(&r).unwrap();
        let mut take = sub["takes"][2].clone();
        take["recipe"] = rid.clone().into();
        let mut s = sub.clone();
        s["recipes"] = json!({ rid: r });
        s["takes"] = json!([take]);
        verify::problems(&s, &pins)
    };
    assert!(with(recipe(played(), &"1".repeat(40), json!({})))[0].contains("wasn't built at the pin"));
    // a patch the pin doesn't list could give other frames
    let patched = json!({"core_patches": [{"name": "0009-mine.patch", "sha256": "0".repeat(12)}]});
    assert!(with(recipe(played(), &pin(), patched))[0].contains("wasn't built at the pin"));
    assert!(with(recipe(played(), &pin(), json!({"runner": 0})))[0].contains("made by runner 0"));
    let mut odd = sub.clone();
    odd["takes"] = json!([{"kind": "title", "frame": 210, "take": "xyz", "recipe": sub["takes"][0]["recipe"]}]);
    assert!(verify::problems(&odd, &pins)[0].contains("a take is its kind"));
}

#[test]
fn test_a_dos_recipe_starts_what_it_started() {
    let r = recipe(json!([]), &pin(), json!({"start": {"how": "program", "path": "GAMES\\KILO.EXE", "args": "-x", "drive": "D"}}));
    assert_eq!(verify::script(&r).unwrap()["start"], "D:\\GAMES\\KILO.EXE -x");
    let r = recipe(json!([]), &pin(), json!({"start": {"how": "conf", "path": "", "args": ""}, "joystick": true}));
    assert!(verify::script(&r).unwrap().get("start").is_none()); // the same rules choose it again
    assert_eq!(verify::script(&r).unwrap()["joystick"], true);
    let r = recipe(json!([[60, "g:120,80+g:fire", 6]]), &pin(), json!({"plug": "zapper"}));
    assert_eq!(verify::script(&r).unwrap()["plug"], "zapper");
}

// -- VerifyTest -----------------------------------------------------------------------

/// A capture asked for: the dump's file name, the system, the frames and the presses.
type Call = (String, String, Vec<i64>, Value);

/// The owner's work folder: a copy of the dump, the lists, a core at its pin.
struct Owner {
    root: PathBuf,
    work: PathBuf,
    cores: PathBuf,
    rom: PathBuf,
    sha1: String,
    sub: Value,
    calls: RefCell<Vec<Call>>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn keep_listed(work: &Path, blob: char, sha1s: &[String]) {
    let name = systems::get("nes").unwrap().lists[0];
    lists::write(&lists::kept(work, "no-intro", name), "test", &blob.to_string().repeat(40), sha1s, lists::HEADER).unwrap();
}

fn scan(work: &Path, rom: &Path, sha1: &str) {
    let meta = std::fs::metadata(rom).unwrap();
    let mtime = std::os::unix::fs::MetadataExt::mtime(&meta) * 1_000_000_000 + std::os::unix::fs::MetadataExt::mtime_nsec(&meta);
    let mut h = Hashes::new(work);
    h.add(File {
        path: rom.display().to_string(),
        size: meta.len() as i64,
        mtime,
        want: String::new(),
        sha1: Some(sha1.into()),
        system: Some("nes".into()),
        headerless: None,
        bytes: meta.len() as i64,
        error: None,
        programs: None,
        keyed: 0,
    })
    .unwrap();
    h.close().unwrap();
}

impl Owner {
    fn new(name: &str) -> Owner {
        let root = std::env::temp_dir().join(format!("pd-verify-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (work, cores_dir) = (root.join("work"), root.join("cores"));
        let rom = root.join("library").join("My Copy.nes");
        std::fs::create_dir_all(rom.parent().unwrap()).unwrap();
        let mut data = b"NES\x1a".to_vec();
        data.extend(0u8..200);
        std::fs::write(&rom, &data).unwrap();
        let sha1 = pixels::hex(&Sha1::digest(&data));
        scan(&work, &rom, &sha1);
        keep_listed(&work, '0', std::slice::from_ref(&sha1));
        std::fs::create_dir_all(&cores_dir).unwrap();
        let so = cores_dir.join("fceumm_libretro.so");
        std::fs::write(&so, b"not a core").unwrap();
        std::fs::write(cores::record_path(&so), json!({"sha256": cores::sha256(&so).unwrap(), "commit": pin()}).to_string()).unwrap();
        let mut r = report(true);
        r["sha1"] = sha1.clone().into();
        let sub = verify::share(&r).unwrap();
        Owner { root, work, cores: cores_dir, rom, sha1, sub, calls: RefCell::new(Vec::new()) }
    }

    /// run::capture with frames named as the core would answer it: each frame's take is the
    /// submission's (or `wrong` ones made otherwise), its PNG written with the credit.
    #[allow(clippy::too_many_arguments)]
    fn capture(&self, rom: &Path, out: &Path, system: &str, seconds: f64, at: &[i64], script: &Value, wrong: &[i64]) -> Value {
        self.calls.borrow_mut().push((
            rom.file_name().unwrap().to_string_lossy().into(),
            system.into(),
            at.to_vec(),
            script["inputs"].clone(),
        ));
        let takes = self.sub["takes"].as_array().unwrap();
        let by_frame = |f: i64| takes.iter().find(|t| t["frame"] == f).unwrap()["take"].as_str().unwrap().to_string();
        std::fs::create_dir_all(out).unwrap();
        let mut made = Vec::new();
        for &f in at {
            let take = if wrong.contains(&f) { "9".repeat(16) } else { by_frame(f) };
            let n = take.chars().next().unwrap().to_digit(10).unwrap();
            let png = pixels::png(256, 240, &picture(if n <= 4 { n } else { 9 }), Some(&pixels::credit(system, &self.sha1))).unwrap();
            std::fs::write(out.join(format!("{take}.png")), png).unwrap();
            made.push(json!({"frame": f, "take": take, "file": format!("{take}.png")}));
        }
        let rid = takes.iter().find(|t| t["frame"] == at[0]).unwrap()["recipe"].as_str().unwrap().to_string();
        let mut ran = self.sub["recipes"][&rid].clone();
        ran["policy"] = "script".into();
        ran["frames"] = ((seconds * 60.0).round_ties_even() as i64).into();
        json!({"ok": true, "recipe": ran, "frames": made})
    }

    fn verify_with(&self, sub: &Value, by: &str, capture: &verify::Capture) -> verify::Outcome {
        verify::verify(&self.work, &self.cores, sub, by, "#7", Some(DAY), Some(capture), None)
    }

    fn verify(&self) -> verify::Outcome {
        let cap =
            |_: &Path, rom: &Path, out: &Path, s: &str, secs: f64, at: &[i64], sc: &Value| self.capture(rom, out, s, secs, at, sc, &[]);
        self.verify_with(&self.sub, "octo-cat", &cap)
    }

    fn calls(&self) -> Vec<(String, String, Vec<i64>)> {
        let mut c: Vec<_> = self.calls.borrow().iter().map(|(a, b, c, _)| (a.clone(), b.clone(), c.clone())).collect();
        c.sort();
        c
    }
}

/// A PNG's tEXt Comment.
fn png_comment(data: &[u8]) -> Option<String> {
    let mut at = 8;
    while at + 8 <= data.len() {
        let n = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        let (kind, body) = (&data[at + 4..at + 8], &data[at + 8..at + 8 + n]);
        if kind == b"tEXt" && body.starts_with(b"Comment\0") {
            return Some(body[8..].iter().map(|&b| b as char).collect());
        }
        at += 12 + n;
    }
    None
}

#[test]
fn test_the_takes_go_in() {
    let o = Owner::new("in");
    let r = o.verify();
    assert_eq!(r.state, "in", "{:?}", r.lines);
    assert_eq!(r.added.len(), 4);
    let nes = |at: &[i64]| ("My Copy.nes".to_string(), "nes".to_string(), at.to_vec());
    assert_eq!(o.calls(), [nes(&[48, 318]), nes(&[210]), nes(&[600])]);
    let got = verify::contributed(&o.work, "nes", &o.sha1);
    let who: Vec<(String, String, String, String)> =
        got.takes.iter().map(|t| [&t["take"], &t["by"], &t["ref"], &t["day"]].map(|v| v.as_str().unwrap().to_string()).into()).collect();
    let want: Vec<(String, String, String, String)> =
        ['1', '2', '3', '4'].iter().map(|c| (ones(*c), "octo-cat".into(), "#7".into(), DAY.into())).collect();
    assert_eq!(who, want);
    let mut ids: Vec<&String> = got.recipes.keys().collect();
    ids.sort();
    let mut theirs: Vec<&String> = o.sub["recipes"].as_object().unwrap().keys().collect();
    theirs.sort();
    assert_eq!(ids, theirs);
    for t in &got.takes {
        let png = o.work.join("frames/nes").join(&o.sha1).join(format!("{}.png", t["take"].as_str().unwrap()));
        assert_eq!(png_comment(&std::fs::read(png).unwrap()), Some(pixels::credit("nes", &o.sha1)));
    }
    // Sent again: nothing new.
    assert_eq!(o.verify().added, Vec::<String>::new());
}

#[test]
fn test_what_differed() {
    let o = Owner::new("differs");
    let cap = |_: &Path, rom: &Path, out: &Path, s: &str, secs: f64, at: &[i64], sc: &Value| o.capture(rom, out, s, secs, at, sc, &[318]);
    let r = o.verify_with(&o.sub, "octo-cat", &cap);
    assert_eq!(r.state, "differs");
    assert_eq!(r.lines, [format!("snap {} at frame 318: made {} here", ones('3'), ones('9'))]);
    assert!(!verify::contributed_path(&o.work, "nes", &o.sha1).exists());

    let otherwise = |_: &Path, rom: &Path, out: &Path, s: &str, secs: f64, at: &[i64], sc: &Value| {
        let mut out = o.capture(rom, out, s, secs, at, sc, &[]);
        out["recipe"]["options"] = json!({"fceumm_overscan_h": "8"});
        out
    };
    let r = o.verify_with(&o.sub, "octo-cat", &otherwise);
    assert_eq!(r.state, "differs");
    assert!(r.lines[0].contains("option fceumm_overscan_h: '0' there, '8' here"), "{:?}", r.lines);
}

#[test]
fn test_no_copy_waits() {
    let o = Owner::new("waits");
    std::fs::remove_file(&o.rom).unwrap();
    let r = o.verify();
    assert_eq!(r.state, "waits");
    assert!(o.calls().is_empty());
    let mut data = b"NES\x1a".to_vec();
    data.extend(0u8..201); // another dump at that path now
    std::fs::write(&o.rom, data).unwrap();
    assert_eq!(o.verify().state, "waits");
}

#[test]
fn test_refused_and_errors() {
    let o = Owner::new("refused");
    let cap = |_: &Path, rom: &Path, out: &Path, s: &str, secs: f64, at: &[i64], sc: &Value| o.capture(rom, out, s, secs, at, sc, &[]);
    assert_eq!(o.verify_with(&o.sub, "not a login", &cap).state, "refused");
    keep_listed(&o.work, '1', &[]);
    let r = o.verify();
    assert_eq!(r.state, "refused");
    assert!(r.lines[0].contains("no public dump list names"));
    keep_listed(&o.work, '2', std::slice::from_ref(&o.sha1));
    std::fs::write(o.cores.join("fceumm_libretro.so"), b"another build").unwrap();
    let r = o.verify();
    assert_eq!(r.state, "error");
    assert!(r.lines[0].contains("built at its pin"));
    assert!(o.calls().is_empty());
}

#[test]
fn test_a_take_the_capture_here_already_has() {
    let o = Owner::new("known");
    let mut own = report(true);
    own["sha1"] = o.sha1.clone().into();
    own["takes"] = json!([own["takes"][2]]);
    batch::save_report(&o.work, &own).unwrap();
    let r = o.verify();
    assert_eq!((r.state, r.known, r.added.len()), ("in", vec![ones('3')], 3));
}

#[test]
fn test_reviewed_then_published_with_its_credit() {
    let o = Owner::new("merged");
    assert_eq!(o.verify().state, "in");
    let page = disc::sheet::data(&o.work, &o.work.join("sheet.html"), &disc::sheet::reports(&o.work, None), &[], false);
    let shown: Vec<(String, String)> = page["dumps"][0]["takes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["take"].as_str().unwrap().into(), t["by"].as_str().unwrap_or("").into()))
        .collect();
    assert_eq!(shown, ['1', '2', '3', '4'].map(|c| (ones(c), "octo-cat".to_string())));
    // Unreviewed, none goes out; marked, they do, with the contributor's login and recipes.
    let masters = o.root.join("masters");
    std::fs::create_dir_all(&masters).unwrap();
    std::fs::write(masters.join("withdrawn.tsv"), "").unwrap();
    std::fs::write(
        masters.join("README.md"),
        "## Fair use\n\nFor criticism, review, news reporting or teaching, not for commercial use; no rights claimed; takedown on request.\n",
    )
    .unwrap();
    let day = DAY;
    let p = disc::publish::build(&o.work, Some(&masters), &[], false, None, day).unwrap();
    assert!(p.rows.is_empty());
    let v = |kind: &str, take: char, verdict: &str, reason: &str, r: &str| disc::verdicts::Verdict {
        system: "nes".into(),
        sha1: o.sha1.clone(),
        kind: kind.into(),
        take: ones(take),
        verdict: verdict.into(),
        reason: reason.into(),
        r#ref: r.into(),
        day: day.into(),
    };
    let mine = [v("title", '1', "best", "", "#7"), v("snap", '3', "ok", "", "#7"), v("snap", '4', "bad", "title", "")];
    disc::verdicts::write(&o.work.join("verdicts.tsv"), &mine).unwrap();
    let p = disc::publish::build(&o.work, Some(&masters), &[], false, None, day).unwrap();
    let rows: Vec<(&str, usize, &str, &str, &str, &str)> =
        p.rows.iter().map(|t| (t.kind.as_str(), t.rank, t.take.as_str(), t.frame.as_str(), t.by.as_str(), t.day.as_str())).collect();
    assert_eq!(rows, [("title", 1, ones('1').as_str(), "210", "octo-cat", day), ("snap", 1, ones('3').as_str(), "318", "octo-cat", day)]);
    assert!(std::fs::read_to_string(masters.join("frames").join("nes.tsv")).unwrap().contains("\tocto-cat\t"));
    assert_eq!(p.recipes[&p.rows[0].recipe]["inputs"], json!([[61, "start", 6]]));
    // The verdicts on contributed takes aren't counted as gone by make check's replay.
    assert!(disc::verdicts::replay(&o.work, &mine).gone.is_empty());
    assert_eq!(verify::every_contributed(&o.work, None), [("nes".to_string(), o.sha1.clone())]);
}

#[test]
fn test_the_command() {
    let o = Owner::new("command");
    let sub = o.root.join("issue.md");
    std::fs::write(&sub, format!("### Submission\n\n```json\n{}\n```\n", disc::json::dumps(&o.sub, None))).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_picture-disc"))
        .args([
            "verify",
            sub.to_str().unwrap(),
            "--by",
            "octo-cat",
            "--work",
            o.work.to_str().unwrap(),
            "--cores",
            o.cores.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(4)); // the made-up core can't run: an error, said plainly
    assert!(String::from_utf8_lossy(&out.stdout).contains("verify: error"));
}
