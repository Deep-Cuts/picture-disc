//! Looking past a walk on DOS (explore.rs): what is pressed and clicked on a screen, and when DOS
//! itself is back.
//!
//! A DOS game is played with the arrow keys and Ctrl, Alt or Space, and started from a menu by
//! Return, a digit, a letter or the mouse. The arrows tell play from a menu as a joystick does
//! elsewhere (explore::at_play).

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::explore::Ways;

/// A frame of DOS is dear, about 4 ms with its game: a search stops after some six minutes of
/// the machine's time, and soon after its first find.
pub(super) static WAYS: Ways = Ways { moves: &MOVES, pages: &PAGES, budget: 25_000, more: 4_000, fires: &["k:ctrl+k:space"] };

/// What is pressed on a screen after what its words ask for, in turn. A click is the pointer sent
/// to the top left corner, then to its place (a driver counts 640 across, and 400 down at 200
/// lines), then the button: the middle, then where menus have their first buttons.
const MOVES: [(&str, u64); 24] = [
    ("k:return", 6),
    ("k:space", 6),
    ("k:escape", 6),
    ("m:x-100+m:y-100,m:x40+m:y25,m:click", 8),
    ("k:1", 6),
    ("k:y", 6),
    ("k:down,k:return", 6),
    ("m:x-100+m:y-100,m:x40+m:y18,m:click", 8),
    ("k:n", 6),
    ("k:ctrl", 12),
    ("k:p", 6),
    ("k:s", 6),
    ("m:x-100+m:y-100,m:x40+m:y32,m:click", 8),
    ("", 150),
    ("k:f1", 6),
    ("k:b", 6),
    ("k:a,k:return", 6),
    ("k:alt", 12),
    ("m:x-100+m:y-100,m:x40+m:y42,m:click", 8),
    ("m:x-100+m:y-100,m:x18+m:y25,m:click", 8),
    ("m:x-100+m:y-100,m:x62+m:y25,m:click", 8),
    ("k:up,k:return", 6),
    ("k:right,k:return", 6),
    ("", 900),
];

/// ... and first on a page of words: a story or a notice.
const PAGES: [(&str, u64); 4] = [("k:return", 6), ("k:space", 6), ("k:escape", 6), ("k:1", 6)];

/// DOS's prompt with nothing after it.
static PROMPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^[A-Z]:\\[^>]*>[\s_]*$").expect("a pattern"));

/// Whether a screen's text ends at DOS's prompt: the game is over, or never started.
pub(super) fn at_prompt(text: &str) -> bool {
    let last = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("");
    PROMPT.is_match(last).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dos_is_back() {
        assert!(at_prompt("Thanks for playing!\n\nC:\\>") && at_prompt("C:\\GAMES\\KEEN> _"));
        assert!(!at_prompt("C:\\>GAME\nLoading") && !at_prompt("Press any key") && !at_prompt(""));
    }

    #[test]
    fn test_moves_hold_what_there_is() {
        for (m, hold) in MOVES.iter().chain(&PAGES) {
            assert!(*hold > 0);
            for b in m.split([',', '+']).filter(|b| !b.is_empty()) {
                assert!(retro::control(b).is_some(), "{b}");
            }
        }
    }
}
