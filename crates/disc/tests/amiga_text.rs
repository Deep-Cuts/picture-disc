//! Amiga boot prompts and trainer menus answer the pad and aren't gameplay
//! (takes::COMPUTER_LETTERS). The numbers are those of captured takes; their frames stay out of
//! the repository.

use disc::suggest::{self, Options};
use disc::takes;
use serde_json::json;

fn snap_is_text(computer: bool, (glyphs, filled, letters, lines): (u64, u64, u64, u64)) -> bool {
    let facts = json!({"computer": computer, "answers": true, "glyphs": glyphs, "filled": filled, "letters": letters, "lines": lines});
    takes::is_text(&facts, "snap")
}

#[test]
fn test_a_prompt_that_answers_is_text_and_tile_play_is_not() {
    // An AmigaDOS prompt, a text screen of a trainer's credits.
    assert!(snap_is_text(true, (283, 307, 26, 3)));
    assert!(snap_is_text(true, (279, 305, 29, 4)));
    // A cave's platforms, a maze with a score panel's words, a line drawing game.
    assert!(!snap_is_text(true, (867, 1259, 0, 0)));
    assert!(!snap_is_text(true, (1136, 1430, 31, 7)));
    assert!(!snap_is_text(true, (276, 478, 6, 2)));
    // Elsewhere a board of tiles with a line of score keeps its wider margin.
    assert!(!snap_is_text(false, (283, 307, 26, 3)));
}

/// A report of one dump: a title and a frame of play that is a page of words and answered.
fn suggested(sha1: &str) -> String {
    let dir = std::env::temp_dir().join(format!("disc-amiga-text-{}-{sha1}", std::process::id()));
    let reports = dir.join("takes/amiga").join(&sha1[..2]);
    std::fs::create_dir_all(&reports).unwrap();
    let facts = json!({"answers": true, "glyphs": 250, "filled": 312, "letters": 37, "lines": 9, "bg": 0.8, "detail": 0.1, "colours": 2});
    let report = json!({"ok": true, "takes": [{"kind": "title", "take": "fedcba9876543210", "rank": 0, "facts": {}}, {"kind": "snap", "take": "0123456789abcdef", "rank": 0, "facts": facts}]});
    std::fs::write(reports.join(format!("{sha1}.json")), report.to_string()).unwrap();
    let out = dir.join("suggestions.tsv");
    let opts = Options {
        work: dir.clone(),
        system: "amiga".into(),
        only: Default::default(),
        out: out.clone(),
        merge: false,
        want: 4,
        raw: false,
        day: "2026-12-29".into(),
    };
    assert_eq!(suggest::suggest(&opts, &mut Vec::new()), 0);
    let text = std::fs::read_to_string(&out).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    text
}

#[test]
fn test_a_text_adventure_keeps_its_pages_and_a_trainer_menu_does_not() {
    // Zork 1, and a dump that isn't a parser game showing the same numbers.
    assert!(suggested("10bc41e69c05555eaa8f4a23bf92734ce50cced0").contains("\tsnap\t0123456789abcdef\tbest"));
    assert!(suggested("0000000000000000000000000000000000000000").contains("\tsnap\t*\tnone"));
}
