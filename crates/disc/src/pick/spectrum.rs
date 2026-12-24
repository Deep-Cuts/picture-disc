//! The Spectrum's part in looking past a walk (explore.rs, docs/zx.md "Looking past the walk").
//!
//! Most of its games are read differently from the C64's. BASIC's INPUT waits with a cursor that
//! flashes, so a question is told from a menu by the picture, and is answered with a line and ENTER.
//! An adventure draws its own letters as often as not, so it is told by what typing does, not by its
//! words: each letter typed shows next to the one before it, and the line gets an answer. A tape
//! loads under a striped border. And a game in BASIC moves a step every few frames.

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::explore::{self, At, Quest, Seen, Ways};
use super::search::{Picture, WATCH};
use super::*;
use crate::walk::{self, Move};

/// Frames between the two looks at a flashing cell.
const FLASH: u64 = 16;
/// A screen is a page of words with this share of what it shows in words, on this many rows.
const WORDY: f64 = 0.5;
const ROWS: usize = 3;
/// The machine's own lines stand on a screen with at most this many characters.
const FEW: usize = 60;
/// Samples after the border's last change that a tape still loads.
const RESTS: usize = 3;
/// Lines of a program on a screen that shows it and not a game.
const PROGRAM_LINES: usize = 3;
/// The first of the rows BASIC's prompt stands on, and the letters of PRINT.
const FOOT: usize = 20;
const COMMAND: usize = 5;
/// Letters a page that talks back shows, and the cells its answer to a line changes, at least.
const LETTERS: usize = 60;
const TOLD: usize = 12;

pub(super) static WAYS: Ways = Ways { moves: &MOVES, pages: &PAGES, budget: 200_000, more: 20_000, fires: &FIRES };

/// The fire of each of its hands (systems.rs).
const FIRES: [&str; 13] = {
    let s = "k:space";
    ["a", "k:0", "k:0", "k:5", s, s, s, s, s, s, s, s, s]
};

/// What is pressed on a menu or a picture. What a key chose stays chosen, so the digits and letters
/// one after another set a menu up and start it.
const MOVES: [(&str, u64); 28] = [
    ("a", 20),
    ("k:space", 10),
    ("k:return", 10),
    ("k:1", 10),
    ("k:0", 10),
    ("k:s", 10),
    ("k:5", 10),
    ("k:2", 10),
    ("k:4", 10),
    ("k:6", 10),
    ("k:3", 10),
    ("k:p", 10),
    ("", 150),
    ("k:o,k:p,k:q,k:a,k:space,k:m,k:return", 10),
    ("k:k", 10),
    ("k:n", 10),
    ("k:y", 10),
    ("k:7", 10),
    ("down,a", 10),
    ("k:6,k:return", 10),
    ("k:j,k:g,k:c", 10),
    ("down,k:return", 10),
    ("k:8,k:9", 10),
    ("up,a", 10),
    ("k:b,k:d,k:e,k:f,k:h,k:i,k:l", 10),
    ("k:r,k:t,k:u,k:v,k:w,k:x,k:z", 10),
    ("k:a,k:return", 10),
    ("", 1500),
];
const PAGES: [(&str, u64); 3] = [("k:space", 10), ("k:return", 10), ("a", 20)];

/// What a question is answered with when its words say nothing.
const ANSWERS: [&str; 12] = ["1", "n", "2", "y", "5", "a", "10", "al", "", "3", "50", "0"];

/// Caps Shift and 1, EDIT, which empties the line an INPUT has.
const EDIT: &str = "k:shift+k:1";
/// Times the questions asked on one screen are tried from the start again.
const QUESTIONS: usize = 12;

/// Frames of the first look at whether any key does anything: BASIC is slow to look.
const STIR: u64 = 50;

/// Places the walk's line gives at most, the moments of each looked at besides, and the frames
/// after a screen came up that its first is taken.
const SEEDS: usize = 24;
const MOMENTS: usize = 4;
const SOON: u64 = 25;
/// Frames a screen that moves is given before it is looked at: some games are over in two seconds.
const MOVES_ON: u64 = 90;

/// A screen is asked what moves it on every turn of this many.
const LOOKS: usize = 4;

/// Hands that do the same on a screen any key moves on.
const ANY: usize = 5;
/// Share of the looks at a title that find it played, for it to be play.
const STAYS: f64 = 0.5;
/// Seconds a title comes up in that says nothing.
const OPENS: u64 = 5;
/// Frames of a line looked at for a plain take.
const PLAIN: usize = 6;
/// Frames a page is watched before it is typed at.
const ALONE: u64 = 40;
/// Cells a picture takes up at least, and the screens after the title it is.
const DRAWN: usize = 40;
const WAY_IN: usize = 1;
/// A picture counts for more by every so many cells of it, up to so many times.
const PART: usize = 64;
const PARTS: usize = 3;

/// BASIC's reports, which a program that stopped leaves on the last line.
static REPORT: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[0-9A-R] [A-Za-z][A-Za-z ,=.\-]+, ?\d+:\d+$"));
static STARTED: LazyLock<Regex> = LazyLock::new(|| pattern(r"19\d\d (?:Sinclair Research|Amstrad)"));
/// A line of a program, as LIST shows it.
static PROGRAM: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^\s{0,4}\d{1,4}[ >]\s?(?:REM|LET|PRINT|GO ?TO|GO ?SUB|IF|FOR|INPUT|POKE|BORDER|DATA|DIM|CLEAR|LOAD|RANDOMIZE|NEXT|PAPER|INK|CLS|PAUSE|READ|DEF FN|STOP|RETURN|PLOT|DRAW|BEEP|SAVE|RUN|OVER|BRIGHT|FLASH|RESTORE)\b",
    )
});
static LOADING: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^\s?(?:Program|Bytes|Number array|Character array): "));
static RANGE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(\d{1,5}) ?(?:-|TO|A|BIS|/|,|OR|AND) ?(\d{1,5})\b"));
static LISTED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)(?:^|[\s(,/])\W?([A-Z0-9])\W?(?= ?(?:[=:)\].]|-+ ?[A-Z]|/[A-Z0-9]\b|FOR\b|TO\b))"));
/// "ENTER g or q", "PRESS 'S'".
static TOLDKEY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"\b(?:ENTER|PRESS|TYPE|KEY|HIT|INPUT|PULSA|PULSE|TECLA|DRUECKE)S?\W{1,3}([A-Z0-9])\b(?:\W+(?:OR|O|ODER)\W+([A-Z0-9])\b)?"#)
});
/// What a menu, a title, a credits page or a loader says, not a game.
static FRONT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?m)ANY KEY|©|(?:UNA|CUALQUIER) TECLA|\b(?:CREDITS|SELECT|OPTIONS?|KEYBOARD|KEMPSTON|JOYSTICK|REDEFINE|INSTRUCTIONS|OPCION(?:ES)?|TECLADO|TASTATUR|LOADING|TAPE|COPYRIGHT|PROGRAMMED|(?:YOUR|FIRST|ENTER|TEAM) NAME)\b|\(C\) ?19|WRITTEN BY|(?:START|NEW|SAVED?) GAME|WOULD YOU LIKE|DO YOU W(?:ANT|ISH)|TO START\b|HIGH ?SCORES|HALL OF FAME|PRESS FIRE|\((?:Y|S|J)/N\)|HOW MANY PLAYERS|^(?:LEFT|RIGHT|LINKS|RECHTS|IZQUIERDA|DERECHA) ?[=:\-]",
    )
});
static ITEM: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\W*(?:[A-Z0-9]|SPACE|ENTER)(?:\W{0,2}[=:.)\]>-]|  ?)\W*[A-Z]{3,}"));
static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(?:NAME|NOMBRE|CALLED|INITIALS)\b"));
static REDEFINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)\b(?:LEFT|IZQUIERDA|UP|ARRIBA|LINKS)\b.*(?:\?|KEY|TECLA)"));

/// The furthest screen of a search that found no play, to show for a game played by answering: one
/// with a picture on it that some key changes or that asks for an answer, or a board.
pub(super) fn furthest(quest: &Quest) -> Option<usize> {
    // The walk's screens on the way to it after the title, and the search's.
    let way = |p: &explore::Place| {
        let walked = |o: &&explore::Place| o.first.through.is_empty() && o.first.from > quest.title && o.first.from <= p.first.from;
        p.first.through.len() + quest.places.iter().filter(walked).count()
    };
    let left = |k: &usize| {
        let p = &quest.places[*k];
        let shows = way(p) >= WAY_IN + usize::from(p.wordy) && (p.drawn >= DRAWN || p.board.is_some() && !p.wordy);
        !p.found
            && !p.dark
            && shows
            && (p.shows || p.asked || way(p) > WAY_IN)
            && !front(&p.text)
            && apart(&p.sig, &quest.front) >= takes::VARIETY
    };
    (0..quest.places.len()).filter(left).max_by_key(|&k| {
        let p = &quest.places[k];
        (!p.wordy, (p.drawn / PART).min(PARTS), p.board.map(|b| b.0), way(p))
    })
}

/// A take of a line a hand plays that the rules for gameplay pass none of, as few colours on one
/// paper and a step every few frames look blank, faded or still: the first frame the hand moves
/// something at that shows no page of words.
pub(super) fn plain(
    walk: &mut super::decide::Walk,
    oracle: &mut dyn Oracle,
    line: &str,
    samples: &[Sample],
    from: u64,
) -> Result<(), Error> {
    let start = samples.partition_point(|s| s.frame < from);
    let step = samples.len().saturating_sub(start) / (PLAIN + 1);
    for k in 1..=PLAIN {
        let index = start + k * step;
        let Some(s) = samples.get(index).filter(|s| step > 0 && s.colours > 1 && !(s.bg >= 0.98 && s.colours <= 2 && s.detail < 0.01))
        else {
            continue;
        };
        let Some(moved) = oracle.answer(line, s.frame)? else { return Ok(()) };
        if moved["slow"] != true {
            return Ok(());
        }
        if !explore::at_play(&moved) {
            continue;
        }
        let n = walk.snaps.len();
        walk.page_at(oracle, line, samples, index)?;
        if walk.snaps.len() > n {
            let f = &walk.snaps[n].facts;
            let barely_drawn = takes::num(f, "bg").unwrap_or(0.0) >= 0.95
                && takes::num(f, "colours").unwrap_or(9.0) <= 2.0
                && takes::num(f, "filled").unwrap_or(99.0) < 12.0;
            if !super::search::wordy(f) && !barely_drawn {
                return Ok(());
            }
            walk.snaps.truncate(n);
        }
    }
    Ok(())
}

/// Of what hands were found to play on, the title come back to goes: its menu moves as well. Where
/// there is nothing else it stays if it plays on, as a game that opens in play has no other title.
pub(super) fn unlike_titles(found: &mut Vec<Take>, takes: &[Take], lines: &Lines) {
    let sig = |t: &Take| super::decide::line_of(lines, &t.line)[t.index].sig.clone();
    let titles: Vec<Vec<u32>> = takes.iter().filter(|t| t.kind == "title").map(sig).collect();
    let like =
        |t: &Take| t.facts.get("moved").is_some_and(|m| m["slow"] == true) && titles.iter().any(|s| apart(s, &sig(t)) < takes::VARIETY);
    let some = found.iter().any(|t| !like(t));
    let on = |t: &Take| takes::num(&t.facts, "plays_on").unwrap_or(0.0);
    found.retain(|t| !like(t) || !some && on(t) >= STAYS);
}

/// Whether a Spectrum's screen may be a title: it is there in the first seconds, has the words of
/// one, or is a graphical non-text screen (for custom-font titles loaded past the first 5 s).
/// Every other system's may.
pub(super) fn named(t: &Take, fps: u32) -> bool {
    let says = |k: &str| t.facts.get("moved").is_some_and(|m| m[k] == true);
    let graphical = takes::num(&t.facts, "colours").unwrap_or(0.0) >= 3.0
        && takes::num(&t.facts, "bg").unwrap_or(1.0) < 0.90
        && !super::search::wordy(&t.facts);
    !says("slow") || says("front") || t.frame <= OPENS * fps as u64 || graphical
}

/// Whether a screen's words are a menu's or a title's.
pub(crate) fn front(text: &str) -> bool {
    lists(text) || says(&FRONT, &text.to_uppercase())
}

/// Whether a page is a menu: three lines or more with a key before each.
fn lists(text: &str) -> bool {
    text.to_uppercase().lines().filter(|l| says(&ITEM, l)).count() >= 3
}

fn pattern(p: &str) -> Regex {
    Regex::new(p).expect("a pattern")
}

fn says(r: &Regex, text: &str) -> bool {
    r.is_match(text).unwrap_or(false)
}

/// A line of a program being typed: BASIC's words stand for the letters of a command's first key.
static TYPED_IN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^\d* ?(?:NEW|SAVE|DIM|FOR|GO TO|GO SUB|INPUT|LOAD|LIST|LET|NEXT|PRINT|POKE|PLOT|RUN|RETURN|RANDOMIZE|IF|CLS|DRAW|CLEAR|COPY|CONTINUE|BORDER|BEEP|REM|PAUSE|STOP)\b .*[KLCGE?]$",
    )
});

/// Whether a screen's text says BASIC is back with nothing running, or lists the program.
fn stopped(text: &str) -> bool {
    let last = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("");
    says(&REPORT, last) || few(text) && says(&STARTED, text) || text.lines().filter(|l| says(&PROGRAM, l)).count() >= PROGRAM_LINES
}

/// Whether the lines under the picture are a command being typed.
fn typing(text: &str) -> bool {
    text.lines().skip(21).any(|l| says(&TYPED_IN, l.trim()))
}

fn few(text: &str) -> bool {
    text.chars().filter(|c| !c.is_whitespace()).count() <= FEW
}

/// The lines a question is answered with, its own words first: the ends of a range, the letters it
/// lists, a name.
fn answers(text: &str) -> Vec<Move> {
    let said = text.to_uppercase();
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let asked = lines[lines.len().saturating_sub(6)..].join("\n");
    let mut out: Vec<String> = Vec::new();
    if says(&NAME, &asked) {
        out.push("al".into());
    }
    for c in RANGE.captures_iter(&asked).filter_map(Result::ok) {
        if let (Ok(lo), Ok(hi)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) {
            if lo <= 1 && hi >= 4 {
                out.push(hi.min(4).to_string());
            }
        }
        out.extend([c[1].to_string(), c[2].to_string()]);
    }
    for c in LISTED.captures_iter(&said).filter_map(Result::ok).take(6) {
        out.push(c[1].to_lowercase());
    }
    out.extend(ANSWERS.map(String::from));
    let mut seen = BTreeSet::new();
    out.retain(|a| seen.insert(a.clone()));
    let quoted = lines
        .last()
        .and_then(|l| l.rfind('"').map(|e| (l, e)))
        .filter(|(l, e)| e + 1 == l.len())
        .map(|(l, e)| l[..e].rfind('"').map_or(0, |s| l[s..e].chars().count()));
    let clear = quoted.map_or(format!("{EDIT},"), |n| "k:backspace,".repeat(n.saturating_sub(2)));
    out.iter().map(|a| (clear.clone() + &a.chars().map(|c| format!("k:{c},")).collect::<String>() + "k:return", 6)).collect()
}

/// What a menu's or a page's words ask to have pressed.
fn asks(text: &str) -> Vec<Move> {
    let read = walk::prompts(text, &walk::KEYED, false, false, &[], 1);
    let mut out: Vec<Move> = Vec::new();
    if says(&REDEFINE, &text.to_uppercase()) {
        out.push(("k:o,k:p,k:q,k:a,k:space,k:m,k:return".into(), 10));
    }
    for c in TOLDKEY.captures_iter(&text.to_uppercase()).filter_map(Result::ok) {
        for key in [c.get(1), c.get(2)].into_iter().flatten() {
            let key = key.as_str().to_lowercase();
            for m in [(format!("k:{key}"), 10), (format!("k:shift+k:{key}"), 10)] {
                if !out.contains(&m) && out.len() < 6 {
                    out.push(m);
                }
            }
        }
    }
    let keys = walk::spectrum(text, read, None).into_iter().chain(explore::menu(text)).chain(explore::choices(text));
    let keys: Vec<Move> = keys.collect();
    // A menu's line is chosen by its key, and taken by 0 or ENTER as often as at once.
    let taken = explore::menu(text).into_iter().flat_map(|(b, h)| [(format!("{b},k:0"), h), (format!("{b},k:return"), h)]);
    for (buttons, hold) in keys.into_iter().chain(taken) {
        let m = (buttons, hold.max(10));
        if !out.contains(&m) && out.len() < 12 {
            out.push(m);
        }
    }
    out
}

/// A picture's pixels, row after row.
fn pixels_of(p: &Picture) -> (Vec<u32>, usize, usize) {
    let px: Vec<u32> = p.data.chunks_exact(p.pixel).map(|b| b.iter().rev().fold(0, |v, &x| v << 8 | u32::from(x))).collect();
    let w = p.row / p.pixel;
    let h = px.len() / w.max(1);
    (px, w, h)
}

/// Whether BASIC waits for an answer at the end of some frames with no key held.
pub(super) fn waits(none: &[Picture]) -> bool {
    let n = none.len();
    if n <= FLASH as usize || none[n - 1].data == none[n - 1 - FLASH as usize].data {
        return false;
    }
    let ((a, w, h), (b, ..)) = (pixels_of(&none[n - 1]), pixels_of(&none[n - 1 - FLASH as usize]));
    zx::cursor(&a, &b, w, h).or_else(|| zx::cursor(&b, &a, w, h)).is_some()
}

/// Whether four keys only typed: three of them or more changed something, each on the same two rows
/// or one, as a line for a name fills in the game's own letters whatever is pressed.
pub(super) fn types(ends: &[Picture], none: &Picture) -> bool {
    let (b, w, h) = pixels_of(none);
    let rows: Vec<BTreeSet<usize>> =
        ends.iter().map(|p| zx::cells_apart(&pixels_of(p).0, &b, w, h).into_iter().map(|c| c.0).collect()).collect();
    let all: BTreeSet<usize> = rows.iter().flatten().copied().collect();
    let (Some(first), Some(last)) = (all.first(), all.last()) else { return false };
    rows.iter().filter(|r| !r.is_empty()).count() >= 3 && last - first <= 1
}

/// Whether a held key moved nothing: what shows at the end came up with none held too, as a key only
/// slows a program in BASIC, or what differs is words, a menu's.
/// Or it only types: the key's own letter shows more than once more.
pub(super) fn idle(held: &str, a: &Picture, none: &[Picture]) -> bool {
    let Some(b) = none.last() else { return true };
    if none.iter().any(|p| p.data == a.data) {
        return true;
    }
    let ((pa, w, h), (pb, wb, hb)) = (pixels_of(a), pixels_of(b));
    if (w, h) != (wb, hb) {
        return false;
    }
    let letter = match held {
        "right" => 'p',
        "left" => 'o',
        "down" => 'a',
        "up" => 'q',
        _ => held.strip_prefix("k:").filter(|k| k.len() == 1).and_then(|k| k.chars().next()).unwrap_or('\0'),
    };
    let many = |px: &[u32]| zx::read(px, w, h).to_lowercase().matches(letter).count();
    if letter != '\0' && many(&pa) > many(&pb) + 1 {
        return true;
    }
    let (words, rest) = zx::words_apart(&pa, &pb, w, h, zx::Font::rom());
    words > 0 && words >= rest
}

impl<M: Machine> Session<M> {
    /// The colours down the left edge of the frame, every fourth row.
    fn edge(&self) -> Vec<u32> {
        let read = |fr: &Frame| {
            let size = if fr.format == retro::PIXEL_XRGB8888 { 4 } else { 2 };
            let at = |y: usize| fr.data[y * fr.pitch + 4 * size..][..size].iter().rev().fold(0, |v, &x| v << 8 | u32::from(x));
            (0..fr.height as usize).step_by(4).map(at).collect()
        };
        self.core.with_frame(read).unwrap_or_default()
    }

    /// Whether a tape is loading: the border is striped, and its stripes move.
    pub(super) fn loads(&mut self) -> Result<bool, Error> {
        let mut last = Vec::new();
        let mut moved = 0;
        for k in 0..4 {
            for f in 1..=SAMPLE {
                self.step(&BTreeSet::new(), f == SAMPLE)?;
            }
            let now = self.edge();
            moved += usize::from(k > 0 && striped(&now) && now != last);
            last = now;
        }
        Ok(moved >= 2)
    }

    /// Session::rest on a Spectrum: a blank screen, a tape loading and a loader's own lines are waited
    /// out for `loads`.
    pub(super) fn rest_spectrum(&mut self, loads: u64) -> Result<(Seen, u64), Error> {
        let none = BTreeSet::new();
        let (mut n, mut alike, mut restless) = (0, 0, 0);
        let (mut sig, mut edge): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
        loop {
            for k in 1..=SAMPLE {
                self.step(&none, k == SAMPLE)?;
            }
            n += SAMPLE;
            let (now, side) = (self.sig()?, self.edge());
            let empty = now.iter().all(|c| *c == now[0]);
            alike = if now == sig { alike + 1 } else { 0 };
            restless = if !edge.is_empty() && striped(&side) && side != edge { RESTS } else { restless.max(1) - 1 };
            (sig, edge) = (now, side);
            if empty || restless > 0 {
                if n >= loads {
                    return Ok((Seen::Dark(sig), n));
                }
            } else if n >= explore::SETTLE.0 && alike >= explore::ALIKE || n >= MOVES_ON {
                let text = self.text();
                if stopped(&text) {
                    return Ok((Seen::Machine, n));
                }
                if few(&text) && says(&LOADING, &text) {
                    if n >= loads {
                        return Ok((Seen::Dark(sig), n));
                    }
                } else {
                    return Ok((Seen::Screen(sig, alike >= explore::ALIKE), n));
                }
            }
        }
    }

    fn paper(&self) -> Result<(Vec<u32>, usize, usize), Error> {
        let s = self.shot()?;
        Ok((s.rgb(1)?, s.width as usize, s.height as usize))
    }

    /// Session::seed on a Spectrum: the screens a walk held, told apart by their words too, each at
    /// the first state of it, before a question is typed full and a short game is over; and more
    /// moments of the ones that stayed.
    pub(super) fn seed_spectrum(&mut self, line: &Line, quest: &mut Quest) -> Result<(), Error> {
        let samples = line.samples.clone();
        quest.front = samples.iter().rfind(|s| s.frame <= quest.title).map(|s| s.sig.clone()).unwrap_or_default();
        let second = self.fps as u64;
        let mut held: u64 = 0;
        let mut kept: Vec<(usize, String)> = Vec::new();
        for (i, j) in explore::stays(&samples) {
            let (first, last) = (samples[i].frame, samples[j].frame);
            if last - first < second / 2 && last < held + explore::RESTLESS * second {
                continue;
            }
            held = last;
            let states: Vec<u64> = line.states.range((first + SOON).min(last)..=last).map(|(&f, _)| f).collect();
            let states = if states.is_empty() { line.states.range(first..=last).map(|(&f, _)| f).collect() } else { states };
            for f in states {
                let Some(&k) = line.index.get(&(f / SAMPLE * SAMPLE)) else { continue };
                if samples[k].colours < 2 {
                    continue;
                }
                let at = At { from: f, state: line.states[&f].clone(), frame: f, presses: Vec::new(), through: BTreeSet::new(), disk: 1 };
                self.back(&at.state)?;
                self.step(&BTreeSet::new(), true)?;
                let text = self.text();
                let same = |(o, t): &&(usize, String)| {
                    apart(&quest.places[*o].sig, &samples[k].sig) < explore::ELSEWHERE && !walk::reworded(t, &text)
                };
                if let Some(&(o, _)) = kept.iter().find(same) {
                    let p = &mut quest.places[o];
                    let after = p.moments.last().unwrap_or(&p.last).from;
                    if p.moments.len() < MOMENTS && f >= after + 2 * second {
                        p.moments.push(at);
                    }
                } else if kept.len() < SEEDS {
                    let k = self.place(quest, samples[k].sig.clone(), at);
                    kept.push((k, text));
                }
            }
        }
        Ok(())
    }

    fn place(&mut self, quest: &mut Quest, sig: Vec<u32>, at: At) -> usize {
        let k = quest.places.len();
        if at.from < quest.title {
            quest.early.push(k)
        } else {
            quest.fresh.push(k)
        }
        quest.places.push(explore::Place::new(&WAYS, sig, at, false, false));
        k
    }

    /// Session::look_at on a Spectrum.
    pub(super) fn look_spectrum(&mut self, quest: &mut Quest, k: usize, at: &At) -> Result<Option<(At, Option<usize>)>, Error> {
        self.back(&at.state)?;
        self.step(&BTreeSet::new(), true)?;
        let (a, w, h) = self.paper()?;
        for f in 1..=FLASH {
            self.step(&BTreeSet::new(), f == FLASH)?;
        }
        let (b, ..) = self.paper()?;
        let text = zx::read(&a, w, h);
        let cursor = zx::cursor(&a, &b, w, h).map(|c| c.0);
        let page = zx::text(&a, w, h, zx::Font::rom());
        let words = page.letters as f64 >= WORDY * page.filled as f64 && page.lines >= ROWS;
        let editor = cursor.is_none() && self.edits(&a, &b, w, h)?;
        let p = &mut quest.places[k];
        if cursor == Some('K') || stopped(&text) || cursor.is_some() && typing(&text) || editor {
            p.tried = usize::MAX;
            // A page of words over the prompt is the program listed, whatever it was looked at as before.
            p.dark |= words;
            return Ok(None);
        }
        let asked = cursor.is_some();
        p.asked |= asked;
        p.drawn = zx::drawn(&a, w, h, zx::Font::rom());
        p.wordy = !asked && page.letters as f64 >= WORDY * page.filled as f64 && page.lines >= ROWS && p.drawn < PART * PARTS;
        if p.text != text || p.asks.is_empty() {
            if !p.moving
                && p.back < if asked { QUESTIONS } else { explore::BACK }
                && (walk::reworded(&p.text, &text) || asked && p.asks != answers(&text))
            {
                p.back += 1;
                p.tried = 0;
                p.talked = false;
            }
            p.asks = if asked { answers(&text) } else { asks(&text) };
            p.text = text;
        }
        if p.found {
            return Ok(None);
        }
        let wordy = p.wordy;
        if (asked || wordy) && !std::mem::replace(&mut p.talked, true) {
            if let Some(on) = self.talks(at)? {
                quest.places[k].found = true;
                return Ok(Some((on, None)));
            }
        }
        if asked {
            return Ok(None);
        }
        if !p.tried.is_multiple_of(LOOKS) {
            return Ok(None);
        }
        let state = explore::bytes(&at.state)?.into_owned();
        let any = self.stirs(&state)?;
        let p = &mut quest.places[k];
        p.shows |= !any.is_empty();
        if any.is_empty() || wordy {
            return Ok(None);
        }
        let a = self.answer_by(&state, WATCH, &any)?;
        if explore::at_play(&a.value()) {
            quest.places[k].found = true;
            return Ok(Some((at.clone(), Some(a.hand))));
        }
        let p = &mut quest.places[k];
        if p.board.is_none() {
            p.board = self.boards(&state)?;
        }
        Ok(None)
    }

    /// Whether BASIC's own prompt waits in a program's letters, which can't be read: one cell flashes
    /// at the foot of the screen, and P types a word there (PRINT) where a question gets a letter.
    /// `a` and `b` are the frames FLASH apart, the second the one that shows.
    fn edits(&mut self, a: &[u32], b: &[u32], w: usize, h: usize) -> Result<bool, Error> {
        let flashes = zx::cells_apart(a, b, w, h);
        let &[(row, col)] = &flashes[..] else { return Ok(false) };
        if row < FOOT {
            return Ok(false);
        }
        let (held, none) = (keys("k:p"), BTreeSet::new());
        for f in 1..=2 * FLASH {
            self.step(if f <= 6 { &held } else { &none }, f == 2 * FLASH)?;
        }
        let typed = zx::cells_apart(b, &self.paper()?.0, w, h);
        Ok(typed.len() >= COMMAND && typed.iter().all(|&(r, c)| r == row && c >= col && c <= col + COMMAND + 2))
    }

    /// The picture after `frames` frames from a state with `held` held.
    pub(super) fn end(&mut self, state: &[u8], held: &str, frames: u64) -> Result<Picture, Error> {
        self.core.restore(state)?;
        let held = if held.is_empty() { BTreeSet::new() } else { keys(held) };
        for f in 1..=frames {
            self.step(&held, f == frames)?;
        }
        self.picture()
    }

    /// The hands that do anything: a direction changes what shows, and not only words.
    fn stirs(&mut self, state: &[u8]) -> Result<Vec<usize>, Error> {
        let none = self.watch(state, "", STIR)?;
        let (mut out, mut ends) = (Vec::new(), Vec::new());
        if waits(&none) {
            return Ok(out);
        }
        for (h, hand) in self.system.hands.iter().enumerate() {
            for held in &hand[..3] {
                let with = self.end(state, held, STIR)?;
                if !idle(held, &with, &none) {
                    ends.push(with.data);
                    out.push(h);
                    break;
                }
            }
        }
        // Any key at all does the same on a page that waits for one.
        if out.len() >= ANY && ends.iter().all(|e| *e == ends[0]) {
            out.clear();
        }
        Ok(out)
    }

    /// Whether a page takes a line and answers it, twice, as an adventure's does: the place after
    /// LOOK and N were typed there.
    fn talks(&mut self, at: &At) -> Result<Option<At>, Error> {
        let mut now = at.clone();
        self.back(&at.state)?;
        self.step(&BTreeSet::new(), true)?;
        // A page that types itself out shows letter after letter too.
        let (first, w, h) = self.paper()?;
        for f in 1..=ALONE {
            self.step(&BTreeSet::new(), f == ALONE)?;
        }
        if zx::cells_apart(&first, &self.paper()?.0, w, h).len() > 1 {
            return Ok(None);
        }
        now.frame += 1 + ALONE;
        for word in ["look", "n"] {
            if !self.echoes(&mut now, word)? {
                return Ok(None);
            }
            let (before, w, h) = self.paper()?;
            now.presses.push(Press::new(now.frame + 1, "k:return", 6));
            for f in 1..=explore::SETTLE.1 {
                let held = if f <= 6 { keys("k:return") } else { BTreeSet::new() };
                self.step(&held, f == explore::SETTLE.1)?;
            }
            now.frame += explore::SETTLE.1;
            let (after, ..) = self.paper()?;
            if stopped(&zx::read(&after, w, h)) || zx::cells_apart(&before, &after, w, h).len() < TOLD {
                return Ok(None);
            }
        }
        let (px, w, h) = self.paper()?;
        let text = zx::read(&px, w, h);
        let page = zx::text(&px, w, h, zx::Font::rom());
        if page.letters < LETTERS || page.lines < ROWS || says(&explore::ASKED, &explore::prompt(&text).to_uppercase()) {
            return Ok(None);
        }
        let Some(state) = self.aside()? else { return Ok(None) };
        now.state = state;
        let mut on = now.clone();
        Ok(self.echoes(&mut on, "look")?.then_some(now))
    }

    /// Type a word: whether each letter showed beside the one before, and nothing else changed.
    fn echoes(&mut self, now: &mut At, word: &str) -> Result<bool, Error> {
        let (mut last, w, h) = self.paper()?;
        let (mut row, mut col, mut steps) = (None, 0, 0);
        for c in word.chars() {
            let key = format!("k:{c}");
            now.presses.push(Press::new(now.frame + 1, &key, 6));
            for f in 1..=20 {
                let held = if f <= 6 { keys(&key) } else { BTreeSet::new() };
                self.step(&held, f == 20)?;
            }
            now.frame += 20;
            let (px, ..) = self.paper()?;
            let apart = zx::cells_apart(&last, &px, w, h);
            let (Some(&(r, _)), Some(right)) = (apart.first(), apart.iter().map(|c| c.1).max()) else { return Ok(false) };
            let near = apart.len() <= 8 && apart.iter().all(|c| c.0 <= r + 1) && row.is_none_or(|q: usize| q.abs_diff(r) <= 1);
            if !near {
                return Ok(false);
            }
            steps += usize::from(row.is_some() && right > col);
            (row, col, last) = (Some(r), right, px);
        }
        Ok(word.len() < 3 || steps >= word.len() / 2)
    }
}

/// Whether an edge shows two colours or more, each on a tenth of it.
fn striped(edge: &[u32]) -> bool {
    let colours: BTreeSet<u32> = edge.iter().copied().collect();
    colours.iter().filter(|c| 10 * edge.iter().filter(|e| e == c).count() >= edge.len()).count() >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_answered_by_its_own_words_first() {
        let said = |text: &str| -> Vec<String> { answers(text).into_iter().map(|m| m.0).collect() };
        let line = |keys: &str| format!("{EDIT},{keys}k:return");
        assert_eq!(said("HOW MANY PLAYERS (2-6) ?")[..2], [line("k:2,"), line("k:6,")]);
        assert_eq!(said("WHAT IS YOUR NAME")[0], line("k:a,k:l,"));
        // Between quotes EDIT takes the quotes as well, so what was typed is rubbed out.
        assert_eq!(said("\"ab L\"")[0].matches("k:backspace").count(), 3);
    }

    #[test]
    fn a_menu_is_asked_for_its_keys() {
        let keys: Vec<String> = asks("PRESS 'S'").into_iter().map(|m| m.0).collect();
        assert_eq!(keys[..2], ["k:s", "k:shift+k:s"]);
    }

    #[test]
    fn a_menus_words_and_a_titles_are_no_games() {
        assert!(front("1 KEYBOARD\n2 CURSOR\n3 SINCLAIR"));
        assert!(front("© 1984 SOMEONE"));
        assert!(front("PULSE UNA TECLA"));
        assert!(!front("SCORE 000120  LIVES 3"));
        assert!(!front("You are in a forest. Exits: north, east.\n> "));
    }

    #[test]
    fn basic_back_with_nothing_running_is_told() {
        assert!(stopped("\n\n9 STOP statement, 120:1"));
        assert!(stopped("© 1982 Sinclair Research Ltd"));
        assert!(!stopped("SCORE 10\nLIVES 3"));
        assert!(stopped("   9 GO TO VAL \"9910\"\n 500 GO SUB VAL \"5000\"\n1000 LET BONUS=VAL \"15\"\n L"));
        assert!(!stopped("10 POINTS\n20 POINTS\n30 PAPER BOYS\n"));
        assert!(typing(&("\n".repeat(22) + "10 PRINT aaaaL")));
        assert!(!typing("10 PRINT aaaaL"));
    }

    /// A prompt whose cursor flashes on the last row, and what one key types there.
    struct Prompt {
        types: usize,
        t: u64,
        typed: usize,
    }

    impl Machine for Prompt {
        fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
            self.t += u64::from(frames);
            if !pressed.is_empty() {
                self.typed = self.types;
            }
            Ok(())
        }

        fn save(&mut self) -> Result<Vec<u8>, CoreError> {
            Ok(Vec::new())
        }

        fn restore(&mut self, _: &[u8]) -> Result<(), CoreError> {
            Ok(())
        }

        fn with_frame<R>(&self, f: impl FnOnce(&Frame) -> R) -> Option<R> {
            let mut px = vec![0xC0C0C0u32; 320 * 240];
            let lit = self.typed + usize::from(self.t / FLASH % 2 == 1);
            (200..208).for_each(|y| px[y * 320 + 32..][..8 * lit].fill(0));
            let data: Vec<u8> = px.iter().flat_map(|p| p.to_le_bytes()).collect();
            Some(f(&Frame { width: 320, height: 240, pitch: 1280, format: retro::PIXEL_XRGB8888, aspect: 0.0, data: &data }))
        }

        fn ram(&self) -> Option<&[u8]> {
            None
        }
    }

    #[test]
    fn a_key_that_types_a_whole_word_is_basics_prompt() {
        let edits = |types| {
            let system = crate::systems::get("zx").expect("a system");
            let mut s = Session::new(Prompt { types, t: 0, typed: 0 }, 50.0, system, None, retro::Spill::new(std::env::temp_dir()));
            s.step(&BTreeSet::new(), true).expect("a frame");
            let (a, w, h) = s.paper().expect("a picture");
            (1..=FLASH).for_each(|_| s.step(&BTreeSet::new(), true).expect("a frame"));
            let (b, ..) = s.paper().expect("a picture");
            s.edits(&a, &b, w, h).expect("an answer")
        };
        assert!(edits(6));
        // A question's INPUT gets the letter.
        assert!(!edits(1));
    }

    #[test]
    fn range_answer_prefers_mid_value_before_one() {
        let got = answers("CUANTOS DIGITOS (1 A 9)?");
        assert_eq!(got[0].0, format!("{EDIT},k:4,k:return"));
        assert_eq!(got[1].0, format!("{EDIT},k:1,k:return"));
        assert_eq!(got[2].0, format!("{EDIT},k:9,k:return"));
    }
}
