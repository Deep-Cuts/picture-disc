//! Amiga boot prompts and trainer menus answer the pad and aren't gameplay
//! (takes::COMPUTER_LETTERS). The numbers are those of captured takes; their frames stay out of
//! the repository.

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
