//! The pins, the build records, and `cores build` on a made-up core in a local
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
        assert!(
            [
                "Artistic-2.0",
                "BSD-3-Clause",
                "GPL-2.0-only",
                "GPL-2.0-or-later",
                "GPL-3.0-only",
                "GPL-3.0-or-later",
                "LicenseRef-noncommercial",
                "MIT",
                "MPL-2.0",
                "Zlib"
            ]
            .contains(&l.as_str()),
            "{name}"
        );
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
    assert_eq!(
        cores::used(),
        [
            "gambatte",
            "fceumm",
            "vice_x64sc",
            "fuse",
            "dosbox_pure",
            "prosystem",
            "mednafen_ngp",
            "mednafen_pce_fast",
            "mednafen_wswan",
            "handy",
            "a5200",
            "virtualjaguar",
            "gearsystem",
            "pcsx_rearmed",
            "gearcoleco",
            "stella2014",
            "blastem",
            "mednafen_supafaust",
            "mgba",
            "parallel_n64",
            "geolith",
            "puae",
            "applewin",
            "jgenesis",
            "mame",
            "mednafen_supergrafx",
            "pokemini",
            "sameduck",
            "mednafen_vb",
            "freechaf",
            "vecx",
            "o2em",
            "freeintv",
            "bluemsx",
            "neocd",
            "cap32",
            "potator",
            "picodrive",
            "snes9x",
            "mednafen_saturn",
            "mednafen_pcfx",
            "scummvm",
            "mame_samcoupe",
            "mame_boards",
            "flycast",
            "ppsspp",
            "dolphin",
            "pcsx2"
        ]
    );
}

// A core that forbids commercial use is pinned only where the owner approved it, for capture,
// and says so in its licence.
#[test]
fn test_noncommercial_cores_are_the_approved_ones_and_say_so() {
    const APPROVED: [&str; 5] = ["neocd", "cap32", "potator", "picodrive", "snes9x"];
    for (name, pin) in cores::pins() {
        for never in ["genesis_plus_gx", "fmsx"] {
            assert!(!name.contains(never), "{name}");
        }
        let noncommercial = pin.table["licence"].as_str() == Some("LicenseRef-noncommercial");
        assert_eq!(noncommercial, APPROVED.contains(&name.as_str()), "{name}");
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
        format!("{GOOD}patches = [\"a.patch\"]\n"),
        format!("{GOOD}patches = [{{ file = \"s/a.patch\", sha256 = \"abc\", changes_frames = false }}]\n"),
        format!("{GOOD}patches = [{{ file = \"s/a.patch\", sha256 = \"{}\" }}]\n", "b".repeat(64)),
        format!("{GOOD}patches = [{0}, {0}]\n", listed("s/a.patch", &"b".repeat(64), false)),
        format!("{GOOD}patches = [{}]\n", listed("s/a.patch", &"b".repeat(64), true).replace(" }", ", whole_states = 1 }")),
        format!("{GOOD}patches = [{}]\n", listed("s/a.patch", &"b".repeat(64), true).replace(" }", ", whole = true }")),
        format!("{GOOD}flags = \"-O3\"\n"),
        format!("{GOOD}flags = [\"-O3; true\"]\n"),
        format!("{GOOD}flags = [\"core.c\"]\n"),
        format!("{GOOD}train = [\"libbet\"]\n"),
        format!("{GOOD}train = [{{ game = \"tetris\", frames = 60 }}]\n"),
        format!("{GOOD}train = [{{ game = \"libbet\", frames = 0 }}]\n"),
    ] {
        assert!(cores::pins_from(&bad).is_err(), "{bad}");
    }
}

/// A patch as cores.toml lists it.
fn listed(file: &str, sha256: &str, changes_frames: bool) -> String {
    format!("{{ file = \"{file}\", sha256 = \"{sha256}\", changes_frames = {changes_frames} }}")
}

#[test]
fn test_the_pins_patches_are_the_files_kept() {
    // Every patch in cores/patches is one a core is built with, as it was when it was pinned.
    let root = Path::new(cores::PATCHES);
    let mut pinned = std::collections::BTreeSet::new();
    for (name, pin) in cores::pins() {
        for p in &pin.patches {
            assert_eq!(cores::sha256(&root.join(&p.file)).unwrap(), p.sha256, "{name}: {}", p.file);
            pinned.insert(root.join(&p.file));
        }
    }
    let mut kept = std::collections::BTreeSet::new();
    for folder in std::fs::read_dir(root).unwrap().flatten().filter(|e| e.path().is_dir()) {
        kept.extend(
            std::fs::read_dir(folder.path()).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "patch")),
        );
    }
    assert_eq!(kept, pinned);
    // The fast C64 core takes x64sc's patches in x64sc's order, but for its VIC-II's and the
    // whole states.
    let files = |core: &str| cores::pins()[core].patches.iter().map(|p| p.file.clone()).collect::<Vec<_>>();
    let shared: Vec<String> = files("vice_x64sc").into_iter().filter(|f| !f.contains("vicii") && !f.contains("whole-states")).collect();
    assert_eq!(files("vice_x64"), shared);
    assert!(shared.len() < files("vice_x64sc").len());
}

#[test]
fn test_only_patches_that_change_frames_make_another_pin() {
    let (pure, keys) = ("b".repeat(64), "c".repeat(64));
    let toml = format!("{GOOD}patches = [{}, {}]\n", listed("s/1-pure.patch", &pure, false), listed("s/2-keys.patch", &keys, true));
    let pin = &cores::pins_from(&toml).unwrap()["x"];
    let commit = "a".repeat(40);
    let one = |name: &str, sha: &str| serde_json::json!({"name": name, "sha256": sha});
    let (p, k) = (one("1-pure.patch", &pure[..12]), one("2-keys.patch", &keys[..12]));
    let at = |patches: serde_json::Value| pin.at(Some(&commit), Some(&patches));
    assert!(at(serde_json::json!([p, k])));
    assert!(at(serde_json::json!([k]))); // made before the pure patch: the same frames
    assert!(at(serde_json::json!([one("1-pure.patch", &pure), one("2-keys.patch", &keys)]))); // a build record's
    assert!(!at(serde_json::json!([p]))); // without the one that changes them
    assert!(!pin.at(Some(&commit), None));
    assert!(!at(serde_json::json!([k, one("3-else.patch", &pure[..12])]))); // one the pin doesn't list
    assert!(!at(serde_json::json!([k, one("1-pure.patch", &keys[..12])]))); // another version of it
    assert!(!at(serde_json::json!([k, one("1-pure.patch", "b")]))); // too short to name one
    assert!(!at(serde_json::json!("patched")));
    assert!(!pin.at(Some(&"d".repeat(40)), Some(&serde_json::json!([p, k]))));
    // The C64's whole states change frames: a capture from before them is another pin's.
    let vice = &cores::pins()["vice_x64sc"];
    assert!(!vice.made(&serde_json::json!({"core_commit": vice.commit})));
    let all: Vec<_> = vice.patches.iter().map(|p| one(p.file.rsplit('/').next().unwrap(), &p.sha256[..12])).collect();
    assert!(vice.made(&serde_json::json!({"core_commit": vice.commit, "core_patches": all})));
    assert!(cores::whole_states(&cores::pins(), &serde_json::json!(all)));
}

#[test]
fn test_patch_also_sha256_and_systems_scoping() {
    let (pure_now, pure_old, cdtv_only) = ("b".repeat(64), "e".repeat(64), "c".repeat(64));
    let commit = "a".repeat(40);
    let one = |name: &str, sha: &str| serde_json::json!({"name": name, "sha256": sha});
    let base = GOOD.replace("systems = [\"gb\"]", "systems = [\"amiga\", \"cdtv\"]");
    let toml = format!(
        "{base}patches = [\
         {{ file = \"s/1-pure.patch\", sha256 = \"{pure_now}\", changes_frames = false, also_sha256 = [\"{pure_old}\"] }}, \
         {{ file = \"s/2-cdtv.patch\", sha256 = \"{cdtv_only}\", changes_frames = true, systems = [\"cdtv\"] }}\
         ]\n"
    );
    let pin = &cores::pins_from(&toml).unwrap()["x"];
    let old_pure = one("1-pure.patch", &pure_old[..12]);
    let now_pure = one("1-pure.patch", &pure_now[..12]);
    let cdtv = one("2-cdtv.patch", &cdtv_only[..12]);

    // also_sha256 is accepted for historical recipes, rejected for built cores.
    let rec_old = serde_json::json!({"core_commit": commit, "core_patches": [old_pure, cdtv]});
    let built_old = serde_json::json!({"commit": commit, "patches": [{"name": "1-pure.patch", "sha256": pure_old}, {"name": "2-cdtv.patch", "sha256": cdtv_only}]});
    assert!(pin.made_for(&rec_old, "cdtv"));
    assert!(pin.made_for(&rec_old, "amiga"));
    assert!(!pin.built(&built_old));

    // systems = ["cdtv"] is required for built cores and cdtv recipes, optional for amiga recipes.
    let rec_amiga = serde_json::json!({"core_commit": commit, "core_patches": [now_pure]});
    let built_no_cdtv = serde_json::json!({"commit": commit, "patches": [{"name": "1-pure.patch", "sha256": pure_now}]});
    assert!(pin.made_for(&rec_amiga, "amiga"));
    assert!(!pin.made_for(&rec_amiga, "cdtv"));
    assert!(!pin.built(&built_no_cdtv));

    // Invalid configs are rejected by pins_from.
    let bad_also_cf = format!(
        "{base}patches = [{{ file = \"s/a.patch\", sha256 = \"{pure_now}\", changes_frames = true, also_sha256 = [\"{pure_old}\"] }}]\n"
    );
    let bad_also_hex =
        format!("{base}patches = [{{ file = \"s/a.patch\", sha256 = \"{pure_now}\", changes_frames = false, also_sha256 = [\"abc\"] }}]\n");
    let bad_sys_pure =
        format!("{base}patches = [{{ file = \"s/a.patch\", sha256 = \"{pure_now}\", changes_frames = false, systems = [\"cdtv\"] }}]\n");
    let bad_sys_empty =
        format!("{base}patches = [{{ file = \"s/a.patch\", sha256 = \"{pure_now}\", changes_frames = true, systems = [] }}]\n");
    let bad_sys_unknown =
        format!("{base}patches = [{{ file = \"s/a.patch\", sha256 = \"{pure_now}\", changes_frames = true, systems = [\"nes\"] }}]\n");
    for bad in [bad_also_cf, bad_also_hex, bad_sys_pure, bad_sys_empty, bad_sys_unknown] {
        assert!(cores::pins_from(&bad).is_err(), "{bad}");
    }
}

#[test]
fn test_a_core_with_whole_states_is_known_by_its_patches() {
    let (pure, whole) = ("b".repeat(64), "c".repeat(64));
    let says = listed("s/2-whole.patch", &whole, true).replace(" }", ", whole_states = true }");
    let pins = cores::pins_from(&format!("{GOOD}patches = [{}, {says}]\n", listed("s/1-pure.patch", &pure, false))).unwrap();
    let one = |name: &str, sha: &str| serde_json::json!({"name": name, "sha256": sha});
    let (p, w) = (one("1-pure.patch", &pure[..12]), one("2-whole.patch", &whole[..12]));
    assert!(cores::whole_states(&pins, &serde_json::json!([p, w])));
    assert!(!cores::whole_states(&pins, &serde_json::json!([p])));
    assert!(!cores::whole_states(&pins, &serde_json::json!([one("2-whole.patch", &pure[..12])]))); // another version
    assert!(!cores::whole_states(&pins, &serde_json::Value::Null)); // a core built without patches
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
    // a recipe names the patches in the core; one built without any says nothing
    assert_eq!(cores::recipe_patches(&so, &digest), None);
    let patched = serde_json::json!({"commit": "c".repeat(40), "sha256": digest,
                                     "patches": [{"name": "0001-a.patch", "sha256": "d".repeat(64)}]});
    std::fs::write(cores::record_path(&so), patched.to_string()).unwrap();
    let named = serde_json::json!([{"name": "0001-a.patch", "sha256": "d".repeat(12)}]);
    assert_eq!(cores::recipe_patches(&so, &digest), Some(named));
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
    // Two patches, applied in the order the pin lists them: the second needs the first.
    let patches = dir.join("patches").join("x");
    std::fs::create_dir_all(&patches).unwrap();
    std::fs::write(patches.join("0002-second.patch"), "--- a/COPYING\n+++ b/COPYING\n@@ -1,2 +1,3 @@\n GPL\n first\n+second\n").unwrap();
    std::fs::write(patches.join("0001-first.patch"), "--- a/COPYING\n+++ b/COPYING\n@@ -1 +1,2 @@\n GPL\n+first\n").unwrap();
    std::fs::write(patches.join("0003-unlisted.patch"), "not in the pin\n").unwrap();
    let sha = |f: &str| cores::sha256(&patches.join(f)).unwrap();
    let toml = GOOD.replace(&"a".repeat(40), &commit).replace("https://example.org/x", &format!("file://{}", src.display()));
    let toml = format!(
        "{toml}patches = [{}, {}]\n",
        listed("x/0001-first.patch", &sha("0001-first.patch"), false),
        listed("x/0002-second.patch", &sha("0002-second.patch"), true)
    );
    let pin = cores::pins_from(&toml).unwrap().remove("x").unwrap();
    let out = dir.join("cores");
    let paths = |patches: &str| cores::Paths {
        root: dir.join("work"),
        out: out.clone(),
        patches: dir.join(patches),
        tests: cores::TESTS.into(),
        jobs: 2,
    };
    let rec = cores::build("x", &pin, &paths("patches")).unwrap();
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
    // What a recipe says of it, and that it is the pin.
    let digest = cores::sha256(&so).unwrap();
    let said = cores::recipe_patches(&so, &digest).unwrap();
    assert_eq!(said[1], serde_json::json!({"name": "0002-second.patch", "sha256": sha("0002-second.patch")[..12]}));
    assert!(pin.built(&rec) && pin.at(Some(&commit), Some(&said)));
    // A patch changed since it was pinned, or missing, stops the build.
    std::fs::write(patches.join("0002-second.patch"), "--- a/COPYING\n+++ b/COPYING\n@@ -1 +1,2 @@\n GPL\n+other\n").unwrap();
    assert!(cores::build("x", &pin, &paths("patches")).unwrap_err().contains("isn't the patch"));
    assert!(cores::build("x", &pin, &paths("nowhere")).is_err());
    // Without patches (--unpatched): as pinned, its record and a recipe say nothing of patches,
    // and it isn't this pin, whose second patch changes frames.
    let mut pin = pin;
    let patched = pin.clone();
    pin.patches.clear();
    let rec = cores::build("x", &pin, &paths("nowhere")).unwrap();
    assert!(rec.get("patches").is_none());
    assert_eq!(cores::recipe_patches(&so, &cores::sha256(&so).unwrap()), None);
    assert!(pin.built(&rec) && !patched.built(&rec));
    assert_eq!(std::fs::read_to_string(out.join("x_libretro.LICENSE")).unwrap(), "GPL\n");
    // A pin that names another commit than the one fetched stops the build.
    let mut wrong = pin.clone();
    wrong.commit = "b".repeat(40);
    // The remote saying it hasn't the commit stops at once, with no waits for a dropped fetch.
    let started = std::time::Instant::now();
    assert!(cores::build("x", &wrong, &paths("nowhere")).is_err());
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "{:?}", started.elapsed());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The made-up core of fakecore/core.c as an upstream of its own, with this makefile.
fn upstream(dir: &Path, makefile: &str) -> cores::Pin {
    let core = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fakecore/core.c")).unwrap();
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("Makefile"), makefile).unwrap();
    std::fs::write(dir.join("core.c"), &core).unwrap();
    std::fs::write(dir.join("other.c"), core.replace("#define W 96", "#define W 88")).unwrap();
    std::fs::write(dir.join("COPYING"), "GPL\n").unwrap();
    git(dir, &["init", "-q"]);
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "one"]);
    let toml = GOOD.replace(&"a".repeat(40), &git(dir, &["rev-parse", "HEAD"]));
    let toml = toml.replace("https://example.org/x", &format!("file://{}", dir.display()));
    let tuned = "flags = [\"-O2\", \"-ffp-contract=off\"]\ntrain = [{ game = \"libbet\", frames = 120 }]\n";
    cores::pins_from(&(toml + tuned)).unwrap().remove("x").unwrap()
}

#[test]
fn test_a_tuned_core_is_trained_and_gives_the_same_frames() {
    disc::run::children_run(Path::new(env!("CARGO_BIN_EXE_picture-disc")));
    let dir = tmp("tuned");
    let paths = |out: &str| cores::Paths {
        root: dir.join(format!("{out}-work")),
        out: dir.join(out),
        patches: dir.join("patches"),
        tests: cores::TESTS.into(),
        jobs: 2,
    };
    let mut pin = upstream(&dir.join("good"), "x_libretro.so: core.c added.h\n\t$(CC) -O0 -shared -fPIC -o $@ $<\n");
    // A file its patch adds is there for both builds.
    std::fs::create_dir_all(dir.join("patches")).unwrap();
    let patch = dir.join("patches/0001-added.patch");
    std::fs::write(&patch, "--- /dev/null\n+++ b/added.h\n@@ -0,0 +1 @@\n+/* added */\n").unwrap();
    let sha256 = cores::sha256(&patch).unwrap();
    pin.patches = vec![cores::Patch {
        file: "0001-added.patch".into(),
        sha256,
        changes_frames: false,
        whole_states: false,
        also_sha256: vec![],
        systems: vec![],
    }];
    let rec = cores::build("x", &pin, &paths("cores")).unwrap();
    assert_eq!(rec["flags"], serde_json::json!(["-O2", "-ffp-contract=off"]));
    assert_eq!(rec["train"], serde_json::json!([{"game": "libbet", "frames": 120}]));
    assert!(pin.built(&rec) && pin.tuned(&rec));
    // Trained again somewhere else, the same file.
    assert_eq!(cores::build("x", &pin, &paths("again")).unwrap()["sha256"], rec["sha256"]);
    // The makefile's flags alone: the same pin, another file, and a record that says neither.
    let mut plain = pin.clone();
    plain.untune();
    let slow = cores::build("x", &plain, &paths("plain")).unwrap();
    assert!(slow.get("flags").is_none() && slow.get("train").is_none() && slow["sha256"] != rec["sha256"]);
    assert!(pin.built(&slow) && !pin.tuned(&slow) && plain.tuned(&slow));
    // A core that comes out another machine the second time stops the build, and nothing is left.
    let other = "x_libretro.so:\n\t$(CC) -O0 -shared -fPIC -o $@ $(if $(wildcard *.gcda),other.c,core.c)\n";
    let wrong = cores::build("x", &upstream(&dir.join("bad"), other), &paths("bad-cores")).unwrap_err();
    assert!(wrong.contains("isn't the same machine on libbet: picture from frame 6"), "{wrong}");
    assert!(!dir.join("bad-cores").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_the_command_refuses_a_core_with_no_pin() {
    let out = Command::new(env!("CARGO_BIN_EXE_picture-disc")).args(["cores", "build", "fmsx", "--out", "/nonexistent"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("no pin for fmsx; pinned: gambatte, fceumm, vice_x64sc, vice_x64, fuse, dosbox_pure, prosystem, mednafen_ngp, mednafen_pce_fast, mednafen_wswan, handy, a5200, virtualjaguar, gearsystem, pcsx_rearmed, gearcoleco, stella2014, blastem, mednafen_supafaust, mgba, sameboy, parallel_n64, geolith, puae, applewin, jgenesis, mame, mednafen_supergrafx, pokemini, sameduck, mednafen_vb, freechaf, vecx, o2em, freeintv, bluemsx, neocd, cap32, potator, picodrive, snes9x, mednafen_saturn, mednafen_pcfx, scummvm, mame_samcoupe, mame_boards, flycast, ppsspp, dolphin, pcsx2 (and cwsdpmi)"));
}
