//! Reading dumps and playlists (CDs are in dos.rs). Dumps are made of a
//! few made-up bytes here; no ROM is read.

use std::path::{Path, PathBuf};

use disc::library;

#[allow(dead_code)] // the cue sheets only
mod diskimages;
mod support;

use support::{deflated, sha, Tmp};

fn fails(path: &Path) -> String {
    library::read(path, None).err().unwrap_or_else(|| panic!("{} reads", path.display())).detail
}

fn nes() -> Vec<u8> {
    [b"NES\x1a", &[0u8; 60][..]].concat()
}

#[test]
fn test_plain_file() {
    let dir = Tmp::new("plain");
    let d = library::read(&dir.put("Game.nes", &nes()), None).unwrap();
    assert_eq!((d.name.as_str(), d.system.unwrap().id), ("Game.nes", "nes"));
    assert_eq!(d.sha1, sha(&nes()));
}

#[test]
fn test_zip_is_hashed_by_its_game() {
    let dir = Tmp::new("zip");
    let d = library::read(&dir.put("Game.zip", &deflated(&[("readme.txt", b"hi"), ("sub/Game.gb", b"game bytes")])), None).unwrap();
    assert_eq!((d.name.as_str(), d.data.as_slice(), d.system.unwrap().id), ("Game.gb", &b"game bytes"[..], "gb"));
    assert_eq!(d.sha1, sha(b"game bytes"));
}

// FreeDOS packages' APPINFO/NAME.SV made their games Supervision cartridges.
#[test]
fn test_a_dos_package_with_a_swedish_description_is_dos() {
    let dir = Tmp::new("appinfo");
    let p = dir.put("senet.zip", &deflated(&[("APPINFO/SENET.SV", b"Title: Senet\r\n"), ("GAMES/SENET/SENET.EXE", &support::exe())]));
    assert_eq!(library::read(&p, None).unwrap().system.unwrap().id, "dos");
}

#[test]
fn test_zip_with_two_games() {
    let dir = Tmp::new("two");
    let p = dir.put("Two.zip", &deflated(&[("a.gb", b"a"), ("b.nes", b"b")]));
    assert_eq!(fails(&p), "2 game files in the zip, not one");
    assert_eq!(library::read(&p, Some("nes")).unwrap().data, b"b");
}

#[test]
fn test_unknown_extension_needs_a_system() {
    let dir = Tmp::new("unknown");
    let p = dir.put("game.xyz", b"x");
    assert!(library::read(&p, None).unwrap().system.is_none());
    assert_eq!(library::read(&p, Some("gb")).unwrap().system.unwrap().id, "gb");
}

#[test]
fn test_limits() {
    // The real limits: a sparse file a byte over, and a zip whose entry says its member is.
    let dir = Tmp::new("limits");
    assert_eq!(fails(&dir.sparse("Big.nes", b"x", library::READ_LIMIT + 1)), "over 96 MB");
    let mut z = deflated(&[("big.gb", &[b'x'; 100])]);
    let entry = z.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    z[entry + 24..entry + 28].copy_from_slice(&(library::ZIP_MEMBER_LIMIT as u32 + 1).to_le_bytes());
    assert_eq!(fails(&dir.put("Big.zip", &z)), "zip member over 64 MB");
}

// Triforce discs, over the cap of a file read into memory, came out unreadable.
#[test]
fn test_a_compressed_disc_over_the_read_cap_is_hashed() {
    let dir = Tmp::new("rvz");
    let disc = dir.sparse("big.rvz", b"RVZ", 100 << 20);
    assert_eq!(library::read(&disc, Some("triforce")).unwrap().sha1.len(), 40);
}

#[test]
fn test_missing_and_bad_zip() {
    let dir = Tmp::new("bad");
    assert_eq!(fails(&dir.0.join("gone.nes")), "can't read: No such file or directory");
    assert_eq!(fails(&dir.put("bad.zip", b"not a zip")), "bad zip: File is not a zip file");
}

#[test]
fn test_a_playlist_of_disks() {
    let dir = Tmp::new("playlist");
    let disks: Vec<PathBuf> = vec![dir.put("Game (Side 1).d64", b"one"), dir.put("Game (Side 2).d64", b"two")];
    let m3u = dir.0.join("g.m3u");
    library::playlist(&disks, &m3u).unwrap();
    let d = library::read(&m3u, None).unwrap();
    assert_eq!((d.name.as_str(), d.data.as_slice(), d.system.unwrap().id), ("Game (Side 1).d64", &b"one"[..], "c64"));
    assert_eq!(d.sha1, sha(b"one"));
    assert_eq!(d.disks.unwrap().iter().map(|x| x.data.clone()).collect::<Vec<_>>(), [b"one", b"two"]);
    let rel = dir.put("rel.m3u", b"# sides\nGame (Side 1).d64\n\nGame (Side 2).d64\n");
    assert_eq!(library::read(&rel, None).unwrap().disks.unwrap().len(), 2);
    dir.put("x.gb", b"gb");
    for bad in ["", "Game (Side 1).d64\nx.gb\n", "gone.d64\n", "rel.m3u\n"] {
        fails(&dir.put("bad.m3u", bad.as_bytes()));
    }
}

#[test]
fn test_a_file_it_may_not_open_is_reported_and_tried_again() {
    // rime's library lists 401 GB, GBC and NES files a place's user may not open
    // (2026-12-17): one of them stopped the whole scan.
    use std::os::unix::fs::PermissionsExt;
    let dir = Tmp::new("shut");
    let shut = dir.put("lib/A.nes", &nes());
    dir.put("lib/B.nes", &[b"NES\x1a", &[1u8; 60][..]].concat());
    let mode = |m| std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0);
    if std::fs::read(&shut).is_ok() {
        return eprintln!("skipped: run as root, which opens any file");
    }
    let scan = || library::scan(&dir.0.join("lib"), &dir.0.join("work"), None, |_| {}).unwrap();
    let found: Vec<_> = scan().into_iter().map(|f| (f.path.rsplit('/').next().unwrap().to_string(), f.error)).collect();
    assert_eq!(found, [("A.nes".to_string(), Some("can't read: Permission denied".to_string())), ("B.nes".to_string(), None)]);
    mode(0o644); // opened now, its size and time the same
    for f in scan() {
        assert!(f.error.is_none() && f.sha1.is_some(), "{f:?}");
    }
}

#[test]
fn test_a_cue_is_keyed_by_its_first_data_track() {
    let dir = Tmp::new("cue");
    let cd = diskimages::raw_track(&diskimages::iso(&[("GAME.EXE", &support::exe())]));
    dir.put("game (track 1).BIN", &cd); // case differs from the cue's: found
    let audio = dir.put("Game (Track 2).bin", &[7; 2352]);
    let cue = dir.put(
        "Game.cue",
        b"FILE \"Game (Track 1).bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n\
          FILE \"Game (Track 2).bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n",
    );
    let d = library::read(&cue, None).unwrap();
    assert_eq!((d.sha1, d.system.is_none()), (sha(&cd), true));
    std::fs::remove_file(audio).unwrap();
    assert!(fails(&cue).contains("isn't there"), "{}", fails(&cue));
}
