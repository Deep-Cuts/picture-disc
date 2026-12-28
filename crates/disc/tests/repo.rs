//! No games here, ever (docs/design.md, section 2). Fails on any file the repository holds or
//! could commit that
//! - is bigger than 64 KB (Cargo.lock aside: a text file the build writes), or
//! - has a ROM, disk, tape, archive or BIOS extension,
//!
//! outside tests/roms/. The crates are held to the same rules: their tests build what they
//! play from source, as dev/c64prog.rs does, and never keep a game. Inside it, every game
//! folder needs a LICENSE and a SOURCE whose sha1 matches its game, and a GPL game its
//! source archive.

use std::path::{Path, PathBuf};
use std::process::Command;

mod support;
use support::{sha, Tmp};

const ROMS: &str = "tests/roms/";
const MAX_BYTES: u64 = 64 * 1024;

/// Game images of every kind a library might hold, BIOS and firmware, and the archives they
/// travel in.
const FORBIDDEN: &str = "
gb gbc gba sgb nes fds unf unif sfc smc fig swc bs md gen smd 32x sms gg sg
pce sgx n64 z64 v64 ndd nds dsi 3ds cia cci nsp xci nro vb ws wsc ngp ngc
lnx a26 a52 a78 j64 jag col int vec min pokemini gw chf o2
iso cue bin img chd ccd sub mds mdf nrg gdi cdi cso pbp rvz wbfs wia gcm
gcz wad xiso xex vpk ecm
d64 d71 d81 g64 nib t64 tap prg p00 crt reu tzx z80 sna szx dsk trd scl
adf adz dms ipf hdf hdz lha st msa stx atr xfd cas uef ssd dsd po do woz
2mg dosz exe com rom bios fw mx1 mx2 ri tic
zip 7z rar lzh
";

fn forbidden(path: &Path) -> bool {
    // as Python's Path.suffix reads it: what follows the last dot of a name that has more
    let Some(ext) = path.extension().map(|e| e.to_string_lossy().to_lowercase()) else { return false };
    // .md is a Mega Drive extension too: a Markdown file is text with no NUL in it.
    let markdown = || ext == "md" && std::fs::read_to_string(path).is_ok_and(|t| !t.contains('\0'));
    FORBIDDEN.split_whitespace().any(|f| f == ext) && !markdown()
}

/// The value of `key:` in a SOURCE file.
fn said<'a>(source: &'a str, key: &str) -> &'a str {
    source.lines().filter_map(|l| l.split_once(':')).filter(|(k, _)| k.trim_end() == key).map(|(_, v)| v.trim()).next_back().unwrap_or("")
}

/// What is wrong with the files `held` (paths from `root`) and the games in root/tests/roms.
fn problems(root: &Path, held: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for rel in held.iter().filter(|rel| !rel.starts_with(ROMS)) {
        let path = root.join(rel);
        if rel.starts_with("target/") {
            out.push(format!("{rel}: Cargo's build folder isn't ignored"));
        } else if forbidden(&path) {
            out.push(format!("{rel}: a game, BIOS or archive file outside {ROMS}"));
        } else if path.metadata().is_ok_and(|m| m.len() > MAX_BYTES) && rel != "Cargo.lock" {
            out.push(format!("{rel}: over {} KB outside {ROMS}", MAX_BYTES / 1024));
        }
    }
    let files = |dir: &Path| -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        all.sort();
        all
    };
    for folder in files(&root.join(ROMS)).into_iter().filter(|p| p.is_dir()) {
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        if !folder.join("LICENSE").is_file() {
            out.push(format!("{name}: no LICENSE"));
        }
        let Ok(source) = std::fs::read_to_string(folder.join("SOURCE")) else {
            out.push(format!("{name}: no SOURCE"));
            continue;
        };
        let games: Vec<String> =
            files(&folder).iter().filter(|p| p.is_file() && forbidden(p)).map(|p| sha(&std::fs::read(p).unwrap())).collect();
        if games != [said(&source, "sha1")] {
            out.push(format!("{name}: SOURCE's sha1 doesn't match its one game file"));
        }
        let archive = said(&source, "source").split([',', ' ']).next().unwrap_or("");
        if said(&source, "licence").contains("GPL") && (archive.is_empty() || !folder.join(archive).is_file()) {
            out.push(format!("{name}: a GPL game without its source archive"));
        }
    }
    out
}

#[test]
fn no_games_here() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let git = Command::new("git").args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).current_dir(&root).output();
    let git = match git {
        Ok(out) if out.status.success() => out.stdout,
        _ if !root.join(".git").exists() => return eprintln!("skipped: no checkout, only its files"),
        other => panic!("git ls-files: {other:?}"),
    };
    let held: Vec<String> =
        String::from_utf8(git).unwrap().split('\0').filter(|p| !p.is_empty() && root.join(p).is_file()).map(String::from).collect();
    assert!(held.iter().any(|p| p.starts_with(ROMS)), "git names the test ROMs");
    assert_eq!(problems(&root, &held), [""; 0]);
}

#[test]
fn a_game_is_caught() {
    let tmp = Tmp::new("repo");
    let held = ["README.md", "a.md", "b.D64", "big.txt", "Cargo.lock", "target/x", "tests/roms/good/g.nes"];
    tmp.put("README.md", b"text");
    tmp.put("a.md", b"SEGA\0");
    tmp.put("b.D64", b"");
    tmp.put("big.txt", &[b'x'; 65537]);
    tmp.put("Cargo.lock", &[b'x'; 65537]);
    tmp.put("target/x", b"");
    for name in ["good", "bad"] {
        tmp.put(&format!("tests/roms/{name}/g.nes"), name.as_bytes());
        tmp.put(
            &format!("tests/roms/{name}/SOURCE"),
            format!("sha1: {}\nlicence: GPL-3.0\nsource: g.tar.gz, 1.0\n", sha(b"good")).as_bytes(),
        );
    }
    tmp.put("tests/roms/good/LICENSE", b"");
    tmp.put("tests/roms/good/g.tar.gz", b"");
    assert_eq!(
        problems(&tmp.0, &held.map(String::from)),
        [
            "a.md: a game, BIOS or archive file outside tests/roms/",
            "b.D64: a game, BIOS or archive file outside tests/roms/",
            "big.txt: over 64 KB outside tests/roms/",
            "target/x: Cargo's build folder isn't ignored",
            "bad: no LICENSE",
            "bad: SOURCE's sha1 doesn't match its one game file",
            "bad: a GPL game without its source archive",
        ]
    );
}

/// The place image builds MAME and the 3D cores in stages that can't read cores.toml
/// (docker/yard.Dockerfile).
#[test]
fn the_image_builds_its_own_stages_at_their_pins() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let image = std::fs::read_to_string(root.join("docker/yard.Dockerfile")).unwrap();
    for name in ["mame", "flycast", "ppsspp", "dolphin", "pcsx2"] {
        let var = format!("{}_COMMIT", name.to_uppercase());
        let pin = &disc::cores::pins()[name];
        assert!(image.contains(&format!("ARG {var}={}\n", pin.commit)), "docker/yard.Dockerfile's {var} isn't cores.toml's");
    }
}
