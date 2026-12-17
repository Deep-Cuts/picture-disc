//! test_cores.py's PinsTest and RecordTest, and `cores build` on a made-up core in a local
//! git repository: fetched at its pin, patched in name order, built, recorded.

use std::path::{Path, PathBuf};
use std::process::Command;

use disc::{cores, systems};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pd-cores-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn test_the_pins_parse() {
    for (name, pin) in cores::pins() {
        let t = &pin.table;
        let s = |k: &str| t[k].as_str().unwrap().to_string();
        assert!(s("repo").starts_with("https://"), "{name}");
        let c = s("committed");
        assert!(c.len() == 10 && c.as_bytes()[4] == b'-' && c.as_bytes()[7] == b'-', "{name}");
        let l = s("licence");
        assert!(["GPL-2.0-only", "GPL-2.0-or-later", "GPL-3.0-only", "GPL-3.0-or-later"].contains(&l.as_str()), "{name}");
        assert!(!s("licence_file").is_empty(), "{name}");
    }
    let order: Vec<String> = cores::pin_order().into_iter().map(|(n, _)| n).collect();
    assert_eq!(order[..2], ["gambatte", "fceumm"]); // cores.toml's order, not sorted
}

#[test]
fn test_every_system_runs_a_pinned_core() {
    let pins = cores::pins();
    for s in systems::systems() {
        for name in std::iter::once(&s.core).chain(s.alternates) {
            let runs = pins[*name].table["systems"].as_array().unwrap();
            assert!(runs.iter().any(|x| x.as_str() == Some(s.id)), "{}", s.id);
        }
    }
    assert_eq!(cores::used(), ["gambatte", "fceumm", "vice_x64sc", "fuse", "dosbox_pure"]);
}

#[test]
fn test_no_core_that_forbids_commercial_use() {
    for name in cores::pins().keys() {
        for nc in ["snes9x", "genesis_plus_gx", "picodrive"] {
            assert!(!name.contains(nc));
        }
    }
}

const GOOD: &str = "[x]\nsystems = [\"gb\"]\nrepo = \"https://example.org/x\"\ncommit = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"\n\
committed = \"2026-12-15\"\nlicence = \"GPL-2.0-only\"\nlicence_file = \"COPYING\"\nmake = [\"make\"]\noutput = \"x_libretro.so\"\n";

#[test]
fn test_a_bad_pin_is_refused() {
    assert_eq!(cores::pins_from(GOOD).unwrap()["x"].commit, "a".repeat(40));
    for bad in [
        GOOD.replace(&"a".repeat(40), "abc"),
        GOOD.replace("x_libretro", "y_libretro"),
        GOOD.replace("make = [\"make\"]", "make = \"make\""),
        format!("{GOOD}ships = true\n"),
        GOOD.replace("licence_file = \"COPYING\"\n", ""),
    ] {
        assert!(cores::pins_from(&bad).is_err(), "{bad}");
    }
}

#[test]
fn test_records() {
    let dir = tmp("records");
    let so = dir.join("gambatte_libretro.so");
    std::fs::write(&so, b"not really a core").unwrap();
    let digest = cores::sha256(&so).unwrap();
    assert_eq!(cores::record_path(&so).file_name().unwrap(), "gambatte_libretro.json");
    // the commit of this very file
    std::fs::write(cores::record_path(&so), format!("{{\"commit\": \"{}\", \"sha256\": \"{digest}\"}}", "c".repeat(40))).unwrap();
    assert_eq!(cores::commit(&so, &digest), Some("c".repeat(40)));
    // a record of another build is ignored: a core replaced by hand keeps the old record beside it
    std::fs::write(cores::record_path(&so), format!("{{\"commit\": \"{}\", \"sha256\": \"{}\"}}", "c".repeat(40), "0".repeat(64))).unwrap();
    assert_eq!(cores::commit(&so, &digest), None);
    // no record, no commit
    std::fs::write(cores::record_path(&so), "{not json").unwrap();
    assert_eq!(cores::commit(&so, &digest), None);
    std::fs::remove_file(cores::record_path(&so)).unwrap();
    assert_eq!(cores::commit(&so, &digest), None);
    let _ = std::fs::remove_dir_all(&dir);
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn test_a_core_is_built_at_its_pin_with_its_patches() {
    let dir = tmp("build");
    let src = dir.join("upstream");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("Makefile"), "all:\n\tprintf 'core %s' \"$$SOURCE_DATE_EPOCH\" > x_libretro.so\n").unwrap();
    std::fs::write(src.join("COPYING"), "GPL\n").unwrap();
    git(&src, &["init", "-q"]);
    git(&src, &["add", "."]);
    git(&src, &["commit", "-q", "-m", "one"]);
    let commit = git(&src, &["rev-parse", "HEAD"]);
    let when = git(&src, &["log", "-1", "--format=%ct"]);
    let toml = GOOD.replace(&"a".repeat(40), &commit).replace("https://example.org/x", &format!("file://{}", src.display()));
    let pin = cores::pins_from(&toml).unwrap().remove("x").unwrap();
    // Two patches, applied in name order: the second needs the first.
    let patches = dir.join("patches").join("x");
    std::fs::create_dir_all(&patches).unwrap();
    std::fs::write(patches.join("0002-second.patch"), "--- a/COPYING\n+++ b/COPYING\n@@ -1,2 +1,3 @@\n GPL\n first\n+second\n").unwrap();
    std::fs::write(patches.join("0001-first.patch"), "--- a/COPYING\n+++ b/COPYING\n@@ -1 +1,2 @@\n GPL\n+first\n").unwrap();
    std::fs::write(patches.join("notes.txt"), "not a patch\n").unwrap();
    let out = dir.join("cores");
    let rec = cores::build("x", &pin, &dir.join("work"), &out, 2, &dir.join("patches")).unwrap();
    let so = out.join("x_libretro.so");
    assert_eq!(std::fs::read_to_string(&so).unwrap(), format!("core {when}"));
    assert_eq!(std::fs::read_to_string(out.join("x_libretro.LICENSE")).unwrap(), "GPL\nfirst\nsecond\n");
    let keys: Vec<&str> = rec.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["core", "repo", "commit", "committed", "licence", "sha256", "bytes", "built", "make", "cc", "cxx", "machine", "libc", "patches"]
    );
    assert_eq!(rec["commit"], commit.as_str());
    assert_eq!(rec["patches"][0]["name"], "0001-first.patch");
    assert_eq!(rec["patches"][1]["sha256"], cores::sha256(&patches.join("0002-second.patch")).unwrap().as_str());
    assert_eq!(cores::commit(&so, &cores::sha256(&so).unwrap()), Some(commit.clone()));
    let written = std::fs::read_to_string(cores::record_path(&so)).unwrap();
    assert!(written.starts_with("{\n \"core\": \"x\",\n") && written.ends_with("}\n"));
    // No patches folder for a core: built as pinned, and its record says nothing of patches.
    let rec = cores::build("x", &pin, &dir.join("work"), &out, 2, &dir.join("nowhere")).unwrap();
    assert!(rec.get("patches").is_none());
    assert_eq!(std::fs::read_to_string(out.join("x_libretro.LICENSE")).unwrap(), "GPL\n");
    // A pin that names another commit than the one fetched stops the build.
    let mut wrong = pin.clone();
    wrong.commit = "b".repeat(40);
    assert!(cores::build("x", &wrong, &dir.join("work"), &out, 2, &dir.join("nowhere")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_the_command_refuses_a_core_with_no_pin() {
    let out =
        Command::new(env!("CARGO_BIN_EXE_picture-disc-rs")).args(["cores", "build", "snes9x", "--out", "/nonexistent"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("no pin for snes9x; pinned: gambatte, fceumm, vice_x64sc, vice_x64, fuse, dosbox_pure (and cwsdpmi)"));
}
