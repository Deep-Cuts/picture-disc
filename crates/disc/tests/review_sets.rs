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
