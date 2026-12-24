//! Multi-system review sets (`review/<set>.txt` served at `/all?set=<set>`) and board counts.

use std::path::PathBuf;

use serde_json::{json, Value};

use disc::review::{Ask, Site};
use disc::verdicts::{self, Verdict};

const DAY: &str = "2026-12-15";

fn rep(c: &str, n: usize) -> String {
    c.repeat(n)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pd-review-sets-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn v(system: &str, sha1: &str, kind: &str, take: &str, verdict: &str, reason: &str, r: &str) -> Verdict {
    Verdict {
        system: system.into(),
        sha1: sha1.into(),
        kind: kind.into(),
        take: take.into(),
        verdict: verdict.into(),
        reason: reason.into(),
        r#ref: r.into(),
        day: DAY.into(),
    }
}

fn kept(kind: &str, n: u32, rank: u32) -> Value {
    let facts = json!({
        "bg": 0.5,
        "detail": 0.3,
        "colours": 8,
        "diff": 0.05,
        "fade": false,
        "moves": 0.8,
        "steady": false,
        "fallback": false,
        "apart": 0.6,
        "logo": 0.1
    });
    json!({
        "kind": kind,
        "frame": 60 * n,
        "line": "played",
        "take": rep(&n.to_string(), 16),
        "facts": facts,
        "rank": rank,
        "score": 1.0 - f64::from(rank) / 10.0
    })
}

fn write_report(work: &std::path::Path, system: &str, sha1: &str, name: &str, kept: Vec<Value>) {
    let r = json!({
        "ok": true,
        "system": system,
        "sha1": sha1,
        "name": name,
        "av": {"width": 256, "height": 240, "fps": 60.0},
        "takes": kept,
        "rejects": []
    });
    let path = work.join("takes").join(system).join(&sha1[..2]).join(format!("{sha1}.json"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, r.to_string()).unwrap();
}

#[test]
fn test_multi_system_review_set_and_board() {
    let work = tmp("allset");
    let nes_a = rep("ab", 20);
    let nes_b = rep("cd", 20);
    let gb_sha = rep("ef", 20);
    write_report(&work, "nes", &nes_a, "zeta.nes", vec![kept("title", 1, 1), kept("snap", 2, 1), kept("snap", 3, 2)]);
    write_report(&work, "nes", &nes_b, "alpha.nes", vec![kept("title", 7, 1)]);
    write_report(&work, "gb", &gb_sha, "beta.gb", vec![kept("title", 8, 1)]);

    std::fs::create_dir_all(work.join("review")).unwrap();
    std::fs::write(work.join("review/redo.txt"), format!("# mixed systems\ngb\t{gb_sha}\nnes\t{nes_a}\n")).unwrap();
    verdicts::write(&work.join("verdicts.tsv"), &[v("gb", &gb_sha, "title", &rep("8", 16), "best", "", "")]).unwrap();

    let site = Site::new(&work, "nes", &["audit.test".into()], false);
    fn ask(url: &str) -> Ask<'_> {
        Ask { method: "GET", url, host: "audit.test" }
    }

    let r = site.answer(&ask("/all?set=redo&list=pending"));
    assert_eq!(r.status, 200);
    let page = disc::sheet::page_data(&String::from_utf8(r.body).unwrap()).unwrap();
    let keys: Vec<(&str, &str)> =
        page["games"].as_array().unwrap().iter().map(|g| (g["s"].as_str().unwrap(), g["h"].as_str().unwrap())).collect();
    assert_eq!(keys, [("gb", gb_sha.as_str()), ("nes", nes_a.as_str())], "set order must be preserved");
    assert_eq!((page["title"].clone(), page["list"].clone()), (json!("redo"), json!("pending")));
    // The gb game is marked with a title and no gameplay: pending. The nes one has no marks.
    assert_eq!((page["games"][0]["st"].clone(), page["games"][0]["ng"].clone()), (json!("pending"), json!(true)));
    assert_eq!(page["games"][1]["st"], "unchecked");
    for url in ["/all/marks", "/all/adult", "/all/rotate"] {
        assert_eq!(site.answer(&ask(url)).status, 404, "{url}");
    }
    assert_eq!(site.answer(&ask("/all?set=missing")).status, 404);

    verdicts::write(
        &work.join("verdicts.tsv"),
        &[v("gb", &gb_sha, "title", &rep("8", 16), "best", "", ""), v("nes", &nes_b, "title", &rep("7", 16), "ok", "", "")],
    )
    .unwrap();

    let board_file = work.join("board.toml");
    std::fs::write(&board_file, "[[system]]\nname = \"Redo\"\nid = \"all\"\nset = \"redo\"\nstage = \"ready\"\n").unwrap();
    let marks = disc::board::marks(&work).unwrap();
    let counts = disc::board::Counts::default();
    let page = disc::board::page(&board_file, &work, false, &marks, &counts).unwrap();
    assert!(page.contains(r#""games":2"#), "expected 2 games in board page: {page}");
    assert!(page.contains(r#""reviewed":1"#), "expected 1 reviewed in board page: {page}");
    assert!(page.contains(r#""left":1"#), "expected 1 left in board page: {page}");

    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn cache_invalidates_on_report_and_external_tsv_changes() {
    let work = tmp("cache-inv");
    let nes_a = rep("ab", 20);
    let nes_b = rep("cd", 20);
    write_report(&work, "nes", &nes_a, "zeta.nes", vec![kept("title", 1, 1)]);
    write_report(&work, "nes", &nes_b, "alpha.nes", vec![kept("title", 7, 1)]);

    let file = work.join("board.toml");
    std::fs::write(&file, "[[system]]\nname = \"NES\"\nid = \"nes\"\nstage = \"ready\"\n").unwrap();
    let site = Site::new(&work, "nes", &["audit.test".into()], false).with_board(Some(file));
    let ask = |url: &str| site.answer(&Ask { method: "GET", url, host: "audit.test" });

    let front_games = || {
        let r = ask("/");
        assert_eq!(r.status, 200);
        let systems = disc::sheet::page_data(&String::from_utf8(r.body).unwrap()).unwrap()["systems"].clone();
        (systems[0]["count"]["games"].as_u64().unwrap(), systems[0]["count"]["reviewed"].as_u64().unwrap())
    };
    let page_data_nes = || {
        let r = ask("/nes");
        assert_eq!(r.status, 200);
        disc::sheet::page_data(&String::from_utf8(r.body).unwrap()).unwrap()
    };

    assert_eq!(front_games(), (2, 0));
    assert_eq!(page_data_nes()["games"].as_array().unwrap().len(), 2);

    // Add a new report.
    let sha_c = rep("12", 20);
    write_report(&work, "nes", &sha_c, "gamma.nes", vec![kept("title", 9, 1)]);
    assert_eq!(front_games(), (3, 0));
    assert_eq!(page_data_nes()["games"].as_array().unwrap().len(), 3);

    // Modify existing report (add a second take).
    write_report(&work, "nes", &sha_c, "gamma.nes", vec![kept("title", 9, 1), kept("snap", 8, 1)]);
    let d = page_data_nes();
    let gamma = d["games"].as_array().unwrap().iter().find(|x| x["h"] == sha_c).unwrap();
    assert_eq!((gamma["t"].as_array().unwrap().len(), gamma["p"].as_array().unwrap().len()), (1, 1));

    // Delete report.
    std::fs::remove_file(work.join("takes/nes").join(&sha_c[..2]).join(format!("{sha_c}.json"))).unwrap();
    assert_eq!(front_games(), (2, 0));
    assert_eq!(page_data_nes()["games"].as_array().unwrap().len(), 2);

    // External verdicts.tsv and suggestions.tsv updates are observed immediately.
    verdicts::write(&work.join("verdicts.tsv"), &[v("nes", &nes_b, "title", "*", "none", "", "")]).unwrap();
    verdicts::write(&work.join("suggestions.tsv"), &[v("nes", &nes_a, "title", &rep("1", 16), "best", "", "")]).unwrap();
    assert_eq!(front_games(), (2, 1));
    let nes = page_data_nes();
    let game = |sha: &str| nes["games"].as_array().unwrap().iter().find(|x| x["h"] == sha).unwrap().clone();
    assert_eq!((game(&nes_b)["t"].clone(), game(&nes_b)["st"].clone()), (json!([]), json!("pending")));
    // A game nobody marked shows the agent's suggestions and stays unchecked.
    assert_eq!((game(&nes_a)["t"].clone(), game(&nes_a)["st"].clone()), (json!([rep("1", 16)]), json!("unchecked")));
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn set_and_only_galleries_carry_adult_and_rotation() {
    let work = tmp("filtered-api");
    let nes_a = rep("ab", 20);
    let nes_b = rep("cd", 20);
    write_report(&work, "nes", &nes_a, "zeta.nes", vec![kept("title", 1, 1)]);
    write_report(&work, "nes", &nes_b, "alpha.nes", vec![kept("title", 7, 1)]);
    let review_dir = work.join("review");
    std::fs::create_dir_all(&review_dir).unwrap();
    std::fs::write(review_dir.join("sample1.txt"), format!("{nes_a}\n")).unwrap();
    disc::adult::toggle(&work, "nes", &nes_a, true, DAY).unwrap();
    disc::rotate::set(&work, "nes", &nes_a, 90, DAY).unwrap();
    disc::rotate::set(&work, "nes", &nes_b, 270, DAY).unwrap();

    let site = Site::new(&work, "nes", &["audit.test".into()], false);
    let games = |url: &str| -> Vec<Value> {
        let r = site.answer(&Ask { method: "GET", url, host: "audit.test" });
        assert_eq!(r.status, 200, "{url}");
        disc::sheet::page_data(&String::from_utf8(r.body).unwrap()).unwrap()["games"].as_array().unwrap().clone()
    };
    let set = games("/nes?set=sample1");
    assert_eq!((set.len(), set[0]["a"].clone(), set[0]["r"].clone()), (1, json!(true), json!(90)));
    let only = games(&format!("/nes?only={nes_b}"));
    assert_eq!((only.len(), only[0]["a"].clone(), only[0]["r"].clone()), (1, json!(false), json!(270)));
    let _ = std::fs::remove_dir_all(&work);
}
