//! DOS: a game's files, its hash, what starts it, its disk images, the screen's text and
//! the walker's answers (tests/test_dos.py, case by case, and test_library.py's DOS CDs).
//! No core is loaded; the games are a few made-up files, and the one screen read is DOSBox
//! Pure's own prompt (tests/fixtures/dos-prompt.png). The limits are the real ones: a big
//! file is a sparse one, or 16 MB of a pattern.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use disc::dos::{self, Data, Error, Files, NoStart, Start, StartError};
use disc::pick::{self, Line, Machine, Session};
use disc::{images, library, run, systems, walk};
use retro::{CoreError, Frame};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

mod diskimages;

/// A DOS program: no new header.
fn exe() -> Vec<u8> {
    let mut b = b"MZ".to_vec();
    b.resize(64, 0);
    b
}

/// A Windows one.
fn pe() -> Vec<u8> {
    let mut b = b"MZ".to_vec();
    b.resize(60, 0);
    b.extend(64u32.to_le_bytes());
    b.extend(b"PE\0\0");
    b.resize(84, 0);
    b
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sha(b: &[u8]) -> String {
    Sha1::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn files(of: &[(&str, &[u8])]) -> Files {
    of.iter().map(|(n, d)| (n.to_string(), Data::Bytes(d.to_vec()))).collect()
}

fn none() -> BTreeSet<String> {
    BTreeSet::new()
}

struct Tmp(PathBuf);

impl Tmp {
    fn new(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("pd-dos-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }

    fn put(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, data).unwrap();
        p
    }

    /// A file of `size` bytes that starts with `data`, sparse after it.
    fn sparse(&self, name: &str, data: &[u8], size: u64) -> PathBuf {
        let p = self.put(name, data);
        std::fs::OpenOptions::new().write(true).open(&p).unwrap().set_len(size).unwrap();
        p
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A zip of these members in this order, deflated or stored, all dated `date` (DOS's form).
fn zipped(members: &[(&str, &[u8], bool)], date: u16) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data, deflate) in members {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let body = if *deflate {
            let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            z.write_all(data).unwrap();
            z.finish().unwrap()
        } else {
            data.to_vec()
        };
        let mut head = Vec::new();
        for v in [20, 0, if *deflate { 8 } else { 0 }, 0, date] {
            head.extend(u16::to_le_bytes(v));
        }
        for v in [crc.sum(), body.len() as u32, data.len() as u32] {
            head.extend(v.to_le_bytes());
        }
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0; 2]);
        let at = out.len() as u32;
        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(body);
        central.extend(b"PK\x01\x02\x14\x00");
        central.extend(&head);
        central.extend([0; 10]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend(&central);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([(members.len() as u16).to_le_bytes(), (members.len() as u16).to_le_bytes()].concat());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0; 2]);
    out
}

fn deflated(members: &[(&str, &[u8])]) -> Vec<u8> {
    zipped(&members.iter().map(|(n, d)| (*n, *d, true)).collect::<Vec<_>>(), 0x2A44)
}

fn no_start<T: std::fmt::Debug>(r: Result<T, StartError>) -> NoStart {
    match r {
        Err(StartError::NoStart(n)) => n,
        other => panic!("not NoStart: {other:?}"),
    }
}

fn value_error<T: std::fmt::Debug>(r: Result<T, Error>) -> String {
    match r {
        Err(Error::Value(v)) => v,
        other => panic!("not a ValueError: {other:?}"),
    }
}

fn launch(f: &Files, name: &str, dpmi: Option<&[u8]>, named: &BTreeSet<String>) -> (Files, Start) {
    dos::launch_files(f, name, None, dpmi, named).unwrap()
}

fn bytes(f: &Files, name: &str) -> Vec<u8> {
    f[name].whole().unwrap()
}

fn start(f: &Files) -> Start {
    dos::start(f, "x", None, &none()).unwrap()
}

// -- files ---------------------------------------------------------------------------------

#[test]
fn canonical() {
    let e = |n: &str, d: &[u8]| (n.to_string(), Data::Bytes(d.to_vec()));
    let f = dos::canonical(vec![
        e("Keen/keen1.exe", &exe()),
        e("Keen/Data/level.dat", b"x"),
        e("Keen/.DS_Store", b"junk"),
        e("__MACOSX/Keen/._keen1.exe", b"junk"),
    ])
    .unwrap();
    assert_eq!(f.keys().collect::<Vec<_>>(), ["DATA/LEVEL.DAT", "KEEN1.EXE"]);
    value_error(dos::canonical(vec![e("a.exe", &exe()), e("A.EXE", &exe())]));
    value_error(dos::canonical(vec![e("__MACOSX/x", b"")]));
}

#[test]
fn one_hash_however_packed() {
    let tmp = Tmp::new("packed");
    let a = tmp.put("a.zip", &deflated(&[("GAME/GAME.EXE", &exe()), ("GAME/DATA.DAT", b"data")]));
    let b = tmp.put("b.zip", &zipped(&[("game/data.dat", b"data", false), ("game/game.exe", &exe(), false)], 0x2621));
    tmp.put("game/game.exe", &exe());
    tmp.put("game/data.dat", b"data");
    let dumps: Vec<_> = [a, b, tmp.0.join("game")].iter().map(|p| library::read(p, None).unwrap()).collect();
    for d in &dumps {
        assert_eq!(d.sha1, dumps[0].sha1);
        assert_eq!(d.data, dumps[0].data); // the zip the core gets, too
        assert_eq!(d.system.unwrap().id, "dos");
    }
}

#[test]
fn a_dosz_is_stored_and_dated() {
    let data = dos::dosz(&files(&[("B.DAT", b"b"), ("A.EXE", &exe())])).unwrap();
    let tmp = Tmp::new("dosz");
    let z = disc::zip::Zip::open(&tmp.put("g.dosz", &data)).unwrap();
    assert_eq!(z.members.iter().map(|m| (m.name.as_str(), m.method)).collect::<Vec<_>>(), [("A.EXE", 0), ("B.DAT", 0)]);
    // 1980-01-01 00:00:00, in each local header and in the central directory
    assert_eq!(&data[10..14], [0, 0, 0x21, 0]);
}

#[test]
fn the_manifest() {
    let line = format!("A.EXE\t{}\t{}\n", exe().len(), sha(&exe()));
    assert_eq!(dos::manifest(&files(&[("A.EXE", &exe())])).unwrap(), sha(line.as_bytes()));
}

#[test]
fn the_library_reads_dos_games() {
    let tmp = Tmp::new("library");
    tmp.put("dos.zip", &deflated(&[("GAME.EXE", &exe())]));
    let win = tmp.put("win.zip", &deflated(&[("SETUP.TXT", b""), ("WIN.EXE", &pe())]));
    let mut nes = b"NES\x1a".to_vec();
    nes.resize(64, 0);
    tmp.put("nes.zip", &deflated(&[("game.nes", &nes), ("x.exe", &exe())]));
    tmp.put("game.dosz", &deflated(&[("GAME.EXE", &exe())]));
    for (name, id) in [("dos.zip", "dos"), ("game.dosz", "dos"), ("nes.zip", "nes")] {
        assert_eq!(library::read(&tmp.0.join(name), None).unwrap().system.unwrap().id, id, "{name}");
    }
    assert!(library::read(&win, None).err().unwrap().no_game);
    assert!(library::read(&win, Some("dos")).is_err());
    tmp.put("games/keen/keen.exe", &exe());
    tmp.put("games/keen/sub/other.exe", &exe());
    let folder = tmp.0.join("games/keen");
    assert!(library::read(&folder, Some("nes")).err().unwrap().no_game);
    let found: Vec<String> =
        library::files(&tmp.0, Some("dos")).iter().map(|p| p.strip_prefix(&tmp.0).unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(found, ["dos.zip", "game.dosz", "nes.zip", "win.zip", "games/keen"]);
    let before = library::stat(&folder).unwrap();
    tmp.put("games/keen/sub/other.exe", &[exe(), b"x".to_vec()].concat());
    assert_ne!(library::stat(&folder).unwrap(), before);
}

#[test]
fn a_scan_keeps_the_programs() {
    // As DOS.dat names them, and a game read before it did is read again.
    let tmp = Tmp::new("scan");
    tmp.put("lib/game.zip", &deflated(&[("GAME.EXE", &exe()), ("SETUP.EXE", &[exe(), b"s".to_vec()].concat())]));
    let (lib, work) = (tmp.0.join("lib"), tmp.0.join("work"));
    let found = library::scan(&lib, &work, Some("dos"), |_| {}).unwrap();
    let key = dos::key(&Data::Bytes(exe())).unwrap();
    assert_eq!(found[0].programs, Some(vec![key.clone()]));
    let sha1 = found[0].sha1.clone().unwrap();
    assert_eq!(library::Hashes::new(&work).programs()[&sha1], [key]);
    let path = work.join("hashes.jsonl");
    let mut old: Value = serde_json::from_str(std::fs::read_to_string(&path).unwrap().trim()).unwrap();
    old.as_object_mut().unwrap().remove("programs");
    std::fs::write(&path, format!("{old}\n")).unwrap();
    let h = library::Hashes::new(&work);
    let n = |k: &str| old[k].as_i64().unwrap();
    assert!(h.get(old["path"].as_str().unwrap(), "dos", n("size"), n("mtime")).is_none());
    assert_eq!(library::scan(&lib, &work, Some("dos"), |_| {}).unwrap()[0].programs, found[0].programs);
}

// -- what starts it --------------------------------------------------------------------------

#[test]
fn programs() {
    let (e, w) = (exe(), pe());
    let f = files(&[
        ("GAME.EXE", &e),
        ("WIN.EXE", &w),
        ("SETUP.EXE", &e),
        ("INSTALL.BAT", b""),
        ("README.COM", &e),
        ("SOURCE/GAME.EXE", &e),
        ("BATLINKS/GAME.BAT", b""),
        ("DOS4GW.EXE", &e),
        ("DATA.DAT", b""),
    ]);
    assert_eq!(dos::programs(&f).unwrap(), ["GAME.EXE"]);
    assert_eq!(dos::choose(&f, "x.zip", &none()).unwrap(), ("GAME.EXE".into(), "the only program".into()));
}

#[test]
fn choosing() {
    let e = exe();
    let pick = |f: &[(&str, &[u8])], name: &str| dos::choose(&files(f), name, &none());
    // a batch file that runs the rest
    let kilo: &[(&str, &[u8])] = &[("KILO.BAT", b"@echo off\r\nkfile0\r\n"), ("KFILE0.EXE", &e), ("KFILE1.EXE", &e)];
    assert_eq!(pick(kilo, "kiloblas.zip").unwrap().0, "KILO.BAT");
    // the nearest, the one named as the dump is, a launcher
    assert_eq!(pick(&[("GAME.EXE", &e), ("BIN/EDIT2.EXE", &e)], "x").unwrap().0, "GAME.EXE");
    assert_eq!(pick(&[("KEEN1.EXE", &e), ("KEENED.EXE", &e)], "Keen1 (1990).zip").unwrap().1, "named as the dump is");
    assert_eq!(pick(&[("START.BAT", b""), ("TOOL.EXE", &e)], "x").unwrap().1, "named START");
    assert_eq!(no_start(pick(&[("A.EXE", &e), ("B.EXE", &e)], "x")).programs, ["A.EXE", "B.EXE"]);
    no_start(pick(&[("README.TXT", b"")], "x"));
}

#[test]
fn plain_names() {
    assert_eq!(dos::plain("Snake (1990) [a].dosz"), "SNAKE");
    assert_eq!(dos::plain("my-game.zip"), "MYGAME");
}

#[test]
fn dos_dat_names_the_start() {
    // Of several programs the other rules leave, the one DOS.dat names (by crc32:size)
    // starts; never over an earlier rule, and not when it names two or none.
    let (main, editor) = ([exe(), b"main".to_vec()].concat(), [exe(), b"map editor".to_vec()].concat());
    let key = |d: &[u8]| dos::key(&Data::Bytes(d.to_vec())).unwrap();
    let named = |k: &[String]| k.iter().cloned().collect::<BTreeSet<_>>();
    let f = files(&[("GAMES/LW/LW.EXE", &main), ("GAMES/LW/LWMAP.EXE", &editor)]);
    let mut crc = flate2::Crc::new();
    crc.update(&main);
    assert_eq!(key(&main), format!("{:08x}:{}", crc.sum(), main.len()));
    let other = "00000000:1".to_string();
    assert_eq!(
        dos::choose(&f, "x", &named(&[key(&main), other.clone()])).unwrap(),
        ("GAMES/LW/LW.EXE".into(), "the one DOS.dat names".into())
    );
    assert_eq!(dos::choose(&f, "liquid war.zip", &named(&[key(&main)])).unwrap().0, "GAMES/LW/LW.EXE"); // a long name
    for n in [none(), named(&[other]), named(&[key(&main), key(&editor)])] {
        no_start(dos::choose(&f, "x", &n));
    }
    // Deeper than the rest, still the one it names.
    let (e, only) = (exe(), named(&[key(&main)]));
    let deep = files(&[("GAMES/LW/LWMAP.EXE", &editor), ("GAMES/LW/LWTOOL.EXE", &e), ("GAMES/LW/BIN/LW.EXE", &main)]);
    assert_eq!(dos::choose(&deep, "x", &only).unwrap().0, "GAMES/LW/BIN/LW.EXE");
    // The earlier rules win: one program nearest the top, a launcher.
    assert_eq!(dos::choose(&files(&[("GAME.EXE", &e), ("BIN/EDIT.EXE", &main)]), "x", &only).unwrap().0, "GAME.EXE");
    assert_eq!(dos::choose(&files(&[("START.BAT", b""), ("TOOL.EXE", &main)]), "x", &only).unwrap().1, "named START");
    let (out, s) = launch(&f, "x", None, &only);
    assert_eq!((s.path.as_str(), s.why.as_str()), ("GAMES\\LW\\LW.EXE", "the one DOS.dat names"));
    assert!(bytes(&out, "DOSBOX.BAT").ends_with(b"LW.EXE\r\n"));
}

#[test]
fn the_start() {
    let e = exe();
    let f = files(&[("GAMES/LW/LW.EXE", &e), ("GAMES/LW/LWMAP.EXE", &e)]);
    let s = dos::start(&f, "x", Some("games\\lw\\lw.exe -nosound"), &none()).unwrap();
    assert_eq!((s.how.as_str(), s.path.as_str(), s.args.as_str()), ("script", "GAMES\\LW\\LW.EXE", "-nosound"));
    no_start(dos::start(&f, "x", Some("GAMES\\LW\\NONE.EXE"), &none()));
    let inside = BTreeMap::from([("dosbox_pure_conf".to_string(), "inside".to_string())]);
    let conf = start(&files(&[("DOSBOX.CONF", b"[autoexec]\r\nA.EXE\r\n"), ("A.EXE", &e), ("B.EXE", &e)]));
    assert_eq!((conf.how.as_str(), &conf.options), ("conf", &inside));
    // A conf that runs nothing only sets the machine up: the program is chosen as ever.
    let settings = start(&files(&[("DOSBOX.CONF", b"[cpu]\r\ncycles=max\r\n[autoexec]\r\n# none\r\n"), ("A.EXE", &e)]));
    assert_eq!((settings.how.as_str(), settings.path.as_str(), &settings.options), ("program", "A.EXE", &inside));
    assert_eq!(start(&files(&[("DOSBOX.BAT", b""), ("A.EXE", &e), ("B.EXE", &e)])).how, "bat");
}

#[test]
fn the_launch() {
    let e = exe();
    let go = |f: &[(&str, &[u8])]| launch(&files(f), "x", None, &none());
    let (f, s) = go(&[("GAMES/KILO/KILO.BAT", b"kfile0"), ("GAMES/KILO/KFILE0.EXE", &e)]);
    assert_eq!(bytes(&f, "DOSBOX.BAT"), b"@echo off\r\n\\PDCLOCK.COM\r\ncd \\GAMES\\KILO\r\ncall KILO.BAT\r\n");
    assert_eq!(bytes(&f, "PDCLOCK.COM"), dos::CLOCK);
    assert_eq!(s.recipe(), json!({"how": "program", "path": "GAMES\\KILO\\KILO.BAT", "args": ""}));
    let (f, _) = go(&[("DOSBOX.BAT", b"mine"), ("A.EXE", &e)]);
    assert_eq!(bytes(&f, "DOSBOX.BAT"), b"@\\PDCLOCK.COM\r\nmine");
    let (f, _) = go(&[("GAME.EXE", &e)]);
    assert_eq!(bytes(&f, "DOSBOX.BAT"), b"@echo off\r\n\\PDCLOCK.COM\r\ncd \\\r\nGAME.EXE\r\n");
    let (f, s) = go(&[("DOSBOX.CONF", b"[cpu]\ncycles=max\n[autoexec]\nmount c .\nA.EXE\n"), ("A.EXE", &e)]);
    assert_eq!(bytes(&f, "DOSBOX.CONF"), b"[cpu]\r\ncycles=max\r\n[autoexec]\r\n@C:\\PDCLOCK.COM\r\n@C:\r\nmount c .\r\nA.EXE\r\n");
    assert_eq!(s.recipe(), json!({"how": "conf", "path": "", "args": ""}));
    let (f, _) = go(&[("DOSBOX.CONF", b"[cpu]\ncycles=max\n"), ("A.EXE", &e)]);
    assert_eq!(bytes(&f, "DOSBOX.BAT"), b"@echo off\r\n\\PDCLOCK.COM\r\ncd \\\r\nA.EXE\r\n");
    assert_eq!(bytes(&f, "DOSBOX.CONF"), b"[cpu]\ncycles=max\n");
}

#[test]
fn an_autoexec_that_runs_something() {
    let runs = |t: &[u8]| dos::autoexec(&Data::Bytes(t.to_vec())).unwrap();
    assert!(runs(b"[autoexec]\r\nGAME\r\n"));
    assert!(runs(b"[ AUTOEXEC ]\nGAME\n"));
    assert!(!runs(b"[cpu]\ncycles=max\n[autoexec]\n# Lines here run\n\n"));
    assert!(!runs(b"[cpu]\ncore=auto\n"));
}

#[test]
fn the_clock() {
    // mov ah,1; xor cx,cx; xor dx,dx; int 1Ah; mov ah,2Bh; mov cx,1990; mov dx,0101h;
    // int 21h; mov ax,4C00h; int 21h
    let hex: Vec<String> = dos::CLOCK.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex.join(" "), "b4 01 31 c9 31 d2 cd 1a b4 2b b9 c6 07 ba 01 01 cd 21 b8 00 4c cd 21");
    // The core's own clock (the CMOS) is pinned to the same day.
    let s = systems::get("dos").unwrap();
    assert_eq!(s.clock, "1990-01-01");
    let wired = run::wiring(s, "x", None, true, false, None);
    assert_eq!(Value::from_iter(wired.clone()), json!({"clock": "1990-01-01", "content_name": "game.dosz"}));
    assert!(!Value::from_iter(run::wiring(s, "x", None, false, false, None)).as_object().unwrap().contains_key("clock"));
}

// -- disk images -----------------------------------------------------------------------------

/// The images are tests/diskimages.py's bytes, as sha1sum gives them there.
#[test]
fn the_made_up_images_are_pythons() {
    let movie = pattern(8192);
    let got = [
        sha(&diskimages::iso(&[("GAME.EXE", &exe().repeat(50)), ("README.TXT", b"hi")])),
        sha(&diskimages::raw_track(&diskimages::iso(&[("GAME.EXE", &exe()), ("MOVIE.DAT", &movie)]))),
        sha(&diskimages::floppy(&[("GAME.EXE", &exe().repeat(20)), ("DATA.DAT", &[0; 1500])], b"")),
        sha(&diskimages::floppy(&[], diskimages::BOOTED)),
    ];
    assert_eq!(got, IMAGES);
}

const IMAGES: [&str; 4] = [
    "e3f4baf1c793e25deff38f6dca3b623c024759d4",
    "779d5b2609277472e8ef2e7bf6a8fe84c4bb062e",
    "99d85b0410c2b8c2df33fc6185e9fde9be447076",
    "9a3fb68d2dcd66300f7f634993901f6898022992",
];

fn iso_of(d: &[u8]) -> Result<Files, Error> {
    images::iso_files(&Data::Bytes(d.to_vec()), 2048, 0)
}

#[test]
fn an_iso_and_a_raw_track() {
    let game = exe().repeat(50);
    let cd = diskimages::iso(&[("GAME.EXE", &game), ("README.TXT", b"hi")]);
    assert_eq!(iso_of(&cd).unwrap(), files(&[("GAME.EXE", &game), ("README.TXT", b"hi")]));
    let raw = Data::Bytes(diskimages::raw_track(&cd));
    assert_eq!(bytes(&images::iso_files(&raw, 2352, 16).unwrap(), "GAME.EXE"), game);
    value_error(iso_of(&[0; 40 * 2048]));
}

#[test]
fn a_cue() {
    let cue = "FILE \"Game (Track 1).bin\" BINARY\n  TRACK 01 MODE1/2352\nFILE \"T2.BIN\" BINARY\n  TRACK 02 AUDIO\n";
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(images::cue_tracks(cue), [pair("Game (Track 1).bin", "MODE1/2352"), pair("T2.BIN", "AUDIO")]);
    let raw = diskimages::raw_track(&diskimages::iso(&[("A.EXE", &exe())]));
    let f = files(&[("CD/GAME.CUE", cue.as_bytes()), ("CD/GAME (TRACK 1).BIN", &raw), ("CD/T2.BIN", &[0; 2352])]);
    assert_eq!(images::cue_files(cue, &f, "CD/"), ["CD/GAME (TRACK 1).BIN", "CD/T2.BIN"]);
    assert_eq!(images::cd_files("CD/GAME.CUE", &f).unwrap(), files(&[("A.EXE", &exe())]));
    value_error(images::cd_files("CD/GAME.CUE", &files(&[("CD/GAME.CUE", cue.as_bytes())])));
}

#[test]
fn a_floppys_files() {
    let game = exe().repeat(20);
    let disk = diskimages::floppy(&[("GAME.EXE", &game), ("DATA.DAT", &[0; 1500])], b"");
    assert!(images::floppy(disk.len() as u64));
    assert!(!images::floppy(disk.len() as u64 + 512));
    assert_eq!(images::fat_files(&disk).unwrap(), files(&[("DATA.DAT", &[0; 1500]), ("GAME.EXE", &game)]));
    value_error(images::fat_files(&vec![0; disk.len()]));
}

fn mounted(s: &Start) -> Vec<&str> {
    s.mounts.iter().map(|m| m.path.as_str()).collect()
}

#[test]
fn a_program_on_the_cd() {
    let f = files(&[("GAME.ISO", &diskimages::iso(&[("SETUP.EXE", &exe()), ("PLAY.EXE", &exe())])), ("README.TXT", b"")]);
    assert!(dos::startable(&f).unwrap());
    let s = start(&f);
    assert_eq!((s.how.as_str(), s.drive.as_str(), s.path.as_str()), ("program", "D", "PLAY.EXE"));
    assert_eq!(s.recipe(), json!({"how": "program", "path": "PLAY.EXE", "args": "", "drive": "D", "mounts": [["D", "GAME.ISO", "iso"]]}));
    assert_eq!(dos::batch(&s).unwrap(), b"@echo off\r\n\\PDCLOCK.COM\r\nIMGMOUNT D \\GAME.ISO -t iso\r\nD:\r\ncd \\\r\nPLAY.EXE\r\n");
    assert_eq!(dos::program_keys(&f).unwrap(), [dos::key(&Data::Bytes(exe())).unwrap()]);
}

#[test]
fn program_keys_are_listed_as_python_lists_them() {
    // A program twice on one drive is there twice, one the game's own files have isn't again.
    let (e, other) = (exe(), [exe(), b"x".to_vec()].concat());
    let cd = diskimages::iso(&[("A.EXE", &e), ("C.EXE", &other)]);
    let f = files(&[("A.EXE", &e), ("BIN/B.EXE", &e), ("GAME.ISO", &cd)]);
    let key = |d: &[u8]| dos::key(&Data::Bytes(d.to_vec())).unwrap();
    assert_eq!(dos::program_keys(&f).unwrap(), [key(&e), key(&e), key(&other)]);
}

#[test]
fn the_games_own_files_first() {
    // An install beside its CD: the installed program starts, the CD mounted for it.
    let f = files(&[
        ("GAME/GAME.EXE", &exe()),
        ("GAME/GAME.CFG", b""),
        ("CD/GAME.CUE", b"FILE \"GAME.ISO\" BINARY\n TRACK 01 MODE1/2048\n"),
        ("CD/GAME.ISO", &diskimages::iso(&[("INSTALL.EXE", &exe())])),
    ]);
    let s = start(&f);
    assert_eq!((s.drive.as_str(), s.path.as_str(), mounted(&s)), ("C", "GAME\\GAME.EXE", vec!["CD/GAME.CUE"]));
    let bat = String::from_utf8(dos::batch(&s).unwrap()).unwrap();
    assert_eq!(bat.split("\r\n").collect::<Vec<_>>()[2..4], ["IMGMOUNT D \\CD\\GAME.CUE -t iso", "cd \\GAME"]);
}

#[test]
fn a_floppy_and_a_booter() {
    let blank = vec![0; 10 * 1024 * 1024];
    let s = start(&files(&[("DISK1.IMA", &diskimages::floppy(&[("GAME.EXE", &exe())], b"")), ("DISK.IMG", &blank)]));
    assert_eq!((s.drive.as_str(), s.path.as_str(), mounted(&s)), ("A", "GAME.EXE", vec!["DISK1.IMA"]));
    let booter = files(&[("BOOT.IMG", &diskimages::floppy(&[], diskimages::BOOTED))]);
    let s = start(&booter);
    assert_eq!((s.how.as_str(), &s.recipe()["mounts"]), ("boot", &json!([["A", "BOOT.IMG", "floppy"]])));
    assert_eq!(dos::batch(&s).unwrap(), b"@echo off\r\n\\PDCLOCK.COM\r\nBOOT \\BOOT.IMG\r\n");
    assert!(dos::startable(&booter).unwrap());
    assert!(!dos::startable(&files(&[("DISK.IMG", &blank)])).unwrap());
}

#[test]
fn a_script_names_a_drive() {
    let f = files(&[("GAME.ISO", &diskimages::iso(&[("A.EXE", &exe()), ("B.EXE", &exe())]))]);
    no_start(dos::start(&f, "x", None, &none()));
    let s = dos::start(&f, "x", Some("d:\\b.exe /nosound"), &none()).unwrap();
    assert_eq!((s.how.as_str(), s.drive.as_str(), s.path.as_str(), s.args.as_str()), ("script", "D", "B.EXE", "/nosound"));
    no_start(dos::start(&f, "x", Some("D:\\C.EXE"), &none()));
}

#[test]
fn an_unreadable_image_is_still_mounted() {
    let f = files(&[("GAME.EXE", &exe()), ("GAME.ISO", &[0; 40 * 2048])]);
    let d = dos::drives(&f).unwrap();
    assert_eq!(d.iter().map(|m| (m.letter, m.files.len())).collect::<Vec<_>>(), [("D", 0)]);
    assert_eq!(start(&f).path, "GAME.EXE");
}

#[test]
fn the_library_reads_images() {
    let tmp = Tmp::new("images");
    let iso = tmp.put("Game.iso", &diskimages::iso(&[("GAME.EXE", &exe())]));
    tmp.put("inst/DISK1.IMG", &diskimages::floppy(&[("GAME.EXE", &exe())], b""));
    let d = library::read(&iso, Some("dos")).unwrap();
    assert_eq!((d.system.unwrap().id, d.files.unwrap().into_keys().collect::<Vec<_>>()), ("dos", vec!["GAME.ISO".into()]));
    assert!(library::read(&iso, None).unwrap().system.is_none()); // a CD of any system: it needs --system dos
    assert_eq!(names_of(&tmp.0), ["Game.iso", "inst"]);
}

fn names_of(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        library::files(dir, Some("dos")).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// A CD of one data track and one audio track, loose in a folder, and its cue sheet.
fn disc_in(tmp: &Tmp, folder: &str, data: &str, audio: &str, cue: &str) -> PathBuf {
    tmp.put(&format!("{folder}/{data}"), &cd());
    tmp.put(&format!("{folder}/{audio}"), &pattern(256 * 40));
    let text = format!(
        "FILE \"{data}\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n\
         FILE \"{audio}\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n"
    );
    tmp.put(&format!("{folder}/{cue}"), text.as_bytes())
}

fn cd() -> Vec<u8> {
    diskimages::raw_track(&diskimages::iso(&[("GAME.EXE", &exe())]))
}

const TRACKS: (&str, &str, &str) = ("Game (Track 1).bin", "Game (Track 2).bin", "Game.cue");

#[test]
fn a_dos_cd_has_one_key_however_it_comes() {
    let tmp = Tmp::new("cd");
    let cue = disc_in(&tmp, "loose", TRACKS.0, TRACKS.1, TRACKS.2);
    let renamed = disc_in(&tmp, "renamed", "CD.BIN", "AUDIO.BIN", "CD.CUE");
    let loose = tmp.0.join("loose");
    let held: Vec<(String, Vec<u8>)> =
        [TRACKS.0, TRACKS.1, TRACKS.2].iter().map(|n| (format!("Game/{n}"), std::fs::read(loose.join(n)).unwrap())).collect();
    let z = tmp.put("Game.zip", &deflated(&held.iter().map(|(n, d)| (n.as_str(), &d[..])).collect::<Vec<_>>()));
    let got: Vec<_> = [&cue, &renamed, &loose, &z].iter().map(|p| library::read(p, Some("dos")).unwrap()).collect();
    for d in &got {
        assert_eq!(d.sha1, sha(&cd()), "{}", d.name);
    }
    assert_eq!(got[0].system.unwrap().id, "dos");
    let names: Vec<&String> = got[0].files.as_ref().unwrap().keys().collect();
    assert_eq!(names, ["GAME (TRACK 1).BIN", "GAME (TRACK 2).BIN", "GAME.CUE"]);
    // An install beside the CD makes it a game of its files.
    tmp.put("loose/GAME.CFG", b"sound=1");
    let d = library::read(&loose, Some("dos")).unwrap();
    assert_eq!(d.sha1, dos::manifest(d.files.as_ref().unwrap()).unwrap());
    assert_ne!(d.sha1, sha(&cd()));
    // An ISO on its own is its one track.
    let image = diskimages::iso(&[("GAME.EXE", &exe())]);
    assert_eq!(library::read(&tmp.put("Game.iso", &image), Some("dos")).unwrap().sha1, sha(&image));
}

#[test]
fn a_scan_reads_a_disc_once() {
    let tmp = Tmp::new("once");
    disc_in(&tmp, ".", TRACKS.0, TRACKS.1, TRACKS.2);
    tmp.put("Other.iso", &[0; 2048]);
    // A cue naming an .iso track beside it: the track isn't a game of its own.
    tmp.put("Two.cue", b"FILE \"Two.iso\" BINARY\n TRACK 01 MODE1/2048\n");
    tmp.put("Two.iso", &[0; 2048]);
    assert_eq!(names_of(&tmp.0), ["Game.cue", "Other.iso", "Two.cue"]);
    let cue = tmp.0.join("Game.cue");
    let before = library::stat(&cue).unwrap();
    tmp.put(TRACKS.1, &pattern(256 * 40 + 1));
    assert_ne!(library::stat(&cue).unwrap(), before);
}

#[test]
fn dos_hashes_from_before_disc_keys_are_read_again() {
    let tmp = Tmp::new("keyed");
    let cue = disc_in(&tmp, "lib", TRACKS.0, TRACKS.1, TRACKS.2);
    let work = tmp.0.join("work");
    let found = library::scan(&tmp.0.join("lib"), &work, Some("dos"), |_| {}).unwrap();
    let all: Vec<(&str, Option<&str>)> = found.iter().map(|f| (f.path.as_str(), f.sha1.as_deref())).collect();
    assert_eq!(all, [(cue.to_str().unwrap(), Some(sha(&cd()).as_str()))]);
    let h = library::Hashes::new(&work);
    let e = h.files()[0].clone();
    assert!(h.get(&e.path, "dos", e.size, e.mtime).is_some());
    let path = work.join("hashes.jsonl");
    let mut old: Value = serde_json::from_str(std::fs::read_to_string(&path).unwrap().trim()).unwrap();
    old["keyed"] = 0.into(); // a line written before a CD was keyed by its track
    std::fs::write(&path, format!("{old}\n")).unwrap();
    assert!(library::Hashes::new(&work).get(&e.path, "dos", e.size, e.mtime).is_none());
}

// -- files left on disk ------------------------------------------------------------------------

/// Bytes 0 to 255 over and over.
fn pattern(n: usize) -> Vec<u8> {
    (0..=255u8).cycle().take(n).collect()
}

const MOVIE: usize = dos::BIG as usize + 4096 + 10;

#[test]
fn on_disk() {
    let tmp = Tmp::new("on-disk");
    let size = 3 * 1024 * 1024 + 5; // more than a piece
    let data = pattern(size + 200);
    let d = Data::OnDisk { path: tmp.put("big.bin", &data), at: 100, size: size as u64 };
    let whole = &data[100..100 + size];
    assert_eq!(d.len(), size as u64);
    assert_eq!(d.whole().unwrap(), whole);
    assert_eq!(d.slice(3, 9).unwrap(), whole[3..9]);
    assert_eq!(d.slice(size as u64 - 10, size as u64 + 4000).unwrap(), whole[size - 10..]);
    assert_eq!(d.pieces().map(|p| p.unwrap()).collect::<Vec<_>>().concat(), whole);
    let held = Data::Bytes(whole.to_vec());
    assert_eq!(dos::sha1_of(&d).unwrap(), dos::sha1_of(&held).unwrap());
    assert_eq!(dos::key(&d).unwrap(), dos::key(&held).unwrap());
}

#[test]
fn a_folder_with_a_big_image() {
    let tmp = Tmp::new("big-image");
    let movie = pattern(MOVIE);
    let cd = diskimages::iso(&[("GAME.EXE", &exe()), ("MOVIE.DAT", &movie)]);
    tmp.put("game/GAME.ISO", &cd);
    tmp.put("game/README.TXT", b"hi");
    let f = dos::canonical(dos::unpack(&tmp.0.join("game")).unwrap()).unwrap();
    assert!(matches!(f["GAME.ISO"], Data::OnDisk { .. }));
    assert!(matches!(f["README.TXT"], Data::Bytes(_)));
    let read = files(&[("GAME.ISO", &cd), ("README.TXT", b"hi")]);
    assert_eq!(dos::manifest(&f).unwrap(), dos::manifest(&read).unwrap()); // the same hash, however held
    let mut out = Cursor::new(Vec::new());
    dos::write_dosz(&f, &mut out).unwrap();
    assert!(out.into_inner() == dos::dosz(&read).unwrap()); // the same zip, byte for byte
    let on_cd = &dos::drives(&f).unwrap()[0].files;
    assert!(matches!(on_cd["MOVIE.DAT"], Data::OnDisk { .. })); // a big file on the CD isn't read
    assert!(bytes(on_cd, "MOVIE.DAT") == movie);
    assert_eq!(bytes(on_cd, "GAME.EXE"), exe());
    assert_eq!(start(&f).path, "GAME.EXE");
}

#[test]
fn an_image_alone_and_a_raw_track() {
    let tmp = Tmp::new("alone");
    let movie = pattern(MOVIE);
    let cd = diskimages::iso(&[("GAME.EXE", &exe()), ("MOVIE.DAT", &movie)]);
    let d = library::read(&tmp.put("Game.iso", &cd), Some("dos")).unwrap();
    assert_eq!(d.sha1, sha(&cd)); // its first data track
    assert!(d.data.is_empty()); // the zip is written for the core, not held
    let raw = diskimages::raw_track(&cd);
    tmp.put("Game.bin", &raw);
    let cue = tmp.put("Game.cue", b"FILE \"Game.bin\" BINARY\r\n  TRACK 01 MODE1/2352\r\n");
    let f = dos::canonical(dos::unpack(&cue).unwrap()).unwrap();
    let on_cd = &dos::drives(&f).unwrap()[0].files;
    let part = &on_cd["MOVIE.DAT"];
    assert!(matches!(part, Data::Part { .. }));
    assert!(part.whole().unwrap() == movie);
    assert_eq!(part.slice(3000, 6010).unwrap(), movie[3000..6010]);
    assert!(part.pieces().map(|p| p.unwrap()).collect::<Vec<_>>().concat() == movie);
    assert_eq!(library::read(&cue, Some("dos")).unwrap().sha1, sha(&raw));
}

#[test]
fn a_zips_big_members() {
    let tmp = Tmp::new("big-zip");
    let big = pattern(MOVIE);
    let z = tmp.put("game.zip", &zipped(&[("GAME.ISO", &big, false), ("GAME.EXE", &exe(), true), ("PACKED.DAT", &big, true)], 0x21));
    let f: Files = dos::unpack(&z).unwrap().into_iter().collect();
    assert!(matches!(f["GAME.ISO"], Data::OnDisk { .. })); // stored: read where it lies
    assert!(bytes(&f, "GAME.ISO") == big);
    assert!(f["PACKED.DAT"] == Data::Bytes(big)); // compressed: read, counted as read
}

#[test]
fn the_limits() {
    let tmp = Tmp::new("limits");
    for n in ["A", "B"] {
        tmp.sparse(&format!("images/{n}.ISO"), b"", dos::ON_DISK / 2 + 1);
    }
    tmp.put("images/GAME.EXE", &exe());
    let why = value_error(dos::unpack(&tmp.0.join("images")));
    assert!(why.contains("disk images"), "{why}");
    for n in 0..5 {
        tmp.sparse(&format!("read/{n}.DAT"), b"", dos::BIG - 1);
    }
    let why = value_error(dos::unpack(&tmp.0.join("read")));
    assert!(why.contains("unpacked"), "{why}");
    // an image over what library.read holds of a file is still read, as DOS
    let iso = tmp.sparse("C.ISO", &diskimages::iso(&[("GAME.EXE", &exe())]), 70 * 1024 * 1024);
    assert_eq!(library::read(&iso, Some("dos")).unwrap().system.unwrap().id, "dos");
}

// -- CWSDPMI -----------------------------------------------------------------------------------

/// CWSDPMI.EXE goes beside a DJGPP program in a dump that has none.
fn stub() -> Vec<u8> {
    let mut b = b"MZ".to_vec();
    b.resize(512, 0);
    b.extend(b"go32stub, v 2.05T");
    b.resize(b.len() + 51, 0);
    b.extend(b"CWSDPMI.EXE");
    b.resize(b.len() + 100, 0);
    b
}

const HOST: &[u8] = b"MZ cwsdpmi";

#[test]
fn the_folders_that_want_a_dpmi_host() {
    let (s, e) = (stub(), exe());
    let folders = |f: &[(&str, &[u8])]| dos::dpmi_folders(&files(f)).unwrap();
    let of: Vec<(&str, &[u8])> =
        vec![("GAMES/EMPONG/EMPONG.EXE", &s), ("GAMES/EMPONG/TOOL.EXE", &e), ("PLAY.EXE", &s), ("BATLINKS/EMPONG.BAT", b"")];
    assert_eq!(folders(&of), ["", "GAMES/EMPONG"]);
    assert!(folders(&[of, vec![("BIN/CWSDPMI.EXE", HOST)]].concat()).is_empty());
    assert!(folders(&[("GAME.EXE", &e)]).is_empty());
    let late = [vec![0; 3000], s].concat();
    assert!(folders(&[("GAME.EXE", &late)]).is_empty()); // only the stub, at the start
}

#[test]
fn the_launch_adds_the_host() {
    let f = files(&[("GAMES/EMPONG/EMPONG.EXE", &stub())]);
    let (out, s) = launch(&f, "empong.zip", Some(HOST), &none());
    assert_eq!(bytes(&out, "GAMES/EMPONG/CWSDPMI.EXE"), HOST);
    assert_eq!(
        s.recipe(),
        json!({"how": "program", "path": "GAMES\\EMPONG\\EMPONG.EXE", "args": "",
               "added": {"GAMES\\EMPONG\\CWSDPMI.EXE": sha(HOST)}})
    );
    let (out, s) = launch(&f, "empong.zip", None, &none()); // no host to hand: as it is
    assert!(!out.contains_key("GAMES/EMPONG/CWSDPMI.EXE"));
    assert!(s.recipe().get("added").is_none());
    // A dump that has its own keeps it, and its zip is what it was.
    let mut own = f;
    own.insert("GAMES/EMPONG/CWSDPMI.EXE".into(), Data::Bytes(b"theirs".to_vec()));
    assert_eq!(launch(&own, "x", Some(HOST), &none()).0, launch(&own, "x", None, &none()).0);
}

#[test]
fn mistral_without_its_host_runs_as_mistral() {
    // Mistral's package has CWSDPMI.EXE beside GAME.EXE, as the pinned one: taken out and
    // added back by the runner, the core gets the very zip it got.
    let whole = dos::canonical(dos::unpack(&root().join("tests/roms/mistral/mistral.zip")).unwrap()).unwrap();
    let mut f = whole.clone();
    let host = f.remove("GAMES/MISTRAL/CWSDPMI.EXE").unwrap().whole().unwrap();
    assert_eq!(sha(&host), dos::DPMI_SHA1);
    assert_eq!(dos::dpmi_folders(&f).unwrap(), ["GAMES/MISTRAL"]);
    let zip = |f: &Files| dos::dosz(f).unwrap();
    assert!(zip(&launch(&f, "mistral.zip", Some(&host), &none()).0) == zip(&launch(&whole, "mistral.zip", None, &none()).0));
    // and the host in the cores folder, when it is the pinned one
    let tmp = Tmp::new("host");
    assert!(dos::dpmi_host(&tmp.0).is_none());
    tmp.put("CWSDPMI.EXE", HOST);
    assert!(dos::dpmi_host(&tmp.0).is_none(), "not the pinned one");
    tmp.put("CWSDPMI.EXE", &host);
    assert_eq!(dos::dpmi_host(&tmp.0), Some(host));
}

// -- the screen's text -------------------------------------------------------------------------

fn prompt() -> (usize, usize, Vec<u32>) {
    disc::dev::read_png(&std::fs::read(root().join("tests/fixtures/dos-prompt.png")).unwrap()).unwrap()
}

#[test]
fn reads_the_prompt() {
    let (w, h, px) = prompt();
    let text = dos::text(&px, w, h);
    assert!(text.contains("Welcome to DOSBox Pure"), "{text}");
    assert!(text.contains("Load error: no DPMI - Get csdpmi*b.zip"), "{text}");
    assert!(text.lines().any(|l| l == "C:\\GAMES\\EMPONG>"), "{text}");
    assert!(walk::machine_text(&text, walk::walk_of("dos").unwrap().said));
    // The banner's box-drawing frame counts for neither letters nor picture.
    let (glyphs, filled) = dos::letters(&px, w, h);
    assert!(glyphs > 0);
    assert_eq!(glyphs, filled);
}

#[test]
fn a_picture_is_not_text() {
    let (w, h, _) = prompt();
    let noise: Vec<u32> = (0..h).flat_map(|y| (0..w).map(move |x| ((x * 7919 + y * 104729) % 0xFFFFFF) as u32)).collect();
    let (glyphs, filled) = dos::letters(&noise, w, h);
    assert_eq!(glyphs, 0);
    assert!(filled > 1000);
    assert_eq!(dos::text(&noise, w, h), "");
    assert_eq!(dos::letters(&vec![0; w * h], w, h), (0, 0));
}

#[test]
fn what_changed() {
    // A poke's two screens: the words of the prompt moving, or a few cells of anything else
    // (a player on a board, ZZT's), told apart (pick.Session._words).
    let (w, h, px) = prompt();
    assert_eq!(dos::changed_words(&px, &px, w, h), (0, 0));
    let scrolled = [&px[16 * w..], &px[..16 * w]].concat();
    let (words, rest) = dos::changed_words(&px, &scrolled, w, h);
    assert!(words > rest, "{words} {rest}");
    let mut player = px.clone();
    for y in h - 32..h - 16 {
        player[y * w + 320..y * w + 328].fill(0xFFFF55); // a cell drawn on the empty bottom row
    }
    assert_eq!(dos::changed_words(&px, &player, w, h), (0, 1));
}

// -- the walker's answers ------------------------------------------------------------------------

fn ask(text: &str) -> Vec<(String, u64)> {
    let w = walk::walk_of("dos").unwrap();
    walk::prompts(text, &w.keyed, w.keyboard, false, &[], 0).into_iter().map(|m| (m.0, m.1)).collect()
}

fn key(k: &str) -> (String, u64) {
    (k.to_string(), 6)
}

#[test]
fn menus_and_questions() {
    let menu = "Select Sound Driver:\n1) IBM Sound\n2) Ad lib Sound Board\n3) OPL2LPT on LPT1\n4) No Sound";
    assert_eq!(ask(menu)[..2], [key("k:2"), key("k:1")]);
    assert_eq!(ask("1. PC Speaker\n2. Sound Blaster\n3. None")[0], key("k:2"));
    assert_eq!(ask("Game controller: K)eyboard, M)ouse?"), [key("k:k")]);
    assert_eq!(ask("(C)olor or (M)onochrome?")[0], key("k:c"));
    assert_eq!(ask("Pick a command:\n W  World:\n P  Play\n Q  Quit"), [key("k:p")]);
    assert!(ask("A PLAY ON WORDS").is_empty());
    assert_eq!(ask("Invisible affairs\nPlay Game\nCredits\nQuit")[0], key("k:return"));
}

#[test]
fn the_prompt_is_the_machine() {
    let dos = walk::walk_of("dos").unwrap().said;
    for said in ["C:\\>", "C:\\GAMES\\KILO>", "Bad command or file name", "Abort, Retry, Fail?"] {
        assert!(walk::machine_text(said, dos), "{said}");
    }
    assert!(!walk::machine_text("Press any key to start", dos));
}

#[test]
fn a_script_without_presses_is_walked() {
    let tmp = Tmp::new("walked");
    let begins = tmp.put("a.json", br#"{"start": "GAMES\\LW\\LW.EXE", "note": "two programs"}"#);
    let presses = tmp.put("b.json", br#"{"inputs": [[100, "k:return", 6]]}"#);
    let bad = tmp.put("c.json", b"{");
    let walked = |s: Option<&Path>, id: &str| disc::batch::walked(s, id);
    assert!(walked(None, "dos"));
    assert!(walked(Some(&begins), "dos"));
    assert!(!walked(Some(&presses), "dos"));
    assert!(!walked(Some(&bad), "dos"));
    assert!(!walked(None, "nes"));
    assert_eq!(run::read_script_file(&begins).unwrap().start.as_deref(), Some("GAMES\\LW\\LW.EXE"));
}

#[test]
fn the_system() {
    let s = systems::get("dos").unwrap();
    assert_eq!((s.core, s.content, s.boot_state, s.font), ("dosbox_pure", Some("game.dosz"), false, "dos"));
    assert_eq!(run::content_name(s, "Keen (1990).zip"), "game.dosz");
    assert_eq!(s.pokes, [("right", "left"), ("up", "down")]);
    assert_eq!(s.goes_on, [("up", "down")]);
    assert!(s.reload);
}

// -- up and down are play only when it goes on ----------------------------------------------------

/// A made-up DOS screen, 320 by 200, with something moving by itself in its top corner:
/// with `snake`, a snake heading right that up and down turn, going on that way when let
/// go (NGE Nibbles'); else a menu whose bar up and down move a row, blinking where it
/// stands (Mirror Magic's, Mistral Report's). Right and left do nothing.
struct Upright {
    snake: bool,
    f: i64,
    x: i64,
    y: i64,
    dy: i64,
    row: i64,
    shown: Vec<u8>,
}

const WIDE: usize = 320;

impl Upright {
    fn new(snake: bool) -> Upright {
        Upright { snake, f: 0, x: 40, y: 100, dy: 0, row: 3, shown: Vec::new() }
    }
}

impl Machine for Upright {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        let (up, down) = (pressed.contains("up"), pressed.contains("down"));
        for _ in 0..frames {
            self.f += 1;
            if self.snake {
                self.dy = if up {
                    -1
                } else if down {
                    1
                } else {
                    self.dy
                };
                if self.dy != 0 {
                    self.y = (self.y + self.dy).clamp(2, 190);
                } else {
                    self.x = (self.x + 1).min(300);
                }
            } else if self.f % 20 == 0 {
                self.row = (self.row + down as i64 - up as i64).clamp(0, 7);
            }
        }
        let mut px = vec![0u32; WIDE * 200];
        let mut fill = |x: i64, y: i64, w: usize, h: i64, c: u32| {
            for y in y..y + h {
                let at = y as usize * WIDE + x as usize;
                px[at..at + w].fill(c);
            }
        };
        fill(4 + self.f % 30, 4, 8, 8, 0xFFFF00);
        if self.snake {
            fill(self.x, self.y, 6, 6, 0x00FF00);
        } else {
            for r in 0..8 {
                fill(100, 40 + 20 * r, 120, 12, 0x0000AA);
            }
            if self.f / 8 % 2 == 1 {
                fill(100, 40 + 20 * self.row, 120, 12, 0xAA0000);
            }
        }
        self.shown = px.iter().flat_map(|p| p.to_le_bytes()).collect();
        Ok(())
    }

    fn save(&mut self) -> Result<Vec<u8>, CoreError> {
        Ok([self.f, self.x, self.y, self.dy, self.row].iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
        let v: Vec<i64> = state.chunks(8).map(|c| i64::from_le_bytes(c.try_into().unwrap())).collect();
        (self.f, self.x, self.y, self.dy, self.row) = (v[0], v[1], v[2], v[3], v[4]);
        Ok(())
    }

    fn with_frame<R>(&self, f: impl FnOnce(&Frame) -> R) -> Option<R> {
        Some(f(&Frame { width: WIDE as u32, height: 200, pitch: WIDE * 4, format: retro::PIXEL_XRGB8888, data: &self.shown }))
    }

    fn ram(&self) -> Option<&[u8]> {
        None
    }
}

fn poke(snake: bool) -> bool {
    let tmp = Tmp::new(if snake { "snake" } else { "menu" });
    let mut session: Session<Upright> =
        Session::new(Upright::new(snake), 60.0, systems::get("dos").unwrap(), None, retro::Spill::new(&tmp.0));
    let mut line = Line::new("walk");
    session.extend(&mut line, 300, None, None).unwrap();
    let last = line.samples.len() - 1;
    session.poke(&line, last).unwrap_or_else(|e: pick::Error| panic!("{e}"))
}

#[test]
fn a_snake_turned_goes_on() {
    assert!(poke(true));
}

#[test]
fn a_menus_bar_stays_where_it_was_left() {
    assert!(!poke(false));
}
