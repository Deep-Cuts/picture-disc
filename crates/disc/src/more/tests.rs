use super::*;

fn mk_take(kind: &str, line: &str, frame: u64, take: &str, rank: u64) -> Value {
    json!({"kind": kind, "line": line, "frame": frame, "take": take, "rank": rank})
}

fn mk_verdict(sha1: &str, kind: &str, take: &str, verdict: &str, r#ref: &str) -> Verdict {
    Verdict {
        system: "c64".into(),
        sha1: sha1.into(),
        kind: kind.into(),
        take: take.into(),
        verdict: verdict.into(),
        reason: String::new(),
        r#ref: r#ref.into(),
        day: "2026-12-20".into(),
    }
}

#[test]
fn a_dos_seed_keeps_what_it_started() {
    let report = json!({"options": {}, "inputs": [], "start": {"how": "script", "path": "LOST.EXE", "args": ""}});
    let formula = json!({"options": {}, "inputs": [], "start": "LOST.EXE"});
    for recipe in [report, formula] {
        assert_eq!(find_script(&recipe).expect("a script").start.as_deref(), Some("LOST.EXE"));
    }
}

#[test]
fn test_merge_report_preserves_existing_and_take_recipe_works() {
    let report = json!({
        "ok": true,
        "system": "c64",
        "recipe": {"runner": 1, "inputs": [[10, "k:space", 6]]},
        "lines": {"searched1": [[10, "k:space", 6], [200, "b", 10]]},
        "takes": [mk_take("title", "walk", 100, "title111", 1), mk_take("snap", "walk", 300, "snap1111", 1)],
        "rejects": [mk_take("snap", "walk", 200, "rej11111", 0)],
        "frames": [{"kind": "snap", "take": "snap1111", "frame": 300, "line": "walk", "rank": 1}],
    });
    let new_takes = vec![
        mk_take("snap", "walk", 300, "snap1111", 1), // duplicate existing
        mk_take("snap", "walk", 200, "rej11111", 2), // duplicate reject
        mk_take("snap", "more1", 900, "new11111", 3),
        mk_take("snap", "more2", 1200, "new22222", 4),
    ];
    let new_frames = vec![
        json!({"kind": "snap", "take": "snap1111", "frame": 300, "line": "walk", "rank": 1}),
        json!({"kind": "snap", "take": "new11111", "frame": 900, "line": "more1", "rank": 3}),
        json!({"kind": "snap", "take": "new22222", "frame": 1200, "line": "more2", "rank": 4}),
    ];
    let mut new_lines = Map::new();
    let p1 = json!([[10, "k:space", 6], [301, "right", 75]]);
    let p2 = json!([[10, "k:space", 6], [301, "left", 125]]);
    new_lines.insert("more1".into(), p1.clone());
    new_lines.insert("more2".into(), p2.clone());
    new_lines.insert("unused".into(), json!([[1, "a", 1]]));

    let merged = merge_report(&report, &new_takes, &new_frames, &new_lines);
    assert_eq!(merged["takes"].as_array().unwrap().len(), 4);
    assert_eq!(merged["rejects"].as_array().unwrap().len(), 1);
    assert_eq!(merged["frames"].as_array().unwrap().len(), 3);
    assert_eq!(merged["takes"][2]["take"], "new11111");
    assert_eq!(merged["takes"][2]["rank"], 2);
    assert_eq!(merged["takes"][3]["take"], "new22222");
    assert_eq!(merged["takes"][3]["rank"], 3);
    assert_eq!(merged["frames"][1]["rank"], 2);
    assert_eq!(merged["frames"][2]["rank"], 3);
    assert!(merged["lines"].get("searched1").is_some());
    assert!(merged["lines"].get("unused").is_none());

    let r1 = run::take_recipe(&merged, &merged["takes"][2]).expect("more1 recipe");
    let r2 = run::take_recipe(&merged, &merged["takes"][3]).expect("more2 recipe");
    assert_eq!(r1["inputs"], p1);
    assert_eq!(r2["inputs"], p2);
}

#[test]
fn test_merge_suggestions_appends_ranks_and_passes_check() {
    let sha1 = "a".repeat(40);
    let old = vec![
        mk_verdict(&sha1, "title", "t1", "best", ""),
        mk_verdict(&sha1, "snap", "s1", "best", ""),
        mk_verdict(&sha1, "snap", "s2", "bad", ""),
    ];
    let added = vec!["s1".to_string(), "n1".to_string(), "n2".to_string(), "n3".to_string(), "n4".to_string()];
    let out = merge_suggestions(&old, "c64", &sha1, &added, 4, "2026-12-20");
    assert!(verdicts::check(&out, Some("c64")).is_empty());
    assert_eq!(out.len(), 6); // title + s1 + s2(bad) + n1(@2) + n2(@3) + n3(@4); n4 capped out
    assert_eq!(out[3].take, "n1");
    assert_eq!(out[3].r#ref, "@2");
    assert_eq!(out[4].take, "n2");
    assert_eq!(out[4].r#ref, "@3");
    assert_eq!(out[5].take, "n3");
    assert_eq!(out[5].r#ref, "@4");
}

#[test]
fn test_merge_suggestions_batch_handles_multiple_dumps() {
    let a = "a".repeat(40);
    let b = "b".repeat(40);
    let old = vec![
        mk_verdict(&a, "snap", "a1", "best", ""),
        mk_verdict(&a, "snap", "a2", "ok", "@2"),
        mk_verdict(&b, "snap", "b1", "best", ""),
        mk_verdict(&b, "snap", "b2", "bad", ""),
    ];
    let added = vec![
        (a.clone(), vec!["a2".into(), "a3".into(), "a4".into(), "a5".into()]),
        (b.clone(), vec!["b2".into(), "b3".into(), "b4".into()]),
    ];
    let out = merge_suggestions_batch(&old, "c64", &added, 4, "2026-12-20");
    assert!(verdicts::check(&out, Some("c64")).is_empty());
    let a_new: Vec<(&str, &str)> =
        out.iter().filter(|v| v.sha1 == a && v.verdict == "ok").map(|v| (v.take.as_str(), v.r#ref.as_str())).collect();
    let b_new: Vec<(&str, &str)> =
        out.iter().filter(|v| v.sha1 == b && v.verdict == "ok").map(|v| (v.take.as_str(), v.r#ref.as_str())).collect();
    assert_eq!(a_new, vec![("a2", "@2"), ("a3", "@3"), ("a4", "@4")]);
    assert_eq!(b_new, vec![("b3", "@2"), ("b4", "@3")]);
}

#[test]
fn test_pick_farthest_first_respects_gap_and_floor() {
    // Make a 10-cell foreground band (colour 1) on a 10-cell background (colour 0) and vary
    // subsets within it so `apart` measures foreground change directly.
    let mut ref_sig = vec![0u32; 10];
    ref_sig.extend([1u32; 10]);
    let make = |flipped: &[usize]| -> Vec<u32> {
        let mut s = ref_sig.clone();
        for &i in flipped {
            s[10 + i] = 2;
        }
        s
    };
    let items = vec![
        ("more1".into(), 100, make(&[0])),          // too close to existing ("more1", 0)
        ("more1".into(), 400, make(&[0])),          // apart = 0.10
        ("more1".into(), 600, make(&[0, 1, 2, 3])), // apart = 0.40 (farthest)
        ("more1".into(), 700, make(&[4, 5, 6])),    // too close to picked 600 (gap 300)
        ("more1".into(), 1000, make(&[4, 5])),      // apart from ref & picked >= 0.20
        ("more2".into(), 1000, make(&[])),          // apart = 0.00 (below floor 0.05)
    ];
    let got = pick_farthest_first(&items, &[ref_sig.clone()], &[("more1".into(), 0)], 3, 0.05, 300);
    // 600 (0.40) first, then 1000 (0.20 from ref, 0.60 from 600); 400 is too close to 600 (gap 300).
    assert_eq!(got, vec![2, 4]);
    // On a separate line, 400 is allowed too (apart = 0.10 from ref, 0.30 from 600).
    let items2 = vec![
        ("more2".into(), 100, make(&[0])),
        ("more1".into(), 600, make(&[0, 1, 2, 3])),
        ("more1".into(), 700, make(&[4, 5, 6])),
        ("more1".into(), 1000, make(&[4, 5])),
        ("more2".into(), 1000, make(&[])),
    ];
    let got2 = pick_farthest_first(&items2, &[ref_sig], &[("more1".into(), 0)], 3, 0.05, 300);
    assert_eq!(got2, vec![1, 3, 0]);
}

#[test]
fn test_is_end_screen_text_matches_markers() {
    assert!(is_end_screen_text("  GAME OVER  "));
    assert!(is_end_screen_text("Top High Scores"));
    assert!(is_end_screen_text("Please enter your name:"));
    assert!(is_end_screen_text("Press fire to begin"));
    assert!(is_end_screen_text("Quieres otra partida S/N"));
    assert!(is_end_screen_text("Un'altra partita? (s/n)"));
    assert!(is_end_screen_text("Another game?"));
    assert!(is_end_screen_text("Noch einmal?"));
    assert!(is_end_screen_text("Please wait..."));
    assert!(is_end_screen_text("Para la cinta"));
    assert!(is_end_screen_text("Stop your cassette"));
    assert!(is_end_screen_text("Stop the tape"));
    assert!(is_end_screen_text("Stop tape"));
    assert!(!is_end_screen_text("SCORE 00450  LIVES 3  STAGE 1"));
}

#[test]
fn a_new_take_is_made_again_with_the_seeds_options() {
    let report = json!({"recipe": {"core": "bluemsx", "options": {"bluemsx_msxtype": "MSX"}, "inputs": []}});
    let seed = json!({"options": {"bluemsx_msxtype": "MSX2"}, "inputs": [[10, "a", 6]]});
    let lines = json!({"more1": [[10, "a", 6], [300, "left", 40]]});
    let mut takes = json!([mk_take("snap", "more1", 900, "new11111", 1)]);
    own_recipes(&mut takes, lines.as_object().unwrap(), &report, &seed);
    let recipe = run::take_recipe(&report, &takes[0]).expect("a recipe");
    assert_eq!(recipe["options"], seed["options"]);
    assert_eq!(recipe["core"], "bluemsx");
    assert_eq!(recipe["inputs"], lines["more1"]);
}
