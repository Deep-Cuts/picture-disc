//! `picture-disc dev more`: play further from a known gameplay frame to top up games that have
//! fewer than four gameplay takes (no vision picker involved).
//!
//! For each dump, the child replays the seed take's recipe from power-on to its frame, saves a
//! checkpoint there, detects which hand or mode plays the game, and forks one or two active-play
//! branches (`more1`, and `more2` when the first branch stays short). Candidate frames are
//! verified by the same render, text, crack-intro, and live-input rules as a regular capture,
//! using strict variety (`takes::VARIETY`) first and a farthest-first single-screen fallback
//! (`MIN_APART`) only when still short. Every kept take stores its branch's full presses from
//! power-on under `report["lines"]`, so `run::take_recipe` reproduces it deterministically.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::formula::Formula;
use crate::json::{float, round};
use crate::pick::{self, Error, Line, Machine, Observer, Press, Session};
use crate::pixels::{self, Grid, Palette, View};
use crate::run::{self, Failure, Job, Ran, Script, SAMPLE};
use crate::systems::{self, System};
use crate::takes::{self, apart, Candidate, Facts, Sample};
use crate::verdicts::{self, Verdict};
use crate::{complete, exclude, formula};

/// Default active play length for branch 1 (seconds).
pub const DEFAULT_SECONDS: u64 = 60;
/// Active play length for branch 2 when branch 1 stays short (seconds).
const SECOND_SECONDS: u64 = 45;
/// Default number of gameplay takes desired per game.
pub const DEFAULT_WANT: usize = takes::SNAPS;
/// Minimum visual distance for the Pass 2 single-screen fallback.
const FALLBACK_APART: f64 = 0.05;
/// Minimum time gap on the same line for Pass 2 (seconds).
const FALLBACK_GAP: u64 = 6;
/// Maximum live gameplay checks per branch in Pass 1.
const MAX_CHECKS_PASS1: usize = 18;
/// Maximum live gameplay checks in Pass 2.
const MAX_CHECKS_PASS2: usize = 12;
/// Frames to let go before checking whether a candidate responds to controls.
const LET_GO: u64 = 6;
/// Minimum time gap on the same line for the near pass (seconds).
const NEAR_GAP: u64 = 2;
/// Maximum live gameplay checks in the near pass.
const MAX_CHECKS_NEAR: usize = 24;
/// Minimum gap from a failed gameplay check before trying another candidate (seconds).
const DEAD_GAP: u64 = 2;

/// Strings that mark a non-gameplay end screen, score table, or prompt.
const END_MARKERS: [&str; 23] = [
    "GAME OVER",
    "HIGH SCORE",
    "HI SCORE",
    "HISCORE",
    "ENTER YOUR NAME",
    "PRESS FIRE",
    "PRESS ANY KEY",
    "TRY AGAIN",
    "PLAY AGAIN",
    "OTRA PARTIDA",
    "ALTRA PARTITA",
    "ANOTHER GAME",
    "NOCH EINMAL",
    "PLEASE WAIT",
    "PARA LA CINTA",
    "PARA EL CASETTE",
    "PARA EL CASSETTE",
    "TURN TAPE TO SIDE",
    "TURN THE TAPE",
    "TURN CASSETTE",
    "STOP YOUR CASSETTE",
    "STOP THE TAPE",
    "STOP TAPE",
];

/// What the parent asks the child to do.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ask {
    /// Frame on the seed line to fork active play from.
    pub from: u64,
    /// Active play length for branch 1 (seconds).
    pub seconds: u64,
    /// Number of new gameplay takes needed.
    pub need: usize,
    /// Preferred hand index recorded on the seed take, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hand: Option<usize>,
    /// Frames of existing kept snaps sharing identical inputs with the seed line up to each frame.
    #[serde(default)]
    pub same_line: Vec<u64>,
    /// Title frame sharing identical inputs with the seed line up to its frame, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_frame: Option<u64>,
    /// Take IDs already present in the report (never emitted again).
    #[serde(default)]
    pub existing: Vec<String>,
    /// Prefix for branch names (`<prefix>1`, `<prefix>2`).
    pub prefix: String,
    /// Also keep frames of play that differ only a little (a moved piece or sprite).
    #[serde(default)]
    pub near: bool,
}

/// How the game responds to controls at the seed frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayMode {
    Action,
    Discrete,
    TurnBased,
}

impl PlayMode {
    fn as_str(self) -> &'static str {
        match self {
            PlayMode::Action => "action",
            PlayMode::Discrete => "discrete",
            PlayMode::TurnBased => "turn",
        }
    }
}

/// Whether a screen's text reads like a game-over screen, score table, or restart prompt.
pub fn is_end_screen_text(text: &str) -> bool {
    let upper = text.to_uppercase();
    END_MARKERS.iter().any(|m| upper.contains(m))
}

/// Plays actively from a gameplay checkpoint using a direction cycle and periodic fire/nudges.
struct PlayMore {
    fps: u64,
    start: u64,
    hand: &'static [&'static str; 4],
    fire: &'static str,
    mode: PlayMode,
    second: bool,
    next: u64,
    last: Option<Rc<Grid>>,
    still: u64,
    nudges: u64,
    step: u64,
}

impl PlayMore {
    fn new(fps: u32, start: u64, hand: &'static [&'static str; 4], fire: &'static str, mode: PlayMode, second: bool) -> PlayMore {
        PlayMore { fps: fps as u64, start, hand, fire, mode, second, next: start, last: None, still: 0, nudges: 0, step: 0 }
    }
}

impl Observer for PlayMore {
    fn observe(&mut self, f: u64, grid: &Rc<Grid>, _whole: Option<&Grid>, _text: &mut dyn FnMut() -> String) -> Vec<Press> {
        let same = self.last.as_ref().is_some_and(|g| g.cells == grid.cells);
        self.still = if same { self.still + SAMPLE } else { 0 };
        self.last = Some(grid.clone());
        if f + 1 < self.start || f + 1 < self.next {
            return Vec::new();
        }
        let at = f + 1;
        match self.mode {
            PlayMode::Action => {
                if self.still >= 2 * self.fps {
                    self.nudges += 1;
                    self.still = 0;
                    self.next = at + self.fps;
                    let key = match self.nudges % 3 {
                        0 => self.fire,
                        1 => "k:space",
                        _ => "k:return",
                    };
                    return vec![Press::new(at, key, 12)];
                }
                let (cycle, turn_len, fire_every) = if self.second {
                    ([1, 2, 1, 3, 0], self.fps * 5 / 2, self.fps)
                } else {
                    ([0, 3, 0, 2, 1], self.fps * 3 / 2, self.fps / 2)
                };
                let turn = (at - self.start) / turn_len.max(1);
                let way = self.hand[cycle[turn as usize % cycle.len()]];
                self.next = at + fire_every.max(1);
                let hold = fire_every.max(8);
                vec![Press::new(at, way, hold), Press::new(at, self.fire, 8)]
            }
            PlayMode::Discrete | PlayMode::TurnBased => {
                if self.still >= 2 * self.fps {
                    self.nudges += 1;
                    self.still = 0;
                    self.next = at + self.fps;
                    let keys = ["k:1", "k:2", "k:y", "k:return", "k:space"];
                    let key = keys[(self.nudges as usize - 1) % keys.len()];
                    return vec![Press::new(at, key, 10)];
                }
                let order: [&str; 7] = if self.second {
                    [self.hand[1], self.hand[2], self.fire, self.hand[3], "k:space", self.hand[0], "k:return"]
                } else {
                    [self.hand[0], self.fire, self.hand[3], "k:space", self.hand[2], "k:return", self.hand[1]]
                };
                let key = order[self.step as usize % order.len()];
                self.step += 1;
                self.next = at + 20;
                vec![Press::new(at, key, 8)]
            }
        }
    }
}

/// A candidate that passed all checks and is kept for rendering into the report.
#[derive(Clone, Debug)]
struct Kept {
    line: String,
    frame: u64,
    take: String,
    score: f64,
    moving: bool,
    parts: Map<String, Value>,
    facts: Facts,
    sig: Vec<u32>,
}

/// Pool entry for Pass 2 farthest-first selection.
#[derive(Clone)]
struct PoolItem {
    branch: usize,
    cand: Candidate,
    sig: Vec<u32>,
}

/// Minimum `apart` distance between `sig` and every reference signature (1.0 when empty).
pub fn min_apart(sig: &[u32], refs: &[Vec<u32>]) -> f64 {
    refs.iter().map(|r| apart(sig, r)).fold(1.0, f64::min)
}

/// Whether `(line, frame)` is at least `gap` frames away from every already-kept take on `line`.
pub fn far_enough(line: &str, frame: u64, kept: &[(String, u64)], gap: u64) -> bool {
    kept.iter().filter(|(l, _)| l == line).all(|(_, f)| frame.abs_diff(*f) >= gap)
}

/// Choose up to `need` items from `(line, frame, sig)` candidates, picking farthest-first from
/// `existing_sigs` plus already chosen signatures, requiring `min_apart >= floor` and `gap` frames
/// between same-line picks.
pub fn pick_farthest_first(
    items: &[(String, u64, Vec<u32>)],
    existing_sigs: &[Vec<u32>],
    existing_frames: &[(String, u64)],
    need: usize,
    floor: f64,
    gap: u64,
) -> Vec<usize> {
    let mut refs: Vec<Vec<u32>> = existing_sigs.to_vec();
    let mut frames: Vec<(String, u64)> = existing_frames.to_vec();
    let mut used = vec![false; items.len()];
    let mut out = Vec::new();
    while out.len() < need {
        let mut best: Option<(usize, f64)> = None;
        for (i, (line, frame, sig)) in items.iter().enumerate() {
            if used[i] || !far_enough(line, *frame, &frames, gap) {
                continue;
            }
            let d = min_apart(sig, &refs);
            if d < floor {
                continue;
            }
            if best.is_none_or(|(_, bd)| d > bd + 1e-12) {
                best = Some((i, d));
            }
        }
        let Some((i, _)) = best else { break };
        used[i] = true;
        refs.push(items[i].2.clone());
        frames.push((items[i].0.clone(), items[i].1));
        out.push(i);
    }
    out
}

fn branch_candidates(line: &Line, fps: u32, from: u64, title_sample: Option<&Sample>, width: Option<usize>) -> Vec<Candidate> {
    let after = BTreeMap::from([(line.name.clone(), from + 2 * fps as u64)]);
    let mut every = takes::judged(title_sample, &[], &[(&line.name, &line.samples)], fps, &after);
    every.retain(|c| !width.is_some_and(|w| pick::flickers(&line.samples, c.index, w)));
    for c in &mut every {
        let sparse = pick::sparse(&c.facts);
        let transition = takes::mid_transition(&line.samples, c.index);
        c.reasons.retain(|r| *r != "still" && !(sparse && (*r == "blank" || (*r == "fade" && !transition))));
    }
    every.into_iter().filter(|c| c.reasons.is_empty()).collect()
}

fn detect_mode<M: Machine>(
    session: &mut Session<M>,
    base: &Line,
    seed_state: &[u8],
    seed_idx: Option<usize>,
    preferred_hand: Option<usize>,
) -> Result<(usize, PlayMode), Error> {
    let nhands = session.system.hands.len();
    if let Some(h) = preferred_hand.filter(|&h| h < nhands) {
        let a = session.answer_by(seed_state, pick::WATCH, &[h])?;
        if pick::at_play(&a.value()) {
            return Ok((h, PlayMode::Action));
        }
    }
    let a = session.answer(seed_state, pick::WATCH)?;
    if pick::at_play(&a.value()) {
        return Ok((a.hand, PlayMode::Action));
    }
    if a.moved.iter().any(|m| m.places > 0) {
        return Ok((a.hand, PlayMode::Discrete));
    }
    if let Some(idx) = seed_idx {
        if session.poke(base, idx)? {
            return Ok((0, PlayMode::Discrete));
        }
    }
    Ok((0, PlayMode::TurnBased))
}

#[allow(clippy::too_many_arguments)]
fn verify_candidate<M: Machine>(
    session: &mut Session<M>,
    line: &Line,
    cand: &Candidate,
    hand: usize,
    mode: PlayMode,
    seed_sig: &[u32],
    seed_wordy: bool,
    title_sample: Option<&Sample>,
    screens: &[(String, String)],
    seen_takes: &BTreeSet<String>,
    dead_frames: &mut Vec<(String, u64)>,
    near: bool,
) -> Result<(Option<Kept>, bool), Error> {
    let frame = cand.frame;
    let fps = session.fps as u64;
    if dead_frames.iter().any(|(l, f)| l == &line.name && frame.abs_diff(*f) < DEAD_GAP * fps) {
        return Ok((None, false));
    }
    if takes::mid_transition(&line.samples, cand.index)
        || takes::num(&cand.facts, "bg").unwrap_or(0.0) >= 0.70 && line.samples[cand.index].diff >= 0.30
        || takes::num(&cand.facts, "bg").unwrap_or(0.0) >= 0.90 && takes::num(&cand.facts, "diff").unwrap_or(0.0) >= 0.20
    {
        return Ok((None, false));
    }
    let sample = &line.samples[cand.index];
    if let Some(t) = title_sample {
        if apart(&sample.sig, &t.sig) < takes::APART {
            return Ok((None, false));
        }
    }
    let looked = session.look(line, frame)?;
    let take = looked.get("take").and_then(Value::as_str).unwrap_or("").to_string();
    if take.is_empty() || seen_takes.contains(&take) {
        return Ok((None, false));
    }
    if looked.get("repeats") == Some(&Value::Bool(false))
        || takes::known_screen(&looked, screens).is_some()
        || takes::truthy(looked.get("machine"))
        || takes::truthy(looked.get("noise"))
        || takes::truthy(looked.get("utility"))
        || crate::crack::intro(&looked)
    {
        return Ok((None, false));
    }
    if sample.colours <= 2 && sample.bg >= 0.90 && sample.detail < 0.01 && takes::num(&looked, "filled").unwrap_or(0.0) == 0.0 {
        return Ok((None, false));
    }
    if !seed_wordy {
        let text = session.screen_text_now();
        if !text.is_empty() && (is_end_screen_text(&text) || (session.system.font == "rom" && pick::spectrum_front(&text))) {
            return Ok((None, false));
        }
    }
    // Live gameplay check: consume a check-budget slot.
    session.goto(line, frame)?;
    for _ in 0..LET_GO {
        let none = BTreeSet::new();
        session.core.pass(1, &none)?;
    }
    let Ok(state) = session.core.save() else {
        dead_frames.push((line.name.clone(), frame));
        return Ok((None, true));
    };
    let ans = session.answer_by(&state, pick::WATCH, &[hand])?;
    let val = ans.value();
    let ok = match mode {
        PlayMode::Action => pick::at_play(&val) && !ans.asks,
        PlayMode::Discrete => !ans.asks && ans.moved.iter().any(|m| m.places > 0),
        PlayMode::TurnBased => !ans.asks && apart(&sample.sig, seed_sig) >= FALLBACK_APART,
    };
    // Near: a screen that waits for input after play is still play, as long as it changed.
    let ok = ok || near && !ans.asks && apart(&sample.sig, seed_sig) > 0.0;
    if !ok {
        dead_frames.push((line.name.clone(), frame));
        return Ok((None, true));
    }
    let mut facts = cand.facts.clone();
    for (k, v) in &looked {
        if !["take", "width", "height"].contains(&k.as_str()) {
            facts.insert(k.clone(), v.clone());
        }
    }
    facts.insert("answers".into(), true.into());
    facts.insert("moved".into(), val);
    if !seed_wordy && (takes::is_text(&facts, "snap") || pick::wordy(&facts)) {
        dead_frames.push((line.name.clone(), frame));
        return Ok((None, true));
    }
    Ok((
        Some(Kept {
            line: line.name.clone(),
            frame,
            take,
            score: cand.score,
            moving: cand.moving,
            parts: cand.parts.clone(),
            facts,
            sig: sample.sig.clone(),
        }),
        true,
    ))
}

/// The child's part: replay to `ask.from`, detect control mode, fork active play, select up to
/// `ask.need` verified gameplay takes, write their PNGs, and return their metadata and full lines.
pub fn child(
    session: &mut Session<run::Timed>,
    job: &Job,
    ran: &Ran,
    pressed: BTreeMap<u64, BTreeSet<String>>,
    ask: &Ask,
    screens: &[(String, String)],
) -> Result<Value, Failure> {
    if ask.from == 0 || ask.need == 0 {
        session.core.core.close();
        return Ok(json!({
            "ok": true,
            "mode": "none",
            "hand": 0,
            "takes": [],
            "frames": [],
            "lines": {},
            "cpu": {"total": float(round(retro::sys::process_cpu() - ran.cpu0, 3)), "emulation": 0.0, "frames": session.spent},
        }));
    }
    let from = ask.from;
    let fps = session.fps;
    let mut base = Line::with_pressed("seed", pressed);
    session.extend(&mut base, from, None, None)?;
    let seed_state = session.checkpoint(&mut base)?;
    let seed_idx = base.index.get(&from).copied();
    let max_same = ask.same_line.iter().copied().max().unwrap_or(0);
    if max_same > from {
        session.extend(&mut base, max_same, None, None)?;
    }
    let width = session.sig_width();
    let seed_sig = seed_idx.or_else(|| base.samples.len().checked_sub(1)).map(|i| base.samples[i].sig.clone()).unwrap_or_default();
    let mut existing_sigs: Vec<Vec<u32>> = Vec::new();
    if !seed_sig.is_empty() {
        existing_sigs.push(seed_sig.clone());
    }
    for &f in &ask.same_line {
        if let Some(&i) = base.index.get(&f) {
            existing_sigs.push(base.samples[i].sig.clone());
        }
    }
    let title_sample = ask
        .title_frame
        .and_then(|tf| base.index.get(&tf).map(|&i| base.samples[i].clone()))
        .filter(|ts| seed_sig.is_empty() || apart(&seed_sig, &ts.sig) >= takes::APART);
    let seed_wordy = if seed_idx.is_some() {
        let seed_facts = session.look(&base, from)?;
        pick::wordy(&seed_facts)
    } else {
        false
    };
    let (hand, mode) = detect_mode(session, &base, &seed_state, seed_idx, ask.hand)?;
    let fire = pick::fire_of(session.system, hand);
    let hand_keys = &session.system.hands[hand];

    let mut seen_takes: BTreeSet<String> = ask.existing.iter().cloned().collect();
    let mut kept: Vec<Kept> = Vec::new();
    let mut kept_frames: Vec<(String, u64)> = Vec::new();
    let mut dead_frames: Vec<(String, u64)> = Vec::new();
    let mut branches: Vec<Line> = Vec::new();
    let mut branch_cands: Vec<Vec<Candidate>> = Vec::new();
    let mut chosen_keys: BTreeSet<(usize, u64)> = BTreeSet::new();

    for (bi, (second, secs)) in [(false, ask.seconds), (true, SECOND_SECONDS)].into_iter().enumerate() {
        if kept.len() >= ask.need {
            break;
        }
        let bname = format!("{}{}", ask.prefix, bi + 1);
        let mut line = session.fork(&base, from, &bname)?;
        let mut obs = PlayMore::new(fps, from + 1, hand_keys, fire, mode, second);
        let until = from + secs * fps as u64;
        session.extend(&mut line, until, Some(&mut obs), None)?;
        let cands = branch_candidates(&line, fps, from, title_sample.as_ref(), width);
        let mut checks = 0usize;
        for cand in &cands {
            if kept.len() >= ask.need || checks >= MAX_CHECKS_PASS1 {
                break;
            }
            if !far_enough(&line.name, cand.frame, &kept_frames, (takes::GAP * fps as f64) as u64) {
                continue;
            }
            let sig = &line.samples[cand.index].sig;
            if min_apart(sig, &existing_sigs) < takes::VARIETY {
                continue;
            }
            let (got, checked) = verify_candidate(
                session,
                &line,
                cand,
                hand,
                mode,
                &seed_sig,
                seed_wordy,
                title_sample.as_ref(),
                screens,
                &seen_takes,
                &mut dead_frames,
                ask.near,
            )?;
            checks += usize::from(checked);
            if let Some(k) = got {
                seen_takes.insert(k.take.clone());
                existing_sigs.push(k.sig.clone());
                kept_frames.push((k.line.clone(), k.frame));
                chosen_keys.insert((bi, k.frame));
                kept.push(k);
            }
        }
        branches.push(line);
        branch_cands.push(cands);
    }

    // Pass 2: farthest-first single-screen fallback across both branches when still short.
    if kept.len() < ask.need {
        let mut pool: Vec<PoolItem> = Vec::new();
        for (bi, cands) in branch_cands.iter().enumerate() {
            let line = &branches[bi];
            for cand in cands {
                if chosen_keys.contains(&(bi, cand.frame)) {
                    continue;
                }
                pool.push(PoolItem { branch: bi, cand: cand.clone(), sig: line.samples[cand.index].sig.clone() });
            }
        }
        let gap = FALLBACK_GAP * fps as u64;
        let mut checks = 0usize;
        let mut discarded = vec![false; pool.len()];
        while kept.len() < ask.need && checks < MAX_CHECKS_PASS2 {
            let mut best: Option<(usize, f64)> = None;
            for (i, item) in pool.iter().enumerate() {
                if discarded[i] {
                    continue;
                }
                let line = &branches[item.branch];
                if !far_enough(&line.name, item.cand.frame, &kept_frames, gap) {
                    continue;
                }
                if dead_frames.iter().any(|(l, f)| l == &line.name && item.cand.frame.abs_diff(*f) < DEAD_GAP * fps as u64) {
                    discarded[i] = true;
                    continue;
                }
                let d = min_apart(&item.sig, &existing_sigs);
                if d < FALLBACK_APART {
                    discarded[i] = true;
                    continue;
                }
                if best.is_none_or(|(_, bd)| d > bd + 1e-12) {
                    best = Some((i, d));
                }
            }
            let Some((i, _)) = best else { break };
            discarded[i] = true;
            let item = &pool[i];
            let line = &branches[item.branch];
            let (got, checked) = verify_candidate(
                session,
                line,
                &item.cand,
                hand,
                mode,
                &seed_sig,
                seed_wordy,
                title_sample.as_ref(),
                screens,
                &seen_takes,
                &mut dead_frames,
                ask.near,
            )?;
            checks += usize::from(checked);
            if let Some(k) = got {
                seen_takes.insert(k.take.clone());
                existing_sigs.push(k.sig.clone());
                kept_frames.push((k.line.clone(), k.frame));
                kept.push(k);
            }
        }
    }

    // Pass 3 (near): earliest frames first, as play right after the seed is the surest.
    if ask.near && kept.len() < ask.need {
        let gap = NEAR_GAP * fps as u64;
        let mut checks = 0usize;
        'near: for (bi, cands) in branch_cands.iter().enumerate() {
            let line = &branches[bi];
            let mut cands: Vec<&Candidate> = cands.iter().collect();
            cands.sort_by_key(|c| c.frame);
            for cand in cands {
                if kept.len() >= ask.need || checks >= MAX_CHECKS_NEAR {
                    break 'near;
                }
                let sig = &line.samples[cand.index].sig;
                if !far_enough(&line.name, cand.frame, &kept_frames, gap) || min_apart(sig, &existing_sigs) <= 0.0 {
                    continue;
                }
                let (got, checked) = verify_candidate(
                    session,
                    line,
                    cand,
                    hand,
                    mode,
                    &seed_sig,
                    seed_wordy,
                    title_sample.as_ref(),
                    screens,
                    &seen_takes,
                    &mut dead_frames,
                    true,
                )?;
                checks += usize::from(checked);
                if let Some(k) = got {
                    seen_takes.insert(k.take.clone());
                    existing_sigs.push(k.sig.clone());
                    kept_frames.push((k.line.clone(), k.frame));
                    kept.push(k);
                }
            }
        }
    }

    std::fs::create_dir_all(&job.out).map_err(Failure::io)?;
    let credit = pixels::credit(ran.system.id, ran.sha1);
    let mut colours = pixels::ColourSet::default();
    let mut out_takes = Vec::new();
    let mut out_frames = Vec::new();
    let mut used_lines = BTreeSet::new();
    for (idx, k) in kept.iter().enumerate() {
        let r = &session.pixels[&(k.line.clone(), k.frame)];
        let data = pixels::png(r.width, r.height, &r.pixels, Some(&credit)).map_err(|e| Failure::Other(format!("ValueError: {e}")))?;
        let file = format!("{}.png", k.take);
        std::fs::write(job.out.join(&file), &data).map_err(Failure::io)?;
        let rank = idx + 1;
        out_takes.push(json!({
            "kind": "snap",
            "frame": k.frame,
            "line": k.line,
            "take": k.take,
            "rank": rank,
            "source": "played",
            "score": float(k.score),
            "moving": k.moving,
            "parts": k.parts,
            "facts": k.facts,
        }));
        out_frames.push(json!({
            "kind": "snap",
            "frame": k.frame,
            "line": k.line,
            "take": k.take,
            "width": r.width,
            "height": r.height,
            "colours": colours.count(&r.pixels),
            "bytes": data.len(),
            "file": file,
            "repeats": r.repeats,
            "rank": rank,
        }));
        used_lines.insert(k.line.clone());
    }
    let mut lines_out = Map::new();
    for line in &branches {
        if used_lines.contains(&line.name) {
            let presses: Vec<Value> = line.inputs().into_iter().map(|p| p.to_value()).collect();
            lines_out.insert(line.name.clone(), Value::Array(presses));
        }
    }
    let emu = session.core.emu + (retro::sys::process_cpu() - retro::sys::thread_cpu()).max(0.0);
    session.core.core.close();
    Ok(json!({
        "ok": true,
        "mode": mode.as_str(),
        "hand": hand,
        "takes": out_takes,
        "frames": out_frames,
        "lines": lines_out,
        "cpu": {"total": float(round(retro::sys::process_cpu() - ran.cpu0, 3)), "emulation": float(round(emu, 3)), "frames": session.spent},
    }))
}

// -- parent -----------------------------------------------------------------------------

/// Options for `picture-disc dev more`.
pub struct Options {
    pub system: String,
    pub work: PathBuf,
    pub out: PathBuf,
    pub cores: PathBuf,
    pub hashes: Option<PathBuf>,
    pub sets: Option<PathBuf>,
    pub under: Option<(String, String)>,
    pub only: BTreeSet<String>,
    pub seconds: u64,
    pub want: usize,
    pub jobs: usize,
    pub reviewed: bool,
    pub near: bool,
}

fn held_upto(inputs: &Value, frame: u64) -> BTreeMap<u64, BTreeSet<String>> {
    run::held_value(inputs).into_iter().filter(|(f, _)| *f <= frame).collect()
}

fn choose_prefix(lines: &Value) -> String {
    let keys = lines.as_object();
    let free = |p: &str| keys.is_none_or(|k| !k.contains_key(&format!("{p}1")) && !k.contains_key(&format!("{p}2")));
    if free("more") {
        return "more".into();
    }
    for c in 'a'..='z' {
        let p = format!("more_{c}_");
        if free(&p) {
            return p;
        }
    }
    "more_x_".into()
}

fn file_of(
    sets: Option<&Path>,
    sha1: &str,
    paths: &BTreeMap<String, String>,
    under: Option<(&str, &str)>,
    tmp: &Path,
) -> Result<PathBuf, String> {
    let moved = |p: &str| match under {
        Some((from, to)) if p.starts_with(from) => format!("{to}{}", &p[from.len()..]),
        _ => p.to_string(),
    };
    if let Some(dir) = sets {
        let set = dir.join(format!("{sha1}.m3u"));
        if let Ok(list) = std::fs::read_to_string(&set) {
            let here = tmp.join(format!("{sha1}.m3u"));
            let list: Vec<String> = list.lines().map(moved).collect();
            std::fs::write(&here, list.join("\n")).map_err(|e| e.to_string())?;
            return Ok(here);
        }
    }
    paths.get(sha1).map(|p| PathBuf::from(moved(p))).ok_or_else(|| "its file isn't in hashes.jsonl".into())
}

/// The recipe's disks (the first is the dump itself), as a playlist in `tmp`, when it has several.
fn disk_list(
    recipe: &Value,
    sha1: &str,
    paths: &BTreeMap<String, String>,
    under: Option<(&str, &str)>,
    tmp: &Path,
) -> Result<Option<PathBuf>, String> {
    let disks: Vec<&str> = recipe["disks"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if disks.len() < 2 {
        return Ok(None);
    }
    let mut lines = Vec::new();
    for d in disks {
        let p = file_of(None, d, paths, under, tmp)?;
        lines.push(std::fs::canonicalize(&p).unwrap_or(p).display().to_string());
    }
    let m3u = tmp.join(format!("{sha1}.m3u"));
    std::fs::write(&m3u, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    Ok(Some(m3u))
}

pub(crate) fn png_signature(path: &Path, system: &System, palette: &mut Palette) -> Option<Vec<u32>> {
    let data = std::fs::read(path).ok()?;
    let (w, h, px) = crate::dev::read_png(&data).ok()?;
    let view = View::of(w as u32, h as u32, system.halve, system.inner);
    let mut sub = Vec::with_capacity(view.width * view.height);
    for y in 0..view.height {
        let row = (view.y0 + y * view.every) * w;
        for x in 0..view.width {
            sub.push(px[row + view.x0 + x * view.every]);
        }
    }
    Some(pixels::settled_signature(&sub, view.width, view.height, palette, system.dithered))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Merge accepted new takes, frames, and referenced lines into a copy of `report`.
pub fn merge_report(report: &Value, new_takes: &[Value], new_frames: &[Value], new_lines: &Map<String, Value>) -> Value {
    let mut out = report.clone();
    let Some(obj) = out.as_object_mut() else { return out };
    let mut seen: BTreeSet<String> =
        obj.get("takes").and_then(Value::as_array).into_iter().flatten().filter_map(|t| t["take"].as_str().map(String::from)).collect();
    seen.extend(obj.get("rejects").and_then(Value::as_array).into_iter().flatten().filter_map(|t| t["take"].as_str().map(String::from)));
    let mut next_rank = obj
        .get("takes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|t| t["kind"] == "snap")
        .filter_map(|t| t["rank"].as_u64())
        .max()
        .unwrap_or(0)
        + 1;
    let mut added_ids = BTreeSet::new();
    let mut used_lines = BTreeSet::new();
    let takes_arr = obj.entry("takes").or_insert_with(|| json!([])).as_array_mut().expect("takes array");
    for t in new_takes {
        let Some(id) = t["take"].as_str() else { continue };
        if !seen.insert(id.to_string()) {
            continue;
        }
        let mut row = t.clone();
        if let Some(o) = row.as_object_mut() {
            o.insert("rank".into(), next_rank.into());
        }
        let rank = next_rank;
        next_rank += 1;
        added_ids.insert((id.to_string(), rank));
        if let Some(l) = row["line"].as_str() {
            used_lines.insert(l.to_string());
        }
        takes_arr.push(row);
    }
    let rank_by_id: BTreeMap<String, u64> = added_ids.into_iter().collect();
    let frames_arr = obj.entry("frames").or_insert_with(|| json!([])).as_array_mut().expect("frames array");
    let frame_seen: BTreeSet<String> = frames_arr.iter().filter_map(|f| f["take"].as_str().map(String::from)).collect();
    for f in new_frames {
        let Some(id) = f["take"].as_str() else { continue };
        let Some(&rank) = rank_by_id.get(id) else { continue };
        if frame_seen.contains(id) {
            continue;
        }
        let mut row = f.clone();
        if let Some(o) = row.as_object_mut() {
            o.insert("rank".into(), rank.into());
        }
        frames_arr.push(row);
    }
    if !used_lines.is_empty() {
        let lines_obj = obj.entry("lines").or_insert_with(|| json!({})).as_object_mut().expect("lines object");
        for l in used_lines {
            if let Some(presses) = new_lines.get(&l) {
                lines_obj.insert(l, presses.clone());
            }
        }
    }
    out
}

/// Append `ok` `@2`/`@3`/`@4` suggestion rows for many dumps of `system` in one pass, keeping
/// every existing row intact.
pub fn merge_suggestions_batch(old: &[Verdict], system: &str, added: &[(String, Vec<String>)], want: usize, day: &str) -> Vec<Verdict> {
    let mut index: BTreeMap<&str, (usize, usize, BTreeSet<String>)> = BTreeMap::new();
    for v in old {
        if v.system != system || v.kind != "snap" {
            continue;
        }
        let entry = index.entry(v.sha1.as_str()).or_insert((0, 0, BTreeSet::new()));
        if matches!(v.verdict.as_str(), "best" | "ok") && !v.more() {
            entry.0 += 1;
            if let Some(p) = v.place() {
                entry.1 = entry.1.max(p);
            }
        }
        entry.2.insert(v.take.clone());
    }
    let mut out: Vec<Verdict> = old.to_vec();
    for (sha1, ids) in added {
        let entry = index.entry(sha1.as_str()).or_insert((0, 0, BTreeSet::new()));
        let mut count = entry.0;
        let mut place = entry.1.max(count) + 1;
        for take in ids {
            if count >= want {
                break;
            }
            if !entry.2.insert(take.clone()) {
                continue;
            }
            out.push(Verdict {
                system: system.to_string(),
                sha1: sha1.clone(),
                kind: "snap".into(),
                take: take.clone(),
                verdict: "ok".into(),
                reason: String::new(),
                r#ref: format!("@{place}"),
                day: day.to_string(),
            });
            count += 1;
            place += 1;
        }
        entry.0 = count;
        entry.1 = place.saturating_sub(1);
    }
    out
}

/// Append `ok` `@2`/`@3`/`@4` suggestion rows for `(system, sha1)` up to `want`, keeping every
/// existing row intact.
pub fn merge_suggestions(old: &[Verdict], system: &str, sha1: &str, added: &[String], want: usize, day: &str) -> Vec<Verdict> {
    merge_suggestions_batch(old, system, &[(sha1.to_string(), added.to_vec())], want, day)
}

/// How a take was made: as the dump's formula says when it names the take, else its report.
fn made_by(report: &Value, take: &Value, formula: Option<&Formula>) -> Option<Value> {
    let id = take["take"].as_str()?;
    match formula.and_then(|f| f.runs.iter().find(|r| r.takes.iter().any(|p| p.take == id))) {
        Some(run) => {
            let mut recipe = run.script.clone();
            if !run.disks.is_empty() {
                recipe["disks"] = run.disks.clone().into();
            }
            Some(recipe)
        }
        None => run::take_recipe(report, take),
    }
}

/// The seed take's recipe as the script that replays it: a report's recipe says what a DOS game
/// started as an object (verify::script reads it), a formula's run as a script's own string.
fn find_script(recipe: &Value) -> Result<Script, String> {
    let mut raw = crate::verify::script(recipe)?;
    if recipe["start"].is_string() {
        for k in ["start", "first", "cd"] {
            if let Some(v) = recipe.get(k) {
                raw[k] = v.clone();
            }
        }
    }
    run::read_script(&raw)
}

fn report_paths_for(work: &Path, system: &str, only: &BTreeSet<String>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in std::fs::read_dir(work.join("takes").join(system)).into_iter().flatten().flatten() {
        for entry in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "json")
                && (only.is_empty() || p.file_stem().is_some_and(|s| only.contains(&*s.to_string_lossy())))
            {
                out.push(p);
            }
        }
    }
    out.sort();
    if only.is_empty() {
        let later = crate::games::later_reports(work, system);
        out.retain(|p| !p.file_stem().is_some_and(|s| later.contains(&*s.to_string_lossy())));
    }
    out
}

/// Run the play-further pass across target dumps, staging outputs under `opts.out`.
pub fn more(opts: &Options, out: &mut (dyn Write + Send)) -> i32 {
    let work_abs = std::fs::canonicalize(&opts.work).unwrap_or_else(|_| opts.work.clone());
    let out_abs = std::fs::canonicalize(&opts.out).unwrap_or_else(|_| opts.out.clone());
    if work_abs == out_abs {
        eprintln!("dev more: --out must be a separate staging directory, not --work");
        return 2;
    }
    let Some(sys) = systems::get(&opts.system) else {
        eprintln!("dev more: unknown system {}", opts.system);
        return 2;
    };
    let core = opts.cores.join(format!("{}_libretro.so", sys.core));
    if !core.is_file() {
        eprintln!("dev more: missing core {}", core.display());
        return 2;
    }
    let mut reviewed: BTreeSet<(String, String)> = BTreeSet::new();
    let mut verdicts_by_dump: BTreeMap<String, Vec<Verdict>> = BTreeMap::new();
    let vpath = opts.work.join("verdicts.tsv");
    if vpath.is_file() {
        match verdicts::read(&vpath) {
            Ok(vs) => {
                for v in vs {
                    if v.system == opts.system {
                        verdicts_by_dump.entry(v.sha1.clone()).or_default().push(v.clone());
                    }
                    reviewed.insert((v.system, v.sha1));
                }
            }
            Err(e) => {
                eprintln!("dev more: {e}");
                return 2;
            }
        }
    }
    let staged_sug = opts.out.join("suggestions.tsv");
    let sug_path = if staged_sug.is_file() { staged_sug.clone() } else { opts.work.join("suggestions.tsv") };
    let mut all_sugs = if sug_path.is_file() {
        match verdicts::read(&sug_path) {
            Ok(vs) => vs,
            Err(e) => {
                eprintln!("dev more: {e}");
                return 2;
            }
        }
    } else {
        Vec::new()
    };
    let mut by_dump: BTreeMap<String, Vec<Verdict>> = BTreeMap::new();
    for v in &all_sugs {
        if v.system == opts.system {
            by_dump.entry(v.sha1.clone()).or_default().push(v.clone());
        }
    }
    let hashes_path = opts.hashes.clone().unwrap_or_else(|| opts.work.join("hashes.jsonl"));
    let mut paths = BTreeMap::new();
    for l in std::fs::read_to_string(&hashes_path).unwrap_or_default().lines() {
        let Ok(h) = serde_json::from_str::<Value>(l) else { continue };
        if let (Some(s), Some(p)) = (h["sha1"].as_str(), h["path"].as_str()) {
            paths.entry(s.to_string()).or_insert_with(|| p.to_string());
        }
    }
    let reports = report_paths_for(&opts.work, &opts.system, &opts.only);
    let screens = Some(opts.work.join("screens").join(format!("{}.tsv", opts.system))).filter(|p| p.is_file());
    let Ok(tmp) = run::temp_dir("picture-disc-more-") else {
        eprintln!("dev more: can't create temp dir");
        return 2;
    };
    let under = opts.under.as_ref().map(|(a, b)| (a.as_str(), b.as_str()));
    let (excluded, complete) = (exclude::set(&opts.work), complete::set(&opts.work));
    let next = AtomicUsize::new(0);
    let day = crate::publish::today();
    let state = Mutex::new((0usize, 0usize, Vec::<(String, Vec<String>)>::new(), Vec::<String>::new()));

    std::thread::scope(|s| {
        for _ in 0..opts.jobs.max(1) {
            s.spawn(|| {
                while let Some(path) = reports.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let sha1 = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    if excluded.contains(&sha1) {
                        continue;
                    }
                    if complete.contains(&(opts.system.clone(), sha1.clone())) {
                        eprintln!("{sha1}: complete, every screen is captured");
                        continue;
                    }
                    let is_reviewed = reviewed.contains(&(opts.system.clone(), sha1.clone()));
                    if opts.reviewed {
                        if !is_reviewed {
                            continue;
                        }
                    } else if is_reviewed {
                        eprintln!("{sha1}: already in verdicts.tsv, skipping");
                        continue;
                    }
                    let dump_sugs = if opts.reviewed {
                        verdicts_by_dump.get(&sha1).map_or(&[][..], Vec::as_slice)
                    } else {
                        by_dump.get(&sha1).map_or(&[][..], Vec::as_slice)
                    };
                    let real_snaps: Vec<&Verdict> = if opts.reviewed {
                        dump_sugs
                            .iter()
                            .filter(|v| v.kind == "snap" && matches!(v.verdict.as_str(), "best" | "ok") && v.take != "*")
                            .collect()
                    } else {
                        dump_sugs.iter().filter(|v| v.kind == "snap" && matches!(v.verdict.as_str(), "best" | "ok") && !v.more()).collect()
                    };
                    if real_snaps.is_empty() || real_snaps.len() >= opts.want {
                        continue;
                    }
                    let need = opts.want - real_snaps.len();
                    let before = real_snaps.len();
                    struct Outcome {
                        name: String,
                        before: usize,
                        mode: String,
                        hand: usize,
                        cpu: f64,
                        added: Vec<String>,
                    }
                    let res: Result<Option<Outcome>, String> = (|| {
                        let report: Value =
                            serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                        let name = report["name"].as_str().unwrap_or("").to_string();
                        let all_items: Vec<&Value> = report["takes"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .chain(report["rejects"].as_array().into_iter().flatten())
                            .collect();
                        let seed_v = real_snaps.iter().copied().find(|v| v.verdict == "best").unwrap_or(real_snaps[0]);
                        let seed_take = all_items
                            .iter()
                            .copied()
                            .find(|t| t["take"].as_str() == Some(seed_v.take.as_str()))
                            .ok_or("seed take not in report")?;
                        let from = seed_take["frame"].as_u64().ok_or("seed take has no frame")?;
                        let formula = formula::read(&formula::path(&opts.work, &opts.system, &sha1)).ok();
                        let seed_recipe = made_by(&report, seed_take, formula.as_ref()).ok_or("seed take has no reproducible recipe")?;
                        let script = find_script(&seed_recipe)?;
                        let hand = seed_take["facts"]["moved"]["hand"].as_u64().map(|h| h as usize);
                        let mut same_line = Vec::new();
                        let mut other_line_takes = Vec::new();
                        for v in &real_snaps {
                            if v.take == seed_v.take {
                                continue;
                            }
                            let Some(t) = all_items.iter().copied().find(|t| t["take"].as_str() == Some(v.take.as_str())) else {
                                continue;
                            };
                            let f = t["frame"].as_u64().unwrap_or(0);
                            let same = made_by(&report, t, formula.as_ref())
                                .is_some_and(|r| held_upto(&r["inputs"], f) == held_upto(&seed_recipe["inputs"], f));
                            if same {
                                same_line.push(f);
                            } else {
                                other_line_takes.push(v.take.clone());
                            }
                        }
                        let title_v = dump_sugs.iter().find(|v| v.kind == "title" && v.verdict == "best");
                        let title_take = title_v
                            .and_then(|tv| all_items.iter().copied().find(|t| t["take"].as_str() == Some(tv.take.as_str())))
                            .or_else(|| report["takes"].as_array().into_iter().flatten().find(|t| t["kind"] == "title"));
                        let title_frame = title_take.and_then(|tt| {
                            let f = tt["frame"].as_u64()?;
                            let r = made_by(&report, tt, formula.as_ref())?;
                            (held_upto(&r["inputs"], f) == held_upto(&seed_recipe["inputs"], f)).then_some(f)
                        });
                        let mut existing: BTreeSet<String> =
                            all_items.iter().filter_map(|t| t["take"].as_str().map(String::from)).collect();
                        existing
                            .extend(report["frames"].as_array().into_iter().flatten().filter_map(|f| f["take"].as_str().map(String::from)));
                        // The core the report was captured with: another may not load the dump.
                        let core =
                            core.with_file_name(format!("{}_libretro.so", systems::core_for(sys, report["recipe"]["core"].as_str())));
                        let prefix = choose_prefix(&report["lines"]);
                        let rom = match disk_list(&seed_recipe, &sha1, &paths, under, &tmp)? {
                            Some(list) => list,
                            None => file_of(opts.sets.as_deref(), &sha1, &paths, under, &tmp)?,
                        };
                        let child_out = tmp.join(format!("out-{sha1}"));
                        let ask = Ask {
                            from,
                            seconds: opts.seconds,
                            need,
                            hand,
                            same_line,
                            title_frame,
                            existing: existing.into_iter().collect(),
                            prefix,
                            near: opts.near,
                        };
                        let replay_secs = from as f64 / 50.0;
                        let total_secs = replay_secs + opts.seconds as f64 + SECOND_SECONDS as f64 + 30.0;
                        let (cpu_seconds, wall) = run::limits(total_secs * 1.5);
                        let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
                        let job = Job {
                            core: abs(&core),
                            rom: abs(&rom),
                            out: abs(&child_out),
                            system: Some(opts.system.clone()),
                            seconds: 1.0,
                            at: Vec::new(),
                            script: Some(script),
                            memory_mb: crate::systems::get(&opts.system).map_or(run::MEMORY_MB, |s| s.memory_mb),
                            cpu_seconds,
                            programs: None,
                            parent: Some(retro::sys::pid()),
                            timeline: None,
                            screens: screens.clone().map(|p| abs(&p)),
                            walk: false,
                            purity: None,
                            title: None,
                            play: None,
                            more: Some(ask),
                            advance: None,
                        };
                        let r = run::supervise(&job, wall, None);
                        if r["ok"] != true {
                            let _ = std::fs::remove_dir_all(&child_out);
                            return Err(format!("{} ({})", r["error"].as_str().unwrap_or("?"), r["detail"].as_str().unwrap_or("")));
                        }
                        // The new takes are made again from power-on where the system needs it
                        // (System.replayed), with the report's recipe and their own line's presses.
                        let mut lines = report["lines"].as_object().cloned().unwrap_or_default();
                        lines.extend(r["lines"].as_object().cloned().unwrap_or_default());
                        let mut r = if sys.straight {
                            let found = json!({"ok": true, "system": opts.system, "recipe": report["recipe"], "av": report["av"],
                                               "cpu": r["cpu"], "lines": lines, "new_lines": r["lines"], "takes": r["takes"], "rejects": [],
                                               "frames": r["frames"], "mode": r["mode"], "hand": r["hand"]});
                            run::twice(found, &job, None)
                        } else {
                            r
                        };
                        if r["ok"] != true {
                            let _ = std::fs::remove_dir_all(&child_out);
                            return Err(format!("{} ({})", r["error"].as_str().unwrap_or("?"), r["detail"].as_str().unwrap_or("")));
                        }
                        if sys.straight {
                            r["lines"] = r["new_lines"].take();
                        }
                        let mut new_takes = r["takes"].as_array().cloned().unwrap_or_default();
                        let mut new_frames = r["frames"].as_array().cloned().unwrap_or_default();
                        let new_lines = r["lines"].as_object().cloned().unwrap_or_default();
                        // Cross-line PNG dedup against existing real snaps from other lines.
                        if !other_line_takes.is_empty() && !new_takes.is_empty() {
                            let mut pal = Palette::default();
                            let ref_sigs: Vec<Vec<u32>> = other_line_takes
                                .iter()
                                .filter_map(|id| {
                                    png_signature(
                                        &opts.work.join("frames").join(&opts.system).join(&sha1).join(format!("{id}.png")),
                                        sys,
                                        &mut pal,
                                    )
                                })
                                .collect();
                            if !ref_sigs.is_empty() {
                                let mut keep_ids = BTreeSet::new();
                                for t in &new_takes {
                                    let Some(id) = t["take"].as_str() else { continue };
                                    let sig = png_signature(&child_out.join(format!("{id}.png")), sys, &mut pal);
                                    let floor = if opts.near { f64::MIN_POSITIVE } else { FALLBACK_APART };
                                    if sig.is_none_or(|s| min_apart(&s, &ref_sigs) >= floor) {
                                        keep_ids.insert(id.to_string());
                                    }
                                }
                                new_takes.retain(|t| t["take"].as_str().is_some_and(|id| keep_ids.contains(id)));
                                new_frames.retain(|f| f["take"].as_str().is_some_and(|id| keep_ids.contains(id)));
                            }
                        }
                        let added_ids: Vec<String> = new_takes.iter().filter_map(|t| t["take"].as_str().map(String::from)).collect();
                        let frame_dir = opts.out.join("frames").join(&opts.system).join(&sha1);
                        if !added_ids.is_empty() {
                            std::fs::create_dir_all(&frame_dir).map_err(|e| e.to_string())?;
                            for id in &added_ids {
                                let name = format!("{id}.png");
                                std::fs::copy(child_out.join(&name), frame_dir.join(&name)).map_err(|e| e.to_string())?;
                            }
                        }
                        let _ = std::fs::remove_dir_all(&child_out);
                        if !added_ids.is_empty() {
                            let merged = merge_report(&report, &new_takes, &new_frames, &new_lines);
                            let out_rep = opts.out.join("takes").join(&opts.system).join(&sha1[..2]).join(format!("{sha1}.json"));
                            let body = crate::json::dumps(&merged, None) + "\n";
                            atomic_write(&out_rep, body.as_bytes())?;
                        }
                        let mode = r["mode"].as_str().unwrap_or("?").to_string();
                        let hand_used = r["hand"].as_u64().unwrap_or(0) as usize;
                        let cpu = r["cpu"]["total"].as_f64().unwrap_or(0.0);
                        Ok(Some(Outcome { name, before, mode, hand: hand_used, cpu, added: added_ids }))
                    })();
                    let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                    match res {
                        Err(e) => {
                            st.1 += 1;
                            eprintln!("{sha1}: {e}");
                        }
                        Ok(None) => {}
                        Ok(Some(Outcome { name, before, mode, hand: hand_used, cpu, added: added_ids })) => {
                            st.0 += 1;
                            let after = before + added_ids.len();
                            let line = format!(
                                "{sha1}\t{name}\t{before}\t{}\t{after}\t{hand_used}\t{mode}\t{cpu:.2}\t{}",
                                added_ids.len(),
                                added_ids.join(",")
                            );
                            st.3.push(line);
                            if !added_ids.is_empty() {
                                st.2.push((sha1, added_ids));
                            }
                        }
                    }
                    let done = st.0 + st.1;
                    if done > 0 && done.is_multiple_of(100) {
                        eprintln!("more ({}): {done}/{} done, {} topped up, {} failed", opts.system, reports.len(), st.2.len(), st.1);
                    }
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&tmp);
    let (ran_count, failed, added_all, mut summary_rows) = state.into_inner().unwrap_or_else(|e| e.into_inner());
    summary_rows.sort();
    if !opts.reviewed {
        all_sugs = merge_suggestions_batch(&all_sugs, &opts.system, &added_all, opts.want, &day);
        if let Err(e) = verdicts::write(&staged_sug, &all_sugs) {
            eprintln!("dev more: failed writing suggestions.tsv: {e}");
            return 2;
        }
        let issues = verdicts::check(&all_sugs, None);
        if !issues.is_empty() {
            for i in &issues {
                eprintln!("dev more: suggestions check: {i}");
            }
            return 2;
        }
    }
    let tsv_path = opts.out.join(format!("more-{}.tsv", opts.system));
    let mut tsv = String::from("# sha1\tname\tbefore\tadded\tafter\thand\tmode\tcpu\ttakes\n");
    for row in &summary_rows {
        let _ = writeln!(out, "{row}");
        tsv.push_str(row);
        tsv.push('\n');
    }
    if let Err(e) = atomic_write(&tsv_path, tsv.as_bytes()) {
        eprintln!("dev more: failed writing {}: {e}", tsv_path.display());
        return 2;
    }
    eprintln!("more ({}): {ran_count} ran, {} topped up, {failed} failed", opts.system, added_all.len());
    i32::from(failed > 0)
}

#[cfg(test)]
mod tests {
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
}
