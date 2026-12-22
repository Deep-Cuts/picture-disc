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
        Ask { method: "GET", url, host: "audit.test", asked: false, body: "" }
    }

    let r = site.answer(&ask("/all?set=redo"));
    assert_eq!(r.status, 200);
    let html = String::from_utf8(r.body).unwrap();
    assert!(html.contains(&format!("frames/gb/{gb_sha}/")), "expected gb frame path in {html}");
    assert!(html.contains(&format!("frames/nes/{nes_a}/")), "expected nes frame path in {html}");
    assert!(html.contains("live-all-set-redo"));
    assert!(html.contains("Use as title"));
    assert!(html.contains("Move to gameplay"));
    assert!(html.contains("gameplay fallback"));
    assert!(!html.contains(&nes_b));
    let gb_pos = html.find(&gb_sha).unwrap();
    let nes_pos = html.find(&nes_a).unwrap();
    assert!(gb_pos < nes_pos, "set order must be preserved");

    assert_eq!(site.answer(&ask("/all/marks")).status, 200);
    let marks_json: Value = serde_json::from_slice(&site.answer(&ask("/all/marks")).body).unwrap();
    assert!(marks_json.get(format!("gb:{gb_sha}:title:{}", rep("8", 16))).is_some());
    assert_eq!(site.answer(&ask("/all/adult")).status, 200);
    assert_eq!(site.answer(&ask("/all/rotate")).status, 200);

    verdicts::write(
        &work.join("verdicts.tsv"),
        &[v("gb", &gb_sha, "title", &rep("8", 16), "best", "", ""), v("nes", &nes_b, "title", &rep("7", 16), "ok", "", "")],
    )
    .unwrap();
    disc::adult::toggle(&work, "gb", &gb_sha, true, DAY).unwrap();
    disc::adult::toggle(&work, "nes", &nes_b, true, DAY).unwrap();
    disc::rotate::set(&work, "gb", &gb_sha, 180, DAY).unwrap();
    disc::rotate::set(&work, "nes", &nes_b, 90, DAY).unwrap();

    let marks_set: Value = serde_json::from_slice(&site.answer(&ask("/all/marks?set=redo")).body).unwrap();
    assert_eq!(marks_set.as_object().unwrap().len(), 1);
    assert!(marks_set.get(format!("gb:{gb_sha}:title:{}", rep("8", 16))).is_some());
    let adult_set: Value = serde_json::from_slice(&site.answer(&ask("/all/adult?set=redo")).body).unwrap();
    assert_eq!(adult_set, json!([format!("gb:{gb_sha}")]));
    let rotate_set: Value = serde_json::from_slice(&site.answer(&ask("/all/rotate?set=redo")).body).unwrap();
    assert_eq!(rotate_set, json!({format!("gb:{gb_sha}"): 180}));
    assert_eq!(site.answer(&ask("/all/marks?set=missing")).status, 404);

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
    let ask = |url: &str| site.answer(&Ask { method: "GET", url, host: "audit.test", asked: false, body: "" });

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
    assert_eq!(page_data_nes()["dumps"].as_array().unwrap().len(), 2);

    // Add a new report.
    let sha_c = rep("12", 20);
    write_report(&work, "nes", &sha_c, "gamma.nes", vec![kept("title", 9, 1)]);
    assert_eq!(front_games(), (3, 0));
    assert_eq!(page_data_nes()["dumps"].as_array().unwrap().len(), 3);

    // Modify existing report (add a second take).
    write_report(&work, "nes", &sha_c, "gamma.nes", vec![kept("title", 9, 1), kept("snap", 8, 1)]);
    let d = page_data_nes();
    let gamma = d["dumps"].as_array().unwrap().iter().find(|x| x["sha1"] == sha_c).unwrap();
    assert_eq!(gamma["takes"].as_array().unwrap().len(), 2);

    // Delete report.
    std::fs::remove_file(work.join("takes/nes").join(&sha_c[..2]).join(format!("{sha_c}.json"))).unwrap();
    assert_eq!(front_games(), (2, 0));
    assert_eq!(page_data_nes()["dumps"].as_array().unwrap().len(), 2);

    // External verdicts.tsv and suggestions.tsv updates are observed immediately.
    verdicts::write(&work.join("verdicts.tsv"), &[v("nes", &nes_b, "title", "*", "none", "", "")]).unwrap();
    verdicts::write(&work.join("suggestions.tsv"), &[v("nes", &nes_a, "title", &rep("1", 16), "best", "", "")]).unwrap();
    assert_eq!(front_games(), (2, 1));
    let marks: Value = serde_json::from_slice(&ask("/nes/marks").body).unwrap();
    assert!(marks.get(format!("nes:{nes_b}:title:*")).is_some());
    let nes = page_data_nes();
    assert!(nes["suggest"].get(format!("nes:{nes_a}:title:{}", rep("1", 16))).is_some());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn query_filtered_marks_adult_and_rotate() {
    let work = tmp("filtered-api");
    let nes_a = rep("ab", 20);
    let nes_b = rep("cd", 20);
    write_report(&work, "nes", &nes_a, "zeta.nes", vec![kept("title", 1, 1)]);
    write_report(&work, "nes", &nes_b, "alpha.nes", vec![kept("title", 7, 1)]);
    let review_dir = work.join("review");
    std::fs::create_dir_all(&review_dir).unwrap();
    std::fs::write(review_dir.join("sample1.txt"), format!("{nes_a}\n")).unwrap();
    verdicts::write(
        &work.join("verdicts.tsv"),
        &[v("nes", &nes_a, "title", "*", "none", "", ""), v("nes", &nes_b, "title", "*", "none", "", "")],
    )
    .unwrap();
    disc::adult::toggle(&work, "nes", &nes_a, true, DAY).unwrap();
    disc::adult::toggle(&work, "nes", &nes_b, true, DAY).unwrap();
    disc::rotate::set(&work, "nes", &nes_a, 90, DAY).unwrap();
    disc::rotate::set(&work, "nes", &nes_b, 270, DAY).unwrap();

    let site = Site::new(&work, "nes", &["audit.test".into()], false);
    let ask = |url: &str| site.answer(&Ask { method: "GET", url, host: "audit.test", asked: false, body: "" });
    let get_json = |url: &str| -> Value {
        let r = ask(url);
        assert_eq!(r.status, 200, "{url}");
        serde_json::from_slice(&r.body).unwrap()
    };

    assert_eq!(get_json("/nes/marks").as_object().unwrap().len(), 2);
    let m_set = get_json("/nes/marks?set=sample1");
    assert_eq!(m_set.as_object().unwrap().len(), 1);
    assert!(m_set.get(format!("nes:{nes_a}:title:*")).is_some());
    let m_only = get_json(&format!("/nes/marks?only={nes_b}"));
    assert_eq!(m_only.as_object().unwrap().len(), 1);
    assert!(m_only.get(format!("nes:{nes_b}:title:*")).is_some());
    assert_eq!(ask("/nes/marks?set=missing").status, 404);
    assert_eq!(ask("/nes/marks?only=nope").status, 400);

    assert_eq!(get_json("/nes/adult?set=sample1"), json!([format!("nes:{nes_a}")]));
    assert_eq!(get_json("/nes/rotate?set=sample1"), json!({format!("nes:{nes_a}"): 90}));
    assert_eq!(get_json(&format!("/nes/adult?only={nes_b}")), json!([format!("nes:{nes_b}")]));
    assert_eq!(get_json(&format!("/nes/rotate?only={nes_b}")), json!({format!("nes:{nes_b}"): 270}));
    let _ = std::fs::remove_dir_all(&work);
}
