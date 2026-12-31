//! Picking the title and a gameplay frame by rule, decided again from the fixtures in
//! tests/fixtures. No core is loaded: each fixture holds every sample's measures and
//! signature and every answer the core gave, as `dev record-fixtures` records them.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use retro::CoreError;

use disc::pick::{self, Error};
use disc::takes::{self, Sample};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn fixture(name: &str) -> Value {
    let text = std::fs::read_to_string(fixtures().join(format!("{name}.json"))).expect("a fixture");
    serde_json::from_str(&text).expect("a fixture is JSON")
}

fn names() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(fixtures())
        .expect("tests/fixtures")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| p.file_stem().expect("a name").to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// The pad fixtures' picks and takes.
fn pads() -> Vec<(&'static str, Value, Value)> {
    vec![
        (
            "libbet",
            json!({"title": {"line": "boot", "frame": 414, "how": "probe"}, "snap": {"line": "played", "frame": 588}}),
            json!({"takes": [["title", 1, "boot", 414, "fa741a1d6fa17351"],
                             ["title", 2, "menus", 468, "8b7144b4a09ab259"],
                             ["title", 3, "boot", 66, "68e9f2463a453aae"],
                             ["snap", 1, "searched1", 2682, "f4640f9919d0abf5"],
                             ["snap", 2, "played", 588, "d1137061b7b6a731"]],
                   "rejects": [["snap", "played", 438, ["fade", "still"], "854c7a29ac763bad"]]}),
        ),
        (
            "ucity",
            json!({"title": {"line": "boot", "frame": 60, "how": "probe"}, "snap": null}),
            json!({"takes": [["title", 1, "boot", 60, "f2d186eafe5b0a40"]],
                   "rejects": [["snap", "boot", 1110, ["fade", "title", "still"], "a968ff1a80b14e61"],
                               ["snap", "boot", 2070, ["fade", "title", "still"], "3492ba49b4fa2f7a"],
                               ["snap", "boot", 594, ["title", "still"], "30d01a01c3707ab3"],
                               ["snap", "boot", 240, ["title", "still"], "0042fa4f09d5cf36"],
                               ["snap", "played", 204, ["blank", "fade", "text"], "fce7729501bbb092"],
                               ["snap", "played", 408, ["blank", "fade", "text"], "c031e43288e4eba6"]]}),
        ),
        (
            "thwaite",
            json!({"title": {"line": "boot", "frame": 18, "how": "probe"}, "snap": {"line": "played", "frame": 318}}),
            json!({"takes": [["title", 1, "landing", 210, "49db4e2819688d5d"],
                             ["title", 2, "menus", 420, "cbf6699c731f8a59"],
                             ["title", 3, "menus", 1026, "c523d556687b5e5b"],
                             ["title", 4, "boot", 18, "ee08422ed1f59892"],
                             ["snap", 1, "played", 318, "f98d3090caf063a6"],
                             ["snap", 2, "played", 2376, "efa0e73e774c44f6"]],
                   "rejects": [["snap", "played", 150, ["story"], "868b012dda27283c"],
                               ["snap", "played", 444, ["duplicate"], "5f3ae2aef6494060"],
                               ["snap", "played", 2634, ["duplicate"], "027819593ff109a6"]]}),
        ),
        (
            "nova",
            json!({"title": {"line": "boot", "frame": 24, "how": "probe"}, "snap": {"line": "played", "frame": 2364}}),
            json!({"takes": [["title", 1, "boot", 24, "d6ee6bf875df716c"],
                             ["title", 2, "menus", 312, "10902f1e1ed9eb23"],
                             ["title", 3, "menus", 1524, "2e8757eef19b40e0"],
                             ["title", 4, "menus", 72, "35f4614e40ec5b8b"],
                             ["snap", 1, "played", 2364, "9caa0223fc2484a4"],
                             ["snap", 2, "played", 2586, "f94ca58836a2c09c"], ["snap", 3, "played", 2154, "d1b2ea7575796f45"]],
                   "rejects": [["title", "landing", 210, ["duplicate", "text"], "18bf7bb17837c3fd"],
                               ["title", "menus", 1362, ["text"], "490899eae92785de"],
                               ["title", "menus", 798, ["text"], "4c2b5c66fa6116af"],
                               ["snap", "played", 2370, ["duplicate"], "af0398a0ae84d956"],
                               ["snap", "played", 2592, ["duplicate"], "ab6b75a1114bd0f4"],
                               ["snap", "played", 2058, ["fade"], "4a9fe2c940f7d9dd"],
                               ["snap", "played", 1092, ["blank", "fade", "still", "text"], "cb6e550fd62093f2"],
                               ["snap", "played", 1590, ["blank", "fade", "still", "text"], "b55ea5599b197d91"]]}),
        ),
        (
            "thwaite-script",
            json!({"title": {"line": "script", "frame": 12, "how": "first screen left"}, "snap": {"line": "script", "frame": 318}}),
            json!({"takes": [["title", 1, "script", 12, "ee08422ed1f59892"], ["snap", 1, "script", 318, "f98d3090caf063a6"],
                             ["snap", 2, "script", 2376, "efa0e73e774c44f6"]],
                   "rejects": [["snap", "script", 312, ["duplicate"], "2d2158b02c1b9c3a"],
                               ["snap", "script", 2634, ["duplicate"], "027819593ff109a6"]]}),
        ),
    ]
}

/// The DOS fixtures' (the pinned dosbox_pure, 90 s, walked).
fn dos() -> Vec<(&'static str, Value, Value)> {
    vec![
        (
            "zzt",
            json!({"title": {"line": "walk", "frame": 1620, "how": "last screen left"}, "snap": {"line": "walk", "frame": 3468}}),
            json!({"takes": [["title", 1, "walk", 1620, "5d969e9897264fbc"], ["snap", 1, "walk", 3468, "75f56f16dc78a85d"]], "rejects": [["title", "walk", 84, ["text"], "f43553e424ea4135"], ["title", "walk", 510, ["text"], "5178ef438f0406e0"], ["snap", "walk", 3498, ["duplicate", "text"], "e2cc94baeb35cb10"]]}),
        ),
        (
            "sayswho",
            json!({"title": {"line": "walk", "frame": 96, "how": "still"}, "snap": {"line": "walk", "frame": 942}}),
            json!({"takes": [["title", 1, "walk", 96, "db9686c0fd399e1c"], ["snap", 1, "walk", 942, "74cb5b2cfbeb1804"]], "rejects": [["snap", "walk", 618, ["story"], "becb9c1922d80078"], ["snap", "walk", 1932, ["story"], "2ca5cee02e4ab99a"], ["snap", "walk", 210, ["fade", "still"], "339757798ed451aa"]]}),
        ),
        (
            "smiley",
            json!({"title": null, "snap": {"line": "walk", "frame": 426}}),
            json!({"takes": [["snap", 1, "walk", 426, "ed348b103ba418b3"], ["snap", 2, "walk", 1176, "a0effbd4161dac74"], ["snap", 3, "walk", 1542, "6da03c1b34e354cf"], ["snap", 4, "walk", 2160, "d9b15b3bf2913f7f"]], "rejects": [["snap", "walk", 432, ["duplicate"], "f6cdd2e8620f2644"], ["snap", "walk", 1188, ["duplicate"], "58c2a9e59498c478"]]}),
        ),
        (
            "mistral",
            json!({"title": {"line": "walk", "frame": 810, "how": "last screen left"}, "snap": null}),
            json!({"takes": [["title", 1, "walk", 510, "3ce03f28ecb736bc"], ["title", 2, "walk", 810, "d9a99c80a35233d4"]], "rejects": [["title", "walk", 288, ["duplicate", "text"], "a8d728b698481ac2"], ["snap", "walk", 1098, ["title"], "16e06ffd8ad25e00"], ["snap", "walk", 1320, ["fade", "still"], "851a5fd8a060e4ca"], ["snap", "walk", 1608, ["title", "still"], "5b477375762a2213"]]}),
        ),
        (
            "senet",
            json!({"title": null, "snap": {"line": "walk", "frame": 804}}),
            json!({"takes": [["snap", 1, "walk", 804, "909b43d7cee85c49"]], "rejects": [["snap", "walk", 822, ["duplicate", "unstable", "text"], "24a2977ed6b514b3"]]}),
        ),
        (
            "zmiy",
            json!({"title": {"line": "walk", "frame": 5394, "how": "last press"}, "snap": null}),
            json!({"takes": [["title", 1, "walk", 84, "0661d0e76c6116f7"]], "rejects": [["title", "walk", 4284, ["unstable"], "d03f7939b6239382"], ["title", "walk", 954, ["text"], "bf4caa9fdca5cd35"], ["snap", "walk", 5466, ["blank", "fade", "title", "unstable", "text"], "f533d04a8ead0823"]]}),
        ),
        (
            "blkdrop",
            json!({"title": {"line": "walk", "frame": 540, "how": "last screen left"}, "snap": {"line": "walk", "frame": 6288}}),
            json!({"takes": [["title", 1, "walk", 462, "be5e5b6e5de88a7c"], ["snap", 1, "walk", 6288, "d752be0807a4dc17"]], "rejects": [["snap", "walk", 6240, ["duplicate"], "f71e4dd4b25f0da0"], ["snap", "walk", 3930, ["still"], "c06bc4736322508e"]]}),
        ),
    ]
}

fn replay(data: &Value) -> pick::Picked {
    pick::replay(data, &[]).expect("the fixture answers everything asked")
}

/// The Spectrum fixtures' picks and takes.
fn spectrum() -> Vec<(&'static str, Value, Value)> {
    vec![
        (
            "snake",
            json!({"title": {"line": "script", "frame": 252, "how": "first screen left"}, "snap": {"line": "script", "frame": 2874}}),
            json!({"takes": [["title", 1, "script", 252, "1e09e34fcb3d8612"], ["snap", 1, "script", 2874, "3beca70e070c03a3"]],
                   "rejects": [["snap", "script", 2898, ["duplicate"], "ed9055c8f82e2e67"]]}),
        ),
        (
            "snakez80",
            json!({"title": {"line": "walk", "frame": 546, "how": "first screen left"}, "snap": {"line": "walk", "frame": 654}}),
            json!({"takes": [["title", 1, "walk", 546, "1e09e34fcb3d8612"], ["title", 2, "walk", 774, "0343e41123b829f0"], ["snap", 1, "walk", 654, "5bb8537e8c625a24"], ["snap", 2, "searched1", 3276, "4a55bae2442a7834"]],
                   "rejects": [["snap", "walk", 672, ["duplicate"], "4a6a02c3da53d0f8"], ["snap", "walk", 1428, ["still"], "fa7e30534fb97a6a"],
                               ["snap", "searched1", 3288, ["duplicate"], "9ffba2f0b93df5c0"], ["snap", "searched1", 3486, ["story", "still"], "ef9c92438625ad71"], ["snap", "searched2", 720, ["duplicate"], "c7a7862422cb90c2"]]}),
        ),
        (
            "oneway",
            json!({"title": {"line": "walk", "frame": 546, "how": "first screen left"}, "snap": {"line": "walk", "frame": 1422}}),
            json!({"takes": [["title", 1, "walk", 546, "178c49c9727b8a61"], ["snap", 1, "searched1", 1656, "d8f20f35c1228ba8"], ["snap", 2, "walk", 1422, "a1af39f4ba23d0ea"]],
                   "rejects": [["snap", "walk", 1428, ["duplicate"], "b28dc77ebb3b2b77"],
                               ["snap", "searched1", 1692, ["duplicate"], "c1b2055f57dbd99a"], ["snap", "searched2", 906, ["story", "text"], "b834ae5f04c5e7ac"]]}),
        ),
        (
            "666",
            json!({"title": {"line": "walk", "frame": 1374, "how": "first screen left"}, "snap": {"line": "walk", "frame": 3648}}),
            json!({"takes": [["title", 1, "loading", 5, "40673260a28dd8c8"], ["snap", 1, "walk", 3648, "b699581544dd3db7"]],
                   "rejects": [["title", "walk", 1374, ["text"], "c5d9ca11e6e47d90"], ["snap", "walk", 3672, ["duplicate"], "ee40f17b83dc2bb7"]]}),
        ),
    ]
}

#[test]
fn each_fixture_picks_and_keeps_what_test_pick_says() {
    for (name, picked, kept) in pads().into_iter().chain(spectrum()).chain(dos()) {
        let data = fixture(name);
        let r = replay(&data);
        assert_eq!(pick::picked(&r), picked, "{name}: picks");
        assert_eq!(pick::summary(&r), kept, "{name}: takes");
        assert_eq!(data["picked"], picked, "{name}: the fixture was recorded with other picks");
        assert_eq!(data["takes"], kept, "{name}: the fixture was recorded with other takes");
    }
}

/// Every fixture, pads and walks alike, decides what the pickers recorded in it.
#[test]
fn each_fixture_picks_what_it_recorded() {
    let names = names();
    assert_eq!(names.len(), 18, "{names:?}");
    let mut wrong = Vec::new();
    for name in &names {
        let data = fixture(name);
        match pick::replay(&data, &[]) {
            Ok(r) => {
                if pick::picked(&r) != data["picked"] {
                    wrong.push(format!("{name}: picked {} not {}", pick::picked(&r), data["picked"]));
                }
                if pick::summary(&r) != data["takes"] {
                    wrong.push(format!("{name}: takes {} not {}", pick::summary(&r), data["takes"]));
                }
            }
            Err(e) => wrong.push(format!("{name}: {e}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn up_to_two_titles_and_four_gameplay_takes() {
    for name in names() {
        let r = replay(&fixture(&name));
        let count = |k: &str| r.takes.iter().filter(|t| t.kind == k).count();
        // A pad game has the screens its menus led to and what a search found besides.
        let pad = ["libbet", "thwaite", "nova"].contains(&name.as_str());
        assert!(count("title") <= if pad { takes::TITLES_SHOWN } else { takes::TITLES }, "{name}");
        assert!(count("snap") <= if pad { 2 * takes::SNAPS } else { takes::SNAPS }, "{name}");
        let ids: std::collections::BTreeSet<&str> = r.takes.iter().map(|t| t.id()).collect();
        assert_eq!(ids.len(), r.takes.len(), "{name}");
        for t in &r.rejects {
            assert!(!t.reasons.is_empty(), "{name}");
            assert_eq!(t.reason(), t.reasons[0], "{name}");
        }
    }
}

#[test]
fn a_known_bad_screen_is_turned_down() {
    // Nova's first title named a known bad screen goes as `boot`, and the screen Start led to,
    // turned down as its near copy and a page of text, is the first title after all.
    let data = fixture("nova");
    let shown = data["looks"]["boot"]["24"]["screen"].as_str().expect("a signature").to_string();
    let r = pick::summary(&pick::replay(&data, &[(shown, "made-up bad screen".into())]).expect("answers"));
    assert!(r["rejects"].as_array().expect("rejects").contains(&json!(["title", "boot", 24, ["boot"], "d6ee6bf875df716c"])));
    assert_eq!(r["takes"][0], json!(["title", 1, "landing", 210, "18bf7bb17837c3fd"]));
}

#[test]
fn a_crack_intro_is_never_kept_as_a_title() {
    let mut data = fixture("c64-hopcut");
    let intro = &data["looks"]["walk"]["462"];
    assert_eq!((&intro["words"], &intro["bars"]), (&json!(["PRESENTS", "CRACKED", "GREETINGS"]), &json!(8)));
    // Without the words (or memory crack markers) it would have been kept, as the one title there is.
    let words = data["looks"]["walk"]["462"]["words"].clone();
    for facts in data["looks"]["walk"].as_object_mut().expect("looks").values_mut() {
        let map = facts.as_object_mut().expect("facts");
        for key in ["words", "cracked", "cracked_for", "cracked_before", "cracked_shown"] {
            map.remove(key);
        }
    }
    data["moved"]["walk"]["462"] = json!({"moved": [[0, 0, 0.0], [0, 0, 0.0], [0, 0, 0.0], [0, 0, 0.0]], "alone": 0});
    let first = |d: &Value| pick::summary(&replay(d))["takes"][0].clone();
    assert_eq!(first(&data), json!(["title", 1, "walk", 462, "e1392a0bd9c1ffcb"]));
    // PRESENTS alone over the bars is enough; PRESENTS on a plain border isn't.
    // The intro itself stays rejected as `wrong` while Option A supplies a distinct gameplay frame.
    assert_eq!(words[0], "PRESENTS");
    data["looks"]["walk"]["462"]["words"] = json!(["PRESENTS"]);
    let res = pick::summary(&replay(&data));
    assert!(res["takes"].as_array().expect("takes").iter().all(|t| t[3] != 462));
    assert!(res["rejects"].as_array().expect("rejects").contains(&json!(["title", "walk", 462, ["wrong"], "e1392a0bd9c1ffcb"])));
    assert_eq!(res["takes"][0], json!(["title", 1, "walk", 2322, "8ab514b52ac77053"]));
    data["looks"]["walk"]["462"]["bars"] = json!(1);
    assert_eq!(first(&data).as_array().expect("a take")[..4], json!(["title", 1, "walk", 462]).as_array().expect("four")[..]);
}

#[test]
fn a_title_the_crackers_words_came_with_is_an_intro() {
    let mut data = fixture("c64-hop");
    let titles = |d: &Value| {
        let r = pick::summary(&replay(d));
        let of = |k: &str| r[k].as_array().expect("a list").iter().filter(|t| t[0] == "title").cloned().collect::<Vec<_>>();
        (of("takes"), of("rejects"))
    };
    assert_eq!(titles(&data).0[0][3], 576);
    let facts = data["looks"]["walk"]["576"].as_object_mut().expect("facts");
    let words = json!({"cracked": ["CRACKED", "TRAINED"], "cracked_for": 96, "cracked_before": 0, "cracked_shown": ""});
    facts.extend(words.as_object().expect("facts").clone());
    let (kept, down) = titles(&data);
    assert!(kept.is_empty() && down[0][2] == 576 && down[0][3] == json!(["wrong"]), "{kept:?} {down:?}");
    // With a picture that had the words before it, it is the game's own.
    data["looks"]["walk"]["576"]["cracked_before"] = json!(9);
    assert_eq!(titles(&data).0[0][3], 576);
}

#[test]
fn a_story_panel_doesnt_answer_the_pad() {
    // Thwaite's tutorial panel scores above the missiles; held Right and Left run it the same.
    let r = replay(&fixture("thwaite"));
    assert_eq!(r.ranked[0]["frame"], 150);
    assert!(r.ranked[0]["score"].as_f64().expect("a score") > r.snap.as_ref().expect("a snap").score);
    assert_eq!(r.poked[0]["answers"], false);
    assert_eq!(r.poked.last().expect("pokes")["answers"], true);
}

#[test]
fn the_city_behind_the_logo_isnt_gameplay() {
    let r = replay(&fixture("ucity"));
    assert!(r.logo_cells > 0);
    assert_eq!(r.candidates, 0);
}

#[test]
fn a_puzzle_comes_through_the_still_fallback() {
    let r = replay(&fixture("libbet"));
    assert!(!r.snap.expect("a snap").moving);
}

#[test]
fn an_answer_the_fixture_lacks_fails_loudly() {
    let mut data = fixture("nova");
    data["pokes"] = json!({});
    assert!(matches!(pick::replay(&data, &[]), Err(Error::Missing(_))));
}

fn sample(frame: u64, sig: &[u32], diff: f64) -> Sample {
    Sample { frame, bg: 0.5, detail: 0.3, colours: 8, diff, sig: sig.to_vec() }
}

#[test]
fn pack_round_trips() {
    let samples = vec![sample(6, &[0, 1, 2, 300], 0.0), sample(12, &[5, 5, 5, 70000], 0.25)];
    assert_eq!(takes::unpack(&takes::pack(&samples, false)).expect("unpacks"), samples);
}

#[test]
fn pack_round_trips_signatures_of_two_sizes() {
    // A DOS game changes its screen's size; its signatures change length with it.
    let samples = vec![sample(6, &[0, 1, 2, 300], 0.0), sample(12, &[5, 5], 0.0), sample(18, &[7, 8, 9], 0.0)];
    let packed = takes::pack(&samples, false);
    assert_eq!(packed["lens"], json!([4, 2, 3]));
    assert_eq!(takes::unpack(&packed).expect("unpacks"), samples);
    assert!(takes::pack(&samples[..1], false).get("lens").is_none());
}

/// The fixtures' packed samples come out byte for byte as Python's lzma and base64 wrote
/// them: the same liblzma at the same preset.
#[test]
fn pack_writes_the_fixtures_bytes() {
    for name in names() {
        let data = fixture(&name);
        for (line, l) in data["lines"].as_object().expect("lines") {
            let samples = takes::unpack(&l["samples"]).expect("unpacks");
            assert_eq!(takes::pack(&samples, false), l["samples"], "{name} {line}");
        }
    }
}

// -- the variety rule, on made-up lines ------------------------

/// Every frame looks fine, but for those that render otherwise; a poke answers but on the
/// samples in `pages`.
#[derive(Default)]
struct Fine {
    unstable: Vec<u64>,
    pages: Vec<usize>,
}

impl pick::Oracle for Fine {
    fn poke(&mut self, _: &str, index: usize) -> Result<bool, Error> {
        Ok(!self.pages.contains(&index))
    }

    fn look(&mut self, line: &str, frame: u64) -> Result<takes::Facts, Error> {
        let facts = json!({"take": format!("{line}{frame}"), "repeats": !self.unstable.contains(&frame),
                           "glyphs": 0, "filled": 10, "screen": ""});
        Ok(facts.as_object().expect("facts").clone())
    }
}

/// A sample at `frame` with `shown` in the 10 cells under a sky of 90.
fn under_sky(frame: u64, shown: [u32; 10]) -> Sample {
    sample(frame, &[vec![0; 90], shown.to_vec()].concat(), 0.1)
}

/// A candidate for each of a line's samples, scored from `top` down.
fn candidates(line: &str, samples: &[Sample], top: f64, step: f64) -> Vec<takes::Candidate> {
    let facts = json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.05, "fade": false, "moves": 0.8,
                       "steady": false, "fallback": false, "apart": 0.6, "logo": 0.1});
    let one = |(index, s): (usize, &Sample)| takes::Candidate {
        line: line.into(),
        index,
        frame: s.frame,
        score: top - index as f64 * step,
        moving: true,
        parts: takes::Facts::new(),
        facts: facts.as_object().expect("facts").clone(),
        reasons: Vec::new(),
    };
    samples.iter().enumerate().map(one).collect()
}

/// What the walk down these lines' candidates keeps, as (line, frame), and turns down, as
/// (frame, reasons).
type Kept = (Vec<(String, u64)>, Vec<(u64, Vec<String>)>);
fn kept(lines: Vec<(&str, Vec<Sample>, f64, f64)>, mut oracle: Fine) -> Kept {
    let judged: Vec<takes::Candidate> = lines.iter().flat_map(|(n, s, top, step)| candidates(n, s, *top, *step)).collect();
    let lines: pick::Lines = lines.into_iter().map(|(n, s, ..)| (n.to_string(), std::rc::Rc::new(s))).collect();
    let mut w = pick::Walk::new(&lines, 60, &[], false);
    w.snaps(&mut oracle, &judged).expect("walked");
    (w.snaps.iter().map(|t| (t.line.clone(), t.frame)).collect(), w.rejects.iter().map(|t| (t.frame, t.reasons.clone())).collect())
}

fn on(line: &str, frames: &[u64]) -> Vec<(String, u64)> {
    frames.iter().map(|&f| (line.to_string(), f)).collect()
}

#[test]
fn test_two_from_one_source_while_the_other_has_more() {
    let played = (1..6).map(|k| under_sky(600 * k, [k as u32; 10])).collect();
    let boot = (1..3).map(|k| under_sky(600 * k, [10 + k as u32; 10])).collect();
    let (takes, _) = kept(vec![("played", played, 0.9, 0.01), ("boot", boot, 0.5, 0.01)], Fine::default());
    assert_eq!(takes, [on("played", &[600, 1200]), on("boot", &[600, 1200])].concat());
}

#[test]
fn test_close_takes_are_duplicates() {
    // The second differs in 1 of the 10 cells that show something, the third is under GAP
    // seconds on.
    let played =
        vec![under_sky(600, [1; 10]), under_sky(1200, [1, 1, 1, 1, 1, 1, 1, 1, 1, 2]), under_sky(750, [3; 10]), under_sky(1800, [4; 10])];
    let (takes, rejects) = kept(vec![("played", played, 0.9, 0.1)], Fine::default());
    assert_eq!(takes, on("played", &[600, 1800]));
    assert_eq!(rejects, [(1200, vec!["duplicate".to_string()]), (750, vec!["duplicate".to_string()])]);
}

#[test]
fn test_a_frame_that_renders_otherwise_is_unstable_and_the_next_one_goes_up() {
    let played = (1..4).map(|k| under_sky(600 * k, [k as u32; 10])).collect();
    let (takes, rejects) = kept(vec![("played", played, 0.9, 0.01)], Fine { unstable: vec![600], pages: vec![] });
    assert_eq!(takes, on("played", &[1200, 1800]));
    assert_eq!(rejects, [(600, vec!["unstable".to_string()])]);
}

#[test]
fn test_a_poke_that_fails_is_a_story_page() {
    let played = (1..3).map(|k| under_sky(600 * k, [k as u32; 10])).collect();
    let (takes, rejects) = kept(vec![("played", played, 0.9, 0.01)], Fine { unstable: vec![], pages: vec![0] });
    assert_eq!(takes, on("played", &[1200]));
    assert_eq!(rejects, [(600, vec!["story".to_string()])]);
}

// -- play or an animated title? -----------------------------

mod fakegame;
use fakegame::{Game, Scene};

/// The made-up game (a crack intro Space leaves, a title Fire leaves when it `starts`, play
/// the pad answers) walked as a C64 game at 50 frames a second: what was picked, and the
/// scene at the title's frame and the snap's.
fn walked(starts: bool, logo: bool, seconds: u64) -> (pick::Picked, Option<Scene>, Option<Scene>) {
    let system = disc::systems::get("c64").expect("the C64");
    let mut session = pick::Session::new(Game::new(starts, logo), 50.0, system, None, retro::Spill::new(std::env::temp_dir()));
    let mut walker = disc::walk::Walker::new(&disc::walk::walk_of("c64").expect("a walk"), 50.0, true, &[], &[]);
    let line = pick::Line::new("walk");
    let (r, lines, _) = pick::walked(&mut session, line, seconds * 50, Some(&mut walker), &[], false, &[], None).expect("walked");
    let mut scene = |frame: Option<u64>| {
        session.goto(&lines[0], frame?).expect("gone to");
        Some(session.core.scene)
    };
    let (title, snap) = (scene(r.title.as_ref().map(|t| t.frame)), scene(r.snap.as_ref().map(|c| c.frame)));
    (r, title, snap)
}

#[test]
fn test_play_after_an_intro_and_a_title() {
    let (r, title, snap) = walked(true, true, 40);
    assert!(r.play.is_some());
    assert_eq!(r.title.expect("a title").how, "last screen left");
    assert_eq!((title, snap), (Some(Scene::Title), Some(Scene::Play)), "not the crack intro");
}

#[test]
fn test_an_animated_title_it_cant_leave_is_the_title_and_not_play() {
    let (r, title, snap) = walked(false, true, 60);
    assert_eq!((r.play, title, snap), (None, Some(Scene::Title), None));
}

/// A Game Boy Color game behind a menu of languages: a publisher's logo fades in, the menu waits
/// for Start for ever, the title fades in behind it, and Start leaves that for play.
struct Menus {
    scene: i64,
    t: i64,
    /// The core can save a state.
    saves: bool,
}

impl Menus {
    fn new(saves: bool) -> Menus {
        Menus { scene: 0, t: 0, saves }
    }

    fn shown(&self) -> Vec<u8> {
        let mut px = vec![0xF0F0F0u32; 160 * 144];
        // Colours come up from white over 48 frames, a step every 12.
        let faded = |c: u32| {
            (0..3).fold(0, |out, k| out | ((0xF0 - (0xF0 - (c >> (8 * k) & 0xFF)) * (self.t / 12 + 1).min(5) as u32 / 5) << (8 * k)))
        };
        let mut fill = |x: usize, y: usize, w: usize, h: usize, c: u32| (y..y + h).for_each(|y| px[y * 160 + x..y * 160 + x + w].fill(c));
        match self.scene {
            0 => fill(60, 60, 40, 20, faded(0xC00000)),
            1 => (0..4).for_each(|k| fill(20, 20 + 28 * k, 60, 12, [0x2040C0, 0x202020, 0x202020, 0x202020][k])),
            2 => {
                for k in 0..12 {
                    fill(10 + 12 * k, 16 + 3 * (k % 4), 9, 50, faded([0xE04040, 0x40A040, 0x4040E0][k % 3]));
                    fill(10 + 12 * k, 90, 6, 40, faded([0x806020, 0x208080][k % 2]));
                }
            }
            _ => {
                fill(0, 0, 160, 100, 0x60A0F0);
                fill(0, 100, 160, 44, 0x208020);
                fill((self.t % 140) as usize, 84, 16, 16, 0xE02020);
            }
        }
        px.iter().flat_map(|p| p.to_le_bytes()).collect()
    }
}

impl pick::Machine for Menus {
    fn run(&mut self, frames: u32, pressed: &std::collections::BTreeSet<String>) -> Result<(), retro::CoreError> {
        for _ in 0..frames {
            self.t += 1;
            let start = pressed.contains("start");
            if self.scene == 0 && self.t > 180 || self.t > 30 && start && (1..3).contains(&self.scene) {
                (self.scene, self.t) = (self.scene + 1, 0);
            }
        }
        Ok(())
    }

    fn save(&mut self) -> Result<Vec<u8>, retro::CoreError> {
        if !self.saves {
            return Err(retro::CoreError("core couldn't save a state".into()));
        }
        Ok([self.scene, self.t].iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), retro::CoreError> {
        let v: Vec<i64> = state.chunks(8).map(|c| i64::from_le_bytes(c.try_into().unwrap())).collect();
        (self.scene, self.t) = (v[0], v[1]);
        Ok(())
    }

    fn with_frame<R>(&self, f: impl FnOnce(&retro::Frame) -> R) -> Option<R> {
        Some(f(&retro::Frame { width: 160, height: 144, pitch: 640, format: retro::PIXEL_XRGB8888, aspect: 0.0, data: &self.shown() }))
    }

    fn ram(&self) -> Option<&[u8]> {
        None
    }
}

fn pad(system: &str, saves: bool) -> Result<(pick::Picked, Vec<pick::Line>, pick::Session<Menus>), Error> {
    let system = disc::systems::get(system).expect("a system");
    let mut session = pick::Session::new(Menus::new(saves), 60.0, system, None, retro::Spill::new(std::env::temp_dir()));
    let (r, lines) = pick::pad(&mut session, 20 * 60, &[])?;
    Ok((r, lines, session))
}

#[test]
fn test_a_title_behind_a_menu_of_languages() {
    let (r, lines, mut session) = pad("gbc", true).expect("picked");
    let mut scenes = Vec::new();
    for t in r.takes.iter().filter(|t| t.kind == "title") {
        session.goto(lines.iter().find(|l| l.name == t.line).expect("its line"), t.frame).expect("gone to");
        scenes.push((session.core.scene, session.core.t >= 48));
    }
    assert!(scenes.contains(&(2, true)), "the title, faded in: {scenes:?}");
    assert!(scenes.iter().all(|s| s.1 || s.0 == 1 || s.0 == 3), "nothing half faded: {scenes:?}");
    assert!(scenes.len() <= takes::TITLES_SHOWN);
}

#[test]
fn test_a_game_that_never_saves_a_state_gives_no_takes() {
    // A DOS game whose samples wait for a state has none: the capture says it never ran.
    let (r, lines, _) = pad("dos", false).expect("nothing to pick");
    assert!(r.takes.is_empty() && lines.iter().all(|l| l.samples.is_empty()));
    let e = pad("gbc", false).err().expect("an error, no panic");
    assert!(e.to_string().contains("save a state"), "{e}");
}

#[test]
fn test_a_title_moving_all_over_still_doesnt_answer() {
    // No fixed logo for the logo rule to catch: only the poke tells it from play.
    let (r, _, snap) = walked(false, false, 40);
    assert_eq!(snap, None);
    assert!(!r.poked.is_empty() && r.poked.iter().all(|p| p["answers"] == false), "{:?}", r.poked);
}

/// A DOS game at its title, which any key quits: the core then stops and can't save a state.
struct Quits {
    over: bool,
    title: Vec<u8>,
}

impl Quits {
    fn new() -> Quits {
        let picture = |i: usize| ((i % 160 / 4 * 0x070B05) ^ (i / 160 / 4 * 0x110903)) as u32 & 0xFFFFFF;
        Quits { over: false, title: (0..160 * 100).flat_map(|i| picture(i).to_le_bytes()).collect() }
    }
}

impl pick::Machine for Quits {
    fn run(&mut self, _: u32, pressed: &std::collections::BTreeSet<String>) -> Result<(), retro::CoreError> {
        self.over |= !pressed.is_empty();
        Ok(())
    }

    fn save(&mut self) -> Result<Vec<u8>, retro::CoreError> {
        if self.over {
            Err(retro::CoreError("core couldn't save a state".into()))
        } else {
            Ok(vec![0])
        }
    }

    fn restore(&mut self, _: &[u8]) -> Result<(), retro::CoreError> {
        self.over = false;
        Ok(())
    }

    fn with_frame<R>(&self, f: impl FnOnce(&retro::Frame) -> R) -> Option<R> {
        static BLACK: [u8; 160 * 100 * 4] = [0; 160 * 100 * 4];
        let data = if self.over { &BLACK[..] } else { &self.title };
        Some(f(&retro::Frame { width: 160, height: 100, pitch: 640, format: retro::PIXEL_XRGB8888, aspect: 0.0, data }))
    }

    fn ram(&self) -> Option<&[u8]> {
        None
    }
}

#[test]
fn test_a_game_that_quits_while_play_is_looked_for_keeps_its_title() {
    let system = disc::systems::get("dos").expect("a system");
    let mut session = pick::Session::new(Quits::new(), 70.0, system, None, retro::Spill::new(std::env::temp_dir()));
    let (r, _, _) = pick::walked(&mut session, pick::Line::new("walk"), 20 * 70, None, &[], false, &[], None).expect("picked");
    let kinds: Vec<&str> = r.takes.iter().map(|t| t.kind).collect();
    assert_eq!(kinds, ["title"]);
    assert!(session.spent.get("search").is_some_and(|&n| n > 0), "play was looked for");
}

/// A pad game behind a title and a name entry: any letter typed moves the cursor on, Start jumps
/// to END and confirm there submits. Then play, where the pad moves a ship over a landscape.
#[derive(Default)]
struct Named {
    scene: i64,
    /// The cursor is on END.
    end: bool,
    typed: i64,
    x: i64,
    held: bool,
}

impl Named {
    fn shown(&self) -> Vec<u8> {
        let mut px = vec![0x101030u32; 160 * 144];
        let mut fill = |x: usize, y: usize, w: usize, h: usize, c: u32| (y..y + h).for_each(|y| px[y * 160 + x..y * 160 + x + w].fill(c));
        match self.scene {
            0 => (0..10).for_each(|k| fill(8 + 15 * k, 30 + 5 * (k % 3), 11, 60, [0xE0C040, 0x40C0E0, 0xC040C0][k % 3])),
            1 => {
                (0..24).for_each(|k| fill(12 + 18 * (k % 8), 30 + 24 * (k / 8), 9, 12, 0xC0C0C0));
                fill(120, 110, 30, 14, if self.end { 0xF04040 } else { 0x606060 });
                (0..self.typed.min(8) as usize).for_each(|k| fill(20 + 12 * k, 10, 8, 10, 0xF0F0F0));
            }
            _ => {
                (0..16).for_each(|k| fill(10 * k, 96 + 6 * (k % 4), 10, 48 - 6 * (k % 4), [0x208020, 0x30A030][k % 2]));
                (0..6).for_each(|k| fill(12 + 26 * k, 12 + 9 * (k % 3), 14, 8, 0xF0F0F0));
                fill(self.x.rem_euclid(144) as usize, 70, 16, 12, 0xE02020);
            }
        }
        px.iter().flat_map(|p| p.to_le_bytes()).collect()
    }
}

impl pick::Machine for Named {
    fn run(&mut self, frames: u32, pressed: &std::collections::BTreeSet<String>) -> Result<(), retro::CoreError> {
        for _ in 0..frames {
            let (start, confirm) = (pressed.contains("start"), pressed.contains("a"));
            let down = !self.held && (start || confirm);
            self.held = start || confirm;
            match self.scene {
                0 if down && start => self.scene = 1,
                1 if down && start => self.end = true,
                1 if down && confirm && self.end => (self.scene, self.x) = (2, 72),
                1 if down && confirm => self.typed += 1,
                2 => self.x += i64::from(pressed.contains("right")) - i64::from(pressed.contains("left")),
                _ => {}
            }
        }
        Ok(())
    }

    fn save(&mut self) -> Result<Vec<u8>, retro::CoreError> {
        let all = [self.scene, i64::from(self.end), self.typed, self.x, i64::from(self.held)];
        Ok(all.iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), retro::CoreError> {
        let v: Vec<i64> = state.chunks(8).map(|c| i64::from_le_bytes(c.try_into().unwrap())).collect();
        *self = Named { scene: v[0], end: v[1] != 0, typed: v[2], x: v[3], held: v[4] != 0 };
        Ok(())
    }

    fn with_frame<R>(&self, f: impl FnOnce(&retro::Frame) -> R) -> Option<R> {
        Some(f(&retro::Frame { width: 160, height: 144, pitch: 640, format: retro::PIXEL_XRGB8888, aspect: 0.0, data: &self.shown() }))
    }

    fn ram(&self) -> Option<&[u8]> {
        None
    }
}

#[test]
fn test_pressing_through_a_name_entry_finds_play() {
    let system = disc::systems::get("gba").expect("a system");
    let mut session = pick::Session::new(Named::default(), 60.0, system, None, retro::Spill::new(std::env::temp_dir()));
    let way = pick::way("mash").expect("a way");
    let (r, lines) = pick::advance(&mut session, way, 40 * 60, &[]).expect("picked");
    let snaps: Vec<&pick::Take> = r.takes.iter().filter(|t| t.kind == "snap").collect();
    assert!(!snaps.is_empty(), "no play found: {:?}", r.rejects.iter().map(|t| t.reason()).collect::<Vec<_>>());
    for t in snaps {
        let line = lines.iter().find(|l| l.name == t.line).expect("its line");
        assert!(line.name.starts_with(pick::SEARCHED), "{}", line.name);
        // Its presses alone, from power-on, reach it.
        let mut again = Named::default();
        for f in 1..=t.frame {
            pick::Machine::run(&mut again, 1, &line.pressed.get(&f).cloned().unwrap_or_default()).unwrap();
        }
        assert_eq!(again.scene, 2, "frame {} is not play", t.frame);
    }
}

/// Named as a Nintendo 64 draws it: B confirms, and every frame is dithered afresh, one step on
/// a lit pixel and up to 16 on a dark one, as the gamma dither does.
#[derive(Default)]
struct Dithered {
    game: Named,
    frame: u64,
}

impl pick::Machine for Dithered {
    fn run(&mut self, frames: u32, pressed: &std::collections::BTreeSet<String>) -> Result<(), retro::CoreError> {
        let pressed = pressed.iter().map(|b| if b == "b" { "a".into() } else { b.clone() }).collect();
        self.frame += u64::from(frames);
        self.game.run(frames, &pressed)
    }

    fn save(&mut self) -> Result<Vec<u8>, retro::CoreError> {
        let mut out = self.frame.to_le_bytes().to_vec();
        out.extend(self.game.save()?);
        Ok(out)
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), retro::CoreError> {
        self.frame = u64::from_le_bytes(state[..8].try_into().unwrap());
        self.game.restore(&state[8..])
    }

    fn with_frame<R>(&self, f: impl FnOnce(&retro::Frame) -> R) -> Option<R> {
        let mut data = self.game.shown();
        for (i, p) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let noise = (self.frame.wrapping_mul(0x9E37_79B9).wrapping_add(i as u64).wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as u8;
            let most = if p[..3].iter().all(|&c| c < 0x60) { 17 } else { 2 };
            p[..3].iter_mut().for_each(|c| *c = c.saturating_add(noise % most));
        }
        Some(f(&retro::Frame { width: 160, height: 144, pitch: 640, format: retro::PIXEL_XRGB8888, aspect: 0.0, data: &data }))
    }

    fn ram(&self) -> Option<&[u8]> {
        None
    }
}

/// The takes of play a way finds in Dithered on `system`, each with the game's scene there.
fn pressed_through(system: &'static disc::systems::System) -> Vec<i64> {
    let mut session = pick::Session::new(Dithered::default(), 60.0, system, None, retro::Spill::new(std::env::temp_dir()));
    let way = pick::way("mash").expect("a way");
    let (r, lines) = pick::advance(&mut session, way, 40 * 60, &[]).expect("picked");
    let scene = |t: &pick::Take| {
        let line = lines.iter().find(|l| l.name == t.line).expect("its line");
        let mut again = Dithered::default();
        for f in 1..=t.frame {
            pick::Machine::run(&mut again, 1, &line.pressed.get(&f).cloned().unwrap_or_default()).unwrap();
        }
        again.game.scene
    };
    r.takes.iter().filter(|t| t.kind == "snap").map(scene).collect()
}

#[test]
fn test_play_under_a_dither_drawn_afresh_every_frame() {
    let n64 = disc::systems::get("n64").expect("a system");
    let scenes = pressed_through(n64);
    assert!(!scenes.is_empty() && scenes.iter().all(|&s| s == 2), "{scenes:?}");
    // Read pixel for pixel, every sample is a cut and the same play gives nothing.
    let exact = Box::leak(Box::new(disc::systems::System { dithered: false, ..n64.clone() }));
    assert!(pressed_through(exact).is_empty());
}

/// Dolphin refuses a save state before some GameCube discs have booted, so a sample from
/// before the first one could never be made again ("no state on boot").
#[test]
fn a_core_that_refuses_its_first_states_gives_no_sample_before_one() {
    struct Booting(fakegame::Game, u32);
    impl pick::Machine for Booting {
        fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
            self.1 += frames;
            self.0.run(frames, pressed)
        }
        fn save(&mut self) -> Result<Vec<u8>, CoreError> {
            if self.1 < 100 {
                return Err(CoreError("not yet".into()));
            }
            self.0.save()
        }
        fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
            self.0.restore(state)
        }
        fn with_frame<R>(&self, f: impl FnOnce(&retro::Frame) -> R) -> Option<R> {
            self.0.with_frame(f)
        }
        fn ram(&self) -> Option<&[u8]> {
            None
        }
    }
    let system = disc::systems::get("gc").expect("a system");
    let core = Booting(fakegame::Game::new(true, false), 0);
    let mut session = pick::Session::new(core, 60.0, system, None, retro::Spill::new(std::env::temp_dir()));
    let mut line = pick::Line::new("boot");
    session.extend(&mut line, 300, None, None).expect("run");
    let first = line.samples.first().expect("samples").frame;
    session.goto(&line, first).expect("the first sample can be made again");
}

/// SameDuck can't save a state before its first frame.
struct Late(Game, bool);

impl pick::Machine for Late {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        self.1 = true;
        self.0.run(frames, pressed)
    }

    fn save(&mut self) -> Result<Vec<u8>, CoreError> {
        if !self.1 {
            return Err(CoreError("not yet".into()));
        }
        self.0.save()
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
        self.0.restore(state)
    }

    fn with_frame<R>(&self, f: impl FnOnce(&retro::Frame) -> R) -> Option<R> {
        self.0.with_frame(f)
    }

    fn ram(&self) -> Option<&[u8]> {
        None
    }
}

#[test]
fn a_line_powers_on_where_the_core_saves_no_state_before_its_first_frame() {
    let system = disc::systems::get("megaduck").expect("a system");
    let mut session = pick::Session::new(Late(Game::new(true, true), false), 60.0, system, None, retro::Spill::new(std::env::temp_dir()));
    let mut boot = pick::Line::new("boot");
    session.extend(&mut boot, 120, None, None).expect("boot");
    let mut line = pick::Line::new("script");
    session.power_on(Some(&boot), &mut line).expect("power on");
    session.extend(&mut line, 120, None, None).expect("script");
    let sigs = |l: &pick::Line| l.samples.iter().map(|s| (s.frame, s.sig.clone())).collect::<Vec<_>>();
    let (ran, again) = (sigs(&boot), sigs(&line));
    assert!(!ran.is_empty());
    assert_eq!(again[again.len() - ran.len()..], ran[..]);
}
