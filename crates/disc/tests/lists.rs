//! The dump lists, read from made-up DATs through a made-up GitHub; nothing
//! is fetched.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::json;

use disc::lists::{self, Done, FetchError, Lists, UpdateError};
use disc::{dat, dos, systems};

mod support;

use support::{sha, Tmp};

const GB: &str = "no-intro/Nintendo - Game Boy";

fn game() -> String {
    sha(b"a game")
}

fn other() -> String {
    sha(b"another game")
}

fn dat_of(sha1s: &[String]) -> Vec<u8> {
    let mut out = "clrmamepro (\n\tname \"Nintendo - Game Boy\"\n)\n\n".to_string();
    for (i, s) in sha1s.iter().enumerate() {
        out += &format!(
            "game (\n\tname \"Game {i} (World)\"\n\trom ( name \"Game {i} (World).gb\" size 6 crc 00000000 sha1 {} )\n)\n",
            s.to_uppercase()
        );
    }
    out.into_bytes()
}

/// Serves listings and DATs for the URLs `update` asks for, and counts the asks.
#[derive(Default)]
struct GitHub {
    /// "<list>/<name>.dat" -> its bytes
    files: BTreeMap<String, Vec<u8>>,
    asked: RefCell<usize>,
}

impl GitHub {
    fn of(files: &[(&str, Vec<u8>)]) -> GitHub {
        GitHub { files: files.iter().map(|(p, b)| (format!("{p}.dat"), b.clone())).collect(), ..GitHub::default() }
    }

    fn put(&mut self, path: &str, data: Vec<u8>) {
        self.files.insert(format!("{path}.dat"), data);
    }

    fn get(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        *self.asked.borrow_mut() += 1;
        for list in lists::LISTS {
            if url == lists::LISTING.replace("{list}", list) {
                let rows: Vec<_> = self
                    .files
                    .iter()
                    .filter_map(|(p, b)| {
                        Some(json!({"name": p.strip_prefix(&format!("{list}/"))?, "type": "file", "sha": lists::blob_sha(b)}))
                    })
                    .collect();
                return Ok(serde_json::to_vec(&rows).unwrap());
            }
        }
        for (p, b) in &self.files {
            let (list, name) = p.split_once('/').unwrap();
            let at = |pattern: &str| pattern.replace("{list}", list).replace("{name}", &lists::quote(name));
            if list == "dat" && url == at(lists::PROGRAM_FILE) {
                return Ok(json!({"name": name, "type": "file", "sha": lists::blob_sha(b), "content": ""}).to_string().into_bytes());
            }
            if url == at(if list == "dat" { lists::PROGRAM_RAW } else { lists::RAW }) {
                return Ok(b.clone());
            }
        }
        Err(FetchError::Status(404))
    }

    /// `update` one system from here: what it did, and how many times it asked.
    fn update(&self, work: &Path, system: &str) -> (Done, usize) {
        *self.asked.borrow_mut() = 0;
        let done = lists::update(work, &[system.into()], &|url| self.get(url), &mut |_| {}).unwrap();
        (done, *self.asked.borrow())
    }
}

fn none() -> Vec<String> {
    Vec::new()
}

#[test]
fn test_sha1s_only() {
    let mut want = vec![game(), other()];
    want.sort();
    assert_eq!(dat::sha1s(&dat_of(&[other(), game(), game()])), want);
}

#[test]
fn test_blob_sha_is_gits() {
    // `git hash-object` of a file holding "hello\n".
    assert_eq!(lists::blob_sha(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
}

#[test]
fn test_update_fetches_only_what_moved() {
    let dir = Tmp::new("lists-moved");
    let mut gh = GitHub::of(&[(GB, dat_of(&[game()]))]);
    let (done, asked) = gh.update(&dir.0, "gb");
    assert_eq!((done.fetched, asked), (vec![GB.to_string()], 5)); // four listings and one DAT
    let kept = lists::kept(&dir.0, "no-intro", "Nintendo - Game Boy");
    assert!(!std::fs::read_to_string(&kept).unwrap().contains("Game 0"), "no name from a DAT is kept");
    let (done, asked) = gh.update(&dir.0, "gb");
    assert_eq!((done.fetched, done.same, asked), (none(), vec![GB.to_string()], 4)); // the listings only
    gh.put(GB, dat_of(&[game(), other()]));
    gh.update(&dir.0, "gb");
    assert_eq!(Lists::new(&dir.0).lookup("gb", &other(), None, &[]), Some("no-intro"));
    gh.files.clear();
    let (done, _) = gh.update(&dir.0, "gb");
    assert_eq!(done.gone, [GB]);
    assert!(!kept.exists());
}

#[test]
fn test_a_dat_that_isnt_the_listed_one_is_refused() {
    let dir = Tmp::new("lists-tampered");
    let gh = GitHub::of(&[(GB, dat_of(&[game()]))]);
    let tampered = |url: &str| {
        let mut data = gh.get(url)?;
        if url.starts_with("https://raw.") {
            data.push(b'\n');
        }
        Ok(data)
    };
    let UpdateError(why) = lists::update(&dir.0, &["gb".into()], &tampered, &mut |_| {}).unwrap_err();
    assert!(why.contains("isn't the file GitHub listed"), "{why}");
    assert!(!Lists::new(&dir.0).read("gb"));
}

#[test]
fn test_first_list_wins_and_headerless() {
    let dir = Tmp::new("lists-first");
    GitHub::of(&[("tosec/Nintendo - Game Boy", dat_of(&[game(), other()])), (GB, dat_of(&[game()]))]).update(&dir.0, "gb");
    let mut kept = Lists::new(&dir.0);
    assert_eq!(kept.lookup("gb", &game(), None, &[]), Some("no-intro"));
    assert_eq!(kept.lookup("gb", &other(), None, &[]), Some("tosec"));
    let unknown = sha(b"nobody's");
    assert_eq!(kept.lookup("gb", &unknown, None, &[]), None);
    assert_eq!(kept.lookup("gb", &unknown, Some(&other()), &[]), Some("tosec"));
    // A NES file whose header isn't No-Intro's: TOSEC names it whole, No-Intro without its
    // header, and No-Intro comes first (every NES game of the proof set, 2026-12-17).
    assert_eq!(kept.lookup("gb", &other(), Some(&game()), &[]), Some("no-intro"));
    assert!(!kept.read("nes"));
}

#[test]
fn test_a_game_boy_dump_is_found_in_either_game_boys_list() {
    // Pokemon Yellow, a Game Boy cart with colours, sits in rime's gbc folder as a .gbc;
    // No-Intro lists it under Game Boy (2026-12-17).
    let dir = Tmp::new("lists-boys");
    GitHub::of(&[(GB, dat_of(&[game()])), ("no-intro/Nintendo - Game Boy Color", dat_of(&[other()]))]).update(&dir.0, "gbc");
    let mut kept = Lists::new(&dir.0);
    assert_eq!(kept.lookup("gbc", &game(), None, &[]), Some("no-intro"));
    assert_eq!(kept.lookup("gb", &other(), None, &[]), Some("no-intro"));
    assert_eq!(kept.lookup("nes", &game(), None, &[]), None);
}

// -- DOS games, named by their programs in libretro-database's dat/DOS.dat -----------------------------

const DOS_DAT: &str = "clrmamepro (\n\tname \"DOS\"\n)\n
game (\n\tname \"Emeritus Pong\"\n\trom ( name \"empong.exe\" size 249856 crc 2D4F4A0A )\n)\n
game (\n\tname \"Some Game\"\n\trom ( name \"Disk1.ima\" size 368640 crc 05B94499 )\n)\n
game (\n\tname \"Zmiy\"\n\trom ( name \"ZMIY.EXE\" size 10698 crc 7E503DE0 )\n)\n";

#[test]
fn test_program_keys() {
    // Programs only, not disk images; the DAT's names are never kept.
    assert_eq!(dat::program_keys(DOS_DAT.as_bytes()), ["2d4f4a0a:249856", "7e503de0:10698"]);
}

#[test]
fn test_update_and_lookup() {
    let dir = Tmp::new("lists-dos");
    let mut gh = GitHub::of(&[("dat/DOS", DOS_DAT.into())]);
    let dos = ["libretro-dos/DOS"];
    let (done, asked) = gh.update(&dir.0, "dos");
    assert_eq!(done.fetched, dos);
    assert_eq!(asked, 2); // the file's entry and the file; no metadat listing
    let kept = lists::kept(&dir.0, "libretro-dos", "DOS");
    assert!(!std::fs::read_to_string(&kept).unwrap().contains("Pong"));
    let (done, asked) = gh.update(&dir.0, "dos");
    assert_eq!((done.same, asked), (vec![dos[0].to_string()], 1));
    let mut found = Lists::new(&dir.0);
    assert!(found.read("dos"));
    let pong = "2d4f4a0a:249856".to_string();
    assert_eq!(found.lookup("dos", &game(), None, &["00000000:5".into(), pong.clone()]), Some("libretro-dos"));
    assert_eq!(found.lookup("dos", &game(), None, &["05b94499:368640".into()]), None);
    assert_eq!(found.lookup("gb", &game(), None, &[pong]), None, "DOS's list only");
    gh.files.clear();
    assert_eq!(gh.update(&dir.0, "dos").0.gone, dos);
    assert!(!kept.exists());
}

#[test]
fn test_the_test_games() {
    // Two of the six DOS test games' programs are in DOS.dat (2026-12-16): Smiley's and
    // Zmiy's. ZZT's, Says Who's, Mistral's and Senet's aren't.
    assert_eq!(systems::get("dos").unwrap().programs_dat, "DOS");
    let roms: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/roms");
    for (game, key) in [("smiley", "d911d3be:54205"), ("zmiy", "7e503de0:10698"), ("mistral", "74e1c3f9:299520")] {
        let files = dos::canonical(dos::unpack(&roms.join(game).join(format!("{game}.zip"))).unwrap()).unwrap();
        assert_eq!(dos::program_keys(&files).unwrap(), [key], "{game}");
    }
}
